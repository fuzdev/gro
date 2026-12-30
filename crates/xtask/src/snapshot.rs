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
//!    code cache does.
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
//! that the snapshot `fgro`'s own `make-snapshot` reproduces the
//! snapshot it embeds byte for byte ([`reproduce`]), that its own
//! `make-embed` makes the embed it holds from the checkout's `src` now,
//! module by module, and from its own snapshot the code caches it holds,
//! the embed's keyed by that embed and the peers' by their entries, byte
//! for byte, and its own `make-script-cache` each engine's script cache
//! from its snapshot and the residual scripts it embeds, each in a process
//! of its own ([`check_embed`]), clippy over the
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

/// The file `fgro make-embed` writes beside the snapshot's, which stage two
/// embeds (`gro_runtime::embed::EMBED_FILE`).
pub const EMBED_FILE: &str = "embed.bin";

/// The code cache `fgro make-embed` writes beside the embed, which stage
/// two embeds (`gro_runtime::code_cache::CODE_CACHE_FILE`).
pub const CODE_CACHE_FILE: &str = "code_cache.bin";

/// The peer files' code cache `fgro make-embed` writes beside the embed's,
/// which stage two embeds (`gro_runtime::code_cache::peers::PEER_CACHE_FILE`).
pub const PEER_CACHE_FILE: &str = "peer_cache.bin";

/// The engines `fgro make-script-cache` makes a script cache for, by the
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
    /// The `GRO_COMMIT` it goes with.
    pub commit: String,
    /// The `GRO_VERSION` it goes with.
    pub version: String,
}

impl SnapshotDir {
    /// Stage two's environment, which any cargo build of `gro_cli` with
    /// the `snapshot` feature takes to embed this directory: [`verify`]'s
    /// builds, so they reuse stage two's `gro_cli` rather than rebuilding
    /// it, and `cargo xtask faults`' of a snapshot test.
    pub const fn env(&self) -> [(&'static str, &str); 3] {
        [
            ("GRO_SNAPSHOT_DIR", self.dir.as_str()),
            (COMMIT_ENV, self.commit.as_str()),
            (VERSION_ENV, self.version.as_str()),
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
    let _ = fs::remove_file(&linked);
    fs::hard_link(&built, &linked).map_err(|error| {
        XtaskError::Failed(format!(
            "failed to link {} to {}: {error}",
            built.display(),
            linked.display()
        ))
    })?;
    println!("\n[xtask] built {}", linked.display());
    Ok(SnapshotBuild {
        binary: linked,
        snapshot,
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
        // its stdout carries only deno_core's progress lines; its errors go to stderr
        crate::cmd::run_program_to(
            root,
            &[],
            &plain,
            &crate::cmd::relative(root, &plain),
            &["make-snapshot", &web_scripts_arg(root), &dir_arg],
            Stdio::null(),
        )?;
        fs::write(&stamp, &key).map_err(|error| XtaskError::io("write", &stamp, error))?;
    }
    // every build, outside the stamp: the embed follows `src/lib`, which
    // the plain binary doesn't
    make_embed(root, &plain, &dir)?;
    // read last, so they name the tree this build compiles
    let version = package_version(root)?;
    let commit = commit(root);
    Ok(SnapshotDir {
        dir: dir_arg,
        commit,
        version,
    })
}

/// Runs `binary`'s `make-embed` on the checkout's `src` into `dir`, then
/// its `make-script-cache` for each engine, each in a process of its own,
/// set up with that engine's flags: a plain binary makes the code caches in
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
pub const SNAPSHOT_FILES: [&str; 3] = ["snapshot.bin", "residual.rs", "residual.txt"];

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
/// release one: the size budgets, that it reproduces its snapshot, clippy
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
    reproduce(root, binary)?;
    check_embed(root, binary)?;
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
    let snapshot_bytes = Some(size(&binary.with_file_name("snapshot.bin"))?);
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
/// (`GRO_TEST_UNBOXED`, `GRO_TEST_NET`, `GRO_TESTING_CODE_CACHE`).
///
/// No longer than this: a release build can hold a short name as the numbers its
/// code copies eight bytes at a time, so a search for `GRO_TEST_` finds none in a
/// build that reads `GRO_TEST_NET`. [`finds_a_test_way`] says whether one for this
/// still does.
const TEST_WAYS: &[u8] = b"GRO_TEST";

/// What the names of the `testing` feature's reports start with, which are long
/// enough that a release build keeps them whole in its data: finding one says
/// nothing of whether `GRO_TEST_NET` is found.
const TEST_REPORTS: &[u8] = b"GRO_TESTING";

/// Fails if `binary` reads a variable that's a test's way in, which would mean it
/// was built with a dependency's `testing` feature on, or without its snapshot's.
fn no_test_ways(root: &Path, binary: &Path) -> StepResult {
    let name = crate::cmd::relative(root, binary);
    if count(&read_binary(binary)?, TEST_WAYS) > 0 {
        return Err(XtaskError::Failed(format!(
            "{name} holds the name of a variable only a test's build reads, GRO_TEST*"
        )));
    }
    println!("[xtask] {name} holds the name of no variable a test's way in reads");
    Ok(())
}

/// Fails unless [`no_test_ways`] would refuse the `fgro` the integration tests last
/// ran, for its `GRO_TEST_NET`. That one is `binary`'s profile with the `testing`
/// features on, and the last measurement's feature.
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
    if names_test_net(&read_binary(&tested)?) {
        return Ok(());
    }
    Err(XtaskError::Failed(format!(
        "{} was built for tests and GRO_TEST_NET isn't found in it, so finding no GRO_TEST* in \
         {} says nothing",
        crate::cmd::relative(root, &tested),
        crate::cmd::relative(root, binary)
    )))
}

fn read_binary(binary: &Path) -> Result<Vec<u8>, XtaskError> {
    fs::read(binary).map_err(|error| XtaskError::io("read", binary, error))
}

/// Whether the `bytes` of a snapshot build hold the start of `GRO_TEST_NET`, the one
/// name of a test's way in such a build can have beside its reports'.
fn names_test_net(bytes: &[u8]) -> bool {
    count(bytes, TEST_WAYS) > count(bytes, TEST_REPORTS)
}

/// How many times `bytes` hold `name`.
fn count(bytes: &[u8], name: &[u8]) -> usize {
    bytes
        .windows(name.len())
        .filter(|window| *window == name)
        .count()
}

/// Runs `binary`'s `make-snapshot` into a fresh directory beside it and fails
/// unless each file matches, byte for byte, the one beside `binary` that its
/// build embedded (cargo rebuilds `gro_cli` when either changes). A second
/// process making the same snapshot proves it a function of its sources: a
/// difference is hash order or uninitialized memory reaching the blob.
fn reproduce(root: &Path, binary: &Path) -> StepResult {
    let embedded = binary.parent().unwrap_or(root);
    let fresh = embedded.join("reproduce");
    let fresh_arg = fresh.display().to_string();
    let _ = fs::remove_dir_all(&fresh);
    // its stdout carries only deno_core's progress lines; its errors go to stderr
    crate::cmd::run_program_to(
        root,
        &[],
        binary,
        &crate::cmd::relative(root, binary),
        &["make-snapshot", &web_scripts_arg(root), &fresh_arg],
        Stdio::null(),
    )?;
    for file in SNAPSHOT_FILES {
        let read =
            |path: &Path| fs::read(path).map_err(|error| XtaskError::io("read", path, error));
        let (expected, made) = (embedded.join(file), fresh.join(file));
        let (expected_bytes, made_bytes) = (read(&expected)?, read(&made)?);
        if expected_bytes != made_bytes {
            let offset = expected_bytes
                .iter()
                .zip(&made_bytes)
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| expected_bytes.len().min(made_bytes.len()));
            return Err(XtaskError::Failed(format!(
                "the snapshot isn't reproducible: {} ({} bytes) differs from the embedded {} \
                 ({} bytes), first at byte {offset}; the made files are kept in {}",
                made.display(),
                made_bytes.len(),
                expected.display(),
                expected_bytes.len(),
                fresh.display()
            )));
        }
    }
    let _ = fs::remove_dir_all(&fresh);
    println!(
        "[xtask] {} reproduces its embedded snapshot byte for byte",
        crate::cmd::relative(root, binary)
    );
    Ok(())
}

/// Runs `binary`'s `make-embed` on the checkout's `src` into a fresh
/// directory beside it: a binary that embeds a blob fails there unless its
/// own decodes, module by module, to the one the sources make now, so a
/// build that included a stale `embed.bin` fails here, and unless its own
/// code caches are keyed by what they were made for and are, byte for
/// byte, the ones a second process makes from the binary's snapshot, that
/// blob, and the pinned peer files, so a cache that isn't a function of
/// them fails here too. The made files must
/// also be the ones beside `binary`, byte for byte, which the next build
/// would embed.
fn check_embed(root: &Path, binary: &Path) -> StepResult {
    let embedded = binary.parent().unwrap_or(root);
    let fresh = embedded.join("embed_check");
    let _ = fs::remove_dir_all(&fresh);
    make_embed(root, binary, &fresh)?;
    let read = |path: &Path| fs::read(path).map_err(|error| XtaskError::io("read", path, error));
    for file in EMBED_FILES {
        let (expected, made) = (embedded.join(file), fresh.join(file));
        if read(&expected)? != read(&made)? {
            return Err(XtaskError::Failed(format!(
                "{} differs from {}, which the sources make now; the made files are kept",
                expected.display(),
                made.display()
            )));
        }
    }
    let _ = fs::remove_dir_all(&fresh);
    println!(
        "[xtask] {} embeds the modules src/lib holds now, with the code cache its snapshot \
         makes of them",
        crate::cmd::relative(root, binary)
    );
    Ok(())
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
    use super::*;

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
        for bytes in [&b"\0GRO_TEST_NET\0"[..], b"H\xb8GRO_TESTH\x89\x07_NET"] {
            assert!(names_test_net(bytes), "{bytes:?}");
        }
        for bytes in [&b""[..], b"GRO_FALLBACK\0GRO_TES"] {
            assert_eq!(count(bytes, TEST_WAYS), 0, "{bytes:?}");
        }
        // a report's name is a test's build's too, and isn't the variable's
        let report = b"GRO_TESTING_CODE_CACHE";
        assert_eq!(count(report, TEST_WAYS), 1);
        assert!(!names_test_net(report));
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
