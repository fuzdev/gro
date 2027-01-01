//! A run started in the run's kernel box: the steps its process takes on
//! the main thread, its only one, from the run its front end hands over
//! ([`RunStart`], which a command of Gro's pre-pass plans and `gro run`
//! builds from its flags and its entry, resolved) to the box going
//! up, then its run on a thread of its own ([`run_boxed`]).
//!
//! The order, written once here; each step that changes the process takes
//! the token the one before it made (`gro_runtime::confine::run`):
//!
//! 1. A build with no snapshot can't hold the box: started from source,
//!    the runtime reads `deno_web`'s JS and makes Gro's library from the
//!    build tree, which no rule of the box admits. A command of Gro's is
//!    refused; `gro run` is refused unless `GRO_FALLBACK=all`, which runs
//!    it in no box after a note saying so, or a test takes its own way in
//!    (`GRO_TEST_UNBOXED`, which only such a build reads).
//! 2. `-A` is refused, naming the project's Node gro, the unconfined
//!    spelling: no box holds it. `gro run -A` never gets here: it runs
//!    unconfined, in no box.
//! 3. The probes that change nothing: the kernel's Landlock held to the
//!    box's floor (`probe_floor`), where a kernel below it is a fallback
//!    the host decides, refused unless `GRO_FALLBACK=all`: under it a command
//!    of Gro's execs the project's Node gro here ([`floor_fallback`]), as the
//!    pre-pass's fallbacks exec it, with the process as it started, and
//!    `gro run` runs in no box after a note saying so; then stdin,
//!    stdout, and stderr held to what the box allows (`check_stdio`); then
//!    for a command of Gro's, a project root that is or holds the home
//!    directory refused ([`command_home_root`]), as `gro run`'s front end
//!    refuses its own before this order starts. Then
//!    each package the project's policy file accepts found
//!    ([`policy_packages`]), the file read before this order starts, by a
//!    command's pre-pass or `gro run`'s front end, in either form of a run
//!    that goes on on gro.
//! 4. The inherited descriptors closed: the first change, after which
//!    nothing execs in place of the run. Then, for a run granted hosts, its
//!    network helper started ([`start_net_helper`]), a process that must stand
//!    outside every step below: in the host's network, and under none of the
//!    run's walls.
//! 5. A phases build's file opened, which the close would have taken.
//! 6. The run's network, mounts, and process list: for a run that may start
//!    a program, or whose grant flags or project root reach `/proc`, its own user,
//!    pid, network, and mount namespace, from which on the run is a new process
//!    and the one that got here waits outside for it to end
//!    (`gro_sys::process_list`); without the pid namespace where the kernel
//!    refuses that, or the host's with every internet socket refused where
//!    it refuses them all; for any other, its own user and mount namespace
//!    where the kernel makes them, in the host's network with every internet
//!    socket refused. Then the process hardened, keeping of its capabilities
//!    only the one step 13's mounts take.
//! 7. The OS's temporary directory opened by its real path.
//! 8. What the run and its box both hold, resolved once: the directories
//!    the grant flags list (`granted_dirs`), each resolved against the
//!    working directory, of which, for a command of Gro's, one inside the
//!    project that leads out of it through a symlink, or through one into an
//!    entry the box leaves out that it doesn't name, is refused, and for
//!    `gro run` noted; those `--allow-run-write=` lists the box's alone; and
//!    the programs the run grants, pinned ([`RunPins::pin`]) beneath
//!    the project's root, with the program-needs rows that apply to them,
//!    some by the file a pin found (`run_needs`); then
//!    `gro run`'s entry prepared
//!    (`FileEntry::prepare`): for an entry with no project's `package.json`
//!    at or above it, its import graph read, on a thread with tsv's stack
//!    reserved, joined before the next step, which its loader serves, so
//!    the box holds no rule on that directory. The thread reads the entry's
//!    files as text and runs none of its code. It holds the capability kept
//!    for the mounts, which gives an exploit of its parser nothing the
//!    process couldn't take before the box by entering a user namespace of
//!    its own, and it's gone, joined, before the mounts are made.
//! 9. The box's plan, from its inputs ([`box_inputs`]) and the disk's facts
//!    read once; what it refuses refuses the run. Then this machine's
//!    trust ([`trusted_by_machine`]) of each directory outside the
//!    project the box would read whole, where a symlinked `node_modules`
//!    leads or a package linked from outside: one holding the home
//!    directory refuses the run; then, where the plan has a rule that
//!    writes or such a directory, a rule that writes holding the
//!    trust store or lying in it, or the store lying in a root the
//!    box reads; then one this machine doesn't trust for the project,
//!    the store read only where there's one. Then the plan's note prints. A
//!    `node_modules` the plan follows to another checkout's gets a read
//!    root of the realm's there too ([`read_through_link`]), so the realm
//!    reads through it what the box reads.
//! 10. What the box names made: the run's private directory, where it has
//!     one, refused when the OS's temporary directory lies in a project,
//!     since it would be an entry the box lets the run write and later
//!     commands read (a `gro run` entry with no project's `package.json`
//!     at or above it has no project, so none is refused there), and, for a
//!     run that starts a program, when a rule of the plan a program's box
//!     would take holds it, since every program would read the others'
//!     temporary directories through it; before any is made, a directory a
//!     grant flag lists that reaches `/proc` refused where the run has no
//!     process list of its own, as is a host granted beside a program where the
//!     machine refused it one; the private directories of runs gone swept
//!     from the temporary directory first, but where it lies in a project,
//!     which no sweep reaches; then its tool directories.
//! 11. The run's environment, set in the process so the run, its tools,
//!     and the libraries that read the process's own see one: the
//!     temporary variables and `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and
//!     `XDG_STATE_HOME` pointed into the private directory (`REDIRECTED`,
//!     which each program's launch points into its own directory there)
//!     and the vendored `deno_core`'s diagnostic variables removed
//!     ([`REMOVED`]); then `SIGCHLD` at its default, process-wide.
//! 12. The run's options read from the process, after the environment is
//!     set.
//! 13. The box's rules opened from its plan, then the run's mounts made,
//!     every file no rule writes read-only to it, and the last capability
//!     dropped, then the box installed; then, for a run granted hosts, its
//!     helper waited for ([`await_net_helper`]), which refuses the run if it
//!     didn't start; where the kernel refused the
//!     namespaces of a run that may start a program, or its process list alone, a
//!     note says what the box doesn't hold ([`lost_walls_note`]), and one that
//!     starts none says nothing; for a run
//!     that may start a program, the line the signal handler its first
//!     launch installs prints ([`interrupted_note`]), handed to it before
//!     anything runs, after a newline where stderr is a terminal, so it
//!     never follows the echoed `^C`, and there after a reset of the
//!     terminal's styles, whether or not the console sent any.
//! 14. The run's own thread, sized, started once the box is up, so every
//!     thread V8 and tokio start inherits it, which runs the entry of the
//!     run's front end ([`FrontEnd`]) on a
//!     [`RunEngine`](gro_runtime::engine::RunEngine), the engine only a box
//!     makes: a command of Gro's generated entry names where the plan gives
//!     Vitest its module cache
//!     (`BoxPlan::vitest_module_cache`), and `gro run`'s file, resolved
//!     and prepared before the box. `gro check` first diffs the project's
//!     policy file on that thread, before the engine starts, and may end
//!     there ([`policy_step`]).
//!
//! A bare `gro` and `gro -v`, whose answers gro prints natively, run no
//! JS and take none of these steps but step 3's floor probe and its finding
//! of the policy file's packages ([`answer_natively`]).
//!
//! A priced build (`gro_runtime::prices`) can leave out step 6's namespaces,
//! step 10's sweep, and step 13's mounts, Landlock, or denylist, each to be
//! timed against the build with every step taken; without the `prices`
//! feature, as the binary that ships is built, nothing reads the switches and
//! every step is taken.
//!
//! What the box says once the run is going, each text built from the rules
//! it installed: a write through the fs host module that the kernel
//! refuses, for a path whose real destination no write rule holds, gains a
//! cause naming where the box lets the run write and what stays read-only
//! ([`denied_write_cause`]), since the run's grants allowed it; and a run
//! that fails after a tool it started ended other than by exiting 0, by no
//! signal of the run's, ends with a note naming the box's walls
//! ([`walls_note`]), since the tool's own error may be a wall it met; and
//! an interrupted run prints one line in its place, saying a tool that
//! looked stuck may have been waiting on a wall ([`interrupted_note`]):
//! one a `SIGINT`, `SIGTERM`, or `SIGHUP` ends while a tool it started is
//! alive, before it dies by the signal, and one that failed after a tool
//! was interrupted, ended by one of those or exiting with its code, as a
//! watch mode reading the terminal raw does when it takes Ctrl-C itself,
//! and no other tool failed, whose walls note it prints instead.
//!
//! Exit codes ([`BoxStartError::exit_code`]): `2` for what the caller
//! changes, `-A`, a run in no box without `GRO_FALLBACK=all`, a socket
//! or a directory on stdio, a command's project root that is or holds the
//! home directory (`CliError::RootHoldsHome`), a directory a grant flag
//! lists inside the project that leads out of it through a symlink, or
//! through one into a dot-entry or `node_modules` it doesn't name
//! (`CliError::LeavesProject`, `CliError::LinksIntoEntry`), one that reaches
//! `/proc` where the machine refuses the run a process list, what the plan
//! refuses, a directory outside the project this machine doesn't trust for
//! it, or can't
//! (`BoxStartError::Trust`, but a store or a handle that can't be
//! read, which is `1`), a rule that would let the run write the trust
//! store, or the store in a root the box reads, a temporary
//! directory in the project or held by a rule a program's box would take,
//! every path planted where the box opens a rule or makes a tool
//! directory, and a policy file that's refused (`CliError::Policy`); `1` for
//! a command of Gro's on a build with no snapshot and a step that failed. A
//! fallback exits with the Node gro's code, and a run in no box with its own.
//!
//! Kinds: the box is a boundary, the kernel's, against the project's code
//! and tests, the tools and their children, and an exploit of the engine;
//! the machine's trust is a boundary too, a native check before it,
//! against a repo's committed links and each linked package's own
//! (`gro_runtime::confine::trust` names what defeats it);
//! its asset is what its rules leave out (the home directory, `.git`,
//! `node_modules`, the dot-entries, the root's entry set, the network
//! beyond the run's loopback), and what defeats it is its module docs'
//! (`gro_runtime::confine::run`, `gro_runtime::confine::plan`). The order's
//! tokens and the engine's, and the box's plan taking only the
//! [`NamedGrant`] the probes found ([`ProbedRun`]), so `-A` reaches no plan,
//! are guardrails against gro's own bug, held by the compiler. The floor's
//! fallback is the host deciding to run the Node Gro, which confines
//! nothing, or `gro run` in no box, which only the
//! runtime's native checks hold: its note is a review signal, and
//! its refusal without `GRO_FALLBACK=all` a boundary, a native check before
//! anything runs. Every note and refusal here is a review signal the run's
//! code could print as well.
//!
//! The box's prose, its walls note, denied-write cause, and interrupted
//! note, is [`walls`]'s.

mod walls;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::os::fd::AsFd as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gro_runtime::confine::ConfineError;
use gro_runtime::confine::mounts::MountError;
use gro_runtime::confine::needs::RunNeeds;
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GRO_CODE, GrantedFlagDir, PlanRefusal, RuleSource,
    RunWriteDir, RunWriteGrant, Skip,
};
use gro_runtime::confine::program::{REDIRECTED, Redirect};
use gro_runtime::confine::rules::RuleError;
use gro_runtime::confine::run::{
    LandlockFloor, RunClosed, RunConfined, RunNetwork, RunPrivateDir, RunProcesses, RunStepError,
    check_stdio, probe_floor,
};
use gro_runtime::confine::tool_dirs::ToolDirError;
use gro_runtime::confine::trust::{
    StoreHeld, TrustRefusal, check_trusted, holding_home, outside_roots, store_held,
    store_may_be_held,
};
use gro_runtime::engine::{EngineOptions, init_run_engine};
use gro_runtime::error_chain::with_causes;
use gro_runtime::file_id::FileId;
use gro_runtime::net_helper::{self, HelperStartError, ReadyHelper};
use gro_runtime::phases::{self, Phase};
use gro_runtime::policy::{AcceptedPackage, POLICY_FILE, Policy, PolicyError, accepted_packages};
use gro_runtime::prices::{self, RunDefault};
use gro_runtime::resolver::{Conditions, DiskTree, ParsedPackages};
use gro_runtime::trust_store::{real_store_dir, store_dir};
use gro_runtime::verb::closure::CHECK_COMMAND;
use gro_runtime::{
    Authority, BINARY_NAME, FileEntry, FsGrant, GeneratedEntry, GrantedDir, PastBox, PreparedEntry,
    RunPins, STYLE_RESET,
};
use gro_sys::namespace::Refusal;
use gro_sys::private_dir::PrivateDirError;
use gro_sys::process_list::Terminal;
use thiserror::Error;

use crate::cli::{ALLOW_NET, FlagDirs, NamedGrant, POLICY, RUN, RunGrant};
use crate::error::{CliError, HomeRootBy, Unboxed};
use crate::policy::check_policy;
use crate::print::{escape_controls, stderr_line, stdout_line};
use crate::run::{
    DirCheck, Ending, Environment, Granted, NODE_ENV, ProcessEnvironment, authority,
    dirs_reach_proc, entry_dir_flag, finish, granted_dirs, grants_programs, reaches_proc,
    real_temp_dir, root_holds_home, run_needs, run_unboxed, runtime_options, start_spec, temp_dir,
};
use crate::snapshot::STARTUP_SNAPSHOT;
use crate::thread::{Joined, on_sized_thread};
use crate::trust::texts::{store_held_message, store_in_root_message, trust_message};
use crate::verb::entry::main_entry;
use crate::verb::fallback::{FallbackPolicy, FallbackReason, KernelLandlock, exec_node_gro};
use crate::verb::prepass::{
    CommandStart, INSTALL_GRO, NodeGro, PolicyStep, binary_command_with, command_line, command_of,
    floor_fallback, unconfined_spelling,
};
use crate::{EXIT_FAILURE, EXIT_PANIC, EXIT_USAGE};
use walls::{denied_write_cause, interrupted_note, wall_rules, walls_note};

/// A run to start in the run's kernel box ([`run_boxed`]), as its front end
/// hands it over: what every start in the box reads, and `front`, what only
/// its front end hands over. A command of Gro's pre-pass plans a
/// `RunStart<CommandStart>` (`crate::verb::prepass::plan`), handed over as
/// [`FrontEnd::Command`]; `gro run` builds one from its flags and its
/// entry, resolved, as [`FrontEnd::File`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStart<F = FrontEnd> {
    /// The args the run's args host module hands its code: a command of
    /// Gro's command line without its grant flags, the command word first,
    /// which a message names the command by, or `gro run`'s script's
    /// arguments.
    pub cli_args: Vec<String>,
    /// The project's root, a real path: the entry's root, and the box's.
    pub root: PathBuf,
    /// The working directory, a real path: what the grant flags' relative
    /// paths and a relative temporary directory resolve against, and what
    /// the run's cwd host module returns; for a command of Gro's, the root,
    /// which the grant flags' directories are held inside (`granted_dirs`).
    pub cwd: PathBuf,
    /// What the run grants by the flags' shape, `-A` unconfined: for a
    /// command of Gro's, its closure's variables and programs joined to the
    /// flags' names.
    pub grant: RunGrant,
    /// The directories it reads, writes, and finds programs beneath, each
    /// relative to `cwd`: a command of Gro's joins its closure's, relative
    /// to the root, which is its working directory, to the flags'.
    pub dirs: FlagDirs,
    /// The directories the grant flags list, apart from what the run
    /// grants on its own: what widens the run's box past its plan's own
    /// rules.
    pub flag_dirs: FlagDirs,
    /// Each program `--allow-run-write=` names, as written, and the name
    /// the run grants it as.
    pub run_writes: BTreeMap<String, String>,
    /// The programs the run may start, each by its plain name, as
    /// `--allow-run-write=` takes it.
    pub may_start: BTreeSet<String>,
    /// Which fallbacks `GRO_FALLBACK` takes, for one the host decides once
    /// the run's box is probed ([`floor_fallback`]).
    pub policy: FallbackPolicy,
    /// The project's policy file, read once before the run started, none
    /// listed for an entry in no project or a run under `-A`.
    pub policy_file: Policy,
    /// Whether the run's packages match the `development` condition:
    /// unless `NODE_ENV` is `production`, read once as the run starts, for
    /// a command of Gro's and `gro run` alike, as the Node gro matches it.
    pub development: bool,
    /// What only its front end hands over: [`FrontEnd`] once handed over,
    /// a [`CommandStart`] as a command's pre-pass plans it.
    pub front: F,
}

impl From<RunStart<CommandStart>> for RunStart {
    /// A command's plan, handed over.
    fn from(run: RunStart<CommandStart>) -> Self {
        Self {
            cli_args: run.cli_args,
            root: run.root,
            cwd: run.cwd,
            grant: run.grant,
            dirs: run.dirs,
            flag_dirs: run.flag_dirs,
            run_writes: run.run_writes,
            may_start: run.may_start,
            policy: run.policy,
            policy_file: run.policy_file,
            development: run.development,
            front: FrontEnd::Command(Box::new(run.front)),
        }
    }
}

/// The front end a run started in the box comes from, with what only it
/// hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontEnd {
    /// A command of Gro's, which runs the entry it generates
    /// ([`main_entry`]) once the box's plan says where Vitest's module
    /// cache is.
    Command(Box<CommandStart>),
    /// `gro run`'s file, resolved before the box, with the roots its
    /// graph starts with.
    File(Box<FileEntry>),
}

/// What runs in `gro run`'s realm, as a message names it.
const RUN_CODE: &str = "the run's own code";

impl RunStart {
    /// Whether its root is the entry's own directory, with no project's
    /// `package.json` at or above it: no project, whose tree a later
    /// command would read.
    const fn is_unbounded(&self) -> bool {
        matches!(&self.front, FrontEnd::File(entry) if entry.is_unbounded())
    }

    /// The command as a message names it: `gro run`, or a command of
    /// Gro's command line ([`command_line`]).
    fn named(&self) -> String {
        match self.front {
            FrontEnd::Command(_) => command_line(command_of(&self.cli_args).as_deref()),
            FrontEnd::File(_) => format!("{BINARY_NAME} {RUN}"),
        }
    }

    /// What runs in the run's realm, as a message names it.
    const fn realm(&self) -> &'static str {
        match self.front {
            FrontEnd::Command(_) => GRO_CODE,
            FrontEnd::File(_) => RUN_CODE,
        }
    }

    /// The program-needs rows that apply to it, granting `grant`, its
    /// programs pinned as `pins` ([`run_needs`]).
    fn needs(&self, grant: &NamedGrant, pins: &RunPins) -> RunNeeds {
        let tools_start = match &self.front {
            FrontEnd::Command(_) => grant.grants_programs(&self.dirs),
            FrontEnd::File(_) => false,
        };
        run_needs(grant, pins, tools_start)
    }
}

/// The vendored `deno_core`'s diagnostic variables, removed from the run's
/// environment: a phases file, a lazy-load log, and an import graph file
/// it appends every module's imports to.
const REMOVED: [&str; 3] = [
    "DENO_STARTUP_PHASES",
    "DENO_LOG_LAZY_LOAD",
    "DENO_SNAPSHOT_IMPORT_GRAPH",
];

/// Why a run couldn't start in its box, a command of Gro's or `gro run`'s.
#[derive(Debug, Error)]
pub enum BoxStartError {
    /// The binary was built with no snapshot.
    #[error(
        "{} runs in a kernel box, which starts only from a startup snapshot embedded in the \
         binary, and this build has none: started from source, the runtime reads its JS from \
         the build tree, outside the box. Build {BINARY_NAME} with its snapshot: cargo xtask build",
        command_line(.command.as_deref())
    )]
    NoSnapshot {
        /// The command word, none for the listing.
        command: Option<String>,
    },
    /// `-A` after the command word.
    #[error(
        "-A would run a command of Gro's unconfined, and {BINARY_NAME} runs each in a kernel box: \
         {}",
        unconfined_spelling(*.node_gro, .cli_args)
    )]
    Unconfined {
        /// The command line, its grant flags split off.
        cli_args: Vec<String>,
        /// The project's Node gro.
        node_gro: NodeGro,
    },
    /// A step of the box refused, or failed, before it went up.
    #[error("{}", escape_controls(&with_causes(.0)))]
    Confine(ConfineError),
    /// A step before the box failed.
    #[error("{}", with_causes(.0))]
    Step(RunStepError),
    /// The run's network helper didn't start.
    #[error("{}", escape_controls(&.0.to_string()))]
    NetHelper(HelperStartError),
    /// A grant flag reaches `/proc`, which shows a run its own processes alone, and the
    /// run has no process list of its own to show.
    #[error("{}", proc_grant_message(grant, *cause, unconfined))]
    ProcGrant {
        /// The grant, its flag and directory as listed.
        grant: String,
        /// Why the machine refused the run a list; none where the directory
        /// didn't reach `/proc` until the run had started without one.
        cause: Option<Refusal>,
        /// How to run it with no box, which reads the machine's `/proc`.
        unconfined: String,
    },
    /// The run is granted hosts and reads the whole of `/proc`, by a program it may
    /// start or in a project whose root is `/`, and the machine refused it a process
    /// list of its own.
    #[error(
        "{ALLOW_NET} {beside} needs a process list of the run's own, and this machine refuses \
         one ({cause}): {readers} could read the command line of every process you can see, for \
         the run to send. {ways}"
    )]
    NetWithNoList {
        /// What has it read `/proc`, as the message names it beside the flag.
        beside: String,
        /// Who reads `/proc`, as the message names them.
        readers: &'static str,
        /// Why the machine refused the run a list.
        cause: Refusal,
        /// What to do instead.
        ways: String,
    },
    /// The OS's temporary directory couldn't be opened for the run's
    /// private directory.
    #[error(
        "the kernel box makes the run's private directory in the OS's temporary directory, and \
         {} can't be opened: {source}",
        escape_controls(&.path.to_string_lossy())
    )]
    TempDir {
        /// Its real path, as the run resolved it.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The OS's temporary directory lies in the project, where the run's
    /// private directory would be an entry its tools write that the box
    /// otherwise keeps read-only, left behind for later commands to read.
    #[error(
        "the kernel box makes the run's private directory in the OS's temporary directory, and \
         {} is inside the project, where the run could write what later commands read: {}",
        escape_controls(&.path.to_string_lossy()),
        .variable.map_or_else(
            || "it's the default, so set TMPDIR outside the project".to_owned(),
            |variable| format!("point {variable} outside the project")
        )
    )]
    TempInProject {
        /// Its real path, as the run resolved it.
        path: PathBuf,
        /// The variable that named it, `TMPDIR`, `TMP`, or `TEMP`, or none
        /// for the default.
        variable: Option<&'static str>,
    },
    /// A rule of the box's plan that a program's box would take is on the
    /// OS's temporary directory or a directory holding it, where a run that
    /// starts a program makes its private directory: Landlock grants beneath
    /// a rule whatever its directory holds, so every program would read all
    /// of the private directory, its siblings' temporary directories among
    /// them.
    #[error("{}", temp_held_message(path, rule, holder, *variable))]
    TempHeldByRule {
        /// The temporary directory's real path, as the run resolved it.
        path: PathBuf,
        /// The rule's absolute path.
        rule: PathBuf,
        /// What put the rule there.
        holder: RuleHolder,
        /// The variable that named the temporary directory, `TMPDIR`,
        /// `TMP`, or `TEMP`, or none for the default.
        variable: Option<&'static str>,
    },
    /// A directory outside the project the box would read whole isn't
    /// trusted on this machine for the project, or can't be
    /// (`gro_runtime::confine::trust`).
    #[error("{}", trust_message(refusal, root))]
    Trust {
        /// The refusal.
        refusal: TrustRefusal,
        /// The project's root.
        root: PathBuf,
    },
    /// A rule of the box's plan that writes holds this machine's trust
    /// store's directory or lies in it.
    #[error("{}", store_held_message(store, rule, holder, *holds))]
    StoreHeldByRule {
        /// The store's directory, its real path.
        store: PathBuf,
        /// The rule's absolute path.
        rule: PathBuf,
        /// What put the rule there.
        holder: RuleHolder,
        /// Whether the rule holds the store's directory, rather than lying
        /// in it.
        holds: bool,
    },
    /// This machine's trust store's directory lies in a directory the
    /// box reads: the project, or a root of its link closure.
    #[error("{}", store_in_root_message(store, root))]
    StoreInRoot {
        /// The store's directory, its real path.
        store: PathBuf,
        /// The root it lies in.
        root: PathBuf,
    },
    /// Where a symlinked `node_modules` leads couldn't be looked at, for the
    /// realm's read root there.
    #[error(
        "the kernel box follows the project's node_modules to {}, and it can't be looked at: \
         {source}",
        escape_controls(&.path.to_string_lossy())
    )]
    LinkedNodeModules {
        /// Where it leads.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The disk's facts the box's plan reads couldn't be read.
    #[error(
        "the kernel box reads the project at {} to plan its rules, and it can't be read: {source}",
        escape_controls(&.root.to_string_lossy())
    )]
    Facts {
        /// The project's root.
        root: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The box's plan refuses the run.
    #[error("{}", escape_controls(&refusal.message(Some(named), realm)))]
    Plan {
        /// The refusal.
        refusal: PlanRefusal,
        /// The command as a message names it ([`RunStart::named`]), which a
        /// refusal naming the command that writes the project names.
        named: String,
        /// What runs in the run's realm, as a message names it.
        realm: &'static str,
    },
    /// The run's private directory couldn't be made.
    #[error("the kernel box's private directory: {}", escape_controls(&with_causes(.0)))]
    PrivateDir(PrivateDirError),
    /// A tool directory couldn't be made.
    #[error("{}", escape_controls(&with_causes(.0)))]
    ToolDir(ToolDirError),
    /// The run's environment couldn't be set.
    #[error("failed to set the run's environment ({name}): {source}")]
    Environment {
        /// The variable.
        name: &'static str,
        /// Why.
        source: std::io::Error,
    },
    /// `SIGCHLD` couldn't be set to its default.
    #[error("failed to set SIGCHLD to its default for the run's children: {0}")]
    ChildSignal(std::io::Error),
    /// A rule of the box couldn't be opened.
    #[error("{}", escape_controls(&with_causes(.0)))]
    Rule(RuleError),
    /// The run's mounts couldn't be made, or the capability that makes them
    /// dropped.
    #[error("{}", escape_controls(&with_causes(.0)))]
    Mount(MountError),
    /// The run's box held no rules for its programs' boxes, though the run
    /// may start a program: Gro's own bug, refused rather than starting a
    /// program in no box of its own.
    #[error(
        "the kernel box holds no rules for the boxes of the programs {BINARY_NAME} may start, \
         which is a bug of Gro's: no program starts outside a box of its own"
    )]
    ProgramRules,
    /// The run's thread couldn't start.
    #[error("failed to start the {BINARY_NAME} thread the run's engine runs on: {0}")]
    Thread(std::io::Error),
    /// The thread that reads an entry in no project's import graph before
    /// the box couldn't start.
    #[error("failed to start the {BINARY_NAME} thread that reads the entry's import graph: {0}")]
    GraphThread(std::io::Error),
}

impl BoxStartError {
    /// The exit code: [`EXIT_USAGE`] for what the caller changes, a socket
    /// or a directory on stdio, `-A`, what the plan refuses, a temporary
    /// directory in the project, a grant that needs a process list the machine
    /// refuses, and every path planted where the box opens a
    /// rule or makes a tool directory (a symlink, something other than a
    /// directory, a path leaving its anchor or that isn't the one opened), whatever
    /// holds it, the project, the command line, or the system's own paths
    /// changing under the run; else [`EXIT_FAILURE`], a step that failed.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Unconfined { .. }
            | Self::Confine(
                ConfineError::StdioSocket { .. } | ConfineError::StdioDirectory { .. },
            )
            | Self::Plan { .. }
            | Self::StoreHeldByRule { .. }
            | Self::StoreInRoot { .. }
            | Self::TempInProject { .. }
            | Self::TempHeldByRule { .. }
            | Self::ProcGrant { .. }
            | Self::NetWithNoList { .. }
            | Self::ToolDir(ToolDirError::NotADirectory { .. } | ToolDirError::Symlink { .. })
            | Self::Rule(
                RuleError::Symlink { .. } | RuleError::Escapes { .. } | RuleError::NotReal { .. },
            ) => EXIT_USAGE,
            Self::Trust { refusal, .. } if refusal.is_refusal() => EXIT_USAGE,
            Self::NoSnapshot { .. }
            | Self::Trust { .. }
            | Self::Confine(_)
            | Self::Step(_)
            | Self::NetHelper(_)
            | Self::TempDir { .. }
            | Self::Facts { .. }
            | Self::LinkedNodeModules { .. }
            | Self::PrivateDir(_)
            | Self::ToolDir(ToolDirError::Make { .. })
            | Self::Environment { .. }
            | Self::ChildSignal(_)
            | Self::Rule(_)
            | Self::Mount(_)
            | Self::ProgramRules
            | Self::Thread(_)
            | Self::GraphThread(_) => EXIT_FAILURE,
        }
    }
}

/// What put a rule in the run's box that holds a directory the run is refused
/// for: the OS's temporary directory, or this machine's trust store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleHolder {
    /// A grant flag that lists directories.
    Flag(DirFlag),
    /// `--allow-run-write=`, for the program named so, as written.
    RunWrite {
        /// The program, as written.
        program: String,
    },
    /// A rule of the box's own.
    Rule,
}

impl RuleHolder {
    /// What put the rule on `rule`, an absolute path, from `source`, in
    /// `plan`'s box: for `--allow-run-write=`, the program as the flag
    /// naming that directory spelled it, since two flags may name one
    /// program two ways.
    fn of(source: RuleSource, rule: &Path, plan: &BoxPlan) -> Self {
        match source {
            RuleSource::Flag(flag) => Self::Flag(flag),
            RuleSource::RunWrite(index) => plan
                .run_write(index)
                .and_then(|grant| {
                    grant
                        .dirs
                        .iter()
                        .find(|dir| dir.real == rule)
                        .or_else(|| grant.dirs.first())
                })
                .map_or(Self::Rule, |dir| Self::RunWrite {
                    program: dir.named.clone(),
                }),
            _ => Self::Rule,
        }
    }
}

/// [`BoxStartError::TempHeldByRule`]'s message: the temporary directory
/// `temp`, named by `variable` (none for the default), held by the rule on
/// `rule` that `holder` put there, and the fix, narrowing a flag's rule or
/// moving the temporary directory.
fn temp_held_message(
    temp: &Path,
    rule: &Path,
    holder: &RuleHolder,
    variable: Option<&'static str>,
) -> String {
    let temp = escape_controls(&temp.to_string_lossy()).to_string();
    let rule = escape_controls(&rule.to_string_lossy()).to_string();
    let elsewhere = variable.map_or_else(
        || "it's the default, so set TMPDIR elsewhere".to_owned(),
        |variable| format!("point {variable} elsewhere"),
    );
    let start = format!(
        "the kernel box makes the run's private directory in the OS's temporary directory, {temp}"
    );
    match holder {
        RuleHolder::Flag(flag) => format!(
            "{start}, and {flag}={rule} holds it, so every program the run starts could read the \
             others' temporary directories there: narrow {flag} to a directory that doesn't hold \
             {temp}, or {elsewhere}"
        ),
        RuleHolder::RunWrite { program } => {
            let program = escape_controls(program);
            format!(
                "{start}, and --allow-run-write={program}:{rule} holds it, so {program} could read \
                 every other program's temporary directory there: narrow {program}'s directories \
                 to ones that don't hold {temp}, or {elsewhere}"
            )
        }
        RuleHolder::Rule => format!(
            "{start}, and the box's rule on {rule}, which every program the run starts reads, \
             holds it, so each could read the others' temporary directories there: {elsewhere}"
        ),
    }
}

/// Runs `run` in the run's box, in the order the [module doc](self)
/// writes, a command of Gro's handed `parsed`, the `package.json` files its
/// plan parsed, returning the exit code; or where the box can't go up, for a
/// command of Gro's on a kernel below the box's floor, execs the project's
/// Node gro over its command line as written, and for `gro run` runs in no
/// box ([`unboxed`]).
pub fn run_boxed(run: &RunStart, parsed: ParsedPackages) -> u8 {
    let environment = ProcessEnvironment;
    let probed = match probed(run) {
        Ok(probed) => probed,
        Err(Probed::Refused(error)) => return CliError::from(error).report(),
        Err(Probed::Unboxed(why)) => return unboxed(run, why, &environment),
    };
    if let Some(error) = command_home_root(run, environment.var("HOME").as_deref()) {
        return error.report();
    }
    let packages = match policy_packages(&run.root, &run.policy_file, run.is_unbounded()) {
        Ok(packages) => packages,
        Err(error) => return CliError::from(error).report(),
    };
    phases::mark(Phase::Prepass);
    match boxed(run, &packages, probed, &environment) {
        Ok(boxed) => run_on_thread(run, boxed, parsed, packages),
        Err(Stopped::Failed(error)) => error.report(),
        // the panic has printed
        Err(Stopped::Panicked) => EXIT_PANIC,
    }
}

/// The refusal of a command of Gro's `run` whose project root, the working
/// directory, is or holds `home`, the home directory as `HOME` names it
/// ([`root_holds_home`]): its box reads the root whole, so a stray
/// `~/package.json` would hand the project's config, genfiles, tests, and
/// tools the whole home directory. Taken once the box is known to go up,
/// so a fallback to the Node gro, which no box holds, is never refused
/// for it; `gro run` refuses its own before the box (`run::run_file`).
///
/// Kind: a native check before anything runs (adversary: a stray or
/// planted `package.json` in the working directory; asset: the home
/// directory), against the box's rule on the root. Unsetting `HOME`
/// defeats it, the user's choice.
fn command_home_root(run: &RunStart, home: Option<&OsStr>) -> Option<CliError> {
    if let FrontEnd::File(_) = run.front {
        return None;
    }
    let holds = root_holds_home(&run.root, home)?;
    Some(CliError::RootHoldsHome {
        command: run.named(),
        root: run.root.clone(),
        holds,
        found: HomeRootBy::WorkingDir(run.root.join("package.json")),
    })
}

/// Where the box can't go up, `why`: a command of Gro's on a kernel below
/// the floor execs the project's Node gro over its command line as written
/// or is refused ([`floor_fallback`]), and on a build with no snapshot is
/// refused; `gro run` is refused unless `GRO_FALLBACK=all`, which runs it in
/// no box after a note saying so ([`unboxed_note`]), or, on a build with no
/// snapshot, a test asks for it (`GRO_TEST_UNBOXED`), with no note.
/// Returns the exit code.
fn unboxed(run: &RunStart, why: Unboxed, environment: &ProcessEnvironment) -> u8 {
    match (&run.front, why) {
        (FrontEnd::Command(_), Unboxed::NoSnapshot) => CliError::from(BoxStartError::NoSnapshot {
            command: command_of(&run.cli_args),
        })
        .report(),
        (FrontEnd::Command(command), Unboxed::Floor(kernel)) => {
            below_floor(run, command, kernel, environment)
        }
        #[cfg(not(feature = "snapshot"))]
        (FrontEnd::File(entry), Unboxed::NoSnapshot) if asked_by_a_test(environment) => {
            run_in_no_box(run, entry, None)
        }
        (FrontEnd::File(_), why) if run.policy == FallbackPolicy::Command => {
            CliError::StrictUnboxed(why).report()
        }
        (FrontEnd::File(entry), why) => {
            let note = unboxed_note(why, grants_programs(&run.grant, &run.dirs));
            run_in_no_box(run, entry, Some(note))
        }
    }
}

/// Runs `run`, `gro run`'s, its `entry` resolved, where its box can't go up:
/// the packages the project's policy file accepts found, `note` printed if
/// there's one, then the run in no box ([`run_unboxed`]), returning the exit
/// code.
fn run_in_no_box(run: &RunStart, entry: &FileEntry, note: Option<String>) -> u8 {
    let packages = match policy_packages(&run.root, &run.policy_file, entry.is_unbounded()) {
        Ok(packages) => packages,
        Err(error) => return CliError::from(error).report(),
    };
    if let Some(note) = note {
        stderr_line(note);
    }
    run_unboxed(run, entry.clone(), &packages)
}

/// The variable a test sets to `1` to run `gro run` in no box, with no note,
/// on a build with no snapshot, which can't hold the box. Any other value is
/// as unset.
///
/// Kind: a test's way in, not a policy for a user. Only a build with no
/// snapshot reads it, so the binary that ships doesn't hold its name. It's
/// read from the process's environment, never the project's files, and
/// decides nothing else: not a command of Gro's, a kernel below the box's
/// floor, or what `GRO_FALLBACK` names.
#[cfg(not(feature = "snapshot"))]
const GRO_TEST_UNBOXED: &str = "GRO_TEST_UNBOXED";

/// Whether [`GRO_TEST_UNBOXED`] is `1` in `environment`.
#[cfg(not(feature = "snapshot"))]
fn asked_by_a_test(environment: &ProcessEnvironment) -> bool {
    environment
        .var(GRO_TEST_UNBOXED)
        .is_some_and(|value| value == "1")
}

/// `run`, a command of Gro's, `command`, on a kernel below the box's floor,
/// `kernel`: it execs the project's Node gro over the command line as
/// written ([`CommandStart::written`]), or is refused ([`floor_fallback`]),
/// returning the exit code of a refusal.
fn below_floor<F>(
    run: &RunStart<F>,
    command: &CommandStart,
    kernel: KernelLandlock,
    environment: &ProcessEnvironment,
) -> u8 {
    match floor_fallback(run, command, FallbackReason::KernelFloor(kernel)) {
        Ok(fallback) => exec_node_gro(
            &fallback,
            &command.written,
            environment.var("PATH").as_deref(),
            environment.var(NODE_ENV).as_deref(),
        )
        .report(),
        Err(error) => CliError::Verb(error).report(),
    }
}

/// Answers `run`, a command line of Gro's, natively, printing `text`
/// to stdout, with no JS and in no box, returning the exit code: of the
/// [module doc](self)'s steps it takes only step 3's floor probe, where a
/// kernel below the floor refuses it, or under `GRO_FALLBACK=all` sends it
/// to the Node gro, as it does every command ([`below_floor`]), and step
/// 3's finding of the policy file's packages, which refuses it as it
/// refuses every command. No snapshot is needed, the standard
/// streams aren't held to the box's rules, and no step that changes the
/// process is taken, since nothing runs that the box would hold: not the
/// project's config, nor the peers Gro's embedded code imports.
pub fn answer_natively(run: &RunStart<CommandStart>, text: &str) -> u8 {
    if let Err(error) = probe_floor() {
        return KernelLandlock::from_floor_error(&error).map_or_else(
            || CliError::from(BoxStartError::Confine(error)).report(),
            |kernel| below_floor(run, &run.front, kernel, &ProcessEnvironment),
        );
    }
    // a command's root holds its `package.json`, so it's never unbounded
    if let Err(error) = policy_packages(&run.root, &run.policy_file, false) {
        return CliError::from(error).report();
    }
    phases::mark(Phase::Prepass);
    stdout_line(text).map_or_else(|error| CliError::Stdout(error).report(), |()| 0)
}

/// The packages `policy_file`, the policy file of the project at `root`,
/// accepts ([`accepted_packages`]): none where there's no file, and none
/// for an entry in no project, `unbounded`, which reads none.
///
/// Found once, on the main thread, before the box and any JS, and only for a
/// run that goes on on gro: a fallback's Node gro reads no policy.
///
/// # Errors
///
/// Returns why an entry is refused.
fn policy_packages(
    root: &Path,
    policy_file: &Policy,
    unbounded: bool,
) -> Result<Vec<AcceptedPackage>, PolicyError> {
    if unbounded {
        return Ok(Vec::new());
    }
    accepted_packages(&DiskTree, root, policy_file)
}

/// The note `gro run` prints before it runs in no kernel box, `why`, and
/// for a run that `spawns`, that its programs run in no box either.
///
/// Kind: a review signal; the runtime's native checks are what hold.
pub fn unboxed_note(why: Unboxed, spawns: bool) -> String {
    let programs = if spawns {
        ", and the programs it starts run in no box of their own, writing wherever you can"
    } else {
        ""
    };
    match why {
        Unboxed::Floor(kernel) => format!(
            "note: {BINARY_NAME} {RUN} runs in no kernel box here, so only the runtime's own \
             checks hold its grants{programs}: {kernel}"
        ),
        Unboxed::NoSnapshot => format!(
            "note: {BINARY_NAME} {RUN} runs in no kernel box, since this build has no startup \
             snapshot (cargo xtask build makes one), so only the runtime's own checks hold its \
             grants{programs}"
        ),
    }
}

/// What the steps before the first change found wrong.
enum Probed {
    /// The run is refused.
    Refused(BoxStartError),
    /// The box can't go up here.
    Unboxed(Unboxed),
}

/// What steps 1 to 3 found for a run its box can hold.
struct ProbedRun<'a> {
    /// The kernel's Landlock, at or above the box's floor.
    floor: LandlockFloor,
    /// The run's grant, which names what it grants: the only grant the
    /// box's plan takes, so `-A` reaches no plan.
    grant: &'a NamedGrant,
}

/// Steps 1 to 3 of the [module doc](self): nothing in the process changes.
fn probed(run: &RunStart) -> Result<ProbedRun<'_>, Probed> {
    if STARTUP_SNAPSHOT.is_none() {
        return Err(Probed::Unboxed(Unboxed::NoSnapshot));
    }
    let grant = match &run.grant {
        RunGrant::Named(grant) => grant,
        RunGrant::All => {
            // `gro run -A` runs in no box, before its front end starts one
            let node_gro = match &run.front {
                FrontEnd::Command(command) => command.node_gro(),
                FrontEnd::File(_) => NodeGro::Absent,
            };
            return Err(Probed::Refused(BoxStartError::Unconfined {
                cli_args: run.cli_args.clone(),
                node_gro,
            }));
        }
    };
    let floor = probe_floor().map_err(|error| {
        let kernel = KernelLandlock::from_floor_error(&error);
        kernel.map_or_else(
            || Probed::Refused(BoxStartError::Confine(error)),
            |kernel| Probed::Unboxed(Unboxed::Floor(kernel)),
        )
    })?;
    check_stdio().map_err(|error| Probed::Refused(BoxStartError::Confine(error)))?;
    Ok(ProbedRun { floor, grant })
}

/// The run, boxed: what its thread takes.
struct Boxed<'a> {
    /// The box, up.
    confined: RunConfined,
    /// The run's options, read once the environment was set.
    options: gro_runtime::RuntimeOptions,
    /// The pins of the programs it grants, which the box grants too.
    pins: RunPins,
    /// What the box left the run: the rules its programs' boxes are built from,
    /// and its network helper.
    past: PastBox,
    /// The note it prints when it fails after a tool did ([`walls_note`]).
    walls: String,
    /// The line it prints in the walls note's place when a tool it started
    /// was interrupted ([`interrupted_note`]), for a run that may start one.
    interrupted: Option<String>,
    /// The entry it runs.
    entry: BoxedEntry<'a>,
}

/// The entry a run in its box runs.
enum BoxedEntry<'a> {
    /// The entry a command of Gro's generates ([`main_entry`]).
    Generated {
        /// What its pre-pass planned.
        command: &'a CommandStart,
        /// Where the box gives Vitest its module cache
        /// (`BoxPlan::vitest_module_cache`), which the entry names, none
        /// until the box's plan says.
        vitest_module_cache: Option<PathBuf>,
    },
    /// `gro run`'s file, resolved and prepared before the box.
    File(Box<PreparedEntry>),
}

/// What stopped the steps before the box.
enum Stopped {
    /// A step failed.
    Failed(Box<CliError>),
    /// The thread reading an entry in no project's import graph panicked,
    /// and the panic has printed.
    Panicked,
}

impl From<CliError> for Stopped {
    fn from(error: CliError) -> Self {
        Self::Failed(Box::new(error))
    }
}

impl From<BoxStartError> for Stopped {
    fn from(error: BoxStartError) -> Self {
        Self::Failed(Box::new(error.into()))
    }
}

/// Steps 4 to 13 of the [module doc](self), from what the probes found,
/// `probed`, its grant the only one the box's plan reads, with the packages
/// the project's policy file accepts.
///
/// # Errors
///
/// Returns the step's failure that stopped the run, a directory a grant
/// flag lists that isn't one ([`CliError::NoDir`]) among them, or that the
/// thread reading the entry's import graph panicked.
fn boxed<'a>(
    run: &'a RunStart,
    packages: &[AcceptedPackage],
    probed: ProbedRun<'_>,
    environment: &ProcessEnvironment,
) -> Result<Boxed<'a>, Stopped> {
    let ProbedRun { floor, grant } = probed;
    let closed = RunClosed::close_inherited(floor).map_err(BoxStartError::Step)?;
    let closed = start_net_helper(closed, grant).map_err(BoxStartError::NetHelper)?;
    phases::open();
    // a run that starts no program and reads no `/proc` has no use for a network or a
    // process list of its own. A project's root that holds `/proc` is read whole, as a
    // flag naming it is
    let networked = if grant.grants_programs(&run.dirs)
        || dirs_reach_proc(&run.dirs, &run.cwd)
        || !run.is_unbounded() && reaches_proc(&run.root)
    {
        closed.enter_network().map_err(BoxStartError::Step)?
    } else {
        closed.host_network().map_err(BoxStartError::Step)?
    };
    let processes = networked.processes();
    let hardened = networked.harden().map_err(BoxStartError::Step)?;
    phases::mark(Phase::Network);
    // read before the environment points it into the private directory
    let (temp_path, temp_variable) = temp_dir(environment);
    let temp_path = real_temp_dir(&run.cwd.join(temp_path));
    // a project's own tree, where no private directory goes and no sweep
    // reaches; an entry with no project has none
    let in_project = !run.is_unbounded() && lies_in(&temp_path, &run.root);
    let temp = gro_sys::beneath::open_root(&temp_path);
    let spec = start_spec(run, packages);
    let check = match run.front {
        FrontEnd::Command(_) => DirCheck::Project(&run.root),
        FrontEnd::File(_) => DirCheck::Noted,
    };
    let mut granted = granted_dirs(&run.dirs, &run.cwd, check)?;
    for note in &granted.notes {
        stderr_line(note);
    }
    // the closure's `.` and a write flag naming the root, by any spelling
    let realm_writes_root = granted
        .resolved
        .iter()
        .any(|dir| dir.flag == DirFlag::Write && dir.real == run.root);
    let path = environment
        .var("PATH")
        .map(|path| path.to_string_lossy().into_owned());
    let authority = authority(&spec, granted.dirs.clone());
    let pins = RunPins::pin(&authority, path.as_deref(), &run.root);
    // an entry in no project's import graph, read before the box, which
    // reads nothing of that directory; a command's is generated once the
    // box's plan says where Vitest's module cache is
    let mut entry = match &run.front {
        FrontEnd::Command(command) => BoxedEntry::Generated {
            command,
            vitest_module_cache: None,
        },
        FrontEnd::File(entry) => {
            BoxedEntry::File(Box::new(prepared(entry, &authority, spec.conditions)?))
        }
    };
    let needs = run.needs(grant, &pins);
    let spec = spec.with_needs(&needs);
    let inputs = box_inputs(
        run,
        grant,
        &needs,
        &granted.resolved,
        &granted.run_writes,
        &pins,
        environment,
    );
    let facts = BoxFacts::read(&inputs).map_err(|source| BoxStartError::Facts {
        root: run.root.clone(),
        source,
    })?;
    phases::mark(Phase::Facts);
    let plan = BoxPlan::for_run(&inputs, &facts).map_err(|refusal| BoxStartError::Plan {
        refusal,
        named: run.named(),
        realm: run.realm(),
    })?;
    trusted_by_machine(run, &plan, &facts, environment)?;
    phases::mark(Phase::Plan);
    if let BoxedEntry::Generated {
        vitest_module_cache,
        ..
    } = &mut entry
    {
        *vitest_module_cache = plan.vitest_module_cache();
    }
    if let Some(note) = plan.note(|flags| match &run.front {
        FrontEnd::Command(command) => {
            binary_command_with(&run.cli_args, &command.grant_flags, flags)
        }
        // `gro run`'s file starts no program a pasted flag would name
        FrontEnd::File(_) => None,
    }) {
        stderr_line(escape_controls(&note));
    }
    if let Some(linked) = plan.node_modules_link() {
        read_through_link(&mut granted.dirs.fs, &run.root, linked).map_err(|source| {
            BoxStartError::LinkedNodeModules {
                path: linked.to_owned(),
                source,
            }
        })?;
    }
    if plan.private_temp() {
        if in_project {
            return Err(BoxStartError::TempInProject {
                path: temp_path,
                variable: temp_variable,
            }
            .into());
        }
        if plan.spawns()
            && let Some((rule, from)) = plan.holding(&temp_path)
        {
            let holder = RuleHolder::of(from, &rule, &plan);
            return Err(BoxStartError::TempHeldByRule {
                path: temp_path,
                rule,
                holder,
                variable: temp_variable,
            }
            .into());
        }
    }
    // after a flag that holds the temporary directory, refused on every machine, and
    // before anything is made
    proc_is_the_run_s(run, &granted, processes)?;
    net_has_a_process_list(run, grant, processes)?;
    let private = if plan.private_temp() {
        let temp = temp.map_err(|source| BoxStartError::TempDir {
            path: temp_path.clone(),
            source,
        })?;
        // a priced build can leave the sweep out (`gro_runtime::prices`)
        if !prices::off(RunDefault::Sweep) {
            // availability alone: a sweep that fails leaves the leftovers
            let _ = gro_sys::private_dir::sweep_private_dirs(temp.as_fd());
        }
        phases::mark(Phase::Sweep);
        let private = hardened
            .make_private_dir(temp.as_fd(), &temp_path)
            .map_err(BoxStartError::PrivateDir)?;
        Some(private)
    } else {
        phases::mark(Phase::Sweep);
        None
    };
    hardened
        .make_tool_dirs(&plan)
        .map_err(BoxStartError::ToolDir)?;
    set_environment(private.as_ref())?;
    gro_sys::child::default_child_signal().map_err(BoxStartError::ChildSignal)?;
    let mut options = runtime_options(&spec, environment, granted.dirs, &run.cwd);
    let mounted = hardened
        .prepare(&plan, private)
        .map_err(BoxStartError::Rule)?
        .mount()
        .map_err(BoxStartError::Mount)?;
    phases::mark(Phase::Mounts);
    let mut confined = mounted.confine().map_err(BoxStartError::Confine)?;
    let helper = await_net_helper(&mut confined).map_err(BoxStartError::NetHelper)?;
    phases::mark(Phase::Confine);
    let terminal = confined.take_terminal().map(Terminal::from);
    let programs = confined.take_program_rules();
    if plan.spawns() && programs.is_none() {
        return Err(BoxStartError::ProgramRules.into());
    }
    options.denied_write_cause = Some(denied_write_cause(
        run,
        &wall_rules(&confined),
        realm_writes_root,
        plan.skipped()
            .iter()
            .any(|skipped| skipped.why == Skip::Policy),
    ));
    if plan.spawns()
        && let Some(note) = lost_walls_note(run, confined.network(), confined.processes())
    {
        stderr_line(note);
    }
    let walls = walls_note(
        run,
        &wall_rules(&confined),
        &plan,
        confined.network(),
        confined.mounts(),
    );
    // only a run that may start a program can have one interrupted
    let interrupted = plan.spawns().then(|| interrupted_note(run));
    if let Some(interrupted) = &interrupted {
        // the signal handler writes it when a child is alive, on a
        // line of its own on a terminal, where it would follow the echoed
        // `^C`; a note past a pipe's atomic write, from a command word that
        // long, is left out; the handler doesn't ask whether a style was left
        // on; a boxed run's console escapes wherever stderr is a terminal
        let lead = if options.console.stderr.escapes {
            format!("{STYLE_RESET}\n")
        } else {
            String::new()
        };
        let _ = gro_sys::signal::note_on_signal(format!("{lead}{interrupted}\n").into_bytes());
    }
    Ok(Boxed {
        confined,
        options,
        pins,
        past: PastBox {
            programs,
            helper,
            terminal,
        },
        walls,
        interrupted,
        entry,
    })
}

/// Holds a grant that reaches `/proc` to a run that has a process list of its own,
/// `processes`, so what the run reads there is always its own.
///
/// # Errors
///
/// Returns [`BoxStartError::ProcGrant`] for the first such grant of a run that has
/// none.
fn proc_is_the_run_s(
    run: &RunStart,
    granted: &Granted,
    processes: RunProcesses,
) -> Result<(), BoxStartError> {
    let cause = match processes {
        RunProcesses::Own => return Ok(()),
        RunProcesses::Refused { cause, .. } => Some(cause),
        // a priced build can leave the list out (`gro_runtime::prices`)
        RunProcesses::Machine
            if prices::off(RunDefault::ProcessList) || prices::off(RunDefault::Namespace) =>
        {
            return Ok(());
        }
        RunProcesses::Machine => None,
    };
    let Some(grant) = granted.proc_grant() else {
        return Ok(());
    };
    Err(BoxStartError::ProcGrant {
        grant,
        cause,
        unconfined: match &run.front {
            FrontEnd::Command(command) => unconfined_spelling(command.node_gro(), &run.cli_args),
            FrontEnd::File(_) => "-A runs it in no box, where /proc is the machine's".to_owned(),
        },
    })
}

/// Holds a run granted hosts that reads the whole of `/proc` to a process list of its
/// own, `processes`: one that may start a program, and one in a project whose root is
/// `/`, whose own code reads it. A flag that reaches `/proc` is
/// [`proc_is_the_run_s`]'s to hold.
///
/// Kind: a boundary, by not starting. The adversary is a program the run starts, with
/// code of the run's to pass on what it reads, or in such a project the run's code
/// alone. The asset is what the machine's other processes show in `/proc`: their command
/// lines, which can hold secrets, and the machine's network state. Any other run reads
/// no other process there, so it needs no list.
///
/// # Errors
///
/// Returns [`BoxStartError::NetWithNoList`] for such a run the machine refused one.
fn net_has_a_process_list(
    run: &RunStart,
    grant: &NamedGrant,
    processes: RunProcesses,
) -> Result<(), BoxStartError> {
    let cause = match processes {
        // only a priced build leaves a run that reads all of `/proc` in the machine's
        // (`gro_runtime::prices`)
        RunProcesses::Own | RunProcesses::Machine => return Ok(()),
        RunProcesses::Refused { cause, .. } => cause,
    };
    if grant.net.is_empty() {
        return Ok(());
    }
    let starts = grant.grants_programs(&run.dirs);
    if !starts && (run.is_unbounded() || !reaches_proc(&run.root)) {
        return Ok(());
    }
    let (beside, readers) = if starts {
        let beside = match run.front {
            FrontEnd::Command(_) => format!("beside the programs {} starts", run.named()),
            FrontEnd::File(_) => "beside a grant of a program".to_owned(),
        };
        (beside, "those programs")
    } else {
        let beside = format!("in a project whose root is {}", run.root.display());
        (beside, run.realm())
    };
    let ways = match &run.front {
        FrontEnd::Command(command) => format!(
            "Drop {ALLOW_NET}, have this machine allow the list, or run it in no box: {}",
            unconfined_spelling(command.node_gro(), &run.cli_args)
        ),
        FrontEnd::File(_) => format!(
            "{}, have this machine allow the list, or pass -A, which runs it in no box",
            if starts {
                "Drop one of the two grants, split the work into two runs"
            } else {
                "Move the entry into a project of its own (a directory with its own package.json)"
            }
        ),
    };
    Err(BoxStartError::NetWithNoList {
        beside,
        readers,
        cause,
        ways,
    })
}

/// What [`BoxStartError::ProcGrant`] prints.
fn proc_grant_message(grant: &str, cause: Option<Refusal>, unconfined: &str) -> String {
    let why = cause.map_or_else(
        || "it came to lead there as the run started".to_owned(),
        |cause| format!("this machine refuses one ({cause})"),
    );
    format!(
        "{} reaches /proc, which needs a process list of the run's own, and {why}: {unconfined}",
        escape_controls(grant)
    )
}

/// The note of what the box of `run`, which may start a program, in `network` and
/// seeing `processes`, doesn't hold since this machine refused it: every namespace, or
/// its process list alone. None where it was refused nothing it asked for.
///
/// Kind: a review signal.
fn lost_walls_note(
    run: &RunStart,
    network: &RunNetwork,
    processes: RunProcesses,
) -> Option<String> {
    const SEEN: &str =
        "the programs it starts can read the command line of every process you can see";
    if let RunNetwork::InetRefused { cause, .. } = network {
        let binds = match run.front {
            FrontEnd::Command(_) => "tests that bind 127.0.0.1 fail",
            FrontEnd::File(_) => "a program that binds 127.0.0.1 fails",
        };
        return Some(format!(
            "note: no namespaces here ({cause}), so the box refuses every internet socket \
             ({binds}) and doesn't hold the mode and times of files the run doesn't write, and \
             {SEEN}"
        ));
    }
    let RunProcesses::Refused { cause, .. } = processes else {
        return None;
    };
    Some(format!(
        "note: the run has no process list of its own here ({cause}), so {SEEN}, and this \
         machine's network state"
    ))
}

/// Starts the network helper of a run granted hosts, and nothing for one granted
/// none.
///
/// It and [`await_net_helper`] are the whole of how a run comes by its helper. The
/// helper ends with the process that calls this, which it watches by the pair's
/// maker (`gro_runtime::net_helper`). Where the run gets a process list of its own,
/// that's the process that waits for it outside the list, which ends once the run
/// has, and the helper stands outside the list beside it.
fn start_net_helper(closed: RunClosed, grant: &NamedGrant) -> Result<RunClosed, HelperStartError> {
    if grant.net.is_empty() {
        return Ok(closed);
    }
    let hosts: Vec<String> = grant.net.iter().cloned().collect();
    net_helper::start(closed, &hosts)
}

/// Waits until the helper of `confined`'s run, if it has one, is in its own box.
///
/// After the run's box and before any of its code: whatever else a start does, it
/// does while the helper starts.
fn await_net_helper(confined: &mut RunConfined) -> Result<Option<ReadyHelper>, HelperStartError> {
    confined
        .take_helper()
        .map(net_helper::await_ready)
        .transpose()
}

/// Step 9's machine trust (`gro_runtime::confine::trust`), for
/// `run`'s box `plan`, made from `facts`, with the store found by
/// `environment`'s `XDG_STATE_HOME` and `HOME`, read before step 11 points
/// either into the private directory: a directory outside the project the
/// box reads that holds the home directory refuses the run first, since
/// the default store lies beneath it; then, where the plan has a rule that
/// writes or such a directory, a rule that writes holding the store or
/// lying in it, or the store lying in a root the box reads; then such a
/// directory that isn't trusted for the project. The store is read only
/// where there's such a directory, and resolved only where it's held out.
///
/// # Errors
///
/// Returns the refusal.
fn trusted_by_machine(
    run: &RunStart,
    plan: &BoxPlan,
    facts: &BoxFacts,
    environment: &ProcessEnvironment,
) -> Result<(), BoxStartError> {
    let home = environment.var("HOME");
    let roots = outside_roots(plan, facts);
    let refused = |refusal| BoxStartError::Trust {
        refusal,
        root: run.root.clone(),
    };
    // a root holding the home directory, which no store lets run, is named
    // before the default store beneath it
    if let Some((held, home)) = holding_home(&roots, home.as_deref()) {
        return Err(refused(TrustRefusal::HoldsHome {
            root: held.clone(),
            home,
        }));
    }
    let store = store_dir(
        home.as_deref(),
        environment.var("XDG_STATE_HOME").as_deref(),
    );
    if let Some(store) = &store
        && store_may_be_held(plan, &roots)
    {
        let real = real_store_dir(store);
        match store_held(plan, facts, &real) {
            Some(StoreHeld::Rule {
                rule,
                source,
                holds,
            }) => {
                let holder = RuleHolder::of(source, &rule, plan);
                return Err(BoxStartError::StoreHeldByRule {
                    store: real,
                    rule,
                    holder,
                    holds,
                });
            }
            Some(StoreHeld::InRoot { root }) => {
                return Err(BoxStartError::StoreInRoot { store: real, root });
            }
            None => {}
        }
    }
    check_trusted(&run.root, roots, home.as_deref(), store.as_deref()).map_err(refused)
}

/// `entry`, `gro run`'s, made ready to run under `authority`, its packages
/// matching `conditions` ([`FileEntry::prepare`]): an entry in no project's
/// import graph read, on a thread with tsv's stack reserved, joined before
/// the next step, so the process has one thread again when the box goes up.
///
/// # Errors
///
/// Returns why the thread couldn't start, or that it panicked.
fn prepared(
    entry: &FileEntry,
    authority: &Authority,
    conditions: Conditions,
) -> Result<PreparedEntry, Stopped> {
    let entry = entry.clone();
    match on_sized_thread(BINARY_NAME.to_owned(), move || {
        entry.prepare(authority, conditions)
    }) {
        Joined::Returned(prepared) => Ok(prepared),
        Joined::Unstarted(error) => Err(BoxStartError::GraphThread(error).into()),
        Joined::Panicked => Err(Stopped::Panicked),
    }
}

/// Grants `fs` a read root on `linked`, the real path the box followed
/// `root`'s symlinked `node_modules` to, from that one resolution: the
/// directory there, by its identity now, granted as the link's own path,
/// `<root>/node_modules`, which a path through it names, so reads through
/// it that the box lets through (`fs.real_path`, `fs.open_dir`, Gro's own
/// checks of what a sync made) aren't refused as a symlink leaving the
/// project's root. Read only: a write there is a write flag's. A read flag
/// already granted as that path keeps its grant.
///
/// Kind: the realm's native fs boundary, widened to what the kernel box
/// already lets the run read (adversary: a committed `node_modules ->
/// ../victim/node_modules`; asset: that checkout), so it grants code in
/// the run nothing the box doesn't.
///
/// # Errors
///
/// Returns why the directory can't be looked at, granting nothing.
fn read_through_link(fs: &mut FsGrant, root: &Path, linked: &Path) -> std::io::Result<()> {
    let metadata = std::fs::metadata(linked)?;
    let read = GrantedDir {
        real: linked.to_owned(),
        id: FileId::of(&metadata),
    };
    fs.read.entry(root.join("node_modules")).or_insert(read);
    Ok(())
}

/// Whether `path`, a real path, or the directory it names lies in `root`:
/// by its text, or by device and inode up its ancestors, so a bind mount
/// of the project, or a case-folding directory's other spelling, names it
/// too.
fn lies_in(path: &Path, root: &Path) -> bool {
    let id = |dir: &Path| {
        std::fs::metadata(dir)
            .ok()
            .map(|metadata| (metadata.dev(), metadata.ino()))
    };
    path.starts_with(root)
        || id(root).is_some_and(|root| path.ancestors().any(|dir| id(dir) == Some(root)))
}

/// The run's environment set, as the [module doc](self) says: each of
/// [`REDIRECTED`] pointed into `private`, when the run has a private
/// directory, and each of [`REMOVED`] removed.
fn set_environment(private: Option<&RunPrivateDir>) -> Result<(), BoxStartError> {
    let failed = |name| move |source| BoxStartError::Environment { name, source };
    if let Some(private) = private {
        for (name, beneath, redirect) in REDIRECTED {
            if redirect == Redirect::WhereSet && std::env::var_os(name).is_none() {
                continue;
            }
            let path = beneath.map_or_else(
                || private.path().to_owned(),
                |beneath| private.path().join(beneath),
            );
            gro_sys::set_env(name, path.as_os_str()).map_err(failed(name))?;
        }
    }
    for name in REMOVED {
        gro_sys::remove_env(name).map_err(failed(name))?;
    }
    Ok(())
}

/// The box's inputs for `run`: what its front end handed over, `grant`,
/// its grant, which can't be `-A`, `needs`, the program-needs rows that
/// apply to it ([`RunStart::needs`]), `resolved`, the directories the run's
/// flags resolved to, of which the grant flags' own widen the box,
/// `run_writes`, those `--allow-run-write=` lists, each joined to the
/// program the pre-pass resolved its name to, `pins`, the programs the run
/// pinned, and the variables git's, cargo's, and rustup's home files are
/// found by, read from `environment`. `programs` names each file once, and
/// `flag_programs` says whether `--allow-run=` grants a program the
/// closure holds no policy for.
pub fn box_inputs(
    run: &RunStart,
    grant: &NamedGrant,
    needs: &RunNeeds,
    resolved: &[GrantedFlagDir],
    run_writes: &[RunWriteDir],
    pins: &RunPins,
    environment: &impl Environment,
) -> BoxInputs {
    let listed = |dir: &GrantedFlagDir| flag_list(&run.flag_dirs, dir.flag).contains(&dir.dir);
    let path = |name: &str| environment.var(name).map(PathBuf::from);
    // `gro run` grants no program of the table, and its own code writes
    // nothing it isn't granted
    let (writes_root, tools, declared, table) = match &run.front {
        FrontEnd::Command(command) => (
            command.writes_root,
            command.tools.clone(),
            command.declared.clone(),
            Some(&command.programs),
        ),
        FrontEnd::File(_) => (false, BTreeMap::new(), BTreeSet::new(), None),
    };
    BoxInputs {
        root: run.root.clone(),
        unbounded: run.is_unbounded(),
        writes_root,
        tools,
        spawns: grant.grants_programs(&run.dirs),
        declared,
        programs: pins.files(),
        flag_programs: grant
            .run
            .iter()
            .any(|name| table.is_none_or(|table| !table.contains_key(name))),
        flags: resolved.iter().filter(|dir| listed(dir)).cloned().collect(),
        run_writes: run_write_grants(run, run_writes),
        temp: grant.temp,
        home: path("HOME"),
        xdg_config_home: path("XDG_CONFIG_HOME"),
        git_config_global: path("GIT_CONFIG_GLOBAL"),
        cargo_home: path("CARGO_HOME"),
        rustup_home: path("RUSTUP_HOME"),
        needs: needs.clone(),
    }
}

/// `dirs`, the directories `--allow-run-write=` lists, by the program the
/// pre-pass resolved each flag's name to ([`RunStart::run_writes`]), in the
/// order of those programs, a name it didn't resolve, which no run reaches,
/// left out.
fn run_write_grants(run: &RunStart, dirs: &[RunWriteDir]) -> Vec<RunWriteGrant> {
    let mut grants: Vec<RunWriteGrant> = Vec::new();
    for dir in dirs {
        let Some(program) = run.run_writes.get(&dir.named) else {
            continue;
        };
        match grants.iter_mut().find(|grant| grant.program == *program) {
            Some(grant) => grant.dirs.push(dir.clone()),
            None => grants.push(RunWriteGrant {
                program: program.clone(),
                dirs: vec![dir.clone()],
            }),
        }
    }
    grants
}

/// The directories `flags` lists for `flag`.
const fn flag_list(flags: &FlagDirs, flag: DirFlag) -> &BTreeSet<String> {
    match flag {
        DirFlag::Read => &flags.read,
        DirFlag::Write => &flags.write,
        DirFlag::RunIn => &flags.run_in,
    }
}

/// Step 14 of the [module doc](self): the run's thread, started once the
/// box is up, which runs the run's entry on the engine the box made, a
/// generated one handed `parsed`, returning the exit code; for a command
/// that diffs the policy file, whose accepted `packages` these are, after
/// [`policy_step`], which can end it first.
fn run_on_thread(
    run: &RunStart,
    boxed: Boxed,
    parsed: ParsedPackages,
    packages: Vec<AcceptedPackage>,
) -> u8 {
    let Boxed {
        confined,
        options,
        pins,
        past,
        walls,
        interrupted,
        entry,
    } = boxed;
    let cwd = run.cwd.clone();
    // a command of Gro's names the Node gro for a Node built-in, and `gro
    // run` the flag naming an entry's own directory with no project
    let ending = match &entry {
        BoxedEntry::Generated { command, .. } => Ending {
            node_hint: Some(node_builtin_hint(command.node_gro(), &run.cli_args)),
            entry_dir: None,
            walls: Some(walls),
            interrupted,
        },
        BoxedEntry::File(file) => Ending {
            node_hint: None,
            entry_dir: entry_dir_flag(file.entry(), &run.cwd),
            walls: Some(walls),
            interrupted,
        },
    };
    let ran = on_sized_thread(BINARY_NAME.to_owned(), move || {
        if let BoxedEntry::Generated { command, .. } = &entry
            && command.policy_step == PolicyStep::Diff
            && let Some(code) = policy_step(run, command, &packages, &parsed)
        {
            return code;
        }
        let started = init_run_engine(confined, &EngineOptions::default())
            .map_err(CliError::Engine)
            .map(|engine| {
                phases::mark(Phase::Engine);
                match entry {
                    BoxedEntry::Generated {
                        command,
                        vitest_module_cache,
                    } => {
                        let plan = command
                            .binary_main_plan(&run.cli_args)
                            .with_vitest_module_cache(vitest_module_cache.as_deref());
                        gro_runtime::run_generated(
                            engine,
                            &options,
                            &GeneratedEntry {
                                source: main_entry(&plan),
                                root: run.root.clone(),
                                gro_checkout: command.gro_checkout,
                                listed_task: command
                                    .unlisted_fallback()
                                    .map(|task| Arc::new(task.entry.clone())),
                                parsed,
                            },
                            pins,
                            past,
                            &cwd,
                        )
                    }
                    BoxedEntry::File(file) => {
                        gro_runtime::run_file(engine, &options, *file, pins, past, &cwd)
                    }
                }
            });
        finish(started, &ending)
    });
    match ran {
        Joined::Returned(code) => code,
        Joined::Unstarted(error) => CliError::from(BoxStartError::Thread(error)).report(),
        Joined::Panicked => EXIT_PANIC,
    }
}

/// `gro check`'s diff of the project's policy file, whose accepted
/// `packages` these are, against what gro runs from `run`'s project, a
/// command of Gro's, `command`
/// ([`check_policy`]), on the run's thread in its box before the engine
/// starts, so the tsv parse of the project's and its packages' files runs
/// where every other read of them does, and no JS has run, its resolutions
/// sharing the run's `parsed` `package.json` files: it prints the
/// file's sections of the diff to stderr, and returns the exit code that
/// ends the command when a package needs what the file doesn't accept it
/// and an entry could ([`CliError::PolicyNeedsAcceptance`]); else, with
/// rows printed, a note that the command goes on.
///
/// Kind: a review signal (adversary: a careless dependency or an agent's
/// drift widening what the file must accept; asset: a reviewer's picture of
/// it). It enforces nothing: the link check refuses what an import isn't
/// granted, whatever this prints.
fn policy_step(
    run: &RunStart,
    command: &CommandStart,
    packages: &[AcceptedPackage],
    parsed: &ParsedPackages,
) -> Option<u8> {
    let checked = check_policy(
        &run.root,
        &run.policy_file,
        packages,
        command.gro_checkout,
        run.development,
        parsed,
    );
    if checked.text.is_empty() {
        return None;
    }
    stderr_line(checked.text.trim_end());
    if checked.fails {
        return Some(CliError::PolicyNeedsAcceptance.report());
    }
    stderr_line(policy_step_note());
    None
}

/// The note after `gro check`'s rows of its diff of the policy file when
/// none fails it.
fn policy_step_note() -> String {
    format!(
        "note: {BINARY_NAME} {CHECK_COMMAND} goes on, because no package needs what {POLICY_FILE} \
         could accept ({BINARY_NAME} {POLICY} prints the whole diff)"
    )
}

/// The hint a command of Gro's prints when it failed after the resolver
/// refused a Node built-in in it: the command line `cli_args` on the
/// project's Node gro, `node_gro`, or that the project installs none.
fn node_builtin_hint(node_gro: NodeGro, cli_args: &[String]) -> String {
    let hint = "hint: a Node built-in's import was refused in this run; the Node gro runs it, \
                unconfined";
    node_gro.command(cli_args).map_or_else(
        || format!("{hint}, and this project installs none: {INSTALL_GRO}"),
        |command| format!("{hint}: {command}"),
    )
}

#[cfg(test)]
mod closures;
#[cfg(test)]
mod tests;
