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
//! Before any fault, each test named runs on the clean tree and must pass,
//! the positive control: a test that fails, or is ignored or filtered out,
//! proves nothing when it fails with a fault planted.
//! Then each fault is planted, its test target built (a fault that doesn't
//! build is refused, as a compile error isn't a test failing), its test run,
//! and the file restored. A test is caught only by the line naming it
//! `FAILED`, which libtest prints and so does each target with no harness,
//! for each case it runs whole: a run that ends before the test reports is
//! a miss, never a catch, so another case failing or the checkout changing
//! mid-run can't stand in for the fault's. A fault is caught only when a
//! line of the run's output also begins with its `expect`: a test that
//! holds many checks, like the plan's properties, fails for a fault of any
//! of them, so each fault names the line whose failure shows its own.
//!
//! A test that runs from a snapshot build alone, one its attributes ignore
//! without the `snapshot` feature (`cfg_attr(not(feature = "snapshot"),
//! ignore = ...)`, as the census reads them), is built and run with that
//! feature, against the snapshot's directory ([`snapshot::make_snapshot_dir`])
//! made from the tree it runs on: the clean tree for its control, and again
//! with each of its faults planted, so a fault in what the snapshot or the
//! embed is made from, gro's own JS, `src/lib`, or an op, is in the build
//! its test runs. A fault that the plain `fgro` doesn't build with, or that
//! its snapshot or embed can't be made with, is refused as one that doesn't
//! build is. Without the feature it would be ignored, which the control
//! refuses. Making the directory links no `fgro`, so the snapshot `fgro`
//! that `cargo xtask build` linked is never a faulted one; the directory
//! is made from the clean tree again after the last fault, on failure too,
//! and a run that was killed with it made from a fault leaves a record that
//! the next run remakes it by, as the next `cargo xtask build` does anyway.
//!
//! A run plants in the checkout itself, one file at a time, so it shares
//! the checkout with whatever else builds there. Under cargo's target
//! directory it holds a lock for the whole run (`gro_bench::lock`, which the
//! kernel releases on any exit), so a second run refuses while the first
//! lives, while a fault is planted a record of the file with its
//! original and planted bytes, and while the snapshot's directory is made
//! from a fault a record of that. A run after one that
//! was killed restores the file, but only while it still holds the planted
//! bytes, so an edit made since is never undone.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_bench::lock::{DirLock, LockError, LockIoError, try_lock_dir};

use crate::cmd::{Profile, cargo_target_dir};
use crate::error::XtaskError;
use crate::snapshot::{self, SnapshotDir};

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

/// Runs cargo from `root` with `args`, and `env` added to its environment,
/// returning whether it succeeded and its stdout, its stderr kept for a
/// failure's message.
fn cargo(
    root: &Path,
    env: &[(&str, &str)],
    args: &[String],
) -> Result<(bool, String, String), XtaskError> {
    println!("[xtask] cargo {}", args.join(" "));
    let output = Command::new("cargo")
        .args(args)
        .envs(env.iter().copied())
        .current_dir(root)
        .output()
        .map_err(|source| XtaskError::Spawn {
            display: "cargo".to_owned(),
            source,
        })?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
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

/// A run's own state under cargo's target directory: the lock it holds
/// for the whole run, the record of a fault while one is planted, and the
/// record of the snapshot's directory while it's made from one.
struct State {
    dir: PathBuf,
    /// Cargo's target directory, where the snapshot's directory is made.
    target: PathBuf,
}

/// The planted file's path from the root.
const PLANTED: &str = "planted";
/// The planted file's original bytes.
const ORIGINAL: &str = "original";
/// The planted file's bytes with the fault in place.
const FAULTED: &str = "faulted";
/// There while the snapshot's directory is made from a planted fault.
const SNAPSHOT: &str = "snapshot";

impl State {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn read(&self, name: &str) -> Result<Vec<u8>, XtaskError> {
        let path = self.path(name);
        fs::read(&path).map_err(|error| XtaskError::io("read", &path, error))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), XtaskError> {
        let path = self.path(name);
        fs::write(&path, bytes).map_err(|error| XtaskError::io("write", &path, error))
    }

    /// Takes the lock for this run, refusing while another run holds it,
    /// then restores a file a killed run left planted.
    fn lock(&self, root: &Path) -> Result<DirLock, XtaskError> {
        let held = try_lock_dir(&self.dir).map_err(|error| match error {
            LockError::Held { path, holder } => XtaskError::faults_input(format!(
                "another run, process {}, holds {}: wait for it",
                holder.as_deref().unwrap_or("unknown"),
                path.display()
            )),
            LockError::Io(LockIoError { path, source }) => {
                XtaskError::io("take the lock", &path, source)
            }
        })?;
        self.recover(root)?;
        Ok(held)
    }

    /// Restores a file a killed run left planted, if it still holds the
    /// planted bytes, clears the record of one it never planted or already
    /// restored, and refuses otherwise, since someone has edited it since.
    fn recover(&self, root: &Path) -> Result<(), XtaskError> {
        let Ok(file) = fs::read_to_string(self.path(PLANTED)) else {
            return Ok(());
        };
        let path = root.join(&file);
        let now = fs::read(&path).map_err(|error| XtaskError::io("read", &path, error))?;
        if now == self.read(ORIGINAL)? {
            return self.clear();
        }
        if now != self.read(FAULTED)? {
            return Err(XtaskError::faults_input(format!(
                "{file} was left planted by a run that was killed, and has changed since: check \
                 it by hand against {}, then remove {}",
                self.path(ORIGINAL).display(),
                self.path(PLANTED).display()
            )));
        }
        fs::write(&path, self.read(ORIGINAL)?)
            .map_err(|error| XtaskError::io("restore", &path, error))?;
        self.clear()?;
        println!("[xtask] restored {file}, which a run that was killed left planted");
        Ok(())
    }

    /// Makes the snapshot's directory from the checkout as it is, with a
    /// fault planted when `faulted`, recorded before it's made, and the
    /// record removed once a clean one is.
    fn make_snapshot(&self, root: &Path, faulted: bool) -> Result<SnapshotDir, XtaskError> {
        if faulted {
            self.write(SNAPSHOT, b"")?;
        }
        let made = snapshot::make_snapshot_dir(root, &self.target, Profile::Debug, &[])?;
        if !faulted {
            let record = self.path(SNAPSHOT);
            match fs::remove_file(&record) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(XtaskError::io("remove", &record, error));
                }
                _ => {}
            }
        }
        Ok(made)
    }

    /// Whether the snapshot's directory was last made from a fault.
    fn snapshot_faulted(&self) -> bool {
        self.path(SNAPSHOT).exists()
    }

    /// Removes the record of a planted fault.
    fn clear(&self) -> Result<(), XtaskError> {
        let planted = self.path(PLANTED);
        fs::remove_file(&planted).map_err(|error| XtaskError::io("remove", &planted, error))
    }

    /// Plants `fault` in `root`, recording the file first, so it's
    /// restored even if this run is killed.
    fn plant(&self, root: &Path, fault: &Fault) -> Result<Planted<'_>, XtaskError> {
        let path = root.join(&fault.file);
        let original =
            fs::read_to_string(&path).map_err(|error| XtaskError::io("read", &path, error))?;
        if original.matches(&fault.old).count() != 1 {
            return Err(XtaskError::faults_input(format!(
                "{}: its text no longer occurs exactly once in {}, so redo or delete it",
                fault.name, fault.file
            )));
        }
        let faulted = original.replacen(&fault.old, &fault.new, 1);
        self.write(ORIGINAL, original.as_bytes())?;
        self.write(FAULTED, faulted.as_bytes())?;
        self.write(PLANTED, fault.file.as_bytes())?;
        let mut planted = Planted {
            state: self,
            path,
            original,
            restored: false,
        };
        if let Err(error) = fs::write(&planted.path, faulted) {
            planted.restored = true;
            self.clear()?;
            return Err(XtaskError::io("plant a fault in", &planted.path, error));
        }
        Ok(planted)
    }
}

/// A fault in place, restored by [`Planted::restore`], or when dropped on
/// an early return.
struct Planted<'a> {
    state: &'a State,
    path: PathBuf,
    original: String,
    restored: bool,
}

impl Planted<'_> {
    /// Puts the original back and removes the record.
    fn restore(&mut self) -> Result<(), XtaskError> {
        fs::write(&self.path, &self.original)
            .map_err(|error| XtaskError::io("restore", &self.path, error))?;
        self.restored = true;
        self.state.clear()
    }
}

impl Drop for Planted<'_> {
    fn drop(&mut self) {
        if !self.restored
            && let Err(error) = self.restore()
        {
            eprintln!("[xtask] {error}: {} is left planted", self.path.display());
        }
    }
}

/// The faults `names` select, by a fault's name or its promise, all of
/// them when `names` is empty.
fn select(faults: Vec<Fault>, names: &[String]) -> Result<Vec<Fault>, XtaskError> {
    if let Some(unknown) = names.iter().find(|name| {
        !faults
            .iter()
            .any(|fault| &fault.name == *name || fault.promise.as_ref() == Some(*name))
    }) {
        return Err(XtaskError::faults_input(format!(
            "no fault is named {unknown} or breaks a promise of that name"
        )));
    }
    Ok(faults
        .into_iter()
        .filter(|fault| {
            names.is_empty()
                || names
                    .iter()
                    .any(|name| &fault.name == name || fault.promise.as_ref() == Some(name))
        })
        .collect())
}

/// Runs the controls, then plants each selected fault and runs its test,
/// failing unless every control passed and every fault failed its test.
pub fn faults(root: &Path, names: &[String]) -> Result<(), XtaskError> {
    let path = root.join(FAULTS_FILE);
    let text = fs::read_to_string(&path).map_err(|error| XtaskError::io("read", &path, error))?;
    let faults = select(
        parse_faults(&text).map_err(XtaskError::faults_input)?,
        names,
    )?;
    let target = cargo_target_dir(root)?;
    let state = State {
        dir: target.join("xtask_faults"),
        target,
    };
    let _lock = state.lock(root)?;
    let mut runs = Vec::new();
    for fault in &faults {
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
        runs.push(run);
    }
    let survived = control_and_plant(root, &state, &faults, &runs);
    // the snapshot's directory made from the clean tree again, whatever
    // the run did, or a killed run's
    let remade = if state.snapshot_faulted() {
        state.make_snapshot(root, false).map(drop)
    } else {
        Ok(())
    };
    if let (Err(_), Err(error)) = (&survived, &remade) {
        eprintln!("[xtask] {error}: the snapshot's directory is left made from a fault");
    }
    let survived = survived?;
    remade?;
    if survived.is_empty() {
        println!("\n[xtask] every fault failed its test ({})", faults.len());
        Ok(())
    } else {
        Err(XtaskError::Failed(format!(
            "faults their tests didn't catch:\n  {}",
            survived.join("\n  ")
        )))
    }
}

/// Stage two's environment for `run` against `snapshot`, none for a test
/// of a plain build.
fn snapshot_env<'a>(
    run: &TestRun,
    snapshot: Option<&'a SnapshotDir>,
) -> Vec<(&'static str, &'a str)> {
    match snapshot {
        Some(snapshot) if run.snapshot => snapshot.env().to_vec(),
        _ => Vec::new(),
    }
}

/// Runs each test of `runs` on the clean tree, then plants each of
/// `faults` and runs its test, returning the faults not caught.
fn control_and_plant(
    root: &Path,
    state: &State,
    faults: &[Fault],
    runs: &[TestRun],
) -> Result<Vec<String>, XtaskError> {
    // the clean tree's snapshot directory, for the controls of snapshot tests
    let clean = if runs.iter().any(|run| run.snapshot) {
        Some(state.make_snapshot(root, false)?)
    } else {
        None
    };
    let mut controlled: Vec<&TestRun> = Vec::new();
    for (fault, run) in faults.iter().zip(runs) {
        if controlled.contains(&run) {
            continue;
        }
        let env = snapshot_env(run, clean.as_ref());
        let (_, stdout, stderr) = cargo(root, &env, &run.run_args())?;
        match outcome(&run.name, &stdout) {
            Outcome::Passed => controlled.push(run),
            other => {
                return Err(XtaskError::faults_input(format!(
                    "{} is {other:?} on the clean tree, so no fault can show it holds anything:\n{}",
                    fault.test,
                    tail(&format!("{stdout}\n{stderr}"))
                )));
            }
        }
    }

    let mut survived = Vec::new();
    for (fault, run) in faults.iter().zip(runs) {
        println!("\n[xtask] planting {} in {}", fault.name, fault.file);
        let mut planted = state.plant(root, fault)?;
        let faulted = if run.snapshot {
            Some(state.make_snapshot(root, true).map_err(|error| {
                XtaskError::faults_input(format!(
                    "{}: planted, it keeps the plain fgro from building or the snapshot's \
                     directory from being made with it, and a fault that breaks what its \
                     test runs on isn't a test failing: {error}",
                    fault.name
                ))
            })?)
        } else {
            None
        };
        let env = snapshot_env(run, faulted.as_ref());
        let (built, _, stderr) = cargo(root, &env, &run.build_args())?;
        if !built {
            drop(planted);
            return Err(XtaskError::faults_input(format!(
                "{} doesn't build, and a compile error isn't a test failing:\n{}",
                fault.name,
                tail(&stderr)
            )));
        }
        let (_, stdout, stderr) = cargo(root, &env, &run.run_args())?;
        planted.restore()?;
        let caught = outcome(&run.name, &stdout);
        let output = format!("{stdout}\n{stderr}");
        println!("[xtask] {}: {} {caught:?}", fault.name, run.name);
        if caught != Outcome::Failed {
            survived.push(format!(
                "{} ({} {caught:?}, in {})",
                fault.name, run.name, fault.test
            ));
        } else if !shows(&fault.expect, &output) {
            // the test failed, but for another property than the fault's
            survived.push(format!(
                "{} ({} failed, but no line begins `{}`; its failure:\n{})",
                fault.name,
                run.name,
                fault.expect,
                tail(&output)
            ));
        }
    }
    Ok(survived)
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
    fn faults_are_selected_by_name_or_promise() {
        let fault = |name: &str, promise: Option<&str>| Fault {
            name: name.into(),
            promise: promise.map(Into::into),
            test: String::new(),
            case: None,
            file: String::new(),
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
        assert!(select(all, &["P9".into()]).is_err());
    }
}
