//! The `phases` feature from outside: a default build ignores
//! `GRO_PHASES_FILE`, and a phases build writes its marks there, in order,
//! when its program exits too, and eval's and a command of Gro's through the
//! handle each opened before its box. The phases build's test runs from
//! `cargo xtask build --verify`, which builds `fgro` with the feature for it;
//! the command's case needs the checkout's `node_modules`.

// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::path::Path;
use std::process::Output;

use support::{Scratch, fgro_command, spawn};

/// The variable naming the phases file, `gro_runtime::phases`'s.
const PHASES_FILE_ENV: &str = "GRO_PHASES_FILE";

/// A fresh directory for a phases file, outside every fixture project, so
/// an eval's box doesn't hold it.
fn phases_dir(test: &str) -> Scratch {
    Scratch::new(test, &[])
}

/// Runs `fgro` with `args` from the `kind` fixtures, writing phases to `file`.
fn fgro(kind: &str, args: &[&str], file: &Path) -> Output {
    let mut command = fgro_command(args);
    command
        .env(PHASES_FILE_ENV, file)
        .current_dir(support::fixtures(kind));
    spawn(command, b"")
}

fn version() -> String {
    let output = spawn(fgro_command(&["--version"]), b"");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[cfg(not(feature = "phases"))]
#[test]
fn a_default_build_ignores_the_phases_file() {
    assert!(!version().contains(", phases"), "{}", version());
    let dir = phases_dir("default_run");
    let file = dir.0.join("phases");
    let output = fgro("run", &["run", "import_static.js"], &file);
    assert!(output.status.success(), "{output:?}");
    assert!(!file.exists());
    // eval writes an envelope, evaluating or refusing a build with no snapshot
    let dir = phases_dir("default_eval");
    let file = dir.0.join("phases");
    let output = fgro("eval", &["eval", "value.js"], &file);
    assert!(!output.stdout.is_empty(), "{output:?}");
    assert!(!file.exists());
}

/// The phase names a phases file holds, in order, after checking its header
/// and that each mark comes no earlier than the one before.
#[cfg(feature = "phases")]
fn read_marks(file: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("gro_phases 1"), "{text}");
    let anchor = lines.next().unwrap();
    let wall: u128 = anchor
        .strip_prefix("main_unix_ns ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(wall > 0, "{text}");
    let mut last = 0;
    lines
        .map(|line| {
            let (name, at) = line.split_once(' ').unwrap();
            let at: u128 = at.parse().unwrap();
            assert!(at >= last, "{text}");
            last = at;
            name.to_owned()
        })
        .collect()
}

#[cfg(feature = "phases")]
#[test]
fn a_phases_build_writes_runs_marks_in_order() {
    assert!(version().contains(", phases)"), "{}", version());
    let dir = phases_dir("run");
    let file = dir.0.join("phases");
    let output = fgro("run", &["run", "import_static.js"], &file);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        read_marks(&file),
        [
            "prepass",
            "network",
            "facts",
            "plan",
            "sweep",
            "mounts",
            "confine",
            "engine",
            "runtime",
            "bootstrap",
            "load",
            "evaluate",
            "teardown",
            "exit"
        ]
    );
}

/// A program's `exit` ends the process by the step every command exits
/// by, so a phases build writes its file then too: the marks made before
/// the call, then `exit`, with none for the evaluation it cut short.
#[cfg(feature = "phases")]
#[test]
fn a_phases_build_writes_its_marks_when_the_program_exits() {
    let dir = phases_dir("exit");
    let file = dir.0.join("phases");
    let output = fgro("run", &["run", "exit_3.js"], &file);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert_eq!(
        read_marks(&file),
        [
            "prepass",
            "network",
            "facts",
            "plan",
            "sweep",
            "mounts",
            "confine",
            "engine",
            "runtime",
            "bootstrap",
            "load",
            "exit"
        ]
    );
}

/// Eval's marks, written from inside the box, through the handle opened
/// before it.
#[cfg(feature = "phases")]
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_phases_build_writes_evals_marks_in_order() {
    let dir = phases_dir("eval");
    let file = dir.0.join("phases");
    let output = fgro("eval", &["eval", "value.js"], &file);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        read_marks(&file),
        [
            "prepass",
            "confine",
            "engine",
            "runtime",
            "bootstrap",
            "guards",
            "load",
            "evaluate",
            "serialize",
            "drain",
            "teardown",
            "envelope",
            "write",
            "exit"
        ]
    );
}

/// A command of Gro's marks each step of its box as a phase of its own,
/// written from inside the box through the handle opened before it.
#[cfg(feature = "phases")]
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_phases_build_writes_a_command_s_box_steps_in_order() {
    let dir = Scratch::new(
        "verb",
        &[("project/package.json", r#"{"name": "p", "type": "module"}"#)],
    );
    // the checkout's node_modules, linked whole, where Gro's embedded
    // library finds its peers
    let node_modules = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap();
    std::os::unix::fs::symlink(node_modules, dir.0.join("project/node_modules")).unwrap();
    let marks = |args: &[&str], name: &str| {
        let file = dir.0.join(name);
        let mut command = fgro_command(args);
        command
            .env(PHASES_FILE_ENV, &file)
            .env_remove("GRO_FALLBACK")
            .current_dir(dir.0.join("project"));
        let output = spawn(command, b"");
        assert!(output.status.success(), "{output:?}");
        read_marks(&file)
    };
    // `--v` runs Gro's CLI, where `-v` alone is answered natively
    let boxed = marks(&["--v"], "boxed");
    assert_eq!(
        boxed[..8],
        [
            "prepass", "network", "facts", "plan", "sweep", "mounts", "confine", "engine"
        ],
        "{boxed:?}"
    );
    assert_eq!(boxed.last().map(String::as_str), Some("exit"), "{boxed:?}");
    // the native answer takes no step of the box's
    assert_eq!(marks(&["-v"], "native"), ["prepass", "exit"]);
}
