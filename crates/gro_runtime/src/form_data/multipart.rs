//! A `multipart/form-data` body parsed: where each entry's name, filename,
//! type, and value are in it, or why it's refused. A pure function of the
//! bytes and the boundary, linear in their length, that copies none of them.
//!
//! It's stricter than the runtimes a program may come from. A form is often
//! read twice, by a proxy or a filter and then by the program behind it, and a
//! sender who finds a body the two read differently gets a field past the
//! first. Node, Deno, and Bun read many a body differently that no browser
//! sends, and those are refused, with others like them:
//!
//! - every `--` and boundary in the body is a delimiter, on a line of its own,
//!   and nothing follows the last but an epilogue with none in it
//! - a line ends in CRLF, and a part's header holds no other CR or LF, no NUL,
//!   and no line folded onto the next
//! - a part has one `Content-Disposition`, which gives its name once, its
//!   filename at most once in each form, and neither in the pieces or the
//!   encoding of RFC 2231 (`name*`, `name*0`, `filename*0`), and at most one
//!   `Content-Type`
//! - a `Content-Transfer-Encoding` is one that changes no byte
//! - the boundary is ASCII
//!
//! `form_data.js` refuses a `Content-Type` that gives two boundaries, or a form's
//! type beside another, before this is called.
//!
//! That's a guardrail for such a program, against a client that crafts a body:
//! it holds as far as the filter in front reads what's left as this does. What's
//! left, most of it because clients send it, and a looser parser can misread:
//!
//! - a backslash, which is a character of the name, as HTML writes it. So
//!   `name="a\"; filename="f"` is a file named `f`, where a parser that takes `\"`
//!   for an escaped quote reads one longer name
//! - text in quotes that looks like a parameter, as in `name="a; filename=f"`, or
//!   in the value of a parameter that's neither a name nor a filename, which is
//!   passed over
//! - a name with no quotes, which .NET writes, and Bun reads on past its end
//! - a quote or a line's end percent-encoded, which Deno and Bun leave as it is
//! - an empty name, which Deno and Bun drop, and an empty filename, which makes a
//!   file here and a text where a parser takes it for none
//! - a `filename*`, which RFC 7578 forbids a sender and Node reads: it's taken over
//!   a `filename`
//! - bytes that aren't ASCII, which are UTF-8 here, whatever `charset` a part's type
//!   gives, and a byte order mark, which is kept
//! - a part whose type is a multipart one, which is a text, whole

use std::borrow::Cow;
use std::ops::Range;

use memchr::memmem::Finder;

/// The most entries a form that's read has. Each is a few objects once it's in
/// the realm, so a body of the smallest parts takes many times its own size.
pub const MAX_ENTRIES: usize = 1_000_000;

/// Why a body is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NoBoundary,
    BoundaryNotAscii,
    BoundaryNotFound,
    BoundaryNotAlone,
    BoundaryAfterEnd,
    Unfinished,
    TooManyEntries,
    NotAHeader,
    HeaderCharacter,
    NoDisposition,
    TwoDispositions,
    TwoTypes,
    BadDisposition,
    TwoNames,
    TwoFilenames,
    NoName,
    TransferEncoding,
}

impl Refused {
    /// What's wrong, in words that quote nothing of the body: a server may put
    /// them in its reply or its log.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NoBoundary => "its Content-Type gives no boundary",
            Self::BoundaryNotAscii => "its Content-Type gives a boundary that isn't ASCII",
            Self::BoundaryNotFound => "the boundary isn't in it",
            Self::BoundaryNotAlone => {
                "the boundary isn't on a line of its own, with CRLF line ends"
            }
            Self::BoundaryAfterEnd => "the boundary comes again after its end",
            Self::Unfinished => "it ends before its last boundary",
            Self::TooManyEntries => "it has more than 1000000 entries",
            Self::NotAHeader => "a part has a line that isn't a header",
            Self::HeaderCharacter => "a part's header has a character it can't have",
            Self::NoDisposition => "a part has no Content-Disposition header",
            Self::TwoDispositions => "a part has two Content-Disposition headers",
            Self::TwoTypes => "a part has two Content-Type headers",
            Self::BadDisposition => "a part's Content-Disposition can't be read",
            Self::TwoNames => "a part's Content-Disposition gives its name twice",
            Self::TwoFilenames => "a part's Content-Disposition gives its filename twice",
            Self::NoName => "a part has no name",
            Self::TransferEncoding => "a part's Content-Transfer-Encoding isn't supported",
        }
    }
}

/// An entry, each range one of the body's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: Text,
    /// What makes it a file.
    pub file: Option<File>,
    pub value: Range<usize>,
}

/// What a file's part says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: Text,
    /// Its `Content-Type`'s value, when it has one.
    pub content_type: Option<Range<usize>>,
}

/// A parameter's text, where it is and how it's written there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    at: Range<usize>,
    written: Written,
}

/// How a parameter's text is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    /// As it is.
    Bare,
    /// In quotes, a quote, a CR, and an LF each percent-encoded, as HTML
    /// writes a name, and no other character.
    Quoted,
    /// As the value of a `filename*`, any byte percent-encoded.
    Extended,
}

impl Text {
    /// The text's bytes in `body`, the one it was parsed from, meant as UTF-8.
    pub fn decode<'b>(&self, body: &'b [u8]) -> Cow<'b, [u8]> {
        let mut rest = body.get(self.at.clone()).unwrap_or_default();
        if self.written == Written::Bare || !rest.contains(&b'%') {
            return Cow::Borrowed(rest);
        }
        let mut decoded = Vec::with_capacity(rest.len());
        while let Some((&byte, after)) = rest.split_first() {
            let escaped = (byte == b'%').then(|| self.escaped(after)).flatten();
            decoded.push(escaped.unwrap_or(byte));
            rest = match escaped {
                Some(_) => after.get(2..).unwrap_or_default(),
                None => after,
            };
        }
        Cow::Owned(decoded)
    }

    /// The byte the two digits `after` a percent sign stand for, or `None` when
    /// the sign is itself.
    fn escaped(&self, after: &[u8]) -> Option<u8> {
        let &[high, low, ..] = after else {
            return None;
        };
        let byte = hex_digit(high)? << 4 | hex_digit(low)?;
        (self.written == Written::Extended || matches!(byte, b'"' | b'\r' | b'\n')).then_some(byte)
    }
}

const fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The entries of `body`, whose `Content-Type` gives `boundary`, in order.
///
/// # Errors
///
/// Returns the first thing found wrong with it.
pub fn parse(body: &[u8], boundary: &str) -> Result<Vec<Entry>, Refused> {
    if boundary.is_empty() {
        return Err(Refused::NoBoundary);
    }
    if !boundary.is_ascii() {
        return Err(Refused::BoundaryNotAscii);
    }
    let delimiter = format!("--{boundary}");
    // linear in the body's length whatever it and the boundary are, both of which
    // the sender picks
    let finder = Finder::new(&delimiter);
    let mut at = finder.find(body).ok_or(Refused::BoundaryNotFound)?;
    // what comes before the first is a preamble
    if at != 0 && !ends_in_crlf(body, 0, at) {
        return Err(Refused::BoundaryNotAlone);
    }
    let mut entries = Vec::new();
    loop {
        at += delimiter.len();
        let rest = body.get(at..).unwrap_or_default();
        if let Some(epilogue) = rest.strip_prefix(b"--") {
            if !epilogue.is_empty() && !epilogue.starts_with(b"\r\n") {
                return Err(Refused::BoundaryNotAlone);
            }
            return match finder.find(epilogue) {
                Some(_) => Err(Refused::BoundaryAfterEnd),
                None => Ok(entries),
            };
        }
        if rest.is_empty() {
            return Err(Refused::Unfinished);
        }
        if !rest.starts_with(b"\r\n") {
            return Err(Refused::BoundaryNotAlone);
        }
        if entries.len() == MAX_ENTRIES {
            return Err(Refused::TooManyEntries);
        }
        let head = Head::read(body, at + 2)?;
        // from the head's start, since a delimiter in it is refused too
        let next = body
            .get(at + 2..)
            .and_then(|rest| finder.find(rest))
            .ok_or(Refused::Unfinished)?
            + at
            + 2;
        if !ends_in_crlf(body, head.end, next) {
            return Err(Refused::BoundaryNotAlone);
        }
        entries.push(Entry {
            name: head.name,
            file: head.filename.map(|name| File {
                name,
                content_type: head.content_type,
            }),
            value: head.end..next - 2,
        });
        at = next;
    }
}

/// Whether what's in `body` from `start` to `end` ends in a CRLF.
fn ends_in_crlf(body: &[u8], start: usize, end: usize) -> bool {
    body.get(start..end)
        .is_some_and(|before| before.ends_with(b"\r\n"))
}

/// What a part's headers say.
struct Head {
    name: Text,
    filename: Option<Text>,
    content_type: Option<Range<usize>>,
    /// Where the part's value starts.
    end: usize,
}

impl Head {
    /// The headers from `start` on, up to an empty line.
    fn read(body: &[u8], start: usize) -> Result<Self, Refused> {
        let mut disposition = None;
        let mut content_type = None;
        let mut at = start;
        loop {
            let rest = body.get(at..).unwrap_or_default();
            let length = rest
                .iter()
                .position(|byte| matches!(byte, b'\r' | b'\n' | 0))
                .ok_or(Refused::Unfinished)?;
            let (line, after) = rest.split_at_checked(length).unwrap_or_default();
            if !after.starts_with(b"\r\n") {
                return Err(Refused::HeaderCharacter);
            }
            let line_start = at;
            at += length + 2;
            if line.is_empty() {
                break;
            }
            let colon = line
                .iter()
                .position(|byte| !is_token(*byte))
                .filter(|colon| *colon > 0 && line.get(*colon) == Some(&b':'))
                .ok_or(Refused::NotAHeader)?;
            let name = line.get(..colon).unwrap_or_default();
            let mut value = Reader {
                text: body.get(..line_start + length).unwrap_or_default(),
                at: line_start + colon + 1,
            };
            value.trim();
            if name.eq_ignore_ascii_case(b"content-disposition") {
                if disposition.is_some() {
                    return Err(Refused::TwoDispositions);
                }
                disposition = Some(Disposition::read(value)?);
            } else if name.eq_ignore_ascii_case(b"content-type") {
                if content_type.is_some() {
                    return Err(Refused::TwoTypes);
                }
                content_type = Some(value.at..value.text.len());
            } else if name.eq_ignore_ascii_case(b"content-transfer-encoding")
                && !["7bit", "8bit", "binary"]
                    .iter()
                    .any(|same| value.rest().eq_ignore_ascii_case(same.as_bytes()))
            {
                return Err(Refused::TransferEncoding);
            }
        }
        let disposition = disposition.ok_or(Refused::NoDisposition)?;
        Ok(Self {
            name: disposition.name.ok_or(Refused::NoName)?,
            // as RFC 6266 has it, and Node 26
            filename: disposition.extended_filename.or(disposition.filename),
            content_type,
            end: at,
        })
    }
}

/// A character of a header's name or of a value with no quotes.
const fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// A header's value, read from `at` on. `text` is the body up to the value's
/// end, so what's read is a range of the body's.
struct Reader<'b> {
    text: &'b [u8],
    at: usize,
}

impl<'b> Reader<'b> {
    fn rest(&self) -> &'b [u8] {
        self.text.get(self.at..).unwrap_or_default()
    }

    /// Passes over the blanks at its start, and leaves out those at its end.
    fn trim(&mut self) {
        self.skip_blanks();
        while let Some((last, before)) = self.text.split_last()
            && before.len() >= self.at
            && is_blank(*last)
        {
            self.text = before;
        }
    }

    fn skip_blanks(&mut self) {
        self.take_while(is_blank);
    }

    /// Passes over `byte` when it's next, and says whether it was.
    fn take(&mut self, byte: u8) -> bool {
        let is_next = self.text.get(self.at) == Some(&byte);
        self.at += usize::from(is_next);
        is_next
    }

    /// Passes over the bytes `is_in` holds of, and returns where they are.
    fn take_while(&mut self, is_in: impl Fn(u8) -> bool) -> Range<usize> {
        let start = self.at;
        let rest = self.rest();
        self.at += rest
            .iter()
            .position(|byte| !is_in(*byte))
            .unwrap_or(rest.len());
        start..self.at
    }
}

/// What a `Content-Disposition` gives.
#[derive(Default)]
struct Disposition {
    name: Option<Text>,
    filename: Option<Text>,
    /// The `filename*`.
    extended_filename: Option<Text>,
}

impl Disposition {
    fn read(mut value: Reader<'_>) -> Result<Self, Refused> {
        let kind = value.take_while(is_token);
        if !value
            .text
            .get(kind)
            .unwrap_or_default()
            .eq_ignore_ascii_case(b"form-data")
        {
            return Err(Refused::BadDisposition);
        }
        let mut disposition = Self::default();
        while !value.rest().is_empty() {
            if !value.take(b';') {
                return Err(Refused::BadDisposition);
            }
            value.skip_blanks();
            // a semicolon can end it
            if !value.rest().is_empty() {
                disposition.read_parameter(&mut value)?;
            }
        }
        Ok(disposition)
    }

    /// Reads one parameter, which one that's neither a name nor a filename
    /// changes nothing.
    fn read_parameter(&mut self, value: &mut Reader<'_>) -> Result<(), Refused> {
        let key = value.take_while(is_token);
        let key = value.text.get(key).unwrap_or_default();
        if key.is_empty() || !value.take(b'=') {
            return Err(Refused::BadDisposition);
        }
        let text = if value.take(b'"') {
            let at = value.take_while(|byte| byte != b'"');
            if !value.take(b'"') {
                return Err(Refused::BadDisposition);
            }
            Text {
                at,
                written: Written::Quoted,
            }
        } else {
            let at = value.take_while(is_token);
            if at.is_empty() {
                return Err(Refused::BadDisposition);
            }
            Text {
                at,
                written: Written::Bare,
            }
        };
        let (slot, text, twice) = if key.eq_ignore_ascii_case(b"name") {
            (&mut self.name, text, Refused::TwoNames)
        } else if key.eq_ignore_ascii_case(b"filename") {
            (&mut self.filename, text, Refused::TwoFilenames)
        } else if key.eq_ignore_ascii_case(b"filename*") {
            let text = read_extended(value.text, &text).ok_or(Refused::BadDisposition)?;
            (&mut self.extended_filename, text, Refused::TwoFilenames)
        } else if starts_with_ignore_case(key, b"name*")
            || starts_with_ignore_case(key, b"filename*")
        {
            return Err(Refused::BadDisposition);
        } else {
            return Ok(());
        };
        if slot.replace(text).is_some() {
            return Err(twice);
        }
        Ok(())
    }
}

fn starts_with_ignore_case(text: &[u8], start: &[u8]) -> bool {
    text.get(..start.len())
        .is_some_and(|given| given.eq_ignore_ascii_case(start))
}

/// The text of a `filename*`'s value, `given`, in `body`: what follows
/// `utf-8''`, with a language or none between the quotes. `None` for one in
/// quotes, in another charset, or with a character that should be
/// percent-encoded.
fn read_extended(body: &[u8], given: &Text) -> Option<Text> {
    let bytes = body.get(given.at.clone())?;
    let mut quotes = bytes.iter().enumerate().filter(|(_, byte)| **byte == b'\'');
    let (first, _) = quotes.next()?;
    let (second, _) = quotes.next()?;
    if given.written != Written::Bare || !bytes.get(..first)?.eq_ignore_ascii_case(b"utf-8") {
        return None;
    }
    let mut rest = bytes.get(second + 1..)?;
    while let Some((&byte, after)) = rest.split_first() {
        rest = if byte == b'%' {
            let &[high, low, ref after @ ..] = after else {
                return None;
            };
            hex_digit(high)?;
            hex_digit(low)?;
            after
        } else if is_token(byte) && !matches!(byte, b'*' | b'\'') {
            after
        } else {
            return None;
        };
    }
    Some(Text {
        at: given.at.start + second + 1..given.at.end,
        written: Written::Extended,
    })
}

#[cfg(test)]
mod tests;
