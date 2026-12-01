//! `cargo xtask bench`: run a measurement suite and append its record to the
//! history, or report on the history, or run an A/B against a base revision.
//!
//! `cargo xtask bench <suite.json>` runs the suite with `gro_bench` and
//! appends the record to [`HISTORY`] (`--history` writes elsewhere, relative
//! to the current directory); its copies of collections and projects go
//! under [`BENCH_DIR`]. When a runtime is `fgro` (named so, or with a program
//! named so), it first builds the release snapshot `fgro` (as
//! `build --release`, cached when nothing changed) and refuses the run unless
//! that program is the binary just built, so a stale, debug, or snapshot-less
//! build is never timed; the release build is refused when its `--version`
//! names a measurement build. After the summary it prints each `fgro` row's
//! median against its gate row (warm rows against `node_compile_cache`, cold
//! ones against `node`, `deno` beside), or, for a suite with its own `gate`,
//! each of the gate's runtimes against its incumbent: a report that fails
//! nothing, and a suite with no gate row for its `fgro` rows prints none.
//! `--samples N` replaces the suite's sample count (even), which
//! the record's config hash then carries. `--attest-quiet` records that the
//! machine was quieted by hand.
//!
//! The record's `mode` says what each sample measured beside wall time; the
//! flags don't combine:
//!
//! - `--phases` builds `fgro` with its `phases` feature too
//!   (`<target>/gro_snapshot/release-phases/fgro`), runs it in place of each
//!   `fgro` runtime, and records each sample's phase durations
//!   (`gro_bench::phases`)
//! - `--counters` runs each sample under `perf stat` and records its
//!   instructions and cycles (`gro_bench::counters`), refusing when perf
//!   can't count them in full
//!
//! A suite with `prices` builds `fgro` with its `prices` feature
//! (`<target>/gro_snapshot/release-prices/fgro`), refuses it unless its
//! `--version` says `, prices`, runs it in place of every runtime (each must
//! be `fgro`), and prints the price table (`gro_bench::prices`); it takes
//! `--counters`, not `--phases` or `--base`. The record carries the size of
//! the release build's snapshot, which a suite's `budgets` can limit with the
//! executable's sizes: a run over one fails before its samples.
//!
//! `--counters --base <rev>` is the A/B for the perf rule ([`base`]): it
//! builds the release snapshot `fgro` at `rev` in a clone outside the
//! checkout, runs each `fgro` runtime beside a copy on that build
//! (`<name>_base`), interleaved, with every other runtime left out, and
//! prints each row's instruction, cycle, and wall medians against the base's,
//! flagging an instruction move past 2%. It records nothing.
//!
//! `cargo xtask bench report` reads the history (`--history` too) and prints,
//! per suite version and mode, each row's latest record against the one
//! before it and the last attested one (`gro_bench::report`).

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use gro_bench::error::BenchError;
use gro_bench::record::{GitState, Machine, MachineQuiet, RunRecord};
use gro_bench::run::{Measure, RunContext, run as run_suite};
use gro_bench::suite::{Runtime, Suite};

use crate::check::fetch_v8;
use crate::cmd::{CargoDirs, Profile, StepResult};
use crate::error::XtaskError;
use crate::snapshot::{self, Measurement};
use crate::{Bench, REPORT};

pub mod base;

/// The measurement history, relative to the root: one JSON line per run,
/// append-only, beside the harness that writes it.
pub const HISTORY: &str = "crates/gro_bench/history.jsonl";

/// Where a bench writes, relative to the root: its copies of corpora
/// collections and projects, and its sample files, under the gitignored
/// `target/`.
const BENCH_DIR: &str = "target/bench";

/// What `cargo xtask bench` was asked to do, parsed from its flags once, so
/// no combination they refuse reaches the run.
#[derive(Debug, PartialEq, Eq)]
enum BenchPlan {
    /// `report`: read the history.
    Report { history: Option<PathBuf> },
    /// Run the suite at `suite`.
    Run {
        suite: PathBuf,
        history: Option<PathBuf>,
        attest_quiet: bool,
        samples: Option<u32>,
        requested: Requested,
    },
}

/// The run the flags ask for, before the suite says whether it's a prices
/// run ([`Requested::for_suite`]).
#[derive(Debug, PartialEq, Eq)]
enum Requested {
    /// A run whose record is appended, measuring as `Recorded` says.
    Record(Recorded),
    /// `--counters --base <rev>`: each fgro row beside a build at `rev`,
    /// built under `dir` (`--base-dir`), recording nothing.
    Ab { rev: String, dir: Option<PathBuf> },
}

/// What a run measures and what becomes of its record: the [`Requested`]
/// run, or a prices suite's.
#[derive(Debug, PartialEq, Eq)]
enum RunKind {
    /// A run whose record is appended, measuring as `Recorded` says.
    Record(Recorded),
    /// `--counters --base <rev>`: each fgro row beside a build at `rev`,
    /// built under `dir` (`--base-dir`), recording nothing.
    Ab { rev: String, dir: Option<PathBuf> },
    /// A prices suite's run, under `perf stat` when `counters`; its record
    /// is appended.
    Prices { counters: bool },
}

/// What a recorded run measures beside wall time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorded {
    Wall,
    /// `--phases`.
    Phases,
    /// `--counters`.
    Counters,
}

impl BenchPlan {
    /// Parses the flags, refusing those that don't combine; `vars` are the
    /// names of the environment's variables, which an A/B checks.
    fn parse(args: Bench, vars: impl IntoIterator<Item = String>) -> Result<Self, XtaskError> {
        let usage = |message: &str| Err(XtaskError::bench_usage(message));
        if args.suite == Path::new(REPORT) {
            if args.attest_quiet
                || args.phases
                || args.counters
                || args.base.is_some()
                || args.base_dir.is_some()
                || args.samples.is_some()
            {
                return usage("`report` takes only --history");
            }
            return Ok(Self::Report {
                history: args.history,
            });
        }
        if args.phases && args.counters {
            return usage("--phases and --counters measure apart: a phases build counts more");
        }
        if args.base.is_some() && !args.counters {
            return usage("--base compares instruction counts, so it needs --counters");
        }
        if args.base_dir.is_some() && args.base.is_none() {
            return usage("--base-dir is where --base builds, so it needs --base");
        }
        let requested = match args.base {
            Some(rev) => {
                let set = base::codegen_overrides(vars);
                if !set.is_empty() {
                    return usage(&format!(
                        "--base builds the base from a cleared environment, so the head's build would take \
                         {} and the base's wouldn't; unset them for the A/B",
                        set.join(", ")
                    ));
                }
                Requested::Ab {
                    rev,
                    dir: args.base_dir,
                }
            }
            None if args.phases => Requested::Record(Recorded::Phases),
            None if args.counters => Requested::Record(Recorded::Counters),
            None => Requested::Record(Recorded::Wall),
        };
        Ok(Self::Run {
            suite: args.suite,
            history: args.history,
            attest_quiet: args.attest_quiet,
            samples: args.samples,
            requested,
        })
    }
}

impl Requested {
    /// The kind of run `suite` makes of this one: a prices suite's is
    /// [`RunKind::Prices`], every runtime of it fgro, and refuses `--phases`
    /// and `--base`, which would replace the priced build.
    fn for_suite(self, suite: &Suite) -> Result<RunKind, XtaskError> {
        if suite.prices.is_none() {
            return Ok(match self {
                Self::Record(recorded) => RunKind::Record(recorded),
                Self::Ab { rev, dir } => RunKind::Ab { rev, dir },
            });
        }
        if let Some(runtime) = suite.runtimes.iter().find(|runtime| !is_fgro(runtime)) {
            return Err(XtaskError::bench_usage(format!(
                "a prices suite prices fgro's defaults, and its runtime `{}` isn't fgro",
                runtime.name
            )));
        }
        match self {
            Self::Record(Recorded::Wall) => Ok(RunKind::Prices { counters: false }),
            Self::Record(Recorded::Counters) => Ok(RunKind::Prices { counters: true }),
            Self::Record(Recorded::Phases) | Self::Ab { .. } => Err(XtaskError::bench_usage(
                "a prices suite runs the priced build, which --phases and --base would replace",
            )),
        }
    }
}

/// Runs a suite, prints a summary, and appends the record to the history;
/// or, with `report`, reports on the history; or, with `--base`, runs the
/// A/B and prints it.
pub fn bench(root: &Path, args: Bench) -> StepResult {
    let plan = BenchPlan::parse(
        args,
        std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()),
    )?;
    let (suite_path, history, attest_quiet, samples, requested) = match plan {
        BenchPlan::Report { history } => return bench_report(root, history),
        BenchPlan::Run {
            suite,
            history,
            attest_quiet,
            samples,
            requested,
        } => (suite, history, attest_quiet, samples, requested),
    };
    let history = history_path(root, history)
        .map_err(|error| XtaskError::bench_input(format!("invalid --history: {error}")))?;
    let suite_dir = suite_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut suite = load_suite(&suite_path, samples)?;
    let kind = requested.for_suite(&suite)?;
    // before the head's release build, so a wrong --base or --base-dir is refused first
    let base_target = base_target(root, &kind)?;
    let release = build_fgro(root, &suite, suite_dir)?;
    let fgro_names: BTreeSet<String> = suite
        .runtimes
        .iter()
        .filter(|runtime| is_fgro(runtime))
        .map(|runtime| runtime.name.clone())
        .collect();
    let snapshot = release
        .as_ref()
        // beside the release binary, as `cargo xtask build` writes it
        .map(|release| release.binary.with_file_name("snapshot.bin"));
    let measure = measure_for(root, &kind, release.as_ref(), &fgro_names, &mut suite)?;
    let base = prepare_base(root, base_target, &fgro_names, &mut suite)?;
    let git = GitState::read(root, &history)?;
    let context = RunContext {
        git,
        machine: Machine::detect(),
        machine_quiet: if attest_quiet {
            MachineQuiet::Attested
        } else {
            MachineQuiet::Unchecked
        },
        work_dir: root.join(BENCH_DIR),
        measure,
        snapshot,
    };
    println!(
        "[xtask] bench {} v{}: {} rows plus the noise row, {} samples each, interleaved",
        suite.name,
        suite.version,
        suite.rows().count(),
        suite.samples,
    );
    let record = run_suite(&suite, suite_dir, context)?;
    if base.is_none() {
        record.append_to(&history)?;
    }
    print_outcome(&suite, &record, base.as_ref(), &history);
    Ok(())
}

/// Loads the suite at `path`, with its sample count replaced by `samples`
/// (`--samples`) and checked again when given.
fn load_suite(path: &Path, samples: Option<u32>) -> Result<Suite, XtaskError> {
    let mut suite = Suite::load(path)?;
    if let Some(samples) = samples {
        let Some(samples) = NonZeroU32::new(samples) else {
            return Err(XtaskError::bench_usage("--samples is at least 2"));
        };
        suite.samples = samples;
        suite.validate()?;
    }
    Ok(suite)
}

/// What `kind`'s samples measure beside wall time, after building and
/// swapping in the measurement build a prices or phases run times.
fn measure_for(
    root: &Path,
    kind: &RunKind,
    release: Option<&Release>,
    fgro_names: &BTreeSet<String>,
    suite: &mut Suite,
) -> Result<Measure, XtaskError> {
    Ok(match kind {
        RunKind::Record(Recorded::Wall) => Measure::Wall,
        RunKind::Record(Recorded::Counters) | RunKind::Ab { .. } => Measure::Counters,
        RunKind::Prices { counters } => {
            // can't fire: `for_suite` makes a prices run only when every
            // runtime is fgro, and a valid suite has at least one, so the
            // release was built
            let Some(release) = release else {
                return Err(XtaskError::bench_input("a prices suite runs no fgro"));
            };
            measurement_build(root, release, Measurement::Prices, fgro_names, suite)?;
            if *counters {
                Measure::Counters
            } else {
                Measure::Wall
            }
        }
        RunKind::Record(Recorded::Phases) => {
            let Some(release) = release else {
                return Err(XtaskError::bench_usage(
                    "--phases times fgro's phases, and the suite runs no fgro",
                ));
            };
            measurement_build(root, release, Measurement::Phases, fgro_names, suite)?;
            Measure::Phases {
                runtimes: fgro_names.clone(),
            }
        }
    })
}

/// An A/B's revision, the commit it names, and its base dir.
struct BaseTarget {
    rev: String,
    sha: String,
    dir: PathBuf,
}

/// For an A/B, its revision, the commit it names in the checkout at `root`
/// ([`base::resolve`]), and its base dir, the dir refused unless it's one the
/// bench may take ([`base::check`]), the revision unless it names a commit,
/// and the dir's clone unless it holds that commit ([`base::check_clone`]),
/// before anything is built or written; `None` for any other run.
fn base_target(root: &Path, kind: &RunKind) -> Result<Option<BaseTarget>, XtaskError> {
    let RunKind::Ab { rev, dir } = kind else {
        return Ok(None);
    };
    let dir = base::base_dir(dir.clone())?;
    base::check(&dir)?;
    let sha = base::resolve(root, rev)?;
    base::check_clone(root, &dir, rev, &sha)?;
    Ok(Some(BaseTarget {
        rev: rev.clone(),
        sha,
        dir,
    }))
}

/// For an A/B, `target`, builds the base at its revision and replaces
/// `suite` with the A/B's ([`base_suite`]), returning what it compares
/// against; `None` for any other run.
fn prepare_base(
    root: &Path,
    target: Option<BaseTarget>,
    fgro_names: &BTreeSet<String>,
    suite: &mut Suite,
) -> Result<Option<BaseRun>, XtaskError> {
    let Some(BaseTarget { rev, sha, dir }) = target else {
        return Ok(None);
    };
    if fgro_names.is_empty() {
        return Err(XtaskError::bench_usage(
            "--base compares fgro builds, and the suite runs no fgro",
        ));
    }
    let lock = base::take(&dir)?;
    let built = base::build(root, &dir, &sha, &lock)?;
    *suite = base_suite(suite, fgro_names, &built.binary);
    // the toolchain the head's build ran: this process's, which
    // `cargo xtask` started under the checkout's pin
    let mut rustc = Command::new("rustc");
    rustc.current_dir(root);
    let head_rustc = base::rustc_version(rustc)?;
    Ok(Some(BaseRun {
        rev,
        sha,
        rustc: built.rustc,
        head_rustc,
        _lock: lock,
    }))
}

/// Prints a finished run: the kernel-counting note when perf counted user
/// space alone, the summary, then the A/B's table for an A/B, or else the
/// prices or gate table and where the record went.
fn print_outcome(suite: &Suite, record: &RunRecord, base: Option<&BaseRun>, history: &Path) {
    if let Some(tool) = &record.counters
        && !tool
            .events
            .iter()
            .any(|event| event == gro_bench::counters::KERNEL_EVENT)
    {
        println!(
            "[xtask] perf can't count the kernel's instructions for this user (`perf_event_paranoid` above 1), so this run counted user space alone"
        );
    }
    print!("{}", gro_bench::summary::summary(record));
    if let Some(base) = base {
        println!(
            "\n[xtask] A/B: this checkout ({}{}) against --base {} ({}), same session, interleaved",
            record.git.sha.get(..12).unwrap_or(&record.git.sha),
            if record.git.dirty { "-dirty" } else { "" },
            base.rev,
            base.sha,
        );
        println!(
            "[xtask] toolchains: this checkout {}, the base {}",
            base.head_rustc, base.rustc
        );
        let (table, flagged) = gro_bench::summary::ab_table(record, BASE_SUFFIX);
        print!("{table}");
        if flagged > 0 {
            println!("[xtask] {flagged} row(s) moved past the perf rule");
        }
        println!("[xtask] an A/B records nothing");
        return;
    }
    if let Some(prices) = &suite.prices {
        println!();
        print!("{}", gro_bench::prices::table(record, prices));
    } else if record.mode == gro_bench::record::Mode::Wall {
        print!("{}", gro_bench::summary::gate(suite, record, is_fgro));
    } else {
        println!("\n(no gate table: it reads wall times, which this mode's processes inflate)");
    }
    println!("[xtask] appended the record to {}", history.display());
}

/// Builds the snapshot `fgro` with `measurement`'s feature and runs it in
/// place of each fgro runtime (`fgro_names`) of `suite`, refusing a priced
/// build whose `--version` doesn't say so.
fn measurement_build(
    root: &Path,
    release: &Release,
    measurement: Measurement,
    fgro_names: &BTreeSet<String>,
    suite: &mut Suite,
) -> StepResult {
    let built = snapshot::build(root, &release.dirs, Profile::Release, measurement, &[])
        .map_err(XtaskError::in_bench_build)?
        .binary;
    if measurement == Measurement::Prices {
        require_marker(&built, PRICES_MARKER)?;
    }
    for runtime in &mut suite.runtimes {
        if fgro_names.contains(&runtime.name) {
            runtime.program = built.display().to_string();
        }
    }
    println!();
    Ok(())
}

/// The suite an A/B runs: its fgro runtimes (`fgro_names`), each beside a
/// copy named `<name>_base` running `base_binary`, and nothing else, with no
/// `parity` or `gate`, since the copies are the comparison. A workload that
/// names its runtimes runs under the copy of each fgro runtime it names,
/// and none that names no fgro runtime is left.
fn base_suite(suite: &Suite, fgro_names: &BTreeSet<String>, base_binary: &Path) -> Suite {
    let mut suite = suite.clone();
    let base_name = |name: &str| format!("{name}{BASE_SUFFIX}");
    suite.runtimes = suite
        .runtimes
        .iter()
        .filter(|runtime| fgro_names.contains(&runtime.name))
        .flat_map(|runtime| {
            let mut base = runtime.clone();
            base.name = base_name(&runtime.name);
            base.program = base_binary.display().to_string();
            [runtime.clone(), base]
        })
        .collect();
    suite.workloads.retain_mut(|workload| {
        let Some(names) = &mut workload.runtimes else {
            return true;
        };
        *names = names
            .iter()
            .filter(|name| fgro_names.contains(*name))
            .flat_map(|name| [name.clone(), base_name(name)])
            .collect();
        !names.is_empty()
    });
    suite.parity.clear();
    suite.gate = None;
    suite
}

/// The suffix of an A/B's base copy of a runtime.
const BASE_SUFFIX: &str = "_base";

/// What an A/B compared against.
#[derive(Debug)]
struct BaseRun {
    /// `--base` as given.
    rev: String,
    sha: String,
    /// The `rustc --version` line of the base's toolchain.
    rustc: String,
    /// The `rustc --version` line of the head's.
    head_rustc: String,
    /// The base dir's lock, held from the base's build to the end of the
    /// run.
    _lock: gro_bench::lock::DirLock,
}

/// Prints the report on the history (`--history`, or the default).
fn bench_report(root: &Path, history: Option<PathBuf>) -> StepResult {
    let history = history_path(root, history)
        .map_err(|error| XtaskError::report_input(format!("invalid --history: {error}")))?;
    let text = fs::read_to_string(&history).map_err(|error| {
        XtaskError::report_input(format!("cannot read {}: {error}", history.display()))
    })?;
    println!("[xtask] the history {}", history.display());
    print!("{}", gro_bench::report::report(&text));
    Ok(())
}

/// The runtime the bench builds before it runs: gro's own `fgro`.
const FGRO: &str = "fgro";

/// Whether a runtime is `fgro`, by its name or its program's file name. One
/// rule for both the build-and-refuse check and the gate report, so a runtime
/// can't pass as `fgro` in one and not the other.
fn is_fgro(runtime: &Runtime) -> bool {
    runtime.name == FGRO || Path::new(&runtime.program).file_name() == Some(OsStr::new(FGRO))
}

/// The release snapshot `fgro` a bench built, and cargo's target directory
/// it was built in, which a measurement build reuses.
#[derive(Debug)]
struct Release {
    /// The binary, canonical.
    binary: PathBuf,
    dirs: CargoDirs,
}

/// Builds the release snapshot `fgro` when the suite has an `fgro` runtime
/// ([`is_fgro`]), and refuses the run unless each one's program is the binary
/// just built: the only `fgro` worth timing is the release build with its
/// startup snapshot, the one path that verifies the release V8 library.
/// Building first (cached when nothing changed) means a stale or debug binary
/// is never timed. A compile that fails exits `2`, since the run can't go
/// ahead until it's fixed ([`XtaskError::in_bench_build`]); a failed fetch,
/// read, or write keeps its own code. Returns the build, when the suite has
/// an `fgro`.
fn build_fgro(root: &Path, suite: &Suite, suite_dir: &Path) -> Result<Option<Release>, XtaskError> {
    if !suite.runtimes.iter().any(is_fgro) {
        return Ok(None);
    }
    let dirs = fetch_v8(root)?;
    let built = snapshot::build(root, &dirs, Profile::Release, Measurement::None, &[])
        .map_err(XtaskError::in_bench_build)?
        .binary;
    let built = built.canonicalize().map_err(|error| {
        XtaskError::Failed(format!("bench failed: {}: {error}", built.display()))
    })?;
    check_fgro_programs(suite, suite_dir, &built)?;
    refuse_measurement_build(&built)?;
    println!();
    Ok(Some(Release {
        binary: built,
        dirs,
    }))
}

/// The marker a phases build's `--version` line carries.
const PHASES_MARKER: &str = ", phases";

/// The marker a priced build's `--version` line carries.
const PRICES_MARKER: &str = ", prices";

/// What a `--version` probe printed: its exit status, and its stdout and
/// stderr, each decoded lossily and trimmed.
struct VersionOutput {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

/// Runs `command` with `--version` appended and stdin on the null device,
/// failing only when it can't be spawned; each caller judges the output.
fn probe_version(command: &mut Command) -> io::Result<VersionOutput> {
    let output = command.arg("--version").stdin(Stdio::null()).output()?;
    Ok(VersionOutput {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// What `built --version` prints to stdout, trimmed, failing when it can't
/// be spawned or exits unsuccessfully, with the stderr that says why, or the
/// stdout when stderr is empty, or neither when it printed nothing (as when
/// killed by a signal).
fn version_line(built: &Path) -> Result<String, XtaskError> {
    let output = probe_version(&mut Command::new(built)).map_err(|source| XtaskError::Spawn {
        display: format!("{} --version", built.display()),
        source,
    })?;
    if !output.status.success() {
        let why = if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        let why = if why.is_empty() {
            String::new()
        } else {
            format!(": {why}")
        };
        return Err(XtaskError::bench_input(format!(
            "{} doesn't run ({}){why}",
            built.display(),
            output.status,
        )));
    }
    Ok(output.stdout)
}

/// Refuses a release build that is a measurement build (phases or priced),
/// which a feature unified in from elsewhere in the build graph would make:
/// it would time what a release doesn't run.
fn refuse_measurement_build(built: &Path) -> StepResult {
    let line = version_line(built)?;
    if line.contains(PHASES_MARKER) || line.contains(PRICES_MARKER) {
        return Err(XtaskError::bench_input(format!(
            "the release build {} is a measurement build: {line}",
            built.display(),
        )));
    }
    Ok(())
}

/// Refuses a measurement build whose `--version` lacks its `marker`, which
/// would time the release under its name: a priced build that reads no
/// switches prices every default at nothing.
fn require_marker(built: &Path, marker: &str) -> StepResult {
    let line = version_line(built)?;
    if !line.contains(marker) {
        return Err(XtaskError::bench_input(format!(
            "{} isn't the measurement build it was built as (no `{marker}`): {line}",
            built.display(),
        )));
    }
    Ok(())
}

/// Refuses an `fgro` runtime whose program doesn't resolve to `built`.
fn check_fgro_programs(suite: &Suite, suite_dir: &Path, built: &Path) -> Result<(), BenchError> {
    for runtime in suite.runtimes.iter().filter(|runtime| is_fgro(runtime)) {
        let found = gro_bench::run::find_program(&runtime.program, suite_dir);
        if found.as_deref() != Some(built) {
            return Err(BenchError::SuiteInvalid(format!(
                "the runtime `{}` names {}, which isn't the release snapshot build at {}",
                runtime.name,
                found.map_or_else(
                    || runtime.program.clone(),
                    |path| path.display().to_string()
                ),
                built.display()
            )));
        }
    }
    Ok(())
}

/// The history file, absolute: `--history` against the current directory, so
/// the dirty check recognizes it inside the checkout, or else the default.
/// The directory is canonicalized (it must exist), which drops any `..` that
/// git would reject in a pathspec; the file itself needn't exist yet, but
/// mustn't be a directory, which the append would fail on only after the run.
fn history_path(root: &Path, history: Option<PathBuf>) -> io::Result<PathBuf> {
    let Some(history) = history else {
        return Ok(root.join(HISTORY));
    };
    let history = std::path::absolute(history)?;
    let (Some(dir), Some(name)) = (history.parent(), history.file_name()) else {
        return Err(io::Error::other(format!(
            "{} names no file",
            history.display()
        )));
    };
    let history = dir.canonicalize()?.join(name);
    if history.is_dir() {
        return Err(io::Error::other(format!(
            "{} is a directory",
            history.display()
        )));
    }
    Ok(history)
}

#[cfg(test)]
mod tests {
    use gro_bench::git::git_command;

    use super::*;
    use crate::{EXIT_INPUT, root};

    /// The exit code of `error` as the xtask returns it.
    fn bench_exit_code(error: BenchError) -> u8 {
        XtaskError::from(error).exit_code()
    }

    fn bench_args(args: &[&str]) -> Bench {
        let mut all = vec!["xtask", "bench"];
        all.extend(args);
        match crate::parse_args(&all.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()) {
            Ok(crate::Xtask {
                command: crate::Subcommand::Bench(bench),
            }) => bench,
            _ => unreachable!("not a bench command line: {args:?}"),
        }
    }

    fn plan(args: &[&str]) -> Result<BenchPlan, String> {
        BenchPlan::parse(bench_args(args), Vec::new()).map_err(|error| error.to_string())
    }

    #[test]
    fn the_flags_parse_into_one_plan() {
        assert_eq!(
            plan(&["report", "--history", "h.jsonl"]),
            Ok(BenchPlan::Report {
                history: Some(PathBuf::from("h.jsonl"))
            })
        );
        let run = |requested| BenchPlan::Run {
            suite: PathBuf::from("s.json"),
            history: None,
            attest_quiet: false,
            samples: None,
            requested,
        };
        assert_eq!(
            plan(&["s.json"]),
            Ok(run(Requested::Record(Recorded::Wall)))
        );
        assert_eq!(
            plan(&["s.json", "--phases"]),
            Ok(run(Requested::Record(Recorded::Phases)))
        );
        assert_eq!(
            plan(&["s.json", "--counters"]),
            Ok(run(Requested::Record(Recorded::Counters)))
        );
        assert_eq!(
            plan(&["s.json", "--counters", "--base", "HEAD", "--base-dir", "d"]),
            Ok(run(Requested::Ab {
                rev: "HEAD".to_owned(),
                dir: Some(PathBuf::from("d")),
            }))
        );
    }

    #[test]
    fn flags_that_dont_combine_are_refused_with_their_usage() {
        for (args, message) in [
            (
                &["report", "--counters"][..],
                "bench: `report` takes only --history",
            ),
            (
                &["report", "--samples", "4"],
                "bench: `report` takes only --history",
            ),
            (
                &["s.json", "--phases", "--counters"],
                "bench: --phases and --counters measure apart: a phases build counts more",
            ),
            (
                &["s.json", "--base", "HEAD"],
                "bench: --base compares instruction counts, so it needs --counters",
            ),
            (
                &["s.json", "--base-dir", "d"],
                "bench: --base-dir is where --base builds, so it needs --base",
            ),
        ] {
            assert_eq!(plan(args), Err(message.to_owned()), "{args:?}");
        }
        let error = BenchPlan::parse(
            bench_args(&["s.json", "--counters", "--base", "HEAD"]),
            ["RUSTC".to_owned(), "PATH".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.exit_code(), EXIT_INPUT);
        assert!(
            error.to_string().contains("would take RUSTC and"),
            "{error}"
        );
    }

    /// An A/B keeps the fgro runtimes, each beside its base copy, and a
    /// workload that names its runtimes runs under each named fgro's copy
    /// too, or is left out when it names no fgro runtime.
    #[test]
    fn an_a_b_runs_a_workload_of_named_runtimes_under_the_base_copy_too() {
        let suite: Suite = serde_json::from_str(
            r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "node", "program": "node", "stdout": "envelope"},
                    {"name": "fgro", "program": "fgro", "stdout": "envelope"}],
                "workloads": [{"name": "all", "script": "all.js"},
                    {"name": "fgro_only", "script": "f.js", "runtimes": ["fgro"]},
                    {"name": "node_only", "script": "n.js", "runtimes": ["node"]}]}"#,
        )
        .unwrap();
        let fgro_names = BTreeSet::from(["fgro".to_owned()]);
        let base = base_suite(&suite, &fgro_names, Path::new("/base/fgro"));
        base.validate().unwrap();
        let rows: Vec<(&str, &str)> = base
            .rows()
            .map(|(workload, runtime)| (workload.name.as_str(), runtime.name.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("all", "fgro"),
                ("all", "fgro_base"),
                ("fgro_only", "fgro"),
                ("fgro_only", "fgro_base"),
            ]
        );
        assert_eq!(base.runtimes[1].program, "/base/fgro");
    }

    #[test]
    fn a_prices_suite_refuses_phases_and_base_and_a_runtime_not_fgro() {
        let suite = |runtime: &str| -> Suite {
            serde_json::from_str(&format!(
                r#"{{"name": "s", "version": 1, "samples": 2, "prices": {{"default": "{runtime}"}},
                    "runtimes": [{{"name": "{runtime}", "program": "{runtime}"}}],
                    "workloads": [{{"name": "w", "script": "w.js"}}]}}"#
            ))
            .unwrap()
        };
        let prices = suite("fgro");
        let kind = |requested: Requested| {
            requested
                .for_suite(&prices)
                .map_err(|error| error.to_string())
        };
        assert_eq!(
            kind(Requested::Record(Recorded::Wall)),
            Ok(RunKind::Prices { counters: false })
        );
        assert_eq!(
            kind(Requested::Record(Recorded::Counters)),
            Ok(RunKind::Prices { counters: true })
        );
        let replaced = Err(
            "bench: a prices suite runs the priced build, which --phases and --base would replace"
                .to_owned(),
        );
        assert_eq!(kind(Requested::Record(Recorded::Phases)), replaced);
        assert_eq!(
            kind(Requested::Ab {
                rev: "HEAD".to_owned(),
                dir: None
            }),
            replaced
        );
        let error = Requested::Record(Recorded::Wall)
            .for_suite(&suite("node"))
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "bench: a prices suite prices fgro's defaults, and its runtime `node` isn't fgro"
        );
    }

    #[test]
    fn a_suite_without_prices_runs_as_requested() {
        let suite: Suite = serde_json::from_str(
            r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "node", "program": "node"}],
                "workloads": [{"name": "w", "script": "w.js"}]}"#,
        )
        .unwrap();
        for recorded in [Recorded::Wall, Recorded::Phases, Recorded::Counters] {
            assert_eq!(
                Requested::Record(recorded).for_suite(&suite).unwrap(),
                RunKind::Record(recorded)
            );
        }
        assert_eq!(
            Requested::Ab {
                rev: "HEAD".to_owned(),
                dir: None
            }
            .for_suite(&suite)
            .unwrap(),
            RunKind::Ab {
                rev: "HEAD".to_owned(),
                dir: None
            }
        );
    }

    #[test]
    fn a_relative_history_is_absolute_against_the_current_directory() {
        let root = root();
        let history = history_path(&root, Some(PathBuf::from("history.jsonl"))).unwrap();
        assert!(history.is_absolute());
        assert_eq!(
            history,
            std::env::current_dir().unwrap().join("history.jsonl")
        );
        // cargo runs tests from the crate's directory, inside the checkout
        assert!(history.starts_with(&root));
        assert_eq!(history_path(&root, None).unwrap(), root.join(HISTORY));
        assert!(history_path(&root, Some(PathBuf::new())).is_err());
    }

    #[test]
    fn a_history_with_dot_dot_is_normalized() {
        let root = root();
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        // outside the checkout's root when run from `crates/xtask`, inside it otherwise
        let history = history_path(&root, Some(PathBuf::from("../x.jsonl"))).unwrap();
        assert_eq!(history, cwd.parent().unwrap().join("x.jsonl"));
        assert!(history.components().all(|part| matches!(
            part,
            std::path::Component::RootDir | std::path::Component::Normal(_)
        )));
        // `..` and `/` name no file, and the directory must exist
        assert!(history_path(&root, Some(PathBuf::from(".."))).is_err());
        assert!(history_path(&root, Some(PathBuf::from("no_such_dir/x.jsonl"))).is_err());
    }

    #[test]
    fn a_history_naming_a_directory_is_rejected() {
        let root = root();
        // cargo runs tests from `crates/xtask`, which holds `src/`
        assert!(Path::new("src").is_dir());
        let error = history_path(&root, Some(PathBuf::from("src"))).unwrap_err();
        assert!(error.to_string().ends_with("is a directory"), "{error}");
        assert!(history_path(&root, Some(PathBuf::from("src/"))).is_err());
    }

    #[test]
    fn an_fgro_runtime_must_be_the_build_by_name_or_by_program() {
        let suite = |runtimes: &str| -> Suite {
            serde_json::from_str(&format!(
                r#"{{"name": "s", "version": 1, "samples": 2, "runtimes": [{runtimes}],
                    "workloads": [{{"name": "w", "script": "w.js"}}]}}"#
            ))
            .unwrap()
        };
        let dir = root();
        // stands in for the built binary: any existing executable, canonical
        let built = gro_bench::run::find_program("cargo", &dir).expect("cargo is on PATH");
        let other = gro_bench::run::find_program("sh", &dir).expect("sh is on PATH");
        assert_ne!(built, other);
        let refused = |runtimes: &str| {
            matches!(
                check_fgro_programs(&suite(runtimes), &dir, &built),
                Err(BenchError::SuiteInvalid(ref message)) if message.contains("release snapshot build")
            )
        };
        let program = other.display();
        // named fgro, another program
        assert!(refused(&format!(
            r#"{{"name": "fgro", "program": "{program}"}}"#
        )));
        // another name, a program named fgro that isn't the build
        assert!(refused(r#"{"name": "mine", "program": "./missing/fgro"}"#));
        // neither: not fgro, so not checked
        assert!(!refused(&format!(
            r#"{{"name": "sh", "program": "{program}"}}"#
        )));
        // the build itself passes
        let built_program = built.display();
        assert!(!refused(&format!(
            r#"{{"name": "fgro", "program": "{built_program}"}}"#
        )));
    }

    /// The fakes are committed executables, not written by the test, since
    /// a file just written can't run while another thread's fork holds it
    /// open for writing (`ETXTBSY`).
    #[test]
    fn a_measurement_build_is_refused_as_the_timed_release() {
        let fakes = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measurement_guard");
        let code = |result: StepResult| result.map_err(|error| error.exit_code());
        assert_eq!(
            code(refuse_measurement_build(&fakes.join("release"))),
            Ok(())
        );
        for build in ["phases", "prices"] {
            assert_eq!(
                code(refuse_measurement_build(&fakes.join(build))),
                Err(EXIT_INPUT),
                "{build}"
            );
        }
        // and a priced build must say it is one
        assert_eq!(
            code(require_marker(&fakes.join("prices"), PRICES_MARKER)),
            Ok(())
        );
        assert_eq!(
            code(require_marker(&fakes.join("release"), PRICES_MARKER)),
            Err(EXIT_INPUT)
        );
    }

    /// A build that exits unsuccessfully is refused with the stderr that
    /// says why (or its stdout, with no stderr, or nothing, with neither),
    /// and one that can't be spawned keeps its own exit code.
    #[test]
    fn a_build_that_doesnt_run_is_refused_with_its_stderr() {
        let fakes = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measurement_guard");
        for (build, ending) in [
            ("fails", "(exit status: 3): the build is broken"),
            (
                "fails_on_stdout",
                "(exit status: 4): the build is broken on stdout",
            ),
            (
                "fails_on_both",
                "(exit status: 5): the build is broken on both",
            ),
            ("killed", "(signal: 9 (SIGKILL))"),
        ] {
            let Err(error) = refuse_measurement_build(&fakes.join(build)) else {
                panic!("the failing build {build} passed");
            };
            assert_eq!(error.exit_code(), EXIT_INPUT, "{build}");
            let message = error.to_string();
            assert!(message.ends_with(ending), "{build}: {message}");
        }
        let Err(error) = refuse_measurement_build(&fakes.join("missing")) else {
            panic!("a missing build passed");
        };
        assert!(matches!(error, XtaskError::Spawn { .. }), "{error}");
        assert_eq!(error.exit_code(), 1);
    }

    /// A bench error maps to the exit code its `is_input_error` says.
    #[test]
    fn bench_errors_map_to_their_exit_codes() {
        let input = BenchError::SuiteInvalid("test".to_owned());
        assert_eq!(bench_exit_code(input), EXIT_INPUT);
        let other = BenchError::ArtifactsChanged {
            paths: vec![PathBuf::from("suite.json")],
        };
        assert_eq!(bench_exit_code(other), 1);
    }

    /// An A/B refuses a base dir that isn't the bench's before anything
    /// in it is written, removed, or checked out: a checkout named by
    /// mistake, the same through a symlink, one whose `src` is a symlink to
    /// it, and one holding a left lock beside a file of someone's. Its
    /// first check is the target's, which the bench runs before the head's
    /// release build, and taking the dir checks again.
    #[test]
    fn a_base_dir_not_the_bench_s_is_refused_before_anything_is_written() {
        use std::os::unix::fs::symlink;
        fn snapshot(dir: &Path, out: &mut Vec<String>) {
            let mut entries: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                let path = entry.path();
                let meta = fs::symlink_metadata(&path).unwrap();
                let mtime = meta.modified().unwrap();
                if meta.file_type().is_symlink() {
                    out.push(format!(
                        "{} -> {:?} {mtime:?}",
                        path.display(),
                        fs::read_link(&path).unwrap()
                    ));
                } else if meta.is_dir() {
                    out.push(format!("{}/ {mtime:?}", path.display()));
                    snapshot(&path, out);
                } else {
                    out.push(format!(
                        "{} {:?} {mtime:?}",
                        path.display(),
                        fs::read(&path).unwrap()
                    ));
                }
            }
        }
        let base = std::env::temp_dir().join(format!("xtask_base_refused_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // a checkout named by mistake, with uncommitted work and a stray lock
        let checkout = base.join("checkout");
        fs::create_dir_all(checkout.join("src/.git")).unwrap();
        fs::write(checkout.join("src/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(checkout.join("src/work.rs"), "uncommitted").unwrap();
        fs::write(checkout.join("lock"), "keep me").unwrap();
        // a base dir that is a symlink to the checkout
        let linked_dir = base.join("linked_dir");
        symlink(&checkout, &linked_dir).unwrap();
        // an unmarked dir whose src is a symlink to the checkout's src
        let linked_src = base.join("linked_src");
        fs::create_dir_all(&linked_src).unwrap();
        symlink(checkout.join("src"), linked_src.join("src")).unwrap();
        // an unmarked dir holding a left lock and one stray file
        let stray = base.join("stray");
        fs::create_dir_all(&stray).unwrap();
        fs::write(stray.join("lock"), "4242\n").unwrap();
        fs::write(stray.join("notes.txt"), "mine").unwrap();
        let mut before = Vec::new();
        snapshot(&base, &mut before);
        let names = BTreeSet::from(["fgro".to_owned()]);
        let mut suite: Suite = serde_json::from_str(
            r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "fgro", "program": "fgro"}],
                "workloads": [{"name": "w", "script": "w.js"}]}"#,
        )
        .unwrap();
        for dir in [&checkout, &linked_dir, &linked_src, &stray] {
            let kind = RunKind::Ab {
                rev: "HEAD".to_owned(),
                dir: Some(dir.clone()),
            };
            let target = || BaseTarget {
                rev: "HEAD".to_owned(),
                sha: "0".repeat(40),
                dir: dir.clone(),
            };
            for error in [
                base_target(&root(), &kind).map(drop).unwrap_err(),
                prepare_base(&root(), Some(target()), &names, &mut suite)
                    .map(drop)
                    .unwrap_err(),
            ] {
                let mut now = Vec::new();
                snapshot(&base, &mut now);
                assert_eq!(before, now, "{}: {error}", dir.display());
                assert_eq!(error.exit_code(), EXIT_INPUT, "{}: {error}", dir.display());
                // the base dir's own refusal, not an earlier step's
                let owned = format!("bench failed: the base dir {} holds files (", dir.display());
                assert!(error.to_string().starts_with(&owned), "{error}");
            }
        }
        fs::remove_dir_all(&base).unwrap();
    }

    /// An A/B refuses a `--base` that names no commit at the target's
    /// check, which the bench runs before the head's release build, and
    /// writes nothing in its base dir.
    #[test]
    fn a_base_naming_no_commit_is_refused_by_the_target() {
        let base = std::env::temp_dir().join(format!("xtask_base_no_rev_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let rev = "refs/heads/xtask-no-such-branch";
        let kind = RunKind::Ab {
            rev: rev.to_owned(),
            dir: Some(base.clone()),
        };
        let error = base_target(&root(), &kind).map(drop).unwrap_err();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "bench: --base {rev} names no commit in {}",
                root().display()
            )
        );
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        fs::remove_dir_all(&base).unwrap();
    }

    /// An A/B refuses a base dir whose clone lacks the commit `--base`
    /// names, one made from another checkout, at the target's check, which
    /// the bench runs before the head's release build, and writes nothing in
    /// it; a clone of the checkout passes.
    #[test]
    fn a_base_clone_without_the_commit_is_refused_by_the_target() {
        let base = std::env::temp_dir().join(format!("xtask_base_clone_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let git = |dir: &Path, args: &[&str]| {
            let status = git_command()
                .arg("-C")
                .arg(dir)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        // a base dir an earlier run marked, its clone made from another checkout
        let other = base.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(".bench-base"), "").unwrap();
        git(&other, &["init", "--quiet", "src"]);
        let head = |dir: &Path| fs::read(dir.join("src/.git/HEAD")).unwrap();
        let before = (
            head(&other),
            fs::read_dir(other.join("src")).unwrap().count(),
        );
        let kind = |dir: &Path| RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.to_path_buf()),
        };
        let error = base_target(&root(), &kind(&other)).map(drop).unwrap_err();
        let sha = base::resolve(&root(), "HEAD").unwrap();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "bench failed: the base dir's clone {} has no commit {sha} (--base HEAD): \
                 remove it for the bench to clone {} again, or pass another --base-dir",
                other.join("src").display(),
                root().display()
            )
        );
        let after = (
            head(&other),
            fs::read_dir(other.join("src")).unwrap().count(),
        );
        assert_eq!(before, after);
        // a clone of the checkout, as the bench makes it
        let own = base.join("own");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join(".bench-base"), "").unwrap();
        let root_arg = root().display().to_string();
        git(
            &own,
            &[
                "clone",
                "--quiet",
                "--shared",
                "--no-checkout",
                &root_arg,
                "src",
            ],
        );
        let target = base_target(&root(), &kind(&own)).unwrap().unwrap();
        assert_eq!(target.sha, sha);
        fs::remove_dir_all(&base).unwrap();
    }

    /// An A/B refuses a marked base dir whose clone is a symlink, at the
    /// target's check, before git runs there, even where the link names a
    /// clone holding the commit, whose forced checkout would write the tree
    /// it links to.
    #[test]
    fn a_base_clone_that_is_a_symlink_is_refused_by_the_target() {
        let base = std::env::temp_dir().join(format!("xtask_base_linked_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let status = git_command()
            .arg("-C")
            .arg(&base)
            .args(["clone", "--quiet", "--shared", "--no-checkout"])
            .arg(root())
            .arg("elsewhere")
            .status()
            .unwrap();
        assert!(status.success());
        let dir = base.join("linked");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".bench-base"), "").unwrap();
        std::os::unix::fs::symlink(base.join("elsewhere"), dir.join("src")).unwrap();
        let listed = || fs::read_dir(base.join("elsewhere")).unwrap().count();
        let before = listed();
        let kind = RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.clone()),
        };
        let error = base_target(&root(), &kind).map(drop).unwrap_err();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "bench failed: the base dir's clone {} is a symlink, and the bench's forced \
                 checkout there would write the tree it links to: remove the link for the bench \
                 to clone {} again, or pass another --base-dir",
                dir.join("src").display(),
                root().display()
            )
        );
        assert_eq!(listed(), before);
        fs::remove_dir_all(&base).unwrap();
    }

    /// An A/B refuses a marked base dir whose clone's `.git` is a symlink to
    /// a repository holding the commit, at the target's check, before git
    /// runs there, and writes nothing in that repository.
    #[test]
    fn a_base_clone_whose_git_is_a_symlink_is_refused_by_the_target() {
        check_linked_git_is_refused("symlink", |git_dir, src| {
            std::os::unix::fs::symlink(git_dir, src.join(".git")).unwrap();
        });
    }

    /// An A/B refuses a marked base dir whose clone's `.git` is a `gitdir:`
    /// file naming a repository holding the commit, at the target's check,
    /// before git runs there, and writes nothing in that repository.
    #[test]
    fn a_base_clone_whose_git_is_a_gitdir_file_is_refused_by_the_target() {
        check_linked_git_is_refused("gitdir_file", |git_dir, src| {
            fs::write(src.join(".git"), format!("gitdir: {}\n", git_dir.display())).unwrap();
        });
    }

    /// Makes a clone of the checkout holding the commit, links a marked base
    /// dir's `src/.git` to its `.git` by `link`, and checks the target
    /// refuses it, leaving the clone's `.git` as it was.
    fn check_linked_git_is_refused(name: &str, link: impl FnOnce(&Path, &Path)) {
        let base = std::env::temp_dir().join(format!(
            "xtask_base_linked_git_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let status = git_command()
            .arg("-C")
            .arg(&base)
            .args(["clone", "--quiet", "--shared", "--no-checkout"])
            .arg(root())
            .arg("elsewhere")
            .status()
            .unwrap();
        assert!(status.success());
        let git_dir = base.join("elsewhere/.git");
        let dir = base.join("linked");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join(".bench-base"), "").unwrap();
        link(&git_dir, &dir.join("src"));
        let state = || {
            let mut entries: Vec<_> = fs::read_dir(&git_dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            entries.sort();
            (fs::read(git_dir.join("HEAD")).unwrap(), entries)
        };
        let before = state();
        let kind = RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.clone()),
        };
        let result = base_target(&root(), &kind).map(drop);
        let after = state();
        fs::remove_dir_all(&base).unwrap();
        let error = result.unwrap_err();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "bench failed: the base dir's clone's .git {} is no directory, and the bench's \
                 forced checkout there would write the repository it names: remove the clone for \
                 the bench to clone {} again, or pass another --base-dir",
                dir.join("src/.git").display(),
                root().display()
            )
        );
        assert_eq!(after, before);
    }

    /// An A/B passes a base dir without a clone at the target's check,
    /// missing or marked and empty: the build makes the clone.
    #[test]
    fn a_base_dir_without_a_clone_passes_the_target() {
        let base = std::env::temp_dir().join(format!("xtask_base_fresh_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let marked = base.join("marked");
        fs::create_dir_all(&marked).unwrap();
        fs::write(marked.join(".bench-base"), "").unwrap();
        for dir in [base.join("absent"), marked] {
            let kind = RunKind::Ab {
                rev: "HEAD".to_owned(),
                dir: Some(dir.clone()),
            };
            match base_target(&root(), &kind) {
                Ok(Some(_)) => {}
                Ok(None) => panic!("{}: no target", dir.display()),
                Err(error) => panic!("{}: {error}", dir.display()),
            }
        }
        fs::remove_dir_all(&base).unwrap();
    }

    /// An A/B refuses a base dir whose clone's `.git` is no repository,
    /// never passed by a repository holding the commit that git would find
    /// above it.
    #[test]
    fn a_base_clone_that_is_no_repository_is_refused() {
        let base = std::env::temp_dir().join(format!("xtask_base_no_repo_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        // the base dir sits inside a clone of the checkout, which holds the commit
        let status = git_command()
            .arg("-C")
            .arg(&base)
            .args(["clone", "--quiet", "--shared", "--no-checkout"])
            .arg(root())
            .arg("enclosing")
            .status()
            .unwrap();
        assert!(status.success());
        let dir = base.join("enclosing/bench_base");
        fs::create_dir_all(dir.join("src/.git")).unwrap();
        fs::write(dir.join(".bench-base"), "").unwrap();
        let kind = RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.clone()),
        };
        let result = base_target(&root(), &kind).map(drop);
        fs::remove_dir_all(&base).unwrap();
        let error = result.unwrap_err();
        let sha = base::resolve(&root(), "HEAD").unwrap();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "bench failed: the base dir's clone {} has no commit {sha} (--base HEAD): \
                 remove it for the bench to clone {} again, or pass another --base-dir",
                dir.join("src").display(),
                root().display()
            )
        );
    }
}
