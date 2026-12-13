//! `CliError`: every failure of `gro`'s commands but eval's, which writes
//! its own as an envelope, with its exit code, printed in one place.

use std::ffi::OsString;
use std::path::PathBuf;

use gro_runtime::code_cache::CodeCacheError;
use gro_runtime::embed::EmbedError;
use gro_runtime::engine::EngineError;
use gro_runtime::policy::{POLICY_FILE, PolicyError};
use gro_runtime::prices::PricesError;
use gro_runtime::resolver::GRO_PACKAGE;
use gro_runtime::snapshot::SnapshotError;
use gro_runtime::verb::closure::CHECK_COMMAND;
use gro_runtime::verb::table::TableError;
use gro_runtime::{BINARY_NAME, RunError};
use thiserror::Error;

use crate::cli::run_flags::GrantListError;
use crate::cli::{
    ALLOW_RUN, ALLOW_RUN_WRITE, ListFlag, POLICY, RUN, run_env_without_run, run_write_without_run,
};
use crate::policy::ListingError;
use crate::policy::accept::AcceptCliError;
use crate::print::{echo_argument, escape_controls, stderr_line};
use crate::start::BoxStartError;
use crate::verb::fallback::{GRO_FALLBACK, KernelLandlock};
use crate::verb::prepass::{VerbError, command_line};
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// Why `gro` failed, outside eval's envelope.
#[derive(Debug, Error)]
pub enum CliError {
    /// `gro check`'s diff of the policy file found a package that needs
    /// what the file doesn't accept it and an entry of it could, its rows
    /// printed above.
    #[error(
        "{BINARY_NAME} {CHECK_COMMAND} fails because {POLICY_FILE} doesn't accept what the \
         packages above need ({BINARY_NAME} {POLICY} prints the whole diff)"
    )]
    PolicyNeedsAcceptance,
    /// A priced build's switches name a default there is none of.
    #[error(transparent)]
    Prices(#[from] PricesError),
    /// An argument isn't UTF-8, named up to its first `=`, escaped
    /// ([`echo_argument`]), its invalid sequences as U+FFFD.
    #[error("an argument is not valid UTF-8: {}", echo_argument(&.0.to_string_lossy()))]
    NotUtf8(OsString),
    /// argh refused the arguments: the command they were given to, and the
    /// arguments as given, each as [`echo_argument`] prints it, bounded in
    /// number and length (`cli::invalid_arguments`). argh's own text isn't
    /// printed: it can carry any part of an argument.
    #[error(
        "invalid arguments to {command}: {arguments}\nRun {command} --help for more information."
    )]
    InvalidArguments {
        /// The command, the binary's name, followed by ` eval` for eval's.
        command: String,
        /// The arguments, as printed.
        arguments: String,
    },
    /// Grant flags before a word of gro's own but `run`, none of
    /// which takes one: the first flag, named up to its first `=`, escaped
    /// ([`echo_argument`]), and the word, one of gro's, which holds
    /// nothing to escape.
    #[error(
        "{} comes before the command, and `{BINARY_NAME} {word}` takes no grant flags",
        echo_argument(.flag)
    )]
    GrantFlagBeforeBinaryWord {
        /// The first grant flag, as written.
        flag: String,
        /// `gro`'s word after the flags.
        word: &'static str,
    },
    /// `--version` came with a subcommand.
    #[error("--version takes no subcommand")]
    VersionWithCommand,
    /// `run` with an option before the file that it doesn't take, named up
    /// to its first `=`, escaped ([`echo_argument`]).
    #[error(
        "unknown option \"{}\" before the file: the script's arguments go after it\n\
         Run {bin} run --help for more information.",
        echo_argument(.0),
        bin = BINARY_NAME
    )]
    RunOption(String),
    /// `run` without a file.
    #[error(
        "a file to run is required\nRun {bin} run --help for more information.",
        bin = BINARY_NAME
    )]
    RunNoFile,
    /// `eval` without a module.
    #[error(
        "a module to evaluate is required\nRun {bin} eval --help for more information.",
        bin = BINARY_NAME
    )]
    EvalNoModule,
    /// A grant flag's list refused, checked as `gro run` reads its flags.
    #[error("{0}\nRun {bin} run --help for more information.", bin = BINARY_NAME)]
    GrantList(#[from] GrantListError),
    /// `run --allow-run-env=` without `--allow-run=` or `--allow-run-in=`,
    /// which grant no program to pass a variable to.
    #[error(
        "{}\nRun {BINARY_NAME} {RUN} --help for more information.",
        run_env_without_run(&format!("{BINARY_NAME} {RUN}"))
    )]
    AllowRunEnvAlone,
    /// `run --allow-run-write=` without `--allow-run=`, which grants no
    /// program to write what it names.
    #[error(
        "{}\nRun {BINARY_NAME} {RUN} --help for more information.",
        run_write_without_run(&format!("{BINARY_NAME} {RUN}"))
    )]
    AllowRunWriteAlone,
    /// `run --allow-run-write=` naming a program no `--allow-run=` lists,
    /// the program echoed, escaped ([`escape_controls`]): a program's name,
    /// never a value.
    #[error(
        "{ALLOW_RUN_WRITE}=… names {}, which no {ALLOW_RUN}= grants: list {} there too\n\
         Run {BINARY_NAME} {RUN} --help for more information.",
        escape_controls(.0),
        escape_controls(.0)
    )]
    RunWriteUngranted(String),
    /// A directory a grant flag of a command of Gro's lists, typed inside
    /// the project by its text, whose real path leads out of it through a
    /// symlink: named as typed and by its real path, each escaped.
    #[error(
        "{}{}{} names {}, which leads out of the project to {} through a symlink: a directory \
         typed inside the project must be inside it, so name {} itself to grant it",
        .flag,
        .program.as_deref().map_or_else(
            || "=".to_owned(),
            |program| format!("={}:", escape_controls(program))
        ),
        escape_controls(.dir),
        escape_controls(.dir),
        escape_controls(&.real.to_string_lossy()),
        escape_controls(&.real.to_string_lossy())
    )]
    LeavesProject {
        /// The flag that listed it.
        flag: ListFlag,
        /// The program `--allow-run-write=` names it for, as written.
        program: Option<String>,
        /// The directory as typed.
        dir: String,
        /// Its real path.
        real: PathBuf,
    },
    /// A directory a grant flag of a command of Gro's lists whose real path
    /// lies in a top-level dot-entry or `node_modules` the text doesn't
    /// name, reached through a symlink: named as typed and by its path
    /// beneath the project, each escaped.
    #[error(
        "{}{}{} names {}, which leads through a symlink to {}: name {} itself to grant it",
        .flag,
        .program.as_deref().map_or_else(
            || "=".to_owned(),
            |program| format!("={}:", escape_controls(program))
        ),
        escape_controls(.dir),
        escape_controls(.dir),
        escape_controls(&.entry.to_string_lossy()),
        escape_controls(&.entry.to_string_lossy())
    )]
    LinksIntoEntry {
        /// The flag that listed it.
        flag: ListFlag,
        /// The program `--allow-run-write=` names it for, as written.
        program: Option<String>,
        /// The directory as typed.
        dir: String,
        /// Its real path beneath the project, starting with the entry.
        entry: PathBuf,
    },
    /// A directory `--allow-read=`, `--allow-write=`, `--allow-run-in=`, or
    /// `--allow-run-write=` lists isn't one as the run starts: missing,
    /// something else, or unreadable. Its path is named as resolved against the working
    /// directory, escaped. `gro run`'s help is named for its flags, and
    /// none for a command of Gro's, whose flags no help lists.
    #[error(
        "a {flag} directory {}: {}{}{}",
        match fault {
            DirFault::Missing => "doesn't exist",
            DirFault::NotADirectory => "isn't a directory",
            DirFault::Unreadable(_) => "can't be looked at",
        },
        escape_controls(&path.to_string_lossy()),
        match fault {
            DirFault::Unreadable(error) => format!(" ({error})"),
            DirFault::Missing | DirFault::NotADirectory => String::new(),
        },
        if *run_help {
            format!("\nRun {BINARY_NAME} run --help for more information.")
        } else {
            String::new()
        }
    )]
    NoDir {
        /// The flag that listed it.
        flag: ListFlag,
        /// Its absolute path.
        path: PathBuf,
        /// What's wrong with it.
        fault: DirFault,
        /// Whether `gro run`'s flags listed it, so its help is named.
        run_help: bool,
    },
    /// `eval --timeout 0`.
    #[error("--timeout takes a number of milliseconds of at least 1")]
    TimeoutZero,
    /// `eval --driver - --export`.
    #[error("--export reads an export with no driver; a driver is handed the whole namespace")]
    DriverWithExport,
    /// `eval --driver` with a path rather than `-`.
    #[error(
        "--driver takes `-`, to read the driver from stdin, not {0:?}: a driver from a file \
         isn't supported yet"
    )]
    DriverPath(String),
    /// An internal subcommand (`make-snapshot`, `make-embed`,
    /// `make-script-cache`) without the arguments it takes: its name and
    /// their usage.
    #[error("usage: {} {} {}", BINARY_NAME, .0, .1)]
    InternalUsage(&'static str, &'static str),
    /// An internal subcommand with a flag, so `--help` can't become a
    /// directory's name: its name and its arguments' usage.
    #[error("usage: {} {} {} (it takes no flags)", BINARY_NAME, .0, .1)]
    InternalFlag(&'static str, &'static str),
    /// The directory an internal subcommand writes into couldn't be
    /// created.
    #[error("failed to create the directory {}: {source}", path.display())]
    OutputDir {
        /// The directory.
        path: PathBuf,
        /// The failure creating it.
        source: std::io::Error,
    },
    /// The snapshot couldn't be made or written.
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    /// The embed couldn't be made, or a blob didn't decode.
    #[error(transparent)]
    Embed(#[from] EmbedError),
    /// The embed's file, or its code cache's, couldn't be written, or the
    /// code cache's removed before the embed's write.
    #[error("failed to write {}: {source}", path.display())]
    EmbedWrite {
        /// The file.
        path: PathBuf,
        /// The failure writing it.
        source: std::io::Error,
    },
    /// The binary's own embed differs from the one `make-embed` made, so it
    /// was built from other sources than the directory holds now.
    #[error(
        "this binary's embed differs from the one the sources make now, first at {path:?}: \
         it was built from other sources"
    )]
    EmbedStale {
        /// The first module's path, relative to `src/lib`, that differs, or
        /// that one holds and the other doesn't, else the first path left
        /// out of one and not the other, else `../package.json` when the
        /// peers differ.
        path: String,
    },
    /// A code cache couldn't be made, or its peer files read, or the
    /// binary's own didn't decode.
    #[error(transparent)]
    CodeCache(#[from] CodeCacheError),
    /// `make-embed` or `make-script-cache` in a binary that embeds no
    /// snapshot found none in the directory it writes into, which the code
    /// cache is made from.
    #[error(
        "failed to read the snapshot {}, which the code cache is made from: {source}",
        path.display()
    )]
    CodeCacheSnapshot {
        /// The snapshot's file.
        path: PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// One of the binary's own code caches was made for other modules than
    /// the ones it holds: the embed's key isn't the embed's, or the peers'
    /// or an engine's script cache's isn't their entries'.
    #[error("this binary's code cache was made for other modules than the ones it holds")]
    CodeCacheUnkeyed,
    /// One of the binary's own code caches differs from the one
    /// `make-embed` or `make-script-cache` made, so it was made from
    /// another embed, other peer files or scripts, or another snapshot, or
    /// by another V8.
    #[error(
        "this binary's code cache differs from the one its snapshot and the sources make now: \
         it was built from other sources"
    )]
    CodeCacheStale,
    /// The engine couldn't be set up.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The working directory couldn't be read.
    #[error("failed to read the working directory: {0}")]
    Cwd(#[source] std::io::Error),
    /// A run that grants programs couldn't make ready to start them: the
    /// inherited descriptors marked close-on-exec, `SIGCHLD` at its default.
    /// The soft limit on open descriptors is raised best-effort, never
    /// failing the run.
    #[error("failed to make ready to start programs: {0}")]
    SpawnReady(#[source] std::io::Error),
    /// A command of gro's can't run, on gro or the Node gro, as its
    /// pre-pass decided before anything ran.
    #[error(transparent)]
    Verb(#[from] VerbError),
    /// A command of gro's couldn't start in the run's box.
    #[error(transparent)]
    BoxStart(#[from] BoxStartError),
    /// The grants table the binary carries can't be read, which its tests
    /// hold against.
    #[error("the grants table this binary carries can't be read: {0}")]
    Table(#[source] TableError),
    /// A command runs on the Node gro, and its installed package has no
    /// `dist/invoke.js` to run.
    #[error(
        "{} runs on the Node gro, and {} is missing: the installed {GRO_PACKAGE} isn't built",
        command_line(.command.as_deref()),
        escape_controls(&.path.to_string_lossy())
    )]
    NodeGroUnbuilt {
        /// The command word, none for the listing.
        command: Option<String>,
        /// The missing file.
        path: PathBuf,
    },
    /// A command runs on the Node gro in Gro's own checkout, and its build
    /// has no `dist/invoke.js` or `dist/loader.js` to run: the checkout is
    /// unbuilt, or partly built.
    #[error(
        "{} runs on the Node gro, and {} is missing: this checkout of {GRO_PACKAGE} isn't built. \
         Build it with npm i and npm run bootstrap",
        command_line(.command.as_deref()),
        escape_controls(&.path.to_string_lossy())
    )]
    CheckoutUnbuilt {
        /// The command word, none for the listing.
        command: Option<String>,
        /// The missing file.
        path: PathBuf,
    },
    /// A command runs on the Node gro, and no `PATH` entry outside a
    /// `node_modules/.bin` holds `node` it may run.
    #[error(
        "{} runs on the Node gro, and no PATH entry outside a node_modules/.bin holds node{}",
        command_line(.command.as_deref()),
        .why.as_deref().map_or_else(String::new, |why| format!(" it may run: {}", escape_controls(why)))
    )]
    NoNode {
        /// The command word, none for the listing.
        command: Option<String>,
        /// Why the one found can't run, if one was found.
        why: Option<String>,
    },
    /// `node` couldn't replace the process.
    #[error("{} runs on the Node gro, and node failed to start: {source}", command_line(.command.as_deref()))]
    NodeGroExec {
        /// The command word, none for the listing.
        command: Option<String>,
        /// Why.
        source: std::io::Error,
    },
    /// The project root of `gro run`, found by a `package.json` or a
    /// `node_modules` at or above the entry, or of a command of Gro's, the
    /// working directory, is or holds the home directory, so the run would
    /// read all of the home directory.
    #[error("{}", home_root_message(command, root, *holds, found))]
    RootHoldsHome {
        /// The command as the message names it, `gro run` or a command of
        /// Gro's (`gro check`).
        command: String,
        /// The root, a real path.
        root: PathBuf,
        /// Whether it holds the home directory, rather than being it.
        holds: bool,
        /// What made it the root.
        found: HomeRootBy,
    },
    /// `gro policy` can't list the project.
    #[error(transparent)]
    Listing(#[from] ListingError),
    /// `gro policy accept` or `revoke` can't.
    #[error(transparent)]
    Accept(#[from] AcceptCliError),
    /// The project's policy file is refused, named by its path, escaped: what
    /// it holds and where a package it names leads are the project's.
    #[error("{}", escape_controls(&.0.to_string()))]
    Policy(#[from] PolicyError),
    /// The strict mode, the default, refuses running `gro run` in no kernel
    /// box.
    #[error(
        "{BINARY_NAME} {RUN} refuses to run in no kernel box, where only the runtime's own \
         checks hold its grants, unless {GRO_FALLBACK}=all: {0}"
    )]
    StrictUnboxed(Unboxed),
    /// `gro run`'s module failed, printed as [`run_failure`] prints it.
    #[error("{}", run_failure(.0))]
    Run(#[from] RunError),
    /// Output couldn't be written to stdout (a closed pipe, a full disk).
    #[error("failed to write to stdout: {0}")]
    Stdout(#[source] std::io::Error),
}

/// What made a run's project root the directory it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeRootBy {
    /// A command of Gro's root is the working directory, which holds the
    /// project's `package.json` at this path.
    WorkingDir(PathBuf),
    /// The first project's `package.json` at or above the entry, by its
    /// path.
    PackageJson(PathBuf),
    /// The entry is inside the `node_modules` at this path, whose directory
    /// is the root.
    NodeModules(PathBuf),
}

/// Why `gro run` runs in no kernel box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unboxed {
    /// The kernel's Landlock is below the box's floor.
    Floor(KernelLandlock),
    /// The build has no startup snapshot, which the box starts from.
    NoSnapshot,
}

impl std::fmt::Display for Unboxed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Floor(kernel) => kernel.fmt(f),
            Self::NoSnapshot => {
                f.write_str("this build has no startup snapshot (cargo xtask build makes one)")
            }
        }
    }
}

/// [`CliError::RootHoldsHome`]'s message.
fn home_root_message(
    command: &str,
    root: &std::path::Path,
    holds: bool,
    found: &HomeRootBy,
) -> String {
    let root = escape_controls(&root.to_string_lossy()).into_owned();
    let relation = if holds { "holds" } else { "is" };
    let (since, fix) = match found {
        HomeRootBy::WorkingDir(path) => (
            format!(
                "{} is in the working directory, which a command of Gro's takes as its root",
                escape_controls(&path.to_string_lossy())
            ),
            "run it from a project of its own, or remove that package.json",
        ),
        HomeRootBy::PackageJson(path) => (
            format!(
                "{} is the first package.json at or above the entry",
                escape_controls(&path.to_string_lossy())
            ),
            "remove that package.json, or give the entry a project of its own (a package.json \
             beside it)",
        ),
        HomeRootBy::NodeModules(path) => (
            format!(
                "the entry is in {}, whose directory is its root",
                escape_controls(&path.to_string_lossy())
            ),
            "run it from a project of its own",
        ),
    };
    format!(
        "{command}'s project root, {root}, {relation} your home directory, since {since}, and the \
         run reads its root whole: {fix}"
    )
}

/// `error` as `gro` prints it: a report, which can hold any text the
/// program chose, each of its lines escaped whole, its line breaks included
/// ([`escape_controls`]), so its only breaks are the report's own; an entry
/// that didn't resolve escaped as a directory a flag names is; and a
/// runtime that didn't start, before any of the program ran, as it is.
fn run_failure(error: &RunError) -> String {
    match error {
        RunError::Uncaught(report) => report
            .lines()
            .iter()
            .map(|line| escape_controls(line))
            .collect::<Vec<_>>()
            .join("\n"),
        RunError::Entry(error) => escape_controls(&error.to_string()).into_owned(),
        RunError::Start(_) => error.to_string(),
    }
}

/// Why a directory a flag lists can't be granted, found by a `stat` as the
/// run starts.
#[derive(Debug)]
pub enum DirFault {
    /// Nothing is at its path.
    Missing,
    /// Something other than a directory is at its path.
    NotADirectory,
    /// Its path couldn't be looked at, as the OS said.
    Unreadable(std::io::Error),
}

impl CliError {
    /// The exit code: [`EXIT_USAGE`] when the caller must change the
    /// arguments, an entry the resolver refuses included
    /// (`ResolveErrorKind::is_refusal`), else [`EXIT_FAILURE`], an entry
    /// whose resolution failed reading the tree (an I/O error, a symlink
    /// loop) among them.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Verb(error) => error.exit_code(),
            Self::Listing(error) => error.exit_code(),
            Self::Accept(error) => error.exit_code(),
            Self::BoxStart(error) => error.exit_code(),
            Self::Prices(_)
            | Self::NotUtf8(_)
            | Self::InvalidArguments { .. }
            | Self::GrantFlagBeforeBinaryWord { .. }
            | Self::VersionWithCommand
            | Self::RunOption(_)
            | Self::RunNoFile
            | Self::EvalNoModule
            | Self::GrantList(_)
            | Self::AllowRunEnvAlone
            | Self::AllowRunWriteAlone
            | Self::RunWriteUngranted(_)
            | Self::LeavesProject { .. }
            | Self::LinksIntoEntry { .. }
            | Self::NoDir { .. }
            | Self::TimeoutZero
            | Self::DriverWithExport
            | Self::DriverPath(_)
            | Self::InternalUsage(..)
            | Self::InternalFlag(..)
            | Self::NodeGroUnbuilt { .. }
            | Self::CheckoutUnbuilt { .. }
            | Self::RootHoldsHome { .. }
            | Self::Policy(_)
            | Self::StrictUnboxed(_)
            | Self::NoNode { .. } => EXIT_USAGE,
            Self::Run(RunError::Entry(error)) if error.kind.is_refusal() => EXIT_USAGE,
            Self::OutputDir { .. }
            | Self::Snapshot(_)
            | Self::Embed(_)
            | Self::EmbedWrite { .. }
            | Self::EmbedStale { .. }
            | Self::CodeCache(_)
            | Self::CodeCacheSnapshot { .. }
            | Self::CodeCacheUnkeyed
            | Self::CodeCacheStale
            | Self::Engine(_)
            | Self::Cwd(_)
            | Self::SpawnReady(_)
            | Self::Table(_)
            | Self::NodeGroExec { .. }
            | Self::Run(_)
            | Self::Stdout(_)
            | Self::PolicyNeedsAcceptance => EXIT_FAILURE,
        }
    }

    /// Whether the message prints as it is, with no `error:` label: an
    /// internal subcommand's usage line, which carries its own.
    const fn is_unlabeled(&self) -> bool {
        matches!(self, Self::InternalUsage(..) | Self::InternalFlag(..))
    }

    /// Prints the error to stderr, labeled `error:` unless
    /// [`Self::is_unlabeled`], returning its exit code.
    pub fn report(&self) -> u8 {
        if self.is_unlabeled() {
            stderr_line(self);
        } else {
            stderr_line(format_args!("error: {self}"));
        }
        self.exit_code()
    }
}
