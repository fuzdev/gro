//! Real waits, against a server on a thread of its own. What is to fail does by a
//! limit far under what the server would take, and what isn't has gaps a stalled
//! machine doesn't stretch to the limit, more of them than the limit holds.

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream as Socket;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{sleep, spawn};
use std::time::Instant;

use tokio::net::UnixStream;

use super::super::super::testing::block_on;
use super::super::exchange::{
    ChunkSource, ExchangeError, READ_SIZE, RequestBody, Response, SourceFailed, exchange,
};
use super::super::tests::request;
use super::*;

/// The limit of what is to fail.
const SHORT: Duration = Duration::from_millis(100);

/// The limit of what isn't.
const LONG: Duration = Duration::from_secs(2);

/// How long a server that's in time takes for each thing it does.
const GAP: Duration = Duration::from_millis(700);

/// How many of them there are, together well past [`LONG`].
const GAPS: usize = 5;

/// How long the program takes where it's what is waited for.
const AWAY: Duration = Duration::from_secs(3);

/// The limits where the body is to fail, its headers in time however loaded the
/// machine is.
const BODY_SHORT: WaitLimits = WaitLimits {
    headers: LONG,
    body: SHORT,
};

const HEAD: &[u8] = b"HTTP/1.1 200 \r\nContent-Length: 5\r\n\r\n";

const fn both(limit: Duration) -> WaitLimits {
    WaitLimits {
        headers: limit,
        body: limit,
    }
}

/// Gives a chunk after each of some waits, and then its end, or waits for ever.
struct Slow {
    waits: Vec<Duration>,
    ends: bool,
    timer: Option<Pin<Box<Sleep>>>,
    is_dropped: Arc<AtomicBool>,
}

impl Slow {
    fn new(waits: impl IntoIterator<Item = Duration>, ends: bool) -> Self {
        Self {
            waits: waits.into_iter().collect(),
            ends,
            timer: None,
            is_dropped: Arc::default(),
        }
    }
}

impl Drop for Slow {
    fn drop(&mut self) {
        self.is_dropped.store(true, Ordering::Relaxed);
    }
}

impl ChunkSource for Slow {
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        let Some(wait) = self.waits.first() else {
            return if self.ends {
                Poll::Ready(None)
            } else {
                Poll::Pending
            };
        };
        let timer = self
            .timer
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(*wait)));
        ready!(timer.as_mut().poll(cx));
        self.timer = None;
        self.waits.remove(0);
        Poll::Ready(Some(Ok(b"u".to_vec())))
    }
}

/// A connection to `serve`, on a thread that ends with it.
fn connected(serve: impl FnOnce(&mut Socket) + Send + 'static) -> (UnixStream, Server) {
    let (client, mut server) = Socket::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let served = spawn(move || {
        serve(&mut server);
        // the client's close is what ends it, not its own
        while !matches!(server.read(&mut [0; 4096]), Ok(0) | Err(_)) {}
    });
    (UnixStream::from_std(client).unwrap(), served)
}

type Server = std::thread::JoinHandle<()>;

/// What a server does with its connection, before it waits for its close.
type Serve = fn(&mut Socket);

/// Makes a request's body.
type MakeBody = fn() -> RequestBody<Slow>;

/// Takes what comes until the request has ended with `end`.
fn take_until(server: &mut Socket, end: &[u8]) {
    let mut taken = Vec::new();
    while !taken.ends_with(end) {
        let mut byte = [0];
        server.read_exact(&mut byte).unwrap();
        taken.push(byte[0]);
    }
}

/// Sends `bytes` over and over, one at a time, until nobody takes them.
fn drip(server: &mut Socket, bytes: &[u8]) {
    for byte in bytes.iter().cycle() {
        sleep(SHORT / 5);
        if server.write_all(&[*byte]).is_err() {
            return;
        }
    }
}

/// What a request with `body` comes to, all of its response's body read.
async fn asked(
    client: UnixStream,
    body: RequestBody<Slow>,
    limit: Duration,
) -> Result<Vec<u8>, ExchangeError> {
    let response = exchange(client, &request("POST"), body, both(limit)).await?;
    let Response { mut body, rest, .. } = response;
    let rest = rest.map(tokio::spawn);
    let mut read = Vec::new();
    while let Some(data) = body.chunk().await? {
        read.extend(data);
    }
    if let Some(rest) = rest {
        rest.await.unwrap();
    }
    Ok(read)
}

#[test]
fn a_run_s_limits_are_said_in_seconds() {
    let WaitLimits { headers, body } = WAIT_LIMITS;
    assert_eq!(
        [
            ExchangeError::HeadersTime(headers).to_string(),
            ExchangeError::BodyTime(body).to_string(),
        ],
        [
            "the server sent no response headers for 300 seconds",
            "the server sent none of the body for 300 seconds",
        ]
    );
}

#[test]
fn a_server_that_sends_no_headers_is_given_up_on() {
    let cases: [(&str, Serve, MakeBody); 4] = [
        ("silent", |_| {}, || RequestBody::None),
        (
            "in pieces that never end",
            |server| {
                server.write_all(b"HTTP/1.1 200 \r\n").unwrap();
                drip(server, b"a: b\r\n");
            },
            || RequestBody::None,
        ),
        (
            "once the request has ended",
            |server| take_until(server, b"0\r\n\r\n"),
            || RequestBody::Chunks(Slow::new([SHORT * 3], true)),
        ),
        (
            "taking none of the request",
            |_| sleep(SHORT * 20),
            || RequestBody::Bytes(vec![0; 1 << 24].into()),
        ),
    ];
    for (name, serve, body) in cases {
        let begun = Instant::now();
        let (error, served) = block_on(async {
            let (client, served) = connected(serve);
            (asked(client, body(), SHORT).await.unwrap_err(), served)
        });
        assert!(
            matches!(error, ExchangeError::HeadersTime(SHORT)),
            "{name}: {error:?}"
        );
        assert_eq!(error.code(), Some("ETIMEDOUT"));
        assert!(begun.elapsed() >= SHORT, "{name}");
        // it sees the connection close
        served.join().unwrap();
    }
}

#[test]
fn a_server_that_stops_within_the_body_is_given_up_on() {
    let cases: [(&str, Serve, &[u8]); 3] = [
        ("before it", |server| server.write_all(HEAD).unwrap(), b""),
        (
            "within it",
            |server| server.write_all(&[HEAD, b"ab"].concat()).unwrap(),
            b"ab",
        ),
        (
            "with framing that never ends",
            |server| {
                server
                    .write_all(b"HTTP/1.1 200 \r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n1;")
                    .unwrap();
                drip(server, b"x");
            },
            b"ab",
        ),
    ];
    for (name, serve, expected) in cases {
        // whether or not the request goes on meanwhile, which has it read by the
        // request's own task
        for goes_on in [false, true] {
            // the server has taken all it gave
            let source = Slow::new([], false);
            let is_dropped = Arc::clone(&source.is_dropped);
            let body = if goes_on {
                RequestBody::Chunks(source)
            } else {
                RequestBody::None
            };
            let served = block_on(async {
                let (client, served) = connected(serve);
                let response = exchange(client, &request("POST"), body, BODY_SHORT).await;
                let Response { mut body, rest, .. } = response.unwrap();
                assert_eq!(rest.is_some(), goes_on, "{name}");
                if let Some(rest) = rest {
                    // it ends though nobody reads
                    rest.await;
                }
                assert!(is_dropped.load(Ordering::Relaxed) || !goes_on, "{name}");
                let mut read = Vec::new();
                let error = loop {
                    match body.chunk().await {
                        Ok(data) => read.extend(data.expect("it isn't whole")),
                        Err(error) => break error,
                    }
                };
                assert_eq!(read, expected, "{name}");
                assert!(
                    matches!(error, ExchangeError::BodyTime(SHORT)),
                    "{name}: {error:?}"
                );
                assert_eq!(error.code(), Some("ETIMEDOUT"));
                assert!(matches!(
                    body.chunk().await,
                    Err(ExchangeError::AlreadyFailed)
                ));
                served
            });
            served.join().unwrap();
        }
    }
}

type Case = Box<dyn FnOnce() + Send>;

/// Runs each of `cases` at once, since each takes seconds.
fn all(cases: Vec<(&'static str, Case)>) {
    let cases: Vec<_> = cases
        .into_iter()
        .map(|(name, case)| (name, spawn(case)))
        .collect();
    for (name, case) in cases {
        assert!(case.join().is_ok(), "{name}");
    }
}

#[test]
fn a_server_that_goes_on_is_waited_for() {
    let expect = |body: MakeBody, serve: Serve| -> Case {
        Box::new(move || {
            let read = block_on(async {
                let (client, _) = connected(serve);
                asked(client, body(), LONG).await
            });
            assert_eq!(read.unwrap(), b"abcde");
        })
    };
    all(vec![
        (
            "by interim responses",
            expect(
                || RequestBody::None,
                |server| {
                    for _ in 0..GAPS {
                        sleep(GAP);
                        server.write_all(b"HTTP/1.1 102 \r\n\r\n").unwrap();
                    }
                    server.write_all(HEAD).unwrap();
                    server.write_all(b"abcde").unwrap();
                },
            ),
        ),
        (
            "by what it takes of the request, one piece to its program",
            expect(
                || RequestBody::Bytes(vec![0; GAPS << 20].into()),
                |server| {
                    let mut piece = vec![0; 1 << 20];
                    for _ in 0..GAPS {
                        sleep(GAP);
                        server.read_exact(&mut piece).unwrap();
                    }
                    server.write_all(HEAD).unwrap();
                    server.write_all(b"abcde").unwrap();
                },
            ),
        ),
        (
            "by what it takes of the request once it has answered",
            expect(
                || RequestBody::Bytes(vec![0; GAPS << 20].into()),
                |server| {
                    server.write_all(HEAD).unwrap();
                    let mut piece = vec![0; 1 << 20];
                    for _ in 0..GAPS {
                        sleep(GAP);
                        server.read_exact(&mut piece).unwrap();
                    }
                    server.write_all(b"abcde").unwrap();
                },
            ),
        ),
        (
            "by its body",
            expect(
                || RequestBody::None,
                |server| {
                    server.write_all(HEAD).unwrap();
                    for byte in b"abcde" {
                        sleep(GAP);
                        server.write_all(&[*byte]).unwrap();
                    }
                },
            ),
        ),
        (
            "by its body, as the request is sent",
            expect(
                || RequestBody::Chunks(Slow::new([GAP / 2; GAPS * 3], true)),
                |server| {
                    server.write_all(HEAD).unwrap();
                    for byte in b"abcde" {
                        sleep(GAP);
                        server.write_all(&[*byte]).unwrap();
                    }
                },
            ),
        ),
    ]);
}

#[test]
fn a_program_s_own_time_isn_t_the_server_s() {
    all(vec![
        (
            "before the request's next chunk",
            Box::new(|| {
                let read = block_on(async {
                    let (client, _) = connected(|server| {
                        take_until(server, b"0\r\n\r\n");
                        sleep(GAP);
                        server.write_all(HEAD).unwrap();
                        server.write_all(b"abcde").unwrap();
                    });
                    let body = RequestBody::Chunks(Slow::new([AWAY, AWAY], true));
                    asked(client, body, LONG).await
                });
                assert_eq!(read.unwrap(), b"abcde");
            }),
        ),
        (
            "stopped, and the server with it",
            Box::new(|| {
                let (goes_on, stopped) = std::sync::mpsc::channel();
                let read = block_on(async {
                    let (client, _) = connected(move |server| {
                        stopped.recv().unwrap();
                        sleep(GAP);
                        server.write_all(&[HEAD, b"abcde"].concat()).unwrap();
                    });
                    let stop = async {
                        tokio::time::sleep(SHORT).await;
                        // nothing of this thread runs, its timers among it
                        sleep(AWAY);
                        goes_on.send(()).unwrap();
                    };
                    tokio::join!(asked(client, RequestBody::None, LONG), stop).0
                });
                assert_eq!(read.unwrap(), b"abcde");
            }),
        ),
        (
            "between two reads, the first given up",
            Box::new(|| {
                block_on(async {
                    let (client, _) = connected(|server| {
                        server.write_all(HEAD).unwrap();
                        sleep(AWAY + GAP);
                        server.write_all(b"abcde").unwrap();
                    });
                    let body = RequestBody::<Slow>::None;
                    let response = exchange(client, &request("GET"), body, both(LONG)).await;
                    let mut body = response.unwrap().body;
                    let given_up = tokio::time::timeout(SHORT, body.chunk()).await;
                    assert!(given_up.is_err());
                    tokio::time::sleep(AWAY).await;
                    assert_eq!(body.chunk().await.unwrap().unwrap(), b"abcde");
                });
            }),
        ),
        (
            "after the request's end, the body not read yet",
            Box::new(|| {
                block_on(async {
                    let (client, _) = connected(|server| {
                        server.write_all(HEAD).unwrap();
                        sleep(AWAY + GAP * 2);
                        server.write_all(b"abcde").unwrap();
                    });
                    let body = RequestBody::Chunks(Slow::new([GAP], true));
                    let response = exchange(client, &request("POST"), body, both(LONG)).await;
                    let Response { mut body, rest, .. } = response.unwrap();
                    rest.unwrap().await;
                    tokio::time::sleep(AWAY).await;
                    assert_eq!(body.chunk().await.unwrap().unwrap(), b"abcde");
                });
            }),
        ),
        (
            "with as much read ahead as there's room for",
            Box::new(|| {
                const LENGTH: usize = 40 * READ_SIZE;
                block_on(async {
                    let (client, _) = connected(|server| {
                        let head = format!("HTTP/1.1 200 \r\nContent-Length: {LENGTH}\r\n\r\n");
                        server.write_all(head.as_bytes()).unwrap();
                        server.write_all(&vec![b'x'; LENGTH]).unwrap();
                    });
                    let source = Slow::new([GAP; GAPS * 2], false);
                    let body = RequestBody::Chunks(source);
                    let response = exchange(client, &request("POST"), body, both(LONG)).await;
                    let Response { mut body, rest, .. } = response.unwrap();
                    let rest = tokio::spawn(rest.unwrap());
                    tokio::time::sleep(AWAY).await;
                    assert!(!rest.is_finished());
                    let mut read = 0;
                    while let Some(data) = body.chunk().await.unwrap() {
                        read += data.len();
                    }
                    assert_eq!(read, LENGTH);
                });
            }),
        ),
    ]);
}
