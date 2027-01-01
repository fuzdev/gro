//! `gro run` and a command of gro's on gro: starts the engine and
//! runs one module, `gro run`'s file or the entry the verb's pre-pass
//! generated, until its event loop drains or the program exits, printing
//! its failure, then each `import()` and host function's call gro's rules
//! refused, which fail the run too, and leaves the runtime as it is, since
//! the process exits next. [`exit_code`] is the one place the run's exit
//! code is decided, however the run ended.
//!
//! **`gro run`** ([`run_file`]) resolves its entry on the main thread
//! before any thread starts, then runs it in the run's kernel box as a
//! command of Gro's does (`start`), its programs each in a box of its own;
//! under `-A`, or where the box can't go up, it runs in no box
//! ([`run_unboxed`]).
//!
//! **A command of gro's** ([`verb`]) is planned on the main thread before
//! any thread starts (`verb::prepass`), from the command line, the grants
//! table, the project at the working directory, and `GRO_FALLBACK`,
//! `NODE_ENV`, `HOME`, and `PUBLIC_LOG_LEVEL`, read here once: it runs on gro from its
//! generated entry in the run's kernel box, which its process enters on
//! the main thread before the run's thread starts (`start`), so the
//! project's code, the tools it grants, and an exploit of the engine are
//! held to the box's walls; or it execs the project's Node gro
//! (`verb::fallback`); or it's refused before anything runs.
//!
//! **What a run is handed.** `gro_runtime` reads no environment variable of
//! its own but its features' (its module doc), so what a run takes from the
//! process `gro` reads once, as the run starts, and hands in through
//! [`RuntimeOptions`] ([`runtime_options`]):
//!
//! - color, decided from the environment ([`color::console_colors`]), as
//!   `RuntimeOptions::console`;
//! - the working directory, read here and passed beside the entry (a
//!   verb's, the project's root its pre-pass read), and `gro`'s own name
//!   and version, as `RuntimeOptions::runtime_version`;
//! - the variables `--allow-env=` grants (every variable under `-A`), read
//!   through the [`Environment`] seam ([`env_vars`]), as
//!   `RuntimeOptions::env`;
//! - for a run that grants a program, the variables a child may be given
//!   ([`spawn_env`]: the base set and what `--allow-run-env=` names, with a
//!   verb's run what its table programs' lists name, the whole environment
//!   listed only when one of those is a glob, everything under `-A` and in
//!   a verb's run that grants a program the whole environment), as
//!   `RuntimeOptions::spawn_env`, which no member returns;
//! - the `development` condition unless `NODE_ENV` is `production`, as
//!   `RuntimeOptions::conditions`;
//! - the directories `--allow-read=`, `--allow-write=`, and `--allow-run-in=`
//!   grant, each resolved against the working directory and checked to be a
//!   directory ([`granted_dirs`]), as the `fs` grant's paths and the `spawn`
//!   grant's exec roots, each with its real path then and the identity of
//!   the directory there;
//! - for a run that grants `fs.temp_dir`, the OS's temporary directory, read
//!   from `TMPDIR`, `TMP`, or `TEMP` as Node's `os.tmpdir()` reads it
//!   ([`temp_dir`]), by its real path then (where it can't be resolved then,
//!   its path with `.` and `..` resolved by their text), as
//!   `RuntimeOptions::temp_dir`.
//!
//! The host asks the OS for the process's id, `pid`, when a run first
//! imports the module. A run in no box leaves the process's environment
//! as it was, so the vendored `deno_core` still reads its own diagnostic
//! variables (`gro_runtime`'s module doc names them); `gro eval` clears
//! it, and a run in the run's box removes those and points the temporary
//! and `XDG_*` data, cache, and state directories into the run's private
//! directory, where it has one, before it reads any of the above
//! (`start`).
//!
//! What a run's refusals print is [`refusals`]'s.

mod refusals;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};

use gro_runtime::confine::Confinement;
use gro_runtime::confine::needs::RunNeeds;
use gro_runtime::confine::plan::{DirFlag, GrantedFlagDir, RunWriteDir, is_left_out};
use gro_runtime::engine::{EngineOptions, init_engine};
use gro_runtime::file_id::FileId;
use gro_runtime::phases::{self, Phase};
use gro_runtime::policy::{AcceptedPackage, Policy, PolicyError, read_policy};
use gro_runtime::resolver::{
    Conditions, DiskTree, EntryBound, GRO_PACKAGE, InstalledPackage, ParsedPackages, Parsing,
    ProjectPackage, ResolveErrorKind, normalize, read_installed_package, read_project_package,
};
use gro_runtime::verb::table::BuiltinGrantsTable;
use gro_runtime::{
    ArgsGrant, Authority, BINARY_NAME, CHILD_BASE_ENV, ChildFailure, ConsoleOptions, EnvGrant,
    EnvPattern, EnvVars, ExecRootGrant, Exit, ExitGrant, FileEntry, FsGrant, GrantedDir, Grants,
    NetGrant, PassEnvGrant, ProgramGrant, RunError, RunOutcome, RunPins, RuntimeOptions,
    SpawnGrant, StderrGrant, StdinGrant, StdoutGrant, env_name_fault, resolve_file_entry,
};

use crate::cli::{FlagDirs, ListFlag, NamedGrant, RUN, RunGrant, RunInvocation};
use crate::color;
use crate::embed::load_embed;
use crate::error::{CliError, DirFault, HomeRootBy};
use crate::listing::NativeAnswer;
use crate::print::{escape_controls, reset_styles_before_next_line, stderr_line};
use crate::snapshot::{STARTUP_SNAPSHOT, build_web_scripts};
use crate::start::{BoxStartError, FrontEnd, RunStart, answer_natively, run_boxed};
use crate::thread::{Joined, on_sized_thread};
use crate::verb::fallback::{FallbackPolicy, GRO_FALLBACK, exec_node_gro};
use crate::verb::prepass::{ProjectReads, VerbInputs, VerbPlan, plan};
use crate::version::RUNTIME_VERSION;
use crate::version::VERSION;
use crate::{EXIT_FAILURE, EXIT_PANIC};
use refusals::{free_global_hint, report_refused};

/// How a run ended, as its exit code is decided from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// The program ran to completion, having set this code with
    /// `set_exit_code`, or none.
    Completed(Option<u8>),
    /// The program called `exit`, with this code: the one it gave, else
    /// the one it had set, else 0.
    Exited(u8),
    /// The run failed, with this code of `gro`'s
    /// ([`CliError::exit_code`]): an uncaught error, an unhandled
    /// rejection, a top-level `await` nothing settled, a module that
    /// didn't load, an entry that didn't resolve.
    Failed(u8),
}

/// What a run is handed beside its entry: `gro run`'s flags, or a verb's
/// plan.
#[derive(Clone, Copy)]
pub struct RunSpec<'a> {
    /// What the run grants by the flags' shape.
    grant: &'a RunGrant,
    /// The directories it grants, as listed.
    dirs: &'a FlagDirs,
    /// The table's policy of each program it grants by one; any other
    /// program it grants is a flag's.
    programs: &'a BTreeMap<String, ProgramGrant>,
    /// What the program-needs rows give the programs a flag grants
    /// ([`run_needs`]).
    needs: &'a RunNeeds,
    /// The script's arguments, or the command line without its grant flags.
    args: &'a [String],
    /// The conditions its packages match.
    pub(crate) conditions: Conditions,
    /// The packages the project's policy file accepts.
    packages: &'a [AcceptedPackage],
    /// Whether it's a verb's run: it grants the env and spawn host modules
    /// whatever names they hold, none included, since its entry imports
    /// both, and a refusal of its flags names no `gro run` help.
    verb: bool,
}

/// What `run`, a run started in the box or `gro run`'s in none, hands the
/// run, with `packages` accepted: a command of Gro's when it starts from the
/// entry one generates (`RunSpec::verb`); `gro run`'s no table program, and
/// the env and spawn host modules only when a flag names something for them.
pub fn start_spec<'a>(run: &'a RunStart, packages: &'a [AcceptedPackage]) -> RunSpec<'a> {
    let (programs, verb) = match &run.front {
        FrontEnd::Command(command) => (&command.programs, true),
        FrontEnd::File(_) => (NO_PROGRAMS, false),
    };
    RunSpec {
        grant: &run.grant,
        dirs: &run.dirs,
        programs,
        needs: NO_NEEDS,
        args: &run.cli_args,
        packages,
        conditions: Conditions {
            development: run.development,
        },
        verb,
    }
}

/// The table's programs of a run that grants none, `gro run`'s.
const NO_PROGRAMS: &BTreeMap<String, ProgramGrant> = &BTreeMap::new();

/// The needs of a run before its programs are pinned.
const NO_NEEDS: &RunNeeds = &RunNeeds {
    reads: BTreeSet::new(),
    programs: BTreeMap::new(),
};

impl<'a> RunSpec<'a> {
    /// This with what the program-needs rows give its programs, which wait
    /// on the pins.
    pub const fn with_needs(self, needs: &'a RunNeeds) -> Self {
        Self { needs, ..self }
    }
}

/// The program-needs rows that apply to a run granting `grant`, whose
/// programs `pins` pinned, and to a command's tools where `tools_start`
/// says it may start any program.
pub fn run_needs(grant: &NamedGrant, pins: &RunPins, tools_start: bool) -> RunNeeds {
    let granted: Vec<(&str, Option<PathBuf>)> = grant
        .run
        .iter()
        .map(|name| (name.as_str(), pins.real(name)))
        .collect();
    RunNeeds::of(
        granted.iter().map(|(name, real)| (*name, real.as_deref())),
        tools_start,
    )
}

/// Runs the command of gro's `cli_args` names, the args after the
/// binary's own path: plans it on the calling thread, the main one, before
/// any thread starts ([`plan`]), then runs it in the run's box
/// ([`run_boxed`]), or answers a bare `gro` or `gro -v` natively
/// ([`answer_natively`], [`NativeAnswer`]), or execs the project's Node gro
/// ([`exec_node_gro`]), or prints why it can't run, returning the exit
/// code.
pub fn verb(cli_args: &[String]) -> u8 {
    let environment = ProcessEnvironment;
    // read here, as a run reads it, and taken as the project's root
    let root = match std::env::current_dir() {
        Ok(root) => root,
        Err(error) => return CliError::Cwd(error).report(),
    };
    let table = match BuiltinGrantsTable::carried() {
        Ok(table) => table,
        Err(error) => return CliError::Table(error).report(),
    };
    let (fallback, node_env, home, log_level) = (
        environment.var(GRO_FALLBACK),
        environment.var(NODE_ENV),
        environment.var("HOME"),
        environment.var(PUBLIC_LOG_LEVEL),
    );
    let inputs = VerbInputs {
        cli_args,
        fallback: fallback.as_deref(),
        node_env: node_env.as_deref(),
        home: home.as_deref(),
        log_level: log_level.as_deref(),
        binary_version: VERSION,
        root: &root,
    };
    let project = DiskProject {
        root: &root,
        parsed: ParsedPackages::default(),
    };
    match plan(&inputs, &table, &project) {
        // a bare `gro` and `gro -v` print natively, once the floor and the
        // policy file are read
        Ok(VerbPlan::Run(run)) => match NativeAnswer::of(cli_args, log_level.as_deref()) {
            Some(answer) => answer_natively(
                &run,
                &answer.text(&table.summaries, VERSION, color::colors()),
            ),
            None => run_boxed(&RunStart::from(*run), project.parsed),
        },
        Ok(VerbPlan::Fallback(fallback)) => exec_node_gro(
            &fallback,
            cli_args,
            environment.var("PATH").as_deref(),
            node_env.as_deref(),
        )
        .report(),
        Err(error) => CliError::Verb(error).report(),
    }
}

/// The variable that turns off the `development` condition when it's
/// `production`, for a command of Gro's and `gro run` on gro, and the Node
/// gro alike.
pub const NODE_ENV: &str = "NODE_ENV";

/// The variable that sets the level of Gro's CLI's logger, which gro reads
/// for its generated entry to hand Gro's CLI as it was set, and which a
/// bare `gro` and `gro -v` leave to Gro's CLI when it's set
/// ([`NativeAnswer::of`]).
pub const PUBLIC_LOG_LEVEL: &str = "PUBLIC_LOG_LEVEL";

/// Whether `node_env`, [`NODE_ENV`]'s value if it's set, is `production`,
/// under which neither a command of Gro's nor `gro run` on gro, nor the Node
/// gro's loader, matches the `development` condition.
pub fn is_production(node_env: Option<&OsStr>) -> bool {
    node_env == Some(OsStr::new("production"))
}

/// The project at `root`, read from the disk as resolution reads it, its
/// parses kept for the run.
struct DiskProject<'a> {
    /// The project's root, the working directory.
    root: &'a Path,
    /// The `package.json` files its reads parsed.
    parsed: ParsedPackages,
}

impl ProjectReads for DiskProject<'_> {
    fn package(&self) -> Result<Option<ProjectPackage>, ResolveErrorKind> {
        read_project_package(&Parsing::new(&DiskTree, &self.parsed), self.root)
    }

    fn installed_gro(&self) -> Result<Option<InstalledPackage>, ResolveErrorKind> {
        read_installed_package(&DiskTree, self.root, GRO_PACKAGE)
    }

    fn policy(&self) -> Result<Policy, PolicyError> {
        read_policy(self.root).map(Option::unwrap_or_default)
    }
}

/// Runs `gro run`'s module, `run.file` (a path relative to the working
/// directory, or absolute), on the main thread, before any thread starts:
/// its entry resolved first, with the project root its walk finds; then
/// under `-A` in no box, unconfined; else `GRO_FALLBACK`'s policy read,
/// refused when it names none, a root that is or holds the home directory
/// refused ([`home_root`]), the project's policy file read, refused when it
/// doesn't take it, and the run started in the run's box
/// ([`run_boxed`]), which where it can't go up is refused, or under
/// `GRO_FALLBACK=all` runs in no box after a note saying so (a build with no
/// snapshot has a test's own way in too, in `start`). Each prints its
/// failure if it failed, then the `import()`s and host functions' calls
/// gro's rules refused, and returns the exit code ([`exit_code`]). A
/// program that calls `exit` never gets here: [`exit_now`] ends the process
/// from inside the call.
pub fn run_file(run: RunInvocation) -> u8 {
    let environment = ProcessEnvironment;
    // read here, not in the runtime, which takes it as an input
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => return CliError::Cwd(error).report(),
    };
    let entry = match resolve_file_entry(&run.file, &cwd) {
        Ok(entry) => entry,
        Err(error) => return CliError::Run(RunError::Entry(error)).report(),
    };
    let RunInvocation {
        args, grant, dirs, ..
    } = run;
    let (may_start, run_writes) = match &grant {
        RunGrant::Named(NamedGrant { run, .. }) => (
            run.clone(),
            dirs.run_write
                .keys()
                .map(|name| (name.clone(), name.clone()))
                .collect(),
        ),
        RunGrant::All => (BTreeSet::new(), BTreeMap::new()),
    };
    let mut start = RunStart {
        cli_args: args,
        root: entry.root().to_owned(),
        cwd,
        grant,
        flag_dirs: dirs.clone(),
        dirs,
        run_writes,
        may_start,
        policy: FallbackPolicy::default(),
        policy_file: Policy::default(),
        development: !is_production(environment.var(NODE_ENV).as_deref()),
        front: FrontEnd::File(Box::new(entry.clone())),
    };
    // unconfined, in no box, as the escape hatch is
    if matches!(start.grant, RunGrant::All) {
        return run_unboxed(&start, entry, &[]);
    }
    start.policy = match FallbackPolicy::read(environment.var(GRO_FALLBACK).as_deref()) {
        Ok(policy) => policy,
        Err(error) => return CliError::Verb(error.into()).report(),
    };
    if let Some(error) = home_root(&entry, environment.var("HOME").as_deref()) {
        return error.report();
    }
    // read once, before the box and any JS; an entry in no project reads none
    if !entry.is_unbounded() {
        start.policy_file = match read_policy(&start.root) {
            Ok(policy) => policy.unwrap_or_default(),
            Err(error) => return CliError::from(error).report(),
        };
    }
    run_boxed(&start, ParsedPackages::default())
}

/// The refusal of `entry`'s project root when it is or holds `home`, the
/// home directory as `HOME` names it, read by its real path where it has
/// one: a root a project's `package.json` or a `node_modules` at or above
/// the entry found, which the run reads whole, so a stray
/// `~/package.json` would hand every script beneath it the whole home
/// directory. An entry with no project's `package.json` at or above it,
/// whose root is its own directory, is never refused: the realm and every
/// program the run starts read that only as a flag naming it grants, and
/// its loader loads only the modules of its import graph, read before the
/// box (`gro_runtime::FileEntry::prepare`), so the box holds no rule on it.
///
/// Kind: a native check before anything runs, of what the project's tree
/// makes the root (adversary: a stray or planted `package.json` above the
/// entry; asset: the home directory), against the realm's `fs.project`
/// and the box's rule on the root alike. Unsetting `HOME` defeats it, the
/// user's choice.
fn home_root(entry: &FileEntry, home: Option<&OsStr>) -> Option<CliError> {
    let root = entry.root();
    let found = match entry.bound() {
        EntryBound::Found => HomeRootBy::PackageJson(root.join("package.json")),
        EntryBound::InNodeModules => HomeRootBy::NodeModules(root.join("node_modules")),
        EntryBound::Unbounded { .. } => return None,
    };
    let holds = root_holds_home(root, home)?;
    Some(CliError::RootHoldsHome {
        command: format!("{BINARY_NAME} {RUN}"),
        root: root.to_owned(),
        holds,
        found,
    })
}

/// Whether `root`, a real path, holds `home`, the home directory as `HOME`
/// names it, read by its real path where it has one: `Some(false)` where
/// it's the home directory itself, none where it's neither, `HOME` unset,
/// or not absolute. A project root that is or holds it is refused, by
/// `gro run` ([`home_root`]) and by a command of Gro's
/// (`crate::start::command_home_root`), since the run reads its root
/// whole.
pub fn root_holds_home(root: &Path, home: Option<&OsStr>) -> Option<bool> {
    let home = PathBuf::from(home?);
    if !home.is_absolute() {
        return None;
    }
    let home = std::fs::canonicalize(&home).unwrap_or_else(|_| normalize(&home));
    home.starts_with(root).then(|| home != root)
}

/// Runs `run`, `gro run`'s, in no kernel box, its `entry` resolved: under
/// `-A`, unconfined, as the escape hatch is; or where the box can't go up,
/// with only the runtime's native checks holding its grants, its programs
/// in no box of their own. `packages` are the ones the project's policy file
/// accepts, none under `-A`, which reads no file. On a thread with
/// [`STACK_SIZE`] reserved, the engine named unconfined, returning the exit
/// code.
///
/// [`STACK_SIZE`]: gro_runtime::STACK_SIZE
pub fn run_unboxed(run: &RunStart, entry: FileEntry, packages: &[AcceptedPackage]) -> u8 {
    let ending = Ending {
        node_hint: None,
        entry_dir: entry_dir_flag(&entry, &run.cwd),
        walls: None,
        interrupted: None,
    };
    let ran = on_sized_thread(BINARY_NAME.to_owned(), move || {
        let spec = start_spec(run, packages);
        finish(start_unboxed(&spec, &run.cwd, entry), &ending)
    });
    match ran {
        Joined::Returned(code) => code,
        Joined::Unstarted(error) => CliError::from(BoxStartError::Thread(error)).report(),
        Joined::Panicked => EXIT_PANIC,
    }
}

/// `entry`'s project root where it's the entry's own directory, with no
/// project's `package.json` at or above it, which the run reads and writes
/// only as a flag naming it grants, with the flag's value naming it: `.`
/// where that's the working directory, `cwd`, else the root's real path.
/// None for any other entry.
pub fn entry_dir_flag(entry: &FileEntry, cwd: &Path) -> Option<EntryDir> {
    let EntryBound::Unbounded { stopped_at } = entry.bound() else {
        return None;
    };
    let root = entry.root().to_string_lossy().into_owned();
    let flag = if entry.root() == cwd {
        ".".to_owned()
    } else {
        root.clone()
    };
    Some(EntryDir {
        root,
        flag,
        stopped_at: stopped_at
            .as_ref()
            .map(|dir| dir.to_string_lossy().into_owned()),
    })
}

/// An entry's own directory, its project's root where no project's
/// `package.json` is at or above it ([`entry_dir_flag`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryDir {
    /// Its real path.
    pub root: String,
    /// What a flag names it by: `.` from it, else its real path.
    pub flag: String,
    /// The world-writable directory the walk for a project root stopped at,
    /// reading nothing in it or above it; unset when the walk reached the
    /// filesystem's root.
    pub stopped_at: Option<String>,
}

/// What a run's ending prints beside its failure and refusals
/// ([`finish`]).
#[derive(Debug, Default)]
pub struct Ending {
    /// The hint when the run failed after the resolver refused a Node
    /// built-in in it.
    pub node_hint: Option<String>,
    /// The entry's own directory, where the project's root is that, with
    /// no project's `package.json` at or above it ([`entry_dir_flag`]),
    /// which a refusal there hints.
    pub entry_dir: Option<EntryDir>,
    /// The note when the run failed after a program it started ended other
    /// than by exiting 0, not interrupted.
    pub walls: Option<String>,
    /// The line in the note's place when the run failed after a program it
    /// started was interrupted and none failed otherwise
    /// (`ChildFailure::Interrupted`), for a run that may start one.
    pub interrupted: Option<String>,
}

/// How a run that `started` ended, printed: its failure, then the refusals
/// with their hints ([`report_refused`], naming `ending.entry_dir` for a
/// refusal in the entry's own directory), then the hint for the global its
/// uncaught error says was free ([`free_global_hint`]), then
/// `ending.node_hint` when the run failed after the resolver refused a Node
/// built-in in it, then `ending.walls` when the run failed after a program
/// it started ended other than by exiting 0, or `ending.interrupted` in its
/// place when one was interrupted, returning the exit code
/// ([`exit_code`]). Where the console sent a terminal a style, the first line
/// printed resets it ([`reset_styles_before_next_line`]).
///
/// Kind of the hint and the note: review signals the run's code controls,
/// which can set the hint's flag by resolving or importing a Node built-in
/// and failing, steering the reader to the Node gro, which confines nothing, and
/// the note's by starting a program that fails; it could print the same
/// lines itself.
pub fn finish(started: Result<RunOutcome, CliError>, ending: &Ending) -> u8 {
    let RunOutcome {
        result,
        refused,
        exit_code: set,
        runtime,
        node_builtin_refused,
        child_failed,
        free_global,
        styled,
    } = match started {
        Ok(outcome) => outcome,
        Err(error) => return error.report(),
    };
    // the process exits once this returns, on every path, so the runtime
    // is never torn down
    if let Some(runtime) = runtime {
        runtime.forget();
    }
    if styled {
        reset_styles_before_next_line();
    }
    let ended = match result {
        Ok(()) => Ended::Completed(set),
        Err(error) => Ended::Failed(CliError::from(error).report()),
    };
    report_refused(&refused, ending.entry_dir.as_ref());
    if let Some(global) = free_global {
        stderr_line(free_global_hint(global));
    }
    let code = exit_code(ended, !refused.is_empty());
    if code != 0
        && node_builtin_refused
        && let Some(hint) = &ending.node_hint
    {
        stderr_line(hint);
    }
    let note = match child_failed {
        Some(ChildFailure::Failed) => ending.walls.as_ref(),
        Some(ChildFailure::Interrupted) => ending.interrupted.as_ref(),
        None => None,
    };
    if code != 0
        && let Some(note) = note
    {
        stderr_line(note);
    }
    code
}

/// The step a program's `exit` ends the process by, called inside its host
/// op: prints what gro's rules refused so far, as a run that ends on its
/// own does, then ends the process with [`exit_code`]'s code,
/// by the step every command exits by.
fn exit_now(exit: &Exit) -> ! {
    if exit.styled {
        reset_styles_before_next_line();
    }
    // the hint naming an entry's own directory needs the embedder's root,
    // which the step isn't handed, so the fixed one stands in
    report_refused(&exit.refused, None);
    crate::end(exit_code(
        Ended::Exited(exit.code),
        !exit.refused.is_empty(),
    ))
}

/// The exit code of a run that `ended` so, and in which gro's rules
/// `refused` an `import()` or a host function's call, or didn't: the one place
/// the rules meet.
///
/// - A program's code passes as it is, 0 to 255: the one it gave `exit`, or
///   the one it set with `set_exit_code` when it then ran to completion or
///   called `exit` with none, else 0.
/// - A run that failed exits with `gro`'s code for the failure, whatever
///   the program set.
/// - A refusal fails the run, whether or not the program caught it and
///   however the run ended, `exit(0)` included: it turns 0 into
///   [`EXIT_FAILURE`], and any other code stands.
const fn exit_code(ended: Ended, refused: bool) -> u8 {
    let code = match ended {
        Ended::Completed(None) => 0,
        Ended::Completed(Some(code)) | Ended::Exited(code) | Ended::Failed(code) => code,
    };
    if code == 0 && refused {
        EXIT_FAILURE
    } else {
        code
    }
}

/// Starts the engine, named unconfined, and runs `gro run`'s `entry`, in
/// `cwd`, as `spec` says, in no box, returning how the run ended.
///
/// # Errors
///
/// Returns why a directory a flag grants ([`granted_dirs`]), making ready
/// to start programs, or the engine failed, before anything ran.
fn start_unboxed(spec: &RunSpec<'_>, cwd: &Path, entry: FileEntry) -> Result<RunOutcome, CliError> {
    let granted = granted_dirs(spec.dirs, cwd, DirCheck::Noted)?;
    // a directory `-A` names grants nothing more, so there's nothing to note
    if !matches!(spec.grant, RunGrant::All) {
        for note in granted.notes {
            stderr_line(note);
        }
    }
    if grants_programs(spec.grant, spec.dirs) {
        ready_to_spawn(gro_sys::raise_open_files_limit).map_err(CliError::SpawnReady)?;
    }
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default())?;
    phases::mark(Phase::Engine);
    let needs = match spec.grant {
        RunGrant::All => RunNeeds::default(),
        RunGrant::Named(grant) => {
            let path = ProcessEnvironment
                .var("PATH")
                .map(|path| path.to_string_lossy().into_owned());
            let authority = authority(spec, granted.dirs.clone());
            let pins = RunPins::pin(&authority, path.as_deref(), entry.root());
            run_needs(grant, &pins, false)
        }
    };
    let spec = spec.with_needs(&needs);
    let options = runtime_options(&spec, &ProcessEnvironment, granted.dirs, cwd);
    Ok(gro_runtime::run_file_unboxed(engine, &options, entry, cwd))
}

/// Whether the run may start a program: `-A`, a program `--allow-run=`
/// names in `grant`, or an exec root `--allow-run-in=` lists in `dirs`.
pub fn grants_programs(grant: &RunGrant, dirs: &FlagDirs) -> bool {
    match grant {
        RunGrant::All => true,
        RunGrant::Named(grant) => grant.grants_programs(dirs),
    }
}

/// Makes the process ready to start programs, as a run that grants one
/// does before anything runs: every descriptor it inherited above stderr
/// marked close-on-exec, so a child is handed only stdin, stdout, and
/// stderr, and `SIGCHLD` at its default where it was inherited ignored, so
/// the kernel leaves each child for its pidfd to reap; then the soft limit
/// on open descriptors raised to the hard one by `raise`, as Node raises
/// it, so a run holding many children, each with its pipes, isn't refused
/// at a low soft limit. The raise is best-effort, as Node's is: one the
/// kernel refuses leaves the limit as it was and the run going.
///
/// # Errors
///
/// Returns the error of the step that failed, but the raise's.
fn ready_to_spawn(raise: fn() -> std::io::Result<u64>) -> std::io::Result<()> {
    gro_sys::cloexec_inherited_fds()?;
    gro_sys::child::default_child_signal()?;
    // a refused raise leaves the soft limit, which the run starts with as
    // a run that grants no program does
    let _ = raise();
    Ok(())
}

/// How [`granted_dirs`] holds a directory a flag lists that leads through
/// a symlink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirCheck<'a> {
    /// A command of Gro's, of the project at this root, a real path:
    /// refused when it leads out of the project, or into an entry the box
    /// leaves out that its text doesn't name.
    Project(&'a Path),
    /// `gro run`'s: noted, the path being the person's, and a directory
    /// that isn't one names `gro run`'s help.
    Noted,
}

/// The directories the flags grant: the fs grant's, read and written, and
/// the spawn grant's exec roots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrantedDirs {
    /// The fs grant of the directories `--allow-read=` and
    /// `--allow-write=` list.
    pub fs: FsGrant,
    /// The exec roots `--allow-run-in=` lists, each by the path it was
    /// granted as.
    pub exec_roots: BTreeMap<PathBuf, GrantedDir>,
}

/// The directories a run's flags list, resolved once ([`granted_dirs`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Granted {
    /// Their grants.
    pub dirs: GrantedDirs,
    /// The notes for the directories whose real path isn't their text.
    pub notes: Vec<String>,
    /// Each directory with its flag, as listed, and its real path, the
    /// one the grants hold.
    pub resolved: Vec<GrantedFlagDir>,
    /// Each directory `--allow-run-write=` lists, with the program it's
    /// listed for, as written, and its real path: in no grant of the
    /// realm's, a program's alone.
    pub run_writes: Vec<RunWriteDir>,
}

impl Granted {
    /// The first of the directories that reaches `/proc` ([`reaches_proc`]), as
    /// its flag lists it.
    pub fn proc_grant(&self) -> Option<String> {
        let listed = self
            .resolved
            .iter()
            .map(|dir| (&dir.real, format!("{}={}", dir.flag, dir.dir)));
        let writes = self.run_writes.iter().map(|dir| {
            let flag = ListFlag::RunWrite;
            (&dir.real, format!("{flag}={}:{}", dir.named, dir.dir))
        });
        listed
            .chain(writes)
            .find(|(real, _)| reaches_proc(real))
            .map(|(_, grant)| grant)
    }
}

/// Whether a grant of the directory with the real path `real` reaches `/proc`: it
/// is `/proc`, lies in it, or holds it.
pub fn reaches_proc(real: &Path) -> bool {
    let proc = Path::new("/proc");
    real.starts_with(proc) || proc.starts_with(real)
}

/// Whether a directory `dirs` lists reaches `/proc`, each as [`granted_dirs`]
/// resolves it. One it would refuse, since it can't be resolved, doesn't.
///
/// It's asked before the run enters its process list, whose `/proc` is another
/// directory than the one here, and [`granted_dirs`] resolves them after.
pub fn dirs_reach_proc(dirs: &FlagDirs, cwd: &Path) -> bool {
    dirs.read
        .iter()
        .chain(&dirs.write)
        .chain(&dirs.run_in)
        .chain(dirs.run_write.values().flatten())
        .filter_map(|dir| std::fs::canonicalize(cwd.join(dir)).ok())
        .any(|real| reaches_proc(&real))
}

/// The grants of the directories `dirs` lists, each resolved against `cwd`
/// when it's relative and held to be a directory now: its real path read,
/// then the identity of the directory there, by one `stat`, which the
/// grant keeps ([`GrantedDir`]), the read ones first, then the written
/// ones, then the exec roots, then those `--allow-run-write=` lists. The
/// runtime opens each fs root by that real path when the run first
/// imports `fs`, and each exec root as the run starts, and holds it to
/// that identity, so a directory moved or replaced between, like one gone
/// by then, fails every op through it, and the fs roots nest as these
/// real paths do. With them, the notes ([`grant_note`]) for the
/// directories whose real path isn't their text, and each directory's
/// real path beside its flag, for the run's box. The directories
/// `--allow-run-write=` lists are in no grant of the run's: they widen
/// only the box, for the program each names.
///
/// For a command of Gro's (`DirCheck::Project`, with the project's root),
/// a directory typed inside the project, relative or absolute, by its text
/// or through a link to the project, whose real path leads out of it
/// through a symlink is refused ([`leaves_project`]): a committed link like
/// `src -> ~` would turn a flag typed as documented into a grant on
/// whatever it leads to. So is one whose real path lies in a top-level
/// dot-entry or `node_modules` its text doesn't name
/// ([`into_unnamed_entry`]): a committed `src/fixtures -> ../.git` would
/// turn one into a grant on `.git`, which the box otherwise leaves out.
/// `gro run` (`DirCheck::Noted`) notes both instead, the path being the
/// person's.
///
/// # Errors
///
/// Returns [`CliError::NoDir`] for the first that's missing, isn't a
/// directory, or can't be looked at, naming `gro run`'s help when its
/// flags listed them; and, for a command of Gro's,
/// [`CliError::LeavesProject`] for the first that leads out of the project
/// through a symlink, and [`CliError::LinksIntoEntry`] for the first that
/// leads through one into an entry it doesn't name.
pub fn granted_dirs(dirs: &FlagDirs, cwd: &Path, check: DirCheck<'_>) -> Result<Granted, CliError> {
    let mut notes = Vec::new();
    let root = match check {
        DirCheck::Project(root) => Some(root),
        DirCheck::Noted => None,
    };
    let run_help = root.is_none();
    let mut check = |flag: ListFlag, program: Option<&str>, dir: &String| {
        let path = cwd.join(dir);
        let found = std::fs::canonicalize(&path)
            .and_then(|real| std::fs::metadata(&real).map(|metadata| (real, metadata)));
        let fault = match found {
            Ok((real, metadata)) if metadata.is_dir() => {
                if let Some(root) = root
                    && leaves_project(&path, &real, root)
                {
                    return Err(CliError::LeavesProject {
                        flag,
                        program: program.map(str::to_owned),
                        dir: dir.clone(),
                        real,
                    });
                }
                if let Some(root) = root
                    && let Some(entry) = into_unnamed_entry(&path, &real, root)
                {
                    return Err(CliError::LinksIntoEntry {
                        flag,
                        program: program.map(str::to_owned),
                        dir: dir.clone(),
                        entry,
                    });
                }
                let id = FileId::of(&metadata);
                notes.extend(grant_note(flag, program, dir, &path, &real));
                return Ok((path, GrantedDir { real, id }));
            }
            Ok(_) => DirFault::NotADirectory,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => DirFault::Missing,
            Err(error) if error.kind() == std::io::ErrorKind::NotADirectory => {
                DirFault::NotADirectory
            }
            Err(error) => DirFault::Unreadable(error),
        };
        Err(CliError::NoDir {
            flag,
            path,
            fault,
            run_help,
        })
    };
    let mut resolved = Vec::new();
    let mut granted = |flag: DirFlag, list: &BTreeSet<String>| {
        list.iter()
            .map(|dir| {
                let (path, granted) = check(flag.into(), None, dir)?;
                resolved.push(GrantedFlagDir {
                    flag,
                    dir: dir.clone(),
                    real: granted.real.clone(),
                });
                Ok((path, granted))
            })
            .collect::<Result<BTreeMap<_, _>, CliError>>()
    };
    let fs = FsGrant {
        read: granted(DirFlag::Read, &dirs.read)?,
        write: granted(DirFlag::Write, &dirs.write)?,
        temp: false,
    };
    let exec_roots = granted(DirFlag::RunIn, &dirs.run_in)?;
    let mut run_writes = Vec::new();
    for (program, listed) in &dirs.run_write {
        for dir in listed {
            let (_, granted) = check(ListFlag::RunWrite, Some(program), dir)?;
            run_writes.push(RunWriteDir {
                named: program.clone(),
                dir: dir.clone(),
                real: granted.real,
            });
        }
    }
    Ok(Granted {
        dirs: GrantedDirs { fs, exec_roots },
        notes,
        resolved,
        run_writes,
    })
}

/// Whether `path`, a directory typed for a grant flag resolved against
/// the project's `root` (a real path), lies inside the project, by its
/// text with its `.` and `..` resolved as written, or through a symlink to
/// the project or a directory in it on the way (`$PWD/src` where the
/// working directory's path holds a symlink), while `real`, its real path,
/// lies outside it: it leads out of the project through a symlink. The
/// ancestors are resolved only for a path whose real path is outside, so
/// a path inside costs nothing more.
///
/// Kind: a native check of what the trusted command line means, before any
/// project code runs (adversary: the project's tree, a committed symlink
/// like `src -> ~`; asset: whatever the link leads to). Defeated by the
/// user typing the outside path, which is their choice, and by a process
/// outside the run swapping a path between the check and the box, outside
/// the threat model.
fn leaves_project(path: &Path, real: &Path, root: &Path) -> bool {
    !real.starts_with(root)
        && normalize(path).ancestors().any(|ancestor| {
            ancestor.starts_with(root)
                || std::fs::canonicalize(ancestor).is_ok_and(|real| real.starts_with(root))
        })
}

/// The path beneath the project's `root` (a real path) that `real`, the
/// real path of `path`, a directory typed for a grant flag, lies at, when
/// its first component is an entry the box leaves out ([`is_left_out`]: a
/// dot-entry or `node_modules`) and the text `path` names, beneath
/// the root, doesn't start with that same entry: it leads there through a
/// symlink, like `src/fixtures -> ../.git`. The text beneath the root is
/// the path with its `.` and `..` resolved as written, or, reached through
/// a symlink to the root itself (`$PWD` holding one), what follows it;
/// a path typed outside the project names no entry. The text is read only
/// for a real path in such an entry, so any other costs nothing more.
///
/// Kind: as [`leaves_project`]'s (asset: `.git`, whose hooks the next
/// unconfined git command runs, and `node_modules`); defeated by naming
/// the entry, the command line's own choice.
fn into_unnamed_entry(path: &Path, real: &Path, root: &Path) -> Option<PathBuf> {
    let beneath = real.strip_prefix(root).ok()?;
    let entry = beneath.components().next()?.as_os_str();
    if !is_left_out(entry) {
        return None;
    }
    let text = normalize(path);
    let typed = text
        .strip_prefix(root)
        .ok()
        .map(Path::to_path_buf)
        .or_else(|| {
            text.ancestors()
                .find(|ancestor| std::fs::canonicalize(ancestor).is_ok_and(|real| real == root))
                .and_then(|alias| text.strip_prefix(alias).ok().map(Path::to_path_buf))
        });
    let named = typed
        .as_deref()
        .and_then(|typed| typed.components().next())
        .is_some_and(|first| first.as_os_str() == entry);
    (!named).then(|| beneath.to_path_buf())
}

/// The note, if one is due, that `flag` listing `dir`, the text typed,
/// which is `path` resolved against the working directory, grants `real`,
/// its real path as the run starts: `note: --allow-read=<dir> grants
/// <real>`, or for `--allow-run-write=` with its `program`,
/// `note: --allow-run-write=<program>:<dir> grants <real>`, each escaped
/// ([`escape_controls`]), when `real` isn't `path`
/// with its `.` and `..` resolved by their text, so the path passes through
/// a symlink. A refusal names a path the program chose, and one copied into
/// a flag can lead through a symlink to another directory than it names.
///
/// Every symlink is noted, one in a directory above the working directory
/// too, as a symlinked home is: which symlinks the person made is past
/// knowing, and the note is fixed by typing the real path, or a path
/// relative to the working directory, which is real already.
fn grant_note(
    flag: ListFlag,
    program: Option<&str>,
    dir: &str,
    path: &Path,
    real: &Path,
) -> Option<String> {
    (normalize(path) != real).then(|| {
        let program = program.map_or_else(String::new, |program| {
            format!("{}:", escape_controls(program))
        });
        format!(
            "note: {flag}={program}{} grants {}",
            escape_controls(dir),
            escape_controls(&real.to_string_lossy())
        )
    })
}
/// Where `gro run` reads the environment variables it hands the runtime:
/// the process's environment ([`ProcessEnvironment`]), or a test's.
pub trait Environment {
    /// The value of the variable `name`, if it's set.
    fn var(&self, name: &str) -> Option<OsString>;
    /// Every variable, in the order the environment holds them.
    fn vars(&self) -> Vec<(OsString, OsString)>;
}

/// The process's own environment.
pub struct ProcessEnvironment;

impl Environment for ProcessEnvironment {
    fn var(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        std::env::vars_os().collect()
    }
}

/// The options a run as `spec` says starts with: the authority it grants
/// ([`authority`]), `fs` among them, and the environment variables that
/// authority reaches, read from `environment` now, once ([`env_vars`]),
/// and those a child may be passed ([`spawn_env`]); the OS's temporary
/// directory when the authority makes temporary directories, read from
/// `environment` too, resolved against `cwd` ([`temp_dir`]), by its real
/// path now ([`real_temp_dir`]); the exit step [`exit_now`]; its
/// arguments and conditions; and the runtime's name and version.
pub fn runtime_options(
    spec: &RunSpec<'_>,
    environment: &impl Environment,
    dirs: GrantedDirs,
    cwd: &Path,
) -> RuntimeOptions {
    let temp = matches!(
        spec.grant,
        RunGrant::All | RunGrant::Named(NamedGrant { temp: true, .. })
    );
    let env = env_vars(spec.grant, environment);
    let spawn_env = match spec.grant {
        // the same read, every variable
        RunGrant::All => env.clone(),
        RunGrant::Named(NamedGrant { run, run_env, .. }) => {
            let granted = !run.is_empty() || !dirs.exec_roots.is_empty();
            let mut forwards = run_env.clone();
            for need in spec.needs.programs.values() {
                forwards.extend(need.pass_env.iter().cloned());
            }
            let mut whole = false;
            for program in spec.programs.values() {
                match program {
                    ProgramGrant::Table {
                        pass_env: PassEnvGrant::Names(names),
                        ..
                    } => forwards.extend(names.iter().cloned()),
                    ProgramGrant::Table {
                        pass_env: PassEnvGrant::All { .. },
                        ..
                    } => whole = true,
                    ProgramGrant::Flag { .. } => {}
                }
            }
            spawn_env(granted, &forwards, whole, environment)
        }
    };
    RuntimeOptions {
        authority: authority(spec, dirs),
        env,
        spawn_env,
        temp_dir: temp.then(|| real_temp_dir(&cwd.join(temp_dir(environment).0))),
        denied_write_cause: None,
        exit_step: Some(exit_now),
        conditions: spec.conditions,
        snapshot: STARTUP_SNAPSHOT,
        web_scripts: build_web_scripts(),
        embed: Some(load_embed),
        console: console_options(spec),
        args: spec.args.to_vec(),
        runtime_version: RUNTIME_VERSION.to_owned(),
    }
}

/// The console of a run as `spec` says: colored by the environment and each
/// stream ([`color::console_colors`]), and, unless it's `-A`'s, escaped on a
/// stream that is a terminal, in a run's box or in none. A command of Gro's
/// reports its own failures through it, so its messages to stderr reset a
/// style left on ([`ConsoleOptions::resets_styles`]).
fn console_options(spec: &RunSpec<'_>) -> ConsoleOptions {
    let grant = spec.grant;
    let mut console = color::console_colors();
    console.resets_styles = spec.verb;
    if !matches!(grant, RunGrant::All) {
        console.stdout.escapes = std::io::stdout().is_terminal();
        console.stderr.escapes = std::io::stderr().is_terminal();
    }
    console
}

/// The authority `spec`'s grant gives: unconfined for `-A`, which reads
/// and writes every directory, `fs`'s directories adding nothing; else the
/// project's own modules granted the args host module, the exit host
/// module, the stdin, stdout, and stderr host modules, the fs host module, reading
/// the project's tree and the directories `dirs` grants as it grants them,
/// and, when the grant names any variable, or `spec.verb`, the env
/// host module with those names, and, when it names any program or exec
/// root, or `spec.verb`, the spawn host module with those programs,
/// each by the table's policy where `spec.programs` holds one, else
/// forwarded what `--allow-run-env=` lists and what its program-needs rows
/// pass (`spec.needs`), and exec roots, each forwarded
/// what `--allow-run-env=` lists; and, when the grant names any host, the net
/// host module with those hosts; with the packages the project's policy file
/// accepts, whose grants are none of the run's.
pub fn authority(spec: &RunSpec<'_>, dirs: GrantedDirs) -> Authority {
    let GrantedDirs { fs, exec_roots } = dirs;
    match spec.grant {
        RunGrant::All => Authority::Unconfined,
        RunGrant::Named(NamedGrant {
            env,
            temp,
            run,
            run_env,
            net,
        }) => Authority::Confined {
            project: Grants {
                args: Some(ArgsGrant {}),
                exit: Some(ExitGrant {}),
                stdin: Some(StdinGrant {}),
                stdout: Some(StdoutGrant {}),
                stderr: Some(StderrGrant {}),
                env: (spec.verb || !env.is_empty()).then(|| EnvGrant { names: env.clone() }),
                fs: Some(FsGrant { temp: *temp, ..fs }),
                spawn: (spec.verb || !run.is_empty() || !exec_roots.is_empty()).then(|| {
                    SpawnGrant {
                        programs: run
                            .iter()
                            .map(|name| {
                                let program =
                                    spec.programs.get(name).cloned().unwrap_or_else(|| {
                                        ProgramGrant::Flag {
                                            forward: run_env.iter().cloned().collect(),
                                            unflagged: spec.needs.pass_env(name).to_vec(),
                                        }
                                    });
                                (name.clone(), program)
                            })
                            .collect(),
                        exec_roots: exec_roots
                            .into_iter()
                            .map(|(path, dir)| {
                                let forward = run_env.iter().cloned().collect();
                                (path, ExecRootGrant { dir, forward })
                            })
                            .collect(),
                    }
                }),
                // each was checked as its flag was read
                net: (!net.is_empty())
                    .then(|| NetGrant::of(net.iter().map(String::as_str)))
                    .flatten(),
            },
            packages: spec.packages.to_vec(),
        },
    }
}

/// The environment variables a confined run's children may be passed,
/// read from `environment`: none when the run grants no program and no
/// exec root, as `granted` says; every variable whose name the env host
/// module could ask for when a program it grants may be passed the whole
/// environment, as `whole` says, read as `-A` reads them; else the base
/// set every child is given ([`CHILD_BASE_ENV`]), then each exact name
/// `run_env` lists, each asked for by name, and, only when it lists a
/// glob, every variable a glob covers, from the whole environment's
/// listing, each whose name the env host module could ask for. A value
/// that isn't UTF-8 is decoded with U+FFFD in place of each invalid
/// sequence, as Node reads one.
fn spawn_env(
    granted: bool,
    run_env: &BTreeSet<EnvPattern>,
    whole: bool,
    environment: &impl Environment,
) -> EnvVars {
    if !granted {
        return EnvVars::default();
    }
    if whole {
        return env_vars(&RunGrant::All, environment);
    }
    let exact = run_env.iter().filter_map(|pattern| match pattern {
        EnvPattern::Exact(name) => Some(name.as_str()),
        EnvPattern::Prefix(_) => None,
    });
    let mut read: Vec<(String, OsString)> = CHILD_BASE_ENV
        .into_iter()
        .chain(exact)
        .filter_map(|name| Some((name.to_owned(), environment.var(name)?)))
        .collect();
    if run_env
        .iter()
        .any(|pattern| matches!(pattern, EnvPattern::Prefix(_)))
    {
        read.extend(environment.vars().into_iter().filter_map(|(name, value)| {
            let name = name.into_string().ok()?;
            let globbed = run_env
                .iter()
                .any(|pattern| matches!(pattern, EnvPattern::Prefix(_)) && pattern.covers(&name));
            (globbed && env_name_fault(&name, true).is_none()).then_some((name, value))
        }));
    }
    read.into_iter()
        .map(|(name, value)| (name, value.to_string_lossy().into_owned()))
        .collect()
}

/// The OS's temporary directory, as Node's `os.tmpdir()` names it, read
/// from `environment`: the first of `TMPDIR`, `TMP`, and `TEMP` that's set
/// and not empty, else `/tmp`, a trailing `/` dropped but from `/` itself;
/// and the variable that named it, none for the default. A value that isn't
/// UTF-8 is decoded with U+FFFD in place of each invalid sequence, as Node
/// reads one.
pub fn temp_dir(environment: &impl Environment) -> (PathBuf, Option<&'static str>) {
    let set = ["TMPDIR", "TMP", "TEMP"].into_iter().find_map(|name| {
        let value = environment.var(name)?.to_string_lossy().into_owned();
        (!value.is_empty()).then_some((value, name))
    });
    let (mut dir, variable) = set.map_or_else(
        || ("/tmp".to_owned(), None),
        |(dir, name)| (dir, Some(name)),
    );
    if dir.len() > 1 && dir.ends_with('/') {
        dir.pop();
    }
    (PathBuf::from(dir), variable)
}

/// `dir`, the OS's temporary directory, an absolute path, by its real path
/// as the run starts, so `fs.temp_dir`, which refuses a symlink on it,
/// makes its directories where it led then and never where a symlink the
/// run made since leads. With nothing there now, it's `dir` with its `.`
/// and `..` resolved by their text ([`normalize`]): `fs.temp_dir` fails
/// on it until the run makes it, by no symlink, and always when a symlink
/// is on it.
pub fn real_temp_dir(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| normalize(dir))
}

/// The environment variables `grant` reaches, read from `environment`:
/// each name `--allow-env=` granted that's set, asked for by name and no
/// other read, or, under `-A`, every variable whose name the env host
/// module could ask for (UTF-8, as a JS string is, and neither empty nor
/// holding a `=`). A value that isn't UTF-8 is decoded with U+FFFD in place
/// of each invalid sequence, as Node reads one.
fn env_vars(grant: &RunGrant, environment: &impl Environment) -> EnvVars {
    let read = |(name, value): (String, OsString)| (name, value.to_string_lossy().into_owned());
    match grant {
        RunGrant::Named(NamedGrant { env, .. }) => env
            .iter()
            .filter_map(|name| Some((name.clone(), environment.var(name)?)))
            .map(read)
            .collect(),
        RunGrant::All => environment
            .vars()
            .into_iter()
            .filter_map(|(name, value)| {
                let name = name.into_string().ok()?;
                env_name_fault(&name, true)
                    .is_none()
                    .then_some((name, value))
            })
            .map(read)
            .collect(),
    }
}

#[cfg(test)]
mod tests;
