//! The native half of `formData()` on a `Request` and a `Response`
//! (`js/form_data.js`'s `read`): a body's bytes parsed as a form in one call,
//! during which no code of the program's runs. A `multipart/form-data` body's
//! rules are [`mod@multipart`]'s.
//!
//! It carries no authority: it reads the bytes it's handed. Eval, which has no
//! body to read, refuses it with the functions on blobs.

mod multipart;

use self::multipart::{MAX_ENTRIES, Refused};
use crate::bootstrap::functions::passed;
use crate::host::{throw_range_error, throw_type_error};

/// The type of a file whose part gives none, as Fetch has it.
const DEFAULT_TYPE: &[u8] = b"text/plain";

/// The entries of the form `body`, a `Uint8Array`, is, in one flat array:
/// parsed as `multipart/form-data` by `boundary`, a string, or as
/// `application/x-www-form-urlencoded` when that's `undefined`. An entry is its
/// name and its text, two strings, or for a file its name, where its bytes start
/// and end in `body`, two numbers, its filename, and its type. A body that's no
/// such form is a `TypeError`, and one of too many entries, or with a text too
/// long for a string, a `RangeError`, neither quoting any of it.
pub fn parse_form<'s>(
    scope: &v8::PinScope<'s, '_>,
    [body, boundary]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let body = passed::<v8::Uint8Array>(scope, body)?;
    let mut storage = [0; v8::TYPED_ARRAY_MAX_SIZE_IN_HEAP];
    let body = body.get_contents(&mut storage);
    let made = if boundary.is_undefined() {
        urlencoded(scope, body)
    } else {
        let boundary = boundary.to_rust_string_lossy(scope);
        multipart(scope, body, &boundary)
    }?;
    Some(v8::Array::new_with_elements(scope, &made).into())
}

/// [`parse_form`]'s array for a `multipart/form-data` body.
fn multipart<'s>(
    scope: &v8::PinScope<'s, '_>,
    body: &[u8],
    boundary: &str,
) -> Option<Vec<v8::Local<'s, v8::Value>>> {
    let entries = match multipart::parse(body, boundary) {
        Ok(entries) => entries,
        Err(refused) => {
            refuse(scope, refused);
            return None;
        }
    };
    let mut made = Vec::with_capacity(entries.len() * 2);
    for entry in entries {
        made.push(text(scope, &entry.name.decode(body))?);
        let Some(file) = entry.file else {
            made.push(text(scope, body.get(entry.value).unwrap_or_default())?);
            continue;
        };
        made.push(offset(scope, entry.value.start));
        made.push(offset(scope, entry.value.end));
        made.push(text(scope, &file.name.decode(body))?);
        let content_type = file
            .content_type
            .map_or(DEFAULT_TYPE, |at| body.get(at).unwrap_or_default());
        // each byte a character, so `Blob` finds one it can't have
        let content_type =
            v8::String::new_from_one_byte(scope, content_type, v8::NewStringType::Normal);
        made.push(or_too_long(scope, content_type)?);
    }
    Some(made)
}

/// [`parse_form`]'s array for an `application/x-www-form-urlencoded` body.
fn urlencoded<'s>(
    scope: &v8::PinScope<'s, '_>,
    body: &[u8],
) -> Option<Vec<v8::Local<'s, v8::Value>>> {
    let mut made = Vec::new();
    for (index, (name, value)) in url::form_urlencoded::parse(body).enumerate() {
        if index == MAX_ENTRIES {
            refuse(scope, Refused::TooManyEntries);
            return None;
        }
        made.push(text(scope, name.as_bytes())?);
        made.push(text(scope, value.as_bytes())?);
    }
    Some(made)
}

/// Throws why a body is refused.
fn refuse(scope: &v8::PinScope<'_, '_>, refused: Refused) {
    let message = format!("Failed to read the body as form data: {}", refused.reason());
    if refused == Refused::TooManyEntries {
        throw_range_error(scope, &message);
    } else {
        throw_type_error(scope, &message);
    }
}

/// `bytes` decoded as UTF-8, what isn't UTF-8 as U+FFFD and a byte order mark
/// kept.
fn text<'s>(scope: &v8::PinScope<'s, '_>, bytes: &[u8]) -> Option<v8::Local<'s, v8::Value>> {
    let string = v8::String::new_from_utf8(scope, bytes, v8::NewStringType::Normal);
    or_too_long(scope, string)
}

/// `string`, or `None` with the error `text()` throws for a body longer than a
/// string can be.
fn or_too_long<'s>(
    scope: &v8::PinScope<'s, '_>,
    string: Option<v8::Local<'s, v8::String>>,
) -> Option<v8::Local<'s, v8::Value>> {
    if string.is_none() {
        throw_range_error(scope, "string too long");
    }
    string.map(Into::into)
}

/// A place in a body as a number, exact since no buffer is near 2^53 bytes.
#[expect(clippy::cast_precision_loss, reason = "no buffer is near 2^53 bytes")]
fn offset<'s>(scope: &v8::PinScope<'s, '_>, at: usize) -> v8::Local<'s, v8::Value> {
    v8::Number::new(scope, at as f64).into()
}
