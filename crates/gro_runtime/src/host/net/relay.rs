//! A connection's bytes, both ways, between a server and the run's stream, in
//! the network helper. It reads none of them.
//!
//! Each direction ends on its own, and its end is handed on as a half-close, so a
//! server that has answered can go on reading, and a run that has sent its
//! request can go on waiting.
//!
//! How the server's side ended is said before the run's stream ends, and never
//! as an end where it could have been a cut.
//!
//! The run made its stream, and may hold the helper's end too, so it can change
//! that end's flags, whenever it likes, for one ([`RunStream`]).

use std::future::poll_fn;
use std::io;
use std::net::Shutdown;
use std::os::fd::{AsFd as _, OwnedFd};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use gro_sys::helper::{WatchedFd, receive, shut_down};
use tokio::io::{AsyncRead, AsyncWrite, Interest, ReadBuf};
use tokio::time::timeout;

use super::connect::errno;
use super::wire::ServerEnd;

/// The most of each direction held.
const BUFFER: usize = 64 * 1024;

/// How long the last of what the run wrote has to reach the server once the run
/// has closed its stream, as the kernel goes on sending for a socket closed. A
/// run that has ended its half after the server ended its own looks the same. It's
/// only while the run lives, which this process ends with.
pub const DRAIN_LIMIT: Duration = Duration::from_secs(30);

/// The helper's end of a stream the run made, and may share.
///
/// Every call on it returns at once whatever its flags, which the run can change,
/// or the one thread every connection is on would wait for what may never come.
/// It can still wait on another reader of the same end, which the run may have
/// given a program: the kernel lets in one reader at a time, for as long as its
/// copy takes, and a copy to memory mapped from a file waits for the file's bytes.
/// On a filesystem that has stopped answering, they never come.
#[derive(Debug)]
pub struct RunStream {
    stream: WatchedFd,
    /// The stream again, registered to be ready at a hang-up and nothing before:
    /// for a priority event, which a unix stream has only for out-of-band data. No
    /// run of ours sends any, and one that does is taken to have hung up.
    hang_up: WatchedFd,
}

impl RunStream {
    /// Watches `stream`, a connected unix stream, on the current tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns why it couldn't be: this process has no room for a descriptor, or
    /// the reactor's error.
    pub fn new(stream: OwnedFd) -> io::Result<Self> {
        let hang_up = WatchedFd::new(stream.try_clone()?, Interest::PRIORITY)?;
        let stream = WatchedFd::new(stream, Interest::READABLE | Interest::WRITABLE)?;
        Ok(Self { stream, hang_up })
    }

    /// Ready once the run has closed its end, and from there on.
    ///
    /// Its close is told from its half-close by the hang-up alone.
    pub fn poll_hang_up(&self, cx: &mut Context<'_>) -> Poll<()> {
        self.hang_up.poll_ready(cx).map(drop)
    }

    /// Fails what the run writes from here, which nothing will read, a write
    /// already waiting for room among it.
    ///
    /// That one wakes only as there's room, so what's queued is read into
    /// `scratch` and dropped. No more joins it.
    fn refuse_writes(&self, scratch: &mut [u8]) {
        let _ = shut_down(self.stream.as_fd(), Shutdown::Read);
        while receive(self.stream.as_fd(), scratch).is_ok_and(|length| length > 0) {}
    }
}

impl AsyncRead for RunStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let length = ready!(self.stream.poll_receive(cx, buffer.initialize_unfilled()))?;
        buffer.advance(length);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for RunStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.stream.poll_send(cx, bytes)
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(shut_down(self.stream.as_fd(), Shutdown::Write))
    }
}

/// Relays between `server` and `run` until both directions have ended, or the
/// run has closed its stream and what it wrote is sent, or `drain_limit` is up.
///
/// `say` is given how the server's side ended, and awaited before `run` reads as
/// ended. It isn't called where the run closed its stream first.
pub async fn relay<S>(
    mut server: S,
    mut run: RunStream,
    drain_limit: Duration,
    say: impl AsyncFnOnce(ServerEnd),
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut down = Way::new();
    let mut up = Up::new();
    let ended = poll_fn(|cx| {
        // looked for whatever the directions wait on, or a server that takes no
        // more would hold a connection the run has dropped
        if run.poll_hang_up(cx).is_ready() {
            return Poll::Ready(None);
        }
        // the server's side first: a write that fails takes a reset's error with
        // it, and the read after it sees an end
        let ended = down.poll_copy(&mut server, &mut run, cx);
        let _ = up.poll(&mut server, &mut run, cx);
        Poll::Ready(match ready!(ended) {
            Ok(()) => Some(up.failed.map_or(Ok(()), Err)),
            Err(Stopped::Reading(errno)) => Some(Err(errno)),
            Err(Stopped::Writing(_)) => None,
        })
    })
    .await;
    match ended {
        Some(Ok(())) => {
            say(Ok(())).await;
            // one the run has closed meanwhile is no failure
            let _ = poll_fn(|cx| Pin::new(&mut run).poll_shutdown(cx)).await;
        }
        Some(cut) => {
            say(cut).await;
            return;
        }
        None => {}
    }
    // the server may go on reading
    let is_sent = poll_fn(|cx| match up.poll(&mut server, &mut run, cx) {
        Poll::Ready(()) => Poll::Ready(true),
        Poll::Pending if run.poll_hang_up(cx).is_ready() => Poll::Ready(false),
        Poll::Pending => Poll::Pending,
    })
    .await;
    if !is_sent {
        // cut short, it's lost, as it is with a server that never reads it
        let _ = timeout(
            drain_limit,
            poll_fn(|cx| up.poll(&mut server, &mut run, cx)),
        )
        .await;
    }
}

/// One direction.
struct Way {
    buffer: Box<[u8]>,
    /// What of it is still to be written.
    start: usize,
    end: usize,
    /// Whether there's no more to read.
    is_read: bool,
}

/// What stopped a direction before its end, and the error's number.
enum Stopped {
    Reading(i32),
    Writing(i32),
}

impl Way {
    fn new() -> Self {
        Self {
            buffer: vec![0; BUFFER].into(),
            start: 0,
            end: 0,
            is_read: false,
        }
    }

    /// Moves bytes until `from` has ended and all of them are written.
    fn poll_copy(
        &mut self,
        from: &mut (impl AsyncRead + Unpin),
        to: &mut (impl AsyncWrite + Unpin),
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), Stopped>> {
        let writing = |error: io::Error| Stopped::Writing(errno(&error));
        loop {
            while self.start < self.end {
                let bytes = &self.buffer[self.start..self.end];
                self.start += ready!(Pin::new(&mut *to).poll_write(cx, bytes)).map_err(writing)?;
            }
            if self.is_read {
                return Pin::new(&mut *to).poll_flush(cx).map_err(writing);
            }
            let mut buffer = ReadBuf::new(&mut self.buffer);
            let Poll::Ready(read) = Pin::new(&mut *from).poll_read(cx, &mut buffer) else {
                ready!(Pin::new(&mut *to).poll_flush(cx)).map_err(writing)?;
                return Poll::Pending;
            };
            read.map_err(|error| Stopped::Reading(errno(&error)))?;
            (self.start, self.end) = (0, buffer.filled().len());
            self.is_read = self.end == 0;
        }
    }
}

/// The run's bytes to the server.
struct Up {
    way: Way,
    is_done: bool,
    /// The error's number, where the server reset the connection before its own
    /// end.
    failed: Option<i32>,
}

impl Up {
    fn new() -> Self {
        Self {
            way: Way::new(),
            is_done: false,
            failed: None,
        }
    }

    /// Ready once they're all sent and the server told so, or it takes no more.
    /// Either way the server is still to be read.
    fn poll(
        &mut self,
        server: &mut (impl AsyncRead + AsyncWrite + Unpin),
        run: &mut RunStream,
        cx: &mut Context<'_>,
    ) -> Poll<()> {
        if self.is_done {
            return Poll::Ready(());
        }
        match ready!(self.way.poll_copy(run, server, cx)) {
            // the server's own end says whether it mattered
            Ok(()) => {
                let _ = ready!(Pin::new(server).poll_shutdown(cx));
            }
            Err(Stopped::Writing(errno)) => {
                // a reset after the server's end is `EPIPE`, and takes nothing
                // from what the server sent
                self.failed = Some(errno).filter(|errno| *errno != libc::EPIPE);
                // the run's next write fails, where it would wait forever
                run.refuse_writes(&mut self.way.buffer);
            }
            // the run closed with bytes unread
            Err(Stopped::Reading(_)) => {}
        }
        self.is_done = true;
        Poll::Ready(())
    }
}

#[cfg(test)]
mod tests;
