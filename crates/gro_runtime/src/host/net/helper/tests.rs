//! The helper's loop in this process, asked by the run's side and by a run that
//! has been taken over, and what its first message is read as. Its process and
//! its box are `gro_cli`'s `net_helper` test's.

use std::io::{ErrorKind, Write as _};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::net::UnixDatagram;
use std::sync::mpsc::{Receiver, channel};

use gro_sys::helper::{control_pair, send_with_fd};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use url::Host;

use super::super::addresses::AddressRefusal;
use super::super::connect::{ConnectError, Scheme};
use super::super::hosts::Endpoint;
use super::super::link::{Link, LinkError, WAIT_LIMIT};
use super::super::testing::{block_on, full_listener, trusting_ours};
use super::*;

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// The helper's loop for a run granted `hosts`, `a.test` a name for loopback.
pub(in super::super) async fn serving(control: OwnedFd, hosts: &[&str]) -> io::Result<()> {
    let hosts = Hosts::granted(hosts.iter().copied()).unwrap();
    let names = vec![("a.test", vec![LOOPBACK])];
    requests(
        control,
        Connector::listed(hosts, trusting_ours(), TIME_LIMITS, names, Duration::ZERO),
    )
    .await
}

fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind((LOOPBACK, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn endpoint(host: &str, port: u16) -> Endpoint {
    Endpoint {
        host: Host::parse(host).unwrap(),
        port,
    }
}

/// A connection asked for is made, relayed, and ended, and what wasn't granted
/// is refused by the helper, which goes on.
#[test]
fn a_run_reaches_what_it_was_granted() {
    let (listener, port) = listener();
    let (ours, theirs) = control_pair().unwrap();
    block_on(async {
        let run = async {
            let link = Link::new(ReadyHelper(ours.into()), WAIT_LIMIT).unwrap();
            let loopback = AddressRefusal::of(LOOPBACK);
            for (host, port, failure) in [
                ("b.test", port, ConnectFailure::NotGranted),
                ("127.0.0.1", port, ConnectFailure::NotGranted),
                ("a.test", port, ConnectFailure::Address(loopback)),
                ("localhost", 25, ConnectFailure::BlockedPort),
            ] {
                let endpoint = endpoint(host, port);
                let refused = link.connect(&endpoint, Scheme::Http).await.unwrap_err();
                let expected = ConnectError { endpoint, failure };
                assert_eq!(refused, LinkError::Connect(expected), "{host}");
            }
            let mut stream = link
                .connect(&endpoint("localhost", port), Scheme::Http)
                .await
                .unwrap();
            stream.write_all(b"ask").await.unwrap();
            stream.shutdown().await.unwrap();
            let (accepted, _) = listener.accept().unwrap();
            accepted.set_nonblocking(true).unwrap();
            let mut server = tokio::net::TcpStream::from_std(accepted).unwrap();
            let mut asked = Vec::new();
            server.read_to_end(&mut asked).await.unwrap();
            assert_eq!(asked, b"ask");
            server.write_all(b"answer").await.unwrap();
            drop(server);
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).await.unwrap();
            assert_eq!(answer, b"answer");
        };
        let (served, ()) = tokio::join!(serving(theirs, &["localhost", "a.test"]), run);
        // the run hung up
        served.unwrap();
    });
}

/// Far past what an answer takes, and short of a connection's own limit.
const SOON: Duration = Duration::from_secs(5);

/// A run that has been taken over, on this thread, and its helper on another,
/// whose thread a call that waited would hold.
struct Hostile {
    pair: UnixStream,
    served: Receiver<io::Result<()>>,
}

impl Hostile {
    /// One granted `localhost`, `127.0.0.1`, and `b.test`, whose lookup is never
    /// answered.
    fn start() -> Self {
        let (ours, theirs) = control_pair().unwrap();
        let (says, served) = channel();
        std::thread::spawn(move || {
            let hosts = ["localhost", "127.0.0.1", "b.test"];
            let _ = says.send(block_on(serving(theirs, &hosts)));
        });
        let pair = UnixStream::from(ours);
        pair.set_read_timeout(Some(SOON)).unwrap();
        Self { pair, served }
    }

    /// Asks for a connection in `slot`, sending `stream`.
    fn ask_with(&self, slot: Slot, host: &str, port: u16, stream: impl AsFd) {
        let endpoint = endpoint(host, port);
        let request = Request {
            slot,
            scheme: Scheme::Http,
            endpoint,
        }
        .encode()
        .unwrap();
        send_with_fd(self.pair.as_fd(), &request, stream.as_fd()).unwrap();
    }

    /// Asks for a connection in `slot`, giving the run's end of its stream. The
    /// helper's is one whose flags say to wait, as they do from the start, and
    /// this process goes on sharing it.
    fn ask(&self, slot: Slot, host: &str, port: u16) -> Shared {
        let (ours, helpers) = UnixStream::pair().unwrap();
        self.ask_with(slot, host, port, &helpers);
        ours.set_read_timeout(Some(SOON)).unwrap();
        Shared { ours, helpers }
    }

    /// What the helper says next.
    fn hear(&self) -> (Slot, Reply) {
        let mut message = [0; MESSAGE_LIMIT];
        let length = (&self.pair).read(&mut message).unwrap();
        Reply::decode(&message[..length]).unwrap()
    }

    fn hear_connected(&self, slot: Slot) {
        let (whose, reply) = self.hear();
        assert!(matches!(reply, Reply::Connected(_)), "{reply:?}");
        assert_eq!(whose, slot);
    }

    /// Connects in `slot`, giving the server's end too.
    fn connected(&self, slot: Slot) -> (Shared, TcpStream) {
        let (listener, port) = listener();
        let stream = self.ask(slot, "127.0.0.1", port);
        self.hear_connected(slot);
        let (server, _) = listener.accept().unwrap();
        server.set_read_timeout(Some(SOON)).unwrap();
        (stream, server)
    }

    /// How the helper ended, once this has closed its end or been hung up on.
    fn end(self) -> io::Result<()> {
        let Self { pair, served } = self;
        drop(pair);
        served.recv_timeout(SOON).unwrap()
    }
}

/// A stream's two ends, both this process's.
struct Shared {
    ours: UnixStream,
    helpers: UnixStream,
}

fn slot(index: usize) -> Slot {
    Slot::all().nth(index).unwrap()
}

/// What `stream` holds, up to `length` bytes.
fn read(mut stream: &UnixStream, length: usize) -> Vec<u8> {
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}

/// A message that is no request ends the helper, and every connection with it,
/// with nothing said of how the server's side ended.
#[test]
fn a_message_that_is_no_request_ends_the_helper() {
    let request = |index, port| {
        let slot = slot(index);
        let endpoint = endpoint("localhost", port);
        Request {
            slot,
            scheme: Scheme::Http,
            endpoint,
        }
        .encode()
        .unwrap()
    };
    let stream = || OwnedFd::from(UnixStream::pair().unwrap().0);
    let (tcp_listener, port) = listener();
    let tcp = TcpStream::connect((LOOPBACK, port)).unwrap();
    for (message, brings) in [
        (vec![0], Some(stream())),
        (vec![0; MESSAGE_LIMIT + 1], Some(stream())),
        // the slot that has one
        (request(0, 80), Some(stream())),
        // a request, but for its descriptor
        (request(1, 80), None),
        (request(1, 80), Some(tcp.into())),
        (request(1, 80), Some(tcp_listener.into())),
        (request(1, 80), Some(control_pair().unwrap().0)),
        (request(1, 80), Some(UnixDatagram::pair().unwrap().0.into())),
        (request(1, 80), Some(io::pipe().unwrap().0.into())),
        (
            request(1, 80),
            Some(std::fs::File::open("/dev/zero").unwrap().into()),
        ),
    ] {
        let run = Hostile::start();
        let (Shared { ours, helpers }, _server) = run.connected(slot(0));
        drop(helpers);
        match &brings {
            Some(fd) => send_with_fd(run.pair.as_fd(), &message, fd.as_fd()).unwrap(),
            None => drop(send(run.pair.as_fd(), &message).unwrap()),
        }
        assert_eq!((&ours).read(&mut [0]).unwrap(), 0, "{brings:?}");
        assert_eq!((&run.pair).read(&mut [0]).unwrap(), 0, "{brings:?}");
        let ended = run.end().unwrap_err();
        assert_eq!(ended.kind(), ErrorKind::InvalidData, "{brings:?}");
    }
}

/// A run that asks and reads nothing gets no slot back, so the helper holds no
/// more answers than there are slots, and ends at the request past them.
#[test]
fn a_run_that_reads_no_answer_gets_no_more_slots() {
    let run = Hostile::start();
    let (_ours, helpers) = UnixStream::pair().unwrap();
    // past what the pair's buffer holds the answers of
    for (index, slot) in (0..16).flat_map(|_| Slot::all()).enumerate() {
        // time to answer those before, or a slot could come around while its
        // answer had yet to be tried
        if index.is_multiple_of(CONNECTION_LIMIT / 4) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let endpoint = endpoint("a.test", 80);
        let request = Request {
            slot,
            scheme: Scheme::Http,
            endpoint,
        }
        .encode()
        .unwrap();
        while let Err(error) = send_with_fd(run.pair.as_fd(), &request, helpers.as_fd()) {
            if error.kind() != ErrorKind::WouldBlock {
                let ended = run.end().unwrap_err();
                assert_eq!(ended.kind(), ErrorKind::InvalidData);
                return;
            }
            std::thread::yield_now();
        }
    }
    panic!("each request had a slot");
}

/// How a connection comes to a stage, by the stage's name.
type Stage<'a> = (&'a str, &'a dyn Fn(&Hostile) -> (Shared, Option<TcpStream>));

/// The run shares its stream's flags with the helper, whose thread waits on none
/// of them, at any stage: it goes on answering, and ends as it's hung up on, though
/// the run's end is never closed.
#[test]
fn a_stream_whose_flags_say_to_wait_holds_up_nothing() {
    // takes no connection for as long as this runtime is held
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (_full, _held, full) = runtime.block_on(full_listener());
    let large = vec![0; 16 * 1024 * 1024];
    let stages: [Stage<'_>; 6] = [
        ("looking up", &|run| (run.ask(slot(0), "b.test", 80), None)),
        ("connecting", &|run| {
            (run.ask(slot(0), "127.0.0.1", full), None)
        }),
        ("connected", &|run| {
            let (stream, server) = run.connected(slot(0));
            (stream, Some(server))
        }),
        ("reading what's there", &|run| {
            let (stream, mut server) = run.connected(slot(0));
            (&stream.ours).write_all(b"x").unwrap();
            server.read_exact(&mut [0]).unwrap();
            (stream, Some(server))
        }),
        ("writing with no room", &|run| {
            let (stream, server) = run.connected(slot(0));
            server.set_nonblocking(true).unwrap();
            while write_some(&server, &large) {}
            (stream, Some(server))
        }),
        ("sending the last of it", &|run| {
            let (Shared { ours, helpers }, server) = run.connected(slot(0));
            ours.set_nonblocking(true).unwrap();
            while write_some(&ours, &large) {}
            // half its end, so the rest is still to be sent
            ours.shutdown(Shutdown::Write).unwrap();
            (Shared { ours, helpers }, Some(server))
        }),
    ];
    for (name, stage) in stages {
        let run = Hostile::start();
        let (stream, _server) = stage(&run);
        for shared in [&stream.ours, &stream.helpers] {
            shared.set_nonblocking(true).unwrap();
            shared.set_nonblocking(false).unwrap();
        }
        println!("{name}");
        let (other, mut server) = run.connected(slot(1));
        server.write_all(b"answer").unwrap();
        assert_eq!(read(&other.ours, 6), b"answer");
        run.end().unwrap();
    }
}

/// Writes of `bytes` what there's room for, or returns false once there has been
/// none for a moment.
fn write_some(mut stream: impl io::Write, bytes: &[u8]) -> bool {
    (0..20).any(|_| {
        let wrote = stream.write(bytes).is_ok();
        if !wrote {
            std::thread::sleep(Duration::from_millis(5));
        }
        wrote
    })
}

/// A run that closes its end gives the connection up, however far it has got: the
/// helper says so, and the slot is free.
#[test]
fn a_connection_given_up_on_frees_its_slot() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (_full, _held, full) = runtime.block_on(full_listener());
    let run = Hostile::start();
    let first = slot(0);
    let mut others = Vec::new();
    for (index, (host, port)) in [("b.test", 80), ("127.0.0.1", full)]
        .into_iter()
        .enumerate()
    {
        for waits in [false, true] {
            let stream = run.ask(first, host, port);
            // before the helper has read the request, or once it has, as it has the
            // one after
            others.extend(waits.then(|| run.connected(slot(index + 1))));
            drop(stream);
            assert_eq!(run.hear(), (first, Reply::Closed), "{host}");
        }
    }
    let last = run.connected(first);
    run.end().unwrap();
    // held until then, since a run that ends with a reply unread is a reset
    drop((others, last));
}

/// As many connections given up on as there are slots leave none waiting.
#[test]
fn connections_given_up_on_hold_up_no_other() {
    let (_listener, port) = listener();
    let (ours, theirs) = control_pair().unwrap();
    block_on(async {
        let run = async {
            let link = Link::new(ReadyHelper(ours.into()), WAIT_LIMIT).unwrap();
            let never = endpoint("b.test", 80);
            let mut asked: Vec<_> = (0..CONNECTION_LIMIT)
                .map(|_| Box::pin(link.connect(&never, Scheme::Http)))
                .collect();
            poll_fn(|cx| {
                for connect in &mut asked {
                    assert!(connect.as_mut().poll(cx).is_pending());
                }
                Poll::Ready(())
            })
            .await;
            drop(asked);
            let answers = endpoint("localhost", port);
            tokio::time::timeout(SOON, link.connect(&answers, Scheme::Http))
                .await
                .unwrap()
                .unwrap();
        };
        let (served, ()) = tokio::join!(serving(theirs, &["localhost", "b.test"]), run);
        served.unwrap();
    });
}

/// One stream sent with two requests carries both servers' bytes, and a pair whose
/// ends are each sent carries one server's to the other. The helper goes on, and
/// ends with the run, though neither pair is ever closed.
#[test]
fn a_stream_sent_twice_only_mixes_what_was_granted() {
    let run = Hostile::start();
    let (stream, mut first) = run.connected(slot(0));
    let (listener, port) = listener();
    run.ask_with(slot(1), "127.0.0.1", port, &stream.helpers);
    run.hear_connected(slot(1));
    let (mut second, _) = listener.accept().unwrap();
    first.write_all(b"a").unwrap();
    second.write_all(b"a").unwrap();
    assert_eq!(read(&stream.ours, 2), b"aa");

    let (one, other) = UnixStream::pair().unwrap();
    let mut servers = [(slot(2), one), (slot(3), other)].map(|(slot, end)| {
        run.ask_with(slot, "127.0.0.1", port, end);
        run.hear_connected(slot);
        let (server, _) = listener.accept().unwrap();
        server.set_read_timeout(Some(SOON)).unwrap();
        server
    });
    servers[0].write_all(b"across").unwrap();
    let mut bytes = [0; 6];
    servers[1].read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"across");
    run.end().unwrap();
}

#[test]
fn a_helper_that_never_starts_says_why() {
    for (message, why) in [
        (Some(Started(Err("why".to_owned())).encode()), "why"),
        (Some(vec![9]), "it ended as it started"),
        (None, "it ended as it started"),
    ] {
        let (ours, theirs) = control_pair().unwrap();
        if let Some(message) = message {
            send(theirs.as_fd(), &message).unwrap();
        }
        drop(theirs);
        assert_eq!(started(ours.into(), START_LIMIT).unwrap_err().0, why);
    }
    let (ours, _theirs) = control_pair().unwrap();
    let late = started(ours.into(), Duration::from_millis(1)).unwrap_err();
    assert_eq!(late.0, "it took too long");
}
