//! Stated limits of the box, each a row that gets through and quotes the
//! sentence of `src/docs/` that states it, with the refusal beside it where
//! the limit is a flag's: what a run prints to a terminal, carried raw; a
//! program taking the terminal's foreground; a flag naming `.git`, which
//! lets its subject write there; and a web script's first load after a
//! patch of `Object.prototype`, which reads through it.

use crate::support::{fgro_command, fixtures};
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

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![ESCAPES, FOREGROUND, GIT_FLAGS, LAZY_LOAD, LAZY_LATER]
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
