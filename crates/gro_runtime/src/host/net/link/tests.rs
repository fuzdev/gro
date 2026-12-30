//! The run's side against a helper the test scripts, its replies whole and
//! hostile.

use std::net::{IpAddr, Ipv4Addr};
use std::os::fd::OwnedFd;

use gro_sys::helper::{control_pair, receive_with_fd, send};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::task::{LocalSet, spawn_local};
use tokio::time::timeout;
use url::Host;

use super::super::addresses::AddressRefusal;
use super::super::http1::exchange::{ChunkSource, RequestBody, SourceFailed, exchange};
use super::super::http1::request::RequestHead;
use super::super::http1::waiting::WaitLimits;
use super::super::testing::block_on;
use super::super::wire::Cut;
use super::*;

/// Long enough for what's already on its way.
const MOMENT: Duration = Duration::from_millis(20);

const ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 80);

/// The helper's end, the test's.
struct Script {
    pair: WatchedFd,
    /// The stream each request brought, by its slot, until it's dropped or taken.
    streams: Mutex<BTreeMap<usize, OwnedFd>>,
}

impl Script {
    async fn receive(&self, message: &mut [u8]) -> io::Result<(usize, Option<OwnedFd>)> {
        self.pair
            .async_io(Interest::READABLE, |pair| receive_with_fd(pair, message))
            .await
    }

    /// The next request.
    async fn request(&self) -> Request {
        let mut message = [0; MESSAGE_LIMIT];
        let (length, stream) = self.receive(&mut message).await.unwrap();
        let request = Request::decode(&message[..length]).unwrap();
        let slot = request.slot.index();
        self.streams.lock().unwrap().insert(slot, stream.unwrap());
        request
    }

    fn say(&self, slot: Slot, reply: &Reply) {
        send(self.pair.as_fd(), &reply.encode(slot)).unwrap();
    }

    /// Says `last` of `slot`'s connection, its stream closed before.
    fn finish(&self, slot: Slot, last: &Reply) {
        self.streams.lock().unwrap().remove(&slot.index());
        self.say(slot, last);
    }

    /// The stream `slot`'s request brought.
    fn stream(&self, slot: Slot) -> UnixStream {
        let stream = self.streams.lock().unwrap().remove(&slot.index());
        let stream = StdUnixStream::from(stream.unwrap());
        stream.set_nonblocking(true).unwrap();
        UnixStream::from_std(stream).unwrap()
    }

    /// Answers `slot`'s request as connected, giving its stream.
    fn connected(&self, slot: Slot) -> UnixStream {
        self.say(slot, &Reply::Connected(ADDRESS));
        self.stream(slot)
    }

    /// Waits until the link has closed the pair.
    async fn closed(&self) {
        let mut message = [0; MESSAGE_LIMIT];
        while self
            .receive(&mut message)
            .await
            .is_ok_and(|(length, _)| length > 0)
        {}
    }
}

fn endpoint(port: u16) -> Endpoint {
    Endpoint {
        host: Host::Domain("a.test".to_owned()),
        port,
    }
}

fn linked(wait_limit: Duration) -> (Link, Script) {
    let (ours, theirs) = control_pair().unwrap();
    let link = Link::new(ReadyHelper(ours.into()), wait_limit).unwrap();
    let pair = WatchedFd::new(theirs, Interest::READABLE | Interest::WRITABLE).unwrap();
    let streams = Mutex::default();
    (link, Script { pair, streams })
}

/// A link, and one connection of it with the helper's end and its slot.
async fn connected() -> (Link, Script, LinkStream, UnixStream, Slot) {
    let (link, script) = linked(WAIT_LIMIT);
    let endpoint = endpoint(80);
    let (stream, (server, slot)) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
        let slot = script.request().await.slot;
        (script.connected(slot), slot)
    });
    (link, script, stream.unwrap(), server, slot)
}

/// A connection carries bytes both ways, and ends where the server did.
#[test]
fn a_connection_ends_as_the_server_did() {
    block_on(async {
        for (ended, expected) in [
            (Ok(()), Ok(())),
            (
                Err(Cut::System(libc::ECONNRESET)),
                Err(io::ErrorKind::ConnectionReset),
            ),
        ] {
            let (_link, script, mut stream, mut server, slot) = connected().await;
            assert_eq!(stream.address, ADDRESS);
            stream.write_all(b"ask").await.unwrap();
            stream.shutdown().await.unwrap();
            let mut asked = Vec::new();
            server.read_to_end(&mut asked).await.unwrap();
            assert_eq!(asked, b"ask");
            server.write_all(b"answer").await.unwrap();
            script.say(slot, &Reply::ServerEnded(ended));
            drop(server);
            script.say(slot, &Reply::Closed);
            let mut answer = Vec::new();
            let read = stream.read_to_end(&mut answer).await;
            assert_eq!(answer, b"answer");
            assert_eq!(read.map(drop).map_err(|error| error.kind()), expected);
        }
    });
}

/// The helper's word is how the server ended, though the helper left some of the
/// upload unread, which the kernel makes an error of on the pair: an end is one,
/// and a cut, or nothing said, is none.
#[test]
fn an_upload_left_unread_changes_no_end() {
    block_on(async {
        for (ended, expected) in [
            (Some(Ok(())), Ok(())),
            (
                Some(Err(Cut::System(libc::ETIMEDOUT))),
                Err(io::ErrorKind::TimedOut),
            ),
            (None, Err(io::ErrorKind::UnexpectedEof)),
        ] {
            let (_link, script, mut stream, mut server, slot) = connected().await;
            stream.write_all(b"unread").await.unwrap();
            server.write_all(b"answer").await.unwrap();
            if let Some(ended) = ended {
                script.say(slot, &Reply::ServerEnded(ended));
            }
            drop(server);
            script.say(slot, &Reply::Closed);
            let mut answer = Vec::new();
            let read = stream.read_to_end(&mut answer).await;
            assert_eq!(answer, b"answer");
            assert_eq!(read.map(drop).map_err(|error| error.kind()), expected);
        }
    });
}

/// A stream that ends with nothing said of the server is cut, whether the helper
/// goes on or ends.
#[test]
fn a_stream_that_only_closes_is_cut() {
    block_on(async {
        for goes_on in [true, false] {
            let (_link, script, mut stream, mut server, slot) = connected().await;
            server.write_all(b"part").await.unwrap();
            drop(server);
            let kept = goes_on.then_some(script);
            if let Some(script) = &kept {
                script.say(slot, &Reply::Closed);
            }
            let mut bytes = Vec::new();
            let cut = stream.read_to_end(&mut bytes).await.unwrap_err();
            assert_eq!(bytes, b"part");
            assert_eq!(cut.kind(), io::ErrorKind::UnexpectedEof);
        }
    });
}

#[test]
fn a_refusal_comes_as_it_was_said() {
    block_on(async {
        let (link, script) = linked(WAIT_LIMIT);
        let endpoint = endpoint(80);
        for failure in [
            ConnectFailure::NotGranted,
            ConnectFailure::Address(AddressRefusal::of(ADDRESS.ip())),
            ConnectFailure::Lookup {
                why: "why".to_owned(),
                number: libc::EAI_AGAIN,
            },
        ] {
            let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
                let request = script.request().await;
                assert_eq!(request.endpoint, endpoint);
                script.finish(request.slot, &Reply::Refused(failure.clone()));
            });
            // the run's own endpoint, whatever the helper says
            assert_eq!(refused.unwrap_err(), failed(&endpoint, failure));
        }
    });
}

/// A request the helper has no descriptor for is made again as it lets go of each
/// connection the run had, those it lets go of before it answers among them, and
/// has the helper's answer once it has let go of all of them.
#[test]
fn a_request_with_no_room_waits_for_what_was_let_go() {
    let full = || Reply::Refused(ConnectFailure::Unmade(libc::EMFILE));
    block_on(async {
        let (link, script) = linked(WAIT_LIMIT);
        let endpoint = endpoint(80);
        let mut held = Vec::new();
        for _ in 0..5 {
            let (stream, slot) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
                let slot = script.request().await.slot;
                script.say(slot, &Reply::Connected(ADDRESS));
                slot
            });
            held.push((stream.unwrap(), slot));
        }
        // one stays open, and is waited for by none
        let kept = held.pop().unwrap();
        let let_go: Vec<Slot> = held.into_iter().map(|(_, slot)| slot).collect();
        let script_ends = async {
            let slot = script.request().await.slot;
            script.finish(let_go[0], &Reply::Closed);
            script.finish(let_go[1], &Reply::Closed);
            script.finish(slot, &full());
            // made again with no wait, once for both, and then with one for each
            for ended in &let_go[2..] {
                let slot = script.request().await.slot;
                script.finish(slot, &full());
                assert!(timeout(MOMENT, script.request()).await.is_err());
                script.finish(*ended, &Reply::Closed);
            }
            let slot = script.request().await.slot;
            script.finish(slot, &full());
        };
        let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), script_ends);
        let no_room = failed(&endpoint, ConnectFailure::Unmade(libc::EMFILE));
        assert_eq!(refused.unwrap_err(), no_room);
        assert!(timeout(MOMENT, script.request()).await.is_err());

        // one the run lets go of only after is none of those
        let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
            let slot = script.request().await.slot;
            drop(kept);
            script.finish(slot, &full());
        });
        assert_eq!(refused.unwrap_err(), no_room);
    });
}

/// One that waited for a slot waits for what was let go of meanwhile too.
#[test]
fn a_request_with_no_room_waits_for_what_was_let_go_as_it_queued() {
    block_on(async {
        let (link, script) = linked(WAIT_LIMIT);
        let endpoint = endpoint(80);
        let mut held = Vec::new();
        for _ in 0..CONNECTION_LIMIT {
            let (stream, slot) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
                let slot = script.request().await.slot;
                script.say(slot, &Reply::Connected(ADDRESS));
                slot
            });
            held.push((stream.unwrap(), slot));
        }
        let script_ends = async {
            assert!(timeout(MOMENT, script.request()).await.is_err());
            let [first, second] = [held.pop().unwrap().1, held.pop().unwrap().1];
            script.finish(first, &Reply::Closed);
            let slot = script.request().await.slot;
            let full = Reply::Refused(ConnectFailure::Unmade(libc::EMFILE));
            script.finish(slot, &full);
            assert!(timeout(MOMENT, script.request()).await.is_err());
            script.finish(second, &Reply::Closed);
            let slot = script.request().await.slot;
            script.finish(slot, &Reply::Refused(ConnectFailure::NotGranted));
        };
        let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), script_ends);
        let refused = refused.unwrap_err();
        assert_eq!(refused, failed(&endpoint, ConnectFailure::NotGranted));
    });
}

/// Only for want of a descriptor is a request made again, and one that waits to be
/// fails as the helper ends.
#[test]
fn a_request_waits_for_room_alone() {
    block_on(async {
        let (link, script, stream, _server, _slot) = connected().await;
        drop(stream);
        let endpoint = endpoint(80);
        for failure in [
            ConnectFailure::Unmade(libc::EAGAIN),
            ConnectFailure::ConnectTime,
        ] {
            let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
                let slot = script.request().await.slot;
                script.finish(slot, &Reply::Refused(failure.clone()));
            });
            assert_eq!(refused.unwrap_err(), failed(&endpoint, failure));
        }
        let (ended, end) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
            let slot = script.request().await.slot;
            script.finish(slot, &Reply::Refused(ConnectFailure::Unmade(libc::EMFILE)));
            assert!(timeout(MOMENT, script.request()).await.is_err());
            drop(script);
            Instant::now()
        });
        assert_eq!(ended.unwrap_err(), LinkError::Ended);
        // woken by that end, and not by this case's own limit
        assert!(end.elapsed() < Duration::from_secs(30));
    });
}

/// One given up as it waits for room leaves nothing waiting.
#[test]
fn a_request_given_up_as_it_waits_for_room_leaves() {
    block_on(async {
        let (link, script, stream, _server, _slot) = connected().await;
        drop(stream);
        let endpoint = endpoint(80);
        let waiting = || link.0.shared.table().awaiting_room.len();
        tokio::select! {
            biased;
            _ = link.connect(&endpoint, Scheme::Http) => unreachable!("answered"),
            () = async {
                let slot = script.request().await.slot;
                script.finish(slot, &Reply::Refused(ConnectFailure::Unmade(libc::EMFILE)));
                assert!(timeout(MOMENT, script.request()).await.is_err());
                assert_eq!(waiting(), 1);
            } => {}
        }
        assert_eq!(waiting(), 0);
    });
}

/// Every one that waits for room is woken, by the task that polled it last alone.
#[test]
fn all_that_wait_for_room_are_woken_where_last_polled() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Woken(AtomicUsize);
    impl std::task::Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    block_on(async {
        let (link, _script) = linked(WAIT_LIMIT);
        let tasks = [(), (), ()].map(|()| Arc::new(Woken(AtomicUsize::new(0))));
        let woken = || tasks.each_ref().map(|task| task.0.load(Ordering::Relaxed));
        {
            let mut first = pin!(link.room_past(0));
            let mut second = pin!(link.room_past(0));
            let poll = |waiting: Pin<&mut dyn Future<Output = u64>>, task: usize| {
                let waker = Waker::from(Arc::clone(&tasks[task]));
                assert!(waiting.poll(&mut Context::from_waker(&waker)).is_pending());
            };
            poll(first.as_mut(), 0);
            poll(second.as_mut(), 1);
            poll(first.as_mut(), 2);
            link.0.shared.table().wake_awaiting_room();
            assert_eq!(woken(), [0, 1, 1]);
        }
        // given up once woken, they leave nothing either
        link.0.shared.table().wake_awaiting_room();
        assert_eq!(woken(), [0, 1, 1]);
    });
}

/// What waits fails as the helper ends, and everything after.
#[test]
fn a_helper_that_ends_fails_what_waits() {
    block_on(async {
        let (link, script) = linked(WAIT_LIMIT);
        let endpoint = endpoint(80);
        let (asked, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
            script.request().await;
            drop(script);
        });
        assert_eq!(asked.unwrap_err(), LinkError::Ended);
        assert_eq!(
            link.connect(&endpoint, Scheme::Http).await.unwrap_err(),
            LinkError::Ended
        );
    });
}

/// What the helper can't mean, in answer to a request, ends the link, and the
/// helper is hung up on.
#[test]
fn a_reply_no_request_is_due_ends_the_link() {
    let first = |reply: &Reply| reply.encode(Slot::all().next().unwrap());
    let refused = Reply::Refused(ConnectFailure::NotGranted);
    for message in [
        vec![0, 255],
        vec![0; MESSAGE_LIMIT + 1],
        // a slot with no connection
        refused.encode(Slot::all().last().unwrap()),
        // whoever asked is still there
        first(&Reply::Closed),
        first(&Reply::ServerEnded(Ok(()))),
    ] {
        block_on(async {
            let (link, script) = linked(WAIT_LIMIT);
            let endpoint = endpoint(80);
            let (failed, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
                script.request().await;
                send(script.pair.as_fd(), &message).unwrap();
                script.closed().await;
            });
            assert_eq!(failed.unwrap_err(), LinkError::Ended, "{message:?}");
        });
    }
}

/// As for a request, said of a connection that's made.
#[test]
fn a_reply_no_connection_is_due_ends_the_link() {
    block_on(async {
        for replies in [
            vec![Reply::Refused(ConnectFailure::NotGranted)],
            vec![Reply::Connected(ADDRESS)],
            vec![
                Reply::ServerEnded(Err(Cut::System(1))),
                Reply::ServerEnded(Ok(())),
            ],
            vec![Reply::Closed, Reply::Closed],
        ] {
            let (link, script, _stream, _server, slot) = connected().await;
            for reply in &replies {
                script.say(slot, reply);
            }
            script.closed().await;
            let failed = link.connect(&endpoint(80), Scheme::Http).await.unwrap_err();
            assert_eq!(failed, LinkError::Ended, "{replies:?}");
        }
    });
}

/// A run has as many connections as there are slots, one more waits until the
/// helper's last word on one, and those waiting go in the order they came.
#[test]
fn a_connection_past_the_limit_waits_its_turn() {
    block_on(LocalSet::new().run_until(async {
        let (link, script) = linked(WAIT_LIMIT);
        let limit = u16::try_from(CONNECTION_LIMIT).unwrap();
        let connects: Vec<_> = (0..limit + 2)
            .map(|port| {
                let link = link.clone();
                spawn_local(
                    async move { link.connect(&endpoint(port), Scheme::Http).await.map(drop) },
                )
            })
            .collect();
        let mut asked = BTreeMap::new();
        for _ in 0..limit {
            let request = script.request().await;
            asked.insert(request.endpoint.port, request.slot);
        }
        assert!(asked.keys().copied().eq(0..limit));
        assert!(timeout(MOMENT, script.request()).await.is_err());
        // dropped unanswered, one keeps its slot until the helper's word on it
        connects[7].abort();
        assert!(timeout(MOMENT, script.request()).await.is_err());
        for (freed, port) in [(7, limit), (3, limit + 1)] {
            let slot = asked[&freed];
            script.finish(slot, &Reply::Refused(ConnectFailure::LookupTime));
            let request = script.request().await;
            assert_eq!((request.slot, request.endpoint.port), (slot, port));
        }
    }));
}

/// Asks for as many connections as there are slots, each left unanswered.
async fn fill(link: &Link, script: &Script) -> Vec<Slot> {
    let mut slots = Vec::new();
    for port in 0..u16::try_from(CONNECTION_LIMIT).unwrap() {
        let link = link.clone();
        spawn_local(async move { link.connect(&endpoint(port), Scheme::Http).await.map(drop) });
        slots.push(script.request().await.slot);
    }
    slots
}

/// A connection waits for as long as others end, each starting its limit again,
/// and fails once none has for all of it.
#[test]
fn a_connection_waits_while_others_end() {
    let limit = Duration::from_secs(1);
    block_on(LocalSet::new().run_until(async {
        let (link, script) = linked(limit);
        let slots = fill(&link, &script).await;
        let began = Instant::now();
        // three before it, which take what's freed
        let ahead: Vec<_> = (0..3)
            .map(|port| {
                let link = link.clone();
                spawn_local(
                    async move { link.connect(&endpoint(port), Scheme::Http).await.map(drop) },
                )
            })
            .collect();
        tokio::task::yield_now().await;
        let ends = async {
            for slot in &slots[..ahead.len()] {
                sleep(limit * 3 / 5).await;
                script.finish(*slot, &Reply::Refused(ConnectFailure::LookupTime));
                script.request().await;
            }
            Instant::now()
        };
        let last = endpoint(80);
        let (full, last_end) = tokio::join!(link.connect(&last, Scheme::Http), ends);
        assert_eq!(full.unwrap_err(), LinkError::Full);
        assert!(last_end - began >= limit * 9 / 5);
        assert!(last_end.elapsed() >= limit, "{:?}", last_end.elapsed());
    }));
}

#[test]
fn a_full_run_s_text_is_its_limits() {
    assert_eq!(
        LinkError::Full.to_string(),
        "the run has 256 connections open, and none ended for 60 seconds"
    );
}

/// One that leaves as it's let in hands its turn to the next.
#[test]
fn a_connection_that_leaves_lets_the_next_in() {
    block_on(LocalSet::new().run_until(async {
        let (link, script) = linked(WAIT_LIMIT);
        let slots = fill(&link, &script).await;
        let first = endpoint(1);
        // polled by this task alone
        let mut leaves = Box::pin(link.connect(&first, Scheme::Http));
        poll_fn(|cx| {
            assert!(leaves.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        let next = link.clone();
        spawn_local(async move { next.connect(&endpoint(2), Scheme::Http).await.map(drop) });
        assert!(timeout(MOMENT, script.request()).await.is_err());
        script.finish(slots[0], &Reply::Refused(ConnectFailure::LookupTime));
        // its turn, and not the next's
        assert!(timeout(MOMENT, script.request()).await.is_err());
        drop(leaves);
        assert_eq!(script.request().await.endpoint.port, 2);
    }));
}

/// A connection that fails before the helper is asked leaves no slot held.
#[test]
fn a_connection_never_asked_for_frees_its_slot() {
    block_on(async {
        let (link, script) = linked(WAIT_LIMIT);
        let too_long = Endpoint {
            host: Host::Domain("a".repeat(300)),
            port: 80,
        };
        for _ in 0..=CONNECTION_LIMIT {
            let unasked = link.connect(&too_long, Scheme::Http).await.unwrap_err();
            assert_eq!(unasked, failed(&too_long, ConnectFailure::NameTooLong));
        }
        let endpoint = endpoint(80);
        let (refused, ()) = tokio::join!(link.connect(&endpoint, Scheme::Http), async {
            let slot = script.request().await.slot;
            script.finish(slot, &Reply::Refused(ConnectFailure::NotGranted));
        });
        assert_eq!(
            refused.unwrap_err(),
            failed(&endpoint, ConnectFailure::NotGranted)
        );
    });
}

/// A connection given up on shows the helper its stream's end, and its slot isn't
/// used again before the helper's last word, which may be any.
#[test]
fn a_connection_given_up_on_closes() {
    block_on(async {
        for answers in [
            &[Reply::Closed][..],
            &[Reply::Refused(ConnectFailure::ConnectTime)],
            &[Reply::Connected(ADDRESS), Reply::Closed],
        ] {
            let (link, script) = linked(WAIT_LIMIT);
            let first = endpoint(80);
            let slot = tokio::select! {
                _ = link.connect(&first, Scheme::Http) => panic!("it was answered"),
                request = script.request() => request.slot,
            };
            assert_eq!(script.stream(slot).read(&mut [0]).await.unwrap(), 0);
            let second = endpoint(81);
            let next = async || {
                let (refused, slot) = tokio::join!(link.connect(&second, Scheme::Http), async {
                    let slot = script.request().await.slot;
                    script.finish(slot, &Reply::Refused(ConnectFailure::NotGranted));
                    slot
                });
                assert_eq!(
                    refused.unwrap_err(),
                    failed(&second, ConnectFailure::NotGranted)
                );
                slot
            };
            assert_ne!(next().await, slot);
            for answer in answers {
                script.say(slot, answer);
            }
            // the replies are taken before the next connection's
            next().await;
            assert_eq!(next().await, slot);
        }
    });
}

/// The helper is hung up on once the link and its connections are gone.
#[test]
fn a_link_dropped_ends_the_helper() {
    block_on(async {
        let (link, script, stream, _server, _slot) = connected().await;
        drop(link);
        assert!(timeout(MOMENT, script.closed()).await.is_err());
        drop(stream);
        script.closed().await;
    });
}

/// The chunks of a request that has none.
struct NoChunks;

impl ChunkSource for NoChunks {
    fn poll_chunk(&mut self, _: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        Poll::Ready(None)
    }
}

/// A server that says nothing for too long, before its response's end or in it, is
/// let go of as the helper sees it, which then has the slot free.
#[test]
fn a_silent_server_s_slot_is_freed() {
    block_on(async {
        for answer in [&b""[..], b"HTTP/1.1 200 \r\nContent-Length: 5\r\n\r\nab"] {
            let (link, script, stream, mut server, slot) = connected().await;
            server.write_all(answer).await.unwrap();
            let limits = WaitLimits {
                headers: if answer.is_empty() {
                    MOMENT
                } else {
                    WAIT_LIMIT
                },
                body: MOMENT,
            };
            let head = RequestHead {
                method: "GET",
                target: "/",
                host: "a.test",
                fields: &[],
            };
            let error = match exchange(stream, &head, RequestBody::<NoChunks>::None, limits).await {
                Err(error) => error,
                Ok(mut response) => {
                    assert_eq!(response.body.chunk().await.unwrap().unwrap(), b"ab");
                    response.body.chunk().await.unwrap_err()
                }
            };
            assert_eq!(error.code(), Some("ETIMEDOUT"));
            let mut asked = Vec::new();
            server.read_to_end(&mut asked).await.unwrap();
            assert_eq!(link.0.shared.table().leaving(), 1);
            script.say(slot, &Reply::Closed);
            timeout(WAIT_LIMIT, async {
                while link.0.shared.table().slots.iter().any(Option::is_some) {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
        }
    });
}
