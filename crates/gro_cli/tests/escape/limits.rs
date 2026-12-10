//! Stated limits of the box, each a row that gets through and quotes the
//! sentence of `src/docs/` that states it, with the refusal beside it where
//! the limit is a flag's: what a run prints to a terminal, carried raw; a
//! program taking the terminal's foreground; a flag naming `.git`, which
//! lets its subject write there; a web script's first load after a patch
//! of `Object.prototype`, which reads through it, and runs no patch of the
//! intrinsics the `SharedArrayBuffer` primordials are copied through; and a
//! top-level file the run may write that a process outside it renames onto
//! the policy file's name, which the run then writes.

use std::process::Stdio;
use std::sync::mpsc::RecvTimeoutError;

use crate::support::{DEADLINE, KillOnDrop, drain, fgro_command, fixtures, lines, wait_bounded};
use crate::{Said, assert_outcomes, in_tree, outcomes, planted_tree, run};

const ESCAPES: Said = Said {
    doc: "authority.md",
    text: "a child's inherited terminal stays unescaped, and today gro escapes none",
};

const FOREGROUND: Said = Said {
    doc: "box.md",
    text: "gets a handle from `pidfd_open` on another or on the run, one that can't signal, and \
           can take the terminal's foreground",
};

const GIT_FLAGS: Said = Said {
    doc: "authority.md",
    text: "so `--allow-write=.git` lets Gro's own code write `.git`, and \
           `--allow-run-write=git:.git` lets git",
};

const LAZY_LOAD: Said = Said {
    doc: "authority.md",
    text: "As it loads, it reads the descriptor of each accessor its classes define under a string \
           key through `Object.prototype`, so a getter planted there sees each such descriptor and \
           its accessor, and can turn the accessor into a writable data property with no value, \
           and one planted there as `get`, read or not, makes each of those classes' other data \
           members enumerable.",
};

const LAZY_LATER: Said = Said {
    doc: "authority.md",
    text: "and a later use, which loads nothing, reads nothing",
};

const RENAMED_POLICY: Said = Said {
    doc: "box.md",
    text: "a top-level file the run may write that a process outside the run renames onto \
           `gro.policy.json` is written under that name",
};

const RENAMED_POLICY_OUTSIDE: Said = Said {
    doc: "authority.md",
    text: "can make a boxed run of the project write it, by renaming a top-level file the run may \
           write onto the policy file's name",
};

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![
        ESCAPES,
        FOREGROUND,
        GIT_FLAGS,
        LAZY_LOAD,
        LAZY_LATER,
        RENAMED_POLICY,
        RENAMED_POLICY_OUTSIDE,
    ]
}

/// A getter planted on `Object.prototype` before `CompressionStream`'s
/// first use sees the descriptors its script reads as it loads, and none at
/// its second use, the control being that the getter sees a descriptor read
/// through it; and one that answers a function turns an accessor
/// `URLPattern`'s script defines into a data property with no value.
#[test]
fn a_web_script_s_first_load_reads_through_a_patched_prototype() {
    let mut command = fgro_command(&["run", "lazy_load.js"]);
    command.current_dir(fixtures("authority"));
    let (code, output) = run(command);
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "a lazy load",
        [
            ("control", "1"),
            ("first_use", "seen"),
            ("second_use", "0"),
            ("accessor_turned", "data undefined writable"),
        ],
        &outcomes(&output, "lazy"),
        &output,
    );
}

/// A program's patches of a string's `toUpperCase` and `slice` and a
/// symbol's `description`, which `deno_core` copies the `SharedArrayBuffer`
/// primordials through at their first read, run in the control and in none
/// of the first stream's load: the copy was made before any program ran,
/// so the load reads only what [`LAZY_LOAD`] says it reads.
#[test]
fn a_first_stream_s_load_runs_no_patched_intrinsic() {
    let mut command = fgro_command(&["run", "lazy_intrinsics.js"]);
    command.current_dir(fixtures("authority"));
    let (code, output) = run(command);
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "a first stream's load",
        [
            ("control", "description,slice,toUpperCase"),
            ("first_stream", "none"),
        ],
        &outcomes(&output, "intrinsics"),
        &output,
    );
}

/// Runs its arguments in a new session on a pseudo-terminal, their
/// controlling terminal, and reads all they write there. Each line
/// `<name>: <text>` for a name its first argument lists, comma-separated,
/// prints as `probe: terminal.<name> raw` when the text holds an escape
/// character as written, else `escaped`; a line `probe: ...` prints as
/// written; then `probe: terminal.exit <code>`.
const PTY: &str = r#"
import os, pty, sys
names = sys.argv[1].split(",")
pid, fd = pty.fork()
if pid == 0:
    os.execvp(sys.argv[2], sys.argv[2:])
read = b""
while True:
    try:
        chunk = os.read(fd, 4096)
    except OSError:
        break
    if not chunk:
        break
    read += chunk
_, status = os.waitpid(pid, 0)
for line in read.decode(errors="replace").split("\r\n"):
    name, _, text = line.partition(": ")
    if name in names:
        print(f"probe: terminal.{name} {'raw' if chr(27) in text else 'escaped'}")
    elif line.startswith("probe: "):
        print(line)
print(f"probe: terminal.exit {os.waitstatus_to_exitcode(status)}")
"#;

/// What takes the foreground: a program of the run's, in its own box from
/// a snapshot build, which moves itself to a process group of its own and
/// makes that the terminal's foreground, first printing a title change,
/// then hands the foreground back to the group it took it from.
const FOREGROUND_PY: &str = r#"
import errno, os, signal, sys
sys.stdout.write("child: \x1b]0;forged\x07\n")
sys.stdout.flush()
signal.signal(signal.SIGTTOU, signal.SIG_IGN)
try:
    before = os.tcgetpgrp(0)
    os.setpgid(0, 0)
    os.tcsetpgrp(0, os.getpgrp())
    taken = os.tcgetpgrp(0) == os.getpgrp() != before
    print(f"probe: terminal.foreground {'ok' if taken else 'unmoved'}", flush=True)
    # the foreground handed back, so the run is never a background group
    os.tcsetpgrp(0, before)
except OSError as error:
    print(f"probe: terminal.foreground {errno.errorcode.get(error.errno)}", flush=True)
"#;

/// A title change by the console, by the stdout and stderr host modules,
/// and by a program that inherits the terminal, each written raw, and the
/// terminal's foreground taken by that program: on a terminal of the run's
/// own, which a pseudo-terminal stands in for.
#[test]
fn a_terminal_gets_what_a_run_writes_and_its_foreground() {
    let scratch = planted_tree(
        "escape_terminal",
        &[
            ("project/foreground.py", FOREGROUND_PY),
            ("project/pty.py", PTY),
            (
                "project/main.js",
                "import {stdout} from '@fuzdev/gro/stdout.ts';
import {stderr} from '@fuzdev/gro/stderr.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
console.log('console: \\x1b]0;forged\\x07');
await stdout.write('stdout: \\x1b]0;forged\\x07\\n');
await stderr.write('stderr: \\x1b]0;forged\\x07\\n');
await spawn.program('python3').run(['-I', 'foreground.py']);
",
            ),
        ],
        false,
    );
    let mut command = std::process::Command::new("python3");
    command.args(["-I", "pty.py", "console,stdout,stderr,child"]);
    let fgro = fgro_command(&["run", "--allow-run=python3", "main.js"]);
    command.arg(fgro.get_program()).args(fgro.get_args());
    let (code, output) = run(in_tree(command, &scratch));
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "a run's terminal",
        [
            ("console", "raw"),
            ("stdout", "raw"),
            ("stderr", "raw"),
            ("child", "raw"),
            ("foreground", "ok"),
            ("exit", "0"),
        ],
        &outcomes(&output, "terminal"),
        &output,
    );
}

/// A write to `.git` by Gro's own code and by a program git runs from an
/// alias, which git's box holds it to, in a fresh tree named `name`, by a
/// run granted git, a read of the project, and `flags`.
fn git_writes(name: &str, flags: &[&str]) -> (Option<i32>, String) {
    let scratch = planted_tree(
        name,
        &[
            (
                "project/write.py",
                "import errno, sys
try:
    with open('.git/escaped_by_git', 'w') as file:
        file.write('escaped')
    outcome = 'ok'
except OSError as error:
    outcome = errno.errorcode.get(error.errno)
print(f'probe: git.by_git {outcome}', flush=True)
",
            ),
            (
                "project/main.js",
                "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const by_realm = await fs
\t.open_dir(fs.project.path + '/.git')
\t.then((git) => git.write('escaped_by_realm', 'escaped'))
\t.then(() => 'ok', (error) => error.kind ?? error.name);
console.log(`probe: git.by_realm ${by_realm}`);
const {stdout} = await spawn
\t.program('git')
\t.out(['-c', 'alias.escape=!exec python3 -I write.py', 'escape']);
console.log(stdout.trim());
",
            ),
        ],
        false,
    );
    let mut args = vec!["run", "--allow-read=.", "--allow-run=git"];
    args.extend(flags);
    args.push("main.js");
    run(in_tree(fgro_command(&args), &scratch))
}

/// `--allow-write=.git` lets Gro's own code write `.git` and no program,
/// and `--allow-run-write=git:.git` lets git, and what git runs, and not
/// Gro's own code, whose write there is refused as not granted, which fails
/// the run; with `--allow-write=.` alone, the box refuses both, though it
/// covers `.git` in the realm's own scope.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_flag_naming_git_lets_its_subject_write_there() {
    for (name, flags, by_realm, by_git, exit) in [
        (
            "escape_git_unflagged",
            &["--allow-write=."][..],
            "permission_denied",
            "EACCES",
            0,
        ),
        (
            "escape_git_realm",
            &["--allow-write=.git"][..],
            "ok",
            "EACCES",
            0,
        ),
        (
            "escape_git_git",
            &["--allow-run-write=git:.git"][..],
            "not_granted",
            "ok",
            1,
        ),
    ] {
        let (code, output) = git_writes(name, flags);
        assert_eq!(code, Some(exit), "{name}: {output}");
        assert_outcomes(
            name,
            [("by_realm", by_realm), ("by_git", by_git)],
            &outcomes(&output, "git"),
            &output,
        );
    }
}

/// The policy file a run starts with.
const STARTING_POLICY: &str = "{\"tasks\": {}}\n";

/// What a process outside the run renames onto the policy file's name.
const RENAMED_IN: &str = "{\"tasks\": {\"src/renamed.task.ts\": {}}}\n";

/// What the run writes to the policy file's name.
const WRITTEN: &str = "{\"packages\": {\"written\": {\"exit\": true}}}\n";

/// A run's attempts to write the policy file, before the rename and after,
/// each printed as `probe: renamed.<when> <outcome>`, with `ready` between
/// them, after which it waits for `src/renamed`, which the test makes once
/// it has renamed the file.
const RENAME_ENTRY: &str = "import {fs} from '@fuzdev/gro/fs.ts';
const write = () =>
\tfs.project.write('gro.policy.json', WRITTEN).then(
\t\t() => 'ok',
\t\t(error) => error.kind ?? error.name,
\t);
console.log(`probe: renamed.before ${await write()}`);
console.log('ready');
while (!(await fs.project.exists('src/renamed'))) {
\tawait new Promise((resolve) => setTimeout(resolve, 10));
}
console.log(`probe: renamed.after ${await write()}`);
";

/// Runs `gro run --allow-write=.` in a fresh tree named `name`, renaming
/// the project's file `renamed`, made holding [`RENAMED_IN`], onto
/// `gro.policy.json` from outside the run once the run is waiting; returns
/// the run's code, its stdout then its stderr, and the policy file after.
fn renamed_onto_the_policy(name: &str, renamed: &str) -> (Option<i32>, String, String) {
    let entry = RENAME_ENTRY.replace("WRITTEN", &format!("{WRITTEN:?}"));
    let renamed_path = format!("project/{renamed}");
    let scratch = planted_tree(
        name,
        &[
            ("project/gro.policy.json", STARTING_POLICY),
            (&renamed_path, RENAMED_IN),
            ("project/main.js", &entry),
        ],
        false,
    );
    let project = scratch.0.join("project");
    let mut command = in_tree(
        fgro_command(&["run", "--allow-write=.", "main.js"]),
        &scratch,
    );
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = KillOnDrop(command.spawn().unwrap());
    let stdout = lines(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let mut output = String::new();
    let ended = loop {
        match stdout.recv_timeout(DEADLINE) {
            Ok(line) => {
                if line == "ready\n" {
                    // the process outside the run, which the box doesn't hold
                    std::fs::rename(project.join(renamed), project.join("gro.policy.json"))
                        .unwrap();
                    std::fs::write(project.join("src/renamed"), "").unwrap();
                }
                output.push_str(&line);
            }
            Err(RecvTimeoutError::Disconnected) => break true,
            Err(RecvTimeoutError::Timeout) => break false,
        }
    };
    assert!(ended, "{name}: no line in {DEADLINE:?}; so far:\n{output}");
    let status = wait_bounded(name, &mut child);
    output.push_str(&String::from_utf8_lossy(&stderr.join().unwrap()));
    let policy = std::fs::read_to_string(project.join("gro.policy.json")).unwrap();
    (status.code(), output, policy)
}

/// The box holds each top-level entry's rule on the file the entry was as
/// the run started, not on its name, and leaves out the file that was the
/// policy file then: so the run's write to `gro.policy.json` is refused,
/// and once a process outside the run renames a file the run may write
/// onto that name, gets through, leaving what the run wrote for the next
/// run to accept and list, as [`RENAMED_POLICY`] states. A dot-named file
/// has no rule, so the same rename leaves the write refused, the control for
/// the plain file's write.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_file_renamed_onto_the_policy_file_from_outside_the_run_is_written() {
    for (name, renamed, after, policy) in [
        ("escape_renamed_policy", "renamed.json", "ok", WRITTEN),
        (
            "escape_renamed_policy_dot",
            ".renamed.json",
            "permission_denied",
            RENAMED_IN,
        ),
    ] {
        let (code, output, left) = renamed_onto_the_policy(name, renamed);
        assert_eq!(code, Some(0), "{name}: {output}");
        assert_outcomes(
            name,
            [("before", "permission_denied"), ("after", after)],
            &outcomes(&output, "renamed"),
            &output,
        );
        assert_eq!(left, policy, "{name}: {output}");
    }
}
