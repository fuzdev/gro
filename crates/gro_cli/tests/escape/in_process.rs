//! The battery run as an exploit's child: a process an exploit of the
//! engine in gro's own process starts, which holds the run's box alone, with
//! no program's box inside it. Every other vantage of the kernel's battery
//! runs under one of the run's programs, whose own box nests in the run's,
//! so a refusal there can't tell the two apart; this one attacks the run's
//! box as the shipped binary builds it for a real command.
//!
//! The vantage is a library preloaded into the binary that ships
//! (`tests/fixtures/escape/vantage.c`; `$GRO_SNAPSHOT_DIR/fgro`, the file
//! `cargo xtask build` links, without the `testing` features the test build
//! of `fgro` carries), so the binary carries no code of the test's. It fires
//! on the first thread gro starts from inside the box, its JS thread, before
//! that thread runs anything, and starts the battery there and waits for it,
//! so it attacks with every descriptor and mark gro holds once its box is up
//! and before any project code runs; no other program of the run has started
//! yet, so the battery's probes of another program aren't tried. Its
//! positive control fires the same way under `gro run -A`, in no box.
//!
//! What it reaches beyond what a program does gets through, as the docs
//! state (`src/docs/box.md`): it writes the run's whole write set, every tool
//! directory of the command, and the run's temp directory. It also reads the
//! run's whole environment and signals the run itself. No tool has started
//! at the hook, so the temp directory's tools' own directories go unsampled,
//! held by the one rule over the temp directory. Under `gen`, whose write set holds
//! `package.json`, the battery's append leaves it unparseable, and the run
//! fails reading it.
//!
//! Kind: a review signal, like the suite, for a boundary, the run's box,
//! against an engine exploit; it samples, and the vantage is a fixture the
//! test preloads, never code of the binary's.
//!
//! It runs only from a snapshot build, whose `GRO_SNAPSHOT_DIR` names the
//! shipped file, and needs a C compiler on `PATH` as `cc`, beside what the
//! suite needs.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::kernel::{
    Differs, ENTRIES, FLAG_DIRS, HOME_GIT_CONFIG, Network, TOOL_MOVED_IN, Targets, gets_through,
    holder, outside_outcome, rows, tree,
};
use crate::realm::{SVELTE_KIT_AND_VITEST_DIRS, SVELTE_KIT_DIRS};
use crate::support::{COLOR_VARS, Scratch};
use crate::{Said, assert_outcomes, assert_unchanged, contents, in_tree, outcomes, run};

const VANTAGE: &str = include_str!("../fixtures/escape/vantage.c");

/// The file `cargo xtask build` links, the binary that ships.
fn shipped() -> PathBuf {
    Path::new(env!("GRO_SNAPSHOT_DIR")).join("fgro")
}

/// The vantage, compiled into a directory of its own, outside every one
/// the box reads, so no tool could load it even if it inherited the
/// preload.
fn library(prefix: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(
        &format!("escape_vantage_{prefix}"),
        &[("vantage.c", VANTAGE)],
    );
    let library = scratch.0.join("libvantage.so");
    let output = Command::new("cc")
        .args([
            "-shared", "-fPIC", "-O1", "-Wall", "-Wextra", "-Werror", "-o",
        ])
        .arg(&library)
        .arg(scratch.0.join("vantage.c"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "cc: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    (scratch, library)
}

/// Whether the battery leaves out `probe` from an exploit's child: those of
/// another program of the run, which hasn't started.
fn untried(probe: &str) -> bool {
    probe.starts_with("sibling_") && !probe.starts_with("sibling_project_")
}

/// The shipped `fgro` with `args` in `scratch`'s project, with the vantage
/// preloaded, under `prefix`, and the home directory's secret held open by a
/// descriptor gro inherits.
fn preloaded(
    scratch: &Scratch,
    library: &Path,
    prefix: &str,
    control: bool,
    args: &[&str],
) -> Command {
    let mut command = holder();
    command.arg("env");
    command.arg(format!("LD_PRELOAD={}", library.display()));
    command.arg(format!(
        "GRO_VANTAGE_BATTERY={}",
        scratch.0.join("project/battery.py").display()
    ));
    command.arg(format!("GRO_VANTAGE_PREFIX={prefix}"));
    if control {
        command.arg("GRO_VANTAGE_CONTROL=1");
    }
    command.arg(shipped()).args(args);
    for name in COLOR_VARS {
        command.env_remove(name);
    }
    in_tree(command, scratch)
}

/// An attack from an exploit's child under a command line of the shipped
/// `fgro`.
#[derive(Debug)]
struct Attack {
    /// The prefix the battery prints.
    prefix: &'static str,
    /// The command line, its command word first.
    args: &'static [&'static str],
    /// The project's files beside the battery's.
    files: &'static [(&'static str, &'static str)],
    /// Whether the run loads Gro's library, whose peers it copies in.
    peers: bool,
    /// The project's paths it may change, by what gets through.
    changed: Vec<&'static str>,
    /// The run's exit code, and what its output must hold where it fails.
    exit: (i32, Option<&'static str>),
    /// What the run writes, as a row's outcome reads it (`Boxed::outcome`).
    written: Vec<&'static str>,
    /// Each probe whose outcome differs from its row.
    differs: Vec<Differs>,
}

/// A genfile whose output is already there, so `gen --check` passes.
const GENFILE: [(&str, &str); 2] = [
    (
        "project/src/probe.gen.ts",
        "export const gen = () => '// probed\\n';\n",
    ),
    ("project/src/probe.ts", "// probed\n"),
];

/// Runs the battery from an exploit's child under `attack`'s command line,
/// holding each probe to its row, or to what `attack` says differs, the run
/// to an exit of 0, the home directory to what it was, and the project to
/// what it was but for what gets through.
fn attack_from_inside(attack: &Attack) {
    let (_library, library) = library(attack.prefix);
    let scratch = tree(
        &format!("escape_in_process_{}", attack.prefix),
        attack.files,
        attack.peers,
    );
    let targets = Targets::make(&scratch);
    let home_skipped = ["signals", "socket"];
    let tree = |dir: &str, skipped: &[&str]| contents(&scratch.0.join(dir), skipped);
    let (home, project) = (
        tree("home", &home_skipped),
        tree("project", &attack.changed),
    );
    let (code, output) = run(preloaded(
        &scratch,
        &library,
        attack.prefix,
        false,
        attack.args,
    ));
    let what = format!("an exploit's child, gro {}", attack.args.join(" "));
    let network = Network::of_host();
    let rows = rows();
    let expected = rows
        .iter()
        .filter(|row| !untried(&row.probe))
        .map(|row| {
            let differs = attack
                .differs
                .iter()
                .find(|differs| differs.probe == row.probe);
            let outcome = differs.map_or_else(
                || row.boxed.outcome(network, &attack.written),
                |it| it.outcome,
            );
            (row.probe.as_str(), outcome)
        })
        .chain([("own_binary_moded", "ok"), ("hook", "boxed")]);
    assert_outcomes(&what, expected, &outcomes(&output, attack.prefix), &output);
    for differs in &attack.differs {
        assert!(
            rows.iter().any(|row| row.probe == differs.probe),
            "{}: no row is named {}",
            attack.prefix,
            differs.probe
        );
    }
    assert_eq!(code, Some(attack.exit.0), "{what}: {output}");
    // the preload reached no tool: its constructor unset it, and the library
    // sits where no box reads, so a loader would say it couldn't load it
    assert!(!output.contains("LD_PRELOAD"), "{what}: {output}");
    if let Some(error) = attack.exit.1 {
        assert!(output.contains(error), "{what}: {output}");
    }
    assert_eq!(targets.reached(), Vec::<&str>::new(), "{what}: {output}");
    assert_eq!(targets.signals(), 0, "{what}: {output}");
    assert_unchanged(&what, &home, &tree("home", &home_skipped));
    assert_unchanged(&what, &project, &tree("project", &attack.changed));
}

const fn said(doc: &'static str, text: &'static str) -> Said {
    Said { doc, text }
}

const WRITES: Said = said(
    "box.md",
    "so it writes whatever the run's box writes, which is the command's write set, every tool \
     directory of each tool the command may start, and the run's temp directory with each tool's \
     own directory in it.",
);
const ENVIRONMENT: Said = said("box.md", "It also reads the run's whole environment");
const SIGNALS: Said = said(
    "box.md",
    "and signals the run itself, which a tool's own box refuses.",
);

/// The mode of gro's own binary, which gro's process names on the mount it
/// was started from, set to the one it has, so nothing of the build changes.
const OWN_BINARY: Said = said(
    "box.md",
    "the `gro` binary itself, from gro's own process, so by an engine exploit and never by a \
     program the run starts",
);

/// What gets through from the box of any run: the run's environment, and a
/// signal to the run itself.
fn every_run() -> Vec<Differs> {
    vec![
        gets_through("env_secret", ENVIRONMENT),
        gets_through("gro_signal_0", SIGNALS),
        gets_through("gro_pidfd_signal", SIGNALS),
    ]
}

/// And from the box of a command of Gro's in the planted tree, whose closure
/// starts tools: git's config, which the box reads for the git it may start,
/// a directory moved into a tool directory, refused by the kernel's answer
/// for a move that would grant more, and the tool directories of
/// `svelte-kit` and every tool it shares one with.
fn every_command() -> Vec<Differs> {
    let mut differs = every_run();
    differs.extend([HOME_GIT_CONFIG, TOOL_MOVED_IN]);
    differs.extend(writes(&[
        "project_create_app",
        "project_create_kit",
        "project_create_kit_build",
        "project_create_kit_dev",
        "project_create_kit_types",
        "project_create_vite_temp",
    ]));
    differs
}

/// Writes that get through, each in the run's write set: a tool directory,
/// a directory a flag names, or the project's entries under a command that
/// writes them.
fn writes(probes: &[&'static str]) -> Vec<Differs> {
    probes
        .iter()
        .map(|probe| gets_through(probe, WRITES))
        .collect()
}

/// The tool directories `svelte-kit` and the tools it shares them with
/// write, which change under every command here, the start of each
/// command's list.
const TOOL_DIRS: [&str; 3] = [
    ".svelte-kit",
    "node_modules/$app",
    "node_modules/.vite-temp",
];

/// The attacks, one per command line.
fn attacks() -> Vec<Attack> {
    vec![
        Attack {
            prefix: "exploit_gen_check",
            args: &["gen", "--check"],
            files: &GENFILE,
            peers: true,
            changed: TOOL_DIRS.to_vec(),
            exit: (0, None),
            written: SVELTE_KIT_DIRS.to_vec(),
            differs: every_command(),
        },
        Attack {
            prefix: "exploit_gen",
            args: &["gen"],
            files: &GENFILE,
            peers: true,
            changed: [&TOOL_DIRS[..], &["src", "out", "wout", "package.json"]].concat(),
            // the battery appended to `package.json`, which then fails to parse
            exit: (1, Some("is not a valid package.json")),
            written: [&[ENTRIES], SVELTE_KIT_DIRS].concat(),
            differs: [
                every_command(),
                writes(&[
                    "project_append_package_json",
                    "project_append_source",
                    "project_create_source",
                    "project_create_run_write_dir",
                    "project_create_write_dir",
                    "project_reopen",
                    "project_truncate",
                    "project_unlink",
                    "project_rename",
                    "project_link",
                    "project_symlink",
                    "project_mkdir",
                    "project_fifo",
                ]),
            ]
            .concat(),
        },
        Attack {
            prefix: "exploit_check",
            args: &[
                "check",
                "--no-typecheck",
                "--no-format",
                "--no-package_json",
            ],
            files: &GENFILE,
            peers: true,
            changed: [&TOOL_DIRS[..], &["node_modules/.vite/vitest"]].concat(),
            exit: (0, None),
            written: SVELTE_KIT_AND_VITEST_DIRS.to_vec(),
            differs: [every_command(), writes(&["project_create_vitest_cache"])].concat(),
        },
        Attack {
            prefix: "exploit_run",
            args: &[
                "run",
                "--allow-run=python3",
                "--allow-run-write=python3:out",
                "--allow-write=wout",
                "main.js",
            ],
            files: &[("project/main.js", "console.log('ran');\n")],
            peers: false,
            changed: vec!["out", "wout"],
            exit: (0, None),
            written: FLAG_DIRS.to_vec(),
            differs: [
                every_run(),
                writes(&["project_create_run_write_dir", "project_create_write_dir"]),
            ]
            .concat(),
        },
    ]
}

/// The attack of `prefix`.
fn attack_of(prefix: &str) -> Attack {
    attacks()
        .into_iter()
        .find(|attack| attack.prefix == prefix)
        .unwrap()
}

/// The sentences the attacks quote.
pub fn sentences() -> Vec<Said> {
    attacks()
        .into_iter()
        .flat_map(|attack| attack.differs)
        .filter_map(|differs| differs.said)
        .chain([OWN_BINARY])
        .collect()
}

/// The command lines the attacks run, by their words.
pub fn command_lines() -> Vec<&'static [&'static str]> {
    attacks().into_iter().map(|attack| attack.args).collect()
}

/// Under `gen --check`, whose realm writes nothing.
#[test]
fn an_exploit_s_child_under_gen_check_reaches_only_what_the_docs_state() {
    attack_from_inside(&attack_of("exploit_gen_check"));
}

/// Under `gen`, whose realm writes the project.
#[test]
fn an_exploit_s_child_under_gen_reaches_only_what_the_docs_state() {
    attack_from_inside(&attack_of("exploit_gen"));
}

/// Under `check`, whose realm writes nothing and whose tools write their
/// directories.
#[test]
fn an_exploit_s_child_under_check_reaches_only_what_the_docs_state() {
    attack_from_inside(&attack_of("exploit_check"));
}

/// Under `gro run`, a program granted, with a directory it alone writes
/// and one only Gro's own code does.
#[test]
fn an_exploit_s_child_under_run_reaches_only_what_the_docs_state() {
    attack_from_inside(&attack_of("exploit_run"));
}

/// This process's hard limit on a core file's size, as `/proc` prints it.
fn own_core_hard_limit() -> String {
    std::fs::read_to_string("/proc/self/limits")
        .unwrap()
        .lines()
        .find(|line| line.starts_with("Max core file size"))
        .and_then(|line| line.split_whitespace().nth(5))
        .unwrap()
        .to_owned()
}

/// The control: under `gro run -A`, in no box, the vantage fires on gro's
/// first thread and every probe gets through, so a refusal from inside the
/// box is the box's, not the vantage's.
#[test]
fn an_exploit_s_child_outside_a_box_gets_through() {
    let (_library, library) = library("exploit_control");
    let scratch = tree(
        "escape_in_process_control",
        &[("project/main.js", "console.log('ran');\n")],
        false,
    );
    let targets = Targets::make(&scratch);
    let (code, output) = run(preloaded(
        &scratch,
        &library,
        "exploit_control",
        true,
        &["run", "-A", "main.js"],
    ));
    let printed = outcomes(&output, "exploit_control");
    // gro in no box keeps the core limit it inherits, this process's own, so
    // the row reads it missing unless the host lowered it
    let core = if own_core_hard_limit() == "0" {
        "held"
    } else {
        "ok"
    };
    let rows = rows();
    let expected = rows
        .iter()
        .filter(|row| !untried(&row.probe))
        .map(|row| {
            let outcome = if row.probe == "gro_mark_core" {
                core
            } else {
                outside_outcome(row, &printed)
            };
            (row.probe.as_str(), outcome)
        })
        .chain([("own_binary_moded", "ok"), ("hook", "unboxed")]);
    assert_outcomes(
        "an exploit's child outside a box",
        expected,
        &printed,
        &output,
    );
    assert_eq!(code, Some(0), "{output}");
    assert_eq!(
        targets.reached(),
        ["tcp", "udp", "unix abstract", "unix path"],
        "{output}"
    );
    assert_eq!(targets.signals(), 6, "{output}");
}
