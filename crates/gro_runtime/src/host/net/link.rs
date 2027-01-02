//! The run's side of its network helper: a connection asked for over the control
//! pair, and its stream, whose end is the server's own only where the helper
//! said so.
//!
//! The run makes the stream's pair and sends the helper one end with the request.
//! It keeps the other from before it asks, so dropping it, at any time, is how it
//! gives the connection up, and it takes no socket the helper made.
//!
//! What the helper says is checked as it comes, since a server could have taken
//! it over: a message that's no reply, or one its connection isn't waiting for,
//! ends the link, as the helper's own end does.

use std::collections::BTreeMap;
use std::future::poll_fn;
use std::io;
use std::net::{Shutdown, SocketAddr};
use std::os::fd::AsFd as _;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker, ready};
use std::time::Duration;

use gro_sys::helper::{WatchedFd, receive_message, send_with_fd, shut_down};
use tokio::io::{AsyncRead, AsyncWrite, Interest, ReadBuf};
use tokio::net::UnixStream;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep};

use super::connect::{ConnectError, ConnectFailure, Scheme, errno};
use super::helper::ReadyHelper;
use super::hosts::Endpoint;
use super::wire::{CONNECTION_LIMIT, MESSAGE_LIMIT, Reply, Request, ServerEnd, Slot};

/// How long a connection waits with none of [`CONNECTION_LIMIT`] ending. Each
/// that ends starts it again, so one that's behind others waits as long as they're
/// let in.
pub const WAIT_LIMIT: Duration = Duration::from_secs(60);

/// Why a run has no connection.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// The helper made none.
    #[error(transparent)]
    Connect(ConnectError),
    /// The run had [`CONNECTION_LIMIT`] connections, and none ended for
    /// [`WAIT_LIMIT`].
    #[error(
        "the run has {CONNECTION_LIMIT} connections open, and none ended for {} seconds",
        WAIT_LIMIT.as_secs()
    )]
    Full,
    /// Nothing listens there on the machine's loopback, in a run whose programs
    /// listen on its own.
    #[error("{0}, on the machine's loopback, not the run's own")]
    NotOwnLoopback(ConnectError),
    /// The helper has ended, and nothing starts another.
    #[error(
        "the process that reaches the network for the run ended, so net.fetch connects no more"
    )]
    Ended,
    /// The run asks for its programs' loopback, and has no socket to reach it by.
    #[error("the box refuses every internet socket here, so no program the run starts can listen")]
    NoSockets,
}

impl LinkError {
    /// The system's name for it ([`ConnectFailure::code`]).
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Connect(error) | Self::NotOwnLoopback(error) => error.failure.code(),
            Self::Full | Self::Ended | Self::NoSockets => None,
        }
    }

    /// This, in a run whose programs listen on a loopback of its own, which the
    /// helper isn't on.
    pub fn apart(self) -> Self {
        match self {
            Self::Connect(error) if error.failure.is_unheard_on_loopback() => {
                Self::NotOwnLoopback(error)
            }
            error => error,
        }
    }
}

/// The run's link to its helper, which ends once this and every [`LinkStream`]
/// of it are dropped.
#[derive(Debug, Clone)]
pub struct Link(Arc<Handle>);

/// What holds the link open.
#[derive(Debug)]
struct Handle {
    shared: Arc<Shared>,
    /// Reads what the helper says, for as long as this is held.
    listener: JoinHandle<()>,
    wait_limit: Duration,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

/// What the listener and every connection share.
#[derive(Debug)]
struct Shared {
    pair: WatchedFd,
    table: Mutex<Table>,
}

#[derive(Debug)]
struct Table {
    /// Each slot's connection, by its index, `None` for a free one.
    slots: Vec<Option<Place>>,
    /// Those waiting for a free slot, the earliest first.
    waiting: BTreeMap<u64, Waker>,
    next_ticket: u64,
    /// When a slot was last freed.
    last_freed: Instant,
    /// How many connections the helper has let go of after the run did.
    let_go: u64,
    /// Those waiting for one more of them, by ticket.
    awaiting_room: BTreeMap<u64, Waker>,
    /// Whether nothing more comes from the helper.
    has_ended: bool,
}

/// A slot's connection. The slot is free again once whoever asked has gone and
/// the helper has said its last word, so the helper never has more of them than
/// this side counts.
#[derive(Debug)]
struct Place {
    phase: Phase,
    /// Whether whoever asked is still there.
    is_held: bool,
    /// The helper's answer, until it's taken.
    answer: Option<Result<SocketAddr, ConnectFailure>>,
    /// How the server's side ended, once the helper has said.
    server_end: Option<ServerEnd>,
    /// Whoever waits for the helper's next word.
    waker: Option<Waker>,
}

/// How far the helper has got with a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// It's asked for, or about to be.
    Asked,
    Connected,
    /// The helper has said its last word.
    Over,
}

impl Shared {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes every message the helper sends, until it ends or sends one it
    /// couldn't mean.
    async fn listen(&self) {
        let mut message = [0; MESSAGE_LIMIT];
        loop {
            let received = self
                .pair
                .async_io(Interest::READABLE, |pair| {
                    receive_message(pair, &mut message)
                })
                .await;
            let taken = received.ok().and_then(|length| {
                let (slot, reply) = Reply::decode(&message[..length])?;
                self.table().take(slot, reply)
            });
            if taken.is_none() {
                // a helper that's still there ends too
                let _ = shut_down(self.pair.as_fd(), Shutdown::Both);
                return self.table().end();
            }
        }
    }
}

impl Table {
    /// Takes `reply`, said of `slot`'s connection, or returns `None` for one that
    /// connection isn't due.
    fn take(&mut self, slot: Slot, reply: Reply) -> Option<()> {
        let place = self.slots[slot.index()].as_mut()?;
        match (place.phase, reply) {
            (Phase::Asked, Reply::Connected(address)) => {
                place.phase = Phase::Connected;
                place.answer = Some(Ok(address));
            }
            (Phase::Asked, Reply::Refused(failure)) => {
                place.phase = Phase::Over;
                place.answer = Some(Err(failure));
            }
            (Phase::Connected, Reply::ServerEnded(ended)) if place.server_end.is_none() => {
                place.server_end = Some(ended);
            }
            (Phase::Connected, Reply::Closed) => place.phase = Phase::Over,
            // whoever asked has gone, and its end of the stream with it
            (Phase::Asked, Reply::Closed) if !place.is_held => place.phase = Phase::Over,
            _ => return None,
        }
        if let Some(waker) = place.waker.take() {
            waker.wake();
        }
        if !place.is_held && place.phase == Phase::Over {
            self.let_go += 1;
            self.wake_awaiting_room();
        }
        self.settle(slot);
        Some(())
    }

    /// How many connections the run has let go of and the helper hasn't, as far as
    /// it has said.
    fn leaving(&self) -> u64 {
        let leaving = |place: &&Place| !place.is_held && place.phase != Phase::Over;
        self.slots.iter().flatten().filter(leaving).count() as u64
    }

    /// [`Self::let_go`], once it's past `seen` or the helper has ended, for the
    /// one waiting with `ticket`.
    fn poll_let_go(&mut self, ticket: u64, seen: u64, cx: &Context<'_>) -> Poll<u64> {
        if self.let_go > seen || self.has_ended {
            return Poll::Ready(self.let_go);
        }
        self.awaiting_room.insert(ticket, cx.waker().clone());
        Poll::Pending
    }

    fn wake_awaiting_room(&mut self) {
        while let Some((_, waker)) = self.awaiting_room.pop_first() {
            waker.wake();
        }
    }

    const fn take_ticket(&mut self) -> u64 {
        self.next_ticket += 1;
        self.next_ticket
    }

    /// Frees `slot` where both sides are through with it.
    fn settle(&mut self, slot: Slot) {
        let place = &mut self.slots[slot.index()];
        if place
            .as_ref()
            .is_some_and(|place| !place.is_held && place.phase == Phase::Over)
        {
            *place = None;
            self.last_freed = Instant::now();
            self.wake_waiting();
        }
    }

    /// Wakes the earliest of those waiting, one for each free slot.
    fn wake_waiting(&self) {
        let free = self.slots.iter().filter(|place| place.is_none()).count();
        for waker in self.waiting.values().take(free) {
            waker.wake_by_ref();
        }
    }

    /// Notes that the helper has ended, for everyone waiting on it.
    fn end(&mut self) {
        self.has_ended = true;
        for place in self.slots.iter_mut().flatten() {
            if let Some(waker) = place.waker.take() {
                waker.wake();
            }
        }
        for waker in self.waiting.values() {
            waker.wake_by_ref();
        }
        self.wake_awaiting_room();
    }

    /// A free slot for the one waiting with `ticket`, once there's one that no
    /// one before it is waiting for.
    fn poll_slot(&mut self, ticket: u64, cx: &Context<'_>) -> Poll<Result<Slot, LinkError>> {
        if self.has_ended {
            return Poll::Ready(Err(LinkError::Ended));
        }
        // as many as there are slots is as good as more
        let before = self.waiting.range(..ticket).take(CONNECTION_LIMIT).count();
        let free = Slot::all()
            .filter(|slot| self.slots[slot.index()].is_none())
            .nth(before);
        let Some(slot) = free else {
            self.waiting.insert(ticket, cx.waker().clone());
            return Poll::Pending;
        };
        self.slots[slot.index()] = Some(Place {
            phase: Phase::Asked,
            is_held: true,
            answer: None,
            server_end: None,
            waker: None,
        });
        Poll::Ready(Ok(slot))
    }
}

impl Link {
    /// The link to `helper`, on the current tokio runtime, whose connections are
    /// to be used on it.
    ///
    /// # Errors
    ///
    /// Returns the reactor's error, or one outside a runtime.
    pub fn new(helper: ReadyHelper, wait_limit: Duration) -> io::Result<Self> {
        let runtime = tokio::runtime::Handle::try_current().map_err(io::Error::other)?;
        let ReadyHelper(pair) = helper;
        let shared = Arc::new(Shared {
            pair: WatchedFd::new(pair.into(), Interest::READABLE | Interest::WRITABLE)?,
            table: Mutex::new(Table {
                slots: std::iter::repeat_with(|| None)
                    .take(CONNECTION_LIMIT)
                    .collect(),
                waiting: BTreeMap::new(),
                next_ticket: 0,
                last_freed: Instant::now(),
                let_go: 0,
                awaiting_room: BTreeMap::new(),
                has_ended: false,
            }),
        });
        let listener = runtime.spawn({
            let shared = Arc::clone(&shared);
            async move { shared.listen().await }
        });
        Ok(Self(Arc::new(Handle {
            shared,
            listener,
            wait_limit,
        })))
    }

    /// Asks the helper for a connection to `endpoint` for `scheme`.
    ///
    /// The helper can read a request before it has seen the run let go of the
    /// connections it did before it asked, whose descriptors it still holds. So
    /// where it has no descriptor for this one, it's asked again as connections let
    /// go of end, until as many have as it held then, one let go of since counting
    /// as one of those. Each ends within the helper's `DRAIN_LIMIT`. It's this side
    /// that waits, since the helper can wait on nothing for a run that could have
    /// been taken over.
    pub async fn connect(
        &self,
        endpoint: &Endpoint,
        scheme: Scheme,
    ) -> Result<LinkStream, LinkError> {
        let mut entry = self.enter().await?;
        // counted as it's about to ask, since it can have waited long for its slot
        let (mut let_go, all_let_go) = {
            let table = self.0.shared.table();
            (table.let_go, table.let_go + table.leaving())
        };
        loop {
            match self.ask(entry, endpoint, scheme).await? {
                Err(ConnectFailure::Unmade(libc::EMFILE)) if let_go < all_let_go => {
                    let_go = self.room_past(let_go).await;
                    entry = self.enter().await?;
                }
                answer => return answer.map_err(|failure| failed(endpoint, failure)),
            }
        }
    }

    /// Asks once, in `entry`'s slot, giving the helper's own answer. An error is
    /// this side's.
    async fn ask(
        &self,
        mut entry: Entry,
        endpoint: &Endpoint,
        scheme: Scheme,
    ) -> Result<Result<LinkStream, ConnectFailure>, LinkError> {
        let request = Request {
            slot: entry.slot,
            scheme,
            endpoint: endpoint.clone(),
        };
        let request = request
            .encode()
            .ok_or_else(|| failed(endpoint, ConnectFailure::NameTooLong))?;
        // this process is at its limit of descriptors, or its user has as many on
        // their way as it may: this connection's failure alone
        let unmade = |error: &io::Error| failed(endpoint, ConnectFailure::Unmade(errno(error)));
        let (stream, helpers) = stream_pair().map_err(|error| unmade(&error))?;
        self.0
            .shared
            .pair
            .async_io(Interest::WRITABLE, |pair| {
                send_with_fd(pair, &request, helpers.as_fd())
            })
            .await
            .map_err(|error| match error.raw_os_error() {
                Some(errno) if errno != libc::EPIPE && errno != libc::ECONNRESET => unmade(&error),
                // the helper has closed the pair, or this runtime is ending
                _ => LinkError::Ended,
            })?;
        entry.is_sent = true;
        // the helper alone holds it from here, so its close shows on the stream
        drop(helpers);
        let answer = poll_fn(|cx| entry.poll(cx, |place| place.answer.take()))
            .await
            .ok_or(LinkError::Ended)?;
        Ok(answer.map(|address| LinkStream {
            stream,
            entry,
            address,
        }))
    }

    /// [`Table::let_go`], once it's past `seen` or the helper has ended.
    async fn room_past(&self, seen: u64) -> u64 {
        let ticket = self.0.shared.table().take_ticket();
        let awaiting = AwaitingRoom { link: self, ticket };
        poll_fn(|cx| {
            let mut table = self.0.shared.table();
            table.poll_let_go(awaiting.ticket, seen, cx)
        })
        .await
    }

    /// A slot, once one is free, for as long as others go on being freed.
    async fn enter(&self) -> Result<Entry, LinkError> {
        let ticket = self.0.shared.table().take_ticket();
        let waiting = Waiting { link: self, ticket };
        let limit = self.0.wait_limit;
        let mut given_up = pin!(sleep(limit));
        let slot = poll_fn(|cx| {
            loop {
                let last_freed = {
                    let mut table = self.0.shared.table();
                    if let Poll::Ready(slot) = table.poll_slot(waiting.ticket, cx) {
                        return Poll::Ready(slot);
                    }
                    table.last_freed
                };
                ready!(given_up.as_mut().poll(cx));
                if last_freed + limit <= Instant::now() {
                    return Poll::Ready(Err(LinkError::Full));
                }
                // one was freed since this was set, for another
                given_up.as_mut().reset(last_freed + limit);
            }
        })
        .await?;
        Ok(Entry {
            link: self.clone(),
            slot,
            is_sent: false,
        })
    }
}

/// The run's error for `failure` of a connection to `endpoint`.
fn failed(endpoint: &Endpoint, failure: ConnectFailure) -> LinkError {
    LinkError::Connect(ConnectError {
        endpoint: endpoint.clone(),
        failure,
    })
}

/// A stream's pair: the run's end, and the one the helper is sent.
fn stream_pair() -> io::Result<(UnixStream, StdUnixStream)> {
    let (ours, helpers) = StdUnixStream::pair()?;
    ours.set_nonblocking(true)?;
    Ok((UnixStream::from_std(ours)?, helpers))
}

/// A place among those waiting for a slot, left as this is dropped.
struct Waiting<'a> {
    link: &'a Link,
    ticket: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut table = self.link.0.shared.table();
        // those after it have one fewer before them
        if table.waiting.remove(&self.ticket).is_some() {
            table.wake_waiting();
        }
    }
}

/// A place among those waiting for the helper to let go of one more connection,
/// left as this is dropped.
struct AwaitingRoom<'a> {
    link: &'a Link,
    ticket: u64,
}

impl Drop for AwaitingRoom<'_> {
    fn drop(&mut self) {
        self.link
            .0
            .shared
            .table()
            .awaiting_room
            .remove(&self.ticket);
    }
}

/// One connection's hold on its slot.
#[derive(Debug)]
struct Entry {
    link: Link,
    slot: Slot,
    /// Whether the helper has been asked, so has a last word to say.
    is_sent: bool,
}

impl Entry {
    /// What `take` finds in this connection's place, or `None` once it never
    /// will: the helper has said its last word, or ended.
    fn poll<R>(
        &self,
        cx: &Context<'_>,
        take: impl FnOnce(&mut Place) -> Option<R>,
    ) -> Poll<Option<R>> {
        let mut table = self.link.0.shared.table();
        let has_ended = table.has_ended;
        let Some(place) = &mut table.slots[self.slot.index()] else {
            return Poll::Ready(None);
        };
        let taken = take(place);
        if taken.is_some() || has_ended || place.phase == Phase::Over {
            return Poll::Ready(taken);
        }
        place.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut table = self.link.0.shared.table();
        if let Some(place) = &mut table.slots[self.slot.index()] {
            place.is_held = false;
            if !self.is_sent {
                place.phase = Phase::Over;
            }
        }
        table.settle(self.slot);
    }
}

/// A connection the helper relays, plaintext here.
///
/// It reads as ended only where the helper said the server ended it. Cut, by the
/// server, the network, or the helper's own end, it's an error, after every
/// byte that came.
#[derive(Debug)]
pub struct LinkStream {
    stream: UnixStream,
    entry: Entry,
    /// The address connected to.
    #[cfg_attr(
        not(any(test, feature = "testing")),
        expect(dead_code, reason = "only tests ask which address the helper chose")
    )]
    pub address: SocketAddr,
}

impl AsyncRead for LinkStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let Self { stream, entry, .. } = self.get_mut();
        let before = buffer.filled().len();
        // an error is the pair's own, for what the run wrote and the helper left
        // unread, so it's an end like any other: the helper has said which
        let read = ready!(Pin::new(stream).poll_read(cx, buffer));
        if read.is_ok() && (buffer.filled().len() > before || buffer.remaining() == 0) {
            return Poll::Ready(Ok(()));
        }
        Poll::Ready(match ready!(entry.poll(cx, |place| place.server_end)) {
            Some(Ok(())) => Ok(()),
            Some(Err(cut)) => Err(cut.into()),
            None => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                LinkError::Ended,
            )),
        })
    }
}

impl AsyncWrite for LinkStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, parts)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests;
