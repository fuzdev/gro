//! One request and its response over a connection.

#[cfg(test)]
mod interleavings;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::fmt;
use std::future::poll_fn;
use std::io::{self, IoSlice};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::super::code;
use super::body::{BodyDecoder, BodyFault};
use super::head::{HeadFault, HeadReader, ResponseHead};
use super::request::{BodyLength, RequestFault, RequestHead, encode_head};
use super::waiting::{Clock, WaitLimits};

/// The most bytes one read of a connection takes, and so the most of a body
/// that's held between two pulls of its reader: past them the server waits.
/// Where the request is still being sent, up to twice as much again is read
/// ahead.
pub const READ_SIZE: usize = 64 * 1024;

/// The most interim responses (1xx) before the response itself. None is kept,
/// so the limit isn't for memory: without it a server could send them
/// forever and never respond. It's enough for a `102` every twenty seconds for
/// half an hour.
pub const INTERIM_LIMIT: usize = 100;

/// A request's body, pulled a chunk at a time.
pub trait ChunkSource {
    /// Gives the next chunk, or `None` at the body's end, after which it
    /// isn't polled again. An empty chunk is skipped with no wait between two,
    /// so a source that gives them without end holds the thread.
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>>;
}

/// A [`ChunkSource`] failed. Why is for whoever made it to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceFailed;

/// A request's body.
#[derive(Debug)]
pub enum RequestBody<C> {
    /// There is none.
    None,
    /// These bytes, sent with their length. They're shared, so a caller can keep
    /// them to send again with no copy.
    Bytes(Arc<Vec<u8>>),
    /// What a source gives, sent chunked.
    Chunks(C),
    /// What a source gives, sent with this length, which it's held to.
    Counted(C, usize),
}

/// Why an exchange, or the reading of its response's body, failed.
#[derive(Debug, thiserror::Error)]
pub enum ExchangeError {
    /// The request can't be written, and nothing was sent.
    #[error("the request can't be sent")]
    Request(#[from] RequestFault),
    /// The request's body failed before its end, or its [`RestOfRequest`] was
    /// dropped before it.
    #[error("the request's body failed")]
    Source,
    /// The source of a [`RequestBody::Counted`] gave more than its length, which
    /// isn't sent, or less.
    #[error("{LENGTH_MISMATCH}")]
    Length,
    /// Writing the request failed, and no response came.
    #[error("sending the request failed")]
    Write(#[source] io::Error),
    /// Reading the response failed.
    #[error("reading the response failed")]
    Read(#[source] io::Error),
    /// The response's headers didn't end in this long
    /// ([`WaitLimits::headers`]).
    #[error("the server sent no response headers for {} seconds", .0.as_secs_f64())]
    HeadersTime(Duration),
    /// Nothing of the response's body came in this long ([`WaitLimits::body`]).
    #[error("the server sent none of the body for {} seconds", .0.as_secs_f64())]
    BodyTime(Duration),
    /// The connection closed with no byte of a response.
    #[error("the connection closed with no response")]
    NoResponse,
    /// The connection closed within the response's head, or after an interim
    /// one.
    #[error("the connection closed before the response's headers ended")]
    HeadCut,
    /// The response's head can't be read.
    #[error("the response's head can't be read")]
    Head(#[from] HeadFault),
    /// More than [`INTERIM_LIMIT`] interim responses came.
    #[error("the server sent too many interim responses")]
    Interims,
    /// The server switched protocols (101), which no request asks for.
    #[error("the server switched protocols, which it wasn't asked to")]
    Upgrade,
    /// The response's body can't be read, or was cut short.
    #[error("the response's body can't be read")]
    Body(#[from] BodyFault),
    /// The body was read again after an error of its own.
    #[error("the response's body has already failed")]
    AlreadyFailed,
}

/// What a body that isn't as long as its program said fails with, whenever that's
/// known.
pub const LENGTH_MISMATCH: &str = "the 'content-length' header doesn't match the body's length";

impl ExchangeError {
    /// The system's name for it, where a system call gave it, or a time limit's.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::HeadersTime(_) | Self::BodyTime(_) => Some(code::TIMED_OUT),
            Self::Write(error) | Self::Read(error) => code::of_io(error),
            _ => None,
        }
    }
}

/// A response, its body still to be read.
#[derive(Debug)]
pub struct Response<S, C> {
    /// Its head.
    pub head: ResponseHead,
    /// Its body.
    pub body: ResponseBody<S>,
    /// What is left of the request's body to send, where the server responded
    /// before its end. The caller runs it as a task of its own, or the body
    /// waits for it.
    pub rest: Option<RestOfRequest<S, C>>,
}

/// Sends `request` with `body` over `connection`, and reads the response's
/// head.
///
/// The response is looked for as the body is sent. One that comes first
/// doesn't stop the upload (RFC 9110 §7.5): the rest of it is the response's
/// [`rest`](Response::rest), for its caller to run. What does stop it is a
/// connection that can't be written to any more, whose response is still read
/// where one came, and the response's end, whatever its status: a server that
/// responds in full and then reads on loses the rest of the request, and
/// nothing says so. Interim responses are skipped.
///
/// The connection is used once. It's closed, by being dropped, as this
/// fails, as the response's body ends, or as the response is dropped. It's
/// never shut down for writing before that, since a server can take that for
/// a client that has gone.
///
/// A server that says nothing is waited for as long as `limits` has it, for the
/// head here and for the body as it's read.
///
/// # Errors
///
/// Fails where the request can't be sent, or no head of a response that can
/// be read comes back in time.
pub async fn exchange<S, C>(
    mut connection: S,
    request: &RequestHead<'_>,
    body: RequestBody<C>,
    limits: WaitLimits,
) -> Result<Response<S, C>, ExchangeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    C: ChunkSource,
{
    let has_body = !matches!(body, RequestBody::None);
    let mut upload = Upload::new(request, body)?;
    let mut incoming = Incoming::default();
    let mut reader = HeadReader::default();
    let mut interims = 0;
    let mut sending = Sending::Going;
    let mut clock = Clock::default();
    let head = poll_fn(|cx| {
        loop {
            // read before each write, so a response is seen however fast the
            // server takes the body
            while let Poll::Ready(filled) = incoming.poll_fill(&mut connection, cx) {
                let error = match filled {
                    Ok(true) => {
                        let before = interims;
                        if let Some(head) = incoming.read_head(&mut reader, &mut interims)? {
                            return Poll::Ready(Ok(head));
                        }
                        if interims > before {
                            clock.restart();
                        }
                        continue;
                    }
                    Ok(false) if incoming.is_untouched => ExchangeError::NoResponse,
                    Ok(false) => ExchangeError::HeadCut,
                    Err(error) => ExchangeError::Read(error),
                };
                // a write that failed first is why no response came
                return Poll::Ready(Err(match std::mem::replace(&mut sending, Sending::Sent) {
                    Sending::Failed(write) => ExchangeError::Write(why_unwritten(write, error)),
                    Sending::Going | Sending::Sent => error,
                }));
            }
            if matches!(sending, Sending::Going) {
                if let Poll::Ready(stepped) = upload.poll_step(&mut connection, cx) {
                    match stepped {
                        Ok(true) => sending = Sending::Sent,
                        Ok(false) => {}
                        Err(UploadError::Source) => return Poll::Ready(Err(ExchangeError::Source)),
                        Err(UploadError::Length) => return Poll::Ready(Err(ExchangeError::Length)),
                        Err(UploadError::Write(error)) => sending = Sending::Failed(error),
                    }
                    clock.restart();
                    continue;
                }
                if upload.awaits_source() {
                    clock.restart();
                    return Poll::Pending;
                }
            }
            ready!(clock.poll(limits.headers, cx));
            return Poll::Ready(Err(ExchangeError::HeadersTime(limits.headers)));
        }
    })
    .await?;
    let decoder = BodyDecoder::new(request.method == "HEAD", &head)?;
    clock.restart();
    let state = BodyState::new(connection, incoming, decoder, clock, limits.body);
    let goes_on = has_body && matches!(sending, Sending::Going);
    let (reader, rest) = if goes_on && matches!(state, BodyState::Open { .. }) {
        let handoff = Arc::new(Handoff::default());
        let rest = RestOfRequest {
            upload,
            state: Some(state),
            handoff: Arc::clone(&handoff),
        };
        (Reader::Handed(handoff), Some(rest))
    } else {
        (Reader::Own(state), None)
    };
    Ok(Response {
        head,
        body: ResponseBody(reader),
        rest,
    })
}

/// How far the request has been sent.
enum Sending {
    /// Not whole yet.
    Going,
    /// Whole.
    Sent,
    /// As far as the connection took it.
    Failed(io::Error),
}

/// Why `write` failed: what the read after it says, where the write was told
/// only that the connection had closed, as one the helper relays is of every end.
fn why_unwritten(write: io::Error, read: ExchangeError) -> io::Error {
    match read {
        ExchangeError::Read(read) if write.raw_os_error() == Some(libc::EPIPE) => read,
        _ => write,
    }
}

/// Why an upload stopped.
enum UploadError {
    Source,
    Length,
    Write(io::Error),
}

/// A piece of a request.
enum Part {
    Fixed(&'static [u8]),
    Owned(Vec<u8>),
    Shared(Arc<Vec<u8>>),
}

impl Part {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Fixed(bytes) => bytes,
            Self::Owned(bytes) => bytes,
            Self::Shared(bytes) => bytes,
        }
    }
}

/// A request being written.
struct Upload<C> {
    /// What is to be written next. The first part is never empty: one that is
    /// goes with the part before it.
    parts: VecDeque<Part>,
    /// How much of the first part has been.
    written: usize,
    /// Where the rest of the body comes from.
    chunks: Option<C>,
    /// How much more of it there's to be, or `None` where it's sent chunked.
    left: Option<usize>,
    /// Whether the connection may hold bytes it was given.
    unflushed: bool,
}

impl<C: ChunkSource> Upload<C> {
    fn new(request: &RequestHead<'_>, body: RequestBody<C>) -> Result<Self, RequestFault> {
        let mut left = None;
        let (length, bytes, chunks) = match body {
            RequestBody::None => (BodyLength::None, None, None),
            RequestBody::Bytes(bytes) => (BodyLength::Known(bytes.len()), Some(bytes), None),
            RequestBody::Chunks(chunks) => (BodyLength::Chunked, None, Some(chunks)),
            RequestBody::Counted(chunks, length) => {
                left = Some(length);
                (BodyLength::Known(length), None, Some(chunks))
            }
        };
        let mut parts = VecDeque::from([Part::Owned(encode_head(request, length)?)]);
        parts.extend(bytes.map(Part::Shared));
        Ok(Self {
            parts,
            written: 0,
            chunks,
            left,
            unflushed: true,
        })
    }

    /// Writes once, or pulls the body's next chunk, giving whether that was
    /// the last of the request, which is then flushed too.
    fn poll_step<S: AsyncWrite + Unpin>(
        &mut self,
        connection: &mut S,
        cx: &mut Context<'_>,
    ) -> Poll<Result<bool, UploadError>> {
        if self.parts.is_empty()
            && let Some(chunks) = &mut self.chunks
        {
            match chunks.poll_chunk(cx) {
                Poll::Ready(Some(Ok(chunk))) => self.push_chunk(chunk)?,
                Poll::Ready(Some(Err(SourceFailed))) => {
                    return Poll::Ready(Err(UploadError::Source));
                }
                Poll::Ready(None) => {
                    self.chunks = None;
                    match self.left {
                        None => self.parts.push_back(Part::Fixed(b"0\r\n\r\n")),
                        Some(0) => {}
                        Some(_) => return Poll::Ready(Err(UploadError::Length)),
                    }
                }
                // the server gets what came before a chunk that is slow
                Poll::Pending => {
                    ready!(self.poll_flush(connection, cx))?;
                    return Poll::Pending;
                }
            }
            return Poll::Ready(Ok(false));
        }
        if !self.parts.is_empty() {
            ready!(self.poll_write(connection, cx))?;
        }
        if !self.parts.is_empty() || self.chunks.is_some() {
            return Poll::Ready(Ok(false));
        }
        ready!(self.poll_flush(connection, cx))?;
        Poll::Ready(Ok(true))
    }

    /// Whether a step that waited waits for the source, the connection having
    /// all there is to send.
    fn awaits_source(&self) -> bool {
        self.parts.is_empty() && self.chunks.is_some() && !self.unflushed
    }

    /// Writes once of what is to be written, which isn't nothing.
    fn poll_write<S: AsyncWrite + Unpin>(
        &mut self,
        connection: &mut S,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), UploadError>> {
        // together, so a small body or chunk leaves in one packet with what
        // frames it
        let mut slices = [IoSlice::new(&[]); 3];
        for (index, (slice, part)) in slices.iter_mut().zip(&self.parts).enumerate() {
            let written = if index == 0 { self.written } else { 0 };
            *slice = IoSlice::new(&part.bytes()[written..]);
        }
        let count = slices.len().min(self.parts.len());
        let written = ready!(Pin::new(connection).poll_write_vectored(cx, &slices[..count]))
            .map_err(UploadError::Write)?;
        if written == 0 {
            let error = io::ErrorKind::WriteZero.into();
            return Poll::Ready(Err(UploadError::Write(error)));
        }
        self.unflushed = true;
        self.written += written;
        while let Some(part) = self.parts.front()
            && self.written >= part.bytes().len()
        {
            self.written -= part.bytes().len();
            self.parts.pop_front();
        }
        Poll::Ready(Ok(()))
    }

    /// Queues `chunk` in its framing. An empty one is dropped, since a chunk
    /// of no bytes is how the body ends.
    fn push_chunk(&mut self, chunk: Vec<u8>) -> Result<(), UploadError> {
        if chunk.is_empty() {
            return Ok(());
        }
        if let Some(left) = &mut self.left {
            // past the length, a server reads another request
            *left = left.checked_sub(chunk.len()).ok_or(UploadError::Length)?;
            self.parts.push_back(Part::Owned(chunk));
            return Ok(());
        }
        let size = format!("{:x}\r\n", chunk.len()).into_bytes();
        self.parts
            .extend([Part::Owned(size), Part::Owned(chunk), Part::Fixed(b"\r\n")]);
        Ok(())
    }

    fn poll_flush<S: AsyncWrite + Unpin>(
        &mut self,
        connection: &mut S,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), UploadError>> {
        if self.unflushed {
            ready!(Pin::new(connection).poll_flush(cx)).map_err(UploadError::Write)?;
            self.unflushed = false;
        }
        Poll::Ready(Ok(()))
    }
}

/// What has been read of a connection and not used.
struct Incoming {
    buffer: Box<[u8]>,
    /// The part of `buffer` that is still to be used.
    start: usize,
    end: usize,
    /// Whether nothing was ever read.
    is_untouched: bool,
}

impl Default for Incoming {
    fn default() -> Self {
        Self {
            buffer: vec![0; READ_SIZE].into(),
            start: 0,
            end: 0,
            is_untouched: true,
        }
    }
}

impl Incoming {
    /// Reads once, unless there are bytes still to be used, giving `false`
    /// where the connection has closed.
    fn poll_fill<S: AsyncRead + Unpin>(
        &mut self,
        connection: &mut S,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<bool>> {
        if self.start == self.end {
            let mut buffer = ReadBuf::new(&mut self.buffer);
            ready!(Pin::new(connection).poll_read(cx, &mut buffer))?;
            (self.start, self.end) = (0, buffer.filled().len());
            self.is_untouched &= self.end == 0;
        }
        Poll::Ready(Ok(self.start < self.end))
    }

    /// Hands what is still to be used to `take`, which leaves what it doesn't
    /// use.
    fn take<R>(&mut self, take: impl FnOnce(&mut &[u8]) -> R) -> R {
        let mut rest = &self.buffer[self.start..self.end];
        let result = take(&mut rest);
        self.start = self.end - rest.len();
        result
    }

    /// Reads the response's head, past the interim ones, or gives `None`
    /// where it goes on.
    fn read_head(
        &mut self,
        reader: &mut HeadReader,
        interims: &mut usize,
    ) -> Result<Option<ResponseHead>, ExchangeError> {
        while let Some(head) = self.take(|rest| reader.read(rest))? {
            match head.status {
                101 => return Err(ExchangeError::Upgrade),
                100..=199 if *interims == INTERIM_LIMIT => return Err(ExchangeError::Interims),
                100..=199 => *interims += 1,
                _ => return Ok(Some(head)),
            }
        }
        Ok(None)
    }
}

/// The rest of a request whose response came before its end: a task that sends
/// it, and ends once it's sent, the connection takes no more of it, or the
/// response's body ends, fails, or is dropped.
///
/// It has the connection until then, and so reads the response's body for the
/// [`ResponseBody`], at least [`READ_SIZE`] bytes ahead of it where as many
/// have come: that's how it learns that the response has ended where nobody
/// reads it. A body nobody reads therefore holds back no upload, unless the
/// server waits for it to be read. Nobody sees the end of a longer one, so
/// where the server takes no more of the request either, this waits for as
/// long as the server does. While there's room for more of the body, a server
/// that for [`WaitLimits::body`] sends none of it, and takes none of the
/// request, ends this.
///
/// A dropped body closes the connection as this is next polled. Dropped
/// before its own end, this closes it at once, and the body fails.
#[must_use = "the rest of the request is sent only as this is polled"]
pub struct RestOfRequest<S, C> {
    upload: Upload<C>,
    /// `None` once it's handed over.
    state: Option<BodyState<S>>,
    handoff: Arc<Handoff<S>>,
}

/// Nothing in it is pinned.
impl<S, C> Unpin for RestOfRequest<S, C> {}

impl<S, C> fmt::Debug for RestOfRequest<S, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RestOfRequest").finish_non_exhaustive()
    }
}

impl<S, C> Future for RestOfRequest<S, C>
where
    S: AsyncRead + AsyncWrite + Unpin,
    C: ChunkSource,
{
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        while let Some(state) = &mut this.state {
            let Some(has_room) = this.handoff.wait_as_sender(cx.waker()) else {
                this.state = None;
                break;
            };
            if has_room {
                match state.poll_chunk(cx) {
                    // again, until the connection has no more or there's no
                    // room: only those two have this woken for what comes next
                    Poll::Ready(Ok(Some(data))) => {
                        this.handoff.give(data);
                        continue;
                    }
                    Poll::Ready(Err(error)) => *state = BodyState::Faulted(error),
                    Poll::Ready(Ok(None)) | Poll::Pending => {}
                }
            }
            let BodyState::Open {
                connection, clock, ..
            } = state
            else {
                this.hand_over();
                break;
            };
            match ready!(this.upload.poll_step(connection, cx)) {
                // a server that takes the request is no silent one
                Ok(false) => clock.restart(),
                // the response says what a write that failed means
                Ok(true) | Err(UploadError::Write(_)) => this.hand_over(),
                Err(UploadError::Source) => {
                    *state = BodyState::Faulted(ExchangeError::Source);
                    this.hand_over();
                }
                Err(UploadError::Length) => {
                    *state = BodyState::Faulted(ExchangeError::Length);
                    this.hand_over();
                }
            }
        }
        Poll::Ready(())
    }
}

impl<S, C> RestOfRequest<S, C> {
    /// Gives the body back to its reader, which reads the connection itself
    /// from then on.
    fn hand_over(&mut self) {
        if let Some(state) = self.state.take() {
            self.handoff.hand_over(state);
        }
    }
}

impl<S, C> Drop for RestOfRequest<S, C> {
    fn drop(&mut self) {
        if let Some(state) = &mut self.state {
            *state = BodyState::Faulted(ExchangeError::Source);
            self.hand_over();
        }
    }
}

/// What a [`RestOfRequest`] and its response's body pass each other. It's
/// locked only to move values: what wakes a task or closes the connection
/// does it after.
struct Handoff<S>(Mutex<Handed<S>>);

struct Handed<S> {
    /// What was read ahead of the body's reader, less than twice
    /// [`READ_SIZE`].
    ahead: Vec<u8>,
    /// The body after `ahead`, once the request is done with.
    state: Option<BodyState<S>>,
    /// Whether the body was dropped.
    is_unread: bool,
    /// Wakes the body's reader.
    reader: Option<Waker>,
    /// Wakes the request's sender.
    sender: Option<Waker>,
}

impl<S> Default for Handoff<S> {
    fn default() -> Self {
        Self(Mutex::new(Handed {
            ahead: Vec::new(),
            state: None,
            is_unread: false,
            reader: None,
            sender: None,
        }))
    }
}

impl<S> Handoff<S> {
    fn lock(&self) -> MutexGuard<'_, Handed<S>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has `waker` woken as the reader takes what is ahead of it or is
    /// dropped, giving whether there's room for more, or `None` where it was.
    fn wait_as_sender(&self, waker: &Waker) -> Option<bool> {
        let waker = waker.clone();
        let (found, _replaced) = {
            let mut handed = self.lock();
            let has_room = handed.ahead.len() < READ_SIZE;
            let found = (!handed.is_unread).then_some(has_room);
            (found, handed.sender.replace(waker))
        };
        found
    }

    /// Puts `data` after what is ahead of the reader.
    fn give(&self, data: Vec<u8>) {
        let reader = {
            let mut handed = self.lock();
            if handed.ahead.is_empty() {
                handed.ahead = data;
            } else {
                handed.ahead.extend_from_slice(&data);
            }
            handed.reader.take()
        };
        wake(reader);
    }

    /// Leaves the reader `state`, or drops it where there's no reader.
    fn hand_over(&self, state: BodyState<S>) {
        let mut state = Some(state);
        let reader = {
            let mut handed = self.lock();
            if !handed.is_unread {
                handed.state = state.take();
            }
            handed.reader.take()
        };
        drop(state);
        wake(reader);
    }

    /// Takes what is next for the reader, or has `waker` woken as it comes.
    fn take(&self, waker: &Waker) -> Option<Taken<S>> {
        let waker = waker.clone();
        let (taken, sender, _replaced) = {
            let mut handed = self.lock();
            if !handed.ahead.is_empty() {
                let count = handed.ahead.len().min(READ_SIZE);
                let left = handed.ahead.split_off(count);
                let data = std::mem::replace(&mut handed.ahead, left);
                (Some(Taken::Data(data)), handed.sender.take(), None)
            } else if let Some(state) = handed.state.take() {
                (Some(Taken::State(state)), None, None)
            } else {
                (None, None, handed.reader.replace(waker))
            }
        };
        wake(sender);
        taken
    }

    /// Says that nobody reads the body any more.
    fn leave(&self) {
        let (state, sender) = {
            let mut handed = self.lock();
            handed.is_unread = true;
            (handed.state.take(), handed.sender.take())
        };
        drop(state);
        wake(sender);
    }
}

fn wake(waker: Option<Waker>) {
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// What the reader finds in a [`Handoff`].
enum Taken<S> {
    /// The body's next bytes.
    Data(Vec<u8>),
    /// The rest of the body, to be read from now on without the handoff.
    State(BodyState<S>),
}

/// A response's body, which reads its connection only as it's pulled, so a
/// slow reader holds the server back.
pub struct ResponseBody<S>(Reader<S>);

enum Reader<S> {
    /// It has the connection.
    Own(BodyState<S>),
    /// A [`RestOfRequest`] has it.
    Handed(Arc<Handoff<S>>),
}

impl<S> Drop for ResponseBody<S> {
    fn drop(&mut self) {
        if let Reader::Handed(handoff) = &self.0 {
            handoff.leave();
        }
    }
}

enum BodyState<S> {
    /// There is more to read.
    Open {
        connection: S,
        incoming: Incoming,
        decoder: BodyDecoder,
        clock: Clock,
        /// How long the server may send none of it.
        limit: Duration,
    },
    /// It was read to its end.
    Ended,
    /// It failed after what came last, which the next pull says.
    Faulted(ExchangeError),
    /// It failed, and that was said.
    Failed,
}

impl<S> fmt::Debug for ResponseBody<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseBody").finish_non_exhaustive()
    }
}

impl<S: AsyncRead + Unpin> ResponseBody<S> {
    /// Gives the body's next bytes, never none of them and at most
    /// [`READ_SIZE`], or `None` at its end. Bytes that were read before a
    /// failure, the request's included, are given before it. A pull that's
    /// dropped loses nothing.
    ///
    /// # Errors
    ///
    /// Fails where the body can't be read, ends short of what the server
    /// said, or takes too long to go on, and from then on.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>, ExchangeError> {
        if let Reader::Own(state) = &mut self.0 {
            // the time since the last pull wasn't the server's
            state.restart_clock();
        }
        poll_fn(|cx| self.poll_chunk(cx)).await
    }

    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Result<Option<Vec<u8>>, ExchangeError>> {
        loop {
            let handoff = match &mut self.0 {
                Reader::Own(state) => return state.poll_chunk(cx),
                Reader::Handed(handoff) => handoff,
            };
            match handoff.take(cx.waker()) {
                None => return Poll::Pending,
                Some(Taken::Data(data)) => return Poll::Ready(Ok(Some(data))),
                Some(Taken::State(mut state)) => {
                    state.restart_clock();
                    self.0 = Reader::Own(state);
                }
            }
        }
    }
}

impl<S: AsyncRead + Unpin> BodyState<S> {
    fn new(
        connection: S,
        incoming: Incoming,
        decoder: BodyDecoder,
        clock: Clock,
        limit: Duration,
    ) -> Self {
        if decoder.is_ended() {
            Self::Ended
        } else {
            Self::Open {
                connection,
                incoming,
                decoder,
                clock,
                limit,
            }
        }
    }

    /// Has the wait for the body's next bytes begin when it's next found to be
    /// one.
    const fn restart_clock(&mut self) {
        if let Self::Open { clock, .. } = self {
            clock.restart();
        }
    }

    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Result<Option<Vec<u8>>, ExchangeError>> {
        loop {
            let (connection, incoming, decoder, clock, limit) = match self {
                Self::Open {
                    connection,
                    incoming,
                    decoder,
                    clock,
                    limit,
                } => (connection, incoming, decoder, clock, *limit),
                Self::Ended => return Poll::Ready(Ok(None)),
                Self::Faulted(_) | Self::Failed => {
                    let failed = std::mem::replace(self, Self::Failed);
                    return Poll::Ready(Err(match failed {
                        Self::Faulted(error) => error,
                        _ => ExchangeError::AlreadyFailed,
                    }));
                }
            };
            let mut data = Vec::new();
            let Poll::Ready(filled) = incoming.poll_fill(connection, cx) else {
                ready!(clock.poll(limit, cx));
                *self = Self::Failed;
                return Poll::Ready(Err(ExchangeError::BodyTime(limit)));
            };
            let read = match filled {
                Ok(true) => incoming.take(|rest| {
                    data.reserve_exact(rest.len());
                    decoder.decode(rest, &mut data)
                }),
                Ok(false) => decoder.close(),
                Err(error) => {
                    *self = Self::Failed;
                    return Poll::Ready(Err(ExchangeError::Read(error)));
                }
            };
            if !data.is_empty() {
                clock.restart();
            }
            if let Err(fault) = read {
                *self = Self::Faulted(fault.into());
            } else if decoder.is_ended() {
                *self = Self::Ended;
            }
            if !data.is_empty() {
                return Poll::Ready(Ok(Some(data)));
            }
        }
    }
}
