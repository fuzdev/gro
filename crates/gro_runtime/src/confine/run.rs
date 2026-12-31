//! The run's box: the steps a run's process takes before its box goes up,
//! and the box installed.
//!
//! Each step consumes the token the step before it made and makes the next,
//! so the order is the compiler's to hold, and the last,
//! [`RunMounted::confine`], makes the [`RunConfined`] the engine takes
//! ([`Confinement::Run`](super::Confinement::Run)). On the process's main
//! thread, its only one:
//!
//! 0. Before any step, nothing changed: [`probe_floor`], the kernel's
//!    Landlock held to the floor the box needs, whose [`LandlockFloor`] the
//!    first step takes, and [`check_stdio`], stdin, stdout, and stderr held
//!    to what the box allows, so a refusal of either leaves the process as
//!    it started.
//! 1. [`RunClosed::close_inherited`]: every descriptor above stderr the
//!    process inherited is closed, since Landlock gates only what's opened
//!    after it, and a socket made before the namespace keeps the network it
//!    was made in. A run granted hosts then has its network helper started
//!    ([`RunClosed::start_helper`]), while the process is still in the host's
//!    network and outside every wall.
//! 2. [`RunClosed::enter_network`]: for a run that may start a program,
//!    the run's own user, pid, network, and mount namespace entered, its
//!    loopback brought up, and user namespaces nested in it refused
//!    (`gro_sys::namespace`), so a test binds and connects to `127.0.0.1`
//!    and reaches nothing outside the run ([`RunNetwork::Namespace`]), it and
//!    its programs see no process outside the run ([`RunProcesses::Own`]), and
//!    its mounts are its own to set (step 5). A process enters no pid
//!    namespace itself, so what returns is a new process, and the one that
//!    called waits outside the box for it to end
//!    (`gro_sys::process_list`). A run that starts no program, and that no grant
//!    flag gives `/proc`, enters a user and mount namespace alone and stays in the host's
//!    network with every internet socket refused
//!    ([`RunClosed::host_network`], [`RunNetwork::Host`]): its realm has no
//!    socket of its own to bind, and the walls refuse one to an exploit
//!    either way. Where the kernel refuses the process list with nothing
//!    changed, as where a container masks its `/proc`, the run keeps the
//!    machine's and the refusal's cause ([`RunProcesses::Refused`]), and
//!    enters the others without it, all or none. Where it refuses those too,
//!    the run takes the host's network with every internet socket refused, a
//!    run that may start a program keeping that refusal's cause
//!    ([`RunNetwork::InetRefused`]), and the host's mounts
//!    ([`RunMounts::Host`]); a process left in a namespace whose ids weren't
//!    all mapped fails ([`RunStepError::Stranded`]).
//! 3. [`RunNetworked::harden`]: every capability dropped
//!    (`gro_sys::capabilities`) but `CAP_SYS_ADMIN` where the run's mounts
//!    are still to be made, after the loopback and the nested refusal,
//!    which take capabilities the namespace gives; the process marked not
//!    dumpable, after the namespace, whose maps a process so marked can't
//!    write; its `core` hard limit lowered to 0; and its open-files soft
//!    limit raised to the hard one where it can be, as Node raises it,
//!    which a program the run starts inherits.
//! 4. [`RunHardened::prepare`]: the Landlock rules ([`BoxRules`]) opened
//!    from the run's plan (`plan::BoxPlan`) once the process is hardened,
//!    after what the run makes for itself (its tool directories,
//!    [`RunHardened::make_tool_dirs`], and its private directory,
//!    [`RunHardened::make_private_dir`]), so each rule names what was made.
//!    The token is the only way a run's rules open, so none can open before
//!    the first step closes the inherited descriptors by number, which would
//!    close a rule's handle under it: a guardrail against gro's own bug,
//!    held by the compiler. The box then owns the private directory, its
//!    lock with it, for as long as the box lasts.
//! 5. [`RunPrepared::mount`]: in a mount namespace of the run's own, every
//!    file no rule writes made read-only to it (`mounts.rs`), which holds
//!    the modes, times, and attribute flags Landlock gates none of, from the
//!    rules the step before opened; then the last capability dropped and
//!    the sets read back, and a terminal on stdin, stdout, or stderr opened
//!    again on those mounts (`gro_sys::reopen_stdio_terminals`). In the
//!    host's mounts it does nothing.
//! 6. [`RunMounted::confine`]: the thread count checked, then the
//!    process's descriptors (`gro_sys::unboxed_descriptors`), then
//!    Landlock, then the seccomp denylist (`seccomp::denylist`), each
//!    thread the process starts afterward inheriting both. The rules'
//!    handles are closed once the box takes them, but for a run that may
//!    start a program those its programs' boxes name, held past the box
//!    ([`ProgramRules`], `program.rs`), so no rule a program's box names is
//!    opened again by its path once the run's box is up.
//!
//! A priced build (`crate::prices`, `RunDefault`) can leave out the second
//! step's namespaces, its box then built for the run's own network form, the
//! pid namespace among them alone, the mount namespace among them with the
//! fifth's mounts, and
//! the sixth's Landlock or denylist, each to be timed; without the `prices`
//! feature nothing reads the switches and every step is taken.
//!
//! Between two steps the caller may run work on a thread it joins before
//! the next, as a pre-pass that reads the project does: every step after
//! the first that needs the process to have one thread reads the count
//! once a thread just joined has left it (`gro_sys::settled_thread_count`),
//! and refuses otherwise. Such a thread, run once the process is hardened,
//! holds the one capability kept for the mounts, which reaches only what
//! the run's own namespaces own. A step that fails refuses the run: its token is
//! spent, and the process may hold part of what the steps before did.
//!
//! The tokens hold the order of the steps, not what the caller opens between
//! them: a descriptor it holds across the box keeps the access it was opened
//! with. So [`RunMounted::confine`] refuses a process holding what the walls
//! would miss: a socket above stderr, which keeps the network it was made in,
//! but for the run's end of its helper's control pair ([`HelperEnd`]), which
//! reaches the helper alone, and of the pair it asks for its terminal over
//! ([`TerminalEnd`]), which reaches the process outside that waits for it and
//! has it do that one thing; a socket on stdin, stdout, or stderr unless it's a
//! connected unix stream, which reaches only its peer (a connected internet
//! stream can be disconnected, then connect elsewhere or listen); a directory on one of
//! those three, opened as a path alone among them, beneath which every path
//! resolves on the mounts it was opened on; a descriptor that holds
//! other files out of the scan's sight, acting on them with the credentials it
//! was made with (an `io_uring` instance, whose registered files need no
//! descriptor); and a file above stderr open for writing, which would stay
//! writable past Landlock, since it checks only an open. A pipe's end and an
//! anonymous inode (an `eventfd`, an `epoll`) open for writing reach no file,
//! and pass. The one file it takes open for writing is a `phases` build's
//! (`crate::phases`), which writes its marks there at exit and never ships.
//!
//! The box, installed by [`RunMounted::confine`] on the calling thread:
//!
//! - **Landlock**, at ABI 6 (Linux 6.12) or later, every rule enforced in
//!   full or the confinement fails, as eval's: of every filesystem right
//!   ABI 6 knows, only what the rules grant, each beneath the handle it
//!   opened; both scopes, so no signal reaches a process outside the box
//!   and no connection an abstract unix socket outside it; and in the
//!   host's network, binding and connecting TCP sockets refused. In the
//!   run's own namespace TCP is left to the namespace.
//! - **The denylist**, its socket rule by the network form (`NetForm`):
//!   every call number classified, a family refused by its reason, as its
//!   module doc says. It allows `execve`, so the run spawns its tools, and
//!   every program the run starts inherits the whole box.
//!
//! What holds, and what defeats it. Each wall is a boundary, the kernel's,
//! against everything in the process and every program it starts: the
//! project's code and tests, a dependency, the tools, and an exploit of the
//! engine. Landlock holds the user's files outside the rules (the home
//! directory among them, and `.git` or `node_modules` where the rules leave
//! them out), and the run's mounts the mode, times, and attribute flags of
//! each and hold a write there a second time; the namespaces and, in the
//! host's network, Landlock's TCP wall
//! with the denylist hold the network; the pid namespace, with a `/proc` that
//! shows it alone, holds what every process outside the run would tell of
//! itself, its command line among them; the denylist holds the kernel
//! surface no rule reaches (unix sockets by path, nested user namespaces,
//! the keyrings, System V IPC and message queues, ownership and
//! extended-attribute changes, other processes' memory and limits). Each is
//! defeated by a kernel bug, and the box as a whole by what its rules
//! allow: a write root a later command runs unboxed, a secret the rules let
//! it read (`.env*` in a readable tree), the mode and time changes the
//! run's mounts leave it (`mounts.rs` lists them), which are those of any
//! file the user owns where the host refuses the namespaces,
//! what the run prints, and a socket on stdin, stdout, or stderr that the
//! launcher chose, a connected unix stream, which reaches only its peer.
//! A program the run starts can't signal it: each runs in a box of its own
//! inside this one (`program.rs`), whose signal scope keeps the run out.
//!
//! Closing the inherited descriptors is part of that boundary: the walls gate
//! only what's opened after them, and a descriptor without close-on-exec passes
//! to every program the run starts, a socket on the host's network among them.
//! What passes it is a descriptor the process opens between the steps, of which
//! the scan before the box refuses a socket, a descriptor that hides files, and
//! a file open for writing. It passes a file open for reading, which stays
//! readable past the walls, and stdio, which the launcher chose (a socket there
//! only as a connected unix stream, and no directory). Marking the process not
//! dumpable keeps a program the run starts from reading the run's own `/proc`
//! files (its environment, its memory): the plan grants `/proc` read, and
//! Landlock refuses those reads only to a process outside the domain, so the
//! mark holds them here, with the denylist refusing `ptrace` and
//! `process_vm_*`. Dropping the capabilities is defense in depth against an exploit
//! of the process itself, since a program it starts holds none after `exec`
//! anyway, but for `CAP_SYS_ADMIN`: with it an exploit would set a mount
//! writable again, so its drop is part of the mounts' wall. The `core` limit
//! is a guardrail against an accident, a crash writing the process's memory
//! and environment to disk, not a wall: deliberate code writes what it holds
//! into a write root. The open-files raise is
//! availability, no wall, and best-effort, as `gro run`'s in no box is.

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use gro_sys::UnboxedStdio;
use gro_sys::beneath;
use gro_sys::capabilities::{self, CapabilityError};
use gro_sys::mounts::MountNamespace;
use gro_sys::namespace::{
    self, MapStep, NamespaceError, NamespaceRefused, Refusal, UserNetNamespace,
};
use gro_sys::private_dir::{self, PrivateDir, PrivateDirError};
use gro_sys::process_list::{self, ProcessList, Terminal};

use super::landlock::{self, TcpWall};
use super::mounts::{self, MountError, RunMounts};
use super::plan::{Anchor, BoxPlan, OWN_PROC, Opening};
use super::program::{ProgramRules, ProgramWrites};
use super::rules::{BoxRules, InstalledRule, RealRights, RuleError};
use super::{ConfineError, NetForm, Threads, alone};
use crate::phases;
use crate::prices::{self, RunDefault};

/// The kernel's Landlock, probed and found at the floor the box needs, with
/// nothing changed: what the run's first step takes, made only by
/// [`probe_floor`].
#[derive(Debug)]
pub struct LandlockFloor {
    /// Made only there, so a value is the proof.
    _probed: (),
}

/// The kernel's Landlock probed, changing nothing: the status read with no
/// flag set, so no `restrict_self` call is made and `no_new_privs` is left
/// as it was, then held to the floor the box needs.
///
/// # Errors
///
/// Returns [`ConfineError::NoLandlock`] or [`ConfineError::LandlockAbi`]
/// for a kernel below the floor, or [`ConfineError::Landlock`] when the
/// status can't be read.
pub fn probe_floor() -> Result<LandlockFloor, ConfineError> {
    landlock::probe_floor()?;
    Ok(LandlockFloor { _probed: () })
}

/// Checks stdin, stdout, and stderr as the box will, before anything
/// changes.
///
/// Each that is a socket must be a connected unix stream, which
/// reaches its peer alone, and none may be a directory, beneath which every
/// path resolves on the mounts it was opened on. [`RunMounted::confine`]
/// checks them again.
///
/// # Errors
///
/// Returns [`ConfineError::StdioSocket`] naming each socket that isn't one,
/// or else [`ConfineError::StdioDirectory`] naming each directory, or
/// [`ConfineError::DescriptorsUnread`] when one can't be read.
pub fn check_stdio() -> Result<(), ConfineError> {
    refuse_stdio(gro_sys::unboxed_stdio().map_err(ConfineError::DescriptorsUnread)?)
}

/// Refuses `stdio`, what stdin, stdout, and stderr hold that the box's walls
/// would miss, when it's anything.
fn refuse_stdio(stdio: UnboxedStdio) -> Result<(), ConfineError> {
    let UnboxedStdio {
        sockets,
        directories,
    } = stdio;
    if !sockets.is_empty() {
        return Err(ConfineError::StdioSocket { fds: sockets });
    }
    if !directories.is_empty() {
        return Err(ConfineError::StdioDirectory { fds: directories });
    }
    Ok(())
}

/// The process with every descriptor it inherited above stderr closed:
/// the run's first step, made only by [`RunClosed::close_inherited`].
#[derive(Debug)]
pub struct RunClosed {
    /// The floor probed before it, carried so a value is the proof of both.
    _floor: LandlockFloor,
    /// The run's ends of the pairs it has with processes outside its box.
    ends: Ends,
}

/// The run's end of a socket pair whose other end is a process of Gro's outside
/// the box, held by `T`: a socket above stderr the box goes up with.
///
/// Its box passes over the descriptor this owns, and no number a caller names,
/// and only the steps here make one, of a pair made for it. It's read back
/// as the box goes up: still the socket made, and connected to its peer, which
/// it can't be disconnected from. It's close-on-exec, so no program the run
/// starts has it.
#[derive(Debug)]
pub struct PairEnd<T> {
    end: T,
    /// The device and inode numbers of the socket made, which no other has
    /// while it's open.
    id: (u64, u64),
}

/// The run's end of the control pair of its network helper, which
/// [`RunClosed::start_helper`] makes and the run takes with
/// [`RunConfined::take_helper`].
pub type HelperEnd = PairEnd<OwnedFd>;

/// The terminal the run was started in, with the run's end of the pair it asks to
/// have it back over.
///
/// [`RunClosed::enter_network`] makes it (`gro_sys::process_list`), and the run
/// takes it with [`RunConfined::take_terminal`].
pub type TerminalEnd = PairEnd<Terminal>;

impl<T: AsFd> PairEnd<T> {
    fn new(end: T) -> io::Result<Self> {
        let id = file_id(end.as_fd())?;
        Ok(Self { end, id })
    }

    /// The descriptor's number, while it's still the socket made, connected to
    /// its peer.
    fn as_made(&self) -> io::Result<Option<RawFd>> {
        let fd = self.end.as_fd();
        let is_as_made =
            file_id(fd)? == self.id && gro_sys::socket_is_connected_unix_stream(fd.as_raw_fd())?;
        Ok(is_as_made.then(|| fd.as_raw_fd()))
    }
}

impl From<HelperEnd> for OwnedFd {
    fn from(helper: HelperEnd) -> Self {
        helper.end
    }
}

impl From<TerminalEnd> for Terminal {
    fn from(terminal: TerminalEnd) -> Self {
        terminal.end
    }
}

/// Equal as the same socket.
impl<T> PartialEq for PairEnd<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for PairEnd<T> {}

/// The ends of the pairs the box goes up with, the only sockets above stderr it
/// does.
#[derive(Debug, Default, PartialEq, Eq)]
struct Ends {
    /// Its network helper's, if it has one.
    helper: Option<HelperEnd>,
    /// Its terminal's, for a run with a process list of its own that was started
    /// in one.
    terminal: Option<TerminalEnd>,
}

impl Ends {
    /// The number of each that's still as it was made.
    fn as_made(&self) -> io::Result<[Option<RawFd>; 2]> {
        let helper = self.helper.as_ref().map(PairEnd::as_made).transpose()?;
        let terminal = self.terminal.as_ref().map(PairEnd::as_made).transpose()?;
        Ok([helper.flatten(), terminal.flatten()])
    }
}

/// The device and inode numbers of what `fd` names.
fn file_id(fd: BorrowedFd<'_>) -> io::Result<(u64, u64)> {
    let metadata = std::fs::File::from(fd.try_clone_to_owned()?).metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

/// The process in its network: its own namespace, or the host's with
/// internet sockets refused. Made only by [`RunClosed::enter_network`] and
/// [`RunClosed::host_network`].
#[derive(Debug)]
pub struct RunNetworked {
    /// As [`RunClosed::ends`].
    ends: Ends,
    /// The network it's in.
    network: RunNetwork,
    /// Whose processes it sees.
    processes: RunProcesses,
    /// The mount namespace of its own, none in the host's mounts.
    mounts: Option<MountNamespace>,
}

/// The process hardened: no capability but the one its mounts take, where
/// it has those to make, not dumpable, its limits set.
/// Made only by [`RunNetworked::harden`].
#[derive(Debug)]
pub struct RunHardened {
    /// As [`RunClosed::ends`].
    ends: Ends,
    /// The network it's in.
    network: RunNetwork,
    /// Whose processes it sees.
    processes: RunProcesses,
    /// The mount namespace of its own, none in the host's mounts.
    mounts: Option<MountNamespace>,
}

/// The run's box, computed: its rules, each opened, and the network it's
/// for. Made only by [`RunHardened::prepare`].
#[derive(Debug)]
pub struct RunPrepared {
    /// As [`RunClosed::ends`].
    ends: Ends,
    /// Landlock's rules.
    rules: BoxRules,
    /// What each program the run may start writes, none for a run that
    /// starts none, whose boxes are built from the rules' handles, held
    /// past the run's.
    programs: Vec<ProgramWrites>,
    /// The write set of each program that has one, by the name the run
    /// grants it as.
    writes: BTreeMap<String, ProgramWrites>,
    /// The network the box is for.
    network: RunNetwork,
    /// Whose processes the run sees.
    processes: RunProcesses,
    /// The run's private directory, if it has one, held, its lock with it,
    /// as long as the box is.
    private: Option<RunPrivateDir>,
    /// The mount namespace of its own, none in the host's mounts.
    mounts: Option<MountNamespace>,
    /// The project's root, a real path.
    root: PathBuf,
    /// The project's root, opened to resolve beneath.
    project: OwnedFd,
    /// The top-level entries a run that writes the root's leaves out
    /// ([`BoxPlan::left_out`]).
    left_out: Vec<PathBuf>,
}

/// The run's box, computed, and its mounts made.
///
/// Every file no rule writes is read-only to the process, which holds no
/// capability, or it's in the host's mounts, where the namespaces were
/// refused. Made only by [`RunPrepared::mount`].
#[derive(Debug)]
pub struct RunMounted {
    /// As [`RunClosed::ends`].
    ends: Ends,
    /// Landlock's rules.
    rules: BoxRules,
    /// As [`RunPrepared::programs`].
    programs: Vec<ProgramWrites>,
    /// As [`RunPrepared::writes`].
    writes: BTreeMap<String, ProgramWrites>,
    /// The network the box is for.
    network: RunNetwork,
    /// Whose processes the run sees.
    processes: RunProcesses,
    /// As [`RunPrepared::private`].
    private: Option<RunPrivateDir>,
    /// Whose mounts it's in.
    mounts: RunMounts,
}

/// The process confined to the run's box, from the thread that installed
/// it. Made only by [`RunMounted::confine`].
#[derive(Debug, PartialEq, Eq)]
pub struct RunConfined {
    /// As [`RunClosed::ends`].
    ends: Ends,
    /// The rules the box installed, in order, for messages.
    rules: Vec<InstalledRule>,
    /// The paths of the optional rules that had nothing to name.
    absent: Vec<PathBuf>,
    /// The network it's in.
    network: RunNetwork,
    /// Whose processes it sees.
    processes: RunProcesses,
    /// Whose mounts it's in.
    mounts: RunMounts,
    /// The run's private directory, if it has one, held, its lock with it,
    /// as long as the box is: a sweep by another run removes it only once
    /// this process is gone.
    private: Option<RunPrivateDir>,
    /// For a run that may start a program, the rules its programs' boxes
    /// are built from, their handles held past the run's box, until taken
    /// ([`RunConfined::take_program_rules`]).
    programs: Option<Box<ProgramRules>>,
}

/// The network a run's box holds it in, which decides its TCP wall and its
/// denylist's socket rule ([`NetForm`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunNetwork {
    /// A network namespace of the run's own, its loopback up and nested user
    /// namespaces refused in the user namespace that owns it.
    Namespace,
    /// The host's network, every internet socket refused, since the kernel
    /// refused the namespaces with nothing changed: why, as the settings
    /// tell it, and the refused call's error number, if one was made.
    InetRefused {
        /// The likely cause.
        cause: Refusal,
        /// The error number the refusal carries
        /// (`gro_sys::namespace::NamespaceRefused::errno`).
        errno: Option<i32>,
    },
    /// The host's network, every internet socket refused, since the run
    /// starts no program and reads no `/proc` a flag grants, and so takes no
    /// network namespace of its own.
    Host,
    /// The host's network with internet sockets allowed, by a priced build
    /// that took no namespace (`prices`): the box is built as for
    /// [`Self::Namespace`], and its loopback is the machine's.
    Priced,
}

impl RunNetwork {
    /// The network form the box's walls are built for.
    pub const fn form(&self) -> NetForm {
        match self {
            Self::Namespace | Self::Priced => NetForm::Namespace,
            Self::InetRefused { .. } | Self::Host => NetForm::InetRefused,
        }
    }
}

/// Whose processes a run sees, and its programs: what `/proc` shows them, and
/// what a call that takes a pid reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunProcesses {
    /// The run's own and its programs', in a process list of the run's own.
    Own,
    /// The machine's, since it refused the run a list of its own with nothing
    /// changed: why, and the refused call's error number, if one was made, as
    /// [`RunNetwork::InetRefused`] has them. The run may hold its other
    /// namespaces all the same, which [`RunConfined::network`] says.
    Refused {
        /// The likely cause.
        cause: Refusal,
        /// The error number the refusal carries.
        errno: Option<i32>,
    },
    /// The machine's, since the run takes no list ([`RunClosed::host_network`]).
    Machine,
}

/// The host's network, for the namespaces `refused` with nothing changed.
fn inet_refused(refused: &NamespaceRefused) -> RunNetwork {
    RunNetwork::InetRefused {
        cause: refused.cause(),
        errno: refused.errno(),
    }
}

/// Why a step of the run's start before its box failed. The process may
/// hold part of what the steps before it did, and runs nothing.
#[derive(Debug, thiserror::Error)]
pub enum RunStepError {
    /// The inherited descriptors couldn't be closed.
    #[error("failed to close the descriptors the process inherited")]
    Descriptors(#[source] io::Error),
    /// The process has another thread: the inherited descriptors close by
    /// number, a user namespace takes a process of one thread, and
    /// capabilities are each thread's own.
    #[error(transparent)]
    Threads(#[from] Threads),
    /// The thread count couldn't be read.
    #[error("failed to read the thread count")]
    ThreadsUnread(#[source] io::Error),
    /// The process entered a user namespace and a map's write failed, so
    /// its ids aren't all mapped, which nothing in it can undo.
    #[error(
        "the process entered a user namespace and failed to write {step}, so its ids aren't all \
         mapped, which can't be undone"
    )]
    Stranded {
        /// The write that failed.
        step: MapStep,
        /// Its error.
        #[source]
        source: io::Error,
    },
    /// The run's own process list couldn't be finished, its namespaces made: no
    /// run was started.
    #[error("failed to {step} for the run's process list")]
    ProcessList {
        /// What failed.
        step: &'static str,
        /// Its error.
        #[source]
        source: io::Error,
    },
    /// The namespace's loopback couldn't be brought up.
    #[error("failed to bring the run's loopback up")]
    Loopback(#[source] namespace::LoopbackError),
    /// User namespaces nested in the run's couldn't be refused.
    #[error("failed to refuse user namespaces nested in the run's")]
    NestedNamespaces(#[source] io::Error),
    /// The capabilities couldn't be dropped.
    #[error("failed to drop the process's capabilities")]
    Capabilities(#[source] CapabilityError),
    /// The process couldn't be marked not dumpable.
    #[error("failed to mark the process not dumpable")]
    Dumpable(#[source] io::Error),
    /// The `core` hard limit couldn't be lowered.
    #[error("failed to lower the core dump limit to 0")]
    CoreLimit(#[source] io::Error),
}

impl RunClosed {
    /// Closes every descriptor above stderr the process inherited
    /// (`gro_sys::close_inherited_fds`): the run's first step.
    ///
    /// # Precondition
    ///
    /// No value in the process owns a descriptor above 2: it's called on
    /// the main thread, the only one, before the process opens anything.
    /// The descriptors close by number, so one a `File` or an `OwnedFd`
    /// held would close under it, and the next open could reuse its number,
    /// a break of std's I/O safety. The thread count is checked; an owner
    /// on the calling thread isn't, as `gro_sys::close_inherited_fds`'s doc
    /// says.
    ///
    /// It takes the [`LandlockFloor`] [`probe_floor`] made, so the floor is
    /// known before anything changes: a kernel below it is told while the
    /// process is still as it started, when running the Node gro in its
    /// place hands that the process a Node gro would have.
    ///
    /// # Errors
    ///
    /// Returns [`RunStepError::Threads`] or [`RunStepError::ThreadsUnread`]
    /// for a thread count other than 1 or unread, settled
    /// (`gro_sys::settled_thread_count`), with nothing closed, or
    /// [`RunStepError::Descriptors`] when the close fails.
    pub fn close_inherited(floor: LandlockFloor) -> Result<Self, RunStepError> {
        let count = gro_sys::settled_thread_count().map_err(RunStepError::ThreadsUnread)?;
        if count != 1 {
            return Err(Threads {
                count,
                first_step: true,
            }
            .into());
        }
        gro_sys::close_inherited_fds().map_err(RunStepError::Descriptors)?;
        Ok(Self {
            _floor: floor,
            ends: Ends::default(),
        })
    }

    /// Makes the control pair of the run's network helper, sends `first` over it,
    /// and has `start` start the helper with the other end, which it gives no other
    /// process. So the helper finds `first` there from its first instruction.
    ///
    /// # Errors
    ///
    /// Returns why the pair couldn't be made, that `first` is longer than the
    /// kernel sends as one message, or `start`'s own error.
    pub fn start_helper(
        mut self,
        first: &[u8],
        start: impl FnOnce(OwnedFd) -> io::Result<()>,
    ) -> io::Result<Self> {
        let (ours, theirs) = gro_sys::helper::control_pair()?;
        let helper = HelperEnd::new(ours)?;
        gro_sys::helper::send(helper.end.as_fd(), first)?;
        start(theirs)?;
        self.ends.helper = Some(helper);
        Ok(self)
    }

    /// Enters the run's network, mounts, and process list, as the
    /// [module doc](self) says: its own user, pid, network, and mount namespace
    /// with loopback up and nested user namespaces refused; or where the kernel
    /// refuses the list, the others without it; or where it refuses those, the
    /// host's, with internet sockets refused.
    ///
    /// Where it makes the list, this returns in a new process, the run, and the
    /// one that called ends as the run ends and never returns
    /// (`gro_sys::process_list::enter`).
    ///
    /// # Errors
    ///
    /// Returns [`RunStepError::Threads`] for another thread, with nothing
    /// changed; [`RunStepError::ProcessList`] for a list made that couldn't be
    /// finished; [`RunStepError::Stranded`] for a namespace entered whose
    /// maps failed; [`RunStepError::Loopback`] or
    /// [`RunStepError::NestedNamespaces`] for a namespace entered whose
    /// next step failed.
    pub fn enter_network(self) -> Result<RunNetworked, RunStepError> {
        // a priced build can stay in the host's namespaces, its box built
        // for the run's own network all the same (`prices`)
        if prices::off(RunDefault::Namespace) {
            return Ok(RunNetworked {
                ends: self.ends,
                network: RunNetwork::Priced,
                processes: RunProcesses::Machine,
                mounts: None,
            });
        }
        // or in the machine's process list
        let processes = if prices::off(RunDefault::ProcessList) {
            RunProcesses::Machine
        } else {
            match process_list::enter() {
                Ok(list) => return self.with_list(list),
                Err(error) => {
                    let refused = refused(error)?;
                    RunProcesses::Refused {
                        cause: refused.cause(),
                        errno: refused.errno(),
                    }
                }
            }
        };
        // or in the host's mounts
        let entered = if prices::off(RunDefault::Mounts) {
            namespace::enter_user_net_namespace().map(|network| (network, None))
        } else {
            namespace::enter_user_net_mount_namespace()
                .map(|(network, mounts)| (network, Some(mounts)))
        };
        match entered {
            Ok((network, mounts)) => {
                set_up(&network)?;
                Ok(RunNetworked {
                    ends: self.ends,
                    network: RunNetwork::Namespace,
                    processes,
                    mounts,
                })
            }
            Err(error) => Ok(RunNetworked {
                ends: self.ends,
                network: network_refused(error)?,
                processes,
                mounts: None,
            }),
        }
    }

    /// The process in `list`, its own process list and namespaces.
    fn with_list(self, list: ProcessList) -> Result<RunNetworked, RunStepError> {
        let ProcessList {
            network,
            mounts,
            terminal,
        } = list;
        set_up(&network)?;
        let terminal =
            terminal
                .map(PairEnd::new)
                .transpose()
                .map_err(|source| RunStepError::ProcessList {
                    step: "identify a socket made",
                    source,
                })?;
        Ok(RunNetworked {
            ends: Ends {
                terminal,
                ..self.ends
            },
            network: RunNetwork::Namespace,
            processes: RunProcesses::Own,
            // a priced build can leave them as they are, writable
            mounts: (!prices::off(RunDefault::Mounts)).then_some(mounts),
        })
    }

    /// Stays in the host's network, every internet socket refused, as a run that
    /// starts no program and reads no `/proc` a flag grants does
    /// ([`RunNetwork::Host`]), and enters
    /// its own user and mount namespace, nested user namespaces refused, or
    /// where the kernel refuses the namespaces, stays in the host's mounts,
    /// which [`RunConfined::mounts`] says and nothing is printed about.
    ///
    /// # Errors
    ///
    /// Returns [`RunStepError::Threads`] for another thread, with nothing
    /// changed; [`RunStepError::Stranded`] for a namespace entered whose
    /// maps failed; or [`RunStepError::NestedNamespaces`] for one entered
    /// whose next step failed.
    pub fn host_network(self) -> Result<RunNetworked, RunStepError> {
        // a priced build can stay in the host's mounts (`prices`)
        let mounts = if prices::off(RunDefault::Namespace) || prices::off(RunDefault::Mounts) {
            None
        } else {
            match namespace::enter_user_mount_namespace() {
                Ok(mounts) => {
                    mounts
                        .refuse_nested_user_namespaces()
                        .map_err(RunStepError::NestedNamespaces)?;
                    Some(mounts)
                }
                Err(error) => {
                    // a refusal changed nothing; anything else fails
                    network_refused(error)?;
                    None
                }
            }
        };
        Ok(RunNetworked {
            ends: self.ends,
            network: RunNetwork::Host,
            processes: RunProcesses::Machine,
            mounts,
        })
    }
}

/// Brings the loopback of `network`, just entered, up and refuses user namespaces
/// nested in it.
fn set_up(network: &UserNetNamespace) -> Result<(), RunStepError> {
    network.loopback_up().map_err(RunStepError::Loopback)?;
    network
        .refuse_nested_user_namespaces()
        .map_err(RunStepError::NestedNamespaces)
}

/// The network a run takes when the namespaces failed with `error`: the
/// host's for a refusal, which changed nothing, and none otherwise.
pub(super) fn network_refused(error: NamespaceError) -> Result<RunNetwork, RunStepError> {
    refused(error).map(|refused| inet_refused(&refused))
}

/// The refusal `error` is, which changed nothing, or the step it failed at.
fn refused(error: NamespaceError) -> Result<NamespaceRefused, RunStepError> {
    match error {
        NamespaceError::Refused(refused) => Ok(refused),
        NamespaceError::Threads { count } => Err(Threads {
            count,
            first_step: false,
        }
        .into()),
        NamespaceError::Stranded { step, source } => Err(RunStepError::Stranded { step, source }),
        NamespaceError::Unready { step, source } => Err(RunStepError::ProcessList { step, source }),
    }
}

impl RunNetworked {
    /// The network the process is in.
    pub const fn network(&self) -> &RunNetwork {
        &self.network
    }

    /// Whose processes the process sees.
    pub const fn processes(&self) -> RunProcesses {
        self.processes
    }

    /// Hardens the process, as the [module doc](self) says: every
    /// capability dropped, but `CAP_SYS_ADMIN` where its mounts are to be
    /// made, not dumpable, the `core` hard limit 0, the
    /// open-files soft limit at the hard one where it can be.
    ///
    /// # Errors
    ///
    /// Returns [`RunStepError::Threads`] or [`RunStepError::ThreadsUnread`]
    /// for a thread count other than 1 or unread, with nothing changed, or
    /// the step that failed after it.
    pub fn harden(self) -> Result<RunHardened, RunStepError> {
        let dropped = if self.mounts.is_some() {
            capabilities::drop_capabilities_but_sys_admin()
        } else {
            capabilities::drop_capabilities()
        };
        dropped.map_err(|error| match error {
            CapabilityError::Threads { count } => Threads {
                count,
                first_step: false,
            }
            .into(),
            CapabilityError::ThreadsUnread(source) => RunStepError::ThreadsUnread(source),
            error => RunStepError::Capabilities(error),
        })?;
        gro_sys::set_not_dumpable().map_err(RunStepError::Dumpable)?;
        gro_sys::lower_hard_limit(gro_sys::Resource::Core, 0).map_err(RunStepError::CoreLimit)?;
        // best-effort, as `gro run`'s in no box is: a program the run starts runs
        // with the limit it was given, as under Node
        let _ = gro_sys::raise_open_files_limit();
        Ok(RunHardened {
            ends: self.ends,
            network: self.network,
            processes: self.processes,
            mounts: self.mounts,
        })
    }
}

/// The run's private directory, made only once the process is hardened.
///
/// [`RunHardened::make_private_dir`] makes it, so its descriptor is never
/// one the first step closes under it, and it's the only anchor
/// [`RunHardened::prepare`] opens the private directory's rule beneath.
#[derive(Debug)]
pub struct RunPrivateDir {
    /// The directory, held by its lock.
    dir: PrivateDir,
    /// Its absolute path, for messages.
    path: PathBuf,
}

impl RunPrivateDir {
    /// Its absolute path, as made.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Equal as the same directory made at the same path, the lock aside.
impl PartialEq for RunPrivateDir {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.dir.id() == other.dir.id()
    }
}

impl Eq for RunPrivateDir {}

impl RunHardened {
    /// Makes the run's private directory beneath `parent`, whose absolute
    /// path is `parent_path` (`gro_sys::private_dir::make_private_dir`),
    /// once the process is hardened.
    ///
    /// # Errors
    ///
    /// Returns why it couldn't be made, as `gro_sys` names it.
    pub fn make_private_dir(
        &self,
        parent: BorrowedFd<'_>,
        parent_path: &Path,
    ) -> Result<RunPrivateDir, PrivateDirError> {
        let dir = private_dir::make_private_dir(parent)?;
        let path = parent_path.join(dir.name());
        Ok(RunPrivateDir { dir, path })
    }

    /// The box `plan` plans, its rules opened now, once the process is
    /// hardened, for the network it's in: each in the plan's order, by its
    /// real path or beneath its anchor, the project's root and `/` each
    /// opened by its real path with every symlink refused, the private
    /// directory by `private`'s descriptor, which only this token makes,
    /// held to the directory it made by its device and inode numbers. The
    /// box then owns `private`, so its lock lasts as long as the box. The
    /// token is the only way a run's rules open, so none opens before the
    /// inherited descriptors close, which would close it under its owner: a
    /// guardrail against gro's own bug.
    ///
    /// # Errors
    ///
    /// Returns the first rule refused ([`RuleError`]): one that can't open
    /// as the [rules' module doc](super::rules) says, an anchor that can't
    /// open, refused as the rules beneath it, or a rule beneath the private
    /// directory when `private` is none.
    pub fn prepare(
        self,
        plan: &BoxPlan,
        private: Option<RunPrivateDir>,
    ) -> Result<RunPrepared, RuleError> {
        let root = Path::new("/");
        let open_anchor = |path: &Path| {
            beneath::open_root(path).map_err(|source| RuleError::Open {
                path: path.to_owned(),
                source,
            })
        };
        let project = open_anchor(plan.root())?;
        let slash = open_anchor(root)?;
        let mut rules = BoxRules::new();
        for rule in plan.rules() {
            match &rule.opening {
                Opening::Real { path, rights } => {
                    rules.real(path, *rights, rule.need, rule.source)?;
                }
                Opening::OwnProc => {
                    let link = Path::new(OWN_PROC);
                    let own = std::fs::read_link(link).map_err(|source| RuleError::Open {
                        path: link.to_owned(),
                        source,
                    })?;
                    let own = link.with_file_name(own);
                    rules.real(&own, RealRights::Read, rule.need, rule.source)?;
                }
                Opening::Beneath {
                    anchor,
                    path,
                    rights,
                } => {
                    let (dir, dir_path) = match (anchor, private.as_ref()) {
                        (Anchor::Project, _) => (project.as_fd(), plan.root()),
                        (Anchor::Slash, _) => (slash.as_fd(), root),
                        (Anchor::PrivateTemp, Some(private)) => {
                            held_private(private)?;
                            (private.dir.dir(), private.path.as_path())
                        }
                        (Anchor::PrivateTemp, None) => {
                            return Err(RuleError::NoPrivateDir { path: path.clone() });
                        }
                    };
                    rules.beneath(dir, dir_path, path, *rights, rule.need, rule.source)?;
                }
            }
        }
        Ok(RunPrepared {
            ends: self.ends,
            rules,
            programs: plan.program_writes(),
            writes: plan.writes_by_name(),
            network: self.network,
            processes: self.processes,
            private,
            mounts: self.mounts,
            root: plan.root().to_owned(),
            project,
            left_out: plan.left_out().to_vec(),
        })
    }
}

/// That `private`'s descriptor still names the directory made for the run:
/// a second chain of tokens closes descriptors by number, and a number
/// reused since would name another directory.
fn held_private(private: &RunPrivateDir) -> Result<(), RuleError> {
    match file_id(private.dir.dir()) {
        Ok(id) if id == private.dir.id() => Ok(()),
        _ => Err(RuleError::PrivateDirChanged {
            path: private.path.clone(),
        }),
    }
}

impl RunPrepared {
    /// Makes the run's mounts, as the [module doc](self) says and
    /// `mounts.rs`'s in full: in a mount namespace of its own, `/` and every
    /// mount beneath it read-only and private, but a writable clone over each
    /// path a rule of the box writes, then the last capability dropped and
    /// the sets read back, and each of stdin, stdout, and stderr that is a
    /// terminal opened again on them, or kept where it can't be. In the
    /// host's mounts it changes nothing.
    ///
    /// Nothing falls back once the namespace is entered: a step that fails
    /// refuses the run.
    ///
    /// # Errors
    ///
    /// Returns the step that failed ([`MountError`]), which names the path it
    /// was at.
    pub fn mount(mut self) -> Result<RunMounted, MountError> {
        let mounts = if let Some(namespace) = &self.mounts {
            alone().map_err(MountError::Alone)?;
            let planned = mounts::layout(
                &self.root,
                &self.left_out,
                self.rules
                    .rules()
                    .iter()
                    .map(super::rules::Rule::installed)
                    .map(|rule| (rule.path(), rule.source(), rule.rights())),
            );
            mounts::make(
                namespace,
                &planned,
                &self.root,
                self.project.as_fd(),
                &mut self.rules,
            )?;
            capabilities::drop_last_capability().map_err(MountError::Capabilities)?;
            // the ones inherited are on the host's mounts
            gro_sys::reopen_stdio_terminals();
            RunMounts::ReadOnly
        } else {
            RunMounts::Host
        };
        Ok(RunMounted {
            ends: self.ends,
            rules: self.rules,
            programs: self.programs,
            writes: self.writes,
            network: self.network,
            processes: self.processes,
            private: self.private,
            mounts,
        })
    }
}

/// That the process holds no file above stderr open for writing, but a
/// `phases` build's own, which writes the marks at exit (`phases::held`).
///
/// # Errors
///
/// Returns [`ConfineError::WritableHeld`] naming each, or
/// [`ConfineError::DescriptorsUnread`].
pub(super) fn no_writable_held() -> Result<(), ConfineError> {
    let unboxed = gro_sys::unboxed_descriptors().map_err(ConfineError::DescriptorsUnread)?;
    refuse_writable(unboxed.writable)
}

/// Refuses `files`, those above stderr open for writing, when there's any
/// but a `phases` build's own.
fn refuse_writable(mut files: Vec<gro_sys::WritableFile>) -> Result<(), ConfineError> {
    let phases_file = phases::held();
    files.retain(|file| Some(file.fd) != phases_file);
    if files.is_empty() {
        Ok(())
    } else {
        Err(ConfineError::WritableHeld { files })
    }
}

impl RunMounted {
    /// Confines the process to the run's box, from its one thread, as the
    /// [module doc](self) says. The box goes up once: this takes the rules'
    /// handles, which are closed once Landlock names them, but for a run
    /// that may start a program those its programs' boxes name, held past
    /// the run's box (`ProgramRules::hold`).
    ///
    /// # Errors
    ///
    /// Returns [`ConfineError::Threads`] when the process has another
    /// thread, or [`ConfineError::ThreadsUnread`] when its count can't be
    /// read, [`ConfineError::SocketHeld`], [`ConfineError::StdioSocket`],
    /// [`ConfineError::StdioDirectory`], [`ConfineError::HidingHeld`], or
    /// [`ConfineError::WritableHeld`] when it holds a descriptor the walls
    /// would miss, or
    /// [`ConfineError::DescriptorsUnread`] when its descriptors can't be
    /// read, before anything is installed; or an error naming the wall the
    /// kernel can't hold (checked before any is installed) or that failed to
    /// install, after which the process may hold part of the box and must
    /// run nothing it was to confine.
    pub fn confine(self) -> Result<RunConfined, ConfineError> {
        alone()?;
        let mut unboxed =
            gro_sys::unboxed_descriptors().map_err(ConfineError::DescriptorsUnread)?;
        let ends = self.ends.as_made();
        let ends = ends.map_err(ConfineError::DescriptorsUnread)?;
        unboxed.sockets.retain(|fd| !ends.contains(&Some(*fd)));
        if !unboxed.sockets.is_empty() {
            return Err(ConfineError::SocketHeld {
                fds: unboxed.sockets,
            });
        }
        refuse_stdio(unboxed.stdio)?;
        if !unboxed.hiding.is_empty() {
            return Err(ConfineError::HidingHeld {
                fds: unboxed.hiding,
            });
        }
        refuse_writable(unboxed.writable)?;
        let form = self.network.form();
        // the filter is assembled first, so one that can't be fails before
        // any wall goes up; a priced build can leave either wall out
        // (`prices`)
        let denylist = if prices::off(RunDefault::Filter) {
            None
        } else {
            Some(denylist(form)?)
        };
        let tcp = match form {
            NetForm::Namespace => TcpWall::Unhandled,
            NetForm::InetRefused => TcpWall::Refused,
        };
        if !prices::off(RunDefault::Landlock) {
            landlock::landlock(&self.rules, tcp)?;
        }
        // an unprivileged filter needs `no_new_privs`, which Landlock set,
        // and the filter's install sets it again (`seccompiler` does)
        if let Some(denylist) = &denylist {
            seccompiler::apply_filter(denylist).map_err(ConfineError::Seccomp)?;
        }
        let (rules, absent) = self.rules.into_installed();
        let (rules, programs) = ProgramRules::hold(rules, &self.programs, self.writes);
        let programs = programs.map(Box::new);
        Ok(RunConfined {
            ends: self.ends,
            rules,
            absent,
            network: self.network,
            processes: self.processes,
            mounts: self.mounts,
            private: self.private,
            programs,
        })
    }
}

/// The run's denylist for the network form `form`.
#[cfg(target_arch = "x86_64")]
fn denylist(form: NetForm) -> Result<seccompiler::BpfProgram, ConfineError> {
    super::seccomp::denylist::denylist_filter(form).map_err(ConfineError::Denylist)
}

/// The run's denylist, whose table is `x86_64`'s alone.
#[cfg(not(target_arch = "x86_64"))]
fn denylist(_form: NetForm) -> Result<seccompiler::BpfProgram, ConfineError> {
    Err(ConfineError::SeccompArch {
        arch: std::env::consts::ARCH,
    })
}

impl RunConfined {
    /// The run's end of its network helper's control pair, for a run that has
    /// one, once, and none after.
    pub const fn take_helper(&mut self) -> Option<HelperEnd> {
        self.ends.helper.take()
    }

    /// The terminal the run was started in, for a run with a process list of its
    /// own that was started in one, once, and none after.
    pub const fn take_terminal(&mut self) -> Option<TerminalEnd> {
        self.ends.terminal.take()
    }

    /// The run's private directory, if it has one.
    pub const fn private_dir(&self) -> Option<&RunPrivateDir> {
        self.private.as_ref()
    }

    /// The rules the box installed, in order.
    pub fn rules(&self) -> &[InstalledRule] {
        &self.rules
    }

    /// The paths of the optional rules that had nothing to name.
    pub fn absent(&self) -> &[PathBuf] {
        &self.absent
    }

    /// The network the box holds the process in.
    pub const fn network(&self) -> &RunNetwork {
        &self.network
    }

    /// Whose processes the process sees.
    pub const fn processes(&self) -> RunProcesses {
        self.processes
    }

    /// Whose mounts the process is in: the run's own, read-only but where
    /// it writes, or the host's.
    pub const fn mounts(&self) -> RunMounts {
        self.mounts
    }

    /// The rules its programs' boxes are built from, taken: for a run that
    /// may start a program, once, and none after, or for one that starts
    /// none.
    pub fn take_program_rules(&mut self) -> Option<ProgramRules> {
        self.programs.take().map(|programs| *programs)
    }
}
