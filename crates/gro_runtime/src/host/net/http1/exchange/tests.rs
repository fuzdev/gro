use std::cell::{Cell, RefCell};
use std::error::Error as _;
use std::rc::Rc;

use super::super::body::{CHUNK_LINE_LIMIT, TRAILER_LIMIT};
use super::super::head::HEAD_LIMIT;
use super::super::tests::{Log, NoChunks, Peer, Step, ask, request, run, run_or_hang, timed};
use super::super::waiting::WAIT_LIMITS;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::Duration;

use tokio::net::UnixStream;

use super::*;

const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nxy";
const POST: &str = "POST / HTTP/1.1\r\nHost: a.test\r\n";

fn ok() -> Step {
    Step::Bytes(OK.to_vec())
}

/// A chunk, or `None` where it has to be waited for.
type Given = Option<Result<Vec<u8>, SourceFailed>>;

/// A source of what `given` has.
#[derive(Debug)]
struct Chunks {
    given: VecDeque<Given>,
    /// How many times a chunk was asked for.
    polls: Rc<Cell<usize>>,
    is_done: bool,
}

impl Chunks {
    fn new(given: impl IntoIterator<Item = Given>) -> Self {
        Self {
            given: given.into_iter().collect(),
            polls: Rc::default(),
            is_done: false,
        }
    }

    fn of(chunks: &[&str]) -> Self {
        Self::new(
            chunks
                .iter()
                .map(|chunk| Some(Ok(chunk.as_bytes().to_vec()))),
        )
    }
}

impl ChunkSource for Chunks {
    fn poll_chunk(&mut self, _: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        assert!(!self.is_done, "polled past its end");
        self.polls.set(self.polls.get() + 1);
        match self.given.pop_front() {
            Some(Some(chunk)) => {
                self.is_done = chunk.is_err();
                Poll::Ready(Some(chunk))
            }
            Some(None) => Poll::Pending,
            None => {
                self.is_done = true;
                Poll::Ready(None)
            }
        }
    }
}

/// Chunks forever.
struct Endless(Rc<Cell<usize>>);

impl ChunkSource for Endless {
    fn poll_chunk(&mut self, _: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        self.0.set(self.0.get() + 1);
        assert!(self.0.get() < 1000, "the upload goes on");
        Poll::Ready(Some(Ok(vec![b'u'; 100])))
    }
}

/// What came of a request, and what its peer saw.
type Posted<C> = (Result<Response<Peer, C>, ExchangeError>, Rc<RefCell<Log>>);

fn post<C: ChunkSource>(peer: Peer, body: RequestBody<C>) -> Posted<C> {
    let log = Rc::clone(&peer.log);
    (
        run(exchange(peer, &request("POST"), body, WAIT_LIMITS)),
        log,
    )
}

fn sent(log: &RefCell<Log>) -> String {
    String::from_utf8(log.borrow().sent.clone()).unwrap()
}

/// A peer that responds once the whole of `text` was sent.
fn after(text: &str) -> Peer {
    Peer::new([Step::Sent(text.len()), ok()])
}

#[test]
fn a_body_is_sent_in_its_framing_whatever_a_write_takes() {
    type Body = fn() -> RequestBody<Chunks>;
    let bodies: [(&str, Body); 6] = [
        ("Content-Length: 0\r\nConnection: close\r\n\r\n", || {
            RequestBody::None
        }),
        ("Content-Length: 0\r\nConnection: close\r\n\r\n", || {
            RequestBody::Bytes(Vec::new().into())
        }),
        (
            "Content-Length: 5\r\nConnection: close\r\n\r\nhello",
            || RequestBody::Bytes(b"hello".to_vec().into()),
        ),
        (
            "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n",
            || RequestBody::Chunks(Chunks::of(&[])),
        ),
        (
            "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
             5\r\nhello\r\n10\r\n0123456789abcdef\r\n0\r\n\r\n",
            || RequestBody::Chunks(Chunks::of(&["hello", "0123456789abcdef"])),
        ),
        // an empty chunk would end the body
        (
            "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n1\r\na\r\n1\r\nb\r\n0\r\n\r\n",
            || RequestBody::Chunks(Chunks::of(&["", "a", "", "", "b", ""])),
        ),
    ];
    for (expected, body) in bodies {
        let expected = format!("{POST}{expected}");
        for write_size in [1, 2, 3, 7, usize::MAX] {
            for stalls_writes in [false, true] {
                let peer = Peer {
                    write_size,
                    stalls_writes,
                    ..after(&expected)
                };
                let (response, log) = post(peer, body());
                assert!(response.unwrap().rest.is_none());
                assert_eq!(sent(&log), expected);
                assert_eq!(log.borrow().flushed, expected.len());
            }
        }
    }
}

/// A source's length can be sent before the source says that it's over, so the
/// answer may come first.
#[test]
fn a_counted_body_is_sent_unframed() {
    for (chunks, length, body) in [(&[""][..], 0, ""), (&["hello", "", "you"], 8, "helloyou")] {
        let expected = format!("{POST}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}");
        for write_size in [1, 7, usize::MAX] {
            let peer = Peer {
                write_size,
                ..after(&expected)
            };
            let (response, log) = post(peer, RequestBody::Counted(Chunks::of(chunks), length));
            let mut response = response.unwrap();
            if let Some(rest) = response.rest.take() {
                run(rest);
            }
            while run(response.body.chunk()).unwrap().is_some() {}
            assert_eq!(sent(&log), expected);
        }
    }
}

/// A source is held to the length said, and nothing past it is sent: a server
/// would read it as another request.
#[test]
fn a_counted_body_is_its_length_or_fails() {
    for (chunks, length, whole) in [
        (&["hello"][..], 6, "hello"),
        (&["hello", "you"], 7, "hello"),
        (&["hello"], 4, ""),
        (&["a"], 0, ""),
        (&[], 1, ""),
    ] {
        let peer = Peer::new([Step::Hang]);
        let (response, log) = post(peer, RequestBody::Counted(Chunks::of(chunks), length));
        let error = response.unwrap_err();
        assert!(matches!(error, ExchangeError::Length), "{error:?}");
        assert_eq!(error.to_string(), LENGTH_MISMATCH);
        let head = format!("{POST}Content-Length: {length}\r\nConnection: close\r\n\r\n");
        assert_eq!(sent(&log), format!("{head}{whole}"));
    }
}

/// Where the response came first, it's the response's body that says so.
#[test]
fn a_counted_body_that_mismatches_after_the_answer_fails_the_response() {
    let head = format!("{POST}Content-Length: 2\r\nConnection: close\r\n\r\n");
    let answer = b"HTTP/1.1 200 OK\r\n\r\nxy".to_vec();
    let peer = Peer::new([Step::Sent(head.len()), Step::Bytes(answer), Step::Hang]);
    let source = Chunks::new([None, None, None, Some(Ok(b"abc".to_vec()))]);
    let (response, log) = post(peer, RequestBody::Counted(source, 2));
    let mut response = response.unwrap();
    run(response.rest.take().unwrap());
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"xy");
    let error = run(response.body.chunk()).unwrap_err();
    assert!(matches!(error, ExchangeError::Length), "{error:?}");
    assert_eq!(sent(&log), head);
}

/// A write that's told only that the connection closed says what the read after
/// it does, and one told more says that.
#[test]
fn an_unwritten_request_says_what_ended_it() {
    let error = io::Error::from_raw_os_error;
    let read = |errno| ExchangeError::Read(error(errno));
    for (write, read, expected) in [
        (libc::EPIPE, read(libc::ECONNRESET), "ECONNRESET"),
        (libc::EPIPE, read(libc::ETIMEDOUT), "ETIMEDOUT"),
        (libc::ECONNRESET, read(libc::ETIMEDOUT), "ECONNRESET"),
        (libc::EPIPE, ExchangeError::NoResponse, "EPIPE"),
    ] {
        let error = ExchangeError::Write(why_unwritten(error(write), read));
        assert_eq!(error.code(), Some(expected));
    }
    assert_eq!(ExchangeError::NoResponse.code(), None);
}

/// A connection that takes several slices in one write.
struct Vectored(Peer);

impl AsyncRead for Vectored {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Vectored {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        slices: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let bytes = slices.iter().flat_map(|slice| slice.iter().copied());
        Pin::new(&mut self.0).poll_write(cx, &bytes.collect::<Vec<u8>>())
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        unreachable!("the codec never shuts a connection down")
    }
}

#[test]
fn a_body_leaves_with_its_head_and_a_chunk_with_its_framing() {
    let chunks = || RequestBody::Chunks(Chunks::of(&["hello", "you"]));
    let framed = "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n3\r\nyou\r\n0\r\n\r\n";
    let known = "Content-Length: 5\r\nConnection: close\r\n\r\nhello";
    let bodies: [(&str, RequestBody<Chunks>, usize); 2] = [
        (known, RequestBody::Bytes(b"hello".to_vec().into()), 1),
        (framed, chunks(), 4),
    ];
    for (expected, body, writes) in bodies {
        let expected = format!("{POST}{expected}");
        let peer = after(&expected);
        let log = Rc::clone(&peer.log);
        run(exchange(
            Vectored(peer),
            &request("POST"),
            body,
            WAIT_LIMITS,
        ))
        .unwrap();
        assert_eq!(sent(&log), expected);
        assert_eq!(log.borrow().writes, writes);
    }
    // a write that ends anywhere in the slices goes on from there
    for write_size in 1..40 {
        let expected = format!("{POST}{framed}");
        let peer = Peer {
            write_size,
            ..after(&expected)
        };
        let log = Rc::clone(&peer.log);
        run(exchange(
            Vectored(peer),
            &request("POST"),
            chunks(),
            WAIT_LIMITS,
        ))
        .unwrap();
        assert_eq!(sent(&log), expected);
    }
}

#[test]
fn a_slow_source_holds_back_nothing_it_gave() {
    let source = Chunks::new([Some(Ok(b"a".to_vec())), None, None, Some(Ok(b"b".to_vec()))]);
    let peer = Peer::new([Step::Hang]);
    let log = Rc::clone(&peer.log);
    let head = request("POST");
    let _timed = timed();
    let mut exchange = std::pin::pin!(exchange(
        peer,
        &head,
        RequestBody::Chunks(source),
        WAIT_LIMITS
    ));
    let mut cx = Context::from_waker(std::task::Waker::noop());
    assert!(exchange.as_mut().poll(&mut cx).is_pending());
    assert!(sent(&log).ends_with("\r\n\r\n1\r\na\r\n"));
    assert_eq!(log.borrow().flushed, log.borrow().sent.len());
}

/// Polls `rest` until it's done or has to wait `polls` times.
fn step<S, C>(rest: &mut RestOfRequest<S, C>, polls: usize) -> bool
where
    S: AsyncRead + AsyncWrite + Unpin,
    C: ChunkSource,
{
    let _timed = timed();
    let mut cx = Context::from_waker(Waker::noop());
    (0..polls).any(|_| Pin::new(&mut *rest).poll(&mut cx).is_ready())
}

const CHUNKED: &str = "Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n";

/// A response whose end is held back until `text` was sent.
fn around(first: usize, text: &str) -> Peer {
    Peer::new([
        Step::Sent(first),
        Step::Bytes(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nab".to_vec()),
        Step::Sent(text.len()),
        Step::Bytes(b"cd".to_vec()),
        Step::Hang,
    ])
}

#[test]
fn a_response_that_comes_first_leaves_the_rest_of_the_request_to_be_sent() {
    let expected = format!("{POST}{CHUNKED}1\r\na\r\n1\r\nb\r\n0\r\n\r\n");
    let source = || Chunks::new([Some(Ok(b"a".to_vec())), None, Some(Ok(b"b".to_vec()))]);

    // whether or not the response's body is read
    for is_read in [false, true] {
        let peer = around(POST.len() + CHUNKED.len(), &expected);
        let (response, log) = post(peer, RequestBody::Chunks(source()));
        let mut response = response.unwrap();
        let mut rest = response.rest.take().unwrap();
        assert!(sent(&log).len() < expected.len());
        if is_read {
            assert!(!step(&mut rest, 1));
            assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"ab");
        }
        assert!(step(&mut rest, 10));
        assert_eq!(sent(&log), expected);
        assert_eq!(log.borrow().flushed, expected.len());
        // the body goes on from where it was
        if !is_read {
            assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"ab");
        }
        assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"cd");
        assert_eq!(run(response.body.chunk()).unwrap(), None);
        assert!(log.borrow().is_closed);
    }
}

#[test]
fn a_response_that_ends_first_stops_the_upload_read_or_not() {
    for bytes in [OK, b"HTTP/1.1 200 \r\nContent-Length: 2\r\n\r\nxyz"] {
        let polls = Rc::new(Cell::new(0));
        let peer = Peer::new([Step::Sent(1000), Step::Bytes(bytes.to_vec()), Step::Hang]);
        let (response, log) = post(peer, RequestBody::Chunks(Endless(Rc::clone(&polls))));
        let mut response = response.unwrap();
        assert!(step(&mut response.rest.take().unwrap(), 1));
        assert!(log.borrow().is_closed);
        assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"xy");
        assert_eq!(run(response.body.chunk()).unwrap(), None);
    }
    // one with no body has ended with its head
    let peer = Peer::new([
        Step::Sent(1000),
        Step::Bytes(b"HTTP/1.1 204 \r\n\r\n".to_vec()),
    ]);
    let (response, log) = post(peer, RequestBody::Chunks(Endless(Rc::default())));
    assert!(response.unwrap().rest.is_none());
    assert!(log.borrow().is_closed);
}

#[test]
fn a_response_that_ends_in_pieces_stops_the_upload_though_nobody_reads_it() {
    let pieces: [&[&str]; 2] = [
        &["HTTP/1.1 413 \r\nContent-Length: 4\r\n\r\nab", "c", "d"],
        &[
            "HTTP/1.1 413 \r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n",
            "0\r\n",
            "\r\n",
        ],
    ];
    for pieces in pieces {
        let pieces = pieces
            .iter()
            .flat_map(|piece| [Step::Bytes(piece.as_bytes().to_vec()), Step::Stall]);
        // takes a little of the request, and then no more
        let peer = Peer::new(pieces.chain([Step::Hang]));
        let (response, log) = post(peer, RequestBody::Chunks(Chunks::new(vec![None; 10])));
        let mut response = response.unwrap();
        assert!(step(&mut response.rest.take().unwrap(), 8));
        assert!(log.borrow().is_closed);
        assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"abcd");
        assert_eq!(run(response.body.chunk()).unwrap(), None);
    }
}

#[test]
fn a_body_is_read_ahead_only_so_far_and_given_in_pieces() {
    let head = b"HTTP/1.1 200 \r\n\r\nx".to_vec();
    // not endless, so that one with no limit fails here and takes no memory
    let peer = Peer::new([Step::Bytes(head), Step::Bytes(vec![b'x'; 10 * READ_SIZE])]);
    let (response, log) = post(peer, RequestBody::Chunks(Chunks::new(vec![None; 10])));
    let Response { mut body, rest, .. } = response.unwrap();
    let mut rest = rest.unwrap();
    let head = log.borrow().read - 1;
    // the first read is of one byte, the second of all it can be
    assert!(!step(&mut rest, 5));
    assert_eq!(log.borrow().read - head, 1 + READ_SIZE);
    assert_eq!(run(body.chunk()).unwrap().unwrap().len(), READ_SIZE);
    assert_eq!(run(body.chunk()).unwrap().unwrap().len(), 1);
    assert!(!step(&mut rest, 1));
    assert_eq!(log.borrow().read - head, 1 + 2 * READ_SIZE);
}

/// Says whether a handoff was free each time it was woken.
struct Probe(Arc<Handoff<UnixStream>>, AtomicUsize);

impl Wake for Probe {
    fn wake(self: Arc<Self>) {
        assert!(self.0.0.try_lock().is_ok(), "woken under the lock");
        self.1.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn nothing_is_woken_under_the_lock() {
    let handoff = Arc::new(Handoff::default());
    let probe = Arc::new(Probe(Arc::clone(&handoff), AtomicUsize::new(0)));
    let waker = Waker::from(Arc::clone(&probe));
    assert!(handoff.take(&waker).is_none());
    handoff.give(b"a".to_vec());
    assert_eq!(handoff.wait_as_sender(&waker), Some(true));
    assert!(matches!(handoff.take(&waker), Some(Taken::Data(_))));
    assert!(handoff.take(&waker).is_none());
    handoff.hand_over(BodyState::Ended);
    assert_eq!(handoff.wait_as_sender(&waker), Some(true));
    handoff.leave();
    assert_eq!(handoff.wait_as_sender(&waker), None);
    assert_eq!(probe.1.load(Ordering::Relaxed), 4);
}

#[test]
fn a_response_that_faults_stops_the_upload_after_what_came_before() {
    let steps = [
        Step::Sent(1000),
        Step::Bytes(b"HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\nz".to_vec()),
        Step::Hang,
    ];
    let (response, log) = post(
        Peer::new(steps),
        RequestBody::Chunks(Endless(Rc::default())),
    );
    let mut response = response.unwrap();
    assert!(step(&mut response.rest.take().unwrap(), 1));
    assert!(log.borrow().is_closed);
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"x");
    assert!(matches!(
        run(response.body.chunk()),
        Err(ExchangeError::Body(BodyFault::ChunkLine))
    ));
}

/// An early response, the source of its request having given `given`.
fn early(given: Vec<Given>) -> (Response<Peer, Chunks>, Rc<RefCell<Log>>) {
    let peer = around(POST.len() + CHUNKED.len(), &" ".repeat(10_000));
    let (response, log) = post(peer, RequestBody::Chunks(Chunks::new(given)));
    (response.unwrap(), log)
}

#[test]
fn an_upload_that_fails_or_is_dropped_fails_the_response() {
    let (mut response, log) = early(vec![None, Some(Err(SourceFailed))]);
    assert!(step(&mut response.rest.take().unwrap(), 3));
    assert!(log.borrow().is_closed);
    // after what had come
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"ab");
    assert!(matches!(
        run(response.body.chunk()),
        Err(ExchangeError::Source)
    ));
    assert!(matches!(
        run(response.body.chunk()),
        Err(ExchangeError::AlreadyFailed)
    ));

    for polls in [0, 1] {
        let (mut response, log) = early(vec![None, None, None]);
        assert!(!step(response.rest.as_mut().unwrap(), polls));
        drop(response.rest.take());
        assert!(log.borrow().is_closed);
        if polls > 0 {
            assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"ab");
        }
        assert!(matches!(
            run(response.body.chunk()),
            Err(ExchangeError::Source)
        ));
    }
}

#[test]
fn a_body_that_is_dropped_stops_the_upload() {
    let (response, log) = early(vec![None, None, None]);
    let Response { body, rest, .. } = response;
    let mut rest = rest.unwrap();
    assert!(!step(&mut rest, 1));
    drop(body);
    assert!(step(&mut rest, 1));
    assert!(log.borrow().is_closed);
}

#[test]
fn a_connection_that_takes_no_more_leaves_the_response_to_be_read() {
    let peer = Peer {
        write_limit: 200,
        write_size: 100,
        ..Peer::new([
            Step::Sent(100),
            Step::Bytes(b"HTTP/1.1 413 \r\n\r\nab".to_vec()),
            Step::Stall,
            Step::Stall,
            Step::Bytes(b"cd".to_vec()),
        ])
    };
    let (response, _) = post(peer, RequestBody::<NoChunks>::Bytes(vec![b'u'; 500].into()));
    let mut response = response.unwrap();
    assert!(step(&mut response.rest.take().unwrap(), 1));
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"ab");
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"cd");
    assert_eq!(run(response.body.chunk()).unwrap(), None);
}

#[test]
fn an_interim_response_stops_no_upload() {
    let expected = format!("{POST}Content-Length: 5\r\nConnection: close\r\n\r\nhello");
    let peer = Peer {
        write_size: 1,
        ..Peer::new([
            Step::Bytes(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 2".to_vec()),
            Step::Sent(expected.len()),
            Step::Bytes(b"00 OK\r\n\r\n".to_vec()),
        ])
    };
    let (response, log) = post(
        peer,
        RequestBody::<NoChunks>::Bytes(b"hello".to_vec().into()),
    );
    assert!(response.unwrap().rest.is_none());
    assert_eq!(sent(&log), expected);
}

#[test]
fn a_connection_that_takes_no_more_still_gives_its_response() {
    let body = || RequestBody::<NoChunks>::Bytes(vec![b'u'; 500].into());
    let peer = Peer {
        write_limit: 200,
        ..Peer::new([Step::Sent(200), Step::Stall, ok()])
    };
    let (response, _) = post(peer, body());
    let response = response.unwrap();
    assert_eq!(response.head.status, 200);
    assert!(response.rest.is_none());

    // and where there is none, the write is what failed
    let cut = || Step::Bytes(b"HTTP/1.1 2".to_vec());
    let endings = [
        vec![],
        vec![cut()],
        vec![Step::Fail(io::ErrorKind::ConnectionReset)],
        vec![cut(), Step::Fail(io::ErrorKind::ConnectionReset)],
    ];
    for ending in endings {
        let steps = [Step::Sent(200), Step::Stall].into_iter().chain(ending);
        let peer = Peer {
            write_limit: 200,
            ..Peer::new(steps)
        };
        let (response, log) = post(peer, body());
        let Err(ExchangeError::Write(error)) = response else {
            panic!("{response:?}");
        };
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert!(log.borrow().is_closed);
    }
}

#[test]
fn a_write_of_nothing_is_a_failure() {
    let peer = Peer {
        write_size: 0,
        ..Peer::new([Step::Stall])
    };
    let Err(ExchangeError::Write(error)) = ask("GET", peer) else {
        panic!("it was sent");
    };
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
}

#[test]
fn a_source_that_fails_ends_the_exchange_and_not_the_body() {
    let source = || Chunks::new([Some(Ok(b"a".to_vec())), Some(Err(SourceFailed))]);
    let (response, log) = post(Peer::new([Step::Hang]), RequestBody::Chunks(source()));
    assert!(matches!(response, Err(ExchangeError::Source)));
    assert!(sent(&log).ends_with("1\r\na\r\n"));
    assert!(log.borrow().is_closed);
}

#[test]
fn a_request_that_is_refused_sends_nothing() {
    let peer = Peer::new([ok()]);
    let log = Rc::clone(&peer.log);
    let head = RequestHead {
        target: "/ HTTP/1.1\r\nX: y",
        ..request("GET")
    };
    let response = run(exchange(
        peer,
        &head,
        RequestBody::<NoChunks>::None,
        WAIT_LIMITS,
    ));
    assert!(matches!(
        response,
        Err(ExchangeError::Request(RequestFault::Target))
    ));
    let log = log.borrow();
    assert!(log.sent.is_empty() && log.read == 0 && log.is_closed);
}

#[test]
fn as_many_interim_responses_as_the_limit_are_skipped_and_no_more() {
    let interims = |count| {
        let mut bytes = b"HTTP/1.1 103 \r\n\r\n".repeat(count);
        bytes.extend(OK);
        ask("GET", Peer::new([Step::Bytes(bytes)]))
    };
    assert_eq!(interims(INTERIM_LIMIT).unwrap().head.status, 200);
    assert!(matches!(
        interims(INTERIM_LIMIT + 1),
        Err(ExchangeError::Interims)
    ));
}

/// Whatever a server sends without end is read no further than its limit, and
/// what one read more takes.
#[test]
fn what_never_ends_is_read_to_its_limit() {
    let head = |rest: &str| {
        let head = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{rest}");
        Step::Bytes(head.into_bytes())
    };
    let endless = |bytes: &[u8]| Step::Endless(bytes.to_vec());
    let interim = b"HTTP/1.1 103 \r\n\r\n";
    let cases = [
        (vec![endless(b"HTTP/1.1 200 ")], HEAD_LIMIT, "Head(TooLong)"),
        (
            vec![
                Step::Bytes(b"HTTP/1.1 200 OK\r\n".to_vec()),
                endless(b"a: b\r\n"),
            ],
            HEAD_LIMIT,
            "Head(TooManyFields)",
        ),
        (
            vec![endless(interim)],
            interim.len() * (INTERIM_LIMIT + 1),
            "Interims",
        ),
        (
            vec![head("1;"), endless(b"e")],
            CHUNK_LINE_LIMIT,
            "Body(ChunkLineTooLong)",
        ),
        (
            vec![head(""), endless(b"0")],
            CHUNK_LINE_LIMIT,
            "Body(ChunkLineTooLong)",
        ),
        (
            vec![head("0\r\n"), endless(b"t: u\r\n")],
            TRAILER_LIMIT,
            "Body(Trailers(TooLong))",
        ),
    ];
    for (steps, limit, expected) in cases {
        let peer = Peer::new(steps);
        let log = Rc::clone(&peer.log);
        let error = match ask("GET", peer) {
            Ok(mut response) => run(response.body.chunk()).unwrap_err(),
            Err(error) => error,
        };
        assert_eq!(format!("{error:?}"), expected);
        assert!(log.borrow().read <= limit + READ_SIZE, "{expected}");
        assert!(log.borrow().is_closed);
    }
}

#[test]
fn a_body_is_read_only_as_it_is_pulled() {
    let steps = [
        Step::Bytes(b"HTTP/1.1 200 OK\r\n\r\n".to_vec()),
        Step::Endless(b"x".to_vec()),
    ];
    let peer = Peer::new(steps);
    let log = Rc::clone(&peer.log);
    let mut response = ask("GET", peer).unwrap();
    let head = log.borrow().read;
    assert_eq!(head, 19);
    for pulls in 1..4 {
        let data = run(response.body.chunk()).unwrap().unwrap();
        assert_eq!(data.len(), READ_SIZE);
        assert_eq!(log.borrow().read, head + pulls * READ_SIZE);
    }
    assert!(!log.borrow().is_closed);
    drop(response);
    assert!(log.borrow().is_closed);
}

#[test]
fn many_small_chunks_that_came_together_are_given_together() {
    let mut bytes = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    bytes.extend(b"1\r\nx\r\n".repeat(500));
    bytes.extend(b"0\r\n\r\n");
    let mut response = ask("GET", Peer::new([Step::Bytes(bytes)])).unwrap();
    assert_eq!(
        run(response.body.chunk()).unwrap().unwrap(),
        b"x".repeat(500)
    );
    assert_eq!(run(response.body.chunk()).unwrap(), None);
}

#[test]
fn a_connection_closes_as_its_response_ends() {
    let of = |bytes: &[u8]| {
        let peer = Peer::new([Step::Bytes(bytes.to_vec()), Step::Hang]);
        let log = Rc::clone(&peer.log);
        (ask("GET", peer).unwrap(), log)
    };
    // no body, so it's closed before one is asked for
    for head in ["204 \r\n\r\n", "200 \r\nContent-Length: 0\r\n\r\n"] {
        let (_response, log) = of(format!("HTTP/1.1 {head}").as_bytes());
        assert!(log.borrow().is_closed);
    }
    // with the body's last bytes, before the reader asks for more
    let chunked = b"HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n0\r\n\r\n";
    for response in [OK, chunked] {
        let (mut response, log) = of(response);
        assert!(!log.borrow().is_closed);
        assert!(run(response.body.chunk()).unwrap().is_some());
        assert!(log.borrow().is_closed);
        assert_eq!(run(response.body.chunk()).unwrap(), None);
    }
}

#[test]
fn a_pull_that_is_dropped_loses_nothing() {
    let steps = [
        Step::Bytes(b"HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n2\r".to_vec()),
        Step::Stall,
        Step::Stall,
        Step::Bytes(b"\nxy\r\n0\r\n\r\n".to_vec()),
    ];
    let mut response = ask("GET", Peer::new(steps)).unwrap();
    let _timed = timed();
    let mut cx = Context::from_waker(std::task::Waker::noop());
    for _ in 0..2 {
        let pull = std::pin::pin!(response.body.chunk());
        assert!(pull.poll(&mut cx).is_pending());
    }
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"xy");
}

#[test]
fn a_connection_that_fails_is_an_error_even_for_a_body_that_ends_as_it_closes() {
    let reset = || Step::Fail(io::ErrorKind::ConnectionReset);
    assert!(matches!(
        ask("GET", Peer::new([reset()])),
        Err(ExchangeError::Read(_))
    ));
    let head = b"HTTP/1.1 200 \r\n\r\nxy".to_vec();
    let mut response = ask("GET", Peer::new([Step::Bytes(head), reset()])).unwrap();
    assert_eq!(run(response.body.chunk()).unwrap().unwrap(), b"xy");
    let error = run(response.body.chunk()).unwrap_err();
    assert!(matches!(error, ExchangeError::Read(_)) && error.source().is_some());
    assert!(matches!(
        run(response.body.chunk()),
        Err(ExchangeError::AlreadyFailed)
    ));
}

#[test]
fn a_server_that_says_nothing_is_waited_for() {
    let peer = Peer::new([Step::Hang]);
    let body = RequestBody::<NoChunks>::None;
    assert!(run_or_hang(exchange(peer, &request("GET"), body, WAIT_LIMITS)).is_none());
}

#[test]
fn a_debug_shows_nothing_of_a_response_but_its_head() {
    let response = ask("GET", Peer::new([Step::Stall, ok()])).unwrap();
    assert_eq!(
        format!("{response:?}"),
        "Response { head: ResponseHead { status: 200, fields: [Field(\"Content-Length\")], .. }, \
         body: ResponseBody { .. }, rest: None }"
    );
}

/// This many chunks of [`READ_SIZE`] bytes, and then none, ever, or the end.
struct Counted {
    left: usize,
    ends: bool,
}

impl ChunkSource for Counted {
    fn poll_chunk(&mut self, _: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        if self.left > 0 {
            self.left -= 1;
            Poll::Ready(Some(Ok(vec![b'u'; READ_SIZE])))
        } else if self.ends {
            Poll::Ready(None)
        } else {
            Poll::Pending
        }
    }
}

/// Runs `future` on a runtime like the event loop's, failing where it waits
/// for a wake that never comes.
fn on_runtime<F: Future>(future: F) -> F::Output {
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    tokio.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), future)
            .await
            .expect("it hangs")
    })
}

/// Responds at once, and with the bytes of the request's body, framing and
/// all, as they come, until its last chunk.
async fn echo(server: UnixStream) {
    let mut buffer = vec![0; READ_SIZE];
    let mut head = Vec::new();
    let mut last = Vec::new();
    while !last.ends_with(b"0\r\n\r\n") {
        server.readable().await.unwrap();
        let Ok(count) = server.try_read(&mut buffer) else {
            continue;
        };
        let mut bytes = buffer[..count].to_vec();
        last.extend_from_slice(&bytes);
        last.drain(..last.len().saturating_sub(5));
        if !head.ends_with(b"\r\n\r\n") {
            head.append(&mut bytes);
            let end = head.windows(4).position(|end| end == b"\r\n\r\n").unwrap() + 4;
            bytes = b"HTTP/1.1 200 \r\n\r\n".to_vec();
            bytes.extend(head.drain(end..));
        }
        while !bytes.is_empty() {
            server.writable().await.unwrap();
            if let Ok(count) = server.try_write(&bytes) {
                bytes.drain(..count);
            }
        }
    }
}

#[test]
fn a_request_and_its_response_wake_each_other() {
    let body = |left, ends| RequestBody::Chunks(Counted { left, ends });
    let sent = 50 * (READ_SIZE + "10000\r\n\r\n".len()) + "0\r\n\r\n".len();
    let received = on_runtime(async {
        let (client, server) = UnixStream::pair().unwrap();
        tokio::spawn(echo(server));
        let response = exchange(client, &request("POST"), body(50, true), WAIT_LIMITS).await;
        let Response { mut body, rest, .. } = response.unwrap();
        tokio::spawn(rest.unwrap());
        let mut received = 0;
        while let Some(data) = body.chunk().await.unwrap() {
            received += data.len();
        }
        received
    });
    assert_eq!(received, sent);

    // the body is waited for as the request ends
    on_runtime(async {
        let (client, server) = UnixStream::pair().unwrap();
        server.writable().await.unwrap();
        server.try_write(b"HTTP/1.1 200 \r\n\r\n").unwrap();
        client.readable().await.unwrap();
        let response = exchange(client, &request("POST"), body(1, true), WAIT_LIMITS).await;
        let Response { mut body, rest, .. } = response.unwrap();
        let pull = tokio::spawn(async move { body.chunk().await });
        tokio::task::yield_now().await;
        tokio::spawn(rest.unwrap()).await.unwrap();
        server.try_write(b"xy").unwrap();
        assert_eq!(pull.await.unwrap().unwrap().unwrap(), b"xy");
    });

    // the source has no more, and the server says no more
    on_runtime(async {
        let (client, server) = UnixStream::pair().unwrap();
        server.writable().await.unwrap();
        server.try_write(b"HTTP/1.1 200 \r\n\r\nxy").unwrap();
        client.readable().await.unwrap();
        let response = exchange(client, &request("POST"), body(0, false), WAIT_LIMITS).await;
        let Response { mut body, rest, .. } = response.unwrap();
        let rest = tokio::spawn(rest.unwrap());
        assert_eq!(body.chunk().await.unwrap().unwrap(), b"xy");
        tokio::task::yield_now().await;
        drop(body);
        rest.await.unwrap();
    });
}
