//! A run started in the run's kernel box: the steps its process takes on
//! the main thread, its only one, from the run its front end hands over
//! ([`RunStart`], which a command of Gro's builds from its pre-pass's plan
//! and `gro run` from its flags and its entry, resolved) to the box going
//! up, then its run on a thread of its own ([`run_boxed`]).
//!
//! The order, written once here; each step that changes the process takes
//! the token the one before it made (`gro_runtime::confine::run`):
//!
//! 1. A build with no snapshot can't hold the box: started from source,
//!    the runtime reads `deno_web`'s JS and makes Gro's library from the
//!    build tree, which no rule of the box admits. A command of Gro's is
//!    refused; `gro run` runs in no box after a note saying so, or is
//!    refused under `GRO_FALLBACK=command`.
//! 2. `-A` is refused, naming the project's Node gro, the unconfined
//!    spelling: no box holds it. `gro run -A` never gets here: it runs
//!    unconfined, in no box.
//! 3. The probes that change nothing: the kernel's Landlock held to the
//!    box's floor (`probe_floor`), where a kernel below it is a fallback
//!    the host decides, refused under `GRO_FALLBACK=command`: a command of
//!    Gro's execs the project's Node gro here ([`floor_fallback`]), as the
//!    pre-pass's fallbacks exec it, with the process as it started, and
//!    `gro run` runs in no box after a note saying so; then stdin,
//!    stdout, and stderr held to what the box allows (`check_stdio`). Then
//!    each package the project's policy file accepts found
//!    ([`policy_packages`]), the file read before this order starts, by a
//!    command's pre-pass or `gro run`'s front end, in either form of a run
//!    that goes on on gro.
//! 4. The inherited descriptors closed: the first change, after which
//!    nothing execs in place of the run.
//! 5. A phases build's file opened, which the close would have taken.
//! 6. The run's network: for a run that may start a program, its own
//!    namespace, or the host's with every internet socket refused where the
//!    kernel refuses the namespace; for one that starts none, the host's
//!    with every internet socket refused. Then the process hardened.
//! 7. The OS's temporary directory opened by its real path.
//! 8. What the run and its box both hold, resolved once: the directories
//!    the grant flags list (`granted_dirs`), each resolved against the
//!    working directory, of which, for a command of Gro's, one inside the
//!    project that leads out of it through a symlink, or through one into an
//!    entry the box leaves out that it doesn't name, is refused, and for
//!    `gro run` noted; those `--allow-run-write=` lists the box's alone;
//!    and the programs the run grants, pinned ([`RunPins::pin`]) beneath
//!    the project's root; then `gro run`'s entry prepared
//!    (`FileEntry::prepare`): for an entry with no project's `package.json`
//!    at or above it, its import graph read, on a thread with tsv's stack
//!    reserved, joined before the next step, which its loader serves, so
//!    the box holds no rule on that directory.
//! 9. The box's plan, from its inputs ([`box_inputs`]) and the disk's facts
//!    read once; what it refuses refuses the run, and its note prints. A
//!    `node_modules` the plan follows to another checkout's gets a read
//!    root of the realm's there too ([`linked_read_root`]), so the realm
//!    reads through it what the box reads.
//! 10. What the box names made: the run's private directory, where it has
//!     one, refused when the OS's temporary directory lies in a project,
//!     since it would be an entry the box lets the run write and later
//!     commands read (a `gro run` entry with no project's `package.json`
//!     at or above it has no project, so none is refused there), and, for a
//!     run that starts a program, when a rule of the plan a program's box
//!     would take holds it, since every program would read the others'
//!     temporary directories through it; the private directories of runs
//!     gone swept from the temporary directory first, but where it lies in
//!     a project, which no sweep reaches; then its tool directories.
//! 11. The run's environment, set in the process so the run, its tools,
//!     and the libraries that read the process's own see one: the
//!     temporary variables and `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and
//!     `XDG_STATE_HOME` pointed into the private directory (`REDIRECTED`,
//!     which each program's launch points into its own directory there)
//!     and the vendored `deno_core`'s diagnostic variables removed
//!     ([`REMOVED`]); then `SIGCHLD` at its default, process-wide.
//! 12. The run's options read from the process, after the environment is
//!     set.
//! 13. The box's rules opened from its plan, then the box installed; where
//!     the network is the host's, a note says the run binds no internet
//!     socket.
//! 14. The run's own thread, sized, started once the box is up, so every
//!     thread V8 and tokio start inherits it, which runs the run's entry
//!     ([`StartEntry`]) on a [`RunEngine`](gro_runtime::engine::RunEngine),
//!     the engine only a box makes: a command of Gro's generated entry
//!     names where the plan gives Vitest its module cache
//!     (`BoxPlan::vitest_module_cache`), and `gro run`'s file, resolved
//!     and prepared before the box. `gro check` first diffs the project's
//!     policy file on that thread, before the engine starts, and may end
//!     there ([`policy_step`]).
//!
//! A bare `gro` and `gro -v`, whose answers gro prints natively, run no
//! JS and take none of these steps but step 3's floor probe and its finding
//! of the policy file's packages ([`answer_natively`]).
//!
//! A priced build (`gro_runtime::prices`) can leave out step 6's namespace,
//! step 10's sweep, and step 13's Landlock or denylist, each to be timed
//! against the build with every step taken; without the `prices` feature, as
//! the binary that ships is built, nothing reads the switches and every step
//! is taken.
//!
//! What the box says once the run is going, each text built from the rules
//! it installed: a write through the fs host module that the kernel
//! refuses, for a path whose real destination no write rule holds, gains a
//! cause naming where the box lets the run write and what stays read-only
//! ([`denied_write_cause`]), since the run's grants allowed it; and a run
//! that fails after a tool it started ended other than by exiting 0, by no
//! signal of the run's, ends with a note naming the box's walls
//! ([`walls_note`]), since the tool's own error may be a wall it met.
//!
//! Exit codes ([`BoxStartError::exit_code`]): `2` for what the caller
//! changes, `-A`, a run in no box `GRO_FALLBACK=command` refuses, a socket
//! on stdio, a directory a grant flag lists inside
//! the project that leads out of it through a symlink, or through one into
//! a dot-entry or `node_modules` it doesn't name (`CliError::LeavesProject`,
//! `CliError::LinksIntoEntry`), what the plan refuses, a temporary
//! directory in the project or held by a rule a program's box would take,
//! every path planted where the box opens a rule or makes a tool
//! directory, and a policy file that's refused (`CliError::Policy`); `1` for
//! a command of Gro's on a build with no snapshot and a step that failed. A
//! fallback exits with the Node gro's code, and a run in no box with its own.
//!
//! Kinds: the box is a boundary, the kernel's, against the project's code
//! and tests, the tools and their children, and an exploit of the engine;
//! its asset is what its rules leave out (the home directory, `.git`,
//! `node_modules`, the dot-entries, the root's entry set, the network
//! beyond the run's loopback), and what defeats it is its module docs'
//! (`gro_runtime::confine::run`, `gro_runtime::confine::plan`). The order's
//! tokens and the engine's are guardrails against gro's own bug, held by
//! the compiler. The floor's fallback is the host deciding to run the Node
//! Gro, which confines nothing, or `gro run` in no box, which only the
//! runtime's native checks hold: its note is a review signal, and
//! `GRO_FALLBACK=command` refusing it a boundary, a native check before
//! anything runs. Every note and refusal here is a review signal the run's
//! code could print as well.

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::AsFd as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use gro_runtime::confine::ConfineError;
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GRO_CODE, GrantedFlagDir, PlanRefusal, RuleSource,
    RunWriteDir, RunWriteGrant, Skip, ToolWrites,
};
use gro_runtime::confine::program::{ProgramRules, REDIRECTED, Redirect};
use gro_runtime::confine::rules::RuleError;
use gro_runtime::confine::run::{
    LandlockFloor, RunClosed, RunConfined, RunNetwork, RunPrivateDir, RunStepError, check_stdio,
    probe_floor,
};
use gro_runtime::confine::tool_dirs::ToolDirError;
use gro_runtime::engine::{EngineOptions, init_run_engine};
use gro_runtime::error_chain::with_causes;
use gro_runtime::file_id::FileId;
use gro_runtime::phases::{self, Phase};
use gro_runtime::policy::{AcceptedPackage, POLICY_FILE, Policy, PolicyError, accepted_packages};
use gro_runtime::prices::{self, RunDefault};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{Conditions, DiskTree, InstalledPackage, ParsedPackages};
use gro_runtime::verb::closure::CHECK_COMMAND;
use gro_runtime::{
    Authority, BINARY_NAME, DeniedWriteCause, FileEntry, GeneratedEntry, GrantedDir, PreparedEntry,
    ProgramGrant, RunPins,
};
use gro_sys::private_dir::PrivateDirError;
use thiserror::Error;

use crate::cli::{FlagDirs, POLICY, RUN, RunGrant};
use crate::error::{CliError, Unboxed};
use crate::policy::check_policy;
use crate::print::{escape_controls, stderr_line, stdout_line};
use crate::run::{
    DirCheck, Ending, Environment, NODE_ENV, ProcessEnvironment, authority, entry_dir_flag, finish,
    granted_dirs, grants_programs, real_temp_dir, run_unboxed, runtime_options, start_spec,
    temp_dir,
};
use crate::snapshot::STARTUP_SNAPSHOT;
use crate::thread::{Joined, on_sized_thread};
use crate::verb::entry::main_entry;
use crate::verb::fallback::{FallbackPolicy, FallbackReason, KernelLandlock, exec_node_gro};
use crate::verb::prepass::{
    INSTALL_GRO, ListedTask, NodeGro, PolicyStep, binary_command_with, command_line, command_of,
    floor_fallback, unconfined_spelling,
};
use crate::{EXIT_FAILURE, EXIT_PANIC, EXIT_USAGE};

/// A run to start in the run's kernel box ([`run_boxed`]), as its front end
/// hands it over: a command of Gro's builds one from its pre-pass's plan
/// (`VerbRun`), and `gro run` from its flags and its entry, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStart {
    /// The args the run's args host module hands its code: a command of
    /// Gro's command line without its grant flags, the command word first,
    /// which a message names the command by, or `gro run`'s script's
    /// arguments.
    pub cli_args: Vec<String>,
    /// The grant flags, as written, in order, for a message that names
    /// the whole command again.
    pub grant_flags: Vec<String>,
    /// The project's root, a real path: the entry's root, and the box's.
    pub root: PathBuf,
    /// The working directory, a real path: what the grant flags' relative
    /// paths and a relative temporary directory resolve against, and what
    /// the run's cwd host module returns; for a command of Gro's, the root
    /// the grant flags' directories are held inside (`granted_dirs`).
    pub cwd: PathBuf,
    /// What the run grants by the flags' shape, `-A` unconfined.
    pub grant: RunGrant,
    /// The directories it reads, writes, and finds programs beneath, each
    /// relative to `cwd`: a command of Gro's joins its closure's, relative
    /// to the root, which is its working directory, to the flags'.
    pub dirs: FlagDirs,
    /// The directories the grant flags list, apart from what the run
    /// grants on its own: what widens the run's box past its plan's own
    /// rules.
    pub flag_dirs: FlagDirs,
    /// Whether the run's own code writes the project's root.
    pub writes_root: bool,
    /// The programs of the grants table the run grants that write tool
    /// directories, by the name the run grants each as, each with its
    /// table name and its `write`.
    pub tools: BTreeMap<String, ToolWrites>,
    /// The packages the project's `package.json` declares in
    /// `dependencies` or `devDependencies`, by name.
    pub declared: BTreeSet<String>,
    /// The policy of each program the grants table grants, by the name it's
    /// granted as; a program only a flag grants is in none.
    pub programs: BTreeMap<String, ProgramGrant>,
    /// Each program `--allow-run-write=` names, as written, and the name
    /// the run grants it as.
    pub run_writes: BTreeMap<String, String>,
    /// The programs the run may start, each by its plain name, as
    /// `--allow-run-write=` takes it.
    pub may_start: BTreeSet<String>,
    /// Whether the run's packages match the `development` condition.
    pub development: bool,
    /// Which fallbacks `GRO_FALLBACK` takes, for one the host decides once
    /// the run's box is probed ([`floor_fallback`]).
    pub policy: FallbackPolicy,
    /// The Gro the project installed, at gro's version, if it
    /// installed one: what runs in a command of Gro's place on a host that
    /// can't hold the box. `gro run` runs in no box there instead.
    pub gro: Option<InstalledPackage>,
    /// The project's policy file, read once before the run started, none
    /// listed for an entry in no project or a run under `-A`.
    pub policy_file: Policy,
    /// The entry the run starts from.
    pub entry: StartEntry,
}

/// The entry a run started in the box starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartEntry {
    /// The entry a command of Gro's generates ([`main_entry`]), made once
    /// the box's plan says where Vitest's module cache is, from `HOME`, if
    /// it's set, and gro's version, which it names.
    Generated {
        /// `HOME`, if it's set.
        home: Option<String>,
        /// `gro`'s version.
        version: String,
        /// The project's Node gro, which a message and the entry name.
        node_gro: NodeGro,
        /// Whether the project is Gro's own checkout, which the entry's
        /// roots say.
        gro_checkout: bool,
        /// The project task it runs, when the policy file lists it, which
        /// the entry names.
        listed_task: Option<ListedTask>,
        /// Whether it diffs the policy file before the entry runs
        /// ([`policy_step`]).
        policy_step: PolicyStep,
    },
    /// `gro run`'s file, resolved before the box, with the roots its
    /// graph starts with.
    File(Box<FileEntry>),
}

/// What runs in `gro run`'s realm, as a message names it.
const RUN_CODE: &str = "the run's own code";

impl RunStart {
    /// The project's Node gro, a command of Gro's names: `gro run`'s is
    /// none, since it starts no command of Gro's.
    pub const fn node_gro(&self) -> NodeGro {
        match self.entry {
            StartEntry::Generated { node_gro, .. } => node_gro,
            StartEntry::File(_) => NodeGro::Absent,
        }
    }

    /// Whether the project of a command of Gro's is Gro's own checkout;
    /// `gro run`'s entry's roots say so for its own.
    pub const fn gro_checkout(&self) -> bool {
        match self.entry {
            StartEntry::Generated { gro_checkout, .. } => gro_checkout,
            StartEntry::File(_) => false,
        }
    }

    /// Whether it's `gro run`'s.
    const fn is_file(&self) -> bool {
        matches!(self.entry, StartEntry::File(_))
    }

    /// Whether its root is the entry's own directory, with no project's
    /// `package.json` at or above it: no project, whose tree a later
    /// command would read.
    const fn is_unbounded(&self) -> bool {
        matches!(&self.entry, StartEntry::File(entry) if entry.is_unbounded())
    }

    /// The command word a message naming the command that writes the
    /// project names: a command of Gro's, none for the listing or
    /// `gro run`.
    fn command(&self) -> Option<String> {
        match self.entry {
            StartEntry::Generated { .. } => command_of(&self.cli_args),
            StartEntry::File(_) => None,
        }
    }

    /// The command as a message names it: `gro run`, or a command of
    /// Gro's command line ([`command_line`]).
    fn named(&self) -> String {
        match self.entry {
            StartEntry::Generated { .. } => command_line(self.command().as_deref()),
            StartEntry::File(_) => format!("{BINARY_NAME} {RUN}"),
        }
    }

    /// What runs in the run's realm, as a message names it.
    const fn realm(&self) -> &'static str {
        match self.entry {
            StartEntry::Generated { .. } => GRO_CODE,
            StartEntry::File(_) => RUN_CODE,
        }
    }

    /// Whether `--allow-run=` grants git by the name `git`, or, for a
    /// command of Gro's, the run may start a program, each of whose tools
    /// may run git: what the box's rules for git's files outside the
    /// project hang on ([`BoxInputs::git`]).
    fn may_start_git(&self) -> bool {
        let spawns = grants_programs(&self.grant, &self.dirs);
        match (&self.entry, &self.grant) {
            (StartEntry::Generated { .. }, _) => spawns,
            (StartEntry::File(_), RunGrant::Named { run, .. }) => run.contains(GIT),
            (StartEntry::File(_), RunGrant::All) => true,
        }
    }
}

/// The program whose home config the box reads for `gro run` only when
/// `--allow-run=` names it.
const GIT: &str = "git";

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
    #[error("{}: {}", PlanRefusal::Unconfined, unconfined_spelling(*.node_gro, .cli_args))]
    Unconfined {
        /// The command line, its grant flags split off.
        cli_args: Vec<String>,
        /// The project's Node gro.
        node_gro: NodeGro,
    },
    /// A step of the box refused, or failed, before it went up.
    #[error("{}", with_causes(.0))]
    Confine(ConfineError),
    /// A step before the box failed.
    #[error("{}", with_causes(.0))]
    Step(RunStepError),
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
        holder: TempHolder,
        /// The variable that named the temporary directory, `TMPDIR`,
        /// `TMP`, or `TEMP`, or none for the default.
        variable: Option<&'static str>,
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
    /// on stdio, `-A`, what the plan refuses, a temporary directory in the
    /// project, and every path planted where the box opens a rule or makes
    /// a tool directory (a symlink, something other than a directory, a
    /// path leaving its anchor or that isn't the one opened), whatever
    /// holds it, the project, the command line, or the system's own paths
    /// changing under the run; else [`EXIT_FAILURE`], a step that failed.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Unconfined { .. }
            | Self::Confine(ConfineError::StdioSocket { .. })
            | Self::Plan { .. }
            | Self::TempInProject { .. }
            | Self::TempHeldByRule { .. }
            | Self::ToolDir(ToolDirError::NotADirectory { .. } | ToolDirError::Symlink { .. })
            | Self::Rule(
                RuleError::Symlink { .. } | RuleError::Escapes { .. } | RuleError::NotReal { .. },
            ) => EXIT_USAGE,
            Self::NoSnapshot { .. }
            | Self::Confine(_)
            | Self::Step(_)
            | Self::TempDir { .. }
            | Self::Facts { .. }
            | Self::LinkedNodeModules { .. }
            | Self::PrivateDir(_)
            | Self::ToolDir(ToolDirError::Make { .. })
            | Self::Environment { .. }
            | Self::ChildSignal(_)
            | Self::Rule(_)
            | Self::ProgramRules
            | Self::Thread(_)
            | Self::GraphThread(_) => EXIT_FAILURE,
        }
    }
}

/// What put a rule holding the OS's temporary directory in the run's box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TempHolder {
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

impl TempHolder {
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
    holder: &TempHolder,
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
        TempHolder::Flag(flag) => format!(
            "{start}, and {flag}={rule} holds it, so every program the run starts could read the \
             others' temporary directories there: narrow {flag} to a directory that doesn't hold \
             {temp}, or {elsewhere}"
        ),
        TempHolder::RunWrite { program } => {
            let program = escape_controls(program);
            format!(
                "{start}, and --allow-run-write={program}:{rule} holds it, so {program} could read \
                 every other program's temporary directory there: narrow {program}'s directories \
                 to ones that don't hold {temp}, or {elsewhere}"
            )
        }
        TempHolder::Rule => format!(
            "{start}, and the box's rule on {rule}, which every program the run starts reads, \
             holds it, so each could read the others' temporary directories there: {elsewhere}"
        ),
    }
}

/// Runs `run` in the run's box, in the order the [module doc](self)
/// writes, a command of Gro's handed `parsed`, the `package.json` files its
/// plan parsed, returning the exit code; or where the box can't go up, for a
/// command of Gro's on a kernel below the box's floor, execs the project's
/// Node gro over `cli_args`, the command line as written, and for `gro
/// run` runs in no box ([`unboxed`]).
pub fn run_boxed(run: RunStart, cli_args: &[String], parsed: ParsedPackages) -> u8 {
    let environment = ProcessEnvironment;
    let floor = match probed(&run) {
        Ok(floor) => floor,
        Err(Probed::Refused(error)) => return CliError::from(error).report(),
        Err(Probed::Unboxed(why)) => return unboxed(run, why, cli_args, &environment),
    };
    let packages = match policy_packages(&run) {
        Ok(packages) => packages,
        Err(error) => return CliError::from(error).report(),
    };
    phases::mark(Phase::Prepass);
    match boxed(&run, &packages, floor, &environment) {
        Ok(boxed) => run_on_thread(&run, boxed, parsed, packages),
        Err(Stopped::Failed(error)) => error.report(),
        // the panic has printed
        Err(Stopped::Panicked) => EXIT_PANIC,
    }
}

/// Where the box can't go up, `why`: a command of Gro's on a kernel below
/// the floor execs the project's Node gro over `cli_args` or is refused
/// ([`floor_fallback`]), and on a build with no snapshot is refused; `gro
/// run` is refused under `GRO_FALLBACK=command`, else runs in no box after
/// a note saying so ([`unboxed_note`]), returning the exit code.
fn unboxed(
    run: RunStart,
    why: Unboxed,
    cli_args: &[String],
    environment: &ProcessEnvironment,
) -> u8 {
    match (&run.entry, why) {
        (StartEntry::Generated { .. }, Unboxed::NoSnapshot) => {
            CliError::from(BoxStartError::NoSnapshot {
                command: run.command(),
            })
            .report()
        }
        (StartEntry::Generated { .. }, Unboxed::Floor(kernel)) => {
            below_floor(run, kernel, cli_args, environment)
        }
        (StartEntry::File(_), why) if run.policy == FallbackPolicy::Command => {
            CliError::StrictUnboxed(why).report()
        }
        (StartEntry::File(entry), why) => {
            let packages = match policy_packages(&run) {
                Ok(packages) => packages,
                Err(error) => return CliError::from(error).report(),
            };
            stderr_line(unboxed_note(why, grants_programs(&run.grant, &run.dirs)));
            run_unboxed(&run, (**entry).clone(), &packages)
        }
    }
}

/// A command of Gro's on a kernel below the box's floor, `kernel`: it execs
/// the project's Node gro over `cli_args`, the command line as written, or
/// is refused ([`floor_fallback`]), returning the exit code of a refusal.
fn below_floor(
    run: RunStart,
    kernel: KernelLandlock,
    cli_args: &[String],
    environment: &ProcessEnvironment,
) -> u8 {
    match floor_fallback(run, FallbackReason::KernelFloor(kernel)) {
        Ok(fallback) => exec_node_gro(
            &fallback,
            cli_args,
            environment.var("PATH").as_deref(),
            environment.var(NODE_ENV).as_deref(),
        )
        .report(),
        Err(error) => CliError::Verb(error).report(),
    }
}

/// Answers the command line `cli_args` of Gro's natively, printing `text`
/// to stdout, with no JS and in no box, returning the exit code: of the
/// [module doc](self)'s steps it takes only step 3's floor probe, where a
/// kernel below the floor falls back as every command's does
/// ([`below_floor`]), and step 3's finding of the policy file's packages,
/// which refuses it as it refuses every command. No snapshot is needed, the standard
/// streams aren't held to the box's rules, and no step that changes the
/// process is taken, since nothing runs that the box would hold: not the
/// project's config, nor the peers Gro's embedded code imports.
pub fn answer_natively(run: RunStart, cli_args: &[String], text: &str) -> u8 {
    if let Err(error) = probe_floor() {
        return KernelLandlock::from_floor_error(&error).map_or_else(
            || CliError::from(BoxStartError::Confine(error)).report(),
            |kernel| below_floor(run, kernel, cli_args, &ProcessEnvironment),
        );
    }
    if let Err(error) = policy_packages(&run) {
        return CliError::from(error).report();
    }
    phases::mark(Phase::Prepass);
    stdout_line(text).map_or_else(|error| CliError::Stdout(error).report(), |()| 0)
}

/// The packages the policy file of `run`'s project, which it carries,
/// accepts ([`accepted_packages`]): none where there's no file, and none for
/// an entry in no project, which reads none.
///
/// Found once, on the main thread, before the box and any JS, and only for a
/// run that goes on on gro: a fallback's Node gro reads no policy.
///
/// # Errors
///
/// Returns why an entry is refused.
fn policy_packages(run: &RunStart) -> Result<Vec<AcceptedPackage>, PolicyError> {
    if run.is_unbounded() {
        return Ok(Vec::new());
    }
    accepted_packages(&DiskTree, &run.root, &run.policy_file)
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

/// Steps 1 to 3 of the [module doc](self): nothing in the process changes.
fn probed(run: &RunStart) -> Result<LandlockFloor, Probed> {
    if STARTUP_SNAPSHOT.is_none() {
        return Err(Probed::Unboxed(Unboxed::NoSnapshot));
    }
    if matches!(run.grant, RunGrant::All) {
        return Err(Probed::Refused(BoxStartError::Unconfined {
            cli_args: run.cli_args.clone(),
            node_gro: run.node_gro(),
        }));
    }
    let floor = probe_floor().map_err(|error| {
        let kernel = KernelLandlock::from_floor_error(&error);
        kernel.map_or_else(
            || Probed::Refused(BoxStartError::Confine(error)),
            |kernel| Probed::Unboxed(Unboxed::Floor(kernel)),
        )
    })?;
    check_stdio().map_err(|error| Probed::Refused(BoxStartError::Confine(error)))?;
    Ok(floor)
}

/// The run, boxed: what its thread takes.
struct Boxed {
    /// The box, up.
    confined: RunConfined,
    /// The run's options, read once the environment was set.
    options: gro_runtime::RuntimeOptions,
    /// The pins of the programs it grants, which the box grants too.
    pins: RunPins,
    /// The rules its programs' boxes are built from, for a run that may
    /// start a program.
    programs: Option<ProgramRules>,
    /// The note it prints when it fails after a tool did ([`walls_note`]).
    walls: String,
    /// The entry it runs.
    entry: BoxedEntry,
}

/// The entry a run in its box runs.
enum BoxedEntry {
    /// A command of Gro's generated entry's text, with where the box gives
    /// Vitest its module cache (`BoxPlan::vitest_module_cache`).
    Generated(String),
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

/// Steps 4 to 13 of the [module doc](self), from the probed `floor`, with the
/// packages the project's policy file accepts.
///
/// # Errors
///
/// Returns the step's failure that stopped the run, a directory a grant
/// flag lists that isn't one ([`CliError::NoDir`]) among them, or that the
/// thread reading the entry's import graph panicked.
fn boxed(
    run: &RunStart,
    packages: &[AcceptedPackage],
    floor: LandlockFloor,
    environment: &ProcessEnvironment,
) -> Result<Boxed, Stopped> {
    let closed = RunClosed::close_inherited(floor).map_err(BoxStartError::Step)?;
    phases::open();
    // a run that starts no program takes no namespace of its own
    let networked = if grants_programs(&run.grant, &run.dirs) {
        closed.enter_network().map_err(BoxStartError::Step)?
    } else {
        closed.host_network()
    };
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
    let check = if run.is_file() {
        DirCheck::Noted
    } else {
        DirCheck::Project(&run.root)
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
    // reads nothing of that directory
    let entry = match &run.entry {
        StartEntry::File(entry) => Ok(prepared(entry, &authority, spec.conditions)?),
        StartEntry::Generated {
            home,
            version,
            node_gro,
            listed_task,
            ..
        } => Err((home, version, *node_gro, listed_task)),
    };
    let inputs = box_inputs(
        run,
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
    phases::mark(Phase::Plan);
    if let Some(note) = plan.note(|flags| {
        // `gro run`'s file starts no program a pasted flag would name
        (!run.is_file())
            .then(|| binary_command_with(&run.cli_args, &run.grant_flags, flags))
            .flatten()
    }) {
        stderr_line(escape_controls(&note));
    }
    if let Some(linked) = plan.node_modules_link() {
        let read = linked_read_root(linked).map_err(|source| BoxStartError::LinkedNodeModules {
            path: linked.to_owned(),
            source,
        })?;
        granted
            .dirs
            .fs
            .read
            // granted as the link's own path, which a path through it
            // names, its directory the link's target
            .entry(run.root.join("node_modules"))
            .or_insert(read);
    }
    let private = if plan.private_temp() {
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
            let holder = TempHolder::of(from, &rule, &plan);
            return Err(BoxStartError::TempHeldByRule {
                path: temp_path,
                rule,
                holder,
                variable: temp_variable,
            }
            .into());
        }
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
    let mut confined = hardened
        .prepare(&plan, private)
        .map_err(BoxStartError::Rule)?
        .confine()
        .map_err(BoxStartError::Confine)?;
    phases::mark(Phase::Confine);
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
    if let RunNetwork::InetRefused { cause, .. } = confined.network() {
        let binds = if run.is_file() {
            "a program that binds 127.0.0.1 fails"
        } else {
            "tests that bind 127.0.0.1 fail"
        };
        stderr_line(format_args!(
            "note: no network namespace here ({cause}), so the box refuses every internet socket \
             in its place: {binds}"
        ));
    }
    let walls = walls_note(run, &wall_rules(&confined), &plan, confined.network());
    let entry = match entry {
        Ok(file) => BoxedEntry::File(Box::new(file)),
        Err((home, version, node_gro, listed_task)) => BoxedEntry::Generated(main_entry(
            home.as_deref(),
            version,
            plan.vitest_module_cache().as_deref(),
            node_gro,
            &run.cli_args,
            listed_task.as_ref(),
        )),
    };
    Ok(Boxed {
        confined,
        options,
        pins,
        programs,
        walls,
        entry,
    })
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

/// The realm's read root on `linked`, the real path the box followed a
/// symlinked `node_modules` to, from that one resolution: the directory
/// there, by its identity now, granted as the project's `node_modules`, so
/// reads through it that the box lets through (`fs.real_path`,
/// `fs.open_dir`, Gro's own checks of what a sync made) aren't refused as a
/// symlink leaving the project's root. Read only: a write there is a write
/// flag's.
///
/// Kind: the realm's native fs boundary, widened to what the kernel box
/// already lets the run read (adversary: a committed `node_modules ->
/// ../victim/node_modules`; asset: that checkout), so it grants code in
/// the run nothing the box doesn't.
///
/// # Errors
///
/// Returns why the directory can't be looked at.
fn linked_read_root(linked: &Path) -> std::io::Result<GrantedDir> {
    let metadata = std::fs::metadata(linked)?;
    Ok(GrantedDir {
        real: linked.to_owned(),
        id: FileId::of(&metadata),
    })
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

/// The box's inputs for `run`: what its front end handed over,
/// `resolved`, the directories the run's flags resolved to, of which the
/// grant flags' own widen the box, `run_writes`, those `--allow-run-write=`
/// lists, each joined to the program the pre-pass resolved its name to,
/// `pins`, the programs the run pinned, and the variables git's home
/// config is found by, read from `environment`, whose files the box reads
/// for a run that may start git ([`RunStart::may_start_git`]). `programs` names each file
/// once, and `flag_programs` says whether `--allow-run=` grants a program
/// the closure holds no policy for.
pub fn box_inputs(
    run: &RunStart,
    resolved: &[GrantedFlagDir],
    run_writes: &[RunWriteDir],
    pins: &RunPins,
    environment: &impl Environment,
) -> BoxInputs {
    let listed = |dir: &GrantedFlagDir| flag_list(&run.flag_dirs, dir.flag).contains(&dir.dir);
    let path = |name: &str| environment.var(name).map(PathBuf::from);
    BoxInputs {
        root: run.root.clone(),
        unbounded: run.is_unbounded(),
        unconfined: matches!(run.grant, RunGrant::All),
        writes_root: run.writes_root,
        tools: run.tools.clone(),
        spawns: grants_programs(&run.grant, &run.dirs),
        declared: run.declared.clone(),
        programs: pins.files(),
        flag_programs: match &run.grant {
            RunGrant::Named { run: names, .. } => {
                names.iter().any(|name| !run.programs.contains_key(name))
            }
            RunGrant::All => false,
        },
        flags: resolved.iter().filter(|dir| listed(dir)).cloned().collect(),
        run_writes: run_write_grants(run, run_writes),
        temp: matches!(run.grant, RunGrant::Named { temp: true, .. }),
        home: path("HOME"),
        xdg_config_home: path("XDG_CONFIG_HOME"),
        git_config_global: path("GIT_CONFIG_GLOBAL"),
        git: run.may_start_git(),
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

/// A rule of the run's box as its messages read it: its path, why it's
/// there, and whether it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WallRule {
    /// Its absolute path when it opened.
    path: PathBuf,
    /// Why it's there.
    source: RuleSource,
    /// Whether it grants writing.
    writes: bool,
}

/// `confined`'s rules, as its messages read them.
fn wall_rules(confined: &RunConfined) -> Vec<WallRule> {
    confined
        .rules()
        .iter()
        .map(|rule| WallRule {
            path: rule.path().to_owned(),
            source: rule.source(),
            writes: rule.rights().writes(),
        })
        .collect()
}

/// `path` as a message names it: beneath `root` where it's there, else
/// whole, escaped.
fn shown(root: &Path, path: &Path) -> String {
    let shown = path.strip_prefix(root).unwrap_or(path);
    escape_controls(&shown.to_string_lossy()).into_owned()
}

/// The top-level entries the box writes, summarized.
const ENTRIES: &str = "the top-level entries the project had as it started (but .git, \
                       node_modules, the dot-entries, symlinks, hard-linked files, \
                       gro.policy.json)";

/// Where `rules`, a box's for the project at `root`, let gro's own code
/// write, through the fs host module, as a clause: `write only to <a>, <b>,
/// and <c>`, or `write nothing`. The top-level entries the box writes are
/// summarized, counted only when gro's code writes the root, `writes_root`;
/// the tool and flag directories are named, then the run's private
/// directory; what the box grants programs alone is left out.
fn writes_clause(root: &Path, rules: &[WallRule], writes_root: bool) -> String {
    let writing = || rules.iter().filter(|rule| rule.writes);
    let mut named = Vec::new();
    if writes_root && writing().any(|rule| rule.source == RuleSource::Entry) {
        named.push(ENTRIES.to_owned());
    }
    named.extend(
        writing()
            .filter(|rule| matches!(rule.source, RuleSource::ToolDir(_) | RuleSource::Flag(_)))
            .map(|rule| shown(root, &rule.path)),
    );
    if writing().any(|rule| rule.source == RuleSource::PrivateTemp) {
        named.push("a temporary directory of the run's".to_owned());
    }
    if named.is_empty() {
        "write nothing".to_owned()
    } else {
        format!("write only to {}", prose_list(&named, Conjunction::And))
    }
}

/// Where `rules`, a box's for the project at `root`, let the tools write,
/// each in a box of its own, as a clause: a temporary directory of each
/// one's own, then each program's own directories, by `plan`'s write sets
/// (`BoxPlan::writes_by_name`): the tool directories its table entry names
/// that the box made, the top-level entries summarized for one whose
/// `--allow-run-write=` names the root, and what that flag names for it.
/// A program of the grants table is named as the table names it, one only
/// `--allow-run-write=` names as the flag first names it, and a program
/// that writes nothing of the project is left out. What `--allow-write=`
/// names is left out, as no tool writes it.
fn tools_writes_clause(root: &Path, rules: &[WallRule], plan: &BoxPlan) -> String {
    let writing = || rules.iter().filter(|rule| rule.writes);
    let mut own: Vec<(String, Vec<String>)> = Vec::new();
    for (program, writes) in plan.writes_by_name() {
        let named = plan.tools().get(&program).map_or_else(
            || {
                writes
                    .run_write
                    .and_then(|index| plan.run_write(index))
                    .and_then(|grant| grant.dirs.first())
                    .map(|dir| dir.named.clone())
            },
            |tool| Some(tool.name.clone()),
        );
        let Some(named) = named else {
            continue;
        };
        let mut dirs: Vec<String> = writing()
            .filter(|rule| {
                matches!(rule.source, RuleSource::ToolDir(dir) if writes.tool_dirs.contains(dir))
            })
            .map(|rule| shown(root, &rule.path))
            .collect();
        if writes.root && writing().any(|rule| rule.source == RuleSource::Entry) {
            dirs.push(ENTRIES.to_owned());
        }
        if let Some(index) = writes.run_write {
            dirs.extend(
                writing()
                    .filter(|rule| rule.source == RuleSource::RunWrite(index))
                    .map(|rule| shown(root, &rule.path)),
            );
        }
        // a directory the flag names that's also one of its tool directories
        // is named once
        let mut seen = BTreeSet::new();
        dirs.retain(|dir| seen.insert(dir.clone()));
        if !dirs.is_empty() {
            own.push((escape_controls(&named).into_owned(), dirs));
        }
    }
    own.sort();
    let temp = writing().any(|rule| rule.source == RuleSource::PrivateTemp);
    let own = (!own.is_empty()).then(|| {
        let each: Vec<String> = own
            .iter()
            .map(|(name, dirs)| format!("{name}: {}", dirs.join(", ")))
            .collect();
        format!("their own directories ({})", each.join("; "))
    });
    match (temp, own) {
        (true, Some(own)) => {
            format!("write only to a temporary directory of their own and to {own}")
        }
        (true, None) => "write only to a temporary directory of their own".to_owned(),
        (false, Some(own)) => format!("write only to {own}"),
        (false, None) => "write nothing".to_owned(),
    }
}

/// What stays read-only to gro's own code in the project at `root` under
/// `rules`, though a run's grants may write it, as a clause: `.git` but
/// where a write rule of the realm's covers it, `node_modules` (but its
/// tool directories, where any is there) but where such a rule covers it,
/// the other dot-entries (than those named writable), the policy file where
/// `policy` says the box left it out of the entries gro's own code writes,
/// and a new top-level entry. A rule `--allow-run-write=` makes is a
/// program's, never the realm's, so it covers nothing here.
fn read_only_clause(root: &Path, rules: &[WallRule], policy: bool) -> String {
    // a write rule covering `path`: on it or on a directory holding it
    let covered = |path: &Path| {
        rules
            .iter()
            .filter(|rule| {
                rule.writes
                    && !matches!(
                        rule.source,
                        RuleSource::ToolDir(_) | RuleSource::RunWrite(_)
                    )
            })
            .any(|rule| path.starts_with(&rule.path))
    };
    let node_modules: Vec<PathBuf> = std::iter::once(root.join("node_modules"))
        .chain(
            rules
                .iter()
                .filter(|rule| rule.source == RuleSource::NodeModules && !rule.writes)
                .map(|rule| rule.path.clone()),
        )
        .collect();
    let mut kept = Vec::new();
    if !covered(&root.join(".git")) {
        kept.push(".git".to_owned());
    }
    if !node_modules.iter().any(|path| covered(path)) {
        let tools = rules
            .iter()
            .any(|rule| matches!(rule.source, RuleSource::ToolDir(dir) if dir.in_node_modules()));
        kept.push(if tools {
            "node_modules but its tool directories".to_owned()
        } else {
            "node_modules".to_owned()
        });
    }
    kept.push("the other dot-entries".to_owned());
    if policy {
        kept.push(POLICY_FILE.to_owned());
    }
    kept.push("a new top-level entry".to_owned());
    format!("{} stay read-only", prose_list(&kept, Conjunction::And))
}

/// What a write through the fs host module that the kernel refuses gains,
/// in `run`, boxed by `rules` ([`gro_runtime::DeniedWriteCause`]), whose
/// own code writes the project's root when `writes_root` says so, its box
/// leaving the project's policy file out of those entries when
/// `policy_skipped` does: where the box lets gro's own code write and what
/// stays read-only, added only to the refusal of a path no write rule
/// holds, and those rules' paths, every rule that writes among them, a
/// program's too, since the kernel lets the run write beneath each.
///
/// Kind: a review signal; the box is the wall.
fn denied_write_cause(
    run: &RunStart,
    rules: &[WallRule],
    writes_root: bool,
    policy_skipped: bool,
) -> DeniedWriteCause {
    let cause = format!(
        "the run's kernel box lets {} {}; {}",
        run.named(),
        writes_clause(&run.root, rules, writes_root),
        read_only_clause(&run.root, rules, writes_root && policy_skipped)
    );
    let writable = rules
        .iter()
        .filter(|rule| rule.writes)
        .map(|rule| rule.path.clone())
        .collect();
    DeniedWriteCause { cause, writable }
}

/// The note a run boxed by `rules`, in `network`, prints when it failed and
/// a tool it started ended other than by exiting 0, by no signal of the
/// run's, which may be a wall the tool met: what each tool's box, nested in
/// the run's, lets it reach and write, each program's own directories by
/// `plan`'s write sets, and which flag widens what,
/// naming the programs the command may start, and leaving
/// `--allow-run-write=` out where it may start none by a name.
///
/// Kind: a review signal the run's code can print as well, and set off by
/// starting a program that fails.
fn walls_note(run: &RunStart, rules: &[WallRule], plan: &BoxPlan, network: &RunNetwork) -> String {
    // in the run's own namespace a socket is made and finds no route, and
    // a host name finds no resolver, which a tool's lookup reports first;
    // in the host's, the denylist refuses the socket itself, with `EPERM`,
    // which a lookup reports as no resolver too
    let (network, unreachable) = match network {
        RunNetwork::Namespace => (
            "reach no network but the run's own loopback",
            ", or finds no network (ENETUNREACH, or EAI_AGAIN for a host name)",
        ),
        RunNetwork::InetRefused { .. } | RunNetwork::Host => (
            "reach no network",
            ", or finds no network (EAI_AGAIN for a host name)",
        ),
    };
    let names: Vec<String> = run
        .may_start
        .iter()
        .map(|name| escape_controls(name).into_owned())
        .collect();
    // a program found beneath an exec root has no name the flag takes, so
    // a run that may start no other names none
    let run_write = if names.is_empty() {
        String::new()
    } else {
        format!(
            "--allow-run-write=<program>:<dirs> lets one of them ({}) write more, ",
            prose_list(&names, Conjunction::Or)
        )
    };
    let (tools, tool, writer) = if run.is_file() {
        ("programs", "program", "the run's modules write")
    } else {
        ("tools", "tool", "Gro's own code writes")
    };
    format!(
        "note: {}'s {tools} each ran in a kernel box of their own inside the run's, which lets \
         them {network}, {}, and {}: a {tool} that hits a wall fails with EACCES, EXDEV, EPERM, \
         or ENOSYS{unreachable}; {run_write}--allow-read=, --allow-run=, and --allow-run-in= \
         widen every box, and --allow-write= widens only what {writer}",
        run.named(),
        tools_writes_clause(&run.root, rules, plan),
        tools_runs_clause(rules)
    )
}

/// What the programs of a run boxed by `rules` may execute, as a clause:
/// the system's programs and the run's pinned ones always, then what
/// `node_modules` (or a linked package), their temporary directories, and
/// the directories `--allow-run-in=` names hold, each where a rule is.
fn tools_runs_clause(rules: &[WallRule]) -> String {
    let has = |wanted: fn(&RuleSource) -> bool| rules.iter().any(|rule| wanted(&rule.source));
    let mut holding = Vec::new();
    let mut plural = false;
    if has(|source| matches!(source, RuleSource::NodeModules | RuleSource::Linked)) {
        holding.push("node_modules");
    }
    if has(|source| *source == RuleSource::PrivateTemp) {
        holding.push("their temporary directory");
    }
    if has(|source| *source == RuleSource::Flag(DirFlag::RunIn)) {
        holding.push("the directories --allow-run-in= names");
        plural = true;
    }
    if holding.is_empty() {
        return "run only the system's programs and the programs the run grants".to_owned();
    }
    let verb = if plural || holding.len() > 1 {
        "hold"
    } else {
        "holds"
    };
    format!(
        "run only the system's programs, the programs the run grants, and what {} {verb}",
        prose_list(&holding, Conjunction::And)
    )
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
        programs,
        walls,
        entry,
    } = boxed;
    let root = run.root.clone();
    let cwd = run.cwd.clone();
    let gro_checkout = run.gro_checkout();
    // a command of Gro's names the Node gro for a Node built-in, and `gro
    // run` the flag naming an entry's own directory with no project
    let ending = match &entry {
        BoxedEntry::Generated(_) => Ending {
            node_hint: Some(node_builtin_hint(run.node_gro(), &run.cli_args)),
            entry_dir: None,
            walls: Some(walls),
        },
        BoxedEntry::File(file) => Ending {
            node_hint: None,
            entry_dir: entry_dir_flag(file.entry(), &run.cwd),
            walls: Some(walls),
        },
    };
    let diffs_policy = matches!(
        run.entry,
        StartEntry::Generated {
            policy_step: PolicyStep::Diff,
            ..
        }
    );
    let ran = on_sized_thread(BINARY_NAME.to_owned(), move || {
        if diffs_policy && let Some(code) = policy_step(run, &packages, &parsed) {
            return code;
        }
        let started = init_run_engine(confined, &EngineOptions::default())
            .map_err(CliError::Engine)
            .map(|engine| {
                phases::mark(Phase::Engine);
                match entry {
                    BoxedEntry::Generated(source) => gro_runtime::run_generated(
                        engine,
                        &options,
                        &GeneratedEntry {
                            source,
                            root,
                            gro_checkout,
                            parsed,
                        },
                        pins,
                        programs,
                        &cwd,
                    ),
                    BoxedEntry::File(file) => {
                        gro_runtime::run_file(engine, &options, *file, pins, programs, &cwd)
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
/// `packages` these are, against what gro runs from `run`'s project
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
    packages: &[AcceptedPackage],
    parsed: &ParsedPackages,
) -> Option<u8> {
    let checked = check_policy(
        &run.root,
        &run.policy_file,
        packages,
        run.gro_checkout(),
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
mod tests;
