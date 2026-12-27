//! A response's body: how its end is told, and its bytes taken out of their
//! framing as they arrive.

#[cfg(test)]
mod tests;

use std::fmt;

use super::head::{HeadFault, Lines, ResponseHead, parse_field};
use super::{is_blank, is_text, trim, values};

/// The most bytes of a chunk's line, its size, extension, and line end. None
/// is kept, so the limit isn't for memory: without it a server could send one
/// line forever and never a byte of the body.
pub const CHUNK_LINE_LIMIT: usize = 4 * 1024;

/// The most bytes of a chunked body's trailers, what Node allows. They're
/// read to find the body's end, checked as fields, and dropped, since Fetch
/// shows them to nobody.
pub const TRAILER_LIMIT: usize = 16 * 1024;

/// Why a body can't be read, or can't be read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BodyFault {
    /// The head has both `Transfer-Encoding` and `Content-Length`, which two
    /// readers can take for two bodies.
    #[error("the response has both `Transfer-Encoding` and `Content-Length`")]
    CodingAndLength,
    /// `Transfer-Encoding` is anything but one `chunked`.
    #[error("the response's `Transfer-Encoding` isn't `chunked`")]
    Coding,
    /// `Content-Length` isn't a number of digits, or is over `u64`.
    #[error("the response's `Content-Length` isn't a length")]
    Length,
    /// `Content-Length` was given more than once, not each time the same.
    #[error("the response has more than one `Content-Length`")]
    Lengths,
    /// A chunk's line isn't a size in hex and an optional extension, or the
    /// size is over `u64`.
    #[error("a chunk's size can't be read")]
    ChunkLine,
    /// A chunk's line is longer than [`CHUNK_LINE_LIMIT`].
    #[error("a chunk's size line is too long")]
    ChunkLineTooLong,
    /// A chunk's data isn't followed by a line end.
    #[error("a chunk is longer than its size")]
    ChunkEnd,
    /// The trailers can't be read.
    #[error("the body's trailers can't be read")]
    Trailers(#[source] HeadFault),
    /// The connection closed before the body's end.
    #[error("the connection closed before the body's end")]
    Cut,
}

/// Takes a body's bytes out of its framing.
pub struct BodyDecoder(State);

/// What comes next.
enum State {
    /// Nothing: the body is over.
    Ended,
    /// The body, until the connection closes.
    ToClose,
    /// This many bytes of the body, and then its end.
    Length(u64),
    /// The rest of a chunk's line.
    ChunkLine(ChunkLine),
    /// This many bytes of a chunk's data, never zero.
    ChunkData(u64),
    /// A chunk's line end, its carriage return come or not.
    ChunkEnd { returned: bool },
    /// The trailers, the last chunk having come.
    Trailers(Lines),
}

impl fmt::Debug for BodyDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BodyDecoder").finish_non_exhaustive()
    }
}

impl BodyDecoder {
    /// A decoder of the body that follows `head`, the response to a request
    /// whose method is `HEAD` or isn't.
    ///
    /// How a body's end is told (RFC 9112 §6.3), the first that holds:
    ///
    /// 1. The response to a `HEAD`, a 1xx, a 204, and a 304 have no body,
    ///    whatever their fields say, and so those aren't judged.
    /// 2. `Transfer-Encoding: chunked`: by the last chunk. Any other coding is
    ///    refused, since none was asked for and nothing here would undo it. A
    ///    chunked HTTP/1.0 response is read, though its framing is in doubt
    ///    (RFC 9112 §6.1): what the RFC asks for is that the connection close
    ///    after it, and every one does.
    /// 3. `Content-Length`: after that many bytes. A list, or a repeated
    ///    field, is one length where every item is the same text, as Fetch
    ///    compares them.
    /// 4. By the connection's close.
    ///
    /// # Errors
    ///
    /// Fails where the two fields are both there, or either can't be read.
    pub fn new(to_head: bool, head: &ResponseHead) -> Result<Self, BodyFault> {
        if to_head || matches!(head.status, 100..=199 | 204 | 304) {
            return Ok(Self(State::Ended));
        }
        let mut codings = values(&head.fields, "transfer-encoding");
        let lengths = values(&head.fields, "content-length");
        let length = parse_length(lengths);
        let Some(coding) = codings.next() else {
            return Ok(Self(match length? {
                None => State::ToClose,
                Some(0) => State::Ended,
                Some(length) => State::Length(length),
            }));
        };
        if length != Ok(None) {
            return Err(BodyFault::CodingAndLength);
        }
        if codings.next().is_some() || !coding.eq_ignore_ascii_case(b"chunked") {
            return Err(BodyFault::Coding);
        }
        Ok(Self(State::ChunkLine(ChunkLine::default())))
    }

    /// Whether the body is over, so that nothing more need be read.
    pub const fn is_ended(&self) -> bool {
        matches!(self.0, State::Ended)
    }

    /// Takes the body's bytes in `input` onto `data`, up to the body's end,
    /// past which `input` is left.
    ///
    /// # Errors
    ///
    /// Fails at the first byte that breaks the framing, with the bytes before
    /// it already on `data`. The decoder is of no use after.
    pub fn decode(&mut self, input: &mut &[u8], data: &mut Vec<u8>) -> Result<(), BodyFault> {
        while !input.is_empty() {
            match &mut self.0 {
                State::Ended => return Ok(()),
                State::ToClose => {
                    data.extend_from_slice(input);
                    *input = &[];
                }
                State::Length(left) => {
                    take_data(left, input, data);
                    if *left == 0 {
                        self.0 = State::Ended;
                    }
                }
                State::ChunkData(left) => {
                    take_data(left, input, data);
                    if *left == 0 {
                        self.0 = State::ChunkEnd { returned: false };
                    }
                }
                State::ChunkLine(line) => match line.take(next(input))? {
                    None => {}
                    Some(0) => self.0 = State::Trailers(Lines::new(TRAILER_LIMIT)),
                    Some(size) => self.0 = State::ChunkData(size),
                },
                State::ChunkEnd { returned } => match (next(input), *returned) {
                    (b'\r', false) => *returned = true,
                    (b'\n', true) => self.0 = State::ChunkLine(ChunkLine::default()),
                    _ => return Err(BodyFault::ChunkEnd),
                },
                State::Trailers(lines) => {
                    if let Some(line) = lines.take(input).map_err(BodyFault::Trailers)? {
                        if line.is_empty() {
                            self.0 = State::Ended;
                        } else {
                            parse_field(&line).map_err(BodyFault::Trailers)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Ends the body as the connection closes.
    ///
    /// # Errors
    ///
    /// Fails with [`BodyFault::Cut`] where the framing says there was more.
    pub fn close(&mut self) -> Result<(), BodyFault> {
        match self.0 {
            State::Ended | State::ToClose => {
                self.0 = State::Ended;
                Ok(())
            }
            _ => Err(BodyFault::Cut),
        }
    }
}

/// Takes the first byte off `input`, which has one.
const fn next(input: &mut &[u8]) -> u8 {
    let (first, rest) = input.split_at(1);
    *input = rest;
    first[0]
}

/// Moves up to `left` bytes from `input` onto `data`, and takes them from
/// `left`.
fn take_data(left: &mut u64, input: &mut &[u8], data: &mut Vec<u8>) {
    let taken = usize::try_from(*left).map_or(input.len(), |left| left.min(input.len()));
    let (part, rest) = input.split_at(taken);
    data.extend_from_slice(part);
    *input = rest;
    *left -= taken as u64;
}

/// The one length `Content-Length`'s `values` give, or `None` where there are
/// none.
fn parse_length<'a>(values: impl Iterator<Item = &'a [u8]>) -> Result<Option<u64>, BodyFault> {
    let mut items = values
        .flat_map(|value| value.split(|&byte| byte == b','))
        .map(trim);
    let Some(first) = items.next() else {
        return Ok(None);
    };
    if items.any(|item| item != first) {
        return Err(BodyFault::Lengths);
    }
    if first.is_empty() {
        return Err(BodyFault::Length);
    }
    first
        .iter()
        .try_fold(0u64, |length, byte| {
            let digit = char::from(*byte).to_digit(10)?;
            length.checked_mul(10)?.checked_add(digit.into())
        })
        .map(Some)
        .ok_or(BodyFault::Length)
}

/// A chunk's line (RFC 9112 §7.1), read a byte at a time: the size in hex, an
/// extension, which is skipped, and a line end.
///
/// The line end is a carriage return and a line feed, never a lone line feed
/// as in a head, where RFC 9112 §2.2 allows it: servers and proxies that
/// disagree on where a chunk's line ends disagree on what the body is.
#[derive(Default)]
struct ChunkLine {
    /// How many bytes of it have come.
    length: usize,
    /// The size so far, `None` before its first digit.
    size: Option<u64>,
    part: ChunkLinePart,
}

#[derive(Default, Clone, Copy)]
enum ChunkLinePart {
    #[default]
    Size,
    /// The whitespace a recipient has to allow before an extension.
    Blank,
    Extension,
    /// The line feed after the carriage return.
    LineFeed,
}

impl ChunkLine {
    /// Takes the next byte, giving the chunk's size where it ends the line.
    fn take(&mut self, byte: u8) -> Result<Option<u64>, BodyFault> {
        self.length += 1;
        if self.length > CHUNK_LINE_LIMIT {
            return Err(BodyFault::ChunkLineTooLong);
        }
        if matches!(self.part, ChunkLinePart::Size)
            && let Some(digit) = char::from(byte).to_digit(16)
        {
            let size = self.size.unwrap_or(0).checked_mul(16);
            self.size = Some(size.ok_or(BodyFault::ChunkLine)? | u64::from(digit));
            return Ok(None);
        }
        let Some(size) = self.size else {
            return Err(BodyFault::ChunkLine);
        };
        self.part = match (self.part, byte) {
            (ChunkLinePart::LineFeed, b'\n') => return Ok(Some(size)),
            (ChunkLinePart::Size | ChunkLinePart::Extension, b'\r') => ChunkLinePart::LineFeed,
            (ChunkLinePart::Size | ChunkLinePart::Blank, b';') => ChunkLinePart::Extension,
            (ChunkLinePart::Size | ChunkLinePart::Blank, _) if is_blank(byte) => {
                ChunkLinePart::Blank
            }
            (ChunkLinePart::Extension, _) if is_text(byte) => ChunkLinePart::Extension,
            _ => return Err(BodyFault::ChunkLine),
        };
        Ok(None)
    }
}
