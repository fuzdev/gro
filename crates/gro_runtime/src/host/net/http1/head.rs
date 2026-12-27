//! A response's head: its status line and fields, read as they arrive.

#[cfg(test)]
mod tests;

use std::fmt;
use std::mem;

use super::{Field, is_blank, is_text, is_token, trim};

/// The most bytes of a head, its line ends included.
///
/// Four times what Node takes by default, so a head that works there works
/// here, and small enough that a server can't fill memory with one.
pub const HEAD_LIMIT: usize = 64 * 1024;

/// The most fields of a head. A field takes far more memory than the three
/// bytes a server can send one in, so [`HEAD_LIMIT`] alone would let a head
/// grow to many times its size.
pub const FIELD_COUNT_LIMIT: usize = 1024;

/// Why a head, or a chunked body's trailers, can't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HeadFault {
    /// It's longer than its limit.
    #[error("it's too long")]
    TooLong,
    /// It has more than [`FIELD_COUNT_LIMIT`] fields.
    #[error("it has too many headers")]
    TooManyFields,
    /// Its first line isn't an HTTP/1 status line, with a status of 100 or
    /// more.
    #[error("its first line isn't an HTTP/1 status line")]
    StatusLine,
    /// A carriage return isn't followed by a line feed.
    #[error("a carriage return is alone in a line")]
    LoneCarriageReturn,
    /// A reason phrase or a value holds a control character other than a tab.
    #[error("a control character is in a value")]
    ControlCharacter,
    /// A line begins with whitespace, which once continued the line before.
    #[error("a line begins with whitespace")]
    Folded,
    /// A field's line has no colon.
    #[error("a header has no colon")]
    NoColon,
    /// A field's name isn't a token. Whitespace before the colon is part of
    /// the name, so it's refused here.
    #[error("a header's name isn't a valid one")]
    Name,
}

/// A response's head.
#[derive(Clone, PartialEq, Eq)]
pub struct ResponseHead {
    /// The status, from 100 to 999.
    pub status: u16,
    /// The reason phrase's bytes, empty where there is none.
    pub reason: Box<[u8]>,
    /// The fields, in the order they came, a repeated one kept apart.
    pub fields: Vec<Field>,
}

/// Without the reason phrase, which is any text the server likes.
impl fmt::Debug for ResponseHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseHead")
            .field("status", &self.status)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

/// Lines, taken from bytes that arrive split anywhere, no more than a limit's
/// worth of them.
///
/// A line ends at a line feed, with or without a carriage return before it: a
/// recipient may take a lone line feed (RFC 9112 §2.2), and WPT's responses
/// are written with them.
pub(super) struct Lines {
    /// The line so far.
    line: Vec<u8>,
    /// How many more bytes there may be.
    left: usize,
}

impl Lines {
    pub(super) const fn new(limit: usize) -> Self {
        Self {
            line: Vec::new(),
            left: limit,
        }
    }

    /// Takes the next line off `input`, without its end, or all of `input`
    /// and `None` where the line goes on.
    pub(super) fn take(&mut self, input: &mut &[u8]) -> Result<Option<Vec<u8>>, HeadFault> {
        let end = input.iter().position(|&byte| byte == b'\n');
        let (part, rest) = input.split_at(end.map_or(input.len(), |at| at + 1));
        self.left = self
            .left
            .checked_sub(part.len())
            .ok_or(HeadFault::TooLong)?;
        self.line.extend_from_slice(part);
        *input = rest;
        if end.is_none() {
            return Ok(None);
        }
        let mut line = mem::take(&mut self.line);
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.contains(&b'\r') {
            return Err(HeadFault::LoneCarriageReturn);
        }
        Ok(Some(line))
    }
}

/// Reads one head after another.
pub struct HeadReader {
    lines: Lines,
    /// The head so far, once its status line has come.
    head: Option<ResponseHead>,
}

impl Default for HeadReader {
    fn default() -> Self {
        Self {
            lines: Lines::new(HEAD_LIMIT),
            head: None,
        }
    }
}

impl fmt::Debug for HeadReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeadReader").finish_non_exhaustive()
    }
}

impl HeadReader {
    /// Reads a head off `input`, leaving what follows it, or takes all of
    /// `input` and gives `None` where the head goes on.
    ///
    /// # Errors
    ///
    /// Fails as soon as a line that can't be part of a head ends, or the head
    /// is past a limit. The reader is of no use after.
    pub fn read(&mut self, input: &mut &[u8]) -> Result<Option<ResponseHead>, HeadFault> {
        while let Some(line) = self.lines.take(input)? {
            match &mut self.head {
                None => self.head = Some(parse_status_line(&line)?),
                Some(_) if line.is_empty() => return Ok(mem::take(self).head),
                Some(head) => {
                    if head.fields.len() == FIELD_COUNT_LIMIT {
                        return Err(HeadFault::TooManyFields);
                    }
                    head.fields.push(parse_field(&line)?);
                }
            }
        }
        Ok(None)
    }
}

/// Reads a status line (RFC 9112 §4), giving a head with no fields yet.
///
/// Any minor version of HTTP/1 is read as HTTP/1.1 (RFC 9110 §2.5). The space
/// after the status is optional where no reason follows. A status under 100
/// is refused: Fetch gives 0 to a response that is an error.
fn parse_status_line(line: &[u8]) -> Result<ResponseHead, HeadFault> {
    let Some([minor, b' ', a, b, c, rest @ ..]) = line.strip_prefix(b"HTTP/1.") else {
        return Err(HeadFault::StatusLine);
    };
    if ![minor, a, b, c].into_iter().all(u8::is_ascii_digit) || *a == b'0' {
        return Err(HeadFault::StatusLine);
    }
    let status = [a, b, c]
        .into_iter()
        .fold(0, |status, digit| status * 10 + u16::from(digit - b'0'));
    let reason = match rest {
        [] => rest,
        [b' ', reason @ ..] => reason,
        _ => return Err(HeadFault::StatusLine),
    };
    if !reason.iter().copied().all(is_text) {
        return Err(HeadFault::ControlCharacter);
    }
    Ok(ResponseHead {
        status,
        reason: reason.into(),
        fields: Vec::new(),
    })
}

/// Reads a field's line (RFC 9112 §5), its value without the whitespace
/// around it.
pub(super) fn parse_field(line: &[u8]) -> Result<Field, HeadFault> {
    if line.first().copied().is_some_and(is_blank) {
        return Err(HeadFault::Folded);
    }
    let colon = line
        .iter()
        .position(|&byte| byte == b':')
        .ok_or(HeadFault::NoColon)?;
    let (name, value) = (&line[..colon], trim(&line[colon + 1..]));
    if !is_token(name) {
        return Err(HeadFault::Name);
    }
    if !value.iter().copied().all(is_text) {
        return Err(HeadFault::ControlCharacter);
    }
    Ok(Field {
        // a token is ASCII, so nothing of it is replaced
        name: String::from_utf8_lossy(name).into(),
        value: value.into(),
    })
}
