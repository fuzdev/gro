//! `cargo xtask build`: `fgro` with an embedded startup snapshot, in two
//! stages, and the checks that it runs off its build tree. `<target>` is
//! cargo's target directory (`target/` unless `CARGO_TARGET_DIR` or
//! `build.target-dir` moves it; [`crate::cmd::cargo_target_dir`]). `<profile>` is
//! the build's ([`crate::cmd::Profile`]): `debug`, `release`, or
//! `profiling`, of which `--verify` checks the first two ([`verify`]).
//!
//! 1. `cargo build -p gro_cli` builds the plain `fgro`, which runs
//!    `fgro make-snapshot <checkout>/vendor/deno_web <target>/gro_snapshot/<profile>/`,
//!    reading the vendored `deno_web`'s scripts from the directory it's
//!    given, so the snapshot build compiles in no path of the checkout. That writes
//!    `snapshot.bin`, `residual.rs` (the lazily loaded sources the snapshot
//!    doesn't carry, each by its text), and `residual.txt` (their
//!    specifiers, one a line). The step is skipped when its last run read
//!    the same plain binary and vendored `deno_web` scripts, byte for byte
//!    (a stamp file records the BLAKE3 of what it read), since nothing else
//!    feeds the snapshot: the registry sources it reads are immutable per
//!    version, a change to a vendored crate's Rust rebuilds the plain
//!    binary, and cargo, which tracks only what rustc reads, doesn't see a
//!    change to a vendored script, whose path alone rustc reads. The stamp
//!    keys on content, not times, because cargo keeps a build per set of
//!    flags, toolchain, and locked dependencies, and switching back to one
//!    puts its older binary in place with its old modification time. The same
//!    sources make the same snapshot, byte for byte (gro patches `deno_core` for it, see
//!    `vendor/README.md`), and a rerun leaves identical files untouched, so
//!    it relinks stage two only when the snapshot changed. Then, on every
//!    build and outside the stamp, the plain `fgro` runs
//!    `fgro make-embed <checkout>/src <target>/gro_snapshot/<profile>/`,
//!    which writes `embed.bin`, the modules of `src/lib` that
//!    `src/embed.json` embeds, stripped, with the ones it leaves out and
//!    `package.json`'s peers (`gro_runtime::embed`), then `code_cache.bin`,
//!    V8's cache of each of those modules compiled eagerly, made by a
//!    runtime the plain binary starts from that `snapshot.bin`, keyed by the
//!    embed's BLAKE3 (`gro_runtime::code_cache`), and `peer_cache.bin`, the
//!    same runtime's cache of the peer files `src/peer_cache.json` pins,
//!    read from the checkout's `node_modules`, which `npm ci` installs
//!    (`gro_runtime::code_cache::peers`): `src/lib` changes with nearly
//!    every commit, so a stamp would ship a stale embed, and making them
//!    costs a fraction of a second. Then, for each engine a run or an eval
//!    sets up, `fgro make-script-cache <engine> <dir>`, in a process set up
//!    with that engine's flags, writes the engine's `script_cache_*.bin`, V8's
//!    cache of the residual web scripts `residual.txt` names, compiled
//!    lazily, as a run compiles them, and of gro's own, by a runtime
//!    started from that `snapshot.bin` (`gro_runtime::code_cache::scripts`).
//!    Each leaves identical files untouched.
//! 2. `cargo build -p gro_cli --features snapshot`, with `GRO_SNAPSHOT_DIR`
//!    naming that directory, embeds the snapshot's two files, the embed,
//!    and the code caches, and the binary is hard-linked
//!    to `<target>/gro_snapshot/<profile>/fgro`, so later plain builds,
//!    which replace `<target>/<profile>/fgro`, leave it alone. The build also
//!    embeds the checkout's commit through `GRO_COMMIT` ([`commit`]) and
//!    gro's version, `package.json`'s `version`, through `GRO_VERSION`
//!    ([`package_version`]), both read right before it, which
//!    `fgro --version` prints and a script's `runtime_version` carries; cargo
//!    tracks the variables, so a new commit, a change to the tree's
//!    dirtiness, or a new version rebuilds `gro_cli`, as a changed embed or
//!    code cache does. In the release profile it also leaves the unwind
//!    tables out of the binary, which unwinds nothing
//!    (`crates/gro_cli/build.rs`); the `profiling` and debug binaries keep
//!    theirs, and so does the plain `fgro` of each.
//!
//! `make-snapshot`'s stdout, which carries only `deno_core`'s
//! progress lines, is discarded; its errors print to stderr.
//!
//! Cargo keeps both builds of `fgro`, one per feature set, so switching
//! between them relinks nothing.
//!
//! The measurement builds are stage two with one more feature beside
//! `snapshot`, from the same snapshot ([`Measurement`]): the phases build
//! (`cargo xtask bench --phases`), linked to
//! `<target>/gro_snapshot/<profile>-phases/fgro`, and the priced build (a
//! suite with `prices`), linked to `<target>/gro_snapshot/<profile>-prices/fgro`.
//!
//! `--verify` then checks the result: the baseline suite's `fgro` size
//! budgets (the executable's in a release build only, the snapshot's in
//! both), that it reads no variable only a test's build does
//! ([`no_test_ways`], shown at the end to find one in the tests' own `fgro`),
//! that the plain `fgro` that made what it embeds makes the same bytes again,
//! each command in another process, from the checkout as it is now, and that
//! the binary holds them: the snapshot, the residual scripts' texts, the
//! embed, and each code cache ([`reproduce`]), clippy over the
//! `snapshot` feature's code, alone and with `prices`, `gro_runtime`'s
//! tests of its runtimes built with the build's profile, the one that
//! starts them from the build's snapshot among them, `fgro`'s integration
//! tests through cargo's test build of `gro_cli` with the `snapshot`
//! feature, the dev-dependencies' `testing` features on, which the binary
//! that ships never has (only `off_build_tree` and the escape suite's
//! `in_process.rs` run the shipped file), its phases and prices tests with
//! each feature too, and the escape suite again with `prices`, which turns
//! each wall off for it ([`INTEGRATION_TESTS`]), and a fixture run
//! with the cargo registry's sources (`$CARGO_HOME/registry/src`), the
//! vendored `deno_core` and `deno_web`, gro's own extension sources, and
//! `src/lib` hidden
//! (tmpfs mounts in a private user and mount namespace, `unshare -rm`), its
//! output compared with a run that can see them. The fixture is TypeScript, so the
//! strip runs off the build tree too. A machine without unprivileged user
//! namespaces fails that check rather than skipping it.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use gro_bench::record::GitState;

use crate::cmd::{Profile, StepResult, run};
use crate::error::XtaskError;

/// Which build of the snapshot `fgro` to make: the plain one, or a
/// measurement build with one more feature, which the build that ships never carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measurement {
    /// The build that ships.
    None,
    /// With `phases`: a timestamp at each phase boundary.
    Phases,
    /// With `prices`: the switches that turn off eval's defaults and the
    /// steps of a command's box.
    Prices,
}

impl Measurement {
    /// The feature it adds, which also names its build's directory.
    const fn feature(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Phases => Some("phases"),
            Self::Prices => Some("prices"),
        }
    }

    /// `gro_cli`'s features in its build: `snapshot`, and the one it adds.
    fn features(self) -> String {
        self.feature().map_or_else(
            || "snapshot".to_owned(),
            |feature| format!("snapshot,{feature}"),
        )
    }
}

/// The fixture both runs of the off-build-tree check execute: a TypeScript
/// entry over the web globals, so the snapshot build proves the strip too.
const SMOKE_FIXTURE: &str = "smoke.ts";

/// The variable stage two embeds the commit from, which `gro_cli` reads with
/// `option_env!`.
const COMMIT_ENV: &str = "GRO_COMMIT";

/// The variable stage two embeds the version from, which `gro_cli` reads
/// with `env!`, requiring it in a snapshot build.
const VERSION_ENV: &str = "GRO_VERSION";

/// The variable that has `gro_cli`'s build script link `fgro` with no unwind
/// tables, set to `1`.
const NO_UNWIND_TABLES_ENV: &str = "GRO_NO_UNWIND_TABLES";

/// The file `fgro make-embed` writes beside the snapshot's, which stage two
/// embeds (`gro_runtime::embed::EMBED_FILE`).
pub const EMBED_FILE: &str = "embed.bin";

/// The code cache `fgro make-embed` writes beside the embed, which stage
/// two embeds (`gro_runtime::code_cache::CODE_CACHE_FILE`).
pub const CODE_CACHE_FILE: &str = "code_cache.bin";

/// The peer files' code cache `fgro make-embed` writes beside the embed's,
/// which stage two embeds (`gro_runtime::code_cache::peers::PEER_CACHE_FILE`).
pub const PEER_CACHE_FILE: &str = "peer_cache.bin";

/// The engines the plain `fgro make-script-cache` makes a script cache for, by the
/// names it takes, and the file each writes beside the snapshot's, which
/// stage two embeds (`gro_runtime::code_cache::scripts::ScriptEngine`).
pub const SCRIPT_CACHES: [(&str, &str); 3] = [
    ("run", "script_cache_run.bin"),
    ("eval", "script_cache_eval.bin"),
    ("eval-jit", "script_cache_eval_jit.bin"),
];

/// The files `fgro make-embed` and `fgro make-script-cache` write.
pub const EMBED_FILES: [&str; 6] = [
    EMBED_FILE,
    CODE_CACHE_FILE,
    PEER_CACHE_FILE,
    SCRIPT_CACHES[0].1,
    SCRIPT_CACHES[1].1,
    SCRIPT_CACHES[2].1,
];

/// What stage one leaves for stage two: the snapshot's directory, with
/// `make-snapshot`'s and `make-embed`'s files made from the checkout as it
/// is, and the `GRO_COMMIT` and `GRO_VERSION` read right after them, which
/// name the tree they were made from.
pub struct SnapshotDir {
    /// `<target>/gro_snapshot/<profile>/`, as `GRO_SNAPSHOT_DIR` names it.
    pub dir: String,
    /// The plain `fgro` that made its files, kept beside them: cargo puts
    /// stage two's binary where it built this one, and that one has none of
    /// the commands that make them.
    pub maker: PathBuf,
    /// The `GRO_COMMIT` it goes with.
    pub commit: String,
    /// The `GRO_VERSION` it goes with.
    pub version: String,
    /// Whether stage two leaves the unwind tables out of `fgro`
    /// ([`NO_UNWIND_TABLES_ENV`]): in the release profile, which ships.
    pub no_unwind_tables: bool,
}

impl SnapshotDir {
    /// Stage two's environment, which any cargo build of `gro_cli` with
    /// the `snapshot` feature takes to embed this directory: [`verify`]'s
    /// builds, so they reuse stage two's `gro_cli` rather than rebuilding
    /// it, and `cargo xtask faults`' of a snapshot test.
    pub const fn env(&self) -> [(&'static str, &str); 4] {
        [
            ("GRO_SNAPSHOT_DIR", self.dir.as_str()),
            (COMMIT_ENV, self.commit.as_str()),
            (VERSION_ENV, self.version.as_str()),
            (
                NO_UNWIND_TABLES_ENV,
                if self.no_unwind_tables { "1" } else { "0" },
            ),
        ]
    }
}

/// A snapshot build of `fgro`: the binary, and the directory and stamps it
/// was built from.
pub struct SnapshotBuild {
    /// `<target>/gro_snapshot/<profile>/fgro`.
    pub binary: PathBuf,
    /// What stage two built it from.
    pub snapshot: SnapshotDir,
}

/// gro's version: the `version` of the checkout's `package.json`, which
/// `gro_cli` validates as semver when it compiles.
///
/// # Errors
///
/// Returns why `package.json` couldn't be read or has no string `version`.
fn package_version(root: &Path) -> Result<String, XtaskError> {
    let path = root.join("package.json");
    let text = fs::read_to_string(&path).map_err(|error| XtaskError::io("read", &path, error))?;
    let package: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| XtaskError::Failed(format!("{} isn't JSON: {error}", path.display())))?;
    package
        .get("version")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            XtaskError::Failed(format!(
                "{} has no string `version` for the build to stamp",
                path.display()
            ))
        })
}

/// The `GRO_COMMIT` value for the checkout at `root`: its `HEAD` SHA, with
/// `-dirty` appended when the working tree differs from it, untracked files
/// included, the default bench history excepted ([`GitState::read`], the
/// state a bench record carries when `--history` isn't given). Empty,
/// which `fgro --version` prints as `unknown`, when git can't say, with a
/// warning: a source tree outside a checkout still builds, and so does one
/// inside a checkout it isn't the top level of, as a copy exported into
/// another repo, which embeds no commit rather than that repo's.
fn commit(root: &Path) -> String {
    match GitState::read(root, &root.join(crate::bench::HISTORY)) {
        Ok(state) => commit_value(&state),
        Err(error) => {
            eprintln!(
                "[xtask] warning: the build embeds no commit, since git can't read it: {error}"
            );
            String::new()
        }
    }
}

/// Formats `state` as `GRO_COMMIT` expects it.
fn commit_value(state: &GitState) -> String {
    if state.dirty {
        format!("{}-dirty", state.sha)
    } else {
        state.sha.clone()
    }
}

/// Builds the snapshot `fgro`, each cargo it runs with `cargo_env` added to
/// its environment: stage one ([`make_snapshot_dir`]), then stage two.
///
/// Its paths come from `target`, cargo's target directory, which cargo's
/// config may move off the checkout.
pub fn build(
    root: &Path,
    target: &Path,
    profile: Profile,
    measurement: Measurement,
    cargo_env: &[(&str, &str)],
) -> Result<SnapshotBuild, XtaskError> {
    let snapshot = make_snapshot_dir(root, target, profile, cargo_env)?;
    let features = measurement.features();
    let mut stage_two = vec![
        "build",
        "--locked",
        "-p",
        "gro_cli",
        "--features",
        &features,
    ];
    stage_two.extend(profile.cargo_args());
    let mut stage_two_env = snapshot.env().to_vec();
    stage_two_env.extend(cargo_env);
    run(root, &stage_two_env, "cargo", &stage_two)?;
    let built = target.join(profile.dir()).join("fgro");
    let linked = if let Some(feature) = measurement.feature() {
        let dir = target
            .join("gro_snapshot")
            .join(format!("{}-{feature}", profile.dir()));
        fs::create_dir_all(&dir).map_err(|error| XtaskError::io("create", &dir, error))?;
        dir.join("fgro")
    } else {
        Path::new(&snapshot.dir).join("fgro")
    };
    link_binary(&built, &linked)?;
    println!("\n[xtask] built {}", linked.display());
    Ok(SnapshotBuild {
        binary: linked,
        snapshot,
    })
}

/// Hard-links the binary cargo `built` to `linked`, in place of what's there,
/// so a later build that replaces `built` leaves it alone.
fn link_binary(built: &Path, linked: &Path) -> StepResult {
    let _ = fs::remove_file(linked);
    fs::hard_link(built, linked).map_err(|error| {
        XtaskError::Failed(format!(
            "failed to link {} to {}: {error}",
            built.display(),
            linked.display()
        ))
    })
}

/// Stage one: builds the plain `fgro`, then makes the snapshot's directory
/// with it, each cargo it runs with `cargo_env` added to its environment,
/// and reads the commit and version stage two stamps. It links no `fgro`,
/// so a build from a tree that isn't the checkout's own, as `cargo xtask
/// faults` makes with a fault planted, leaves the snapshot `fgro` alone.
pub fn make_snapshot_dir(
    root: &Path,
    target: &Path,
    profile: Profile,
    cargo_env: &[(&str, &str)],
) -> Result<SnapshotDir, XtaskError> {
    let dir = target.join("gro_snapshot").join(profile.dir());
    let dir_arg = dir.display().to_string();

    let mut stage_one = vec!["build", "--locked", "-p", "gro_cli"];
    stage_one.extend(profile.cargo_args());
    run(root, cargo_env, "cargo", &stage_one)?;
    let plain = target.join(profile.dir()).join("fgro");
    let stamp = dir.join("stage_one.stamp");
    let scripts = crate::builder_paths::vendored_scripts(root)?;
    let key = snapshot_key(root, &plain, &scripts)?;
    if snapshot_is_current(&dir, &stamp, &key) {
        println!(
            "\n[xtask] the snapshot in {dir_arg} was made by the current {}",
            crate::cmd::relative(root, &plain)
        );
    } else {
        // a run that fails partway leaves no stamp to pair its files with
        // the binary that made them before
        remove_stamp(&stamp)?;
        make_snapshot(root, &plain, &dir)?;
        fs::write(&stamp, &key).map_err(|error| XtaskError::io("write", &stamp, error))?;
    }
    // every build, outside the stamp: the embed follows `src/lib`, which
    // the plain binary doesn't
    make_embed(root, &plain, &dir)?;
    let maker = dir.join(MAKER);
    link_binary(&plain, &maker)?;
    // read last, so they name the tree this build compiles
    let version = package_version(root)?;
    let commit = commit(root);
    Ok(SnapshotDir {
        dir: dir_arg,
        maker,
        commit,
        version,
        no_unwind_tables: profile == Profile::Release,
    })
}

/// The name of the plain `fgro` in the directory of the files it made.
const MAKER: &str = "fgro_maker";

/// Runs the plain `binary`'s `make-snapshot` into `dir`.
fn make_snapshot(root: &Path, binary: &Path, dir: &Path) -> StepResult {
    // its stdout carries only deno_core's progress lines; its errors go to stderr
    crate::cmd::run_program_to(
        root,
        &[],
        binary,
        &crate::cmd::relative(root, binary),
        &[
            "make-snapshot",
            &web_scripts_arg(root),
            &dir.display().to_string(),
        ],
        Stdio::null(),
    )
}

/// Runs the plain `binary`'s `make-embed` on the checkout's `src` into `dir`,
/// then its `make-script-cache` for each engine, each in a process of its
/// own, set up with that engine's flags: it makes the code caches in
/// `dir` from the `snapshot.bin` there, its scripts the ones `residual.txt`
/// there names.
fn make_embed(root: &Path, binary: &Path, dir: &Path) -> StepResult {
    let src = root.join("src");
    let dir_arg = dir.display().to_string();
    let name = crate::cmd::relative(root, binary);
    crate::cmd::run_program(
        root,
        &[],
        binary,
        &name,
        &["make-embed", &src.display().to_string(), &dir_arg],
    )?;
    for (engine, _) in SCRIPT_CACHES {
        crate::cmd::run_program(
            root,
            &[],
            binary,
            &name,
            &["make-script-cache", engine, &dir_arg],
        )?;
    }
    Ok(())
}

/// The vendored `deno_web`'s directory, whose scripts `make-snapshot`
/// runs, as its argument: never compiled into the binary, so builds of one
/// commit from two checkouts are the same.
fn web_scripts_arg(root: &Path) -> String {
    root.join(crate::builder_paths::VENDORED_SCRIPTS)
        .display()
        .to_string()
}

/// The files `make-snapshot` writes: the two stage two embeds, and the
/// list of residual scripts a plain binary's `make-script-cache` reads.
pub const SNAPSHOT_FILES: [&str; 3] = [SNAPSHOT_FILE, RESIDUAL_TABLE_FILE, "residual.txt"];

/// The snapshot (`gro_runtime::snapshot::SNAPSHOT_FILE`).
const SNAPSHOT_FILE: &str = "snapshot.bin";

/// The residual scripts' table, Rust source, one entry a line.
const RESIDUAL_TABLE_FILE: &str = "residual.rs";

/// Whether `make-snapshot`'s files exist in `dir` and the `stamp` its last
/// run wrote holds `key`, the [`snapshot_key`] of the binary and scripts the
/// build has now.
fn snapshot_is_current(dir: &Path, stamp: &Path, key: &str) -> bool {
    SNAPSHOT_FILES.iter().all(|file| dir.join(file).is_file())
        && fs::read_to_string(stamp).is_ok_and(|ran| ran == key)
}

/// The BLAKE3, in hex, of what `make-snapshot` reads: the `plain` binary's
/// bytes, then each of `scripts`, the vendored scripts relative to `root`,
/// by its path and its bytes. Each path ends in a NUL and each file's bytes
/// follow their length, so no two sets of inputs hash alike by moving bytes
/// between them.
fn snapshot_key(root: &Path, plain: &Path, scripts: &[String]) -> Result<String, XtaskError> {
    let mut hasher = blake3::Hasher::new();
    hash_file(&mut hasher, plain)?;
    for script in scripts {
        // a path holds no NUL, so the byte ends it
        hasher.update(script.as_bytes());
        hasher.update(&[0]);
        hash_file(&mut hasher, &root.join(script))?;
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Adds `path`'s length and then its bytes to `hasher`, streamed: a debug
/// `fgro` is hundreds of megabytes.
fn hash_file(hasher: &mut blake3::Hasher, path: &Path) -> StepResult {
    let file = fs::File::open(path).map_err(|error| XtaskError::io("open", path, error))?;
    let len = file
        .metadata()
        .map_err(|error| XtaskError::io("read", path, error))?
        .len();
    hasher.update(&len.to_le_bytes());
    let mut file = file.take(len);
    hasher
        .update_reader(&mut file)
        .map_err(|error| XtaskError::io("read", path, error))?;
    if file.limit() != 0 {
        return Err(XtaskError::Failed(format!(
            "{} changed while it was hashed",
            path.display()
        )));
    }
    Ok(())
}

/// Removes the `stamp`, if there is one.
fn remove_stamp(stamp: &Path) -> StepResult {
    match fs::remove_file(stamp) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(XtaskError::io("remove", stamp, error))
        }
        _ => Ok(()),
    }
}

/// `gro_cli`'s integration tests as [`verify`] runs them against the
/// snapshot build: the features beside `snapshot` of each run, none for the
/// build that ships, and the tests it runs. A unit test holds the tests to
/// the files of `crates/gro_cli/tests/`, so a new one fails until a run
/// names it.
const INTEGRATION_TESTS: [(Measurement, &[&str]); 3] = [
    (
        Measurement::None,
        &[
            "run",
            "run_boxed",
            "run_net",
            "start_refused",
            "host",
            "eval",
            "confine",
            "run_box",
            "boxed_launch",
            "net_helper",
            "escape",
            "verb",
            "verb_box",
            "verb_differential",
            "policy",
            "code_cache",
            "wpt",
        ],
    ),
    // the phases build's marks, eval's written from inside its box
    (Measurement::Phases, &["phases"]),
    // the priced build's switches, eval's box and a command's among them,
    // and the escape suite's battery with each wall of a command's box off
    (Measurement::Prices, &["prices", "confine", "escape"]),
];

/// The filter [`verify`] runs `gro_runtime`'s unit tests by: the tests of
/// its runtimes. libtest passes when a filter matches no test, so a unit
/// test holds this one to the module it names.
const RUNTIME_TESTS: &str = "runtime::tests::";

/// Checks the snapshot `build`, the debug one or, when `release`, the
/// release one: the size budgets, that what it embeds is made again the same
/// and is what it holds ([`reproduce`]), clippy
/// over the `snapshot` feature, the runtime's tests of its runtimes, the
/// integration tests against the build, then the off-build-tree run. A
/// `profiling` build has none of it: its binary keeps its symbols, past the
/// executable's budgets by design, and ships nowhere, so the xtask refuses
/// `--verify` beside `--profiling` rather than build every test a third
/// time to hold a binary nothing runs but a profiler.
pub fn verify(root: &Path, release: bool, build: &SnapshotBuild) -> StepResult {
    let binary = &build.binary;
    check_budgets(root, release, binary)?;
    no_test_ways(root, binary)?;
    reproduce(root, build)?;
    // the files `tests/wpt.rs` and `tests/net_helper/` run
    crate::wpt::ensure(root, None)?;
    // the stage-two environment, so these builds reuse its gro_cli
    let env = build.snapshot.env();
    // the workspace clippy builds without the feature, so its code goes
    // unlinted there; again with `prices`, whose code in the snapshot-only
    // tests (`tests/confine.rs`) neither build reaches, the first keeping
    // their `not(prices)` branches linted
    for features in ["snapshot", "snapshot,prices"] {
        run(
            root,
            &env,
            "cargo",
            &[
                "clippy",
                "--locked",
                "-p",
                "gro_cli",
                "--features",
                features,
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        )?;
    }
    let profile_args: &[&str] = if release { &["--release"] } else { &[] };
    // the runtime's tests of its runtimes, which reach the ops no program
    // run by `fgro` can, built with this build's profile; the ignored one
    // starts its runtimes from the snapshot this build embeds, which the
    // environment names
    let mut runtime = vec!["test", "--locked", "-p", "gro_runtime", "--lib"];
    runtime.extend(profile_args);
    runtime.extend(["--", "--include-ignored", RUNTIME_TESTS]);
    run(root, &env, "cargo", &runtime)?;
    for (measurement, tests) in INTEGRATION_TESTS {
        let features = measurement.features();
        let mut test = vec!["test", "--locked", "-p", "gro_cli", "--features", &features];
        test.extend(tests.iter().flat_map(|test| ["--test", *test]));
        test.extend(profile_args);
        run(root, &env, "cargo", &test)?;
    }
    finds_a_test_way(root, release, binary)?;
    off_build_tree(root, binary)
}

/// The suite whose `fgro` budgets the build is held to.
const BUDGET_SUITE: &str = "crates/gro_bench/suites/baseline/suite.json";

/// Checks `binary` and the snapshot beside it against the baseline suite's
/// `fgro` budgets, failing loudly on one crossed. The executable's sizes
/// bind only a release build, the one that ships; a debug build is checked
/// on its snapshot alone, which is the same either way, and says so.
fn check_budgets(root: &Path, release: bool, binary: &Path) -> StepResult {
    let suite =
        gro_bench::suite::Suite::load(&root.join(BUDGET_SUITE)).map_err(XtaskError::Budget)?;
    let Some(budget) = suite.budgets.get("fgro") else {
        return Err(XtaskError::Budget(
            gro_bench::error::BenchError::SuiteInvalid(format!(
                "{BUDGET_SUITE} has no `fgro` budget"
            )),
        ));
    };
    let size = |path: &Path| {
        fs::metadata(path)
            .map(|metadata| metadata.len())
            .map_err(|source| {
                XtaskError::Budget(gro_bench::error::BenchError::Read {
                    path: path.to_owned(),
                    source,
                })
            })
    };
    let snapshot_bytes = Some(size(&binary.with_file_name(SNAPSHOT_FILE))?);
    let (budget, sizes) = if release {
        let sizes = gro_bench::budget::Sizes {
            bytes: Some(size(binary)?),
            gzip_bytes: Some(gro_bench::budget::gzip_size(binary).map_err(XtaskError::Budget)?),
            snapshot_bytes,
        };
        (budget.clone(), sizes)
    } else {
        let snapshot_only = gro_bench::suite::Budget {
            bytes: None,
            gzip_bytes: None,
            ..budget.clone()
        };
        let sizes = gro_bench::budget::Sizes {
            snapshot_bytes,
            ..Default::default()
        };
        (snapshot_only, sizes)
    };
    gro_bench::budget::check_budget("fgro", &budget, &sizes).map_err(XtaskError::Budget)?;
    println!(
        "[xtask] within the fgro budgets in {BUDGET_SUITE}{}",
        if release {
            ""
        } else {
            " (the snapshot's alone: the executable's bind the release build)"
        }
    );
    Ok(())
}

/// What the name of every variable a test's way in reads starts with
/// (`GRO_TEST_UNBOXED`, `GRO_TESTING_CODE_CACHE`).
///
/// No longer than this: a release build can hold a short name as the numbers its
/// code copies eight bytes at a time, so a search for `GRO_TEST_` would find none in
/// a build that reads one a few bytes longer. [`finds_a_test_way`] says whether one
/// for this finds what a test's build has.
const TEST_WAYS: &[u8] = b"GRO_TEST";

/// Fails if `binary` reads a variable that's a test's way in, which would mean it
/// was built with a dependency's `testing` feature on, or without its snapshot's.
fn no_test_ways(root: &Path, binary: &Path) -> StepResult {
    let name = crate::cmd::relative(root, binary);
    if count(&read_file(binary)?, TEST_WAYS) > 0 {
        return Err(XtaskError::Failed(format!(
            "{name} holds the name of a variable only a test's build reads, GRO_TEST*"
        )));
    }
    println!("[xtask] {name} holds the name of no variable a test's way in reads");
    Ok(())
}

/// Fails unless [`no_test_ways`] would refuse the `fgro` the integration tests last
/// ran, for its code cache report's variable. That one is `binary`'s profile with the
/// `testing` features on, and the last measurement's feature.
fn finds_a_test_way(root: &Path, release: bool, binary: &Path) -> StepResult {
    let profile = if release {
        Profile::Release
    } else {
        Profile::Debug
    };
    // `binary` is `<target>/gro_snapshot/<profile>/fgro`
    let tested = binary
        .ancestors()
        .nth(3)
        .unwrap_or(root)
        .join(profile.dir())
        .join("fgro");
    if count(&read_file(&tested)?, TEST_WAYS) > 0 {
        return Ok(());
    }
    Err(XtaskError::Failed(format!(
        "{} was built for tests and no GRO_TEST* is found in it, so finding none in {} says \
         nothing",
        crate::cmd::relative(root, &tested),
        crate::cmd::relative(root, binary)
    )))
}

fn read_file(path: &Path) -> Result<Vec<u8>, XtaskError> {
    fs::read(path).map_err(|error| XtaskError::io("read", path, error))
}

/// How many times `bytes` hold `name`.
fn count(bytes: &[u8], name: &[u8]) -> usize {
    bytes
        .windows(name.len())
        .filter(|window| *window == name)
        .count()
}

/// Has the plain `fgro` that made `build`'s files ([`SnapshotDir::maker`])
/// make each again into a fresh directory beside them, every command in
/// another process, and fails unless each is the one the build embedded, byte
/// for byte, and the binary holds it ([`embedded_parts`]).
///
/// The files first: one that differs was made from other sources than the
/// checkout holds now, or isn't a function of them, as when hash order or
/// uninitialized memory reaches it. Then the binary, read as a file, so a
/// build that embedded other bytes than the ones beside it fails too.
///
/// It doesn't ask the binary, which has no command that makes them. So it
/// says nothing of what the binary's own code would make, nor of which of its
/// statics holds which bytes. The integration tests do, on a build of the same
/// features and the `testing` ones: they fail on a snapshot that doesn't go
/// with the code, and on a code cache V8 rejects. The off-build-tree run
/// starts the binary itself from its snapshot, and can't see a rejected cache,
/// which only makes a start slower.
fn reproduce(root: &Path, build: &SnapshotBuild) -> StepResult {
    let binary = &build.binary;
    let maker = &build.snapshot.maker;
    let embedded = Path::new(&build.snapshot.dir);
    let fresh = embedded.join("reproduce");
    let _ = fs::remove_dir_all(&fresh);
    make_snapshot(root, maker, &fresh)?;
    make_embed(root, maker, &fresh)?;
    for file in SNAPSHOT_FILES.iter().chain(&EMBED_FILES) {
        let (expected, made) = (embedded.join(file), fresh.join(file));
        let (expected_bytes, made_bytes) = (read_file(&expected)?, read_file(&made)?);
        if expected_bytes != made_bytes {
            let offset = expected_bytes
                .iter()
                .zip(&made_bytes)
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| expected_bytes.len().min(made_bytes.len()));
            return Err(XtaskError::Failed(format!(
                "{} ({} bytes), which the build embeds, isn't what a second run makes of the \
                 sources now, {} ({} bytes): they differ first at byte {offset}; the made files \
                 are kept",
                expected.display(),
                expected_bytes.len(),
                made.display(),
                made_bytes.len(),
            )));
        }
    }
    let name = crate::cmd::relative(root, binary);
    let parts = embedded_parts(&fresh)?;
    let missing = not_held(&read_file(binary)?, &parts);
    if !missing.is_empty() {
        return Err(XtaskError::Failed(format!(
            "{name} doesn't hold what its build makes of the sources now: no run of its bytes is \
             {}; the made files are kept in {}",
            missing.join(", "),
            fresh.display()
        )));
    }
    let _ = fs::remove_dir_all(&fresh);
    println!(
        "[xtask] {name} holds the snapshot, the residual scripts, the embed, and the code caches \
         a second run makes of the sources, byte for byte"
    );
    Ok(())
}

/// What a binary built from the files in `dir` holds, by a name to print: the
/// snapshot, the embed, and the code caches, each file whole, and each
/// residual script's text, from the table.
fn embedded_parts(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, XtaskError> {
    let mut parts = Vec::new();
    for file in std::iter::once(SNAPSHOT_FILE).chain(EMBED_FILES) {
        parts.push((file.to_owned(), read_file(&dir.join(file))?));
    }
    let table = dir.join(RESIDUAL_TABLE_FILE);
    let text = fs::read_to_string(&table).map_err(|error| XtaskError::io("read", &table, error))?;
    let texts = residual_texts(&text).filter(|texts| !texts.is_empty());
    parts.extend(texts.ok_or_else(|| {
        XtaskError::Failed(format!(
            "{} isn't the table `make-snapshot` writes, one `(specifier, text)` a line",
            table.display()
        ))
    })?);
    Ok(parts)
}

/// The `(specifier, text)` of each line of `table`, a `residual.rs`, that
/// holds an entry, or `None` for one that isn't two string literals.
fn residual_texts(table: &str) -> Option<Vec<(String, Vec<u8>)>> {
    table
        .lines()
        .filter_map(|line| line.strip_prefix("    ("))
        .map(|entry| {
            let (specifier, rest) = string_literal(entry)?;
            let (text, rest) = string_literal(rest.strip_prefix(", ")?)?;
            (rest == "),").then(|| (specifier, text.into_bytes()))
        })
        .collect()
}

/// The string the Rust literal at the start of `source` names, and what
/// follows it, or `None` for no literal or an escape `{:?}` doesn't write.
fn string_literal(source: &str) -> Option<(String, &str)> {
    let mut text = String::new();
    let mut chars = source.strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => return Some((text, chars.as_str())),
            '\\' => text.push(match chars.next()? {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '0' => '\0',
                same @ ('\\' | '"' | '\'') => same,
                'u' => {
                    let (digits, rest) = chars.as_str().strip_prefix('{')?.split_once('}')?;
                    chars = rest.chars();
                    char::from_u32(u32::from_str_radix(digits, 16).ok()?)?
                }
                _ => return None,
            }),
            plain => text.push(plain),
        }
    }
}

/// The names of `parts` whose bytes lie nowhere in `binary`, in one pass over
/// it: only where a part's first two bytes lie is any compared. One too short
/// to have two is named too.
fn not_held<'a>(binary: &[u8], parts: &'a [(String, Vec<u8>)]) -> Vec<&'a str> {
    let mut starts = vec![false; 1 << 16];
    for (_, bytes) in parts {
        if let &[first, second, ..] = &bytes[..] {
            starts[usize::from(u16::from_le_bytes([first, second]))] = true;
        }
    }
    let mut missing: Vec<&(String, Vec<u8>)> = parts.iter().collect();
    for (at, pair) in binary.windows(2).enumerate() {
        if starts[usize::from(u16::from_le_bytes([pair[0], pair[1]]))] {
            missing.retain(|(_, bytes)| bytes.len() < 2 || !binary[at..].starts_with(bytes));
        }
    }
    missing.into_iter().map(|(name, _)| name.as_str()).collect()
}

/// Runs the smoke fixture with `binary` twice, once seeing the build tree and
/// once with the registry's sources, the vendored crates, and gro's
/// extension sources hidden, and fails unless both succeed with the same
/// output.
fn off_build_tree(root: &Path, binary: &Path) -> StepResult {
    let fixtures = root.join("crates/gro_cli/tests/fixtures/run");
    let gro_js = root.join("crates/gro_runtime/js");
    // the embed's sources, which a snapshot build never reads from disk
    let gro_lib = root.join("src/lib");
    // the patched crates, path dependencies, so their sources sit in the
    // checkout, `deno_web`'s JS among them
    let deno_core = root.join("vendor/deno_core");
    let deno_web = root.join("vendor/deno_web");
    // every other crate's sources, the `deno_webidl` JS among them
    let registry = cargo_home().join("registry/src");
    // a residual script's file must vanish with it, or the check proves nothing
    let residual = binary.with_file_name("residual.txt");
    let probe_source = residual_web_script(&residual)
        .map(|name| deno_web.join(name))
        .ok_or_else(|| {
            XtaskError::Failed(format!(
                "no residual deno_web script in {} to check the hiding with",
                residual.display()
            ))
        })?;

    // the mechanism first, so a machine without it fails as such, not as a fixture failure
    let probe = Command::new("unshare")
        .args(["-rm", "sh", "-c", "mount -t tmpfs tmpfs \"$1\"", "sh"])
        .arg(&gro_js)
        .output();
    if !probe.as_ref().is_ok_and(|output| output.status.success()) {
        return Err(XtaskError::Failed(format!(
            "the off-build-tree check needs unprivileged user and mount namespaces \
             (`unshare -rm` with a tmpfs mount), and they're unavailable here: {}",
            probe.map_or_else(
                |error| error.to_string(),
                |output| String::from_utf8_lossy(&output.stderr).trim().to_owned()
            )
        )));
    }

    println!(
        "\n[xtask] {} run {SMOKE_FIXTURE}, seeing the build tree and then with {}, {}, {}, {}, \
         and {} hidden",
        crate::cmd::relative(root, binary),
        registry.display(),
        crate::cmd::relative(root, &deno_core),
        crate::cmd::relative(root, &deno_web),
        crate::cmd::relative(root, &gro_js),
        crate::cmd::relative(root, &gro_lib)
    );
    let seen = Command::new(binary)
        .args(["run", SMOKE_FIXTURE])
        .current_dir(&fixtures)
        .output();
    // tmpfs over all five, then prove the files are gone, and the registry
    // and `src/lib` empty, before running
    let script = "mount -t tmpfs tmpfs \"$1\" && mount -t tmpfs tmpfs \"$2\" \
                  && mount -t tmpfs tmpfs \"$3\" && mount -t tmpfs tmpfs \"$4\" \
                  && mount -t tmpfs tmpfs \"$5\" || exit 90\n\
                  for hidden in \"$6\" \"$7\" \"$8\"; do\n\
                  if [ -e \"$hidden\" ]; then echo \"still visible: $hidden\" >&2; exit 91; fi\n\
                  done\n\
                  for empty in \"$1\" \"$5\"; do\n\
                  if [ -n \"$(ls -A \"$empty\")\" ]; then echo \"still visible: $empty\" >&2; exit 91; fi\n\
                  done\n\
                  exec \"$9\" run \"${10}\"";
    let hidden = Command::new("unshare")
        .args(["-rm", "sh", "-c", script, "sh"])
        .arg(&registry)
        .arg(&deno_core)
        .arg(&deno_web)
        .arg(&gro_js)
        .arg(&gro_lib)
        .arg(&probe_source)
        .arg(deno_core.join("lib.rs"))
        .arg(gro_js.join("bootstrap.js"))
        .arg(binary)
        .arg(SMOKE_FIXTURE)
        .current_dir(&fixtures)
        .output();
    match (seen, hidden) {
        (Ok(seen), Ok(hidden))
            if seen.status.success() && hidden.status.success() && seen.stdout == hidden.stdout =>
        {
            println!("[xtask] both runs succeeded with the same output");
            Ok(())
        }
        (seen, hidden) => Err(XtaskError::Failed(format!(
            "the off-build-tree check failed\n  seeing the build tree: {}\n  hidden: {}",
            describe(&seen),
            describe(&hidden)
        ))),
    }
}

fn describe(output: &std::io::Result<Output>) -> String {
    match output {
        Ok(output) => format!(
            "{}, stdout {:?}, stderr {:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(error) => error.to_string(),
    }
}

/// The file name of the first `deno_web` script `residual.txt` lists, one
/// the binary embeds and its build read from the vendored crate, to check
/// the hiding with.
fn residual_web_script(list: &Path) -> Option<String> {
    fs::read_to_string(list)
        .ok()?
        .lines()
        .find_map(|specifier| specifier.strip_prefix("ext:deno_web/"))
        .map(ToOwned::to_owned)
}

/// Cargo's home: `CARGO_HOME`, else `~/.cargo`.
fn cargo_home() -> PathBuf {
    std::env::var_os("CARGO_HOME").map_or_else(
        || {
            std::env::var_os("HOME")
                .map_or_default(PathBuf::from)
                .join(".cargo")
        },
        PathBuf::from,
    )
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    /// The parts a binary doesn't hold are named: one with a byte changed,
    /// one it holds the start of at its end alone, and one too short to look
    /// for, and not one it holds, wherever it lies.
    #[test]
    fn not_held_names_each_part_the_binary_lacks() {
        let part = |name: &str, bytes: &[u8]| (name.to_owned(), bytes.to_vec());
        let parts = [
            part("start", b"abc"),
            part("middle", b"bcab"),
            part("end", b"xyz"),
            part("changed", b"abX"),
            part("cut", b"yz!"),
            part("short", b"a"),
        ];
        assert_eq!(not_held(b"abcab..xyz", &parts), ["changed", "cut", "short"]);
        assert_eq!(not_held(b"", &parts).len(), parts.len());
    }

    /// The table's texts are read back as they were: each escape Rust's
    /// `{:?}` writes of an ASCII string, and a quoted comma and parenthesis.
    #[test]
    fn residual_texts_reads_the_table_s_literals_back() {
        let ascii: String = (0u8..128).map(char::from).collect();
        let sources = [("ext:a/a.js", ascii.as_str()), ("ext:b.js", "\", \"),\n\\")];
        let mut table =
            String::from("// a comment\npub static RESIDUAL_LAZY_JS: &[(&str, &str)] = &[\n");
        for (specifier, text) in sources {
            writeln!(table, "    ({specifier:?}, {text:?}),").unwrap();
        }
        table.push_str("];\n");
        let read = residual_texts(&table).unwrap();
        assert_eq!(
            read,
            sources.map(|(specifier, text)| (specifier.to_owned(), text.as_bytes().to_vec()))
        );
        for broken in [
            "    (\"a\", \"\\q\"),",
            "    (\"a\"),",
            "    (\"a\", \"b\")",
        ] {
            assert_eq!(residual_texts(broken), None, "{broken}");
        }
    }

    /// The snapshot is current only when its files exist and its stamp
    /// holds the key of the plain binary and vendored scripts by content:
    /// a binary put back in place with its old modification time, as cargo
    /// does on switching back to an earlier build's flags, is still read.
    #[test]
    fn the_snapshot_is_current_only_for_the_inputs_it_was_made_from() {
        let dir =
            std::env::temp_dir().join(format!("xtask_snapshot_current_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scripts")).unwrap();
        let write = |name: &str, contents: &[u8]| {
            let path = dir.join(name);
            fs::write(&path, contents).unwrap();
            // an old time on every input, as a binary cargo puts back has
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(5))
                .unwrap();
            path
        };
        for file in SNAPSHOT_FILES {
            write(file, b"");
        }
        let plain = write("fgro", b"binary one");
        write("scripts/a.js", b"script a");
        let scripts = vec!["scripts/a.js".to_owned()];
        let stamp = dir.join("stage_one.stamp");
        let key = snapshot_key(&dir, &plain, &scripts).unwrap();
        assert!(!snapshot_is_current(&dir, &stamp, &key));
        fs::write(&stamp, &key).unwrap();
        assert!(snapshot_is_current(&dir, &stamp, &key));
        assert_eq!(snapshot_key(&dir, &plain, &scripts).unwrap(), key);

        // another binary, older than the stamp
        write("fgro", b"binary two");
        let rebuilt = snapshot_key(&dir, &plain, &scripts).unwrap();
        assert!(!snapshot_is_current(&dir, &stamp, &rebuilt));
        write("fgro", b"binary one");

        // a script edited, older than the stamp
        write("scripts/a.js", b"script A");
        let edited = snapshot_key(&dir, &plain, &scripts).unwrap();
        assert!(!snapshot_is_current(&dir, &stamp, &edited));
        write("scripts/a.js", b"script a");

        // a script added, and one renamed
        write("scripts/b.js", b"");
        let added = vec!["scripts/a.js".to_owned(), "scripts/b.js".to_owned()];
        assert_ne!(snapshot_key(&dir, &plain, &added).unwrap(), key);
        write("scripts/c.js", b"script a");
        let renamed = vec!["scripts/c.js".to_owned()];
        assert_ne!(snapshot_key(&dir, &plain, &renamed).unwrap(), key);

        // the same bytes in one stream, a script's path and bytes moved into
        // the binary
        let merged = write("merged", b"binary onescripts/a.js\0script a");
        assert_ne!(snapshot_key(&dir, &merged, &[]).unwrap(), key);
        assert_eq!(snapshot_key(&dir, &plain, &scripts).unwrap(), key);

        // a missing output
        fs::remove_file(dir.join(SNAPSHOT_FILES[0])).unwrap();
        assert!(!snapshot_is_current(&dir, &stamp, &key));
        write(SNAPSHOT_FILES[0], b"");

        // a removed stamp, and a missing input
        remove_stamp(&stamp).unwrap();
        remove_stamp(&stamp).unwrap();
        assert!(!snapshot_is_current(&dir, &stamp, &key));
        assert!(snapshot_key(&dir, &dir.join("none"), &scripts).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_binary_that_names_a_test_s_way_in_is_told() {
        // the second as a release build's code holds it, between two instructions
        for bytes in [&b"\0GRO_TEST_ANY\0"[..], b"H\xb8GRO_TESTH\x89\x07_ANY"] {
            assert_eq!(count(bytes, TEST_WAYS), 1, "{bytes:?}");
        }
        for bytes in [&b""[..], b"GRO_FALLBACK\0GRO_TES"] {
            assert_eq!(count(bytes, TEST_WAYS), 0, "{bytes:?}");
        }
        // a report's name is a test's build's too
        assert_eq!(count(b"GRO_TESTING_CODE_CACHE", TEST_WAYS), 1);
    }

    #[test]
    fn commit_value_marks_a_dirty_tree() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let state = |dirty| GitState {
            sha: sha.to_owned(),
            dirty,
        };
        assert_eq!(commit_value(&state(false)), sha);
        assert_eq!(commit_value(&state(true)), format!("{sha}-dirty"));
    }

    /// The filter [`verify`] runs `gro_runtime`'s tests by matches the tests
    /// it means: `runtime.rs` has a `tests` module, `runtime/tests.rs` the
    /// child test every snapshot probe runs in, and `eval_refusals` the test
    /// that starts its runtimes from the build's snapshot. A renamed module
    /// or test would otherwise leave the step running nothing, and passing.
    #[test]
    fn verify_s_runtime_tests_filter_matches_the_tests() {
        assert_eq!(RUNTIME_TESTS, "runtime::tests::");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../gro_runtime/src");
        let read = |file: &str| fs::read_to_string(src.join(file)).unwrap();
        assert!(read("runtime.rs").contains("\nmod tests;\n"));
        let tests = read("runtime/tests.rs");
        assert!(tests.contains("\nmod eval_refusals;\n"));
        assert!(tests.contains("\nfn snapshot_child() {\n"));
        assert!(
            read("runtime/tests/eval_refusals.rs")
                .contains("\nfn the_built_snapshot_refuses_the_refused_ops() {\n")
        );
    }

    /// The integration tests [`verify`] runs are `gro_cli`'s, every one:
    /// each file of `crates/gro_cli/tests/` and each directory there with a
    /// `main.rs`, as cargo finds them.
    #[test]
    fn verify_runs_every_integration_test_of_gro_cli() {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../gro_cli/tests");
        let mut found: Vec<String> = fs::read_dir(&tests)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension().is_some_and(|extension| extension == "rs")
                    || path.join("main.rs").is_file()
            })
            .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
            .collect();
        found.sort_unstable();
        assert!(!found.is_empty());
        let mut run: Vec<&str> = INTEGRATION_TESTS
            .iter()
            .flat_map(|(_, tests)| tests.iter().copied())
            .collect();
        run.sort_unstable();
        run.dedup();
        assert_eq!(run, found);
    }
}
