//! Bytes and ends relayed between two real streams, a server's over loopback
//! TCP and the run's over a unix pair.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::Waker;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::task::{JoinHandle, LocalSet, spawn_local};

use super::super::testing::block_on;
use super::*;

/// More than both sockets' buffers and the relay's hold.
const LARGE: usize = 16 * 1024 * 1024;

/// Long enough for what's already on its way.
const MOMENT: Duration = Duration::from_millis(50);

/// A relay between its two peers.
struct Relayed {
    server: TcpStream,
    run: UnixStream,
    relay: JoinHandle<()>,
    /// What was said of the server's end.
    said: Rc<RefCell<Option<ServerEnd>>>,
}

/// Runs `case` with a relay whose drain takes `drain_limit` at most.
fn relayed(drain_limit: Duration, case: impl AsyncFnOnce(Relayed)) {
    block_on(LocalSet::new().run_until(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = TcpStream::connect(address).await.unwrap();
        let (accepted, _) = listener.accept().await.unwrap();
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        theirs.set_nonblocking(true).unwrap();
        let said = Rc::new(RefCell::new(None));
        let relay = spawn_local({
            let said = Rc::clone(&said);
            async move {
                let run = RunStream::new(ours.into()).unwrap();
                relay(accepted, run, drain_limit, async |ended| {
                    assert_eq!(said.replace(Some(ended)), None);
                })
                .await;
            }
        });
        case(Relayed {
            server,
            run: UnixStream::from_std(theirs).unwrap(),
            relay,
            said,
        })
        .await;
    }));
}

/// Closes `stream` with a reset.
fn reset(stream: TcpStream) {
    stream.set_zero_linger().unwrap();
    drop(stream);
}

async fn read_all(stream: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    bytes
}

/// A run that has sent all it will still hears the server, and the server's end
/// is said before the stream's.
#[test]
fn the_run_s_half_close_is_handed_on() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        relayed.run.write_all(b"ask").await.unwrap();
        relayed.run.shutdown().await.unwrap();
        assert_eq!(read_all(&mut relayed.server).await, b"ask");
        assert_eq!(*relayed.said.borrow(), None);
        relayed.server.write_all(b"answer").await.unwrap();
        drop(relayed.server);
        assert_eq!(read_all(&mut relayed.run).await, b"answer");
        assert_eq!(*relayed.said.borrow(), Some(Ok(())));
        relayed.relay.await.unwrap();
    });
}

/// A server that has said all it will still hears the run.
#[test]
fn the_server_s_half_close_is_handed_on() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        relayed.server.write_all(b"early").await.unwrap();
        relayed.server.shutdown().await.unwrap();
        assert_eq!(read_all(&mut relayed.run).await, b"early");
        assert_eq!(*relayed.said.borrow(), Some(Ok(())));
        assert!(!relayed.relay.is_finished());
        relayed.run.write_all(b"late").await.unwrap();
        relayed.run.shutdown().await.unwrap();
        assert_eq!(read_all(&mut relayed.server).await, b"late");
        relayed.relay.await.unwrap();
    });
}

/// More than every buffer, both ways at once, whole and in order.
#[test]
fn bytes_come_whole_both_ways() {
    let bytes = b"0123456789a".repeat(LARGE / 11);
    relayed(DRAIN_LIMIT, async |relayed| {
        let (mut server_reads, mut server_writes) = relayed.server.into_split();
        let (mut run_reads, mut run_writes) = relayed.run.into_split();
        let (at_server, at_run, (), ()) = tokio::join!(
            read_all(&mut server_reads),
            read_all(&mut run_reads),
            async {
                server_writes.write_all(&bytes).await.unwrap();
                server_writes.shutdown().await.unwrap();
            },
            async {
                run_writes.write_all(&bytes).await.unwrap();
                run_writes.shutdown().await.unwrap();
            },
        );
        assert!(at_server == bytes && at_run == bytes);
        relayed.relay.await.unwrap();
    });
}

/// A reset is said as one, before the run's stream ends.
#[test]
fn a_reset_is_no_end() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        relayed.server.write_all(b"part").await.unwrap();
        let mut bytes = [0; 4];
        relayed.run.read_exact(&mut bytes).await.unwrap();
        reset(relayed.server);
        assert_eq!(relayed.run.read(&mut bytes).await.unwrap(), 0);
        assert_eq!(*relayed.said.borrow(), Some(Err(libc::ECONNRESET)));
        relayed.relay.await.unwrap();
    });
}

/// A server whose first write fails with the error of this number, and whose
/// reads see an end from there, as a socket's do once a write has met a reset.
struct FailsAsWritten {
    errno: i32,
    has_failed: bool,
    reader: Option<Waker>,
}

impl AsyncRead for FailsAsWritten {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.has_failed {
            return Poll::Ready(Ok(()));
        }
        self.reader = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl AsyncWrite for FailsAsWritten {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.has_failed = true;
        if let Some(reader) = self.reader.take() {
            reader.wake();
        }
        Poll::Ready(Err(io::Error::from_raw_os_error(self.errno)))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// A reset a write met first leaves the read after it an end, and is said all
/// the same, unless it's the one that follows the server's own end.
#[test]
fn an_end_after_a_failed_write_is_told_from_a_reset() {
    for (errno, expected) in [
        (libc::ECONNRESET, Err(libc::ECONNRESET)),
        (libc::EPIPE, Ok(())),
    ] {
        block_on(async {
            let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
            theirs.set_nonblocking(true).unwrap();
            let mut run = UnixStream::from_std(theirs).unwrap();
            run.write_all(b"ask").await.unwrap();
            let server = FailsAsWritten {
                errno,
                has_failed: false,
                reader: None,
            };
            let said = RefCell::new(None);
            let ours = RunStream::new(ours.into()).unwrap();
            let relayed = relay(server, ours, DRAIN_LIMIT, async |ended| {
                said.replace(Some(ended));
            });
            let ((), bytes) = tokio::join!(relayed, read_all(&mut run));
            assert_eq!(bytes, b"");
            assert_eq!(said.into_inner(), Some(expected));
        });
    }
}

/// A reset while the run is sending is said, and the run's own writes fail from
/// there.
#[test]
fn a_reset_as_the_run_sends_is_no_end() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        let large = vec![0; LARGE];
        let writes = async {
            relayed.run.write_all(&large).await.unwrap_err();
        };
        let resets = async {
            // the relay is waiting to write by now
            tokio::time::sleep(MOMENT).await;
            reset(relayed.server);
        };
        tokio::join!(writes, resets);
        relayed.relay.await.unwrap();
        assert_eq!(*relayed.said.borrow(), Some(Err(libc::ECONNRESET)));
    });
}

/// A run that reads none of an answer until it has sent all it will, as one that
/// speaks HTTP may, isn't left waiting to send what the server takes no more of.
#[test]
fn a_run_that_only_sends_is_told_of_a_reset() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        let large = vec![0; LARGE];
        // more than the run's stream has room for, so the relay waits to write it
        timeout(MOMENT, relayed.server.write_all(&large))
            .await
            .unwrap_err();
        let writes = async {
            timeout(DRAIN_LIMIT, relayed.run.write_all(&large))
                .await
                .unwrap()
                .unwrap_err();
        };
        let resets = async {
            tokio::time::sleep(MOMENT).await;
            reset(relayed.server);
        };
        tokio::join!(writes, resets);
    });
}

/// A server that answers in full and closes with the upload unread has ended as
/// it should, and the upload fails.
#[test]
fn an_answer_before_the_upload_s_end_is_whole() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        let large = vec![0; LARGE];
        let (mut reads, mut writes) = relayed.run.into_split();
        let uploads = async {
            writes.write_all(&large).await.unwrap_err();
        };
        let answers = async {
            tokio::time::sleep(MOMENT).await;
            relayed.server.write_all(b"no").await.unwrap();
            relayed.server.shutdown().await.unwrap();
            assert_eq!(read_all(&mut reads).await, b"no");
            drop(relayed.server);
        };
        tokio::join!(uploads, answers);
        assert_eq!(*relayed.said.borrow(), Some(Ok(())));
        relayed.relay.await.unwrap();
    });
}

/// What a run wrote before it closed reaches the server.
#[test]
fn a_run_that_closes_has_its_bytes_sent() {
    relayed(DRAIN_LIMIT, async |mut relayed| {
        relayed.run.write_all(b"last").await.unwrap();
        drop(relayed.run);
        assert_eq!(read_all(&mut relayed.server).await, b"last");
        relayed.relay.await.unwrap();
        assert_eq!(*relayed.said.borrow(), None);
    });
    // more than the server's side takes before it reads
    relayed(DRAIN_LIMIT, async |mut relayed| {
        let chunk = [0; 4096];
        let mut written = 0;
        while let Ok(wrote) = timeout(MOMENT, relayed.run.write(&chunk)).await {
            written += wrote.unwrap();
        }
        drop(relayed.run);
        tokio::time::sleep(MOMENT).await;
        assert_eq!(read_all(&mut relayed.server).await.len(), written);
        relayed.relay.await.unwrap();
    });
}

/// A run that closes ends the relay to a server that says nothing, and to one
/// that takes nothing once the drain's limit is up.
#[test]
fn a_run_that_closes_ends_the_relay() {
    relayed(DRAIN_LIMIT, async |relayed| {
        drop(relayed.run);
        relayed.relay.await.unwrap();
        drop(relayed.server);
    });
    relayed(MOMENT, async |mut relayed| {
        let large = vec![0; LARGE];
        let write = relayed.run.write_all(&large);
        timeout(MOMENT, write).await.unwrap_err();
        drop(relayed.run);
        relayed.relay.await.unwrap();
        drop(relayed.server);
    });
}
