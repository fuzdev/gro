//! The verb's pre-pass: what a command line of Gro's does on gro,
//! decided before any thread starts and before any JS runs.
//!
//! [`plan`] reads the command line, the values the caller read from the
//! process ([`VerbInputs`]), and the project at the working directory
//! through [`ProjectReads`], and decides, in this order:
//!
//! 1. `GRO_FALLBACK`'s policy ([`FallbackPolicy`]), refused before anything
//!    else when it names none;
//! 2. the grant flags split off ([`split_grant_flags`]), but for `-A`
//!    before the command word, refused once the project is read, naming
//!    its Node gro ([`VerbError::AllBeforeCommand`]);
//! 3. the project's root, the working directory, which must hold a
//!    `package.json` that isn't a type marker, and the Gro it installed,
//!    which with its name gives its Node gro ([`NodeGro`]); then a command
//!    word that names no builtin is refused where the project has no Node
//!    gro ([`VerbError::NoBuiltin`]), since Gro's CLI, which refuses it
//!    with its hints, needs peers such a project may not install;
//! 4. the command's closure (`gro_runtime::verb::closure`), where for `gro
//!    task <path>` the project's policy file is read first, refused when it
//!    doesn't take it ([`VerbError::Policy`]), and a task it lists, matched by
//!    its path as the Node gro names it (`to_task_path`), runs under its
//!    entry's closure (`task_closure`) ([`ListedTask`]), one it doesn't list on
//!    the Node gro ([`UnlistedTask`]); and why it runs
//!    on the Node gro, if it does ([`fallback_reasons`]), with the project's
//!    installed Gro: a fallback the policy refuses is refused, or first a
//!    misplaced list flag with no `=` ([`refuse_bare_list_flag`]), one with no
//!    Node gro to run is too, and any other is the plan
//!    ([`VerbPlan::Fallback`]) on the Gro the project installed, or in
//!    Gro's own checkout, which installs none, on the checkout's own build
//!    ([`FallbackGro`]), but for a command line that asks a builtin
//!    for its help alone (`asks_help`) and falls back only for reasons
//!    that don't change what printing it runs
//!    ([`FallbackReason::is_moot_for_help`]), which runs on gro under the
//!    CLI's row alone (`cli_row_closure`), reading the project and writing
//!    nothing, since Node prints the help from the builtin's `Args` and
//!    runs none of it, an install included;
//! 5. else a forwarded section that turns off the check of a builtin an
//!    invoke marked `check` runs is refused
//!    ([`VerbError::CheckTurnedOff`]), since the closure holds that builtin
//!    to its reads where Node runs it writing;
//! 6. else the run's grants, the closure's unioned with the flags', each
//!    flag's list checked as `gro run` checks its own ([`to_run_grant`]),
//!    `--allow-run-env=` refused where no flag grants a program
//!    ([`VerbError::RunEnvNoProgram`]), each closure program granted by the
//!    table's policy under the name Gro's TS asks for it by
//!    ([`table_programs`]), each program
//!    `--allow-run-write=` names resolved to one the run grants
//!    ([`resolve_run_writes`]), and what the entry names beside the box's
//!    plan (`HOME` and gro's version); then the project's policy file, read
//!    once for the run where step 4 didn't, refused when it doesn't take it,
//!    which the run carries, with whether it diffs that file before its
//!    entry runs, `gro check` unless `--no-policy_diff` ([`diffs_policy`]):
//!    [`VerbPlan::Run`]. A fallback reads none but `gro task <path>`'s.
//!
//! A flag's list is checked only for a run: a fallback passes the command
//! line to the Node gro as written, which takes the flags and warns.
//!
//! Kinds: the grants a run gets are a boundary, held natively from the
//! run's first module, computed before any project code runs (the closure's
//! module doc names the adversary and the asset), whose bound is their
//! union with the flags, which the command line chose, and for a listed task
//! its entry chose; the root check and
//! the refusal of a table [`table_programs`] can't read are guardrails
//! against a mistake and against gro's own drift, and so is the refusal of a
//! forwarded section turning a check off, which keeps the command from
//! failing at its first write where Node writes (the closure's reads bound
//! it either way); `GRO_FALLBACK`'s policy is
//! [`FallbackPolicy`]'s. Each message naming the project's Node gro is a
//! review signal, spelled by [`NodeGro`] from what the project's files say.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use gro_runtime::confine::plan::ToolWrites;
use gro_runtime::confine::tool_dirs::ToolDir;
use gro_runtime::policy::{Policy, PolicyError};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{GRO_PACKAGE, InstalledPackage, ProjectPackage, ResolveErrorKind};
use gro_runtime::verb::closure::{
    CommandClosure, RUN_TASK_NAME, TASK_VERB, asks_help, cli_row_closure, command_closure,
    command_word, diffs_policy, is_task_path_input, project_task_path, task_closure, to_task_path,
};
use gro_runtime::verb::table::{BuiltinGrantsTable, BuiltinProgramGrant, PassEnv};
use gro_runtime::{
    BINARY_NAME, CHECKOUT_GRO, EnvPattern, INSTALLED_GRO, PassEnvGrant, ProgramGrant,
};
use serde::Serialize;
use thiserror::Error;

use super::entry::BinaryMainPlan;
use super::fallback::{
    FallbackPolicy, FallbackPolicyError, FallbackReason, GRO_FALLBACK, UnlistedTask,
    fallback_reasons,
};
use super::grant_flags::{GrantFlagsError, bare_list_flag, split_grant_flags, to_run_grant};
use crate::cli::{NamedGrant, RunGrant, run_env_without_run};
use crate::print::{escape_controls, quote_argument, shell_quote};
use crate::run::is_production;
use crate::start::RunStart;
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// The directory a project's own installs are found in, which a `local`
/// program of the grants table is named under, as Gro's TS names it
/// (`to_local_cli_path`).
const LOCAL_BIN_DIR: &str = "node_modules/.bin";

/// What [`plan`] takes from the process, read once by the caller.
#[derive(Debug, Clone, Copy)]
pub struct VerbInputs<'a> {
    /// The args after the binary's own path, the command word first.
    pub cli_args: &'a [String],
    /// `GRO_FALLBACK`, if it's set.
    pub fallback: Option<&'a OsStr>,
    /// `NODE_ENV`, if it's set.
    pub node_env: Option<&'a OsStr>,
    /// `HOME`, if it's set.
    pub home: Option<&'a OsStr>,
    /// `PUBLIC_LOG_LEVEL`, if it's set.
    pub log_level: Option<&'a OsStr>,
    /// `gro`'s version, which the project's installed Gro must be to
    /// run on gro.
    pub binary_version: &'a str,
    /// The working directory, a real path: the project's root.
    pub root: &'a Path,
}

/// The project's files [`plan`] reads, the root's `package.json` and the
/// Gro it installed, from the disk or a test's.
pub trait ProjectReads {
    /// The root's `package.json`, `None` when there's none.
    ///
    /// # Errors
    ///
    /// Returns why it can't be read, as resolution names it.
    fn package(&self) -> Result<Option<ProjectPackage>, ResolveErrorKind>;

    /// The Gro the project installed, `None` when it installed none.
    ///
    /// # Errors
    ///
    /// Returns why it can't be read, as resolution names it.
    fn installed_gro(&self) -> Result<Option<InstalledPackage>, ResolveErrorKind>;

    /// The project's policy file, parsed, none listed where there's none.
    ///
    /// # Errors
    ///
    /// Returns why a file that's there is refused.
    fn policy(&self) -> Result<Policy, PolicyError>;
}

/// A project task the policy file lists, which runs on gro under its
/// entry's closure, serialized into `binary_main`'s plan as its
/// `listed_task` (`super::entry::BinaryMainPlan`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedTask {
    /// Its path, relative to the project's root, its entry's key.
    pub entry: String,
    /// The builtins its entry lists, which it may invoke.
    pub invokes: Vec<String>,
}

/// What a command line does on gro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerbPlan {
    /// It runs on gro.
    Run(Box<RunStart<CommandStart>>),
    /// It runs on the project's Node gro.
    Fallback(VerbFallback),
}

/// What a command's run on gro hands its start in the box beside what
/// every start does ([`RunStart`], whose working directory is the
/// project's root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandStart {
    /// The command line as written, its grant flags in place, which a
    /// fallback to the project's Node gro runs ([`floor_fallback`]).
    pub written: Vec<String>,
    /// The grant flags, as written, in order, for a message that names
    /// the whole command again.
    pub grant_flags: Vec<String>,
    /// Whether the closure writes the project's root, its check mode's
    /// writes dropped.
    pub writes_root: bool,
    /// The programs of the grants table the closure grants that write tool
    /// directories, by the name the run grants each as
    /// (`node_modules/.bin/vitest`), each with its table name and its
    /// `write`.
    pub tools: BTreeMap<String, ToolWrites>,
    /// The packages the project's `package.json` declares in
    /// `dependencies` or `devDependencies`, by name.
    pub declared: BTreeSet<String>,
    /// The policy of each program the closure grants, by the name it's
    /// granted as; a program only a flag grants is in none.
    pub programs: BTreeMap<String, ProgramGrant>,
    /// The Gro the project installed, at gro's version, if it
    /// installed one: what runs in gro's place on a host that can't
    /// hold the box ([`floor_fallback`]).
    pub gro: Option<InstalledPackage>,
    /// Whether the project is Gro's own checkout, which the entry's roots
    /// say.
    pub gro_checkout: bool,
    /// `HOME`, if it's set, which `binary_main`'s plan names
    /// (`super::entry::BinaryMainPlan`).
    pub home: Option<String>,
    /// `PUBLIC_LOG_LEVEL`, if it's set, which the entry names as it was
    /// read, for Gro's CLI to parse.
    pub log_level: Option<String>,
    /// `gro`'s version, which the entry names.
    pub version: String,
    /// The project task it runs, when the policy file lists it, which the
    /// entry names.
    pub listed_task: Option<ListedTask>,
    /// Whether it diffs the policy file before its entry runs: `gro check`
    /// unless `--no-policy_diff` ([`diffs_policy`]).
    pub policy_step: PolicyStep,
}

impl CommandStart {
    /// The project's Node gro, which a message names.
    pub const fn node_gro(&self) -> NodeGro {
        NodeGro::of(self.gro_checkout, self.gro.is_some())
    }

    /// The listed task whose entry a refusal sending the run to the Node
    /// gro says to drop, since `gro task` then falls back to the Node gro:
    /// none for any other command, or where the project has no Node gro,
    /// whose fallback would be refused.
    pub fn unlisted_fallback(&self) -> Option<&ListedTask> {
        self.listed_task
            .as_ref()
            .filter(|_| !matches!(self.node_gro(), NodeGro::Absent))
    }

    /// `binary_main`'s plan for the command line `cli_args`, its grant flags
    /// split off, its Vitest module cache none until the box's plan says
    /// where it is ([`BinaryMainPlan::with_vitest_module_cache`]).
    pub fn binary_main_plan<'a>(&'a self, cli_args: &[String]) -> BinaryMainPlan<'a> {
        BinaryMainPlan {
            home: self.home.as_deref(),
            log_level: self.log_level.as_deref(),
            version: &self.version,
            cli_name: BINARY_NAME,
            command_line: command_line(command_of(cli_args).as_deref()),
            grant_flags: &self.grant_flags,
            node_command: self.node_gro().command(cli_args),
            vitest_module_cache: None,
            diffs_policy: self.policy_step == PolicyStep::Diff,
            listed_task: self.listed_task.as_ref(),
        }
    }
}

/// Whether a command's run diffs the project's policy file before its entry
/// runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyStep {
    /// It does: `gro check` unless `--no-policy_diff`.
    Diff,
    /// It doesn't.
    Skip,
}

/// A command's run on the project's Node gro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbFallback {
    /// The command word, none for the listing.
    pub command: Option<String>,
    /// Why, each once, in the order [`fallback_reasons`] gives.
    pub reasons: Vec<FallbackReason>,
    /// The Node gro that runs it.
    pub gro: FallbackGro,
}

/// The Node gro a fallback runs, which [`NodeGro`] names in a message:
/// the Gro the project installed, or, in Gro's own checkout, which installs
/// none, the checkout's own build.
///
/// Kind: which one runs is the project's files' to say, as the Node gro
/// picks one; either runs the project's code unconfined, so it bounds
/// nothing, and the fallback's line naming it is a review signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackGro {
    /// The Gro the project installed.
    Installed(InstalledPackage),
    /// Gro's own checkout, whose root this is: its build in `dist/`, which
    /// is the checkout's own version, so no version mismatch applies.
    Checkout(PathBuf),
}

impl FallbackGro {
    /// The Node gro the project at `root` has, the Gro it `installed`
    /// first, then Gro's own checkout's build when `gro_checkout`; none
    /// for any other.
    fn of(installed: Option<InstalledPackage>, gro_checkout: bool, root: &Path) -> Option<Self> {
        match (installed, gro_checkout) {
            (Some(installed), _) => Some(Self::Installed(installed)),
            (None, true) => Some(Self::Checkout(root.to_owned())),
            (None, false) => None,
        }
    }

    /// The directory of its build's modules, which holds `invoke.js` and `loader.js`.
    pub fn dist(&self) -> PathBuf {
        match self {
            Self::Installed(installed) => installed.root.join("dist/src"),
            Self::Checkout(root) => root.join("dist/src"),
        }
    }
}

/// Why a command line can't run, on gro or the Node gro, before
/// anything runs.
#[derive(Debug, Error)]
pub enum VerbError {
    /// `GRO_FALLBACK` names no policy.
    #[error(transparent)]
    FallbackPolicy(#[from] FallbackPolicyError),
    /// The grant flags are refused.
    #[error(transparent)]
    GrantFlags(#[from] GrantFlagsError),
    /// `-A` before the command word of a command gro runs in its
    /// box, refused with the spelling that runs it unconfined.
    #[error("{refused}: {}", unconfined_spelling(*.node_gro, .cli_args))]
    AllBeforeCommand {
        /// The refusal of the flag.
        refused: GrantFlagsError,
        /// The command line without the grant flags before the command
        /// word.
        cli_args: Vec<String>,
        /// The project's Node gro.
        node_gro: NodeGro,
    },
    /// The working directory holds no `package.json`.
    #[error(
        "{} runs the project at the working directory, and {} holds no package.json{}",
        command_line(.command.as_deref()),
        escape_controls(&.root.to_string_lossy()),
        help_pointer(.command.as_deref())
    )]
    NoPackageJson {
        /// The command word, none for the listing.
        command: Option<String>,
        /// The working directory.
        root: PathBuf,
    },
    /// The working directory's `package.json` only marks a module type.
    #[error(
        "{} runs the project at the working directory, and {} only marks a module type, as no \
         project's package.json does",
        command_line(.command.as_deref()),
        escape_controls(&.path.to_string_lossy())
    )]
    TypeMarker {
        /// The command word, none for the listing.
        command: Option<String>,
        /// The `package.json`.
        path: PathBuf,
    },
    /// The working directory's `package.json`, or the installed Gro's,
    /// can't be read.
    #[error("{} can't read the project: {}", command_line(.command.as_deref()), escape_controls(&.kind.to_string()))]
    Project {
        /// The command word, none for the listing.
        command: Option<String>,
        /// Why, as resolution names it.
        kind: ResolveErrorKind,
    },
    /// The command word names no builtin, in a project that installs no Gro,
    /// so no other version of Gro's could have it.
    #[error(
        "no builtin `{}`; the builtins are {}. A project's task runs by its path, like \
         `{BINARY_NAME} {TASK_VERB} src/lib/foo.task.ts`, once gro.policy.json lists it or the \
         project installs {GRO_PACKAGE}",
        escape_controls(.name),
        .builtins.join(", ")
    )]
    NoBuiltin {
        /// The command word.
        name: String,
        /// The builtins, by name.
        builtins: Vec<String>,
    },
    /// The strict mode, the default, refuses a fallback the project's files
    /// decide.
    #[error(
        "{BINARY_NAME} refuses running the project's Node gro, which its files pick, unless \
         {GRO_FALLBACK}=all: {}. Install {GRO_PACKAGE}@{binary} to run this one, or run {} for \
         the project's, unconfined",
        joined_reasons(.reasons),
        installed_gro_command(.cli_args)
    )]
    Strict {
        /// The command line, its grant flags split off.
        cli_args: Vec<String>,
        /// Why it would run on the Node gro.
        reasons: Vec<FallbackReason>,
        /// `gro`'s version.
        binary: String,
    },
    /// The strict mode, the default, refuses a fallback the host decides.
    #[error("{}", strict_host(.reason, *.node_gro, .cli_args))]
    StrictHost {
        /// The command line, its grant flags split off.
        cli_args: Vec<String>,
        /// Why the box can't go up.
        reason: FallbackReason,
        /// The project's Node gro.
        node_gro: NodeGro,
    },
    /// The command runs on the Node gro, and the project installed none and
    /// isn't Gro's own checkout.
    #[error(
        "{} runs on the Node gro, because {}, and this project installs none: {INSTALL_GRO}",
        command_line(.command.as_deref()),
        joined_reasons(.reasons)
    )]
    NoNodeGro {
        /// The command word, none for the listing.
        command: Option<String>,
        /// Why it would run on the Node gro.
        reasons: Vec<FallbackReason>,
    },
    /// A forwarded section turns off the check of a builtin an invoke
    /// marked `check` runs, a write the command's closure never grants.
    #[error(
        "{} runs {} in check mode, writing no source, and the forwarded {} {} that check off, a \
         write it never grants: run {} for the writes{}",
        command_line(.command.as_deref()),
        prose_list(.builtins, Conjunction::And),
        prose_list(
            &.builtins.iter().map(|name| format!("`-- gro {name}`")).collect::<Vec<_>>(),
            Conjunction::And
        ),
        if .builtins.len() == 1 { "turns" } else { "turn" },
        prose_list(
            &.builtins.iter().map(|name| command_line(Some(name))).collect::<Vec<_>>(),
            Conjunction::And
        ),
        check_turned_off_spelling(*.node_gro, .cli_args)
    )]
    CheckTurnedOff {
        /// The command word.
        command: Option<String>,
        /// The builtins whose check a forwarded section turns off, names
        /// of the grants table's.
        builtins: Vec<String>,
        /// The command line, its grant flags split off.
        cli_args: Vec<String>,
        /// The project's Node gro.
        node_gro: NodeGro,
    },
    /// `--allow-run-env=` on a command whose flags grant no program, by
    /// `--allow-run=` or `--allow-run-in=`, so nothing is passed what it
    /// forwards: a program the closure alone grants takes the table's
    /// policy, which the flag joins only for a program `--allow-run=` names
    /// too ([`table_programs`]). `gro run`'s split refuses it so before
    /// anything is read ([`GrantFlagsError::RunEnvWithoutRun`]).
    #[error("{}", run_env_without_run(&command_line(.command.as_deref())))]
    RunEnvNoProgram {
        /// The command word, none for the listing.
        command: Option<String>,
    },
    /// `--allow-run-write=` names a program the command may start by no
    /// name, the program echoed, escaped: a program's name, never a value.
    #[error(
        "--allow-run-write=… names {}, and {} may start no program{}",
        escape_controls(.program),
        command_line(.command.as_deref()),
        if .may_start.is_empty() {
            String::new()
        } else {
            format!(" by that name: it may start {}", prose_list(.may_start, Conjunction::And))
        }
    )]
    RunWriteNoProgram {
        /// The program, as written.
        program: String,
        /// The command word, none for the listing.
        command: Option<String>,
        /// The names the command may start a program by, sorted, each
        /// escaped.
        may_start: Vec<String>,
    },
    /// `--allow-run-write=` names a program by a plain name that is both
    /// the project's own tool's and one `--allow-run=` grants.
    #[error(
        "--allow-run-write=… could name the project's own {0} or the {0} --allow-run= grants: \
         write {LOCAL_BIN_DIR}/{0} for the project's own; the other takes no directory while \
         both are granted",
        escape_controls(.program)
    )]
    RunWriteAmbiguous {
        /// The program, as written.
        program: String,
    },
    /// The project's policy file is refused, named by its path, escaped:
    /// what it holds is the project's.
    #[error("{}", escape_controls(&.0.to_string()))]
    Policy(#[from] PolicyError),
    /// The grants table can't be read into a run's grants: Gro's own
    /// drift, which its tests hold against.
    #[error("the grants table can't grant `{program}`: {fault}")]
    Table {
        /// The program's name, as granted.
        program: String,
        /// What's wrong.
        fault: TableFault,
    },
}

/// Why the grants table can't grant a program.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TableFault {
    /// Two builtins in one closure grant it by different policies or tool
    /// directories.
    #[error("two builtins in the command's closure grant it by different policies")]
    TwoPolicies,
    /// An `omit_env` beside a `pass_env` that isn't `'all'`, which Gro's TS
    /// types refuse.
    #[error("its omit_env is beside a pass_env that isn't 'all'")]
    OmitBesideList,
    /// A `pass_env` name that names no variable or glob.
    #[error("its pass_env names {0:?}, no variable or PREFIX_* glob")]
    Pattern(String),
}

impl VerbError {
    /// The exit code: [`EXIT_FAILURE`] for a table Gro's own drift made, and
    /// for a name that's no builtin, as Gro's CLI exits for one, else
    /// [`EXIT_USAGE`], since the caller must change the command line, the
    /// environment, or the project.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Table { .. } | Self::NoBuiltin { .. } => EXIT_FAILURE,
            Self::FallbackPolicy(_)
            | Self::GrantFlags(_)
            | Self::AllBeforeCommand { .. }
            | Self::NoPackageJson { .. }
            | Self::TypeMarker { .. }
            | Self::Project { .. }
            | Self::Strict { .. }
            | Self::StrictHost { .. }
            | Self::CheckTurnedOff { .. }
            | Self::RunEnvNoProgram { .. }
            | Self::RunWriteNoProgram { .. }
            | Self::RunWriteAmbiguous { .. }
            | Self::Policy(_)
            | Self::NoNodeGro { .. } => EXIT_USAGE,
        }
    }
}

/// The project's own Node gro, which runs a command of Gro's unconfined,
/// as a message names it, decided by the project's files: the Gro it
/// installed first, as the Node gro picks one.
///
/// Kind: what each message names is a review signal. The project's files
/// decide it, and every spelling runs the project's own code, unconfined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeGro {
    /// The Gro the project installed, `node_modules/.bin/gro`, its real
    /// directory or a link.
    Installed,
    /// Gro's own checkout, its `package.json` naming Gro's package, which
    /// installs none: its Node CLI is its own build's `./dist/src/gro.js`,
    /// named by its path, since a `gro` on `PATH` may be gro itself.
    Checkout,
    /// None: the project installs no Gro and isn't Gro's checkout.
    Absent,
}

impl NodeGro {
    /// The project's, Gro's own checkout when `gro_checkout`, with a Gro
    /// installed when `installed`.
    pub const fn of(gro_checkout: bool, installed: bool) -> Self {
        match (installed, gro_checkout) {
            (true, _) => Self::Installed,
            (false, true) => Self::Checkout,
            (false, false) => Self::Absent,
        }
    }

    /// The program a command names it by, none when there's none.
    pub const fn program(self) -> Option<&'static str> {
        match self {
            Self::Installed => Some(INSTALLED_GRO),
            Self::Checkout => Some(CHECKOUT_GRO),
            Self::Absent => None,
        }
    }

    /// The command that runs the command line `cli_args`, its grant flags
    /// split off, on it, each argument as [`gro_command`] prints it, so a
    /// message names the whole command, a check's `--check` included, and
    /// never another. None when there's none.
    pub fn command(self, cli_args: &[String]) -> Option<String> {
        self.program().map(|program| gro_command(program, cli_args))
    }
}

/// `program` and each of `cli_args` quoted as a shell reads it back but for
/// a control character, which prints escaped ([`shell_quote`]), and for an
/// `--allow-net` list before the first `--`, which prints elided
/// ([`quote_argument`]).
fn gro_command(program: &str, cli_args: &[String]) -> String {
    let forwarded = cli_args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(cli_args.len());
    let (own, forwarded) = cli_args.split_at(forwarded);
    std::iter::once(program.to_owned())
        .chain(own.iter().map(|arg| quote_argument(arg)))
        .chain(forwarded.iter().map(|arg| shell_quote(arg)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The command that runs `cli_args` on the Gro the project installed
/// ([`NodeGro::Installed`]), which a refusal of a version mismatch names.
fn installed_gro_command(cli_args: &[String]) -> String {
    gro_command(INSTALLED_GRO, cli_args)
}

/// What a refusal of `-A` names as the way to run `cli_args` unconfined:
/// the command on `node_gro`, or that the project installs none.
pub fn unconfined_spelling(node_gro: NodeGro, cli_args: &[String]) -> String {
    node_gro.command(cli_args).map_or_else(
        || {
            format!(
                "the Node gro is the unconfined spelling, and this project installs none: \
                 {INSTALL_GRO}"
            )
        },
        |command| format!("the project's Node gro is the unconfined spelling ({command})"),
    )
}

/// What [`VerbError::CheckTurnedOff`] names after the writing commands:
/// `cli_args` on `node_gro`, or that the project installs none.
fn check_turned_off_spelling(node_gro: NodeGro, cli_args: &[String]) -> String {
    node_gro.command(cli_args).map_or_else(
        || {
            format!(
                "; the Node gro runs it unconfined, and this project installs none: \
                 {INSTALL_GRO}"
            )
        },
        |command| format!(", or {command} on the project's Node gro, unconfined"),
    )
}

/// The strict mode's refusal of the fallback the host decides, `reason`,
/// naming `cli_args` on `node_gro`, or with none, the install that, with
/// `GRO_FALLBACK=all`, gives the fallback a Node gro to run.
fn strict_host(reason: &FallbackReason, node_gro: NodeGro, cli_args: &[String]) -> String {
    node_gro.command(cli_args).map_or_else(
        || {
            format!(
                "{BINARY_NAME} refuses running a Node gro, which confines nothing, in the kernel \
                 box's place, unless {GRO_FALLBACK}=all: {reason}, and this project installs \
                 none: {INSTALL_GRO}"
            )
        },
        |command| {
            format!(
                "{BINARY_NAME} refuses running the project's Node gro, which confines nothing, in \
                 the kernel box's place, unless {GRO_FALLBACK}=all: {reason}. Run {command} for \
                 the project's, unconfined"
            )
        },
    )
}

/// The command line `cli_args` on gro with its grant flags
/// `grant_flags` and then `added`, flags already quoted for a shell, right
/// after its command word, every other argument quoted as a shell reads it
/// back but for a character `escape_controls` escapes, which prints escaped
/// ([`shell_quote`]): the whole command a message tells someone to run
/// with flags added, so a paste can't put one where the command reads it
/// as an arg. None with no command word for grant flags to follow.
pub fn binary_command_with(
    cli_args: &[String],
    grant_flags: &[String],
    added: &[String],
) -> Option<String> {
    let (word, rest) = cli_args
        .split_first()
        .filter(|(word, _)| !word.starts_with('-') && !is_task_path_input(word))?;
    Some(
        std::iter::once(BINARY_NAME.to_owned())
            .chain(std::iter::once(shell_quote(word)))
            .chain(grant_flags.iter().map(|flag| shell_quote(flag)))
            .chain(added.iter().cloned())
            .chain(rest.iter().map(|arg| shell_quote(arg)))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The install of Gro a project with no Node gro is told to run.
pub const INSTALL_GRO: &str = "npm i -D @fuzdev/gro";

/// What a refusal adds when there's no command word, the listing, which
/// a bare `gro` runs: a pointer to gro's own commands.
fn help_pointer(command: Option<&str>) -> String {
    command.map_or_else(
        || format!("; {BINARY_NAME} --help lists its own commands"),
        |_| String::new(),
    )
}

/// The command word of `cli_args`, the command line without its grant
/// flags, as the closure reads it: none for the listing, or for a path,
/// which names no command.
pub fn command_of(cli_args: &[String]) -> Option<String> {
    command_word(cli_args).filter(|word| !is_task_path_input(word))
}

/// [`BINARY_NAME`] and the command word, as a message names the command line.
pub fn command_line(command: Option<&str>) -> String {
    format!("{BINARY_NAME}{}", command_suffix(command))
}

/// ` <command>`, escaped, or nothing for the listing.
fn command_suffix(command: Option<&str>) -> String {
    command.map_or_else(String::new, |command| {
        format!(" {}", escape_controls(command))
    })
}

/// `reasons` joined as one clause, `; and ` between them.
pub fn joined_reasons(reasons: &[FallbackReason]) -> String {
    reasons
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; and ")
}

/// What the command line `inputs.cli_args` does on gro, read from
/// `table`, the project's files read through `reads`.
///
/// # Errors
///
/// Returns why it can't run, in the order the module doc lists.
pub fn plan(
    inputs: &VerbInputs<'_>,
    table: &BuiltinGrantsTable,
    reads: &impl ProjectReads,
) -> Result<VerbPlan, VerbError> {
    let policy = FallbackPolicy::read(inputs.fallback)?;
    let split = match split_grant_flags(inputs.cli_args) {
        Ok(split) => split,
        Err(refused) => {
            let Some(cli_args) = refused.all_before_command().map(<[String]>::to_vec) else {
                return Err(refused.into());
            };
            refuse_bare_list_flag(&cli_args)?;
            let project = read_project(inputs.root, reads, command_of(&cli_args))?;
            return Err(VerbError::AllBeforeCommand {
                refused,
                cli_args,
                node_gro: project.node_gro(),
            });
        }
    };
    let command = command_of(&split.cli_args);
    let project = read_project(inputs.root, reads, command.clone())?;
    let node_gro = project.node_gro();
    let Project {
        declared,
        gro_checkout,
        installed,
    } = project;
    if let (Some(name), NodeGro::Absent) = (&command, node_gro)
        // an empty word is no command to Gro's CLI, which lists the builtins
        && !name.is_empty()
        && name != TASK_VERB
        && !table.builtins.contains_key(name)
    {
        return Err(VerbError::NoBuiltin {
            name: name.clone(),
            builtins: table.builtins.keys().cloned().collect(),
        });
    }
    let mut closure = command_closure(table, &split.cli_args);
    let task_path = project_task_path(&split.cli_args);
    let mut policy_file = None;
    let mut listed_task = None;
    let mut unlisted_task = None;
    if let Some(path) = &task_path {
        let policy = reads.policy()?;
        match inputs.root.to_str().map(|root| to_task_path(path, root)) {
            Some(entry) => match policy.task(&entry) {
                Some(task) => {
                    closure = task_closure(table, &task.invokes);
                    listed_task = Some(ListedTask {
                        entry,
                        invokes: task.invokes.clone(),
                    });
                }
                None => unlisted_task = Some(UnlistedTask::of(entry)),
            },
            // no key matches a path relative to a root that isn't UTF-8
            None => unlisted_task = Some(UnlistedTask::Unlistable(path.clone())),
        }
        policy_file = Some(policy);
    }
    let mut reasons = fallback_reasons(&closure, installed.as_ref(), inputs.binary_version);
    if let Some(unlisted) = unlisted_task {
        reasons.push(FallbackReason::ProjectTask(unlisted));
    } else if command.as_deref() == Some(TASK_VERB) && task_path.is_none() {
        reasons.push(FallbackReason::TaskListing);
    }
    reasons.sort();
    // the help runs none of what these reasons would fall back for
    if !reasons.is_empty()
        && reasons.iter().all(FallbackReason::is_moot_for_help)
        && asks_help(&split.cli_args)
    {
        closure = cli_row_closure(table);
        reasons.clear();
    }
    if !reasons.is_empty() {
        if policy.refuses(&reasons) {
            refuse_bare_list_flag(&split.cli_args)?;
            return Err(VerbError::Strict {
                cli_args: split.cli_args,
                reasons,
                binary: inputs.binary_version.to_owned(),
            });
        }
        let Some(gro) = FallbackGro::of(installed, gro_checkout, inputs.root) else {
            return Err(VerbError::NoNodeGro { command, reasons });
        };
        return Ok(VerbPlan::Fallback(VerbFallback {
            command,
            reasons,
            gro,
        }));
    }
    if !closure.check_turned_off.is_empty() {
        return Err(VerbError::CheckTurnedOff {
            command,
            builtins: closure.check_turned_off.into_iter().collect(),
            cli_args: split.cli_args,
            node_gro,
        });
    }
    let (grant, flags) = to_run_grant(&split.grant_flags)?;
    if let RunGrant::Named(NamedGrant { run, run_env, .. }) = &grant
        && !run_env.is_empty()
        && run.is_empty()
        && flags.run_in.is_empty()
    {
        return Err(VerbError::RunEnvNoProgram { command });
    }
    let mut dirs = flags.clone();
    let no_flags = (BTreeSet::new(), BTreeSet::new());
    let (flag_programs, forwards) = match &grant {
        RunGrant::Named(NamedGrant { run, run_env, .. }) => (run, run_env),
        RunGrant::All => (&no_flags.0, &no_flags.1),
    };
    let (programs, tools) = table_programs(&closure, flag_programs, forwards)?;
    let run_writes = resolve_run_writes(
        &closure,
        flag_programs,
        flags.run_write.keys(),
        command.as_deref(),
    )?;
    let may_start = may_start(&closure, flag_programs);
    let grant = match grant {
        RunGrant::All => RunGrant::All,
        RunGrant::Named(NamedGrant {
            mut env,
            temp,
            mut run,
            run_env,
            net,
        }) => {
            env.extend(closure.grants.env.iter().cloned());
            run.extend(programs.keys().cloned());
            RunGrant::Named(NamedGrant {
                env,
                temp,
                net,
                run,
                run_env,
            })
        }
    };
    dirs.read.extend(closure.grants.read.iter().cloned());
    dirs.write.extend(closure.grants.write.iter().cloned());
    let policy_file = match policy_file {
        Some(policy) => policy,
        None => reads.policy()?,
    };
    let home = inputs.home.map(|home| home.to_string_lossy().into_owned());
    // read lossily, as `HOME` is: every level is ASCII, so Gro's CLI
    // refuses a value that wasn't UTF-8 as the replaced text it reads
    let log_level = inputs
        .log_level
        .map(|level| level.to_string_lossy().into_owned());
    let policy_step = if diffs_policy(table, &split.cli_args) {
        PolicyStep::Diff
    } else {
        PolicyStep::Skip
    };
    Ok(VerbPlan::Run(Box::new(RunStart {
        cli_args: split.cli_args,
        root: inputs.root.to_owned(),
        cwd: inputs.root.to_owned(),
        grant,
        dirs,
        flag_dirs: flags,
        run_writes,
        may_start,
        policy,
        policy_file,
        development: !is_production(inputs.node_env),
        front: CommandStart {
            written: inputs.cli_args.to_vec(),
            grant_flags: split.grant_flags,
            writes_root: closure.grants.write.contains(ROOT_DIR),
            tools,
            declared,
            programs,
            gro: installed,
            gro_checkout,
            home,
            log_level,
            version: inputs.binary_version.to_owned(),
            listed_task,
            policy_step,
        },
    })))
}

/// Refuses a misplaced grant flag that takes a list and has no `=` in
/// `cli_args`, the rightly placed ones split off, ahead of a refusal that
/// names that command line on the Node gro: the argument after the flag,
/// which it would print, is likely its list ([`bare_list_flag`]). What's
/// from the first `--` on is forwarded, and what's after `gro run`'s script
/// is the script's, so neither is read.
///
/// # Errors
///
/// Returns [`VerbError::GrantFlags`] for the first such flag.
fn refuse_bare_list_flag(cli_args: &[String]) -> Result<(), VerbError> {
    let mut own: Vec<&String> = cli_args.iter().take_while(|arg| *arg != "--").collect();
    if command_word(cli_args).as_deref() == Some(RUN_TASK_NAME)
        && let Some(word) = own.iter().position(|arg| *arg == RUN_TASK_NAME)
        && let Some(script) = own[word + 1..].iter().position(|arg| !arg.starts_with('-'))
    {
        own.truncate(word + 1 + script);
    }
    bare_list_flag(own).map_or(Ok(()), |refused| Err(refused.into()))
}

/// The project at the working directory, as [`plan`] reads it.
struct Project {
    /// The packages its `package.json` declares in `dependencies` or
    /// `devDependencies`, by name.
    declared: BTreeSet<String>,
    /// Whether it's Gro's own checkout, its `package.json` naming Gro's
    /// package.
    gro_checkout: bool,
    /// The Gro it installed, if any.
    installed: Option<InstalledPackage>,
}

impl Project {
    /// Its Node gro.
    const fn node_gro(&self) -> NodeGro {
        NodeGro::of(self.gro_checkout, self.installed.is_some())
    }
}

/// Reads the project at `root`, the working directory, through `reads`,
/// for the command word `command`, which a refusal names.
///
/// # Errors
///
/// Returns [`VerbError::NoPackageJson`] when `root` holds no
/// `package.json`, [`VerbError::TypeMarker`] when that only marks a module
/// type, and [`VerbError::Project`] when it or the installed Gro's can't be
/// read.
fn read_project(
    root: &Path,
    reads: &impl ProjectReads,
    command: Option<String>,
) -> Result<Project, VerbError> {
    let package = match reads.package() {
        Ok(Some(package)) if package.type_marker => {
            return Err(VerbError::TypeMarker {
                command,
                path: package.path,
            });
        }
        Ok(Some(package)) => package,
        Ok(None) => {
            return Err(VerbError::NoPackageJson {
                command,
                root: root.to_owned(),
            });
        }
        Err(kind) => return Err(VerbError::Project { command, kind }),
    };
    let installed = match reads.installed_gro() {
        Ok(installed) => installed,
        Err(kind) => return Err(VerbError::Project { command, kind }),
    };
    Ok(Project {
        declared: package.declared,
        gro_checkout: package.gro_checkout,
        installed,
    })
}

/// What runs in gro's place for `run`, a command of Gro's, `command`, when
/// the host can't hold the run's box, `reason` saying why: the project's
/// Node gro ([`FallbackGro`]), run as a fallback is ([`VerbPlan::Fallback`]).
///
/// # Errors
///
/// Returns [`VerbError::StrictHost`] when the strict mode, the default,
/// refuses a fallback the host decides, or where that would name the command
/// on the Node gro, [`VerbError::GrantFlags`] first for a list flag with no
/// `=` ([`refuse_bare_list_flag`]), and [`VerbError::NoNodeGro`] when the
/// project installed no Gro and isn't Gro's own checkout.
pub fn floor_fallback<F>(
    run: &RunStart<F>,
    command: &CommandStart,
    reason: FallbackReason,
) -> Result<VerbFallback, VerbError> {
    if run.policy.refuses(std::slice::from_ref(&reason)) {
        let node_gro = command.node_gro();
        if node_gro.program().is_some() {
            refuse_bare_list_flag(&run.cli_args)?;
        }
        return Err(VerbError::StrictHost {
            node_gro,
            cli_args: run.cli_args.clone(),
            reason,
        });
    }
    let word = command_of(&run.cli_args);
    let reasons = vec![reason];
    let Some(gro) = FallbackGro::of(command.gro.clone(), command.gro_checkout, &run.root) else {
        return Err(VerbError::NoNodeGro {
            command: word,
            reasons,
        });
    };
    Ok(VerbFallback {
        command: word,
        reasons,
        gro,
    })
}

/// The project's root as a closure's write set names it.
const ROOT_DIR: &str = ".";

/// The name the run grants each program of `named`, the programs
/// `--allow-run-write=` names as written, as: every name equal to it among
/// those the run grants (the closure's, as [`table_programs`] names them,
/// and `flag_programs`, those `--allow-run=` lists), joined with every
/// local program of `closure` whose table name equals it, so a tool is
/// named as it's called (`vitest`) or by its name in the run
/// (`node_modules/.bin/vitest`). The match is against what the run grants,
/// not what it starts: a program granted and never started is named
/// harmlessly. A program found beneath an exec root has no name as the run
/// starts, and isn't nameable.
///
/// Kind: a guardrail on the trusted command line, so a typo is refused
/// before anything runs rather than surfacing as a tool's `EACCES`.
///
/// # Errors
///
/// Returns [`VerbError::RunWriteNoProgram`] for the first that names no
/// program, listing those the command may start, and
/// [`VerbError::RunWriteAmbiguous`] for one that names two: the project's
/// own tool and one `--allow-run=` grants by the same plain name.
fn resolve_run_writes<'a>(
    closure: &CommandClosure,
    flag_programs: &BTreeSet<String>,
    named: impl Iterator<Item = &'a String>,
    command: Option<&str>,
) -> Result<BTreeMap<String, String>, VerbError> {
    let table: Vec<(String, &str)> = closure
        .grants
        .programs
        .iter()
        .map(|program| {
            let grant = &program.grant;
            let key = program_key(grant);
            (key, grant.name.as_str())
        })
        .collect();
    let mut resolved = BTreeMap::new();
    for program in named {
        let keys: BTreeSet<&str> = table
            .iter()
            .filter(|(key, name)| key == program || name == program)
            .map(|(key, _)| key.as_str())
            .chain(flag_programs.get(program).map(String::as_str))
            .collect();
        let mut keys = keys.into_iter();
        match (keys.next(), keys.next()) {
            (Some(key), None) => {
                resolved.insert(program.clone(), key.to_owned());
            }
            (Some(_), Some(_)) => {
                return Err(VerbError::RunWriteAmbiguous {
                    program: program.clone(),
                });
            }
            (None, _) => {
                return Err(VerbError::RunWriteNoProgram {
                    program: program.clone(),
                    command: command.map(str::to_owned),
                    may_start: may_start(closure, flag_programs)
                        .iter()
                        .map(|name| escape_controls(name).into_owned())
                        .collect(),
                });
            }
        }
    }
    Ok(resolved)
}

/// The programs a command whose closure is `closure` may start, given
/// `flag_programs`, those `--allow-run=` lists: each program of the closure
/// by its table name, as the tool is called, and each the flag lists as it
/// lists it.
fn may_start(closure: &CommandClosure, flag_programs: &BTreeSet<String>) -> BTreeSet<String> {
    closure
        .grants
        .programs
        .iter()
        .map(|program| program.grant.name.clone())
        .chain(flag_programs.iter().cloned())
        .collect()
}

/// What [`table_programs`] reads from a closure: the policy of each
/// program, and the tool directories of each that writes any, both by the
/// name the run grants it as.
type TablePrograms = (BTreeMap<String, ProgramGrant>, BTreeMap<String, ToolWrites>);

/// The name the run grants the table's program `grant` as, which Gro's TS
/// asks for it by: `node_modules/.bin/<name>` for a `local` one, else its
/// bare name.
fn program_key(grant: &BuiltinProgramGrant) -> String {
    if grant.local {
        format!("{LOCAL_BIN_DIR}/{}", grant.name)
    } else {
        grant.name.clone()
    }
}

/// The policy of each program `closure` grants, by the name Gro's TS asks
/// for it by: `node_modules/.bin/<name>` for a `local` one, else its bare
/// name, beside the tool directories each that writes any names, by the
/// same name. A `pass_env` list, or none, becomes the names it lists, joined to
/// `forwards`, what `--allow-run-env=` forwards, when `flag_programs`, the
/// programs `--allow-run=` names, names it too, a flag adding its forwards
/// to a listed program it grants as well, and to no other; `'all'` passes
/// the whole environment but its `omit_env`, the forwards adding nothing;
/// and its `env` values are the only ones it may be set.
///
/// # Errors
///
/// Returns [`VerbError::Table`] for a name two builtins grant by different
/// policies or tool directories, an `omit_env` beside a list, and a list name that names no
/// variable or glob, each a table Gro's TS refuses or its tests hold
/// against.
fn table_programs(
    closure: &CommandClosure,
    flag_programs: &BTreeSet<String>,
    forwards: &BTreeSet<EnvPattern>,
) -> Result<TablePrograms, VerbError> {
    let mut programs: BTreeMap<String, ProgramGrant> = BTreeMap::new();
    let mut writes: BTreeMap<String, &[ToolDir]> = BTreeMap::new();
    for program in &closure.grants.programs {
        let grant = &program.grant;
        let name = program_key(grant);
        let fault = |fault| VerbError::Table {
            program: name.clone(),
            fault,
        };
        let forwards = if flag_programs.contains(&name) {
            forwards.iter().cloned().collect()
        } else {
            BTreeSet::new()
        };
        let pass_env = match (&grant.pass_env, &grant.omit_env) {
            (Some(PassEnv::All(_)), omit_env) => PassEnvGrant::All {
                omit_env: omit_env.iter().flatten().cloned().collect(),
            },
            (_, Some(_)) => return Err(fault(TableFault::OmitBesideList)),
            (Some(PassEnv::Names(names)), None) => {
                let mut patterns = names
                    .iter()
                    .map(|name| {
                        EnvPattern::parse(name)
                            .map_err(|_| fault(TableFault::Pattern(name.clone())))
                    })
                    .collect::<Result<BTreeSet<_>, _>>()?;
                patterns.extend(forwards);
                PassEnvGrant::Names(patterns.into_iter().collect())
            }
            (None, None) => PassEnvGrant::Names(forwards.into_iter().collect()),
        };
        let table = ProgramGrant::Table {
            pass_env,
            env: grant.env.clone().unwrap_or_default(),
        };
        match programs.get(&name) {
            Some(granted)
                if *granted != table || writes.get(&name).copied() != Some(&grant.write) =>
            {
                return Err(fault(TableFault::TwoPolicies));
            }
            Some(_) => {}
            None => {
                writes.insert(name.clone(), &grant.write);
                programs.insert(name, table);
            }
        }
    }
    let tools = closure
        .grants
        .programs
        .iter()
        .filter(|program| !program.grant.write.is_empty())
        .map(|program| {
            let grant = &program.grant;
            let name = program_key(grant);
            let tool = ToolWrites {
                name: grant.name.clone(),
                tool_dirs: grant.write.iter().copied().collect(),
            };
            (name, tool)
        })
        .collect();
    Ok((programs, tools))
}

#[cfg(test)]
mod tests;
