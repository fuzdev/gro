//! A process list of the run's own: a pid namespace with a `/proc` that shows
//! it, made with the run's other namespaces before its box goes up.
//!
//! [`enter`] makes it by one `clone` and one `fork`, and what calls it goes on
//! as the last of three processes:
//!
//! - **The outer**, the process that called, whose pid the caller of the
//!   program knows. It never returns: it waits for the run, passes on a signal
//!   a process sent it, gives the terminal back ([`Terminal`]), and ends as
//!   the run ended, by the same exit code or the same signal.
//! - **Process 1** of the new list, which the kernel ends with everything in
//!   the list once it ends. It only reaps, and tells the outer how the run
//!   ended.
//! - **The run**, which returns from [`enter`] in a user, a network, a mount,
//!   and a pid namespace of its own, holding every capability in them. Its pid
//!   is random, since a list numbers its processes from 1 and two runs would
//!   share theirs otherwise, and what a program names by its pid with them. A
//!   kernel built without checkpoint and restore gives it 2.
//!
//! # What it holds
//!
//! It's a boundary, the kernel's, short of a bug of the kernel's. Its
//! adversary is a program the run starts, and code that has taken over the run;
//! what it keeps from them is every process outside the run: its command line,
//! its environment, its status, a signal to it, and the machine's network
//! state, which `/proc/net` shows of the network namespace of who reads it. In
//! the list a process outside has no pid, so no call names one, and the
//! `/proc` in place shows none. Two calls on a group reach further, where the
//! run's is the group it was started in: one that names its caller's own
//! group (`kill(0)`, `setpriority`) reaches the group's members outside the
//! list, as before, and Landlock's signal scope is what refuses the signal.
//!
//! It's no wall between the run and its programs, which see each other's
//! processes; the boxes nested in the run's are.
//!
//! # What ends
//!
//! Everything in the list ends with process 1, and process 1 with the run or
//! the outer, a background process a program left among them. After a run
//! that ended on its own the outer reaps it before it ends, waiting a bounded while
//! (`END_WAIT`), so nothing of the run is left when its caller goes on, and what the
//! caller reads of the time and memory the outer took (`wait4`) counts the run's.
//!
//! A run ended by a signal it passed on to its programs (`SIGINT`, `SIGTERM`,
//! `SIGHUP`, [`crate::signal`]) ends at once, and the outer with it, while its
//! programs may be handling the signal still, for as long as they take, as they
//! would with no list: process 1 then outlives the outer, and stays until nothing
//! else of the list is left. A program that ignores the signal, or was never sent
//! it, lives on so, with process 1 idle beside it. What the run took isn't counted
//! to the outer's caller then, since only what's reaped is. A second signal is the
//! programs' alone: a terminal's reaches those of its foreground group themselves,
//! and process 1 takes no signal but `SIGKILL` from outside the list, which ends it
//! all.
//!
//! # The outer and process 1
//!
//! Neither is in the box, so each gives up what it doesn't need before the run
//! goes on: every descriptor but the ones it waits on, and the terminal's where
//! there's one, its capabilities, its core dumps, and its memory to a reader.
//! The run reaches the outer by one socket, whose messages carry nothing:
//! whatever is sent on it, all it does is what [`Terminal`] says of the
//! terminal's foreground.

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::child::{Ended, Pidfd, default_child_signal};
use crate::helper::{control_pair, receive_message, receive_with_fd, send, send_with_fd};
use crate::mounts::{MountNamespace, mount_proc};
use crate::namespace::{NamespaceError, NamespaceRefused, Refusal, UserNetNamespace, checked};
use crate::process::process_group_is_gone;
use crate::signal::{
    GUARDING_SIGNALS, end_by, hold_signals, is_a_process_s, is_passed_on, restore_signals,
    signal_set,
};
use crate::terminal::{controlling_stdio, foreground, give_foreground};
use crate::{Resource, exit_now, lower_hard_limit, set_not_dumpable};

/// How long the outer waits, after a run that ended on its own, for the rest of
/// the list to have ended: past it a process the kernel can't end yet, waiting on a
/// disk or a server, is left to it.
const END_WAIT: Duration = Duration::from_secs(2);

/// How long the run waits for the outer's answer, which takes it no longer than a
/// few system calls: past it the outer is stopped, and isn't asked again.
const ANSWER_WAIT: Duration = Duration::from_secs(1);

/// What the outer holds back and reads: the signals it may have to pass on, and the
/// one that says a stopped job goes on.
const HELD: [libc::c_int; 4] = {
    let [interrupt, terminate, hang_up] = GUARDING_SIGNALS;
    [interrupt, terminate, hang_up, libc::SIGCONT]
};

/// The run's own namespaces, its pid namespace among them, entered by [`enter`].
#[derive(Debug)]
#[must_use = "the loopback is down and the mounts are writable until they're set up"]
pub struct ProcessList {
    /// Its network namespace.
    pub network: UserNetNamespace,
    /// Its mount namespace, every mount private and a `/proc` of its own on
    /// `/proc`.
    pub mounts: MountNamespace,
    /// The terminal the run was started in, where its stdin, stdout, or stderr is
    /// that one.
    pub terminal: Option<Terminal>,
}

/// The terminal a run with a process list of its own was started in, and the
/// socket the run asks the outer over to have it back.
///
/// A program that shares the run's streams may take the terminal's foreground
/// for a group of its own, as an interactive shell does, and hands it back to
/// the group it found there as it ends. In the list it can't: that group is the
/// one the run was started in, whose leader is outside, so it has no id there.
/// `^C` and `^Z` would then reach nobody. The outer has that id, and is in that
/// group.
///
/// The group found there isn't always the run's: a run in the background finds the
/// shell's, and a shell that reads a terminal another group holds is told the
/// terminal has ended, and exits. So the run has the outer look before such a program
/// starts ([`Terminal::note_holder`]) and once it has ended
/// ([`Terminal::take_back`]). Each time the outer does the one thing: it remembers the
/// group that holds the foreground, or, where that one has no process left, gives
/// the foreground to the group it remembered.
///
/// An availability measure, no boundary: what it's against is a program that
/// leaves the terminal so without meaning to, and one that means to can still
/// hold the foreground for as long as it runs.
#[derive(Debug)]
pub struct Terminal {
    /// Which of stdin, stdout, and stderr it's on.
    stream: BorrowedFd<'static>,
    /// The run's end of the socket.
    end: OwnedFd,
    /// Whether the outer didn't answer once.
    is_lost: AtomicBool,
}

impl Terminal {
    /// Has the outer remember the group that holds the terminal's foreground, and
    /// waits for that. Call it before a program that shares the run's streams starts.
    ///
    /// Where a group made in the run's list holds it, a program that took it and still
    /// runs, the outer isn't asked, and the group remembered stays the one before. The
    /// outer looks again as a stopped job goes on, in the foreground or the background.
    /// One moved to the foreground without having stopped isn't seen until the next
    /// program.
    pub fn note_holder(&self) {
        if foreground(self.stream).is_ok_and(|group| group.is_none()) {
            self.ask();
        }
    }

    /// Has the outer give the terminal's foreground back to the group that held it
    /// as the program started, where a group made in the run's list holds it and has
    /// no process left, and waits for that. Call it once a program that shared the
    /// run's streams is reaped.
    ///
    /// Where no such group holds it, which is every call but one after a program
    /// that took it, it's one `ioctl`.
    pub fn take_back(&self) {
        if inside_group_left_it(self.stream) {
            self.ask();
        }
    }

    /// Has the outer look at the foreground, and waits for its answer.
    fn ask(&self) {
        if self.is_lost.load(Ordering::Relaxed) {
            return;
        }
        let answered = send(self.end.as_fd(), &[0])
            .and_then(|_| wait_readable(self.end.as_fd(), Some(ANSWER_WAIT)))
            .is_ok_and(|is_readable| is_readable)
            && receive_message(self.end.as_fd(), &mut [0]).is_ok_and(|length| length > 0);
        if !answered {
            self.is_lost.store(true, Ordering::Relaxed);
        }
    }
}

/// The socket's end, which the terminal itself isn't.
impl AsFd for Terminal {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.end.as_fd()
    }
}

/// Whether the foreground of the terminal `stream` is on is held by a group of this
/// pid namespace's that has no process left.
fn inside_group_left_it(stream: BorrowedFd<'_>) -> bool {
    foreground(stream).is_ok_and(|group| group.is_some_and(process_group_is_gone))
}

/// Makes the run's own process list with its other namespaces, and returns in the
/// run, as the [module doc](self) says.
///
/// Before it, the process sets `SIGCHLD` back to its default where it's ignored,
/// as a launcher may leave it, since the kernel would then reap the run before
/// anything read how it ended.
///
/// # Precondition
///
/// What the process has buffered to write is written: the outer ends with no
/// teardown. Nothing it holds is used again there, so a lock it holds on a file
/// stays the run's.
///
/// # Errors
///
/// Returns [`NamespaceError::Threads`] for another thread, and
/// [`NamespaceError::Refused`] where the machine refuses the namespaces or a new
/// `/proc` ([`Refusal::Proc`]): nothing changed, and the caller may enter fewer.
/// [`NamespaceError::Unready`] when a process can't be made, as at a limit on them,
/// or another step fails, before any run is started.
#[expect(
    unsafe_code,
    reason = "std has no `clone`, and a raw system call is `unsafe`"
)]
pub fn enter() -> Result<ProcessList, NamespaceError> {
    let unready = |step| move |source| NamespaceError::Unready { step, source };
    let beside = libc::CLONE_NEWPID | libc::CLONE_NEWNET | libc::CLONE_NEWNS;
    let (ids, proc_self) = checked(beside)?;
    // the caller's own directory, which names the outer
    drop(proc_self);
    default_child_signal().map_err(unready("set SIGCHLD to its default"))?;
    let (outer_told, first_told) = control_pair().map_err(unready("make a socket pair"))?;
    let (outer_end, run_end) = control_pair().map_err(unready("make a socket pair"))?;
    // held from here, so one that arrives meanwhile is the outer's to pass on, or
    // the caller's where no list is made
    let mask = hold_signals(&HELD).map_err(unready("hold signals"))?;
    let flags = libc::CLONE_NEWUSER | beside | libc::SIGCHLD;
    let none: libc::c_long = 0;
    // SAFETY: with no `CLONE_VM` and no stack given, the call is a `fork`: the child
    // runs on a copy of this process's memory, and nothing is shared. The process
    // has one thread, as was checked, so no lock is held by one the child lacks. It
    // skips the C library's own steps for a fork, which keep the thread id it
    // caches. The run has its own by the `fork` that makes it. Process 1 keeps the
    // caller's for as long as it lives, and none of what it calls reads it but an
    // abort's `raise`, in a C library that takes it from there. Every argument but
    // the flags is null or 0, whatever their order on the architecture
    let first = unsafe { libc::syscall(libc::SYS_clone, flags, none, none, none, none) };
    if first == 0 {
        drop((outer_told, outer_end));
        let run = First { told: first_told }.make_run(ids);
        // the run, from here on
        return await_go(run, run_end, &mask);
    }
    // before any call that sets another
    let error = io::Error::last_os_error();
    drop((first_told, run_end));
    let Ok(first @ 1..) = libc::pid_t::try_from(first) else {
        restore_signals(&mask);
        return Err(
            if matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::ENOMEM)) {
                // a limit on processes, or no memory for one, which refuses no namespace
                Step::Fork.error(error)
            } else {
                NamespaceError::Refused(NamespaceRefused::of(None, error))
            },
        );
    };
    match await_first(outer_told.as_fd()) {
        Ok(run) => Outer::new(first, run, outer_told, outer_end).wait(),
        Err(failed) => {
            // one that told of its failure is ending, and one that wasn't heard may
            // have a run that waits for this process
            end_first(first);
            restore_signals(&mask);
            Err(failed)
        }
    }
}

/// What process 1 tells the outer first: that the run is there, its pidfd with the
/// message, or the step that failed and its error's number. Then, once, how the run
/// ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// The run is there, and process 1 has given up what it doesn't need.
    Ready,
    /// The machine refused a step.
    Refused(Step, i32),
    /// The run ended, by its raw wait status, and whether a group of the list's
    /// held the terminal's foreground then.
    Ended(i32, bool),
}

/// A step of process 1's before the run goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Ending with the outer.
    Death,
    /// The user namespace's maps.
    Maps,
    /// The mounts set private.
    Private,
    /// The new `/proc`.
    Proc,
    /// The run's own process.
    Fork,
    /// The run's pidfd.
    Pidfd,
    /// What process 1 doesn't need given up.
    GiveUp,
}

impl Step {
    const ALL: [Self; 7] = [
        Self::Death,
        Self::Maps,
        Self::Private,
        Self::Proc,
        Self::Fork,
        Self::Pidfd,
        Self::GiveUp,
    ];

    /// What failing at it is to the outer's caller, `error` its error.
    fn error(self, error: io::Error) -> NamespaceError {
        let step = match self {
            Self::Maps | Self::Private => {
                return NamespaceError::Refused(NamespaceRefused::of(None, error));
            }
            Self::Proc => {
                return NamespaceError::Refused(NamespaceRefused::of(Some(Refusal::Proc), error));
            }
            Self::Death => "end a process with its parent",
            Self::Fork => "make a process",
            Self::Pidfd => "hold the run by its pidfd",
            Self::GiveUp => GIVE_UP,
        };
        NamespaceError::Unready {
            step,
            source: error,
        }
    }
}

/// What failing to give up what a waiting process doesn't need is said as.
const GIVE_UP: &str = "give up what a process that only waits doesn't need";

impl Told {
    /// The length of a message.
    const LENGTH: usize = 6;

    fn message(self) -> [u8; Self::LENGTH] {
        let (kind, step, number) = match self {
            Self::Ready => (0, 0, 0),
            Self::Refused(step, errno) => (1, step as u8, errno),
            Self::Ended(status, left) => (2, u8::from(left), status),
        };
        let [a, b, c, d] = number.to_ne_bytes();
        [kind, step, a, b, c, d]
    }

    fn read(message: [u8; Self::LENGTH]) -> Option<Self> {
        let [kind, step, number @ ..] = message;
        let number = i32::from_ne_bytes(number);
        match kind {
            0 => Some(Self::Ready),
            1 => Step::ALL
                .into_iter()
                .find(|known| *known as u8 == step)
                .map(|step| Self::Refused(step, number)),
            2 => Some(Self::Ended(number, step != 0)),
            _ => None,
        }
    }
}

/// Process 1 of the list, as it's made.
#[derive(Debug)]
struct First {
    /// Its end of the pair it tells the outer over.
    told: OwnedFd,
}

impl First {
    /// Sets the namespaces up and forks the run, returning in the run alone. This
    /// process reaps from there, and ends with the list.
    fn make_run(self, ids: crate::namespace::Ids) -> Option<BorrowedFd<'static>> {
        let terminal = controlling_stdio();
        match self.prepared(ids) {
            Ok(0) => terminal,
            Ok(run) => self.reap(run, terminal),
            Err((step, error)) => self.refuse(step, &error),
        }
    }

    /// Its steps up to the fork, and what `fork` returned.
    #[expect(unsafe_code, reason = "std has no `fork`, and a libc call is `unsafe`")]
    fn prepared(&self, ids: crate::namespace::Ids) -> Result<libc::pid_t, (Step, io::Error)> {
        let at = |step| move |error| (step, error);
        // cleared by a gain of privileges alone, and none follows
        end_with_parent(true).map_err(at(Step::Death))?;
        // ended before that was armed, as its closed end says
        if receive_message(self.told.as_fd(), &mut [0]).is_ok() {
            exit_now(1);
        }
        let proc_self = File::open("/proc/self").map_err(at(Step::Maps))?;
        ids.map(proc_self.as_fd())
            .map_err(|(_, error)| (Step::Maps, error))?;
        drop(proc_self);
        MountNamespace::entered()
            .make_private()
            .map_err(at(Step::Private))?;
        mount_proc().map_err(at(Step::Proc))?;
        enter_new_proc().map_err(at(Step::Proc))?;
        // one that can't be set leaves the kernel's own order, a name shared at worst
        let _ = set_random_next_pid();
        // SAFETY: the process has one thread, so the child holds no lock of another's
        let run = unsafe { libc::fork() };
        if run < 0 {
            return Err((Step::Fork, io::Error::last_os_error()));
        }
        Ok(run)
    }

    /// Tells the outer that `step` failed, and ends, with everything in the list.
    fn refuse(&self, step: Step, error: &io::Error) -> ! {
        let told = Told::Refused(step, error.raw_os_error().unwrap_or(0));
        // an outer that hears nothing says so
        let _ = send(self.told.as_fd(), &told.message());
        exit_now(1)
    }

    /// Tells the outer of the run, `run`, then reaps every process of the list until
    /// it's the run, tells the outer how that ended, and ends, as the
    /// [module doc](self) says.
    fn reap(&self, run: libc::pid_t, terminal: Option<BorrowedFd<'static>>) -> ! {
        let held = Pidfd::open(run.unsigned_abs());
        let held = held.unwrap_or_else(|error| self.refuse(Step::Pidfd, &error));
        let kept = [Some(self.told.as_fd()), Some(held.as_fd()), terminal];
        if let Err(error) = give_up_but(&kept) {
            self.refuse(Step::GiveUp, &error);
        }
        if send_with_fd(self.told.as_fd(), &Told::Ready.message(), held.as_fd()).is_err() {
            exit_now(1);
        }
        drop(held);
        let status = loop {
            match wait_any() {
                Ok((pid, status)) if pid == run => break status,
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                // the run is a child of this process till it's reaped here, so the call
                // is refused, and the run ends with a process that can't wait for it
                Err(_) => exit_now(1),
            }
        };
        // whether or not it has a process left, which ends with this one
        let left = terminal
            .is_some_and(|terminal| foreground(terminal).is_ok_and(|group| group.is_some()));
        if let Some(terminal) = terminal {
            // what reads the terminal's other end waits for every holder
            close(terminal);
        }
        let passed_on =
            libc::WIFSIGNALED(status) && GUARDING_SIGNALS.contains(&libc::WTERMSIG(status));
        // both before the outer is told, which then ends
        if passed_on {
            let _ = end_with_parent(false);
        }
        let _ = send(self.told.as_fd(), &Told::Ended(status, left).message());
        if passed_on {
            // until no child is left, and so nothing: an orphan is this process's
            while wait_any().is_ok() {}
        }
        exit_now(0)
    }
}

/// Moves a process whose working directory is in `/proc` to that directory in the one
/// just mounted over it, or to its root where it isn't there, as another process's isn't.
/// The one it had is still the caller's `/proc`, which a relative path would reach.
fn enter_new_proc() -> io::Result<()> {
    // a directory removed since has no path, and lies in no `/proc`
    let Ok(dir) = std::env::current_dir() else {
        return Ok(());
    };
    if !dir.starts_with("/proc") {
        return Ok(());
    }
    std::env::set_current_dir(dir).or_else(|_| std::env::set_current_dir("/proc"))
}

/// Waits, in the run, for the outer to say it's ready to wait for it, then has the
/// signals it held delivered.
///
/// # Errors
///
/// Returns what failed at the wait. The outer ends as this process then does.
fn await_go(
    stream: Option<BorrowedFd<'static>>,
    end: OwnedFd,
    mask: &libc::sigset_t,
) -> Result<ProcessList, NamespaceError> {
    let mut go = [0];
    let told = loop {
        match wait_readable(end.as_fd(), None) {
            Ok(_) => break receive_message(end.as_fd(), &mut go),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => break Err(error),
        }
    };
    restore_signals(mask);
    let told = told.map_err(|source| NamespaceError::Unready {
        step: "hear from the process that waits for the run",
        source,
    })?;
    // the outer ended, and says why itself
    if told == 0 {
        exit_now(1);
    }
    Ok(ProcessList {
        network: UserNetNamespace::entered(),
        mounts: MountNamespace::entered(),
        terminal: stream.map(|stream| Terminal {
            stream,
            end,
            is_lost: AtomicBool::new(false),
        }),
    })
}

/// Waits, in the outer, for process 1's first message: the run, by its pidfd.
///
/// # Errors
///
/// Returns what failed, process 1 ended or ending.
fn await_first(told: BorrowedFd<'_>) -> Result<Pidfd, NamespaceError> {
    let unready = |source| NamespaceError::Unready {
        step: "hear from the first process",
        source,
    };
    loop {
        match wait_readable(told, None) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(unready(error)),
        }
    }
    let mut message = [0; Told::LENGTH];
    // a refusal brings no descriptor, which `receive_with_fd` takes for a fault, so
    // it's looked at first
    let length = crate::helper::peek_message(told, &mut message).map_err(unready)?;
    if length != Told::LENGTH {
        return Err(unready(io::ErrorKind::UnexpectedEof.into()));
    }
    match Told::read(message) {
        Some(Told::Ready) => {
            let (_, run) = receive_with_fd(told, &mut message).map_err(unready)?;
            run.map(Pidfd::handed_on)
                .ok_or_else(|| unready(io::Error::from_raw_os_error(libc::EMFILE)))
        }
        Some(Told::Refused(step, errno)) => Err(step.error(io::Error::from_raw_os_error(errno))),
        Some(Told::Ended(..)) | None => Err(unready(io::ErrorKind::InvalidData.into())),
    }
}

/// The outer, once the run is there.
#[derive(Debug)]
struct Outer {
    /// Process 1's pid.
    first: libc::pid_t,
    /// The run.
    run: Pidfd,
    /// Its end of the pair process 1 tells it over.
    told: OwnedFd,
    /// Its end of the pair the run asks it over.
    end: OwnedFd,
}

impl Outer {
    const fn new(first: libc::pid_t, run: Pidfd, told: OwnedFd, end: OwnedFd) -> Self {
        Self {
            first,
            run,
            told,
            end,
        }
    }

    /// Gives up what it doesn't need, has the run go on, and waits for it, then ends
    /// as it ended. It returns only an error, the list ended and no run started.
    fn wait(self) -> Result<ProcessList, NamespaceError> {
        let terminal = controlling_stdio();
        let mut holder = None;
        let ready = (|| {
            let signals = held_signals()?;
            let first = Pidfd::open(self.first.unsigned_abs())?;
            let kept = [
                Some(self.told.as_fd()),
                Some(self.end.as_fd()),
                Some(self.run.as_fd()),
                Some(signals.as_fd()),
                Some(first.as_fd()),
                terminal,
            ];
            give_up_but(&kept)?;
            Ok((signals, first))
        })();
        let (signals, first) = match ready {
            Ok(ready) => ready,
            Err(source) => {
                end_first(self.first);
                return Err(NamespaceError::Unready {
                    step: GIVE_UP,
                    source,
                });
            }
        };
        // one that came before the run was made reached this process and not the run,
        // a terminal's too, so each goes on whatever sent it. The run holds them back
        // until it's told to go on, so one that reached it as well is one there still
        while let Some(signal) = next_held(signals.as_fd()) {
            let _ = self.run.send_signal(signal.number);
        }
        match send(self.end.as_fd(), &[0]) {
            // one that isn't there to be told is one `told` says ended
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                end_first(self.first);
                return Err(NamespaceError::Unready {
                    step: "have the run go on",
                    source: error,
                });
            }
            _ => {}
        }
        let ended = self.await_end(&signals, terminal, &mut holder);
        if let Some((status, left)) = ended {
            let by_passed_on =
                libc::WIFSIGNALED(status) && GUARDING_SIGNALS.contains(&libc::WTERMSIG(status));
            if !by_passed_on
                && wait_readable(first.as_fd(), Some(END_WAIT)).is_ok_and(|is_ended| is_ended)
            {
                // so what the run took is counted to this process's caller, and no
                // process is left for whoever adopts it to reap
                wait_for(self.first);
            }
            if left && let Some(terminal) = terminal {
                look(terminal, &mut holder);
            }
            end_as(Ended::of(status))
        }
        // process 1 was killed, and the run with it
        end_as(wait_for(self.first).and_then(Ended::of))
    }

    /// Passes signals on and gives the terminal back until process 1 says how the run
    /// ended, by its raw wait status and whether a group of the list's held the
    /// foreground then, or `None` once process 1 has ended saying nothing.
    fn await_end(
        &self,
        signals: &OwnedFd,
        terminal: Option<BorrowedFd<'static>>,
        holder: &mut Option<u32>,
    ) -> Option<(i32, bool)> {
        let mut is_asked = true;
        loop {
            let asks = if is_asked {
                Some(self.end.as_fd())
            } else {
                None
            };
            let waited = wait_any_readable([Some(self.told.as_fd()), Some(signals.as_fd()), asks]);
            let [told, signaled, asked] = match waited {
                Ok(ready) => ready,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                // the call is refused: the run ends with this process, by process 1
                Err(_) => exit_now(1),
            };
            // before the end is read, so one that came first isn't lost to a run still
            // there
            if signaled && let Some(signal) = next_held(signals.as_fd()) {
                if signal.number == libc::SIGCONT {
                    // a run stopped with this process, as a terminal stops both, goes on
                    // with it where it alone is told to
                    let _ = self.run.send_signal(signal.number);
                    if let Some(terminal) = terminal {
                        look_outside(terminal, holder);
                    }
                } else if signal.is_to_pass_on() {
                    let _ = self.run.send_signal(signal.number);
                }
            }
            if told {
                let mut message = [0; Told::LENGTH];
                match receive_message(self.told.as_fd(), &mut message) {
                    Ok(0) => return None,
                    Ok(_) => {
                        if let Some(Told::Ended(status, left)) = Told::read(message) {
                            return Some((status, left));
                        }
                    }
                    Err(_) => {}
                }
            }
            if asked {
                match receive_message(self.end.as_fd(), &mut [0]) {
                    // the run's end closed, as when it has no terminal
                    Ok(0) => is_asked = false,
                    Ok(_) => {
                        if let Some(terminal) = terminal {
                            look(terminal, holder);
                        }
                        // one that isn't read is a run that asked for nothing it waits for
                        let _ = send(self.end.as_fd(), &[0]);
                    }
                    // a message longer than one the run sends
                    Err(error) if error.kind() == io::ErrorKind::InvalidData => {}
                    Err(_) => {}
                }
            }
        }
    }
}

/// Remembers in `holder` the group that holds the foreground of the terminal `stream`
/// is on, or, where that one has no process left, gives it to the one remembered, and
/// to this process's own where none is or it's gone too.
fn look(stream: BorrowedFd<'_>, holder: &mut Option<u32>) {
    let Ok(Some(group)) = foreground(stream) else {
        return;
    };
    if !process_group_is_gone(group) {
        look_outside(stream, holder);
        return;
    }
    let remembered = holder.filter(|group| !process_group_is_gone(*group));
    // a terminal hung up has no foreground to give
    if remembered.is_none_or(|group| give_foreground(stream, Some(group)).is_err()) {
        let _ = give_foreground(stream, None);
    }
}

/// Remembers in `holder` the group that holds the foreground of the terminal `stream`
/// is on, where it's this process's own or its leader is outside the list: a program of
/// the list's may have taken it since the run looked.
fn look_outside(stream: BorrowedFd<'_>, holder: &mut Option<u32>) {
    let Ok(Some(group)) = foreground(stream) else {
        return;
    };
    // `NSpid` gives a process's id in this namespace, then in each beneath that it's in
    let is_outside = || {
        std::fs::read_to_string(format!("/proc/{group}/status")).is_ok_and(|status| {
            let ids = status.lines().find_map(|line| line.strip_prefix("NSpid:"));
            ids.is_some_and(|ids| ids.split_whitespace().count() == 1)
        })
    };
    // SAFETY: `getpgrp` takes nothing and touches no memory
    #[expect(unsafe_code, reason = "std has no process groups")]
    let own = unsafe { libc::getpgrp() }.unsigned_abs();
    if group == own || is_outside() {
        *holder = Some(group);
    }
}

/// Ends this process as `ended` says the run did, or as one that failed where that
/// couldn't be read.
fn end_as(ended: Option<Ended>) -> ! {
    match ended {
        Some(Ended::Exited(code)) => exit_now(code),
        Some(Ended::Killed { signal, .. }) => end_by(signal),
        None => exit_now(1),
    }
}

/// Gives up every descriptor but those of `kept`, the process's capabilities, its core
/// dumps, and its memory to a reader. It executes no program, so its bounding set,
/// which limits only what one gains, is left.
fn give_up_but(kept: &[Option<BorrowedFd<'_>>]) -> io::Result<()> {
    let kept: Vec<BorrowedFd<'_>> = kept.iter().flatten().copied().collect();
    crate::fds::close_all_but(&kept)?;
    crate::capabilities::empty_sets()?;
    lower_hard_limit(Resource::Core, 0)?;
    set_not_dumpable()
}

/// Has the kernel send this process `SIGKILL` once its parent ends, or no longer.
#[expect(unsafe_code, reason = "`prctl` is a libc call, which is `unsafe`")]
fn end_with_parent(ends: bool) -> io::Result<()> {
    let signal: libc::c_ulong = if ends { 9 } else { 0 };
    const { assert!(libc::SIGKILL == 9) };
    let zero: libc::c_ulong = 0;
    // SAFETY: `PR_SET_PDEATHSIG` takes integers and touches no memory of the process's
    if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, signal, zero, zero, zero) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Has the next process this one forks take a random pid of its pid namespace's,
/// above the ones the kernel keeps for a machine's first processes.
#[expect(
    unsafe_code,
    reason = "std gives no random bytes, and a libc call is `unsafe`"
)]
fn set_random_next_pid() -> io::Result<()> {
    const FIRST: u32 = 300;
    let most: u32 = std::fs::read_to_string("/proc/sys/kernel/pid_max")?
        .trim()
        .parse()
        .map_err(io::Error::other)?;
    let mut random = [0; 4];
    // SAFETY: writes at most the length it's given into the live, writable array
    let read = unsafe {
        libc::getrandom(
            random.as_mut_ptr().cast(),
            random.len(),
            libc::GRND_NONBLOCK,
        )
    };
    if read != 4 {
        return Err(io::Error::last_os_error());
    }
    // short of the last by as many as it's above the first, so a run's first
    // processes don't wrap
    let room = most.saturating_sub(2 * FIRST).max(1);
    let last = FIRST + u32::from_ne_bytes(random) % room;
    std::fs::write("/proc/sys/kernel/ns_last_pid", last.to_string())
}

/// A descriptor the signals held back are read from.
#[expect(unsafe_code, reason = "std has no `signalfd`")]
fn held_signals() -> io::Result<OwnedFd> {
    let set = signal_set(&HELD)?;
    // SAFETY: reads the live set, and -1 asks for a new descriptor
    let fd = unsafe { libc::signalfd(-1, &raw const set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: just opened, and owned by nothing else
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// A signal held back.
#[derive(Debug, Clone, Copy)]
struct HeldSignal {
    number: libc::c_int,
    /// Whether a process sent it, not the kernel for a terminal.
    sent: bool,
}

impl HeldSignal {
    /// Whether it's one to pass on to a run that's there: by the rule of
    /// [`crate::signal`], since the run is in the group a terminal's signal reaches, and
    /// a terminal's hang-up too where this process leads its session, which the kernel
    /// tells of it whatever group holds the foreground.
    #[expect(unsafe_code, reason = "std has no session ids")]
    fn is_to_pass_on(self) -> bool {
        // SAFETY: both take an integer or nothing, and touch no memory
        let leads_session = unsafe { libc::getsid(0) == libc::getpid() };
        is_passed_on(self.number, self.sent) || self.number == libc::SIGHUP && leads_session
    }
}

/// The next signal held back, `None` where there's none.
#[expect(unsafe_code, reason = "reads a libc struct from a descriptor")]
fn next_held(signals: BorrowedFd<'_>) -> Option<HeldSignal> {
    // SAFETY: an all-zero `signalfd_siginfo` is a valid value of the struct of integers
    let mut read: libc::signalfd_siginfo = unsafe { std::mem::zeroed() };
    let length = size_of::<libc::signalfd_siginfo>();
    // SAFETY: writes at most the struct's own length into the live, writable local
    let got = unsafe { libc::read(signals.as_raw_fd(), (&raw mut read).cast(), length) };
    if usize::try_from(got).ok() != Some(length) {
        return None;
    }
    Some(HeldSignal {
        number: read.ssi_signo.cast_signed(),
        sent: is_a_process_s(read.ssi_code),
    })
}

/// Waits until `fd` has something to read or its peer has ended, or `within` has
/// passed, giving whether it has.
fn wait_readable(fd: BorrowedFd<'_>, within: Option<Duration>) -> io::Result<bool> {
    poll([Some(fd)], within).map(|[ready]| ready)
}

/// Waits until any of `fds` has something to read or its peer has ended, giving which.
fn wait_any_readable<const N: usize>(fds: [Option<BorrowedFd<'_>>; N]) -> io::Result<[bool; N]> {
    poll(fds, None)
}

/// `ppoll` over `fds`, each for what there is to read, `None` one that's passed over.
#[expect(unsafe_code, reason = "std has no `ppoll`")]
fn poll<const N: usize>(
    fds: [Option<BorrowedFd<'_>>; N],
    within: Option<Duration>,
) -> io::Result<[bool; N]> {
    let mut polled = fds.map(|fd| libc::pollfd {
        fd: fd.map_or(-1, |fd| fd.as_raw_fd()),
        events: libc::POLLIN,
        revents: 0,
    });
    let within = within.map(timespec);
    let within = within.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: reads and writes the live array, its length passed with it, and reads
    // the live time or a null; no mask is given
    let ready = unsafe {
        libc::ppoll(
            polled.as_mut_ptr(),
            N as libc::nfds_t,
            within,
            std::ptr::null(),
        )
    };
    if ready < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(polled.map(|polled| polled.revents != 0))
}

/// `duration` as the kernel takes it.
fn timespec(duration: Duration) -> libc::timespec {
    libc::timespec {
        tv_sec: libc::time_t::try_from(duration.as_secs()).unwrap_or(libc::time_t::MAX),
        tv_nsec: duration.subsec_nanos().into(),
    }
}

/// Waits for any child: its pid and its raw wait status.
fn wait_any() -> io::Result<(libc::pid_t, i32)> {
    wait_pid(-1)
}

/// Waits for the child `pid`, giving its raw wait status, `None` where it can't be
/// waited for.
fn wait_for(pid: libc::pid_t) -> Option<i32> {
    loop {
        match wait_pid(pid) {
            Ok((_, status)) => return Some(status),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Kills process 1, `first`, and everything in the list with it, and waits for it.
#[expect(unsafe_code, reason = "`kill` is a libc call, which is `unsafe`")]
fn end_first(first: libc::pid_t) {
    // SAFETY: `kill` takes two integers and touches no memory, and the pid is a child's
    // of this process, not reaped yet, so it's no other's
    unsafe { libc::kill(first, libc::SIGKILL) };
    wait_for(first);
}

/// `waitpid`.
#[expect(unsafe_code, reason = "std waits only for a child it owns")]
fn wait_pid(pid: libc::pid_t) -> io::Result<(libc::pid_t, i32)> {
    let mut status = 0;
    // SAFETY: writes only the live local
    let waited = unsafe { libc::waitpid(pid, &raw mut status, 0) };
    if waited < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((waited, status))
}

/// Closes `stream`, one of stdin, stdout, and stderr.
#[expect(unsafe_code, reason = "std closes none of the three")]
fn close(stream: BorrowedFd<'static>) {
    // SAFETY: `close` touches no memory, and nothing in this process, which only
    // waits, uses the stream again
    unsafe { libc::close(stream.as_raw_fd()) };
}

#[cfg(test)]
mod tests {
    use super::{Step, Told};

    /// What process 1 tells comes to the outer as it was, a step by its own number, and
    /// a message of no kind is none.
    #[test]
    fn what_the_first_process_tells_is_read_back() {
        let mut all = vec![
            Told::Ready,
            Told::Ended(130 << 8, false),
            Told::Ended(2, true),
        ];
        all.extend(Step::ALL.map(|step| Told::Refused(step, 28)));
        for told in all {
            assert_eq!(Told::read(told.message()), Some(told));
        }
        assert_eq!(Told::read([3, 0, 0, 0, 0, 0]), None);
        assert_eq!(Told::read([1, 99, 0, 0, 0, 0]), None);
    }
}
