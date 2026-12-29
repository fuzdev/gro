//! gro's HTTP/1.1 client, as far as bytes go: one request written
//! ([`request`]) and one response read ([`head`], [`body`]) over any
//! connection ([`exchange`]). It opens no socket, resolves no name, and reads
//! no JS value. A caller that wants no more of it drops the exchange, or the
//! body and what is left of the request, which closes the connection.
//!
//! A server can respond before the request's end and go on reading it. The
//! response is given as it comes, and the rest of the request
//! ([`RestOfRequest`](exchange::RestOfRequest)) is a task its caller runs, so
//! that it's sent whether or not the response's body is read.
//!
//! A connection carries one exchange and every request says
//! `Connection: close`, so no byte of a response can be taken for part of
//! another, and no request is sent twice.
//!
//! The server is hostile. Every size it chooses has a limit, checked before
//! memory is taken: [`HEAD_LIMIT`](head::HEAD_LIMIT) and
//! [`FIELD_COUNT_LIMIT`](head::FIELD_COUNT_LIMIT) for a head,
//! [`INTERIM_LIMIT`](exchange::INTERIM_LIMIT) for how many come before the
//! response's own, [`CHUNK_LINE_LIMIT`](body::CHUNK_LINE_LIMIT) and
//! [`TRAILER_LIMIT`](body::TRAILER_LIMIT) for a chunked body's framing. A
//! length it declares is only counted down from, never allocated. A body has
//! no limit, since its reader pulls it: no more than
//! [`READ_SIZE`](exchange::READ_SIZE) of it is held at a time, or three times
//! that while the request is still being sent. How long it may say nothing has
//! a limit too ([`waiting`]), which starts again at each piece of a body, and of
//! a request it takes, so a server that goes on is never done with.
//!
//! What a server sends means the same however the network splits it: the two
//! machines ([`HeadReader`](head::HeadReader) and
//! [`BodyDecoder`](body::BodyDecoder)) take bytes as they come, each byte
//! once, and what they answer depends on the bytes alone.
//!
//! No content coding is undone, and none is asked for: both are its caller's
//! ([`coding`](super::coding)), from what
//! [`ResponseBody::chunk`](exchange::ResponseBody::chunk) gives.
//!
//! An error holds no part of the URL and no field's value, and neither does
//! any `Debug` here: a field is named in one by its place in the list.

pub mod body;
pub mod exchange;
pub mod head;
pub mod request;
pub mod waiting;

#[cfg(test)]
mod tests;

use std::fmt;

/// One field of a head, a header in Fetch's words, either way across the
/// wire.
#[derive(Clone, PartialEq, Eq)]
pub struct Field {
    /// Its name, in the case it was sent in.
    pub name: Box<str>,
    /// Its value's bytes, which no encoding is assumed of. `Headers` has each
    /// as a code unit.
    pub value: Box<[u8]>,
}

/// Without the value, which can be a credential.
impl fmt::Debug for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Field").field(&self.name).finish()
    }
}

/// The fields of `fields` that `name` names, in any case.
fn values<'a>(fields: &'a [Field], name: &str) -> impl Iterator<Item = &'a [u8]> {
    fields
        .iter()
        .filter(move |field| field.name.eq_ignore_ascii_case(name))
        .map(|field| &*field.value)
}

/// Whether `bytes` is a token (RFC 9110 §5.6.2), what a method and a field's
/// name are.
fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(byte))
}

/// Whether `byte` may be in a field's value, a reason phrase, or a chunk's
/// extension: any but a control character, and a tab.
///
/// RFC 9110 §5.5 has a recipient refuse CR, LF, and NUL or put a space for
/// each, and lets it keep the others. All are refused, as Node and Bun refuse
/// them in a value. Bytes past ASCII are let through, and as `Headers` has
/// them some are control characters too (`0x9b` is U+009B), so whoever prints
/// a value escapes it.
const fn is_text(byte: u8) -> bool {
    byte == b'\t' || !byte.is_ascii_control()
}

/// Whether `byte` is the whitespace HTTP allows around a value.
pub const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// `bytes` without the whitespace around it.
const fn trim(mut bytes: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = bytes
        && is_blank(*first)
    {
        bytes = rest;
    }
    while let [rest @ .., last] = bytes
        && is_blank(*last)
    {
        bytes = rest;
    }
    bytes
}
