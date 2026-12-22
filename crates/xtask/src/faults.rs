//! `cargo xtask faults [NAME...]`: plants each of the escape suite's kept
//! faults ([`FAULTS_FILE`]) in turn, runs the test it names, and fails
//! unless that test fails, so a test that claims a promise is shown to hold
//! it, not just to exist. The census (`escape/promises.rs`) holds the table
//! to the tree in the gate: each fault still applies, and names a test on
//! its promise's row. This command is the slow half, since each fault
//! rebuilds what its file is part of, so its gate is CI's `faults` job
//! (`.github/workflows/check.yml`), not `cargo xtask check`; locally, run
//! it after changing a fault's file or test.
//!
//! A fault is an anchored edit: text that occurs exactly once in its file,
//! and what replaces it. One whose text no longer occurs once is redone or
//! deleted, never skipped, and the census refuses it before this runs.
//!
//! A run plants in a copy of the checkout ([`copy`]), one file at a time,
//! and only reads the checkout itself.
//!
//! Before any fault, each test named runs on the clean copy and must pass,
//! the positive control: a test that fails, or is ignored or filtered out,
//! proves nothing when it fails with a fault planted.
//! Then each fault is planted, its test target built (a fault that doesn't
//! build shows nothing, as a compile error isn't a test failing), its test
//! run, and the file restored. A test is caught only by the line naming it
//! `FAILED`, which libtest prints and so does each target with no harness,
//! for each case it runs whole: a run that ends before the test reports is
//! a miss, never a catch, so another case failing can't stand in for the
//! fault's. A fault is caught only when a
//! line of the run's output also begins with its `expect`: a test that
//! holds many checks, like the plan's properties, fails for a fault of any
//! of them, so each fault names the line whose failure shows its own. Every
//! fault is tried, and every miss is listed at the end with why.
//!
//! A test that runs from a snapshot build alone, one its attributes ignore
//! without the `snapshot` feature (`cfg_attr(not(feature = "snapshot"),
//! ignore = ...)`, as the census reads them), is built and run with that
//! feature, against the copy's snapshot directory
//! ([`snapshot::make_snapshot_dir`]) made from the tree it runs on: the
//! clean tree for its control, and again with each of its faults planted, so
//! a fault in what the snapshot or the embed is made from, gro's own JS,
//! `src/lib`, or an op, is in the build its test runs. A fault that the
//! plain `fgro` doesn't build with, or that its snapshot or embed can't be
//! made with, is a miss as one that doesn't build is. Without the feature
//! the test would be ignored, which the control refuses.

mod copy;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::cmd::{Profile, cargo_dirs};
use crate::error::XtaskError;
use crate::snapshot::{self, SnapshotDir};

use self::copy::Copy;

/// The kept faults, from the workspace root.
const FAULTS_FILE: &str = "crates/gro_cli/tests/escape/faults.json";

/// One kept fault: the edit that plants it, and the test it must fail.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fault {
    /// Its name, `<promise>_<what>`, `plan_<what>`, `suite_<what>`,
    /// `box_<what>`, or `fs_<what>`.
    name: String,
    /// The promise it breaks, or `None` for the plan's grants and refusals
    /// beside the promises, a part of the suite itself, the box's start or
    /// a wall of it as installed, or the builtin `fs` or its Node twin.
    promise: Option<String>,
    /// The test that must fail, `<path from the root>::<fn>`.
    test: String,
    /// For a test that's a case of a target with no harness, the name its
    /// line carries where that isn't the function's: a case the function
    /// runs under another name, like `walls_inet_refused` for `walls`.
    case: Option<String>,
    /// The file it edits, from the root.
    file: String,
    /// The text it replaces, which occurs exactly once in `file`.
    old: String,
    /// What replaces it.
    new: String,
    /// What a line of the test's failure begins with when the fault's own
    /// check fails.
    expect: String,
}

/// How a test named `<path>::<fn>` runs under cargo.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TestRun {
    /// The arguments to `cargo test` that build its target: the package and
    /// the target.
    target: Vec<String>,
    /// The name its line of output carries: its libtest path, or a case's
    /// name in a target with no harness.
    name: String,
    /// Whether it's a libtest test. Its run passes `--exact` and the name
    /// either way: `run_box`, a target with no harness, runs the case it
    /// names alone, and the others with none run every case.
    libtest: bool,
    /// Whether it runs from a snapshot build alone ([`snapshot_only`]), so
    /// it's built with the `snapshot` feature against the snapshot's
    /// directory.
    snapshot: bool,
}

impl TestRun {
    /// `cargo test`'s arguments to build the target without running it.
    fn build_args(&self) -> Vec<String> {
        let mut args = self.test_args();
        args.push("--no-run".to_owned());
        args
    }

    /// `cargo test`'s arguments to run the test alone.
    fn run_args(&self) -> Vec<String> {
        let mut args = self.test_args();
        args.extend(["--".to_owned(), "--exact".to_owned(), self.name.clone()]);
        args
    }

    /// `cargo test`'s arguments naming the target, with the `snapshot`
    /// feature for a test that runs from a snapshot build alone.
    fn test_args(&self) -> Vec<String> {
        let mut args = vec!["test".to_owned(), "--locked".to_owned()];
        args.extend(self.target.iter().cloned());
        if self.snapshot {
            args.extend(["--features".to_owned(), "snapshot".to_owned()]);
        }
        args
    }
}

/// What a test did in one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed,
    /// Ignored.
    Ignored,
    /// No line names it: filtered out, gone, or the run ended before it
    /// reported.
    Unreported,
}

/// Reads the kept faults from `text`, the JSON of [`FAULTS_FILE`].
fn parse_faults(text: &str) -> Result<Vec<Fault>, String> {
    let json: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("{FAULTS_FILE}: {error}"))?;
    let faults = json["faults"]
        .as_array()
        .ok_or_else(|| format!("{FAULTS_FILE} has no `faults` array"))?;
    faults
        .iter()
        .map(|fault| {
            let name = fault["name"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("a fault in {FAULTS_FILE} has no string `name`"))?;
            let field = |key: &str| {
                fault[key]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{name} in {FAULTS_FILE} has no string `{key}`"))
            };
            Ok(Fault {
                promise: fault["promise"].as_str().map(str::to_owned),
                test: field("test")?,
                case: fault["case"].as_str().map(str::to_owned),
                file: field("file")?,
                old: field("old")?,
                new: field("new")?,
                expect: field("expect").and_then(|expect| {
                    // an empty prefix begins every line, so any failure would catch it
                    if expect.is_empty() {
                        Err(format!("{name} in {FAULTS_FILE} has an empty `expect`"))
                    } else {
                        Ok(expect)
                    }
                })?,
                name,
            })
        })
        .collect()
}

/// The targets of `manifest`, a `Cargo.toml`'s text, that run with no
/// libtest harness, by name.
fn harnessless(manifest: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut name = None;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            name = None;
        } else if let Some(value) = line.strip_prefix("name = ") {
            name = Some(value.trim_matches('"').to_owned());
        } else if line == "harness = false"
            && let Some(name) = name.take()
        {
            found.push(name);
        }
    }
    found
}

/// How `test`, `<path from the root>::<fn>`, runs under cargo, reading the
/// crate's manifest and layout from `root`: a module of `src/` by its
/// module path in the crate's library, or its binaries where it has none,
/// and a file of `tests/` in its target, by its path within it.
fn locate(root: &Path, test: &str) -> Result<TestRun, String> {
    let bad = |why: &str| format!("{test}: {why}");
    let (path, name) = test
        .rsplit_once("::")
        .ok_or_else(|| bad("not `<path>::<fn>`"))?;
    let rest = path
        .strip_prefix("crates/")
        .ok_or_else(|| bad("not under crates/"))?;
    let (krate, rest) = rest.split_once('/').ok_or_else(|| bad("no crate"))?;
    let rest = rest
        .strip_suffix(".rs")
        .ok_or_else(|| bad("not a .rs file"))?;
    let crate_dir = root.join("crates").join(krate);
    let mut target = vec!["-p".to_owned(), krate.to_owned()];
    // a module's path from its file's: `mod.rs` and a crate or target root
    // name their directory
    let module = |parts: &[&str]| {
        let mut parts = parts.to_vec();
        if parts
            .last()
            .is_some_and(|last| ["mod", "main", "lib"].contains(last))
        {
            parts.pop();
        }
        parts.push(name);
        parts.join("::")
    };
    let source =
        fs::read_to_string(root.join(path)).map_err(|error| bad(&format!("its file: {error}")))?;
    let snapshot = snapshot_only(&source, name);
    if let Some(module_path) = rest.strip_prefix("src/") {
        if crate_dir.join("src/lib.rs").is_file() {
            target.push("--lib".to_owned());
        } else {
            target.push("--bins".to_owned());
        }
        let parts: Vec<&str> = module_path.split('/').collect();
        return Ok(TestRun {
            target,
            name: module(&parts),
            libtest: true,
            snapshot,
        });
    }
    let in_tests = rest
        .strip_prefix("tests/")
        .ok_or_else(|| bad("neither under src/ nor tests/"))?;
    let mut parts: Vec<&str> = in_tests.split('/').collect();
    let test_target = parts.remove(0);
    if parts.is_empty() {
        // `tests/<target>.rs`, the target's root
        parts.push("main");
    }
    let manifest = fs::read_to_string(crate_dir.join("Cargo.toml"))
        .map_err(|error| bad(&format!("its crate's manifest: {error}")))?;
    target.extend(["--test".to_owned(), test_target.to_owned()]);
    if harnessless(&manifest).iter().any(|t| t == test_target) {
        return Ok(TestRun {
            target,
            name: name.to_owned(),
            libtest: false,
            snapshot,
        });
    }
    Ok(TestRun {
        target,
        name: module(&parts),
        libtest: true,
        snapshot,
    })
}

/// Whether the function `name` of `source` runs from a snapshot build
/// alone: an attribute above it, back to the item before it, ignores it
/// unless the `snapshot` feature is on, as the census reads a test's
/// attributes (`escape/promises.rs`).
fn snapshot_only(source: &str, name: &str) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    let defines = |line: &&str| {
        let line = line.trim_start();
        let line = line
            .strip_prefix("pub(crate) ")
            .or_else(|| line.strip_prefix("pub "))
            .unwrap_or(line);
        line.starts_with(&format!("fn {name}(")) || line.starts_with(&format!("fn {name}<"))
    };
    let Some(at) = lines.iter().position(defines) else {
        return false;
    };
    let mut attributes: Vec<&str> = lines[..at]
        .iter()
        .rev()
        .map(|line| line.trim())
        .filter(|line| !line.starts_with("//"))
        .take_while(|line| !(line.is_empty() || line.ends_with('}') || line.ends_with(';')))
        .collect();
    attributes.reverse();
    let attributes: String = attributes.concat().split_whitespace().collect();
    attributes.contains("#[cfg_attr(not(feature=\"snapshot\"),ignore")
}

/// What the test `name` did, from its run's stdout: the line libtest
/// prints for it, as each target with no harness does for each case.
fn outcome(name: &str, stdout: &str) -> Outcome {
    let prefix = format!("test {name} ... ");
    match stdout.lines().find_map(|line| line.strip_prefix(&prefix)) {
        Some("ok") => Outcome::Passed,
        Some(word) if word.starts_with("ignored") => Outcome::Ignored,
        Some(_) => Outcome::Failed,
        None => Outcome::Unreported,
    }
}

/// One cargo run: whether it succeeded, its output, and how long it took.
struct Ran {
    success: bool,
    stdout: String,
    stderr: String,
    took: Duration,
}

impl Ran {
    /// Its stdout, then its stderr.
    fn output(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

/// Runs cargo in `copy` with `args`, against `snapshot` for a test that runs
/// from a snapshot build alone.
fn cargo(copy: &Copy, snapshot: Option<&SnapshotDir>, args: &[String]) -> Result<Ran, XtaskError> {
    let start = Instant::now();
    let output = Command::new("cargo")
        .args(args)
        .envs(copy.cargo_env())
        .envs(snapshot.map(SnapshotDir::env).into_iter().flatten())
        .current_dir(&copy.root)
        .output()
        .map_err(|source| XtaskError::Spawn {
            display: "cargo".to_owned(),
            source,
        })?;
    Ok(Ran {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        took: start.elapsed(),
    })
}

/// Whether a line of `output` begins with `expect`.
fn shows(expect: &str, output: &str) -> bool {
    output.lines().any(|line| line.starts_with(expect))
}

/// The last lines of `text`, for a failure's message.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(30)..].join("\n")
}

/// Makes `copy`'s snapshot directory from the tree as it is.
fn make_snapshot(copy: &Copy) -> Result<SnapshotDir, XtaskError> {
    let env = copy.cargo_env();
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    snapshot::make_snapshot_dir(&copy.root, &copy.target, Profile::Debug, &env)
}

/// A fault in place, taken out by [`Planted::restore`]. A run that ends
/// first leaves it in the copy, which the next run's sync overwrites.
struct Planted {
    path: PathBuf,
    original: String,
}

impl Planted {
    /// Plants `fault` in `copy`.
    fn plant(copy: &Copy, fault: &Fault) -> Result<Self, XtaskError> {
        let path = copy.root.join(&fault.file);
        let original =
            fs::read_to_string(&path).map_err(|error| XtaskError::io("read", &path, error))?;
        if original.matches(&fault.old).count() != 1 {
            return Err(XtaskError::faults_input(format!(
                "{}: its text no longer occurs exactly once in {}, so redo or delete it",
                fault.name, fault.file
            )));
        }
        fs::write(&path, original.replacen(&fault.old, &fault.new, 1))
            .map_err(|error| XtaskError::io("plant a fault in", &path, error))?;
        Ok(Self { path, original })
    }

    /// Puts the original back.
    fn restore(self) -> Result<(), XtaskError> {
        fs::write(&self.path, self.original)
            .map_err(|error| XtaskError::io("restore", &self.path, error))
    }
}

/// Whether `name` selects `fault`: its name, its promise, or the path from
/// the root of the file it edits or its test is in.
fn selects(name: &str, fault: &Fault) -> bool {
    fault.name == name
        || fault.promise.as_deref() == Some(name)
        || fault.file == name
        || fault
            .test
            .rsplit_once("::")
            .is_some_and(|(path, _)| path == name)
}

/// The faults `names` select ([`selects`]), all of them when `names` is
/// empty.
fn select(faults: Vec<Fault>, names: &[String]) -> Result<Vec<Fault>, XtaskError> {
    if let Some(unknown) = names
        .iter()
        .find(|name| !faults.iter().any(|fault| selects(name, fault)))
    {
        return Err(XtaskError::faults_input(format!(
            "no fault is named {unknown}, breaks a promise of that name, or has a file or a test \
             there"
        )));
    }
    Ok(faults
        .into_iter()
        .filter(|fault| names.is_empty() || names.iter().any(|name| selects(name, fault)))
        .collect())
}

/// Runs the controls, then plants each selected fault and runs its test,
/// failing unless every control passed and every fault failed its test.
pub fn faults(root: &Path, names: &[String]) -> Result<(), XtaskError> {
    let start = Instant::now();
    let path = root.join(FAULTS_FILE);
    let text = fs::read_to_string(&path).map_err(|error| XtaskError::io("read", &path, error))?;
    let faults = select(
        parse_faults(&text).map_err(XtaskError::faults_input)?,
        names,
    )?;
    let mut located = Vec::new();
    for fault in faults {
        let mut run = locate(root, &fault.test).map_err(XtaskError::faults_input)?;
        if let Some(case) = &fault.case {
            if run.libtest {
                return Err(XtaskError::faults_input(format!(
                    "{}: names a case, but {} is a libtest test",
                    fault.name, fault.test
                )));
            }
            run.name.clone_from(case);
        }
        located.push((fault, run));
    }
    // a target's faults together, so each target is relinked for its own
    // alone; the sort is stable, so they keep the file's order otherwise
    located.sort_by_cached_key(|(_, run)| run.test_args());

    let copy = Copy::sync(root, &cargo_dirs(root)?)?;
    println!("[xtask] planting in {}", copy.root.display());
    control(&copy, &located)?;
    let mut missed = Vec::new();
    for (fault, run) in &located {
        let planted = Planted::plant(&copy, fault)?;
        let miss = try_fault(&copy, fault, run)?;
        planted.restore()?;
        if let Some(why) = miss {
            println!("[xtask] MISSED {}", fault.name);
            missed.push(format!("{} (by {}): {why}", fault.name, fault.test));
        }
    }
    println!(
        "\n[xtask] {} of {} faults caught in {:.0}s",
        located.len() - missed.len(),
        located.len(),
        start.elapsed().as_secs_f64()
    );
    if missed.is_empty() {
        Ok(())
    } else {
        Err(XtaskError::Failed(format!(
            "faults their tests didn't catch:\n  {}",
            missed.join("\n  ")
        )))
    }
}

/// Runs each test of `located` once on the clean copy, failing on one that
/// doesn't pass.
fn control(copy: &Copy, located: &[(Fault, TestRun)]) -> Result<(), XtaskError> {
    let clean = if located.iter().any(|(_, run)| run.snapshot) {
        Some(make_snapshot(copy)?)
    } else {
        None
    };
    let mut controlled: Vec<&TestRun> = Vec::new();
    for (fault, run) in located {
        if controlled.contains(&run) {
            continue;
        }
        let ran = cargo(
            copy,
            clean.as_ref().filter(|_| run.snapshot),
            &run.run_args(),
        )?;
        let outcome = outcome(&run.name, &ran.stdout);
        println!(
            "[xtask] clean: {} {outcome:?} in {:.1}s",
            run.name,
            ran.took.as_secs_f64()
        );
        if outcome != Outcome::Passed {
            return Err(XtaskError::faults_input(format!(
                "{} is {outcome:?} on the clean tree, so no fault can show it holds anything:\n{}",
                fault.test,
                tail(&ran.output())
            )));
        }
        controlled.push(run);
    }
    Ok(())
}

/// Builds and runs `fault`'s test with it planted in `copy`, returning why
/// it wasn't caught, or `None` when it was.
fn try_fault(copy: &Copy, fault: &Fault, run: &TestRun) -> Result<Option<String>, XtaskError> {
    let start = Instant::now();
    let snapshot = if run.snapshot {
        match make_snapshot(copy) {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                return Ok(Some(format!(
                    "the plain fgro doesn't build with it, or the snapshot's directory can't be \
                     made, and a fault that breaks what its test runs on isn't a test failing: \
                     {error}"
                )));
            }
        }
    } else {
        None
    };
    let built = cargo(copy, snapshot.as_ref(), &run.build_args())?;
    let building = start.elapsed();
    if !built.success {
        return Ok(Some(format!(
            "it doesn't build, and a compile error isn't a test failing:\n{}",
            tail(&built.stderr)
        )));
    }
    let ran = cargo(copy, snapshot.as_ref(), &run.run_args())?;
    println!(
        "[xtask] {}: built in {:.1}s, run in {:.1}s",
        fault.name,
        building.as_secs_f64(),
        ran.took.as_secs_f64()
    );
    let output = ran.output();
    Ok(match outcome(&run.name, &ran.stdout) {
        Outcome::Failed if shows(&fault.expect, &output) => None,
        // the test failed, but for another property than the fault's
        Outcome::Failed => Some(format!(
            "it failed, but no line begins `{}`; its failure:\n{}",
            fault.expect,
            tail(&output)
        )),
        other => Some(format!("{other:?}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_is_located_by_its_crate_target_and_module() {
        let root = crate::root();
        let run = |test| locate(&root, test).unwrap();
        let named = |krate: &str, target: &[&str], name: &str, libtest: bool| TestRun {
            target: ["-p", krate]
                .iter()
                .chain(target)
                .map(|arg| (*arg).to_owned())
                .collect(),
            name: name.to_owned(),
            libtest,
            snapshot: false,
        };
        assert_eq!(
            run("crates/gro_runtime/src/confine/tests/plan.rs::a_check"),
            named(
                "gro_runtime",
                &["--lib"],
                "confine::tests::plan::a_check",
                true
            )
        );
        assert_eq!(
            run("crates/gro_runtime/src/confine/tests/mod.rs::a"),
            named("gro_runtime", &["--lib"], "confine::tests::a", true)
        );
        // a crate with no library runs its binaries' tests
        assert_eq!(
            run("crates/gro_cli/src/verb/tests.rs::the_closure_is_node_s"),
            named(
                "gro_cli",
                &["--bins"],
                "verb::tests::the_closure_is_node_s",
                true
            )
        );
        assert_eq!(
            run("crates/gro_cli/tests/escape/promises.rs::every_promise"),
            named(
                "gro_cli",
                &["--test", "escape"],
                "promises::every_promise",
                true
            )
        );
        assert_eq!(
            run("crates/gro_cli/tests/escape/main.rs::x"),
            named("gro_cli", &["--test", "escape"], "x", true)
        );
        assert_eq!(
            run("crates/gro_cli/tests/verb.rs::a_fallback"),
            named("gro_cli", &["--test", "verb"], "a_fallback", true)
        );
        // a target with no harness runs as named, each case its own line
        assert_eq!(
            run("crates/gro_cli/tests/run_box/program_box.rs::program_box"),
            named("gro_cli", &["--test", "run_box"], "program_box", false)
        );
        assert_eq!(
            run("crates/gro_cli/tests/run_box/program_box.rs::program_box").run_args(),
            [
                "test",
                "--locked",
                "-p",
                "gro_cli",
                "--test",
                "run_box",
                "--",
                "--exact",
                "program_box"
            ]
        );
        // a test run from a snapshot build alone is built with its feature
        let snapshot =
            run("crates/gro_cli/tests/start_refused.rs::a_run_s_start_fails_closed_at_each_call");
        assert!(snapshot.snapshot);
        assert_eq!(
            snapshot.run_args(),
            [
                "test",
                "--locked",
                "-p",
                "gro_cli",
                "--test",
                "start_refused",
                "--features",
                "snapshot",
                "--",
                "--exact",
                "a_run_s_start_fails_closed_at_each_call"
            ]
        );
        assert_eq!(
            snapshot.build_args(),
            [
                "test",
                "--locked",
                "-p",
                "gro_cli",
                "--test",
                "start_refused",
                "--features",
                "snapshot",
                "--no-run"
            ]
        );
        for bad in [
            "crates/gro_cli/tests/escape/kernel.rs",
            "src/lib/x.rs::y",
            "crates/gro_cli/README.md::y",
            "crates/gro_cli/benches/x.rs::y",
        ] {
            assert!(locate(&root, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_test_a_plain_build_ignores_runs_from_a_snapshot_build() {
        let source = "#[test]\nfn plain() {}\n\n#[test]\n#[cfg_attr(\n    not(feature = \"snapshot\"),\n    \
                      ignore = \"needs one\"\n)]\nfn split() {}\n\n/// A doc.\n#[test]\n\
                      #[cfg_attr(not(feature = \"snapshot\"), ignore = \"one line\")]\n\
                      // a comment\npub fn one_line() {}\nfn after_one() {}\n\n#[test]\n\
                      #[cfg_attr(feature = \"snapshot\", ignore = \"the other way\")]\n\
                      fn other_way() {}\n\n#[test]\n#[ignore = \"outright\"]\nfn outright() {}\n\n\
                      #[test]\n#[cfg_attr(not(feature = \"prices\"), ignore = \"another\")]\n\
                      fn another_feature() {}\n";
        assert!(snapshot_only(source, "split"));
        assert!(snapshot_only(source, "one_line"));
        // the item before's attributes aren't its
        assert!(!snapshot_only(source, "after_one"));
        assert!(!snapshot_only(source, "plain"));
        assert!(!snapshot_only(source, "other_way"));
        assert!(!snapshot_only(source, "outright"));
        assert!(!snapshot_only(source, "another_feature"));
        assert!(!snapshot_only(source, "missing"));
        // a prefix of a name is not its name
        assert!(!snapshot_only(source, "spl"));
    }

    #[test]
    fn the_targets_with_no_harness_are_read_from_the_manifest() {
        let manifest = "[package]\nname = \"c\"\n\n[[test]]\nname = \"a\"\nharness = false\n\n\
                        [[test]]\nname = \"b\"\n\n[[test]]\nname = \"d\"\nharness = false\n";
        assert_eq!(harnessless(manifest), ["a", "d"]);
    }

    #[test]
    fn a_test_s_outcome_is_its_own_line() {
        let out = "running 2 tests\ntest a::b ... ok\ntest a::c ... FAILED\n\
                   test a::d ... ignored, needs a snapshot\ntest walls ... FAILED\n";
        assert_eq!(outcome("a::b", out), Outcome::Passed);
        assert_eq!(outcome("a::c", out), Outcome::Failed);
        assert_eq!(outcome("a::d", out), Outcome::Ignored);
        // another case failing is no catch of this one
        assert_eq!(outcome("program_box", out), Outcome::Unreported);
        assert_eq!(outcome("walls", out), Outcome::Failed);
        // a prefix of another test's name is not its name
        assert_eq!(outcome("a::", out), Outcome::Unreported);
        assert_eq!(outcome("a::b", ""), Outcome::Unreported);
    }

    #[test]
    fn a_fault_s_expect_is_the_start_of_a_line() {
        let out = "thread 'x' panicked at a.rs:1:2:\nP1 run: /p in I\nP10 missing run: /q in J\n";
        assert!(shows("P1 ", out));
        assert!(shows("P10 missing", out));
        // within a line is not the start of one
        assert!(!shows("run: /p", out));
        assert!(!shows("P2 ", out));
    }

    #[test]
    fn a_fault_without_an_expect_is_refused() {
        let fault = |expect: &str| {
            format!(
                r#"{{"faults": [{{"name": "a", "promise": null, "what": "w", "test": "t", "file": "f", "old": "o", "new": "n"{expect}}}]}}"#
            )
        };
        assert!(parse_faults(&fault(r#", "expect": "x""#)).is_ok());
        let missing = parse_faults(&fault("")).unwrap_err();
        assert!(
            missing.starts_with("a in ") && missing.contains("no string `expect`"),
            "{missing}"
        );
        let empty = parse_faults(&fault(r#", "expect": """#)).unwrap_err();
        assert!(
            empty.starts_with("a in ") && empty.contains("an empty `expect`"),
            "{empty}"
        );
    }

    #[test]
    fn the_kept_faults_parse() {
        let text = fs::read_to_string(crate::root().join(FAULTS_FILE)).unwrap();
        let faults = parse_faults(&text).unwrap();
        assert!(!faults.is_empty());
        for fault in &faults {
            locate(&crate::root(), &fault.test).unwrap();
        }
    }

    #[test]
    fn faults_are_selected_by_name_promise_or_file() {
        let fault = |name: &str, promise: Option<&str>| Fault {
            name: name.into(),
            promise: promise.map(Into::into),
            test: format!("tests/{name}.rs::t"),
            case: None,
            file: "src/a.rs".into(),
            old: String::new(),
            new: String::new(),
            expect: String::new(),
        };
        let all = vec![
            fault("P3_a", Some("P3")),
            fault("P3_b", Some("P3")),
            fault("census_a", None),
        ];
        let names = |selected: Vec<Fault>| -> Vec<String> {
            selected.into_iter().map(|fault| fault.name).collect()
        };
        assert_eq!(names(select(all.clone(), &[]).unwrap()).len(), 3);
        assert_eq!(
            names(select(all.clone(), &["P3".into()]).unwrap()),
            ["P3_a", "P3_b"]
        );
        assert_eq!(
            names(select(all.clone(), &["census_a".into()]).unwrap()),
            ["census_a"]
        );
        assert_eq!(
            names(select(all.clone(), &["src/a.rs".into()]).unwrap()).len(),
            3
        );
        assert_eq!(
            names(select(all.clone(), &["tests/P3_b.rs".into()]).unwrap()),
            ["P3_b"]
        );
        assert!(select(all, &["P9".into()]).is_err());
    }
}
