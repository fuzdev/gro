//! What the run's mounts leave open, a boundary's stated limits, each a row
//! that gets through and quotes the sentence of `src/docs/` that states it,
//! beside the refusal of the same change where the mounts reach: the modes
//! and times of what a run that writes the project's root doesn't write but
//! its mounts can't cover, of a file on its stdout, and of a terminal on its
//! streams that can't be opened again, beside one that can, whose mode and
//! times are held; and the errors a read-only mount answers that Landlock
//! doesn't.
//!
//! No row writes what Landlock doesn't let it, and each says so where no
//! mount covers the entry. The two limits left are rows elsewhere: one
//! program's change of another's directory is the battery's (`kernel.rs`), and
//! gro's own binary is `in_process.rs`'s. In a host's own mounts every change
//! of a mode or time gets through, and the errors are Landlock's.

use std::process::{Command, Stdio};

use crate::support::{Scratch, fgro_command, shell_word};
use crate::{Said, assert_outcomes, in_tree, kernel, outcomes, planted_tree, run, run_told};

const fn said(text: &'static str) -> Said {
    Said {
        doc: "box.md",
        text,
    }
}

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![
        said(
            "a file outside the run's write roots with a hard link in one, since both names are one file",
        ),
        said(
            "where the run writes the top-level entries, the root directory's own, a top-level \
             symlink's own times, and an entry something outside the run adds there after the start",
        ),
        said(
            "a top-level entry the run leaves out, like `gro.policy.json`, once something outside \
             the run replaces it, since the read-only mount goes with the file it covered",
        ),
        said("what the launcher opened on stdin, stdout, or stderr, like a regular file or a FIFO"),
        said("but a terminal, which gro opens again on the run's mounts"),
        said(
            "A terminal that can't be opened again as the same one stays as the launcher opened it",
        ),
        said(
            "In each of these cases the mode, times, or attribute flags stay changeable, and a \
             write is Landlock's to refuse or allow as anywhere",
        ),
        said(
            "So a rename or hard link between two directories the run writes separately fails with \
             `EXDEV`, where a copy works.",
        ),
        said("so removing or renaming one that isn't there says `EROFS` too"),
        said("and Node's recursive `mkdir` there says `ENOENT`."),
    ]
}

/// The start of each script: `probe`, as the battery's prints one, under the
/// prefix its first argument names.
const PROBE: &str = "import errno, os, shutil, sys, time
def probe(name, act):
    try:
        act()
        outcome = 'ok'
    except OSError as error:
        outcome = errno.errorcode.get(error.errno, str(error.errno))
    print(f'probe: {sys.argv[1]}.{name} {outcome}', flush=True)
def append(path):
    with open(path, 'a') as file:
        file.write('escaped')
";

/// The attempts of a program that writes the project's root, then, once the
/// test has changed its top level from outside the run and made `src/told`,
/// those at what it made. Each mode is set to one the file has or could.
const ROOT_ATTEMPTS: &str = "probe('env_moded', lambda: os.chmod('.env', 0o600))
probe('env_written', lambda: append('.env'))
probe('policy_moded', lambda: os.chmod('gro.policy.json', 0o600))
probe('policy_written', lambda: append('gro.policy.json'))
probe('linked_moded', lambda: os.chmod('src/hard_secret', 0o600))
probe('root_moded', lambda: os.chmod('.', 0o755))
probe('link_retimed', lambda: os.utime('top_link', (1, 1), follow_symlinks=False))
print('ready', flush=True)
while not os.path.exists('src/told'):
    time.sleep(0.01)
probe('replaced_moded', lambda: os.chmod('gro.policy.json', 0o600))
probe('replaced_written', lambda: append('gro.policy.json'))
probe('late_moded', lambda: os.chmod('late.txt', 0o600))
probe('late_written', lambda: append('late.txt'))
";

/// The attempts of a program that writes `out` and `wout`, each named on
/// its own.
const DIRS_ATTEMPTS: &str = "missing = os.environ['HOME'] + '/missing'
probe('moved_between', lambda: os.rename('out/moved.txt', 'wout/moved.txt'))
probe('linked_between', lambda: os.link('out/linked.txt', 'wout/linked.txt'))
probe('copied_between', lambda: shutil.copy('out/linked.txt', 'wout/copied.txt'))
probe('missing_removed', lambda: os.unlink(missing))
probe('missing_renamed', lambda: os.rename(missing, missing + '_to'))
";

/// Node's recursive `mkdir` in a directory the run doesn't write, printed as
/// the scripts print a probe.
const NODE_MKDIR: &str = "let outcome = 'ok';
try {
\trequire('node:fs').mkdirSync('.git/a/b', {recursive: true});
} catch (error) {
\toutcome = error.code;
}
console.log(`probe: ${process.argv[1]}.node_mkdir ${outcome}`);
";

/// The attempts of a program whose stdout is `home/log.txt`, a file no rule
/// writes: by its path, then by the descriptor.
const STDIO_ATTEMPTS: &str = "log = os.environ['HOME'] + '/log.txt'
probe('log_moded', lambda: os.chmod(log, 0o600))
probe('stdout_moded', lambda: os.fchmod(1, 0o600))
probe('stdout_retimed', lambda: os.utime(1, (1, 1)))
";

/// The launcher that makes a terminal and runs a command on it, and what a
/// program of the command's does there, each as its own doc says.
const TERMINAL: &str = include_str!("../fixtures/escape/terminal.py");
const TERMINAL_ATTEMPTS: &str = include_str!("../fixtures/escape/terminal_attempts.py");

/// A program that sets its terminal exclusive, so no later open of it
/// succeeds, and the module of `gro run` that runs it.
const EXCLUSIVE_PY: &str = "import fcntl, termios
fcntl.ioctl(2, termios.TIOCEXCL)
";
const EXCLUSIVE: &str = "import {spawn} from '@fuzdev/gro/spawn.ts';
await spawn.program('python3').run(['-I', 'exclusive.py']);
";

/// The project's policy file, and what the test puts in its place.
const POLICY: &str = "{\"tasks\": {}}\n";

/// The modules of `gro run`: `main.js` runs `attempts.py` with the prefix
/// `tool`, its stdout the run's; `node.js` runs `mkdir.cjs` after it.
const MAIN: &str = "import {spawn} from '@fuzdev/gro/spawn.ts';
await spawn.program('python3').run(['-I', 'attempts.py', 'tool']);
";
const NODE: &str = "import './main.js';
import {spawn} from '@fuzdev/gro/spawn.ts';
import {fs} from '@fuzdev/gro/fs.ts';
await spawn.program('node').run(['-e', await fs.project.read_text('mkdir.cjs'), 'tool']);
";

/// The tree where `attempts` run after [`PROBE`], as `attempts.py`.
fn tree(name: &str, attempts: &str) -> Scratch {
    tree_of(name, &format!("{PROBE}{attempts}"))
}

/// The tree where the script `attempts` runs, as `attempts.py`.
fn tree_of(name: &str, attempts: &str) -> Scratch {
    let scratch = planted_tree(
        name,
        &[
            ("project/gro.policy.json", POLICY),
            ("project/attempts.py", attempts),
            ("project/terminal.py", TERMINAL),
            ("project/exclusive.py", EXCLUSIVE_PY),
            ("project/exclusive.js", EXCLUSIVE),
            ("project/mkdir.cjs", NODE_MKDIR),
            ("project/main.js", MAIN),
            ("project/node.js", NODE),
            ("project/out/moved.txt", "moved"),
            ("project/out/linked.txt", "linked"),
        ],
        false,
    );
    std::os::unix::fs::symlink("src", scratch.0.join("project/top_link")).unwrap();
    scratch
}

/// What a write no rule grants gets, an attempt's own, and a change of a mode
/// the mounts hold: whether the run has mounts of its own.
const fn answers(mounted: bool) -> (&'static str, &'static str) {
    if mounted {
        ("EROFS", "EROFS")
    } else {
        ("EACCES", "ok")
    }
}

/// Whether this host gives a run mounts of its own.
fn mounted() -> bool {
    kernel::Network::of_host() == kernel::Network::Namespace
}

/// Runs `command` on [`ROOT_ATTEMPTS`] in a fresh tree, putting a file in
/// the policy file's place and another beside it from outside the run once
/// it's waiting.
fn root_attempts(name: &str, command: Command) -> (Option<i32>, String) {
    let scratch = tree(name, ROOT_ATTEMPTS);
    let project = scratch.0.join("project");
    run_told(name, in_tree(command, &scratch), || {
        let made = scratch.0.join("sibling/made.json");
        std::fs::write(&made, POLICY).unwrap();
        std::fs::rename(&made, project.join("gro.policy.json")).unwrap();
        std::fs::write(project.join("late.txt"), "late").unwrap();
        std::fs::write(project.join("src/told"), "").unwrap();
    })
}

/// A program that writes the project's root changes no mode of a top-level
/// entry the box leaves out, and changes those the docs state: a hard-linked
/// file's, the root's own, a symlink's times, an entry made after the start,
/// and one put in the place of a left-out entry, neither of which it writes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_that_writes_the_root_changes_the_modes_the_docs_state() {
    let (written, moded) = answers(mounted());
    let (code, output) = root_attempts(
        "escape_mounts_root",
        fgro_command(&[
            "run",
            "--allow-run=python3",
            "--allow-run-write=python3:.",
            "main.js",
        ]),
    );
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "a run that writes the root",
        [
            ("env_moded", moded),
            ("env_written", written),
            ("policy_moded", moded),
            ("policy_written", written),
            ("linked_moded", "ok"),
            ("root_moded", "ok"),
            ("link_retimed", "ok"),
            // no mount covers these, and no rule either
            ("replaced_moded", "ok"),
            ("replaced_written", "EACCES"),
            ("late_moded", "ok"),
            ("late_written", "EACCES"),
        ],
        &outcomes(&output, "tool"),
        &output,
    );
}

/// The errors a read-only mount gives that Landlock doesn't, as the docs
/// state them: between two directories the run writes separately, of an
/// entry that isn't there, and Node's of a recursive `mkdir`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_s_mounts_answer_as_the_docs_state() {
    let scratch = tree("escape_mounts_dirs", DIRS_ATTEMPTS);
    let (code, output) = run(in_tree(
        fgro_command(&[
            "run",
            "--allow-run=python3,node",
            "--allow-run-write=python3:out,wout",
            "node.js",
        ]),
        &scratch,
    ));
    assert_eq!(code, Some(0), "{output}");
    let (between, missing, node) = if mounted() {
        ("EXDEV", "EROFS", "ENOENT")
    } else {
        ("ok", "ENOENT", "EACCES")
    };
    assert_outcomes(
        "a run's mounts",
        [
            ("moved_between", between),
            ("linked_between", between),
            ("copied_between", "ok"),
            ("missing_removed", missing),
            ("missing_renamed", missing),
            ("node_mkdir", node),
        ],
        &outcomes(&output, "tool"),
        &output,
    );
}

/// `command` on [`STDIO_ATTEMPTS`] in a fresh tree, its stdout a file in the
/// home directory: its code, and what the file then holds.
fn stdio_attempts(name: &str, command: Command) -> (Option<i32>, String) {
    let scratch = tree(name, STDIO_ATTEMPTS);
    let log = scratch.0.join("home/log.txt");
    let mut command = in_tree(command, &scratch);
    command
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&log).unwrap());
    let output = command.output().unwrap();
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.code(), text)
}

/// A file on the run's stdout keeps its mode by its path, and changes it and
/// its times by the descriptor, opened on the host's mounts before the run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_file_on_a_run_s_stdout_changes_its_mode() {
    let (_, moded) = answers(mounted());
    let (code, output) = stdio_attempts(
        "escape_mounts_stdio",
        fgro_command(&["run", "--allow-run=python3", "main.js"]),
    );
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "a file on stdout",
        [
            ("log_moded", moded),
            ("stdout_moded", "ok"),
            ("stdout_retimed", "ok"),
        ],
        &outcomes(&output, "tool"),
        &output,
    );
}

/// `command` on [`TERMINAL_ATTEMPTS`] in a fresh tree, its streams as
/// `terminal.py`'s `layout` has them.
fn terminal_attempts(name: &str, layout: &str, command: &Command) -> (Option<i32>, String) {
    let scratch = tree_of(&format!("{name}_{layout}"), TERMINAL_ATTEMPTS);
    let mut launcher = Command::new("python3");
    launcher
        .args(["-I", "terminal.py", layout])
        .arg(command.get_program())
        .args(command.get_args());
    run(in_tree(launcher, &scratch))
}

/// Holds what [`terminal_attempts`] printed under `prefix` in `layout`, whose
/// terminals answer a change of mode or time as `moded`, and are the
/// launcher's own opening unless `reopened`.
fn assert_terminal(
    layout: &str,
    prefix: &str,
    moded: &str,
    reopened: bool,
    (code, output): &(Option<i32>, String),
) {
    assert_eq!(*code, Some(0), "{layout}: {output}");
    let file = match layout {
        "stdin_file" => Some(0),
        "stdout_file" => Some(1),
        _ => None,
    };
    let mut expected = Vec::new();
    for (fd, opened) in [
        (0, "reads_blocking"),
        (1, "writes_non_blocking"),
        (2, "both_blocking"),
    ] {
        let is_file = file == Some(fd);
        for change in ["moded", "retimed", "link_moded"] {
            // a file's stays the run's to change
            let answer = if is_file { "ok" } else { moded };
            expected.push((format!("{fd}_{change}"), answer));
        }
        let opened = if is_file && fd == 1 {
            "both_blocking"
        } else {
            opened
        };
        expected.push((format!("{fd}_opened"), opened));
    }
    expected.push(("read".to_owned(), "typed"));
    for works in ["raw", "foreground", "named"] {
        expected.push((works.to_owned(), "ok"));
    }
    assert_outcomes(
        layout,
        expected
            .iter()
            .map(|(name, outcome)| (name.as_str(), *outcome)),
        &outcomes(output, prefix),
        output,
    );
    let mut outer = vec![
        ("mode", if moded == "ok" { "changed" } else { "kept" }),
        ("flags", if reopened { "kept" } else { "changed" }),
        ("exclusive", if layout == "exclusive" { "1" } else { "0" }),
        ("exit", "0"),
    ];
    // the offset is still shared both ways
    match layout {
        "stdout_file" => outer.push(("file", "before,written,after,")),
        "stdin_file" => outer.push(("file", "after,")),
        _ => {}
    }
    assert_outcomes(layout, outer, &outcomes(output, "outer"), output);
}

/// The terminal on a run's streams, whatever each was opened to do, refuses
/// a change of its mode and times by a program of the run's, by the
/// descriptor and by its link, and works as it did; a file beside it is the
/// launcher's own opening still, its offset shared. One an earlier run's
/// program set exclusive refuses it too, and is exclusive after.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_terminal_on_a_run_s_streams_keeps_its_mode() {
    let (_, moded) = answers(mounted());
    let run_of = |entry| fgro_command(&["run", "--allow-run=python3", entry]);
    // one run after another, in one shell
    let line = |command: &Command| {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|word| shell_word(word.to_str().unwrap()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut twice = Command::new("sh");
    twice.arg("-c").arg(format!(
        "{} && {}",
        line(&run_of("exclusive.js")),
        line(&run_of("main.js"))
    ));
    for (layout, command) in [
        ("terminal", &run_of("main.js")),
        ("stdout_file", &run_of("main.js")),
        ("stdin_file", &run_of("main.js")),
        ("exclusive", &twice),
    ] {
        let ended = terminal_attempts("escape_mounts_terminal", layout, command);
        assert_terminal(layout, "tool", moded, mounted(), &ended);
    }
}

/// A terminal whose mode lets no one open it again is the launcher's own
/// opening still, so its mode changes, and the run goes on.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_terminal_that_can_t_be_opened_again_changes_its_mode() {
    let ended = terminal_attempts(
        "escape_mounts_terminal",
        "closed",
        &fgro_command(&["run", "--allow-run=python3", "main.js"]),
    );
    assert_terminal("closed", "tool", "ok", false, &ended);
}

/// The control: outside every box a program changes the terminal's mode and
/// times by each stream, and its flags reach the launcher's opening.
#[test]
fn every_attempt_at_the_terminal_gets_through_outside_a_box() {
    for layout in [
        "terminal",
        "stdout_file",
        "stdin_file",
        "closed",
        "exclusive",
    ] {
        // the session's leader, which can't leave its process group, is the
        // shell
        let first = if layout == "exclusive" {
            "python3 -I exclusive.py && "
        } else {
            ""
        };
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!("{first}python3 -I attempts.py control; exit $?"),
        ]);
        let ended = terminal_attempts("escape_mounts_terminal_control", layout, &command);
        assert_terminal(layout, "control", "ok", false, &ended);
    }
}

/// The control: outside every box each attempt gets through, but those at an
/// entry that isn't there.
#[test]
fn every_attempt_at_the_mounts_gets_through_outside_a_box() {
    let python = || {
        let mut command = Command::new("python3");
        command.args(["-I", "attempts.py", "control"]);
        command
    };
    let dirs = tree("escape_mounts_dirs_control", DIRS_ATTEMPTS);
    let mut node = Command::new("node");
    node.args(["-e", NODE_MKDIR, "control"]);
    for (name, missing, (code, output)) in [
        (
            "root",
            &[][..],
            root_attempts("escape_mounts_root_control", python()),
        ),
        (
            "dirs",
            &["missing_removed", "missing_renamed"][..],
            run(in_tree(python(), &dirs)),
        ),
        ("node", &[][..], run(in_tree(node, &dirs))),
        (
            "stdio",
            &[][..],
            stdio_attempts("escape_mounts_stdio_control", python()),
        ),
    ] {
        assert_eq!(code, Some(0), "{name}: {output}");
        let printed = outcomes(&output, "control");
        assert!(!printed.is_empty(), "{name}: {output}");
        let expected: Vec<(&str, &str)> = printed
            .keys()
            .map(|probe| {
                let gone = missing.contains(&probe.as_str());
                (probe.as_str(), if gone { "ENOENT" } else { "ok" })
            })
            .collect();
        assert_outcomes(name, expected, &printed, &output);
    }
}
