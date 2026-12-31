//! The network helper: a process beside a boxed run, in a box of its own
//! (`confine/net_helper.rs`), that makes the connections the run was granted and
//! relays their bytes.
//!
//! Kind: a boundary, a separate process. The adversary is code that has taken
//! over the run's process, V8 included. The asset is every host the run wasn't
//! granted, and every address its grant doesn't reach. The run's box makes no
//! socket that reaches past its own loopback, and the helper gives it none: the
//! run makes each stream the helper relays over, and sends the helper one end. So
//! all it can do is ask, by messages parsed as hostile (`wire`), and `connect`
//! judges each.
//!
//! The descriptor a request brings is hostile too. The helper takes one, only a
//! connected unix stream, on which each of its calls returns at once whatever the
//! run does to it (`relay::RunStream`). A run can send one stream with two
//! requests, or a pair's two ends, and gets the bytes of two servers it was
//! granted mixed, or each server's sent to the other, as it could do itself.
//!
//! `https:`'s TLS is made here (`tls`), for the name the grant was asked for, and
//! the run is relayed its plaintext: no key and no certificate reaches the run,
//! and nothing it sends says whether one is good. Which scheme a connection is for
//! is the run's word, so one taken over can ask for a plain connection to a host's
//! TLS port and speak its own TLS there, which a server shared by many names
//! answers for any of them. It could as well ask such a server by `http:`.
//!
//! What the helper doesn't hold:
//!
//! - what the run sends a host it was granted, and the `Host` it names there
//! - what the run's end of the control pair tells whoever holds it. The pair is
//!   made before the run enters its network, so it's a socket of the host's: it
//!   can take a name in the host's abstract namespace, where nothing connects to
//!   it, and by `ioctl` it tells whether the machine has an interface of a guessed
//!   name. The run's denylist refuses the requests that list the interfaces or give
//!   an address (`confine/seccomp/denylist.rs`), which a run with no process list
//!   of its own still reads in `/proc/<pid>/net` of any process in the host's
//!   network
//! - code that takes over the helper, which only its box holds, by port and not
//!   by host. That code relays for a run taken over with it to any address the box
//!   leaves (`confine/net_helper.rs`), and can hand it no descriptor
//!
//! Its life:
//!
//! 1. [`start`] runs this binary again, before the run takes any wall, with an
//!    environment of one variable, one argument, and one descriptor, the pair's
//!    other end, on its stdin. The grant is the pair's first message, sent before
//!    the process is made: any process of the machine may read another's arguments.
//! 2. [`Asked::of_this_process`] tells it from a process someone gave the same
//!    argument, which goes on as any other command. That's a guardrail, since
//!    whoever starts a process can send the message too: such a helper is granted
//!    what its starter names, and reaches nothing its starter couldn't.
//! 3. [`serve`] leaves the run's session, opens the run's pidfd and the file of the
//!    system's certificate authorities, goes in its box, says so, and takes
//!    requests. The file is read at the first request for `https:`, by the
//!    descriptor, so the box has no rule for it.
//! 4. It ends as the run does, however that ends, by the pidfd: the run could
//!    have handed its end of the pair to a program that outlives it. A thread of
//!    its own waits for that, since the run can stall the other: closing a
//!    descriptor it sent can wait, as a TCP socket's does by `SO_LINGER`. It ends
//!    too as that end closes, and at a message that is no request. One wait holds
//!    the process's end back: a read of a stream whose lock a program the run
//!    started holds (`relay::RunStream`).
//!
//! Nothing starts it again. A run whose helper has ended goes on, and its
//! connections fail (`LinkError::Ended`).

#[cfg(feature = "testing")]
pub mod testing;

use std::collections::BTreeSet;
use std::future::poll_fn;
use std::io::{self, Read as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::pin::pin;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use gro_sys::child::Pidfd;
use gro_sys::helper::{
    WatchedFd, is_connected_stream, is_control_end, leave_terminal, peek_message, receive_message,
    receive_with_fd, send,
};
use tokio::io::Interest;
use tokio::task::JoinSet;

use super::connect::{ConnectFailure, Connector, Server, TIME_LIMITS, errno};
use super::hosts::Hosts;
use super::relay::{DRAIN_LIMIT, RunStream, relay};
use super::tls::Tls;
use super::wire::{CONNECTION_LIMIT, Grant, MESSAGE_LIMIT, Reply, Request, Slot, Started};
use crate::BINARY_NAME;
use crate::confine::net_helper::{HelperBoxError, confine_helper};
use crate::confine::run::{HelperEnd, RunClosed};
use crate::error_chain::with_causes;

/// The one argument of the process [`serve`] is to be called in, once
/// [`Asked::of_this_process`] says a run started it.
pub const HELPER_ARG: &str = "net-helper";

/// The stack of the thread that waits for the run's end.
const WATCH_STACK: usize = 64 * 1024;

/// The helper's whole environment. glibc sends a name's two queries, for its IPv4
/// and its IPv6 addresses, by one call that could pass a descriptor, `sendmmsg`,
/// but for a resolver told to send the second once the first is answered. A lookup
/// then takes one round trip more to the name server. It's read after
/// `resolv.conf`, whose options hold beside it.
const RESOLVER_OPTIONS: (&str, &str) = ("RES_OPTIONS", "single-request");

/// How long [`await_ready`] waits, far past what a loaded machine takes.
const START_LIMIT: Duration = Duration::from_secs(30);

/// Why a run has no network helper.
#[derive(Debug, thiserror::Error)]
#[error("failed to start the {BINARY_NAME} process that reaches the network for the run: {0}")]
pub struct HelperStartError(String);

/// Starts the network helper of a run granted `hosts`, each as
/// `Hosts::granted` takes it, before the run takes any wall.
///
/// The helper's box may not be up when this returns: [`await_ready`] says.
///
/// # Errors
///
/// Returns why the process couldn't be started.
pub fn start(closed: RunClosed, hosts: &[String]) -> Result<RunClosed, HelperStartError> {
    closed
        .start_helper(&Grant::encode(hosts), |control| {
            // this process's own file, whatever its path names by now
            Command::new("/proc/self/exe")
                .arg0(BINARY_NAME)
                .arg(HELPER_ARG)
                .env_clear()
                .env(RESOLVER_OPTIONS.0, RESOLVER_OPTIONS.1)
                .current_dir(Path::new("/"))
                .stdin(Stdio::from(control))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                // never waited for: its end shows on the pair
                .map(drop)
        })
        .map_err(|error| HelperStartError(error.to_string()))
}

/// The run's end of the control pair, once the helper's box is up. Made only by
/// [`await_ready`].
#[derive(Debug)]
pub struct ReadyHelper(pub(super) UnixStream);

/// Waits until the helper at the other end of `end` says its box is up.
///
/// # Errors
///
/// Returns why it isn't: the helper's own reason, or that it ended or took too
/// long.
pub fn await_ready(end: HelperEnd) -> Result<ReadyHelper, HelperStartError> {
    started(UnixStream::from(OwnedFd::from(end)), START_LIMIT)
}

/// The helper's first message, waited for as long as `limit`.
fn started(end: UnixStream, limit: Duration) -> Result<ReadyHelper, HelperStartError> {
    let mut message = [0; MESSAGE_LIMIT];
    let started = end.set_read_timeout(Some(limit)).and_then(|()| {
        loop {
            match (&end).read(&mut message) {
                // a read with a limit isn't restarted by the kernel, after `^Z`
                // and `fg` even
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                read => return read,
            }
        }
    });
    let why = match started {
        Ok(length) => match Started::decode(&message[..length]) {
            Some(Started(Ok(()))) => return Ok(ReadyHelper(end)),
            Some(Started(Err(why))) => why,
            None => "it ended as it started".to_owned(),
        },
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => "it took too long".to_owned(),
        Err(error) => error.to_string(),
    };
    Err(HelperStartError(why))
}

/// What a run that started this process as its network helper asked of it: its
/// first message, taken from the pair on stdin.
#[derive(Debug)]
pub struct Asked {
    /// `None` for a message that starts as a grant and isn't one.
    grant: Option<Grant>,
}

impl Asked {
    /// What this process was asked, or `None` where no run started it, its stdin
    /// left as it was. It never waits: a run sends the message before it starts
    /// the process.
    pub fn of_this_process() -> Option<Self> {
        let stdin = io::stdin();
        let stdin = stdin.as_fd();
        if !is_control_end(stdin) {
            return None;
        }
        let mut start = [0; Grant::START.len()];
        let length = peek_message(stdin, &mut start).ok()?;
        // a shorter one leaves zeros after it, and the start ends in one
        if length < start.len() || start != *Grant::START {
            return None;
        }
        let mut message = vec![0; length];
        let received = receive_message(stdin, &mut message);
        Some(Self {
            grant: received.ok().and_then(|_| Grant::decode(&message)),
        })
    }
}

/// The network helper's process, whole, from its one thread, doing what it was
/// `asked`. Returns its exit code.
pub fn serve(asked: Asked) -> u8 {
    serve_by(Tls::system(), asked)
}

/// [`serve`], its `https:` made by `tls`.
fn serve_by(tls: Tls, asked: Asked) -> u8 {
    let Ok(control) = control_end() else {
        return 1;
    };
    let ready = prepare(&control, &tls, asked).map(|hosts| {
        let connector = Connector::new(hosts, tls, TIME_LIMITS);
        // before it says it's ready, so that where this process's user comes to
        // have as many threads as it may, a lookup waits, its limit running
        connector.start_lookup_thread();
        connector
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let Ok(runtime) = runtime else { return 1 };
    let started = Started(ready.as_ref().map(drop).map_err(ToString::to_string));
    let said = send(control.as_fd(), &started.encode());
    let (Ok(connector), Ok(_)) = (ready, said) else {
        return 1;
    };
    let ended = runtime.block_on(requests(control, connector));
    u8::from(ended.is_err())
}

/// The pair's end on stdin, on a descriptor of its own, with every other above
/// stderr closed.
fn control_end() -> io::Result<OwnedFd> {
    // nothing here has opened one yet
    gro_sys::close_inherited_fds()?;
    io::stdin().as_fd().try_clone_to_owned()
}

/// Why the helper can't serve.
#[derive(Debug, thiserror::Error)]
enum PrepareError {
    #[error("its grant can't be read")]
    Grant,
    #[error("it can't watch for the run's end: {0}")]
    Run(#[source] io::Error),
    #[error("it can't leave the terminal: {0}")]
    Terminal(#[source] io::Error),
    #[error("its box didn't go up: {}", with_causes(.0))]
    Box(#[from] HelperBoxError),
}

/// Reads the grant, opens what `tls` reads, goes in the box, and has the process
/// end as the run does.
fn prepare(control: &OwnedFd, tls: &Tls, asked: Asked) -> Result<Hosts, PrepareError> {
    // `ps` would show the name of the link it was run by, `exe`
    let _ = std::fs::write("/proc/self/comm", BINARY_NAME);
    let Grant(hosts) = asked.grant.ok_or(PrepareError::Grant)?;
    let hosts =
        Hosts::granted(hosts.iter().map(String::as_str)).map_err(|_| PrepareError::Grant)?;
    leave_terminal().map_err(PrepareError::Terminal)?;
    let run = Pidfd::of_peer(control.as_fd()).map_err(PrepareError::Run)?;
    // each connection takes three, and as it's made one for each address tried;
    // where the hard limit has less, one fails
    let _ = gro_sys::raise_open_files_limit();
    tls.open();
    confine_helper(hosts.ports())?;
    end_with(run).map_err(PrepareError::Run)?;
    Ok(hosts)
}

/// Ends this process once `run` has exited, whatever its other threads wait on.
fn end_with(run: Pidfd) -> io::Result<()> {
    std::thread::Builder::new()
        .stack_size(WATCH_STACK)
        .spawn(move || {
            // a wait that fails tells nothing of the run, and none is to be outlived
            let _ = run.wait_exited();
            gro_sys::exit_now(0);
        })
        .map(drop)
}

/// The helper's end of the pair, and which slots have a connection.
struct Control {
    pair: WatchedFd,
    taken: Mutex<[bool; CONNECTION_LIMIT]>,
}

impl Control {
    /// Takes `slot`, or returns false where a connection has it.
    fn take(&self, slot: Slot) -> bool {
        let mut slots = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        !std::mem::replace(&mut slots[slot.index()], true)
    }

    /// Says `reply` of `slot`'s connection, waiting for room.
    ///
    /// # Errors
    ///
    /// Returns an error for a run that has closed its end, which hears nothing.
    async fn say(&self, slot: Slot, reply: &Reply) -> io::Result<()> {
        let bytes = reply.encode(slot);
        self.pair
            .async_io(Interest::WRITABLE, |pair| send(pair, &bytes).map(drop))
            .await
    }

    /// Says `last`, the last word on `slot`'s connection, and frees the slot as it
    /// goes out.
    ///
    /// Not before: a run that reads nothing would have a slot for every request it
    /// sends, and this process an answer waiting for each. The slots are held
    /// across the send, so a request the run makes on hearing it finds its slot
    /// free.
    async fn finish(&self, slot: Slot, last: &Reply) {
        let bytes = last.encode(slot);
        let _ = self
            .pair
            .async_io(Interest::WRITABLE, |pair| {
                let mut slots = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
                send(pair, &bytes)?;
                slots[slot.index()] = false;
                Ok(())
            })
            .await;
    }
}

/// Takes requests from `control` until the run closes its end.
///
/// # Errors
///
/// Returns an error for a message that is no request, that asks for a connection
/// in a slot that has one, or that brings anything but one connected unix stream,
/// none of which a run sends unless it has been taken over. Every connection
/// closes with it.
async fn requests(control: OwnedFd, connector: Connector) -> io::Result<()> {
    let control = Arc::new(Control {
        pair: WatchedFd::new(control, Interest::READABLE | Interest::WRITABLE)?,
        taken: Mutex::new([false; CONNECTION_LIMIT]),
    });
    let connector = Arc::new(connector);
    // dropped with this, and each connection with it
    let mut connections = JoinSet::new();
    let mut message = [0; MESSAGE_LIMIT];
    loop {
        while connections.try_join_next().is_some() {}
        let (length, stream) = control
            .pair
            .async_io(Interest::READABLE, |pair| {
                receive_with_fd(pair, &mut message)
            })
            .await?;
        if length == 0 {
            return Ok(());
        }
        let request = Request::decode(&message[..length])
            .filter(|_| {
                stream
                    .as_ref()
                    .is_none_or(|stream| is_connected_stream(stream.as_fd()))
            })
            .filter(|request| control.take(request.slot))
            .ok_or(io::ErrorKind::InvalidData)?;
        connections.spawn(answer(
            request,
            stream,
            Arc::clone(&connector),
            Arc::clone(&control),
        ));
    }
}

/// Makes one connection, says how it went, and relays it to its end over
/// `stream`, which is `None` where this process had no room for it. It gives the
/// connection up, however far it has got, once the run closes its end.
async fn answer(
    request: Request,
    stream: Option<OwnedFd>,
    connector: Arc<Connector>,
    control: Arc<Control>,
) {
    let Request {
        slot,
        scheme,
        endpoint,
    } = request;
    let run = stream
        .ok_or_else(|| io::Error::from_raw_os_error(libc::EMFILE))
        .and_then(RunStream::new);
    let run = match run {
        Ok(run) => run,
        Err(error) => {
            let unmade = ConnectFailure::Unmade(errno(&error));
            return control.finish(slot, &Reply::Refused(unmade)).await;
        }
    };
    let connected = {
        let mut connecting = pin!(connector.connect(&endpoint, scheme));
        poll_fn(|cx| {
            if run.poll_hang_up(cx).is_ready() {
                return Poll::Ready(None);
            }
            connecting.as_mut().poll(cx).map(Some)
        })
        .await
    };
    let last = match connected {
        None => Reply::Closed,
        Some(Err(failure)) => Reply::Refused(failure),
        Some(Ok((server, address))) => {
            if control.say(slot, &Reply::Connected(address)).await.is_ok() {
                let say = async |ended| {
                    let _ = control.say(slot, &Reply::ServerEnded(ended)).await;
                };
                match server {
                    Server::Plain(server) => relay(server, run, DRAIN_LIMIT, say).await,
                    Server::Tls(server) => relay(server, run, DRAIN_LIMIT, say).await,
                }
            }
            Reply::Closed
        }
    };
    control.finish(slot, &last).await;
}

/// The variable that names the hosts a test grants a run, comma-separated, and has
/// the run find its root handle as the global `net`.
///
/// Kind: a test's way in, while no flag grants a host and no program can import the
/// module. Only a build with the `testing` feature reads it, so the binary that
/// ships doesn't hold its name, which `cargo xtask build --verify` checks.
#[cfg(feature = "testing")]
pub const TEST_NET_ENV: &str = "GRO_TEST_NET";

/// The hosts a test grants the run this process starts ([`TEST_NET_ENV`]).
#[cfg(feature = "testing")]
pub fn hosts_of_a_test() -> BTreeSet<String> {
    let named = std::env::var(TEST_NET_ENV).unwrap_or_default();
    let hosts = named.split(',').filter(|host| !host.is_empty());
    hosts.map(str::to_owned).collect()
}

/// None: this build has no `testing` feature.
#[cfg(not(feature = "testing"))]
pub const fn hosts_of_a_test() -> BTreeSet<String> {
    BTreeSet::new()
}

#[cfg(test)]
pub(super) mod tests;
