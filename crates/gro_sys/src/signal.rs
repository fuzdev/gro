//! Kills the process groups a process spawned when a signal ends it, and
//! passes the signal on to its children when a process sent it.
//!
//! [`GroupGuard`], [`SignalForward`], and [`guard_children_on_signal`] kill
//! the process groups a process spawned when a terminal's interrupt, a
//! hangup, or a `SIGTERM` ends it, since a child in a group of its own
//! doesn't get the terminal's signals, and pass the signal on to the
//! children sharing its group, which a supervisor's signal of it alone
//! wouldn't reach: a `SIGTERM` whatever sent it, and a `SIGINT` or a
//! `SIGHUP` only when a process sent it, never the kernel's for a terminal,
//! which reaches the group already; [`check_hand_off`] asks whether the calling thread may
//! hand the handler's signal on to the main thread, as a thread in a nested
//! Landlock domain may only on some kernels; [`note_on_signal`] gives the
//! handler a line it writes to stderr when the process it ends has a child;
//! [`is_ending`] says whether the handler has begun.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, Ordering};

use crate::{positive_pid, restore_stdio_nonblocking};

/// The most process groups [`GroupGuard`]s guard at once.
pub const GUARDED_GROUPS: usize = 1024;

/// The most children [`SignalForward`]s name at once.
pub const FORWARDED_CHILDREN: usize = 1024;

/// The signals [`guard_children_on_signal`] handles: the ones that end a
/// process from a terminal (an interrupt, a hangup) or from a supervisor.
pub(crate) const GUARDING_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

/// A set of `signals`.
#[cfg(feature = "child")]
#[expect(unsafe_code, reason = "a signal set is libc's to write")]
pub(crate) fn signal_set(signals: &[libc::c_int]) -> io::Result<libc::sigset_t> {
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of integers it is
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: writes only the live local
    unsafe { libc::sigemptyset(&raw mut set) };
    for signal in signals {
        // SAFETY: as above
        if unsafe { libc::sigaddset(&raw mut set, *signal) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(set)
}

/// Has the calling thread hold `signals` back too, returning its mask before, which
/// [`restore_signals`] puts back.
#[cfg(feature = "child")]
#[expect(unsafe_code, reason = "std sets no signal mask")]
pub(crate) fn hold_signals(signals: &[libc::c_int]) -> io::Result<libc::sigset_t> {
    let set = signal_set(signals)?;
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of integers it is
    let mut before: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: reads the live set and writes the live local
    let error = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, &raw mut before) };
    if error == 0 {
        Ok(before)
    } else {
        Err(io::Error::from_raw_os_error(error))
    }
}

/// Puts the calling thread's `mask` back, which a valid mask never fails.
#[cfg(feature = "child")]
#[expect(unsafe_code, reason = "std sets no signal mask")]
pub(crate) fn restore_signals(mask: &libc::sigset_t) {
    // SAFETY: reads the live mask, and the old one isn't asked for
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, mask, std::ptr::null_mut()) };
}

/// What a slot reserved and not armed yet holds, which the handler waits
/// on and never signals: neither it nor a free slot's 0 is above 1.
const RESERVED: libc::pid_t = -1;

/// How long the handler waits for the slots reserved as it began to be
/// armed or freed, in nanoseconds: a launch arms its slot within
/// microseconds of its child's start, so the bound only ends a wait for a
/// thread that never resumes.
const ARMING_WAIT_NS: u64 = 1_000_000_000;

/// How long the handler sleeps between its looks at the slots reserved,
/// in nanoseconds.
const ARMING_POLL_NS: libc::c_long = 100_000;

/// The most bytes the note [`note_on_signal`] takes holds: a pipe's
/// atomic write, so a pipe that polls writable takes it whole.
pub const SIGNAL_NOTE_MAX: usize = libc::PIPE_BUF;

/// How long the handler waits for stderr to take the note, in
/// milliseconds, on each write: a full pipe or a stopped terminal is given
/// up on, never waited on past it, so the process still ends.
const NOTE_POLL_MS: libc::c_int = 100;

/// The note the handler writes, null until [`note_on_signal`] sets it, then
/// never changed: a leaked reference to leaked bytes, so the handler reads
/// it by one atomic load.
static NOTE: AtomicPtr<&'static [u8]> = AtomicPtr::new(std::ptr::null_mut());

/// Set by the first handler to reach the note, so it's written once
/// however many threads run the handler.
static NOTE_TAKEN: AtomicBool = AtomicBool::new(false);

/// The groups guarded, a slot each, 0 when free; lock-free, so the signal
/// handler reads them.
static GUARDED: [AtomicI32; GUARDED_GROUPS] = [const { AtomicI32::new(0) }; GUARDED_GROUPS];

/// The children a signal passes on to, a slot each, 0 when free;
/// lock-free, so the signal handler reads them.
static FORWARDED: [AtomicI32; FORWARDED_CHILDREN] =
    [const { AtomicI32::new(0) }; FORWARDED_CHILDREN];

/// Set by the handler as it begins, before it reads a slot, and never
/// cleared, since the handler ends the process: from then no slot is
/// reserved, an id a slot frees isn't safe to free, and what a child's end
/// brings is the handler's doing ([`is_ending`]).
static ENDING: AtomicBool = AtomicBool::new(false);

/// What sent each of [`GUARDING_SIGNALS`], in its order, that a thread
/// handed on to the main thread: [`UNRECORDED`] until a hand-off, then
/// [`FROM_KERNEL`] or [`FROM_PROCESS`], raised to [`FROM_PROCESS`] and never
/// lowered, so the main thread's handler, which sees the hand-off sent by
/// this process, passes a signal on as the one handed off would be.
static HANDED_OFF: [AtomicU8; GUARDING_SIGNALS.len()] =
    [const { AtomicU8::new(UNRECORDED) }; GUARDING_SIGNALS.len()];

/// No signal of this number was handed off.
const UNRECORDED: u8 = 0;

/// A signal handed off came from the kernel, like a terminal's.
const FROM_KERNEL: u8 = 1;

/// A signal handed off came from a process.
const FROM_PROCESS: u8 = 2;

thread_local! {
    /// How many slots this thread holds reserved and not armed: the
    /// handler, run on a thread that holds one, can't wait for it.
    static RESERVING: AtomicU32 = const { AtomicU32::new(0) };
}

/// Whether a signal [`guard_children_on_signal`]'s handler guards against is
/// ending the process, which it does whatever else happens.
///
/// It's set before the handler signals any child, so whatever a child it
/// killed, or passed the signal on to, brings about finds it `true`: a caller
/// that asks as it's about to act on a child's end never acts on one the
/// handler made.
#[must_use]
pub fn is_ending() -> bool {
    ENDING.load(Ordering::SeqCst)
}

/// Why no slot of the handler's tables was reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreserved {
    /// Every slot is taken.
    Full,
    /// A signal the handler guards against is ending the process.
    Ending,
}

/// A slot of one of the tables the handler reads, freed when dropped.
#[derive(Debug)]
struct Slot {
    /// The table.
    table: &'static [AtomicI32],
    /// Its place in the table.
    at: usize,
}

impl Slot {
    /// Stores `id`, checked above 1.
    fn store(&self, id: libc::pid_t) {
        debug_assert!(id > 1, "{id}");
        self.table[self.at].store(id, Ordering::SeqCst);
    }

    /// Frees the slot, returning whether the id it held is safe to free:
    /// `false` once the handler has begun, since it may have read the id
    /// and not signaled it yet, so the caller keeps the process holding
    /// the id unreaped until the process ends.
    fn release(self) -> bool {
        drop(self);
        // the handler sets `ENDING` before it reads a slot: either it reads
        // this one freed, or this reads the flag set
        !ENDING.load(Ordering::SeqCst)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.table[self.at].store(0, Ordering::SeqCst);
    }
}

/// A slot reserved, on the thread that reserved it and no other, and not
/// armed yet, counted in that thread's [`RESERVING`] while it lives; its
/// slot is freed, then the count lowered, if it's dropped unarmed.
#[derive(Debug)]
struct Reservation {
    /// The slot, holding [`RESERVED`]; dropped before `counted`.
    slot: Slot,
    /// Its place in the thread's count.
    counted: Counted,
}

/// One slot reserved in the calling thread's [`RESERVING`], until dropped;
/// neither `Send` nor `Sync`, so it's dropped on the thread it counts in.
#[derive(Debug)]
struct Counted(std::marker::PhantomData<*const ()>);

impl Counted {
    /// Raises the calling thread's count.
    fn new() -> Self {
        RESERVING.with(|count| count.fetch_add(1, Ordering::SeqCst));
        Self(std::marker::PhantomData)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        RESERVING.with(|count| count.fetch_sub(1, Ordering::SeqCst));
    }
}

impl Reservation {
    /// The first free slot of `table`, reserved by a compare-and-swap, no
    /// lock or system call.
    ///
    /// The thread's count is raised before the slot is taken, and the
    /// flag read after: either the handler reads the slot reserved, and
    /// waits for its arming, or this reads the flag set and backs out, so
    /// no child is started once the handler has begun.
    fn new(table: &'static [AtomicI32]) -> Result<Self, Unreserved> {
        let counted = Counted::new();
        let at = table
            .iter()
            .position(|slot| {
                slot.compare_exchange(0, RESERVED, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            })
            .ok_or(Unreserved::Full)?;
        let reservation = Self {
            slot: Slot { table, at },
            counted,
        };
        if ENDING.load(Ordering::SeqCst) {
            return Err(Unreserved::Ending);
        }
        Ok(reservation)
    }

    /// The slot, holding `id`, a process's or a group's, or `EINVAL` for
    /// an id past `pid_t` or not above 1, the slot freed.
    fn arm(self, id: u32) -> io::Result<Slot> {
        let Self { slot, counted } = self;
        let Some(id) = positive_pid(id).ok().filter(|id| *id > 1) else {
            // freed before the count falls, as a reservation's drop is
            drop(slot);
            drop(counted);
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        };
        slot.store(id);
        // armed before the count falls, so a handler on this thread never
        // reads the count fallen and the slot still reserved
        drop(counted);
        Ok(slot)
    }
}

/// A process group [`guard_children_on_signal`]'s handler kills, until
/// released.
///
/// The group is a child spawned as the leader of its own
/// (`CommandExt::process_group(0)`), and the kill happens once
/// [`guard_children_on_signal`] is installed. A child in a group of its own
/// isn't in the terminal's foreground group, so the terminal's interrupt
/// never reaches it, and it would outlive its parent.
///
/// A guard is reserved before the child is spawned ([`GroupGuard::reserve`]),
/// so a process that guards as many groups as it may refuses a spawn rather
/// than run a child unguarded, and armed with the group's id once it's
/// spawned ([`GroupReservation::arm`]). A signal that arrives between the two
/// waits for the arming, so the group is killed, and once the handler has
/// begun no reservation is made. Reserving and arming are each a
/// compare-and-swap or a store, no lock or system call, cheap enough for a
/// timed span.
///
/// The caller releases the guard before it reaps the child
/// ([`GroupGuard::release`]), since the id is free for reuse after, and
/// reaps it only when the release says it may.
#[derive(Debug)]
#[must_use = "the group is guarded only until the guard is released"]
pub struct GroupGuard(Slot);

/// A [`GroupGuard`] reserved and not armed yet, guarding nothing: armed
/// ([`GroupReservation::arm`]) or dropped on the thread that reserved it.
#[derive(Debug)]
#[must_use = "a reservation guards nothing until it's armed"]
pub struct GroupReservation(Reservation);

impl GroupGuard {
    /// A guard reserved, guarding nothing until it's armed.
    ///
    /// # Errors
    ///
    /// Returns [`Unreserved::Full`] when [`GUARDED_GROUPS`] are reserved
    /// already, and [`Unreserved::Ending`] once the handler has begun.
    pub fn reserve() -> Result<GroupReservation, Unreserved> {
        Reservation::new(&GUARDED).map(GroupReservation)
    }

    /// Stops guarding the group, returning whether its id may be freed
    /// now, its leader reaped: `false` once the handler has begun, which
    /// may have read the id and not killed the group yet, so the caller
    /// leaves the leader unreaped, holding the id, for the process's end.
    pub fn release(self) -> bool {
        self.0.release()
    }
}

impl GroupReservation {
    /// The guard of the group `pgid`.
    ///
    /// # Errors
    ///
    /// Returns `EINVAL`, the reservation freed, for an id past `pid_t` or
    /// not above 1.
    pub fn arm(self, pgid: u32) -> io::Result<GroupGuard> {
        self.0.arm(pgid).map(GroupGuard)
    }
}

/// Guards the process group `pgid` ([`GroupGuard`]), reserving and arming
/// at once, for a caller that spawned the group already.
///
/// Returns `None`, guarding nothing, when no guard can be reserved, or for
/// an id past `pid_t` or not above 1.
pub fn guard_group(pgid: u32) -> Option<GroupGuard> {
    GroupGuard::reserve().ok()?.arm(pgid).ok()
}

/// A child process [`guard_children_on_signal`]'s handler passes a signal
/// on to, until released.
///
/// That is a child sharing this process's group,
/// which a terminal's signals reach, but a supervisor's signal of this
/// process alone doesn't. Reserved and armed as a [`GroupGuard`] is, and
/// released before the child is reaped, which only a release that says it
/// may allows, since its pid is free for reuse after.
#[derive(Debug)]
#[must_use = "the child is named only until the slot is released"]
pub struct SignalForward(Slot);

/// A [`SignalForward`] reserved and not armed yet, naming nothing: armed
/// ([`ForwardReservation::arm`]) or dropped on the thread that reserved it.
#[derive(Debug)]
#[must_use = "a reservation names nothing until it's armed"]
pub struct ForwardReservation(Reservation);

impl SignalForward {
    /// A slot reserved, naming nothing until it's armed.
    ///
    /// # Errors
    ///
    /// Returns [`Unreserved::Full`] when [`FORWARDED_CHILDREN`] are
    /// reserved already, and [`Unreserved::Ending`] once the handler has
    /// begun.
    pub fn reserve() -> Result<ForwardReservation, Unreserved> {
        Reservation::new(&FORWARDED).map(ForwardReservation)
    }

    /// Stops naming the child, returning whether its pid may be freed now,
    /// as [`GroupGuard::release`] does for a group.
    pub fn release(self) -> bool {
        self.0.release()
    }
}

impl ForwardReservation {
    /// The slot naming the child `pid`.
    ///
    /// # Errors
    ///
    /// Returns `EINVAL`, the reservation freed, for an id past `pid_t` or
    /// not above 1.
    pub fn arm(self, pid: u32) -> io::Result<SignalForward> {
        self.0.arm(pid).map(SignalForward)
    }
}

/// Installs a handler for `SIGINT`, `SIGTERM`, and `SIGHUP` that kills
/// every group a [`GroupGuard`] guards and passes the signal on to every
/// child a [`SignalForward`] names.
///
/// It passes a `SIGTERM` on whatever sent it, and a `SIGINT` or a
/// `SIGHUP` only when a process sent it. Then the handler ends the process
/// by the signal's default action, so its parent sees it killed by that
/// signal. The first process of a pid namespace, as a container's is, which
/// the kernel lets no signal's default action end, exits with 128 plus the
/// signal's number instead, as a shell counts such an end.
///
/// A signal a process sent, by `kill`, `sigqueue`, or `tgkill`, arrives
/// with a code not above 0 (the kernel's `SI_FROMUSER`), and the kernel's
/// own with `SI_KERNEL`, a code no other process may send: a terminal's
/// interrupt, which it sends the terminal's foreground group, and its
/// hangup, which goes to the session's leader and, once the leader exits,
/// to the foreground group. A named child shares this process's group, so it gets a
/// terminal's signal from the terminal, and passing that on would send it
/// twice, which some programs take as a force quit; a process's, sent to
/// this process alone, reaches it only passed on. A process that signals
/// this process's whole group reaches a named child itself, and the
/// handler, which can't tell that from a signal of this process alone,
/// passes it on too.
///
/// As it begins, the handler sets a flag no reservation is made past, then
/// waits, bounded, for every slot reserved before to be armed or freed, so
/// a child started between its reservation and its arming is killed too;
/// it sends each group `SIGKILL` and each named child the signal, when it
/// passes it on, sets the signal's default action back, raises the signal
/// again, and unblocks it, which delivers it before the handler returns. Each
/// of the three signals is blocked while the handler runs, so a second one, of the same number or
/// another, waits for it rather than end the process mid-scan; one a
/// thread of the process handles meanwhile does all of it again. A
/// `SIGTERM` left pending that way behind a `SIGINT` or a `SIGHUP` would
/// never be delivered, since the signal raised again is unblocked alone
/// and ends the process, so the handler asks for the pending signals
/// (`sigpending`) as it reaches the named children and sends them a
/// `SIGTERM` when one is pending and the process doesn't ignore `SIGTERM`
/// (the kernel holds an ignored signal pending all the same while it's
/// blocked); one that arrives after that ask is not passed on. A `SIGINT`
/// or a `SIGHUP` left pending that way isn't passed on either, since its
/// sender can't be read without taking it.
///
/// The handler run on any thread but the process's main one records what
/// sent the signal, then sends it on to the main thread (`tgkill`) and
/// returns, so the main thread's handler does the work, from the process's
/// own domain: a
/// thread mid-launch, holding a slot reserved and not armed, which it
/// can't arm while the handler waits, goes on to arm it while the main
/// thread's handler waits for it, and a thread the kernel lets signal
/// less than the main thread may, as Landlock's signal scope narrows a
/// thread that restricted itself to a domain nested in the process's
/// (every process outside that domain refused, its own earlier children
/// among them, each in a sibling domain of its own), has every child
/// killed by the main thread, where on its own it could kill only its own
/// child. That needs the main thread live, not blocking the three
/// signals, not itself holding a reservation, and reachable by the
/// `tgkill`, which Landlock allows between threads of one process on
/// kernels that exempt a process's own threads from its signal scope
/// ([`check_hand_off`] asks): where the hand-off fails the handler goes on
/// where it runs, and where the main thread holds a reservation, its
/// handler doesn't wait, and the child that slot is for, if started, isn't
/// killed. The hand-off arrives sent by this process whatever sent the
/// signal handed off, so the main thread's handler reads a signal this
/// process sent itself by what the handing thread recorded, and a
/// terminal's interrupt handed off is never passed on as a process's.
///
/// When a slot held a child, a group killed or a child named, the handler
/// then writes the note [`note_on_signal`] set, if any, to stderr, once
/// however many threads run it, and only from the thread that goes on to
/// end the process, so a handler that hands its signal off writes
/// nothing; it writes after the kills, so a stderr slow to take it never
/// delays them, and gives up on a stderr not writable within a bound. Last
/// it sets back what [`make_stdio_blocking`](crate::make_stdio_blocking)
/// cleared.
///
/// The handler is async-signal-safe: it reads the ids and the note from
/// fixed arrays of atomics and one atomic pointer, records a hand-off's
/// sender in another, and its calls are `getpid`, `gettid`, `kill`,
/// `tgkill`, `nanosleep`, `clock_gettime`, `sigemptyset`, `sigaddset`,
/// `sigpending`, `sigismember`, `sigaction`, `poll`, `write`, `fcntl`,
/// `raise`, `pthread_sigmask`, and `_exit`. A signal the process ignores
/// (`SIG_IGN`, as `nohup` leaves `SIGHUP`) stays ignored, and installing
/// again is harmless. A `SIGKILL` of this process still orphans the groups.
///
/// # Errors
///
/// Returns `sigaction`'s error, which a valid signal and action never get.
#[expect(
    unsafe_code,
    reason = "std installs no signal handler, and a libc call is `unsafe`"
)]
pub fn guard_children_on_signal() -> io::Result<()> {
    let handler: extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void) =
        on_guarding_signal;
    for signal in GUARDING_SIGNALS {
        // SAFETY: an all-zero `sigaction` is a valid value of the struct of
        // integers and a signal set
        let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
        // SAFETY: a null action only reads the current one, into a live local
        // of the type `sigaction` expects
        if unsafe { libc::sigaction(signal, std::ptr::null(), &raw mut current) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if current.sa_sigaction == libc::SIG_IGN {
            continue;
        }
        // SAFETY: as above
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = handler as libc::sighandler_t;
        // no `SA_RESETHAND`: a second signal during the scan waits for it,
        // and the handler sets the default back itself before it raises;
        // `SA_SIGINFO`, so the handler reads what sent the signal
        action.sa_flags = libc::SA_RESTART | libc::SA_SIGINFO;
        // SAFETY: `sigemptyset` and `sigaddset` write only the live local's
        // signal set, each signal valid
        unsafe {
            libc::sigemptyset(&raw mut action.sa_mask);
            for blocked in GUARDING_SIGNALS {
                libc::sigaddset(&raw mut action.sa_mask, blocked);
            }
        }
        // SAFETY: the action points at `on_guarding_signal`, an
        // `extern "C" fn` of the three arguments `SA_SIGINFO` passes, which
        // lives as long as the process and is async-signal-safe; the old
        // action isn't asked for
        if unsafe { libc::sigaction(signal, &raw const action, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Gives [`guard_children_on_signal`]'s handler `note`, a line it writes to
/// stderr as it ends the process.
///
/// It's written once, after the kills, when a slot of the handler's tables
/// held a child, a group it killed or a child it named: what a process
/// whose children may have looked stuck says as it's interrupted. Set
/// once, before the handler can need it: the handler reads it by one
/// atomic load and writes it with `poll` and `write`, no allocation or
/// lock, from the thread that ends the process. A signal the process
/// ignores, which the handler never handles, writes nothing.
///
/// # Errors
///
/// Returns `EINVAL` for a note longer than [`SIGNAL_NOTE_MAX`], and
/// `EEXIST` once a note is set; a note set by a racing call is leaked.
pub fn note_on_signal(note: Vec<u8>) -> io::Result<()> {
    if note.len() > SIGNAL_NOTE_MAX {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    if !NOTE.load(Ordering::SeqCst).is_null() {
        return Err(io::Error::from_raw_os_error(libc::EEXIST));
    }
    let bytes: &'static [u8] = note.leak();
    let held = Box::into_raw(Box::new(bytes));
    NOTE.compare_exchange(
        std::ptr::null_mut(),
        held,
        Ordering::SeqCst,
        Ordering::SeqCst,
    )
    .map(drop)
    .map_err(|_| io::Error::from_raw_os_error(libc::EEXIST))
}

/// [`guard_children_on_signal`]'s handler: sets [`ENDING`], hands the
/// signal on to the main thread from any other thread, recording what sent
/// it, else waits for the slots reserved, unless this thread holds one,
/// kills each guarded group, sends the signal on to each named child for a
/// `SIGTERM` or one a process sent ([`sent_by_a_process`]), then a
/// `SIGTERM` pending behind any other signal and not ignored
/// ([`term_pending`]), writes the note when a slot held a child
/// ([`write_note`]), sets back the flags cleared for a child
/// ([`restore_stdio_nonblocking`]), and ends the process ([`end_by`]). Only
/// a handler that handed its signal on returns.
#[expect(
    unsafe_code,
    reason = "a signal handler calls libc's async-signal-safe calls, which are `unsafe`"
)]
extern "C" fn on_guarding_signal(
    signal: libc::c_int,
    info: *mut libc::siginfo_t,
    _context: *mut libc::c_void,
) {
    ENDING.store(true, Ordering::SeqCst);
    // SAFETY: `getpid` and `gettid` are async-signal-safe and take nothing
    let (pid, tid) = unsafe { (libc::getpid(), libc::syscall(libc::SYS_gettid)) };
    let main = tid == libc::c_long::from(pid);
    let sent = sent_by_a_process(signal, info, pid, main);
    if !main && hand_off_to_main_thread(signal, pid, sent) {
        return;
    }
    // a const-initialized thread local with no destructor, read without
    // any lazy step, so reading it here is safe
    let reserving = RESERVING
        .try_with(|count| count.load(Ordering::SeqCst) > 0)
        .unwrap_or(false);
    if !reserving {
        await_arming();
    }
    let mut held = false;
    for slot in &GUARDED {
        let pgid = slot.load(Ordering::SeqCst);
        // a slot holds 0, `RESERVED`, or a group above 1, never a caller's
        // group or every process
        if pgid > 1 {
            held = true;
            // SAFETY: `kill` is async-signal-safe and takes two integers,
            // touching none of this process's memory
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
        }
    }
    let passed = is_passed_on(signal, sent);
    let term_behind = signal != libc::SIGTERM && term_pending();
    for slot in &FORWARDED {
        let child = slot.load(Ordering::SeqCst);
        // as above: a process above 1, never a group or every process
        if child > 1 {
            held = true;
            if passed {
                // SAFETY: as above
                unsafe { libc::kill(child, signal) };
            }
            if term_behind {
                // SAFETY: as above
                unsafe { libc::kill(child, libc::SIGTERM) };
            }
        }
    }
    // after the kills, so a stderr slow to take it never delays them
    if held {
        write_note();
    }
    restore_stdio_nonblocking();
    end_by(signal)
}

/// Ends the process by `signal`'s default action, whichever thread the
/// handler runs on, or, where the kernel lets that end nothing, as in the
/// first process of a pid namespace, exits it with 128 plus the signal's
/// number: a process that lived on would have lost its children and could
/// launch no more ([`ENDING`]).
#[expect(
    unsafe_code,
    reason = "a signal handler calls libc's async-signal-safe calls, which are `unsafe`"
)]
pub(crate) fn end_by(signal: libc::c_int) -> ! {
    // SAFETY: an all-zero `sigaction` is a valid value of the struct of
    // integers and a signal set, and its handler is `SIG_DFL`, 0
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = libc::SIG_DFL;
    // SAFETY: `sigaction` is async-signal-safe and reads only the live
    // local; the old action isn't asked for
    unsafe { libc::sigaction(signal, &raw const action, std::ptr::null_mut()) };
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of
    // integers it is
    let mut raised: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: `raise`, `sigemptyset`, `sigaddset`, and `pthread_sigmask` are
    // async-signal-safe and write or read only the live local, the signal
    // valid; the signal is blocked until the last, which ends the process
    unsafe {
        libc::raise(signal);
        libc::sigemptyset(&raw mut raised);
        libc::sigaddset(&raw mut raised, signal);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &raw const raised, std::ptr::null_mut());
    }
    // SAFETY: `_exit` is async-signal-safe, takes an integer, and runs no
    // exit handler
    unsafe { libc::_exit(128 + signal) }
}

/// Writes the note [`note_on_signal`] set to stderr, unless none is set or
/// a handler took it already, giving up on a short write's rest as on any
/// error but `EINTR`, or when stderr isn't writable within
/// [`NOTE_POLL_MS`]. First `SIGPIPE` and `SIGTTOU` are ignored,
/// process-wide, as the process is ending: a write to a pipe whose reader
/// is gone then fails with `EPIPE` rather than end the process by
/// `SIGPIPE`, and one to its terminal from a background group, under
/// `TOSTOP`, goes through rather than stop the process by `SIGTTOU`.
#[expect(
    unsafe_code,
    reason = "a signal handler calls libc's async-signal-safe calls, which are `unsafe`"
)]
fn write_note() {
    if NOTE_TAKEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let note = NOTE.load(Ordering::SeqCst);
    if note.is_null() {
        return;
    }
    // SAFETY: a non-null `NOTE` is a leaked box's pointer to a `'static`
    // slice, stored once by `note_on_signal` and never freed or changed
    let mut rest: &[u8] = unsafe { *note };
    for quiet in [libc::SIGPIPE, libc::SIGTTOU] {
        // SAFETY: an all-zero `sigaction` is a valid value of the struct of
        // integers and a signal set
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = libc::SIG_IGN;
        // SAFETY: `sigaction` is async-signal-safe and reads only the live
        // local; the old action isn't asked for
        unsafe { libc::sigaction(quiet, &raw const action, std::ptr::null_mut()) };
    }
    let interrupted = || io::Error::last_os_error().raw_os_error() == Some(libc::EINTR);
    while !rest.is_empty() {
        let mut stderr = libc::pollfd {
            fd: libc::STDERR_FILENO,
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: `poll` is async-signal-safe and reads and writes only the
        // live local, one entry long
        let polled = unsafe { libc::poll(&raw mut stderr, 1, NOTE_POLL_MS) };
        if polled < 0 && interrupted() {
            continue;
        }
        // a closed descriptor polls as `POLLNVAL`, a hung-up one as `POLLHUP`
        if polled != 1 || stderr.revents & libc::POLLOUT == 0 {
            return;
        }
        // SAFETY: `write` is async-signal-safe and reads only `rest`, live
        // for `'static`, as long as it is
        let written = unsafe { libc::write(libc::STDERR_FILENO, rest.as_ptr().cast(), rest.len()) };
        match usize::try_from(written) {
            Ok(0) => return,
            Ok(count) => rest = rest.get(count..).unwrap_or_default(),
            Err(_) if interrupted() => {}
            Err(_) => return,
        }
    }
}

/// Whether a `SIGTERM` is pending for this thread or the process, blocked
/// while the handler runs, and not ignored, which the kernel holds pending
/// all the same while it's blocked; `false` when a call fails, so the
/// handler goes on as for any other signal.
#[expect(
    unsafe_code,
    reason = "std has no signal sets or `sigaction`, and libc's calls are `unsafe`"
)]
fn term_pending() -> bool {
    // SAFETY: an all-zero `sigaction` is a valid value of the struct of
    // integers and a signal set
    let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of
    // integers it is
    let mut pending: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: `sigaction` with a null action, `sigemptyset`, `sigpending`,
    // and `sigismember` are async-signal-safe and write or read only the
    // live locals, the signal valid
    unsafe {
        libc::sigaction(libc::SIGTERM, std::ptr::null(), &raw mut current) == 0
            && current.sa_sigaction != libc::SIG_IGN
            && libc::sigemptyset(&raw mut pending) == 0
            && libc::sigpending(&raw mut pending) == 0
            && libc::sigismember(&raw const pending, libc::SIGTERM) == 1
    }
}

/// Whether a signal ending the process goes on to a process beneath it that
/// a terminal's signal reaches itself, `sent` when a process sent it: always
/// a `SIGTERM`, which no terminal sends, and another only when sent.
pub(crate) const fn is_passed_on(signal: libc::c_int, sent: bool) -> bool {
    signal == libc::SIGTERM || sent
}

/// Whether a signal whose `si_code` is `code` is one a process sent, not the
/// kernel for a terminal.
pub(crate) const fn is_a_process_s(code: libc::c_int) -> bool {
    code <= 0
}

/// Whether a process sent `signal`, as `info` says: its code not above 0,
/// never the kernel's `SI_KERNEL` or another code above 0; `false` for a
/// null `info`. On the main thread, a signal this process sent itself is
/// read as a hand-off, by what [`HANDED_OFF`] recorded for it: the
/// hand-off's `tgkill` comes from this process whatever sent the signal
/// handed off. One with nothing recorded, which this process sent with no
/// hand-off, counts as a process's.
#[expect(
    unsafe_code,
    reason = "reads the `siginfo_t` the kernel passed the handler"
)]
fn sent_by_a_process(
    signal: libc::c_int,
    info: *const libc::siginfo_t,
    pid: libc::pid_t,
    main: bool,
) -> bool {
    if info.is_null() {
        return false;
    }
    // SAFETY: a non-null `info` is the `siginfo_t` the kernel wrote for
    // this handler, live while it runs, and a signal sent by `kill`,
    // `sigqueue`, or `tgkill` carries the sender's pid where `si_pid` reads
    let (code, sender) = unsafe { ((*info).si_code, (*info).si_pid()) };
    if !is_a_process_s(code) {
        return false;
    }
    if main && sender == pid {
        let recorded = handed_off(signal).map_or(UNRECORDED, |slot| slot.load(Ordering::SeqCst));
        return recorded != FROM_KERNEL;
    }
    true
}

/// The slot of [`HANDED_OFF`] for `signal`, `None` for a signal the
/// handler doesn't handle.
fn handed_off(signal: libc::c_int) -> Option<&'static AtomicU8> {
    let at = GUARDING_SIGNALS
        .iter()
        .position(|guarded| *guarded == signal)?;
    HANDED_OFF.get(at)
}

/// Records whether a process sent `signal` ([`HANDED_OFF`]), then sends it
/// to the process's main thread, by `tgkill`, for the handler on any other
/// thread; `false` when the call failed, so the handler goes on here.
#[expect(
    unsafe_code,
    reason = "std has no `tgkill`, and a raw system call is `unsafe`"
)]
fn hand_off_to_main_thread(signal: libc::c_int, pid: libc::pid_t, sent: bool) -> bool {
    if let Some(slot) = handed_off(signal) {
        // before the `tgkill`, so the main thread's handler reads it
        slot.fetch_max(
            if sent { FROM_PROCESS } else { FROM_KERNEL },
            Ordering::SeqCst,
        );
    }
    // SAFETY: `tgkill` is async-signal-safe and takes three integers,
    // touching none of this process's memory; the main thread's handler
    // then runs, this one's signal blocked there until it returns
    unsafe { libc::syscall(libc::SYS_tgkill, pid, pid, signal) == 0 }
}

/// Waits, at most [`ARMING_WAIT_NS`], for no slot of either table to be
/// reserved and not armed: each such one is a launch on another thread
/// between its reservation and its arming, which goes on while the handler
/// waits, and no slot is reserved from now.
#[expect(unsafe_code, reason = "`nanosleep` is a libc call, which is `unsafe`")]
fn await_arming() {
    let Some(deadline) = monotonic_ns().map(|now| now.saturating_add(ARMING_WAIT_NS)) else {
        return;
    };
    let reserved = || {
        GUARDED
            .iter()
            .chain(&FORWARDED)
            .any(|slot| slot.load(Ordering::SeqCst) == RESERVED)
    };
    while reserved() && monotonic_ns().is_some_and(|now| now < deadline) {
        let pause = libc::timespec {
            tv_sec: 0,
            tv_nsec: ARMING_POLL_NS,
        };
        // SAFETY: `nanosleep` is async-signal-safe and reads only the live
        // local; the time left isn't asked for
        unsafe { libc::nanosleep(&raw const pause, std::ptr::null_mut()) };
    }
}

/// `CLOCK_MONOTONIC`'s time in nanoseconds, `None` should the call fail;
/// async-signal-safe.
#[expect(
    unsafe_code,
    reason = "std's clock isn't async-signal-safe, and a libc call is `unsafe`"
)]
fn monotonic_ns() -> Option<u64> {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `clock_gettime` is async-signal-safe and writes only the live
    // local, of the type it expects
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) } != 0 {
        return None;
    }
    let seconds = u64::try_from(now.tv_sec).ok()?;
    let nanos = u64::try_from(now.tv_nsec).ok()?;
    Some(seconds.saturating_mul(1_000_000_000).saturating_add(nanos))
}

/// Sends `signal` to the thread `tid` of the process `tgid`, by `tgkill`;
/// a `signal` of 0 sends nothing and checks only that it could be sent.
///
/// For tests of a box, from inside it: std's `Child::kill` makes `kill`,
/// which the box's seccomp allowlist refuses, so only this call reaches what
/// Landlock's signal scope decides.
///
/// # Errors
///
/// Returns the call's error: `EPERM` when the signal may not be sent (a
/// Landlock scope among the reasons), `ESRCH` when no such thread exists, or
/// `EINVAL` for an invalid signal or a `tgid` or `tid` not above 0.
#[cfg(feature = "testing")]
pub fn signal_thread(tgid: libc::pid_t, tid: libc::pid_t, signal: libc::c_int) -> io::Result<()> {
    tgkill(tgid, tid, signal)
}

/// Checks that the calling thread may hand a signal on to the process's
/// main thread, as [`guard_children_on_signal`]'s handler does from any
/// other thread: `tgkill` with no signal, which sends nothing.
///
/// A thread restricted to a Landlock domain nested in the process's may
/// signal no process outside that domain, and only a kernel that exempts a
/// process's own threads from that scope lets it signal the main thread.
/// On one that doesn't, the handler on that thread can't hand off, kills
/// what that thread's own domain holds alone, and ends the process, so a
/// launch from such a thread checks first and starts nothing when this
/// fails.
///
/// # Errors
///
/// Returns the call's error: `EPERM` when the kernel refuses the signal,
/// Landlock's signal scope among the reasons.
pub fn check_hand_off() -> io::Result<()> {
    let pid = positive_pid(std::process::id())?;
    tgkill(pid, pid, 0)
}

/// `tgkill(tgid, tid, signal)`.
#[expect(
    unsafe_code,
    reason = "std has no `tgkill`, and a raw system call is `unsafe`"
)]
fn tgkill(tgid: libc::pid_t, tid: libc::pid_t, signal: libc::c_int) -> io::Result<()> {
    // SAFETY: `tgkill` takes three integers and reads or writes none of this
    // process's memory, so the call itself can't break memory safety; what a
    // signal's handler then does is that handler's own concern, as with
    // std's `Child::kill`
    let result = unsafe { libc::syscall(libc::SYS_tgkill, tgid, tid, signal) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// How many slots of the handler's tables the calling thread holds
/// reserved and not armed, for tests that check a launch's steps are
/// where they say.
#[cfg(feature = "testing")]
#[must_use]
pub fn reserving_on_this_thread() -> u32 {
    RESERVING.with(|count| count.load(Ordering::SeqCst))
}

#[cfg(test)]
mod tests {
    /// Each table's slots are reserved until it's full, then none is,
    /// until one is freed; a slot reserved and not armed holds what the
    /// handler waits on, counted in the thread's reservations until it's
    /// armed or dropped, and an id not above 1 isn't armed, its slot freed,
    /// nor guarded ([`super::guard_group`]), past `pid_t` either. No other
    /// test of this binary reserves a slot, so the counts are the tables'.
    #[test]
    fn a_full_table_reserves_nothing_until_a_slot_is_freed() {
        use super::{
            FORWARDED, FORWARDED_CHILDREN, GUARDED, GUARDED_GROUPS, GroupGuard, RESERVED,
            RESERVING, SignalForward, Unreserved,
        };
        use std::sync::atomic::Ordering;

        let reserving = || RESERVING.with(|count| count.load(Ordering::SeqCst));
        let mut groups: Vec<_> = std::iter::from_fn(|| GroupGuard::reserve().ok()).collect();
        assert_eq!(groups.len(), GUARDED_GROUPS);
        assert_eq!(reserving(), u32::try_from(GUARDED_GROUPS).unwrap());
        assert!(
            GUARDED
                .iter()
                .all(|slot| slot.load(Ordering::SeqCst) == RESERVED)
        );
        assert_eq!(GroupGuard::reserve().unwrap_err(), Unreserved::Full);
        assert!(groups.swap_remove(0).arm(1).is_err());
        assert_eq!(GUARDED[0].load(Ordering::SeqCst), 0);
        let guard = GroupGuard::reserve().unwrap().arm(4242).unwrap();
        assert_eq!(GUARDED[0].load(Ordering::SeqCst), 4242);
        assert_eq!(reserving(), u32::try_from(GUARDED_GROUPS - 1).unwrap());
        assert_eq!(GroupGuard::reserve().unwrap_err(), Unreserved::Full);
        assert!(guard.release());
        assert_eq!(GUARDED[0].load(Ordering::SeqCst), 0);
        drop(groups);
        assert_eq!(reserving(), 0);
        assert!(GUARDED.iter().all(|slot| slot.load(Ordering::SeqCst) == 0));
        for pgid in [0, 1, u32::MAX] {
            assert!(super::guard_group(pgid).is_none(), "{pgid}");
            assert_eq!(reserving(), 0, "{pgid}");
            assert!(
                GUARDED.iter().all(|slot| slot.load(Ordering::SeqCst) == 0),
                "{pgid}"
            );
        }

        let named: Vec<_> = std::iter::from_fn(|| SignalForward::reserve().ok()).collect();
        assert_eq!(named.len(), FORWARDED_CHILDREN);
        assert_eq!(SignalForward::reserve().unwrap_err(), Unreserved::Full);
        drop(named);
        assert_eq!(reserving(), 0);
        assert!(
            FORWARDED
                .iter()
                .all(|slot| slot.load(Ordering::SeqCst) == 0)
        );
    }

    /// A note longer than a pipe's atomic write is refused, one that long
    /// is set, and none is set past it. No other test of this binary sets
    /// one.
    #[test]
    #[expect(unsafe_code, reason = "reads the note as the handler does")]
    fn a_note_is_set_once_and_never_past_a_pipe_s_atomic_write() {
        use super::{NOTE, SIGNAL_NOTE_MAX, note_on_signal};
        use std::sync::atomic::Ordering;

        let refused = |note: Vec<u8>| note_on_signal(note).unwrap_err().raw_os_error();
        assert_eq!(refused(vec![b'n'; SIGNAL_NOTE_MAX + 1]), Some(libc::EINVAL));
        assert!(NOTE.load(Ordering::SeqCst).is_null());
        note_on_signal(vec![b'n'; SIGNAL_NOTE_MAX]).unwrap();
        assert_eq!(refused(b"again".to_vec()), Some(libc::EEXIST));
        // SAFETY: set above, a leaked box's pointer, never freed
        let note = unsafe { *NOTE.load(Ordering::SeqCst) };
        assert_eq!(note, vec![b'n'; SIGNAL_NOTE_MAX].as_slice());
    }

    /// A thread of a process in no Landlock domain may hand a signal on to
    /// the main thread, whichever thread asks.
    #[test]
    fn any_thread_of_an_unconfined_process_may_hand_off() {
        super::check_hand_off().unwrap();
        std::thread::spawn(|| super::check_hand_off().unwrap())
            .join()
            .unwrap();
    }
}
