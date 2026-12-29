//! The content codings of a response's body ([`Codings`]), undone as its
//! program reads it.
//!
//! This runs in the run's own process, over whatever connection the body comes
//! by, so the helper of a boxed run relays bytes it never decodes.
//!
//! Every body here is hostile. What a read gives is at most [`READ_SIZE`] bytes,
//! however far those that came would expand, and nothing more is decoded, or taken
//! from the connection, until the next. Gzip and deflate decode no more than about
//! a window past what's given, and brotli fills its whole window first. So a body
//! that expands without end costs what's read of it and those windows, and a read
//! of a whole one meets that read's own limit. What's kept between two reads is a
//! coding's window and at most [`READ_SIZE`] bytes still to be decoded, for each
//! of at most [`CODINGS_LIMIT`] codings: 32 KiB for gzip and deflate, and up to
//! 16 MiB for brotli, whose larger windows aren't in its standard and are refused.
//!
//! What's decoded is given as it comes, before a check that's at its end, so a
//! body that turns out corrupt or cut fails after some of it was given, and never
//! ends as a whole one does. A corrupt one can fail before all that was good is
//! given: what the failing step decoded, a window or less for brotli, is dropped,
//! which depends on how the bytes came. Bare deflate checks nothing it decodes
//! to, so a change to it can read as another whole body, as it can in brotli.
//! Where the connection is what cut it, its error is what the read fails with.

#[cfg(test)]
mod tests;

use std::fmt;
use std::pin::Pin;

use brotli::enc::StandardAlloc;
use brotli::{BrotliDecompressStream, BrotliResult, BrotliState};
use flate2::{Crc, Decompress, FlushDecompress, Status};

use super::http1::Field;
use super::http1::exchange::READ_SIZE;
use crate::error_chain::with_causes;
use crate::host::body::{BodySource, FaultCause, Pulled, SourceFault};

/// What a request says it takes, each coding that's decoded and no other. It's
/// the same for every run and both schemes, so it tells a server nothing of who
/// asks.
pub const ACCEPTED: &str = "gzip, deflate, br";

/// The most codings a response lists, where Node takes five, since each one's
/// window is kept, and each can expand what the one before it did.
pub const CODINGS_LIMIT: usize = 2;

/// About what inflating keeps: its window and its tables.
const INFLATE_HELD: usize = 44 * 1024;

/// A coding that's decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coding {
    Gzip,
    /// zlib's format, or deflate's bare one, which some servers send by the name.
    Deflate,
    Brotli,
}

impl Coding {
    /// The coding `name` names, in any case.
    fn of(name: &[u8]) -> Option<Self> {
        let is = |known: &str| name.eq_ignore_ascii_case(known.as_bytes());
        if is("gzip") || is("x-gzip") {
            Some(Self::Gzip)
        } else if is("deflate") {
            Some(Self::Deflate)
        } else if is("br") {
            Some(Self::Brotli)
        } else {
            None
        }
    }
}

impl fmt::Display for Coding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gzip => "gzip",
            Self::Deflate => "deflate",
            Self::Brotli => "brotli",
        })
    }
}

/// A response lists more than [`CODINGS_LIMIT`] codings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the response's content-encoding lists more than {CODINGS_LIMIT} codings")]
pub struct TooManyCodings;

/// Why a body can't be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CodingFault {
    /// It isn't in the coding its response says, or fails that coding's check.
    #[error("it isn't valid {0}")]
    Invalid(Coding),
    /// It ended, by its response's own account, before the coding's end.
    #[error("it ended before its {0} did")]
    Cut(Coding),
}

/// A body that can't be decoded.
#[derive(Debug, thiserror::Error)]
#[error("the response's body can't be decoded")]
struct Undecoded(#[source] CodingFault);

/// The codings of a body, in the order they were applied. None where the
/// response lists none, or one that isn't decoded: its program is given the bytes
/// as they came, and the header that says what they are.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Codings(Vec<Coding>);

impl Codings {
    /// The codings the `Content-Encoding`s among `fields` list, several joined as
    /// `Headers` joins them.
    ///
    /// # Errors
    ///
    /// Fails for more than [`CODINGS_LIMIT`], those that aren't decoded counted.
    pub fn of(fields: &[Field]) -> Result<Self, TooManyCodings> {
        let names: Vec<&[u8]> = fields
            .iter()
            .filter(|field| field.name.eq_ignore_ascii_case("content-encoding"))
            .flat_map(|field| field.value.split(|byte| *byte == b','))
            .take(CODINGS_LIMIT + 1)
            .collect();
        if names.len() > CODINGS_LIMIT {
            return Err(TooManyCodings);
        }
        let codings: Option<_> = names
            .into_iter()
            .map(|name| Coding::of(name.trim_ascii()))
            .collect();
        Ok(Self(codings.unwrap_or_default()))
    }

    /// What `source` gives, decoded.
    pub fn decode(self, source: impl BodySource + 'static) -> Box<dyn BodySource> {
        if self.0.is_empty() {
            return Box::new(source);
        }
        // the last applied is the first undone
        let stages = self.0.into_iter().rev().map(Stage::new).collect();
        Box::new(Decoded { source, stages })
    }
}

/// A body whose codings are undone as it's pulled.
struct Decoded<S> {
    source: S,
    /// Never none, from the one that takes the source's bytes to the one that
    /// gives the program's.
    stages: Vec<Stage>,
}

impl<S: BodySource> BodySource for Decoded<S> {
    fn pull(&mut self) -> Pin<Box<dyn Future<Output = Pulled> + Send + '_>> {
        Box::pin(async {
            let fault = |fault| SourceFault {
                message: with_causes(&Undecoded(fault)),
                cause: FaultCause::None,
            };
            let mut at = self.stages.len() - 1;
            loop {
                // a little that came can be much to decode before any of it is
                // the program's, which leaves the event loop its turns
                tokio::task::coop::consume_budget().await;
                let decoded = self.stages[at].decode().map_err(fault)?;
                if !decoded.is_empty() {
                    at += 1;
                    match self.stages.get_mut(at) {
                        Some(stage) => stage.fill(decoded),
                        None => return Ok(Some(decoded)),
                    }
                } else if at > 0 {
                    at -= 1;
                } else if let Some(chunk) = self.source.pull().await? {
                    self.stages[0].fill(chunk);
                } else {
                    // each has decoded all it was given, or `at` isn't 0
                    for stage in &self.stages {
                        stage.end().map_err(fault)?;
                    }
                    return Ok(None);
                }
            }
        })
    }

    fn held(&self) -> usize {
        let stages: usize = self.stages.iter().map(Stage::held).sum();
        self.source.held() + stages
    }
}

/// One coding being undone.
struct Stage {
    coding: Coding,
    decoder: Decoder,
    /// What it was given last.
    input: Vec<u8>,
    /// How much of `input` it has decoded.
    taken: usize,
}

impl Stage {
    const fn new(coding: Coding) -> Self {
        Self {
            coding,
            decoder: Decoder::Unstarted,
            input: Vec::new(),
            taken: 0,
        }
    }

    /// Gives it `input`, once it has decoded all it had.
    fn fill(&mut self, input: Vec<u8>) {
        debug_assert!(self.input.is_empty(), "what's still to decode was dropped");
        self.input = input;
    }

    /// Decodes at most [`READ_SIZE`] bytes, none only once it has decoded all it
    /// was given.
    fn decode(&mut self) -> Result<Vec<u8>, CodingFault> {
        let mut output = vec![0; READ_SIZE];
        let mut written = 0;
        while written == 0 {
            let input = &self.input[self.taken..];
            let step = self.decoder.step(self.coding, input, &mut output);
            match step.map_err(|Invalid| CodingFault::Invalid(self.coding))? {
                Step::Went { read, wrote } => {
                    self.taken += read;
                    written = wrote;
                }
                Step::Starved => break,
            }
        }
        if self.taken == self.input.len() {
            self.input = Vec::new();
            self.taken = 0;
        }
        output.truncate(written);
        output.shrink_to_fit();
        Ok(output)
    }

    /// Whether what it was given ends where the coding does. No bytes at all are
    /// an empty body, which servers send with the header left on.
    const fn end(&self) -> Result<(), CodingFault> {
        match &self.decoder {
            Decoder::Unstarted | Decoder::Ended => Ok(()),
            Decoder::Gzip(gunzip) if gunzip.is_between_members() => Ok(()),
            Decoder::Gzip(_) | Decoder::Inflate(_) | Decoder::Brotli(_) => {
                Err(CodingFault::Cut(self.coding))
            }
        }
    }

    fn held(&self) -> usize {
        let state = match &self.decoder {
            Decoder::Unstarted | Decoder::Ended => 0,
            Decoder::Gzip(_) | Decoder::Inflate(_) => INFLATE_HELD,
            Decoder::Brotli(state) => usize::try_from(state.ringbuffer_size).unwrap_or(0),
        };
        self.input.capacity() + state
    }
}

/// What a coding is undone with, made as its first byte comes.
enum Decoder {
    Unstarted,
    Gzip(Box<Gunzip>),
    Inflate(Decompress),
    Brotli(Box<BrotliState<StandardAlloc, StandardAlloc, StandardAlloc>>),
    /// The coding's end came. What follows is dropped, as Node drops it, and
    /// still read, since the connection may fail before the body's end.
    Ended,
}

/// What a step of a decoder did.
enum Step {
    /// It took this much of its input and gave this much output, or went on to
    /// its next part with neither.
    Went { read: usize, wrote: usize },
    /// It has no input left, and nothing more to give without it.
    Starved,
}

/// What a decoder was given isn't in its coding.
struct Invalid;

impl Decoder {
    fn new(coding: Coding, first: u8) -> Self {
        match coding {
            Coding::Gzip => Self::Gzip(Box::default()),
            // zlib's first byte names its method in these bits, 8. A deflate
            // block's has them so only where it's a stored one whose padding isn't
            // zeros, which no encoder is known to write; Node guesses the same
            Coding::Deflate => Self::Inflate(Decompress::new(first & 0xf == 8)),
            Coding::Brotli => Self::Brotli(Box::new(BrotliState::new_strict(
                StandardAlloc::default(),
                StandardAlloc::default(),
                StandardAlloc::default(),
            ))),
        }
    }

    fn step(&mut self, coding: Coding, input: &[u8], output: &mut [u8]) -> Result<Step, Invalid> {
        let (step, is_ended) = match self {
            Self::Unstarted => {
                let Some(first) = input.first() else {
                    return Ok(Step::Starved);
                };
                *self = Self::new(coding, *first);
                return Ok(Step::Went { read: 0, wrote: 0 });
            }
            Self::Ended => return Ok(skip(input)),
            Self::Gzip(gunzip) => return gunzip.step(input, output),
            Self::Inflate(inflate) => step_inflate(inflate, input, output)?,
            Self::Brotli(state) => step_brotli(state, input, output)?,
        };
        if is_ended {
            *self = Self::Ended;
        }
        Ok(step)
    }
}

/// Takes all of `input` and gives nothing.
const fn skip(input: &[u8]) -> Step {
    if input.is_empty() {
        Step::Starved
    } else {
        Step::Went {
            read: input.len(),
            wrote: 0,
        }
    }
}

/// What a decoder that took `read` of `input` and gave `wrote` did, and that it
/// goes on. One that does neither with input to take never would.
const fn went(input: &[u8], read: usize, wrote: usize) -> Result<(Step, bool), Invalid> {
    match (read, wrote) {
        (0, 0) if input.is_empty() => Ok((Step::Starved, false)),
        (0, 0) => Err(Invalid),
        _ => Ok((Step::Went { read, wrote }, false)),
    }
}

/// A step of `inflate`, and whether it was its last.
fn step_inflate(
    inflate: &mut Decompress,
    input: &[u8],
    output: &mut [u8],
) -> Result<(Step, bool), Invalid> {
    let (taken, given) = (inflate.total_in(), inflate.total_out());
    let status = inflate
        .decompress(input, output, FlushDecompress::None)
        .map_err(|_| Invalid)?;
    // each no more than its slice's length
    let since = |now: u64, then: u64| usize::try_from(now - then).unwrap_or(usize::MAX);
    let read = since(inflate.total_in(), taken);
    let wrote = since(inflate.total_out(), given);
    match status {
        Status::StreamEnd => Ok((Step::Went { read, wrote }, true)),
        Status::Ok | Status::BufError => went(input, read, wrote),
    }
}

/// A step of `state`, and whether it was its last.
fn step_brotli(
    state: &mut BrotliState<StandardAlloc, StandardAlloc, StandardAlloc>,
    input: &[u8],
    output: &mut [u8],
) -> Result<(Step, bool), Invalid> {
    let (mut input_left, mut read) = (input.len(), 0);
    let (mut output_left, mut wrote) = (output.len(), 0);
    let result = BrotliDecompressStream(
        &mut input_left,
        &mut read,
        input,
        &mut output_left,
        &mut wrote,
        output,
        &mut 0,
        state,
    );
    match result {
        BrotliResult::ResultSuccess => Ok((Step::Went { read, wrote }, true)),
        BrotliResult::ResultFailure => Err(Invalid),
        BrotliResult::NeedsMoreInput | BrotliResult::NeedsMoreOutput => went(input, read, wrote),
    }
}

/// Undoes gzip (RFC 1952): one member after another, each a deflate stream in a
/// header and a trailer that checks it.
struct Gunzip {
    part: GzipPart,
    inflate: Decompress,
    /// Of the member's header, and then of what it decodes to.
    crc: Crc,
}

/// What comes next.
enum GzipPart {
    Header(GzipHeader),
    Data,
    /// The check and the length of what was decoded, as many of the bytes as have
    /// come.
    Trailer([u8; 8], usize),
    /// Another member, or none.
    Between,
    /// Nothing: a zero came where a member would begin, which pads a file, so
    /// what follows is dropped, as Node drops it.
    Padding,
}

impl Default for Gunzip {
    fn default() -> Self {
        Self {
            part: GzipPart::Header(GzipHeader::default()),
            inflate: Decompress::new(false),
            crc: Crc::new(),
        }
    }
}

impl Gunzip {
    /// Whether a body that ends here is whole.
    const fn is_between_members(&self) -> bool {
        matches!(self.part, GzipPart::Between | GzipPart::Padding)
    }

    fn step(&mut self, input: &[u8], output: &mut [u8]) -> Result<Step, Invalid> {
        let Some(first) = input.first() else {
            // only what's inflated can have more to give
            return if matches!(self.part, GzipPart::Data) {
                self.step_data(input, output)
            } else {
                Ok(Step::Starved)
            };
        };
        match &mut self.part {
            GzipPart::Header(header) => {
                for (index, byte) in input.iter().enumerate() {
                    if header.take(*byte, &mut self.crc)? {
                        self.crc.reset();
                        self.inflate.reset(false);
                        self.part = GzipPart::Data;
                        return Ok(Step::Went {
                            read: index + 1,
                            wrote: 0,
                        });
                    }
                }
                Ok(skip(input))
            }
            GzipPart::Data => self.step_data(input, output),
            GzipPart::Trailer(bytes, count) => {
                let read = input.len().min(bytes.len() - *count);
                bytes[*count..*count + read].copy_from_slice(&input[..read]);
                *count += read;
                if *count == bytes.len() {
                    let [sum, length] = [self.crc.sum(), self.crc.amount()].map(u32::to_le_bytes);
                    if bytes[..4] != sum || bytes[4..] != length {
                        return Err(Invalid);
                    }
                    self.part = GzipPart::Between;
                }
                Ok(Step::Went { read, wrote: 0 })
            }
            GzipPart::Between => {
                self.part = if *first == 0 {
                    GzipPart::Padding
                } else {
                    self.crc.reset();
                    GzipPart::Header(GzipHeader::default())
                };
                Ok(Step::Went { read: 0, wrote: 0 })
            }
            GzipPart::Padding => Ok(skip(input)),
        }
    }

    fn step_data(&mut self, input: &[u8], output: &mut [u8]) -> Result<Step, Invalid> {
        let (step, is_ended) = step_inflate(&mut self.inflate, input, output)?;
        if let Step::Went { wrote, .. } = step {
            self.crc.update(&output[..wrote]);
        }
        if is_ended {
            self.part = GzipPart::Trailer([0; 8], 0);
        }
        Ok(step)
    }
}

/// A gzip member's header, of which nothing is kept but what says how it goes on.
#[derive(Default)]
struct GzipHeader {
    field: HeaderField,
    /// How many of the field's bytes have come.
    count: usize,
    flags: u8,
    /// How long [`HeaderField::Extra`] is.
    extra: u16,
}

/// A part of a header, in order. All but the first are there only where a flag
/// says so.
#[derive(Default, Clone, Copy)]
enum HeaderField {
    /// The magic number, the method, the flags, and what's read by nobody here.
    #[default]
    Fixed,
    ExtraLength,
    Extra,
    /// The file's name, ended by a zero.
    Name,
    /// A comment, ended by a zero.
    Comment,
    /// The low half of the sum of the header so far.
    Check,
}

impl GzipHeader {
    /// The header's first bytes: gzip's magic number, and deflate, the one method
    /// there is.
    const START: [u8; 3] = [0x1f, 0x8b, 8];
    const FIXED_LENGTH: usize = 10;

    /// Takes the next byte, `crc` the sum of those before it, giving whether it
    /// was the last.
    fn take(&mut self, byte: u8, crc: &mut Crc) -> Result<bool, Invalid> {
        let at = self.count;
        self.count += 1;
        let is_field_over = match self.field {
            HeaderField::Fixed => {
                if Self::START.get(at).is_some_and(|start| *start != byte) {
                    return Err(Invalid);
                }
                if at == Self::START.len() {
                    // the rest are reserved, and could say that more follows
                    if byte & 0xe0 != 0 {
                        return Err(Invalid);
                    }
                    self.flags = byte;
                }
                self.count == Self::FIXED_LENGTH
            }
            HeaderField::ExtraLength => {
                self.extra |= u16::from(byte) << (8 * at);
                self.count == 2
            }
            HeaderField::Extra => self.count == usize::from(self.extra),
            HeaderField::Name | HeaderField::Comment => byte == 0,
            HeaderField::Check => {
                if crc.sum().to_le_bytes()[at] != byte {
                    return Err(Invalid);
                }
                // no byte of the sum is part of it
                return Ok(self.count == 2);
            }
        };
        crc.update(&[byte]);
        if !is_field_over {
            return Ok(false);
        }
        self.count = 0;
        Ok(!self.go_on())
    }

    /// Goes on to the next field that's there, giving `false` where none is.
    const fn go_on(&mut self) -> bool {
        loop {
            let (next, is_there) = match self.field {
                HeaderField::Fixed => (HeaderField::ExtraLength, self.flags & 4 != 0),
                HeaderField::ExtraLength => (HeaderField::Extra, self.extra > 0),
                HeaderField::Extra => (HeaderField::Name, self.flags & 8 != 0),
                HeaderField::Name => (HeaderField::Comment, self.flags & 16 != 0),
                HeaderField::Comment => (HeaderField::Check, self.flags & 2 != 0),
                HeaderField::Check => return false,
            };
            self.field = next;
            if is_there {
                return true;
            }
        }
    }
}
