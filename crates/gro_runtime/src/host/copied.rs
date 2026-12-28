//! The copies the host makes in Rust of what a program hands it: a string
//! as UTF-8, or a view's bytes. The program picks the size, so each copy
//! asks for its memory and is [`Unallocated`] without it, which its member
//! throws as Node does for the same data, where a `Vec` that can't grow
//! would end the process.
//!
//! A guardrail against a mistake, not a bound on what a run takes: memory
//! is refused at a limit of the process's (`ulimit -d`, `RLIMIT_DATA`) or a
//! size no process holds. A kernel that overcommits grants more than there
//! is and kills the process as it's written, and what a member then does
//! with its copy allocates as any Rust does.

use gro_v8::encode_utf8;

/// V8's message for an `ArrayBuffer` it can't allocate, which a program
/// gets for a copy of a view it makes itself.
pub const UNALLOCATED_BUFFER: &str = "Array buffer allocation failed";

/// Node's message for a buffer it can't allocate
/// (`ERR_MEMORY_ALLOCATION_FAILED`), a string's bytes among them.
pub const UNALLOCATED_MEMORY: &str = "Failed to allocate memory";

/// A copy whose memory can't be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unallocated {
    /// A view's bytes.
    Bytes,
    /// A string's text.
    Text,
}

impl Unallocated {
    /// The message of the `RangeError` it's thrown as.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Bytes => UNALLOCATED_BUFFER,
            Self::Text => UNALLOCATED_MEMORY,
        }
    }
}

/// An empty `Vec` with room for `size` bytes, or `None` when it can't be
/// had.
pub fn with_room(size: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).ok()?;
    Some(bytes)
}

/// The bytes `view` spans, copied: none for a view of a detached buffer,
/// which a caller that refuses one asks about first.
pub fn bytes_of(view: v8::Local<'_, v8::Uint8Array>) -> Result<Vec<u8>, Unallocated> {
    let mut storage = [0; v8::TYPED_ARRAY_MAX_SIZE_IN_HEAP];
    let contents = view.get_contents(&mut storage);
    let mut bytes = with_room(contents.len()).ok_or(Unallocated::Bytes)?;
    bytes.extend_from_slice(contents);
    Ok(bytes)
}

/// `string` as UTF-8, each lone surrogate a U+FFFD, as `TextEncoder`
/// encodes it.
pub fn utf8_of(
    scope: &v8::PinScope<'_, '_>,
    string: v8::Local<'_, v8::String>,
) -> Result<Vec<u8>, Unallocated> {
    text_of(scope, string).map(String::into_bytes)
}

/// `string` as text, each lone surrogate a U+FFFD.
pub fn text_of(
    scope: &v8::PinScope<'_, '_>,
    string: v8::Local<'_, v8::String>,
) -> Result<String, Unallocated> {
    if let Some(text) = encode_utf8(scope, string) {
        return Ok(text);
    }
    // V8 replaced what isn't UTF-8, so the bytes are the text
    let bytes = encoded(scope, string, v8::WriteFlags::kReplaceInvalidUtf8)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

/// `string` as text, or as the bytes in the error, where each lone
/// surrogate is the three bytes UTF-8 would have for it, which are no
/// UTF-8, so the first is where the error is.
pub fn well_formed_of(
    scope: &v8::PinScope<'_, '_>,
    string: v8::Local<'_, v8::String>,
) -> Result<Result<String, std::string::FromUtf8Error>, Unallocated> {
    // a U+FFFD is a lone surrogate's or the string's own
    let text = encode_utf8(scope, string).filter(|text| !text.contains('\u{fffd}'));
    if let Some(text) = text {
        return Ok(Ok(text));
    }
    encoded(scope, string, v8::WriteFlags::empty()).map(String::from_utf8)
}

/// `string` in UTF-8's form, a lone surrogate written as `flags` say, in
/// memory of its exact size, which may be had where the most it could take
/// isn't.
fn encoded(
    scope: &v8::PinScope<'_, '_>,
    string: v8::Local<'_, v8::String>,
    flags: v8::WriteFlags,
) -> Result<Vec<u8>, Unallocated> {
    let size = string.utf8_length(scope);
    let mut bytes = with_room(size).ok_or(Unallocated::Text)?;
    bytes.resize(size, 0);
    let written = string.write_utf8_v2(scope, &mut bytes, flags, None);
    bytes.truncate(written);
    Ok(bytes)
}

/// Why a string isn't the text of a name, a path, or an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFault {
    /// It holds a NUL byte, asked first, so one that's ill-formed too is
    /// this.
    Nul,
    /// It holds a lone surrogate.
    IllFormed,
    /// Its copy's memory can't be had.
    Unallocated(Unallocated),
}

/// `string` as text the kernel takes whole: well-formed, with no NUL byte.
pub fn nul_free_of(
    scope: &v8::PinScope<'_, '_>,
    string: v8::Local<'_, v8::String>,
) -> Result<String, TextFault> {
    match well_formed_of(scope, string).map_err(TextFault::Unallocated)? {
        Ok(text) if text.contains('\0') => Err(TextFault::Nul),
        Ok(text) => Ok(text),
        Err(error) if error.as_bytes().contains(&0) => Err(TextFault::Nul),
        Err(_) => Err(TextFault::IllFormed),
    }
}

/// The most UTF-16 units a word the host compares a value with holds.
const WORD_MAX: usize = 32;

/// `value` when it's a string that may be one of the host's own words, an
/// option's mode or a signal's name: `None` for any other value, and for a
/// string longer than [`WORD_MAX`], which none is, never copied.
pub fn word_of(scope: &v8::PinScope<'_, '_>, value: v8::Local<'_, v8::Value>) -> Option<String> {
    v8::Local::<v8::String>::try_from(value)
        .ok()
        .filter(|word| word.length() <= WORD_MAX)
        .map(|word| word.to_rust_string_lossy(scope))
}

#[cfg(test)]
mod tests {
    use deno_core::{JsRuntime, RuntimeOptions};

    use super::{TextFault, WORD_MAX, nul_free_of, text_of, well_formed_of, word_of};
    use crate::host::later::testing::event_loop;

    /// A string copies as what its UTF-16 decodes to, for each way V8 holds
    /// one, and an ill-formed one's error is at its first lone surrogate.
    #[test]
    fn a_string_copies_as_its_utf_16_decodes() {
        // V8 posts a task with a delay to it where the machine is loaded, and aborts with none
        let event_loop = event_loop();
        let _entered = event_loop.enter();
        let mut runtime = JsRuntime::new(RuntimeOptions::default());
        deno_core::scope!(scope, &mut runtime);
        let mut cases: Vec<Vec<u16>> = vec![
            vec![],
            vec![0xe9, 0xff],
            vec![0x61, 0xd83d, 0xde00, 0x20ac],
            vec![0xd800],
            vec![0xe9, 0x20ac, 0xdc00, 0x61],
            vec![0x61, 0xd83d, 0xd83d, 0xde00],
            vec![0xde00, 0xd83d],
            "\u{e9}\u{20ac}\u{1f600}"
                .repeat(5000)
                .encode_utf16()
                .collect(),
        ];
        // each kind of unit, and a lone surrogate, at the start and the end
        // of strings either side of the lengths the encoder tells apart
        for length in [1, 2, 15, 16, 17, 127, 128, 129, 5000] {
            for fill in [0x61, 0xe9, 0x20ac] {
                for unit in [0x61, 0xff, 0x7ff, 0xfffd, 0xffff, 0xd83d, 0xde00] {
                    for at in [0, length - 1] {
                        let mut units = vec![fill; length];
                        units[at] = unit;
                        cases.push(units);
                    }
                }
            }
        }
        for units in cases {
            let whole =
                v8::String::new_from_two_byte(scope, &units, v8::NewStringType::Normal).unwrap();
            let (head, tail) = units.split_at(units.len() / 2);
            let head =
                v8::String::new_from_two_byte(scope, head, v8::NewStringType::Normal).unwrap();
            let tail =
                v8::String::new_from_two_byte(scope, tail, v8::NewStringType::Normal).unwrap();
            let joined = v8::String::concat(scope, head, tail).unwrap();
            let external = v8::String::new_external_twobyte(scope, units.clone().into()).unwrap();
            let mut strings = vec![whole, joined, external];
            if let Ok(bytes) = units.iter().map(|unit| u8::try_from(*unit)).collect() {
                let bytes: Vec<u8> = bytes;
                strings.push(
                    v8::String::new_from_one_byte(scope, &bytes, v8::NewStringType::Normal)
                        .unwrap(),
                );
                strings.push(v8::String::new_external_onebyte(scope, bytes.into()).unwrap());
            }
            let shown = &units[..units.len().min(20)];
            let shown = format!("{} units, {shown:x?}, {:x?}", units.len(), units.last());
            for string in strings {
                let text = text_of(scope, string).unwrap();
                assert_eq!(text, String::from_utf16_lossy(&units), "{shown}");
                assert!(text.capacity() - text.len() < 1024, "{shown}");
                match (
                    well_formed_of(scope, string).unwrap(),
                    String::from_utf16(&units),
                ) {
                    (Ok(text), Ok(expected)) => assert_eq!(text, expected),
                    (Err(error), Err(_)) => {
                        let valid: String = char::decode_utf16(units.iter().copied())
                            .map_while(Result::ok)
                            .collect();
                        assert_eq!(error.utf8_error().valid_up_to(), valid.len(), "{shown}");
                    }
                    (text, _) => panic!("{shown} copied as {text:?}"),
                }
            }
        }
    }

    /// A NUL is found before a lone surrogate, wherever each is.
    #[test]
    fn a_nul_is_the_fault_of_an_ill_formed_string_too() {
        // V8 posts a task with a delay to it where the machine is loaded, and aborts with none
        let event_loop = event_loop();
        let _entered = event_loop.enter();
        let mut runtime = JsRuntime::new(RuntimeOptions::default());
        deno_core::scope!(scope, &mut runtime);
        for (units, expected) in [
            (&[0x61, 0x62][..], Ok("ab".to_owned())),
            (&[], Ok(String::new())),
            (&[0x61, 0], Err(TextFault::Nul)),
            (&[0xd800, 0], Err(TextFault::Nul)),
            (&[0, 0xd800], Err(TextFault::Nul)),
            (&[0xd800, 0x61], Err(TextFault::IllFormed)),
        ] {
            let string =
                v8::String::new_from_two_byte(scope, units, v8::NewStringType::Normal).unwrap();
            assert_eq!(nul_free_of(scope, string), expected, "{units:x?}");
        }
    }

    /// Only a string short enough to be a word of the host's is one.
    #[test]
    fn a_word_is_a_short_string() {
        // V8 posts a task with a delay to it where the machine is loaded, and aborts with none
        let event_loop = event_loop();
        let _entered = event_loop.enter();
        let mut runtime = JsRuntime::new(RuntimeOptions::default());
        deno_core::scope!(scope, &mut runtime);
        let longest = "a".repeat(WORD_MAX);
        let string = v8::String::new(scope, &longest).unwrap();
        assert_eq!(word_of(scope, string.into()), Some(longest));
        let past = v8::String::new(scope, &"a".repeat(WORD_MAX + 1)).unwrap();
        assert_eq!(word_of(scope, past.into()), None);
        let number = v8::Integer::new(scope, 1);
        assert_eq!(word_of(scope, number.into()), None);
    }
}
