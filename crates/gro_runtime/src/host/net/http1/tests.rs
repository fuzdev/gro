//! Whole exchanges over a scripted connection: a table of responses, each in
//! one piece and split at every byte, and generated ones, whole and broken.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::future::Future;
use std::io;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::sync::LazyLock;
use std::task::{Context, Poll, Waker};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::runtime::{Builder, EnterGuard, Runtime};

use super::exchange::{ChunkSource, ExchangeError, RequestBody, Response, SourceFailed, exchange};
use super::request::RequestHead;
use super::waiting::WAIT_LIMITS;

/// What a [`Peer`] does as it's read. After the last step it closes.
#[derive(Debug)]
pub(super) enum Step {
    /// Gives these bytes, as many as the read has room for.
    Bytes(Vec<u8>),
    /// Gives these bytes again and again, forever.
    Endless(Vec<u8>),
    /// Has nothing yet, once.
    Stall,
    /// Has nothing until this many bytes have been written.
    Sent(usize),
    /// Has nothing, ever.
    Hang,
    /// Fails.
    Fail(io::ErrorKind),
}

/// What happened to a [`Peer`].
#[derive(Debug, Default)]
pub(super) struct Log {
    /// What was written.
    pub sent: Vec<u8>,
    /// How much of `sent` was flushed.
    pub flushed: usize,
    /// How many writes there were.
    pub writes: usize,
    /// How many bytes were read.
    pub read: usize,
    /// Whether it was dropped.
    pub is_closed: bool,
}

/// A scripted connection.
#[derive(Debug)]
pub(super) struct Peer {
    pub steps: VecDeque<Step>,
    /// The most bytes one write takes.
    pub write_size: usize,
    /// How many bytes are taken before a write fails.
    pub write_limit: usize,
    /// Whether every other write has to wait.
    pub stalls_writes: bool,
    pub has_stalled: bool,
    pub log: Rc<RefCell<Log>>,
    #[expect(dead_code, reason = "it does its work as it's dropped")]
    pub closing: Closing,
}

/// Says in a [`Peer`]'s log that it was dropped.
#[derive(Debug)]
pub(super) struct Closing(Rc<RefCell<Log>>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.borrow_mut().is_closed = true;
    }
}

impl Peer {
    pub(super) fn new(steps: impl IntoIterator<Item = Step>) -> Self {
        let log = Rc::default();
        Self {
            steps: steps.into_iter().collect(),
            write_size: usize::MAX,
            write_limit: usize::MAX,
            stalls_writes: false,
            has_stalled: false,
            closing: Closing(Rc::clone(&log)),
            log,
        }
    }
}

impl AsyncRead for Peer {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let log = Rc::clone(&self.log);
        let mut log = log.borrow_mut();
        match self.steps.front_mut() {
            None => return Poll::Ready(Ok(())),
            Some(Step::Bytes(bytes)) => {
                let count = bytes.len().min(buffer.remaining());
                buffer.put_slice(&bytes[..count]);
                bytes.drain(..count);
                log.read += count;
                if !bytes.is_empty() {
                    return Poll::Ready(Ok(()));
                }
            }
            Some(Step::Endless(bytes)) => {
                while buffer.remaining() > 0 {
                    let count = bytes.len().min(buffer.remaining());
                    buffer.put_slice(&bytes[..count]);
                    bytes.rotate_left(count);
                    log.read += count;
                }
                return Poll::Ready(Ok(()));
            }
            Some(Step::Stall) => {
                self.steps.pop_front();
                return Poll::Pending;
            }
            Some(Step::Sent(count)) => {
                if log.sent.len() < *count {
                    return Poll::Pending;
                }
                self.steps.pop_front();
                drop(log);
                return self.poll_read(&mut Context::from_waker(Waker::noop()), buffer);
            }
            Some(Step::Hang) => return Poll::Pending,
            Some(Step::Fail(kind)) => return Poll::Ready(Err((*kind).into())),
        }
        self.steps.pop_front();
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Peer {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.has_stalled = self.stalls_writes && !self.has_stalled;
        if self.has_stalled {
            return Poll::Pending;
        }
        let mut log = self.log.borrow_mut();
        assert!(!bytes.is_empty(), "a write of nothing");
        let left = self.write_limit - log.sent.len();
        if left == 0 {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        let count = bytes.len().min(self.write_size).min(left);
        log.sent.extend_from_slice(&bytes[..count]);
        log.writes += 1;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut log = self.log.borrow_mut();
        log.flushed = log.sent.len();
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        panic!("the connection was shut down");
    }
}

/// Lets what's polled by hand make its timers, on a runtime that never runs, so
/// none of them goes off.
pub(super) fn timed() -> EnterGuard<'static> {
    static TIMES: LazyLock<Runtime> = LazyLock::new(|| {
        let mut builder = Builder::new_current_thread();
        builder.enable_time().build().unwrap()
    });
    TIMES.enter()
}

/// Polls `future` until it's done, or `None` where it isn't after far more
/// polls than any script here stalls for.
pub(super) fn run_or_hang<F: Future>(future: F) -> Option<F::Output> {
    let _timed = timed();
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    (0..100_000).find_map(|_| match future.as_mut().poll(&mut cx) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    })
}

pub(super) fn run<F: Future>(future: F) -> F::Output {
    run_or_hang(future).expect("it hangs")
}

/// A source of no chunks, for a request that has none.
#[derive(Debug)]
pub(super) struct NoChunks;

impl ChunkSource for NoChunks {
    fn poll_chunk(&mut self, _: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        unreachable!("no request here has it as its body")
    }
}

pub(super) const fn request(method: &str) -> RequestHead<'_> {
    RequestHead {
        method,
        target: "/",
        host: "a.test",
        fields: &[],
    }
}

/// Sends a request with no body.
pub(super) fn ask(method: &str, peer: Peer) -> Result<Response<Peer, NoChunks>, ExchangeError> {
    run(exchange(
        peer,
        &request(method),
        RequestBody::<NoChunks>::None,
        WAIT_LIMITS,
    ))
}

/// What a response comes to, in one line: the status, the reason, the fields,
/// and the body, or what went wrong and what had come before it.
pub(super) fn outcome(method: &str, steps: impl IntoIterator<Item = Step>) -> String {
    let peer = Peer::new(steps);
    let log = Rc::clone(&peer.log);
    let mut response = match ask(method, peer) {
        Ok(response) => response,
        Err(error) => {
            assert!(log.borrow().is_closed);
            return format!("{error:?}");
        }
    };
    let head = &response.head;
    let mut line = format!("{} {}", head.status, head.reason.escape_ascii());
    for field in &head.fields {
        write!(line, " [{}: {}]", field.name, field.value.escape_ascii()).unwrap();
    }
    let mut body = Vec::new();
    let error = loop {
        match run(response.body.chunk()) {
            Ok(Some(data)) => {
                assert!(!data.is_empty());
                body.extend(data);
            }
            Ok(None) => break None,
            Err(error) => break Some(error),
        }
    };
    assert!(log.borrow().is_closed);
    let again = run(response.body.chunk());
    write!(line, " \"{}\"", body.escape_ascii()).unwrap();
    if let Some(error) = error {
        assert!(matches!(again, Err(ExchangeError::AlreadyFailed)));
        write!(line, " {error:?}").unwrap();
    } else {
        assert!(matches!(again, Ok(None)));
    }
    line
}

/// `bytes` in the pieces `cuts` makes of it, the connection having nothing
/// for a while between two.
fn split(bytes: &[u8], cuts: &[usize]) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut start = 0;
    for &cut in cuts.iter().chain([&bytes.len()]) {
        if start < cut {
            steps.push(Step::Bytes(bytes[start..cut].to_vec()));
            steps.push(Step::Stall);
        }
        start = cut;
    }
    steps
}

/// What a `GET` or a `HEAD` gets for each response, all of it and then a
/// close.
#[rustfmt::skip]
const RESPONSES: &[(&str, &str, &str)] = &[
    // the status line
    ("GET", "HTTP/1.1 200 OK\r\n\r\nx", r#"200 OK "x""#),
    ("GET", "HTTP/1.1 200 Not at all: \tOK \r\n\r\n", r#"200 Not at all: \tOK  """#),
    ("GET", "HTTP/1.1 200\r\n\r\nx", r#"200  "x""#),
    ("GET", "HTTP/1.1 200 \r\n\r\nx", r#"200  "x""#),
    ("GET", "HTTP/1.0 200 OK\r\n\r\nx", r#"200 OK "x""#),
    ("GET", "HTTP/1.9 200 OK\r\n\r\nx", r#"200 OK "x""#),
    ("GET", "HTTP/1.1 999 \r\n\r\n", r#"999  """#),
    ("GET", "HTTP/1.1 600 \r\n\r\n", r#"600  """#),
    ("GET", "HTTP/1.1 099 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 000 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 99 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 1000 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 0200 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 -20 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 2x0 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 20x \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 200OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 200\tOK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1  200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1\t200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 \r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.10 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.x 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/0.9 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/2.0 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/2 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "http/1.1 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", " HTTP/1.1 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "\r\nHTTP/1.1 200 OK\r\n\r\n", "Head(StatusLine)"),
    ("GET", "SSH-2.0-x\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 200 O\0K\r\n\r\n", "Head(ControlCharacter)"),
    ("GET", "HTTP/1.1 200 O\x1bK\r\n\r\n", "Head(ControlCharacter)"),
    // line ends
    ("GET", "HTTP/1.1 200 OK\nA: b\n\nx", r#"200 OK [A: b] "x""#),
    ("GET", "HTTP/1.1 200 OK\nA: b\r\n\nx", r#"200 OK [A: b] "x""#),
    ("GET", "HTTP/1.1 200\rOK\r\n\r\n", "Head(LoneCarriageReturn)"),
    ("GET", "HTTP/1.1 200 OK\r\r\n\r\n", "Head(LoneCarriageReturn)"),
    ("GET", "HTTP/1.1 200 OK\nA: b\rB: c\n\n", "Head(LoneCarriageReturn)"),
    ("GET", "HTTP/1.1 200 OK\nA\r: b\n\n", "Head(LoneCarriageReturn)"),
    ("GET", "HTTP/1.1 200 OK\nA:\r b\n\n", "Head(LoneCarriageReturn)"),
    ("GET", "HTTP/1.1 200 OK\nA: b\n\r\r\n", "Head(LoneCarriageReturn)"),
    // fields
    ("GET", "HTTP/1.1 200 OK\r\nA: \t b  c\t \r\n\r\n", r#"200 OK [A: b  c] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA:b\r\n\r\n", r#"200 OK [A: b] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA:\r\nB: \t \r\n\r\n", r#"200 OK [A: ] [B: ] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA::b: c\r\n\r\n", r#"200 OK [A: :b: c] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\tc\r\n\r\n", r#"200 OK [A: b\tc] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA: 1\r\na: 2\r\nA: 1\r\n\r\n", r#"200 OK [A: 1] [a: 2] [A: 1] """#),
    ("GET", "HTTP/1.1 200 OK\r\n!#$%&'*+-.^_`|~09azAZ: b\r\n\r\n", r#"200 OK [!#$%&'*+-.^_`|~09azAZ: b] """#),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\0\r\n\r\n", "Head(ControlCharacter)"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\x01c\r\n\r\n", "Head(ControlCharacter)"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\x7fc\r\n\r\n", "Head(ControlCharacter)"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\r\n c\r\n\r\n", "Head(Folded)"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\r\n\tc: d\r\n\r\n", "Head(Folded)"),
    ("GET", "HTTP/1.1 200 OK\r\n A: b\r\n\r\n", "Head(Folded)"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\r\n \r\n\r\n", "Head(Folded)"),
    ("GET", "HTTP/1.1 200 OK\r\nA : b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\nA\t: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\nA B: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\nA(: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\n\u{e9}: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\nA\0: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\n: b\r\n\r\n", "Head(Name)"),
    ("GET", "HTTP/1.1 200 OK\r\nAb\r\n\r\n", "Head(NoColon)"),
    // a head cut short
    ("GET", "", "NoResponse"),
    ("GET", "HTTP/1.1 200 OK", "HeadCut"),
    ("GET", "HTTP/1.1 200 OK\r\n", "HeadCut"),
    ("GET", "HTTP/1.1 200 OK\r\nA: b\r\n\r", "HeadCut"),
    // Content-Length
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2\r\n\r\nxyz", r#"200  [Content-Length: 2] "xy""#),
    ("GET", "HTTP/1.1 200 \r\nCONTENT-length: 02\r\n\r\nxyz", r#"200  [CONTENT-length: 02] "xy""#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 0\r\n\r\nxyz", r#"200  [Content-Length: 0] """#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 3\r\n\r\nxy", r#"200  [Content-Length: 3] "xy" Body(Cut)"#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 1\r\n\r\n", r#"200  [Content-Length: 1] "" Body(Cut)"#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2, 2 ,2\r\ncontent-length: 2\r\n\r\nxyz", r#"200  [Content-Length: 2, 2 ,2] [content-length: 2] "xy""#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 18446744073709551615\r\n\r\nxy", r#"200  [Content-Length: 18446744073709551615] "xy" Body(Cut)"#),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 18446744073709551616\r\n\r\nxy", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 99999999999999999999\r\n\r\nxy", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2,3\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 02, 2\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2,\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: ,2\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2\r\nContent-Length: \t\r\n\r\nxyz", "Body(Lengths)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: \r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: ,\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: +2\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: -1\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2s\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 0x2\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 1 2\r\n\r\nxyz", "Body(Length)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: \"2\"\r\n\r\nxyz", "Body(Length)"),
    // Transfer-Encoding
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n2\r\nxy\r\n0\r\n\r\nz", r#"200  [Transfer-Encoding: chunked] "xy""#),
    ("GET", "HTTP/1.0 200 \r\ntransfer-encoding: ChunkeD\r\n\r\n2\r\nxy\r\n0\r\n\r\n", r#"200  [transfer-encoding: ChunkeD] "xy""#),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\nxy", "Body(CodingAndLength)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\nxy", "Body(CodingAndLength)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: x\r\nTransfer-Encoding: chunked\r\n\r\nxy", "Body(CodingAndLength)"),
    ("GET", "HTTP/1.1 200 \r\nContent-Length: 2\r\nTransfer-Encoding: identity\r\n\r\nxy", "Body(CodingAndLength)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: identity\r\n\r\nxy", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: gzip\r\n\r\nxy", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: chunked, chunked\r\n\r\n0\r\n\r\n", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: gzip\r\n\r\n0\r\n\r\n", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: xchunked\r\n\r\n0\r\n\r\n", "Body(Coding)"),
    ("GET", "HTTP/1.1 200 \r\nTransfer-Encoding: \r\n\r\n0\r\n\r\n", "Body(Coding)"),
    // no body, whatever the head says
    ("HEAD", "HTTP/1.1 200 \r\nContent-Length: 2\r\n\r\nxy", r#"200  [Content-Length: 2] """#),
    ("HEAD", "HTTP/1.1 200 \r\nContent-Length: x\r\nTransfer-Encoding: y\r\n\r\n", r#"200  [Content-Length: x] [Transfer-Encoding: y] """#),
    ("HEAD", "HTTP/1.1 200 \r\n\r\nxy", r#"200  """#),
    ("head", "HTTP/1.1 200 \r\n\r\nxy", r#"200  "xy""#),
    ("GET", "HTTP/1.1 204 \r\nContent-Length: 2\r\n\r\nxy", r#"204  [Content-Length: 2] """#),
    ("GET", "HTTP/1.1 204 \r\nTransfer-Encoding: chunked\r\n\r\n", r#"204  [Transfer-Encoding: chunked] """#),
    ("GET", "HTTP/1.1 304 \r\nContent-Length: 2\r\n\r\n", r#"304  [Content-Length: 2] """#),
    ("GET", "HTTP/1.1 205 \r\nContent-Length: 2\r\n\r\nxy", r#"205  [Content-Length: 2] "xy""#),
    ("GET", "HTTP/1.1 203 \r\n\r\nxy", r#"203  "xy""#),
    ("GET", "HTTP/1.1 303 \r\n\r\nxy", r#"303  "xy""#),
    // interim responses
    ("GET", "HTTP/1.1 100 \r\n\r\nHTTP/1.1 200 \r\n\r\nxy", r#"200  "xy""#),
    ("GET", "HTTP/1.1 103 \r\nA: b\r\nContent-Length: 2\r\n\r\nHTTP/1.1 199 \n\nHTTP/1.1 200 \r\n\r\nxy", r#"200  "xy""#),
    ("GET", "HTTP/1.1 100 \r\n\r\n", "HeadCut"),
    ("GET", "HTTP/1.1 100 \r\n\r\nxy\r\n", "Head(StatusLine)"),
    ("GET", "HTTP/1.1 101 \r\n\r\nxy", "Upgrade"),
    ("HEAD", "HTTP/1.1 100 \r\n\r\nHTTP/1.1 101 \r\n\r\nxy", "Upgrade"),
];

/// What the bytes after a chunked response's head come to.
#[rustfmt::skip]
const CHUNKED: &[(&str, &str)] = &[
    ("0\r\n\r\n", r#""""#),
    ("0\r\n\r\nleft over", r#""""#),
    ("000\r\n\r\n", r#""""#),
    ("A\r\n0123456789\r\na\r\n0123456789\r\n0\r\n\r\n", r#""01234567890123456789""#),
    ("0010\r\n0123456789abcdef\r\n1\r\n\r\r\n0\r\n\r\n", r#""0123456789abcdef\r""#),
    ("3\r\n0\r\n\r\n0\r\n\r\n", r#""0\r\n""#),
    ("2;a=b\r\nxy\r\n0;c\r\n\r\n", r#""xy""#),
    ("2;a=\"b;\u{e9}\t\"\r\nxy\r\n0\r\n\r\n", r#""xy""#),
    ("2 \t;a\r\nxy\r\n0\r\n\r\n", r#""xy""#),
    ("2;\r\nxy\r\n0\r\n\r\n", r#""xy""#),
    ("0000000000000000000000002\r\nxy\r\n0\r\n\r\n", r#""xy""#),
    // sizes
    ("\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2 \r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    (" 2\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2 2\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    (";a\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("0x2\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("+2\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("-2\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2g\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("ffffffffffffffff\r\nxy\r\n0\r\n\r\n", r#""xy\r\n0\r\n\r\n" Body(Cut)"#),
    ("10000000000000000\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("10000000000000002\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    // line ends
    ("2\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2\rxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2\r\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2;a\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2;a\rb\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2;a\0\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2;a\x1b\r\nxy\r\n0\r\n\r\n", r#""" Body(ChunkLine)"#),
    ("2\r\nxy\n0\r\n\r\n", r#""xy" Body(ChunkEnd)"#),
    ("2\r\nxyz\r\n0\r\n\r\n", r#""xy" Body(ChunkEnd)"#),
    ("2\r\nxy0\r\n\r\n", r#""xy" Body(ChunkEnd)"#),
    ("2\r\nxy\r0\r\n\r\n", r#""xy" Body(ChunkEnd)"#),
    ("2\r\nxy\r\r\n0\r\n\r\n", r#""xy" Body(ChunkEnd)"#),
    // cut short
    ("", r#""" Body(Cut)"#),
    ("2", r#""" Body(Cut)"#),
    ("2\r\n", r#""" Body(Cut)"#),
    ("2\r\nx", r#""x" Body(Cut)"#),
    ("2\r\nxy", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r\n", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r\n0", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r\n0\r\n", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r\n0\r\n\r", r#""xy" Body(Cut)"#),
    ("2\r\nxy\r\n0\r\nA: b\r\n", r#""xy" Body(Cut)"#),
    // trailers
    ("2\r\nxy\r\n0\r\nA: b\r\nContent-Length: 9\r\n\r\n", r#""xy""#),
    ("2\r\nxy\r\n0\r\nA: b\n\n", r#""xy""#),
    ("0\r\nAb\r\n\r\n", r#""" Body(Trailers(NoColon))"#),
    ("0\r\nA : b\r\n\r\n", r#""" Body(Trailers(Name))"#),
    ("0\r\nA: b\r\n c\r\n\r\n", r#""" Body(Trailers(Folded))"#),
    ("0\r\nA: \0\r\n\r\n", r#""" Body(Trailers(ControlCharacter))"#),
    ("0\r\n\r\r\n", r#""" Body(Trailers(LoneCarriageReturn))"#),
];

/// Holds `bytes` to `expected`, in one piece, in two at every byte, and a
/// byte at a time.
fn assert_outcome(method: &str, bytes: &[u8], expected: &str) {
    let shown = bytes.escape_ascii();
    assert_eq!(outcome(method, split(bytes, &[])), expected, "{shown}");
    for cut in 1..bytes.len() {
        let steps = split(bytes, &[cut]);
        assert_eq!(outcome(method, steps), expected, "{shown} cut at {cut}");
    }
    let cuts: Vec<usize> = (1..bytes.len()).collect();
    let steps = split(bytes, &cuts);
    assert_eq!(outcome(method, steps), expected, "{shown} a byte at a time");
}

#[test]
fn every_response_reads_the_same_however_it_is_split() {
    for (method, response, expected) in RESPONSES {
        assert_outcome(method, response.as_bytes(), expected);
    }
}

#[test]
fn every_chunked_body_reads_the_same_however_it_is_split() {
    const HEAD: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    for (body, expected) in CHUNKED {
        let expected = format!("200 OK [Transfer-Encoding: chunked] {expected}");
        assert_outcome("GET", format!("{HEAD}{body}").as_bytes(), &expected);
    }
}

#[test]
fn a_value_is_its_bytes() {
    let response = b"HTTP/1.1 200 caf\xe9\r\nA: \xe2\x80\xa6 \xff\x80\r\n\r\n\xff\0";
    assert_outcome(
        "GET",
        response,
        r#"200 caf\xe9 [A: \xe2\x80\xa6 \xff\x80] "\xff\x00""#,
    );
}

/// Numbers from a seed (`SplitMix64`).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// A number under `end`.
    fn below(&mut self, end: usize) -> usize {
        usize::try_from(self.next() % end as u64).unwrap()
    }

    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }

    /// Up to `most` of the bytes `from` holds.
    fn bytes(&mut self, from: &[u8], most: usize) -> Vec<u8> {
        let count = self.below(most + 1);
        (0..count).map(|_| from[self.below(from.len())]).collect()
    }
}

/// A valid response, and what it comes to. It's built from what it means,
/// by nothing the reader uses.
fn generate(random: &mut Random) -> (&'static str, Vec<u8>, String) {
    const NAME: &[u8] = b"abcXYZ019!#$%&'*+-.^_`|~";
    const TEXT: &[u8] = b"abc ,;:=\t\"()/\\\x80\xe9\xff";
    let method = random.pick(&["GET", "GET", "GET", "HEAD"]);
    let mut bytes = Vec::new();
    for _ in 0..random.below(3) {
        bytes.extend(b"HTTP/1.1 10");
        bytes.extend(
            random
                .pick(&[
                    "0 Continue\r\n\r\n",
                    "3\nLink: x\n\n",
                    "2 \r\nContent-Length: 9\r\n\r\n",
                ])
                .bytes(),
        );
    }
    let status = random.pick(&["200", "200", "404", "204", "304", "299", "999"]);
    let reason = random.bytes(TEXT, 8);
    let version = random.pick(&["0", "1", "1", "7"]);
    bytes.extend(format!("HTTP/1.{version} {status} ").bytes());
    bytes.extend(&reason);
    bytes.extend(random.pick(&["\r\n", "\n"]).bytes());
    let mut expected = format!("{status} {}", reason.escape_ascii());

    let mut fields = Vec::new();
    for _ in 0..random.below(5) {
        let mut name = b"x".to_vec();
        name.extend(random.bytes(NAME, 6));
        let value = random.bytes(TEXT, 12);
        fields.push((name, value.trim_ascii().to_vec()));
    }
    let body = random.bytes(b"ab\r\n0:;\0\xff", 40);
    let framing = random.below(3);
    let field = match framing {
        0 => None,
        1 => Some((
            random.pick(&["Content-Length", "content-length"]),
            body.len().to_string(),
        )),
        _ => Some((
            random.pick(&["Transfer-Encoding", "TRANSFER-ENCODING"]),
            random.pick(&["chunked", "Chunked"]).to_owned(),
        )),
    };
    if let Some((name, value)) = field {
        let at = random.below(fields.len() + 1);
        fields.insert(at, (name.into(), value.into()));
    }
    for (name, value) in &fields {
        let name = name.escape_ascii().to_string().replace("\\'", "'");
        write!(expected, " [{name}: {}]", value.escape_ascii()).unwrap();
    }
    for (name, value) in &fields {
        bytes.extend(name);
        bytes.push(b':');
        bytes.extend(random.bytes(b" \t", 3));
        bytes.extend(value);
        bytes.extend(random.bytes(b" \t", 3));
        bytes.extend(random.pick(&["\r\n", "\n"]).bytes());
    }
    bytes.extend(random.pick(&["\r\n", "\n"]).bytes());

    if framing == 2 {
        let mut rest = &body[..];
        while !rest.is_empty() {
            let (chunk, after) = rest.split_at(1 + random.below(rest.len()));
            rest = after;
            let zeros = "0".repeat(random.below(4));
            let size = if random.one_in(2) {
                format!("{zeros}{:x}", chunk.len())
            } else {
                format!("{zeros}{:X}", chunk.len())
            };
            bytes.extend(size.bytes());
            bytes.extend(random.pick(&["", "", ";a", " ;a=\"b\"", ";;\t"]).bytes());
            bytes.extend(b"\r\n");
            bytes.extend(chunk);
            bytes.extend(b"\r\n");
        }
        bytes.extend(random.pick(&["0\r\n", "00\r\n", "0;a\r\n"]).bytes());
        bytes.extend(
            random
                .pick(&["", "", "A: b\r\n", "A:\nContent-Length: 1\n"])
                .bytes(),
        );
        bytes.extend(random.pick(&["\r\n", "\n"]).bytes());
    } else {
        bytes.extend(&body);
    }
    if framing != 0 {
        bytes.extend(random.bytes(b"HT0\r\n", 4));
    }
    let has_body = method != "HEAD" && !matches!(status, "204" | "304");
    let body = if has_body { &body[..] } else { &[] };
    write!(expected, " \"{}\"", body.escape_ascii()).unwrap();
    (method, bytes, expected)
}

/// `bytes`, broken in a place or a few, or perhaps not.
fn mutate(random: &mut Random, mut bytes: Vec<u8>) -> Vec<u8> {
    const LIKELY: &[u8] = b"\r\n\r\n :;,0123456789abcdefxHTP/.\t\0\x7f\xff";
    for _ in 0..=random.below(3) {
        if bytes.is_empty() {
            break;
        }
        let at = random.below(bytes.len());
        let byte = LIKELY[random.below(LIKELY.len())];
        match random.below(6) {
            0 => bytes[at] = byte,
            1 => bytes.insert(at, byte),
            2 => drop(bytes.remove(at)),
            3 => bytes.truncate(at),
            4 => {
                let end = at + random.below(bytes.len() - at + 1).min(30);
                let again = bytes[at..end].to_vec();
                drop(bytes.splice(at..at, again));
            }
            _ => bytes[at] ^= 1 << random.below(8),
        }
    }
    bytes
}

/// `bytes` cut in up to a few places.
fn cuts(random: &mut Random, bytes: &[u8]) -> Vec<usize> {
    let mut cuts: Vec<usize> = (0..random.below(5))
        .map(|_| random.below(bytes.len() + 1))
        .collect();
    cuts.sort_unstable();
    cuts
}

#[test]
fn a_generated_response_reads_as_what_it_was_built_from() {
    for seed in 0..5_000 {
        let mut random = Random(seed);
        let (method, bytes, expected) = generate(&mut random);
        let shown = bytes.escape_ascii();
        assert_eq!(
            outcome(method, split(&bytes, &[])),
            expected,
            "seed {seed}: {shown}"
        );
        let cuts = cuts(&mut random, &bytes);
        assert_eq!(
            outcome(method, split(&bytes, &cuts)),
            expected,
            "seed {seed} at {cuts:?}: {shown}"
        );
    }
}

#[test]
fn a_broken_response_reads_the_same_however_it_is_split() {
    let mut refused = 0;
    let mut cut = 0;
    for seed in 0..20_000 {
        let mut random = Random(seed);
        let (method, bytes, _) = generate(&mut random);
        let bytes = mutate(&mut random, bytes);
        let whole = outcome(method, split(&bytes, &[]));
        let cuts = cuts(&mut random, &bytes);
        let shown = bytes.escape_ascii();
        assert_eq!(
            outcome(method, split(&bytes, &cuts)),
            whole,
            "seed {seed} at {cuts:?}: {shown}"
        );
        let all: Vec<usize> = (1..bytes.len()).collect();
        assert_eq!(
            outcome(method, split(&bytes, &all)),
            whole,
            "seed {seed} a byte at a time: {shown}"
        );
        refused += usize::from(whole.contains("Head(") || whole.contains("Body("));
        cut += usize::from(whole.contains("Cut"));
    }
    // enough of each that the sweep means something
    assert!(
        refused > 4_000 && cut > 1_000,
        "{refused} refused, {cut} cut"
    );
}
