//! A request's head, checked and written.

#[cfg(test)]
mod tests;

use std::fmt;

use super::{Field, is_blank, is_text, is_token};

/// The fields that say where a request goes and where it ends, which are
/// written here from what the request is and never taken from the caller. A
/// second `Host` or a `Content-Length` that isn't the body's makes a server
/// or a proxy read another request than the one that was checked.
const OWN_FIELDS: [&str; 4] = ["host", "content-length", "transfer-encoding", "connection"];

/// A request's head, as its caller has it.
#[derive(Clone, Copy)]
pub struct RequestHead<'a> {
    /// The method, in the case it's sent in.
    pub method: &'a str,
    /// The URL's path and query.
    pub target: &'a str,
    /// The URL's host, and its port unless it's the scheme's own.
    pub host: &'a str,
    /// Every field but the ones written here: `Host`, `Content-Length`,
    /// `Transfer-Encoding`, and `Connection`.
    pub fields: &'a [Field],
}

/// Only the method, since the target can hold a token.
impl fmt::Debug for RequestHead<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestHead")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// How a request's body is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyLength {
    /// There is no body.
    None,
    /// It's this many bytes.
    Known(usize),
    /// It comes in chunks, of a length nobody knows.
    Chunked,
}

/// Why a request can't be written. A field is named by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestFault {
    /// The method isn't a token.
    #[error("the method isn't a valid one")]
    Method,
    /// The method is `CONNECT`, whose response has no body but a tunnel.
    #[error("the method can't be `CONNECT`")]
    Connect,
    /// The target isn't an absolute path and a query, in printable ASCII.
    #[error("the target isn't a path")]
    Target,
    /// The host isn't one, in printable ASCII.
    #[error("the host isn't a valid one")]
    Host,
    /// A field's name isn't a token.
    #[error("header {0}'s name isn't a valid one")]
    Name(usize),
    /// A field's value holds a control character other than a tab, or has
    /// whitespace around it.
    #[error("header {0}'s value isn't a valid one")]
    Value(usize),
    /// A field is one of those written here.
    #[error("header {0} is one that's set for each request")]
    OwnField(usize),
}

/// Writes `head`, for a body framed as `length` says, up to where the body
/// begins.
///
/// A request with no body says so with `Content-Length: 0` where its method
/// gives a body a meaning (RFC 9110 §8.6), as Fetch has it for `POST` and
/// `PUT`, and Node and Bun for `PATCH` too.
///
/// # Errors
///
/// Fails, having written nothing, where a part of `head` could end its line,
/// or would be read as another part.
pub fn encode_head(head: &RequestHead<'_>, length: BodyLength) -> Result<Vec<u8>, RequestFault> {
    check(head)?;
    let mut bytes = Vec::new();
    for part in [
        head.method,
        " ",
        head.target,
        " HTTP/1.1\r\nHost: ",
        head.host,
        "\r\n",
    ] {
        bytes.extend_from_slice(part.as_bytes());
    }
    for field in head.fields {
        for part in [field.name.as_bytes(), b": ", &field.value, b"\r\n"] {
            bytes.extend_from_slice(part);
        }
    }
    let length = match length {
        BodyLength::None if !matches!(head.method, "POST" | "PUT" | "PATCH") => None,
        BodyLength::None => Some(0),
        BodyLength::Known(length) => Some(length),
        BodyLength::Chunked => {
            bytes.extend_from_slice(b"Transfer-Encoding: chunked\r\n");
            None
        }
    };
    if let Some(length) = length {
        bytes.extend_from_slice(format!("Content-Length: {length}\r\n").as_bytes());
    }
    bytes.extend_from_slice(b"Connection: close\r\n\r\n");
    Ok(bytes)
}

/// Checks each part of `head`, whatever has checked it before.
fn check(head: &RequestHead<'_>) -> Result<(), RequestFault> {
    if !is_token(head.method.as_bytes()) {
        return Err(RequestFault::Method);
    }
    if head.method.eq_ignore_ascii_case("CONNECT") {
        return Err(RequestFault::Connect);
    }
    // a fragment is never sent
    if !head.target.starts_with('/') || !is_printable_without(head.target, b"#") {
        return Err(RequestFault::Target);
    }
    // each of these would end the host, or begin it after a user's name
    if head.host.is_empty() || !is_printable_without(head.host, b"/?#@\\") {
        return Err(RequestFault::Host);
    }
    for (index, field) in head.fields.iter().enumerate() {
        if !is_token(field.name.as_bytes()) {
            return Err(RequestFault::Name(index));
        }
        if OWN_FIELDS
            .iter()
            .any(|own| field.name.eq_ignore_ascii_case(own))
        {
            return Err(RequestFault::OwnField(index));
        }
        let ends = [field.value.first(), field.value.last()];
        if ends.into_iter().flatten().copied().any(is_blank)
            || !field.value.iter().copied().all(is_text)
        {
            return Err(RequestFault::Value(index));
        }
    }
    Ok(())
}

/// Whether `text` is printable ASCII with no space and none of `without`.
fn is_printable_without(text: &str, without: &[u8]) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_graphic() && !without.contains(&byte))
}
