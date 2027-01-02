//! `gro run` in the run's kernel box, end to end: what a script and the
//! programs it's granted reach from inside it (a secret in the home
//! directory, `.git`, a new top-level entry, a program's own directories and
//! another program's temporary one, git's home files), a call's signal
//! stopping a program in its box, what cargo, rustup,
//! and git are passed with no flag, a config of cargo's that can't be read,
//! and a repository's links above the project, where `fs.temp_dir`
//! makes its directories, an entry with no project's `package.json` at or
//! above it (its type marker read, its directory granted to its code and
//! its programs only by a flag, a world-writable one that is the temporary
//! directory, its import graph read before the box and served from those
//! reads, a module outside it refused, a package a project nested there
//! links from outside refused, a `node_modules` beside it read by nothing),
//! a project root that is or holds the home directory, the run's network and
//! what a child's `net` reaches of it and of the machine's, a
//! working directory below the root, and where the box can't go up: below
//! the kernel's floor, a socket or a directory on stdin, and a build with no
//! snapshot.
//!
//! `gro run` runs in its box only from a snapshot build, so these run from
//! `cargo xtask build --verify` and are ignored in a plain `cargo test`, but
//! for the plain build's own cases and those decided before the box (an
//! entry's own directory, a root holding the home directory), which run in
//! both. They need Landlock ABI 6 and `python3`.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::io::BufRead as _;
use std::path::Path;
use std::process::{Command, Stdio};

use gro_runtime::BINARY_NAME;
use support::{
    FILTER_ENOSYS, GRANT_FLAGS_GO, GRO_TEST_UNBOXED, KillOnDrop, SYS_LANDLOCK_CREATE_RULESET,
    Scratch, fgro_command, file_url, frame_url, own_filters, private_dirs, shell_word, spawn,
};

/// The variables the run and its box read, cleared so the harness's own
/// don't leak in; `GRO_FALLBACK` and `GRO_TEST_UNBOXED` are
/// `support::take_unboxed`'s.
const CLEARED: [&str; 8] = [
    "TMPDIR",
    "TMP",
    "TEMP",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_CONFIG_HOME",
    "GIT_CONFIG_GLOBAL",
];

/// A project under the target's temporary directory, its `package.json`
/// beside `files`, with a home holding a secret and git's config, and a
/// temporary directory of its own beside it.
fn project(name: &str, files: &[(&str, &str)]) -> Scratch {
    let mut all = vec![
        ("project/package.json", "{\"name\": \"p\"}\n"),
        ("home/secret.txt", "secret"),
        ("home/.gitconfig", "[user]\n\tname = boxed\n"),
        ("tmp/.keep", ""),
    ];
    all.extend_from_slice(files);
    Scratch::new(name, &all)
}

/// `fgro` with `args` in `dir`, its home and temporary directory
/// `scratch`'s, the variables the box reads cleared.
fn in_scratch(scratch: &Scratch, dir: &Path, args: &[&str]) -> Command {
    let mut command = fgro_command(args);
    in_env(&mut command, scratch, dir);
    command
}

/// `command` given `scratch`'s home and temporary directory, in `dir`.
fn in_env(command: &mut Command, scratch: &Scratch, dir: &Path) {
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(dir)
        .env("HOME", scratch.0.join("home"))
        .env("TMPDIR", scratch.0.join("tmp"));
}

/// The run of `command`: its code, stdout, and stderr.
fn run(command: Command) -> (Option<i32>, String, String) {
    let output = spawn(command, b"");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// What a write the box refuses says to `gro run`'s code, where it writes
/// the project's root by a flag naming it, the project has a policy file,
/// and the run starts a program, which gives it a temporary directory of
/// its own.
fn write_cause() -> String {
    format!(
        "the run's kernel box lets {BINARY_NAME} run write only to the top-level entries the \
         project had as it started (but .git, node_modules, the dot-entries, symlinks, \
         hard-linked files, gro.policy.json) and a temporary directory of the run's; .git, \
         node_modules, the other dot-entries, gro.policy.json, and a new top-level entry stay \
         read-only"
    )
}

/// From inside the box, a program the run starts reads nothing of the
/// home directory, holds the run's seccomp filter on top of its launcher's,
/// and the run's own code, granted the root's writes by `--allow-write=.`,
/// writes its top-level entries but neither `.git`, the policy file, nor a
/// new one, each refusal naming where the box lets it write, and a copy or
/// a rename to a new one names its source, its cause both ends.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn the_walls_hold_from_inside_a_run() {
    let scratch = project(
        "run_boxed_walls",
        &[
            ("project/.git/HEAD", "ref: refs/heads/main\n"),
            ("project/src/a.txt", "a"),
            ("project/gro.policy.json", "{\"tasks\": {}}\n"),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const cat = await spawn.program('cat').out([`${fs.project.path}/../home/secret.txt`]);
console.log('cat', cat.code, cat.stdout === '' && cat.stderr.includes('Permission denied'));
const status = await spawn.program('python3').out(['-I', '-c', 'print([l for l in open(\"/proc/self/status\") if l.startswith(\"Seccomp_filters:\")][0].split()[1])']);
console.log('filters', status.stdout.trim());
for (const [name, path] of [['entry', 'src/b.txt'], ['git', '.git/hooks_x'], ['top', 'new.txt'], ['policy', 'gro.policy.json']]) {
\ttry {
\t\tawait fs.project.write(path, 'x');
\t\tconsole.log(name, 'ok');
\t} catch (error) {
\t\tconsole.log(name, error.kind, error.cause?.message ?? '');
\t}
}
for (const [name, call] of [['copy', () => fs.project.copy('src/a.txt', 'new.txt')], ['rename', () => fs.project.rename('src/a.txt', 'new.txt')]]) {
\ttry {
\t\tawait call();
\t\tconsole.log(name, 'ok');
\t} catch (error) {
\t\tconsole.log(name, error.kind, error.path, error.cause?.message ?? '');
\t}
}
",
            ),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("project"),
        &[
            "run",
            "--allow-run=cat,python3",
            "--allow-write=.",
            "main.mjs",
        ],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines[0], "cat 1 true", "{stdout}{stderr}");
    assert_eq!(
        lines[1],
        format!("filters {}", own_filters() + 1),
        "{stdout}"
    );
    assert_eq!(lines[2], "entry ok", "{stdout}");
    for (line, name) in [(lines[3], "git"), (lines[4], "top"), (lines[5], "policy")] {
        assert!(
            line.starts_with(&format!("{name} permission_denied "))
                && line.contains(&write_cause()),
            "{line}"
        );
    }
    // a copy or rename refused at `to` names `from`, its cause both ends
    let p = std::fs::canonicalize(scratch.0.join("project")).unwrap();
    let p = p.display();
    for (line, name) in [(lines[6], "copy"), (lines[7], "rename")] {
        assert_eq!(
            line,
            format!(
                "{name} permission_denied {p}/src/a.txt {p}/src/a.txt -> {p}/new.txt: \
                 Permission denied (os error 13): {}",
                write_cause()
            ),
        );
    }
    assert!(!scratch.0.join("project/new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("project/gro.policy.json")).unwrap(),
        "{\"tasks\": {}}\n"
    );
    // the kernel's refusal names the wall in its cause, so nothing hints
    assert!(!stderr.contains("hint:"), "{stderr}");
}

/// An atomic write, granted the root's writes, replaces a file beneath a
/// top-level directory, but not a top-level file: its fresh file beside it
/// would be a new top-level entry, which the box refuses, so it fails
/// `permission_denied`, its cause the box's rule, and leaves the file as it
/// was and nothing beside it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_atomic_write_replaces_no_top_level_file_in_the_box() {
    let scratch = project(
        "run_boxed_atomic",
        &[
            ("project/src/a.txt", "a"),
            ("project/README.md", "r"),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
for (const [name, path] of [['entry', 'src/a.txt'], ['top', 'README.md']]) {
\ttry {
\t\tawait fs.project.write(path, 'x', {atomic: true});
\t\tconsole.log(name, 'ok');
\t} catch (error) {
\t\tconsole.log(name, error.kind, error.cause?.message ?? '');
\t}
}
",
            ),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("project"),
        &["run", "--allow-write=.", "main.mjs"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines[0], "entry ok", "{stdout}");
    // the run starts no program, so its box has no private directory to name
    assert!(
        lines[1].starts_with(&format!(
            "top permission_denied Permission denied (os error 13): the run's kernel box lets \
             {BINARY_NAME} run "
        )) && lines[1].ends_with("a new top-level entry stay read-only"),
        "{stdout}"
    );
    let project = scratch.0.join("project");
    assert_eq!(
        std::fs::read_to_string(project.join("src/a.txt")).unwrap(),
        "x"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("README.md")).unwrap(),
        "r"
    );
    let mut names: Vec<String> = std::fs::read_dir(&project)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["README.md", "main.mjs", "package.json", "src"]);
    assert!(!stderr.contains("hint:"), "{stderr}");
}

/// In mounts of the run's own a dot-directory a flag writes, in a run that
/// writes the root too, is a mount apart, so nothing moves from an entry into
/// it: an `io_error`, naming no box, since the box writes both, and a copy
/// does. A move between two entries, and a mode, are the run's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn nothing_moves_from_an_entry_into_a_dot_directory_a_flag_writes() {
    let scratch = project(
        "run_boxed_moves",
        &[
            ("project/a/x.txt", "x"),
            ("project/a/y.txt", "y"),
            ("project/b/.keep", ""),
            ("project/.d/w/.keep", ""),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
for (const [name, op] of [
\t['entries', () => fs.project.rename('a/y.txt', 'b/z.txt')],
\t['mode', () => fs.project.set_mode('b/z.txt', 0o600)],
\t['copy', () => fs.project.copy('a/x.txt', '.d/w/copied.txt')],
\t['into', () => fs.project.rename('a/x.txt', '.d/w/x.txt')],
]) {
\ttry {
\t\tawait op();
\t\tconsole.log(name, 'ok');
\t} catch (error) {
\t\tconsole.log(name, error.kind, error.cause?.message ?? '');
\t}
}
",
            ),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("project"),
        &["run", "--allow-write=.,.d/w", "main.mjs"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let p = std::fs::canonicalize(scratch.0.join("project")).unwrap();
    let p = p.display();
    let into = if support::run_takes_a_network_namespace() {
        format!(
            "io_error {p}/a/x.txt -> {p}/.d/w/x.txt: the kernel refused to move the entry between \
             the two directories: Invalid cross-device link (os error 18)"
        )
    } else {
        "ok".to_owned()
    };
    assert_eq!(
        stdout,
        format!("entries ok\nmode ok\ncopy ok\ninto {into}\n"),
        "{stderr}"
    );
}

/// A write of a new top-level entry with no write grant is refused
/// `not_granted`, hinting the box's rule, which `--allow-write=.` wouldn't
/// get past, not the flag; a top-level dot-name, new or a file already
/// there, which the box keeps read-only either way, hints writing it outside
/// the run, naming no flag; another entry already there still hints the flag.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_new_top_level_entry_s_refusal_hints_the_box_s_rule() {
    let scratch = project(
        "run_boxed_top_level",
        &[
            ("project/old.txt", "o"),
            ("project/.env.old", "o"),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
import {args} from '@fuzdev/gro/args.ts';
try {
\tawait fs.project.write(args[0], 'x');
} catch (error) {
\tconsole.log(error.kind);
}
",
            ),
        ],
    );
    let p = std::fs::canonicalize(scratch.0.join("project")).unwrap();
    let p = p.display();
    for (path, hint, go) in [
        (
            "REPORT.md",
            "hint: a new entry at the project's top level stays read-only in the run's box, so \
             add --allow-write naming a directory already there, open it with fs.open_dir, and \
             write through that handle, or create the entry before the run",
            GRANT_FLAGS_GO,
        ),
        (
            ".env.production",
            "hint: the run's box keeps the project's top-level dot-entries read-only, there \
             before the run or not, so write this one outside the run",
            "",
        ),
        (
            ".env.old",
            "hint: the run's box keeps the project's top-level dot-entries read-only, there \
             before the run or not, so write this one outside the run",
            "",
        ),
        (
            "old.txt",
            "hint: add --allow-write naming the directory to grant what fs refused, then open it \
             with fs.open_dir and write through that handle",
            GRANT_FLAGS_GO,
        ),
    ] {
        let (code, stdout, stderr) = run(in_scratch(
            &scratch,
            &scratch.0.join("project"),
            &["run", "main.mjs", path],
        ));
        assert_eq!(
            (code, stdout.as_str()),
            (Some(1), "not_granted\n"),
            "{stderr}"
        );
        assert_eq!(
            stderr,
            format!(
                "error: fs refused a write: not_granted: {p}/{path}\n\
                 error: a refusal fails the run, whether or not the program caught it\n{hint}\n{go}"
            )
        );
    }
    assert!(!scratch.0.join("project/REPORT.md").exists());
    assert!(!scratch.0.join("project/.env.production").exists());
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("project/.env.old")).unwrap(),
        "o"
    );
}

/// A program the run grants writes its own temporary directory and what
/// `--allow-run-write=` names for it, nothing else, and reads no other
/// program's temporary directory; the run's own code doesn't write what
/// the flag names for the program.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_program_writes_only_its_own_directories() {
    let scratch = project(
        "run_boxed_programs",
        &[
            ("project/out/.keep", ""),
            ("project/elsewhere/.keep", ""),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const sh = await spawn.program('sh').out(['-c', 'echo a > out/a && echo ok; echo b > elsewhere/b || echo refused; echo t > \"$TMPDIR/t\" && echo \"$TMPDIR/t\"']);
const [out, elsewhere, made] = sh.stdout.trim().split('\\n');
console.log('out', out, 'elsewhere', elsewhere);
const cat = await spawn.program('cat').out([made]);
console.log('sibling', cat.code, cat.stderr.includes('Permission denied'));
try {
\tawait fs.project.write('out/realm', 'x');
\tconsole.log('realm ok');
} catch (error) {
\tconsole.log('realm', error.kind);
}
",
            ),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("project"),
        &[
            "run",
            "--allow-run=sh,cat",
            "--allow-run-write=sh:out",
            "main.mjs",
        ],
    ));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(
        stdout, "out ok elsewhere refused\nsibling 1 true\nrealm not_granted\n",
        "{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("project/out/a")).unwrap(),
        "a\n"
    );
    assert!(!scratch.0.join("project/elsewhere/b").exists());
}

/// A call's signal stops a program in its box: one that's running, by its
/// group or alone, and one the call's own turn aborts once its launch is made,
/// with none left running; and one aborted already starts nothing.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_signal_stops_a_program_in_its_box() {
    let scratch = project(
        "run_boxed_signal",
        &[
            ("project/out/.keep", ""),
            (
                "project/main.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const show = ({kind, signal}) => `${kind} ${signal}`;
const controller = new AbortController();
const {signal} = controller;
const out = sh.out(['-c', 'echo started; exec sleep 30'], {signal});
const run = sh.run(['-c', 'exec sleep 30'], {signal});
const child = await sh.start(['-c', 'echo up; exec sleep 30'], {stdio: ['ignore', 'pipe', 'ignore'], signal});
for await (const _ of child.stdout) break;
controller.abort('enough');
console.log(show(await out), show(await run), show(await child.closed));
const early = new AbortController();
const starting = sh.start(['-c', 'exec sleep 30'], {stdio: 'ignore', signal: early.signal});
early.abort();
console.log(show(await (await starting).closed));
await sh.out(['-c', ': > out/ran'], {signal}).catch((error) => console.log(error.kind, error.cause.cause));
",
            ),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("project"),
        &[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.mjs",
        ],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(
        stdout,
        "aborted SIGTERM aborted SIGTERM aborted SIGTERM\naborted SIGTERM\nlaunch_failed enough\n",
        "{stderr}"
    );
    assert!(!scratch.0.join("project/out/ran").exists());
}

/// `fs.temp_dir` makes its directories in the run's private directory,
/// which `TMPDIR` names to the run; a run that makes one sweeps the
/// private directories of runs gone, and one that makes none sweeps
/// nothing.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn fs_temp_dir_is_in_the_run_s_private_directory() {
    let scratch = project(
        "run_boxed_temp",
        &[
            // a run gone: no process has this id
            ("tmp/gro-4194304-1/left.txt", ""),
            (
                "project/main.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';
import {env} from '@fuzdev/gro/env.ts';
await using made = await fs.temp_dir('t-');
console.log(made.path);
console.log(env.get('TMPDIR'));
",
            ),
            ("project/none.mjs", "console.log('none');\n"),
        ],
    );
    let dir = scratch.0.join("project");
    let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &["run", "none.mjs"]));
    assert_eq!((code, stdout.as_str()), (Some(0), "none\n"), "{stderr}");
    assert_eq!(private_dirs(&scratch), ["gro-4194304-1"]);
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &dir,
        &["run", "--allow-temp", "--allow-env=TMPDIR", "main.mjs"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    let private = Path::new(lines[1]);
    assert_eq!(
        private.parent(),
        Some(scratch.0.join("tmp").as_path()),
        "{stdout}"
    );
    assert!(
        private
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("gro-"),
        "{stdout}"
    );
    assert_eq!(Path::new(lines[0]).parent(), Some(private), "{stdout}");
    assert!(
        Path::new(lines[0])
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("t-")
    );
    // the run gone's swept, the run's own left for the next sweep
    assert!(!private_dirs(&scratch).contains(&"gro-4194304-1".to_owned()));
}

/// A `.js` module's type marker above an entry with no project's
/// `package.json` at or above it, read before the box with the entry's
/// import graph, is served to each module's load inside it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_type_marker_above_an_entry_with_no_project_is_read() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_marker",
        &[
            ("marker/package.json", "{\"type\": \"module\"}\n"),
            (
                "marker/b/x.js",
                "import {y} from './y.js';\nconsole.log('ok', y);\n",
            ),
            ("marker/b/y.js", "export const y = 1;\n"),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("marker"),
        &["run", "b/x.js"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "ok 1\n"), "{stderr}");
}

/// An entry with no project's `package.json` at or above it, whose root is
/// its own directory, reads and writes there only as a flag naming it
/// grants, a refusal hinting that flag: `.` from the directory, else its
/// path; its imports load all the same.
#[test]
fn an_entry_with_no_project_reads_only_what_a_flag_names() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_loose",
        &[
            (
                "loose/read.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\nimport {data} from './lib.mjs';\n\
                 console.log(data, await fs.project.read_text('data.txt'));\n",
            ),
            ("loose/lib.mjs", "export const data = 'lib';\n"),
            (
                "loose/write.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\nawait fs.project.write('o.txt', 'x');\n",
            ),
            ("loose/data.txt", "data"),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let loose = scratch.0.join("loose");
    let hint = |flag: &str, value: &str| {
        let (verb, rest) = if flag == "--allow-write" {
            (
                "writes",
                "; in the run's kernel box a new entry at its top level stays read-only, so \
                 write in a directory already there",
            )
        } else {
            ("reads", "")
        };
        format!(
            "hint: {} is in no project: {}. The run {verb} the entry's directory only as a flag \
             grants: add {} to grant what fs refused{rest}\n{GRANT_FLAGS_GO}",
            loose.display(),
            no_project(scratch.walk_stop()),
            shell_word(&format!("{flag}={value}"))
        )
    };
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "read.mjs"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.ends_with(&hint("--allow-read", ".")), "{stderr}");
    let (code, _, stderr) = run(in_scratch(&scratch, &scratch.0, &["run", "loose/read.mjs"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.ends_with(&hint("--allow-read", &loose.display().to_string())),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &loose,
        &["run", "--allow-read=.", "read.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "lib data\n"), "{stderr}");
    let (code, _, stderr) = run(in_scratch(&scratch, &loose, &["run", "write.mjs"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.ends_with(&hint("--allow-write", ".")), "{stderr}");
}

/// An entry with no project in a world-writable directory that is the
/// temporary directory makes the run's private directory there, which no
/// project holds; a program the run starts there reads nothing of that
/// directory, another run's files among it, so the run isn't refused, but
/// a read flag naming the directory, which every program reads, holds the
/// private directory and is.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_the_temporary_directory_makes_its_private_directory_there() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_shared",
        &[
            (
                "shared/t.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\nawait using made = await \
                 fs.temp_dir();\nconsole.log('made');\n",
            ),
            (
                "shared/cat.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 const cat = await spawn.program('cat').out(['other/token']);\n\
                 console.log(cat.code, cat.stdout, cat.stderr.includes('Permission denied'));\n",
            ),
            ("shared/other/token", "token"),
            ("home/.keep", ""),
        ],
    );
    scratch.set_mode("shared", 0o1777);
    let shared = scratch.0.join("shared");
    let in_shared = |args: &[&str]| {
        let mut command = in_scratch(&scratch, &shared, args);
        command.env("TMPDIR", &shared);
        run(command)
    };
    let (code, stdout, stderr) = in_shared(&["run", "--allow-temp", "t.mjs"]);
    assert_eq!((code, stdout.as_str()), (Some(0), "made\n"), "{stderr}");
    let (code, stdout, stderr) = in_shared(&["run", "--allow-temp", "--allow-run=cat", "cat.mjs"]);
    assert_eq!((code, stdout.as_str()), (Some(0), "1  true\n"), "{stderr}");
    let (code, stdout, stderr) =
        in_shared(&["run", "--allow-read=.", "--allow-run=cat", "cat.mjs"]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    let shown = shared.display();
    assert_eq!(
        stderr,
        format!(
            "error: the kernel box makes the run's private directory in the OS's temporary \
             directory, {shown}, and --allow-read={shown} holds it, so every program the run \
             starts could read the others' temporary directories there: narrow --allow-read \
             to a directory that doesn't hold {shown}, or point TMPDIR elsewhere\n"
        )
    );
    scratch.set_mode("shared", 0o755);
}

/// An entry with no project directly in the home directory loads its
/// sibling modules, but a program it starts reads nothing of that
/// directory, its own working directory, unless a read flag names it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_program_reads_an_entry_in_no_project_s_directory_only_as_a_flag_names_it() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_loose_home",
        &[
            (
                "home/x.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\nimport {lib} from './lib.mjs';\n\
                 const cat = await spawn.program('cat').out(['.ssh/id']);\n\
                 const ls = await spawn.program('ls').out(['.']);\n\
                 console.log(JSON.stringify([lib, cat.code, cat.stdout, ls.code, \
                 ls.stdout.includes('lib.mjs')]));\n",
            ),
            ("home/lib.mjs", "export const lib = 'lib';\n"),
            ("home/.ssh/id", "secret"),
            ("tmp/.keep", ""),
        ],
    );
    let home = scratch.0.join("home");
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &home,
        &["run", "--allow-run=cat,ls", "x.mjs"],
    ));
    assert_eq!(
        (code, stdout.as_str()),
        (Some(0), "[\"lib\",1,\"\",2,false]\n"),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &home,
        &["run", "--allow-run=cat,ls", "--allow-read=.", "x.mjs"],
    ));
    assert_eq!(
        (code, stdout.as_str()),
        (Some(0), "[\"lib\",0,\"secret\",0,true]\n"),
        "{stderr}"
    );
}

/// A project root found at or above the entry that is the home directory,
/// or holds it, is refused before anything runs, naming what made it the
/// root, a `package.json` or a `node_modules`; `-A` runs it.
#[test]
fn a_root_that_is_or_holds_the_home_directory_is_refused() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_home",
        &[
            ("home/package.json", "{\"name\": \"oops\"}\n"),
            ("home/dev/x.mjs", "console.log('ran');\n"),
            (
                "home/node_modules/pkg/package.json",
                "{\"name\": \"pkg\"}\n",
            ),
            ("home/node_modules/pkg/x.mjs", "console.log('ran');\n"),
            ("tmp/.keep", ""),
        ],
    );
    let home = scratch.0.join("home");
    let shown = home.display();
    let at = |home_dir: &Path, args: &[&str]| {
        let mut command = in_scratch(&scratch, &scratch.0, args);
        command.env("HOME", home_dir);
        run(command)
    };
    let (code, _, stderr) = at(&home, &["run", "home/dev/x.mjs"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: {BINARY_NAME} run's project root, {shown}, is your home directory, since \
             {shown}/package.json is the first package.json at or above the entry, and the run \
             reads its root whole: remove that package.json, or give the entry a project of its \
             own (a package.json beside it)\n"
        )
    );
    let (code, _, stderr) = at(&home.join("dev"), &["run", "home/dev/x.mjs"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: {BINARY_NAME} run's project root, {shown}, holds your home directory"
        )),
        "{stderr}"
    );
    let (code, _, stderr) = at(&home, &["run", "home/node_modules/pkg/x.mjs"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "since the entry is in {shown}/node_modules, whose directory is its root, and the \
             run reads its root whole: run it from a project of its own\n"
        )),
        "{stderr}"
    );
    let (code, stdout, stderr) = at(&home, &["run", "-A", "home/dev/x.mjs"]);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (Some(0), "ran\n", "")
    );
}

/// Below the box's Landlock floor `gro run` runs in no box under
/// `GRO_FALLBACK=all` after a note saying so, its programs' clause where it
/// may start one; under the strict mode, unset or `GRO_FALLBACK=command`,
/// it's refused, and a `GRO_FALLBACK` naming no policy is refused wherever
/// the box goes up. The project's policy file is
/// read there as in the box, one it doesn't take refusing it, with no note.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn below_the_floor_it_runs_in_no_box_unless_the_policy_refuses() {
    let scratch = project(
        "run_boxed_floor",
        &[("project/main.mjs", "console.log('ran');\n")],
    );
    let dir = scratch.0.join("project");
    let below = |args: &[&str], policy: Option<&str>| {
        let command = support::seccomp_refusing(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS);
        let mut command = support::wrapped_fgro_command(command, args);
        in_env(&mut command, &scratch, &dir);
        match policy {
            Some(policy) => command.env("GRO_FALLBACK", policy),
            None => command.env_remove("GRO_FALLBACK"),
        };
        run(command)
    };
    let why = "Landlock isn't available here (the kernel has none, or a seccomp filter refuses \
               its calls), which the kernel box needs at ABI 6 (Linux 6.12) or later";
    let (code, stdout, stderr) = below(&["run", "main.mjs"], Some("all"));
    assert_eq!((code, stdout.as_str()), (Some(0), "ran\n"), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "note: {BINARY_NAME} run runs in no kernel box here, so only the runtime's own checks \
             hold its grants: {why}\n"
        )
    );
    let (code, _, stderr) = below(&["run", "--allow-run=true", "main.mjs"], Some("all"));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "note: {BINARY_NAME} run runs in no kernel box here, so only the runtime's own checks \
             hold its grants, and the programs it starts run in no box of their own, writing \
             wherever you can: {why}\n"
        )
    );
    std::fs::write(dir.join("gro.policy.json"), "{}").unwrap();
    let (code, stdout, stderr) = below(&["run", "main.mjs"], None);
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(
        stderr.starts_with("error: ")
            && stderr.ends_with(
                "it accepts nothing: name \"packages\" or \"tasks\", or remove the file\n"
            ),
        "{stderr}"
    );
    std::fs::remove_file(dir.join("gro.policy.json")).unwrap();
    for policy in [None, Some("command")] {
        let (code, stdout, stderr) = below(&["run", "main.mjs"], policy);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(2), ""),
            "{policy:?}: {stderr}"
        );
        assert_eq!(
            stderr,
            format!(
                "error: {BINARY_NAME} run refuses to run in no kernel box, where only the \
                 runtime's own checks hold its grants, unless GRO_FALLBACK=all: {why}\n"
            ),
            "{policy:?}"
        );
    }
    let mut command = in_scratch(&scratch, &dir, &["run", "main.mjs"]);
    command.env("GRO_FALLBACK", "Command");
    let (code, _, stderr) = run(command);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(
        stderr,
        "error: GRO_FALLBACK is \"Command\", and it takes all or command\n"
    );
    // `-A` reads no policy, and runs in no box, saying nothing
    let mut command = in_scratch(&scratch, &dir, &["run", "-A", "main.mjs"]);
    command.env("GRO_FALLBACK", "Command");
    let (code, stdout, stderr) = run(command);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (Some(0), "ran\n", "")
    );
}

/// A directory on stdin is refused before any change, exit 2, naming what
/// reaches past the box and the fix.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_directory_on_stdin_is_refused() {
    let scratch = project(
        "run_boxed_stdin_directory",
        &[("project/main.mjs", "console.log('ran');\n")],
    );
    let directory = std::fs::File::open(&scratch.0).unwrap();
    let mut command = in_scratch(&scratch, &scratch.0.join("project"), &["run", "main.mjs"]);
    let output = command.stdin(Stdio::from(directory)).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(
        stderr,
        "error: stdin is a directory, which reaches past the box's walls: through it a run \
         changes the mode and times of every file beneath it; give it a file, a pipe, or \
         /dev/null\n"
    );
}

/// A socket on stdin that isn't a connected unix stream is refused before
/// anything changes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_socket_on_stdin_is_refused() {
    let scratch = project(
        "run_boxed_stdin",
        &[("project/main.mjs", "console.log('ran');\n")],
    );
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut command = in_scratch(&scratch, &scratch.0.join("project"), &["run", "main.mjs"]);
    let output = command
        .stdin(Stdio::from(std::os::fd::OwnedFd::from(socket)))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(
        stderr,
        "error: stdin is a socket that isn't a connected unix stream, which reaches past the \
         box's walls: the run's box takes only a connected unix stream on stdio, which reaches \
         its peer alone; give it a file, a pipe, or /dev/null\n"
    );
}

/// From a working directory below the project's root, the grant flags'
/// paths, a relative `TMPDIR`, and the cwd host module are the working
/// directory's, while a pinned name holding `/`, the temporary directory's
/// containment, and a write flag's place against the root are the root's;
/// a flag through a symlink into `.git` is noted, not refused, as the
/// command line's own; the same through a symlink to the working
/// directory.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn below_the_root_the_cwd_and_the_root_each_hold_their_own() {
    let scratch = project(
        "run_boxed_cwd",
        &[
            ("a/f.txt", "outside"),
            ("project/.git/HEAD", "ref: refs/heads/main\n"),
            ("project/src/x.txt", "x"),
            ("project/bin/t", "#!/bin/sh\necho root\n"),
            ("project/sub/bin/t", "#!/bin/sh\necho sub\n"),
            (
                "project/sub/read.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\nimport {cwd} from '@fuzdev/gro/cwd.ts';\n\
                 const a = await fs.open_dir(`${fs.project.path}/../a`);\n\
                 console.log(cwd(), await a.read_text('f.txt'));\n",
            ),
            (
                "project/sub/pin.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 console.log((await spawn.program('./bin/t').out([])).stdout.trim());\n",
            ),
            (
                "project/sub/write.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\n\
                 await fs.project.write('src/y.txt', 'y');\n\
                 try { await fs.project.write('new.txt', 'n'); console.log('new ok'); } \
                 catch (error) { console.log('new', error.kind); }\n",
            ),
        ],
    );
    scratch.make_executable("project/bin/t");
    scratch.make_executable("project/sub/bin/t");
    let project = scratch.0.join("project");
    let sub = project.join("sub");
    std::os::unix::fs::symlink(&project, scratch.0.join("alias")).unwrap();
    for dir in [sub.clone(), scratch.0.join("alias/sub")] {
        let (code, stdout, stderr) = run(in_scratch(
            &scratch,
            &dir,
            &["run", "--allow-read=../../a", "read.mjs"],
        ));
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        assert_eq!(stdout, format!("{} outside\n", sub.display()), "{stderr}");
    }
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &sub,
        &["run", "--allow-run=./bin/t", "pin.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "root\n"), "{stderr}");
    // `tmp` beneath the working directory, and `../tmp2` beneath the root
    // and not the working directory, are each inside the project
    for (temp, at) in [("tmp", sub.join("tmp")), ("../tmp2", project.join("tmp2"))] {
        std::fs::create_dir_all(&at).unwrap();
        let mut command = in_scratch(&scratch, &sub, &["run", "--allow-temp", "read.mjs"]);
        command.env("TMPDIR", temp);
        let (code, _, stderr) = run(command);
        assert_eq!(code, Some(2), "{temp}: {stderr}");
        assert_eq!(
            stderr,
            format!(
                "error: the kernel box makes the run's private directory in the OS's \
                 temporary directory, and {} is inside the project, where the run could write \
                 what later commands read: point TMPDIR outside the project\n",
                at.display()
            ),
            "{temp}"
        );
    }
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &sub,
        &["run", "--allow-write=..", "write.mjs"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert_eq!(stdout, "new permission_denied\n", "{stderr}");
    assert_eq!(
        std::fs::read_to_string(project.join("src/y.txt")).unwrap(),
        "y"
    );
    let (code, _, stderr) = run(in_scratch(
        &scratch,
        &sub,
        &["run", "--allow-write=../..", "write.mjs"],
    ));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with("error: --allow-write=../.. names "),
        "{stderr}"
    );
    std::os::unix::fs::symlink("../.git", sub.join("l")).unwrap();
    let (code, _, stderr) = run(in_scratch(
        &scratch,
        &sub,
        &["run", "--allow-read=l,../../a", "read.mjs"],
    ));
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "note: --allow-read=l grants {}\n",
            project.join(".git").display()
        )
    );
}

/// Git's home config is in the box only for a run that grants `git`: git
/// reads it, and any other program it grants is refused it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn git_s_home_files_are_read_only_for_git() {
    let scratch = project(
        "run_boxed_git",
        &[
            (
                "project/git.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 console.log((await spawn.program('git').out(['config', '--global', \
                 'user.name'])).stdout.trim());\n",
            ),
            (
                "project/cat.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 const cat = await spawn.program('cat').out(['../home/.gitconfig']);\n\
                 console.log(cat.code, cat.stderr.includes('Permission denied'));\n",
            ),
        ],
    );
    let dir = scratch.0.join("project");
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &dir,
        &["run", "--allow-run=git", "git.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "boxed\n"), "{stderr}");
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &dir,
        &["run", "--allow-run=cat", "cat.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "1 true\n"), "{stderr}");
}

/// A tree whose `bin` holds a rustup layout, its homes moved by
/// `CARGO_HOME` and `RUSTUP_HOME` rather than in the home directory: a
/// `cargo` that links to a `rustup`, both shell scripts, which runs its
/// toolchain's, which says what it was passed and what it can read.
fn rustup_tree(name: &str, main: &str) -> Scratch {
    let scratch = project(
        name,
        &[
            ("project/main.mjs", main),
            (
                "bin/rustup",
                "#!/bin/sh\nexec \"$RUSTUP_HOME/toolchains/t/bin/cargo\"\n",
            ),
            ("rustup/settings.toml", "settings"),
            (
                "rustup/toolchains/t/bin/cargo",
                "#!/bin/sh\ncat \"$RUSTUP_HOME/settings.toml\" \"$CARGO_HOME/registry/x\" \
                 \"$CARGO_HOME/config\"\necho \" $CARGO_TARGET_DIR $RUSTUP_TOOLCHAIN \
                 [$CARGO_REGISTRY_TOKEN]\"\n",
            ),
            ("cargo/registry/x", " registry"),
            ("cargo/config", " config"),
        ],
    );
    for program in ["bin/rustup", "rustup/toolchains/t/bin/cargo"] {
        scratch.make_executable(program);
    }
    std::os::unix::fs::symlink("rustup", scratch.0.join("bin/cargo")).unwrap();
    scratch
}

/// `fgro` with `args` in `scratch`'s project, its [`rustup_tree`] first on
/// `PATH` and named by the variables.
fn with_rustup(scratch: &Scratch, args: &[&str]) -> Command {
    let mut command = in_scratch(scratch, &scratch.0.join("project"), args);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.join("bin")).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    command
        .env("PATH", path)
        .env("CARGO_HOME", scratch.0.join("cargo"))
        .env("CARGO_TARGET_DIR", "out")
        .env("CARGO_REGISTRY_TOKEN", "token")
        .env("RUSTUP_HOME", scratch.0.join("rustup"))
        .env("RUSTUP_TOOLCHAIN", "t")
        .env("GIT_DIR", "planted");
    command
}

/// `pass_env` names cargo's, rustup's, and git's own variables with no
/// `--allow-run-env=`, in the box and in none, and the box reads the homes
/// the variables name; never a registry token, by name or by `CARGO_*`,
/// nor one program's variables for another.
#[test]
fn cargo_rustup_and_git_take_their_variables_with_no_flag() {
    let scratch = rustup_tree(
        "run_boxed_needs_env",
        "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
         const cargo = spawn.program('cargo', {pass_env: ['CARGO_HOME', 'CARGO_TARGET_DIR', \
         'RUSTUP_HOME', 'RUSTUP_TOOLCHAIN']});\n\
         const {stdout, stderr} = await cargo.out([]);\n\
         console.log(stdout.trim() + stderr);\n\
         const git = spawn.program('git', {pass_env: ['GIT_*', 'XDG_CONFIG_HOME', 'SUDO_UID']});\n\
         console.log((await git.out(['rev-parse', '--git-dir'])).stderr.trim());\n\
         for (const [name, pass] of [['cargo', 'CARGO_REGISTRY_TOKEN'], ['cargo', 'CARGO_*'], \
         ['cargo', 'GIT_DIR'], ['git', 'CARGO_HOME']]) {\n\
         \ttry {\n\t\tspawn.program(name, {pass_env: [pass]});\n\t\tconsole.log('passed');\n\
         \t} catch (error) {\n\t\tconsole.log(error.cause?.message ?? error.cause);\n\t}\n}\n",
    );
    let (code, stdout, stderr) = run(with_rustup(
        &scratch,
        &["run", "--allow-run=cargo,git", "main.mjs"],
    ));
    let refused = |name: &str, pass: &str| {
        format!(
            "{name} isn't granted {pass} to be passed: --allow-run-env names what a program may \
             be passed"
        )
    };
    assert_eq!(
        (code, stdout.as_str()),
        (
            Some(1),
            format!(
                "settings registry config out t []\nfatal: not a git repository: 'planted'\n\
                 {}\n{}; CARGO_HOME and CARGO_TARGET_DIR pass with no flag\n{}\n{}\n",
                refused("cargo", "CARGO_REGISTRY_TOKEN"),
                refused("cargo", "CARGO_*"),
                refused("cargo", "GIT_DIR"),
                refused("git", "CARGO_HOME"),
            )
            .as_str()
        ),
        "{stderr}"
    );
}

/// A config of cargo's that isn't a regular file refuses a run that may
/// start cargo before anything runs, never waited on, and no other run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_fifo_at_cargo_s_config_refuses_a_run_granting_cargo() {
    let scratch = rustup_tree("run_boxed_needs_fifo", "console.log('ran');\n");
    let config = scratch.0.join(".cargo/config");
    std::fs::create_dir(config.parent().unwrap()).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&config)
            .status()
            .unwrap()
            .success()
    );
    let (code, stdout, stderr) = run(with_rustup(
        &scratch,
        &["run", "--allow-run=cargo", "main.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: the kernel box can't read what cargo reads outside the project: {} isn't a \
             regular file. A run granted cargo is refused, since cargo could skip the file without \
             a word: replace or remove it\n",
            config.display()
        )
    );
    let (code, stdout, stderr) = run(with_rustup(
        &scratch,
        &["run", "--allow-run=git", "main.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "ran\n"), "{stderr}");
}

/// A repository holding the project in a directory of its own picks nothing
/// the box reads by a link it commits above the project: each refuses the
/// run before it starts, a run granting neither cargo nor rustup aside, and
/// the same file in its place runs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_repository_s_links_above_the_project_never_choose_what_the_box_reads() {
    let scratch = rustup_tree("run_boxed_needs_above", "");
    let write = |path: &str, text: &str| {
        let path = scratch.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("home/.cargo/credentials.toml", "planted token");
    write("home/.ssh/id_ed25519", "planted key");
    write("home/work/mono/.cargo/.keep", "");
    write("home/work/mono/pkg/package.json", "{\"name\": \"pkg\"}\n");
    write(
        "home/work/mono/pkg/main.mjs",
        "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
         for (const path of ['../.cargo/config', '../rust-toolchain']) {\n\
         \tconst read = await spawn.program('cat').out([path]);\n\
         \tconsole.log(path + ': ' + read.stdout);\n}\n",
    );
    let mono = scratch.0.join("home/work/mono");
    let in_pkg = |programs: &str| {
        let mut command = with_rustup(&scratch, &["run", programs, "main.mjs"]);
        command.current_dir(mono.join("pkg"));
        run(command)
    };
    for (link, target, name, granted) in [
        (
            ".cargo/config",
            "../../../.cargo/credentials.toml",
            "cargo",
            "cargo",
        ),
        (
            "rust-toolchain",
            "../../.ssh/id_ed25519",
            "rustup",
            "a program of rustup's",
        ),
    ] {
        let path = mono.join(link);
        std::os::unix::fs::symlink(target, &path).unwrap();
        assert!(path.exists(), "{link} leads nowhere");
        let (code, stdout, stderr) = in_pkg("--allow-run=cargo,cat");
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
        assert_eq!(
            stderr,
            format!(
                "error: the kernel box can't read what {name} reads outside the project: {} links \
                 out of the directory above the project that holds it. A run granted {granted} is \
                 refused, since {name} could skip the file without a word: put the file itself \
                 there\n",
                path.display()
            )
        );
        // a run granting neither reads neither
        let (code, stdout, stderr) = in_pkg("--allow-run=cat");
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), "../.cargo/config: \n../rust-toolchain: \n"),
            "{stderr}"
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, name).unwrap();
    }
    let (code, stdout, stderr) = in_pkg("--allow-run=cargo,cat");
    assert_eq!(
        (code, stdout.as_str()),
        (
            Some(0),
            "../.cargo/config: cargo\n../rust-toolchain: rustup\n"
        ),
        "{stderr}"
    );
}

/// Git granted runs where gro was given `GIT_CONFIG_GLOBAL` or
/// `XDG_CONFIG_HOME` and git isn't: git then reads its default home files,
/// `~/.gitconfig` and `~/.config/git/ignore`, which the box reads too, so
/// `git config --list` reads the default config and `git status` runs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn git_runs_with_either_variable_set_in_gro_s_environment() {
    let scratch = project(
        "run_boxed_git_variables",
        &[
            (
                "project/git.mjs",
                "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 const git = spawn.program('git');\n\
                 const list = await git.out(['config', '--list']);\n\
                 const status = await git.out(['status', '--porcelain']);\n\
                 console.log(list.code, list.stdout.includes('user.name=boxed'), status.code);\n",
            ),
            ("home/.config/git/ignore", "ignored\n"),
            (
                "global/config",
                "[user]\n\temail = global@example.invalid\n",
            ),
            ("xdg/git/config", "[user]\n\temail = xdg@example.invalid\n"),
        ],
    );
    let dir = scratch.0.join("project");
    let mut init = Command::new("git");
    init.args(["init", "-q"]);
    in_env(&mut init, &scratch, &dir);
    assert!(init.status().unwrap().success());
    for (name, value) in [
        ("GIT_CONFIG_GLOBAL", "global/config"),
        ("XDG_CONFIG_HOME", "xdg"),
    ] {
        let mut command = in_scratch(&scratch, &dir, &["run", "--allow-run=git", "git.mjs"]);
        command.env(name, scratch.0.join(value));
        let (code, stdout, stderr) = run(command);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), "0 true 0\n"),
            "{name}: {stderr}"
        );
    }
}

/// A run that starts no program stays in the host's network, saying
/// nothing; one that may start one takes a namespace of its own where the
/// host allows it, saying nothing, and otherwise stays in the host's
/// network, saying only that. So does one a flag grants `/proc`, where the host
/// makes it a process list.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn only_a_run_that_may_start_a_program_or_is_granted_proc_takes_a_network_namespace() {
    let scratch = project(
        "run_boxed_network",
        &[(
            "project/wait.mjs",
            "import {pid} from '@fuzdev/gro/pid.ts';\nconsole.log(pid);\n\
             await new Promise((resolve) => setTimeout(resolve, 3000));\n",
        )],
    );
    // a process the box marks not dumpable keeps its namespace links from
    // others, so its network is told by the interfaces it sees
    let interfaces = |pid: &str| {
        let mut names: Vec<String> = std::fs::read_to_string(format!("/proc/{pid}/net/dev"))
            .unwrap()
            .lines()
            .skip(2)
            .filter_map(|line| line.split(':').next())
            .map(|name| name.trim().to_owned())
            .collect();
        names.sort();
        names
    };
    let own = interfaces("self");
    let mut runs = vec![
        (&["run", "wait.mjs"][..], true),
        (
            &["run", "--allow-run=true", "wait.mjs"],
            !support::run_takes_a_network_namespace(),
        ),
    ];
    if support::needs_a_process_list("the network of a run granted /proc") {
        runs.push((&["run", "--allow-read=/proc", "wait.mjs"], false));
    }
    for (args, own_network) in runs {
        let mut command = in_scratch(&scratch, &scratch.0.join("project"), args);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = KillOnDrop(command.spawn().unwrap());
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        // the run's own process, by its id here
        let run = support::pid_here(child.id(), line.trim_end().parse().unwrap());
        let network = interfaces(&run.to_string());
        assert_eq!(network == own, own_network, "{args:?}");
        let status = support::wait_bounded("the run", &mut child);
        assert!(status.success(), "{args:?}");
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
        if args.len() == 2 {
            assert_eq!(stderr, "", "{args:?}");
        } else {
            assert_eq!(support::past_network_note(&stderr), "", "{args:?}");
        }
    }
}

/// Makes a new root of a small filesystem at `root`, with each directory of the
/// machine's in it and a `package.json`, and runs its arguments there, in a private
/// mount namespace. No one else may write it, as a project's root may not be written.
const AT_A_ROOT: &str = r#"set -e
mount -t tmpfs -o mode=755 none root
for entry in /*; do
  if [ -L "$entry" ]; then
    cp -P "$entry" root/
  elif [ -d "$entry" ]; then
    mkdir "root$entry"
    mount --rbind "$entry" "root$entry"
  fi
done
echo '{"name": "slash"}' > root/package.json
cp waits.mjs root/
mkdir root/.old
cd root
PATH="$PATH:/usr/sbin:/sbin" pivot_root . .old
umount -l /.old
cd /
exec "$@"
"#;

/// A run in a project whose root is `/`, which holds `/proc`, has a process list of
/// its own though it starts no program and no flag names a directory: its box reads the
/// project's root whole. It's told no home directory, since a root that holds one is
/// refused.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_at_the_filesystem_s_root_has_a_process_list_of_its_own() {
    if !support::needs_a_process_list(
        "a_run_at_the_filesystem_s_root_has_a_process_list_of_its_own",
    ) {
        return;
    }
    let scratch = project(
        "run_boxed_slash",
        &[
            ("root/.keep", ""),
            (
                "waits.mjs",
                "console.log('ran');\nawait new Promise((resolve) => setTimeout(resolve, 60_000));\n",
            ),
        ],
    );
    let mut wrapper = Command::new("unshare");
    wrapper.args(["-Urm", "sh", "-c", AT_A_ROOT, "sh"]);
    let mut command = support::wrapped_fgro_command(wrapper, &["run", "/waits.mjs"]);
    in_env(&mut command, &scratch, &scratch.0);
    command
        .env_remove("HOME")
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = KillOnDrop(command.spawn().unwrap());
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line, "ran\n");
    assert_ne!(support::the_run(child.id()), child.id());
}

/// Where the machine refuses a run a process list of its own, one in a project whose
/// root is `/` is refused a host before its code, though it starts no program: its own
/// code reads the machine's `/proc`. Granted no host it runs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_host_at_the_filesystem_s_root_needs_a_process_list() {
    if support::host_namespace_probe() != "entered" {
        println!("not run: no namespace to put a root in");
        return;
    }
    let scratch = project(
        "run_boxed_slash_host",
        &[("root/.keep", ""), ("waits.mjs", "console.log('ran');\n")],
    );
    for refusing in [
        support::refusing_namespaces(),
        support::refusing_a_process_list(),
    ] {
        let run_at_root = |args: &[&str]| {
            let mut wrapper = Command::new("unshare");
            wrapper
                .args(["-Urm", "sh", "-c", AT_A_ROOT, "sh"])
                .arg(refusing.get_program())
                .args(refusing.get_args());
            let mut command = support::wrapped_fgro_command(wrapper, args);
            in_env(&mut command, &scratch, &scratch.0);
            command.env_remove("HOME");
            run(command)
        };
        let (code, stdout, stderr) = run_at_root(&["run", "/waits.mjs"]);
        assert_eq!((code, &*stdout), (Some(0), "ran\n"), "{stderr}");
        let (code, stdout, stderr) = run_at_root(&["run", "--allow-net=localhost", "/waits.mjs"]);
        assert_eq!((code, &*stdout), (Some(2), ""), "{stderr}");
        // the cause is the filter's
        let refusal = stderr.strip_prefix(
            "error: --allow-net in a project whose root is / needs a process list of the run's \
             own, and this machine refuses one (",
        );
        assert!(
            refusal.is_some_and(|refusal| refusal.ends_with(
                "): the run's own code could read the command line of every process you can see, \
                 for the run to send. Move the entry into a project of its own (a directory with \
                 its own package.json), have this machine allow the list, or pass -A, which runs \
                 it in no box\n"
            ) && refusal.lines().count() == 1),
            "{stderr}"
        );
    }
}

/// Prints what the run finds at `/proc` of itself, of the list's first process, and
/// of the process outside it whose id is its argument, by a handle on the directory
/// its second names.
const READS_PROC: &str = "import {args} from '@fuzdev/gro/args.ts';
import {fs} from '@fuzdev/gro/fs.ts';
const [outside, granted, prefix] = args;
const dir = await fs.open_dir(granted);
const tried = async (path) => {
\ttry {
\t\treturn (await dir.read_text(path)).length > 0;
\t} catch (error) {
\t\treturn error.kind;
\t}
};
const itself = await tried(`${prefix}self/cmdline`);
const first = await tried(`${prefix}1/cmdline`);
const other = await tried(`${prefix}${outside}/cmdline`);
let listed = 'unlisted';
if (prefix === '') {
\tlisted = 0;
\tfor await (const {name} of dir.list()) if (/^[0-9]+$/.test(name)) listed++;
}
console.log(itself, first, other, listed);
";

/// `--allow-read=/proc`, or of a directory holding it, shows a run that starts no
/// program its own processes: itself and its list's first, and none outside it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_proc_grant_shows_a_run_its_own_processes() {
    if !support::run_takes_a_proc_grant("a_proc_grant_shows_a_run_its_own_processes") {
        return;
    }
    let scratch = project("run_boxed_proc_grant", &[("project/main.mjs", READS_PROC)]);
    let dir = scratch.0.join("project");
    let outside = std::process::id().to_string();
    for (grant, granted, prefix, found) in [
        ("--allow-read=/proc", "/proc", "", "true true not_found 2\n"),
        (
            "--allow-read=/",
            "/",
            "proc/",
            "true true not_found unlisted\n",
        ),
    ] {
        let args = ["run", grant, "main.mjs", &outside, granted, prefix];
        let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &args));
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), found),
            "{grant}: {stderr}"
        );
        assert_eq!(stderr, "", "{grant}");
    }
    // a directory in it is the run's own too, so another process's isn't there
    let theirs = format!("--allow-read=/proc/{outside}");
    let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &["run", &theirs, "main.mjs"]));
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(stderr.contains(&format!("/proc/{outside}")), "{stderr}");
}

/// Where the machine refuses a run a process list of its own, a grant that reaches
/// `/proc` refuses the run before its code, and `-A` reads the machine's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_proc_grant_is_refused_where_the_run_has_no_process_list() {
    let scratch = project(
        "run_boxed_proc_refused",
        &[("project/main.mjs", READS_PROC)],
    );
    let dir = scratch.0.join("project");
    std::os::unix::fs::symlink("/proc", dir.join("link")).unwrap();
    let outside = std::process::id().to_string();
    let refusing = |grants: &[&str]| {
        let args = [&["run"], grants, &["main.mjs", &outside, "/proc", ""]].concat();
        let mut command = support::wrapped_fgro_command(support::refusing_namespaces(), &args);
        in_env(&mut command, &scratch, &dir);
        run(command)
    };
    for (grants, named, note) in [
        (&["--allow-read=/proc"][..], "--allow-read=/proc", ""),
        (
            &["--allow-read=/proc/self"],
            "--allow-read=/proc/self",
            "note",
        ),
        (&["--allow-read=/"], "--allow-read=/", ""),
        (&["--allow-write=/proc"], "--allow-write=/proc", ""),
        (&["--allow-run-in=/proc"], "--allow-run-in=/proc", ""),
        (&["--allow-read=link"], "--allow-read=link", "note"),
        (
            &["--allow-run=true", "--allow-run-write=true:/proc"],
            "--allow-run-write=true:/proc",
            "",
        ),
    ] {
        let (code, stdout, stderr) = refusing(grants);
        assert_eq!(
            (code, stdout.as_str()),
            (Some(2), ""),
            "{grants:?}: {stderr}"
        );
        // a grant through a symlink says where it leads first
        let refusal: Vec<&str> = stderr
            .lines()
            .filter(|line| note.is_empty() || !line.starts_with("note: "))
            .collect();
        // the cause is the filter's, or the machine's own where it's told before
        let start = format!(
            "error: {named} reaches /proc, which needs a process list of the run's own, and this \
             machine refuses one ("
        );
        assert_eq!(refusal.len(), 1, "{grants:?}: {stderr}");
        let refusal = refusal[0];
        assert!(refusal.starts_with(&start), "{grants:?}: {stderr}");
        assert!(
            refusal.ends_with("): -A runs it in no box, where /proc is the machine's"),
            "{grants:?}: {stderr}"
        );
    }
    // one that reaches none runs, silent since it starts no program
    let (code, stdout, stderr) = refusing(&["--allow-read=/usr"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(!stderr.contains("note: "), "{stderr}");
    let (code, stdout, stderr) = refusing(&["-A"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.starts_with("true true true "), "{stdout}");
}

/// `fgro` with `args` in `dir` as [`in_scratch`] sets it up, with the tests'
/// own way to run a plain build in no box removed (`GRO_TEST_UNBOXED`), so
/// what the build does for a user shows.
fn as_a_user(scratch: &Scratch, dir: &Path, args: &[&str]) -> Command {
    let mut command = in_scratch(scratch, dir, args);
    command.env_remove(GRO_TEST_UNBOXED);
    command
}

/// How a build with no snapshot refuses `gro run`, naming the variable that
/// lets it run in no box.
fn no_snapshot_refusal() -> String {
    format!(
        "error: {BINARY_NAME} run refuses to run in no kernel box, where only the runtime's own \
         checks hold its grants, unless GRO_FALLBACK=all: this build has no startup snapshot \
         (cargo xtask build makes one)\n"
    )
}

/// A build with no snapshot runs `gro run` in no box under
/// `GRO_FALLBACK=all`, after a note saying so, its programs' clause where it
/// may start one; the strict mode refuses it, unset or
/// `GRO_FALLBACK=command`, naming the variable.
#[test]
#[cfg_attr(
    feature = "snapshot",
    ignore = "a plain build's own: the snapshot build runs in its box"
)]
fn a_build_with_no_snapshot_runs_in_no_box_saying_so() {
    let scratch = project(
        "run_boxed_plain",
        &[("project/main.mjs", "console.log('ran');\n")],
    );
    let dir = scratch.0.join("project");
    let note = format!(
        "note: {BINARY_NAME} run runs in no kernel box, since this build has no startup snapshot \
         (cargo xtask build makes one), so only the runtime's own checks hold its grants"
    );
    let spawning = format!(
        "{note}, and the programs it starts run in no box of their own, writing wherever you can"
    );
    for (args, note) in [
        (&["run", "main.mjs"][..], note),
        (&["run", "--allow-run=true", "main.mjs"], spawning),
    ] {
        let mut command = as_a_user(&scratch, &dir, args);
        command.env("GRO_FALLBACK", "all");
        assert_eq!(
            run(command),
            (Some(0), "ran\n".to_owned(), format!("{note}\n")),
            "{args:?}"
        );
    }
    for policy in [None, Some("command")] {
        let mut command = as_a_user(&scratch, &dir, &["run", "main.mjs"]);
        command.envs(policy.map(|policy| ("GRO_FALLBACK", policy)));
        assert_eq!(
            run(command),
            (Some(2), String::new(), no_snapshot_refusal()),
            "{policy:?}"
        );
    }
}

/// `GRO_TEST_UNBOXED=1`, the tests' own way in, runs a plain build's
/// `gro run` in no box with no note, whether or not it may start a program,
/// and any other value is as unset, so the run is refused. It changes
/// nothing else: a `GRO_FALLBACK` naming no policy is still refused.
#[test]
#[cfg_attr(
    feature = "snapshot",
    ignore = "a plain build's own: the snapshot build doesn't read the variable"
)]
fn a_build_with_no_snapshot_runs_silently_in_no_box_for_a_test() {
    let scratch = project(
        "run_boxed_plain_test",
        &[("project/main.mjs", "console.log('ran');\n")],
    );
    let dir = scratch.0.join("project");
    for args in [
        &["run", "main.mjs"][..],
        &["run", "--allow-run=true", "main.mjs"],
    ] {
        let mut command = in_scratch(&scratch, &dir, args);
        command.env(GRO_TEST_UNBOXED, "1");
        assert_eq!(
            run(command),
            (Some(0), "ran\n".to_owned(), String::new()),
            "{args:?}"
        );
    }
    for value in ["", "0", "11", " 1", "true", "all"] {
        let mut command = in_scratch(&scratch, &dir, &["run", "main.mjs"]);
        command.env(GRO_TEST_UNBOXED, value);
        assert_eq!(
            run(command),
            (Some(2), String::new(), no_snapshot_refusal()),
            "{value:?}"
        );
    }
    let mut command = in_scratch(&scratch, &dir, &["run", "main.mjs"]);
    command
        .env(GRO_TEST_UNBOXED, "1")
        .env("GRO_FALLBACK", "Command");
    assert_eq!(
        run(command),
        (
            Some(2),
            String::new(),
            "error: GRO_FALLBACK is \"Command\", and it takes all or command\n".to_owned()
        )
    );
}

/// The snapshot build, the one that ships, doesn't read
/// `GRO_TEST_UNBOXED`, the plain build's way in for a test: with it set a run
/// goes up in its box, where a program it starts can't read the home
/// directory, and below the kernel's floor is refused; and the binary
/// doesn't hold its name.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_snapshot_build_has_no_way_in_for_a_test() {
    let scratch = project(
        "run_boxed_no_test_way_in",
        &[(
            "project/main.mjs",
            "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const cat = await spawn.program('cat').out([`${fs.project.path}/../home/secret.txt`]);
console.log(cat.code, cat.stdout, cat.stderr.includes('Permission denied'));
",
        )],
    );
    let dir = scratch.0.join("project");
    let args = ["run", "--allow-run=cat", "main.mjs"];
    let mut command = in_scratch(&scratch, &dir, &args);
    command.env(GRO_TEST_UNBOXED, "1");
    let (code, stdout, stderr) = run(command);
    assert_eq!((code, stdout.as_str()), (Some(0), "1  true\n"), "{stderr}");
    let command = support::seccomp_refusing(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS);
    let mut command = support::wrapped_fgro_command(command, &args);
    in_env(&mut command, &scratch, &dir);
    command.env(GRO_TEST_UNBOXED, "1");
    let (code, stdout, stderr) = run(command);
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(
        stderr.contains("refuses to run in no kernel box"),
        "{stderr}"
    );
    let binary = std::fs::read(support::FGRO).unwrap();
    assert!(
        !binary
            .windows(GRO_TEST_UNBOXED.len())
            .any(|bytes| bytes == GRO_TEST_UNBOXED.as_bytes()),
        "{} holds the name {GRO_TEST_UNBOXED}",
        support::FGRO
    );
}

/// What a run refused, then why that fails it, as stderr ends.
const REFUSALS_FAIL: &str =
    "error: a refusal fails the run, whether or not the program caught it\n";

/// The listed refusal of an `import()` of `module`, outside an entry in no
/// project's import graph, as `gro run` prints it.
fn outside_graph(module: &Path) -> String {
    format!(
        "error: import() refused: cannot load {}: the entry is in no project, so the run \
         loads only the modules its imports name by a string literal, read before it started, \
         and this isn't one. Fix: add --allow-read= naming its directory\n",
        file_url(module)
    )
}

/// Why an entry whose walk for a project root stopped at `stop`, a
/// world-writable directory, is in no project, as a hint says it.
fn no_project(stop: &Path) -> String {
    format!(
        "the search for a package.json at or above the entry stopped at {}, which is \
         world-writable, so nothing in it or above it is read. When the project's package.json \
         is in it or above it, remove that directory's other-write bit (chmod o-w)",
        stop.display()
    )
}

/// The hint for a module outside the import graph of an entry in no
/// project whose directory is `dir`, the walk above it stopped at `stop`,
/// the read flag naming it as `flag`.
fn graph_hint(dir: &Path, stop: &Path, flag: &str) -> String {
    format!(
        "hint: {} is in no project: {}. The run loads only the import graph it read before it \
         started: add {} to load from disk in the entry's directory\n{GRANT_FLAGS_GO}",
        dir.display(),
        no_project(stop),
        shell_word(&format!("--allow-read={flag}"))
    )
}

/// An entry in no project loads the modules its imports name as string
/// literals, read before the box: a static import, a re-export's module, one
/// whose every specifier is a type (which the strip keeps), and a literal
/// `import()`, while an import only of types names a missing file freely
/// and `import.meta.resolve` reads nothing; an `import()` of a name built at
/// run time is refused, failing the run though caught, hinting the read flag
/// (`.` from the directory, else its path), which loads it, as `-A` does, and
/// as a run in no box below the floor refuses it too. A module only an
/// import of types names isn't read, so an `import()` of it is refused.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_loads_only_its_import_graph() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_graph",
        &[
            (
                "loose/x.ts",
                "import {lib} from './lib.ts';\nimport type {Nope} from './missing.ts';\n\
                 import {type Spec} from './spec.ts';\nexport {deep} from './sub/deep.mjs';\n\
                 import {deep} from './sub/deep.mjs';\nconsole.log('static', lib, deep);\n\
                 const dyn = await import('./dyn.ts');\nconsole.log('literal', dyn.dyn);\n\
                 console.log('resolve', import.meta.resolve('./unreached.ts').endsWith('.ts'));\n\
                 try { await import(['./unreached', '.ts'].join('')); console.log('computed ok'); \
                 } catch { console.log('computed refused'); }\n",
            ),
            ("loose/lib.ts", "export const lib = 'lib';\n"),
            (
                "loose/spec.ts",
                "console.log('spec ran');\nexport type Spec = 1;\n",
            ),
            ("loose/sub/deep.mjs", "export const deep = 'deep';\n"),
            ("loose/dyn.ts", "export const dyn = 'dyn';\n"),
            ("loose/unreached.ts", "console.log('unreached ran');\n"),
            (
                "loose/t.ts",
                "import type {T} from './types.ts';\n\
                 try { await import(['./types', '.ts'].join('')); console.log('types loaded'); \
                 } catch { console.log('types refused'); }\n",
            ),
            ("loose/types.ts", "export type T = 1;\n"),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let loose = scratch.0.join("loose");
    let ran = "spec ran\nstatic lib deep\nliteral dyn\nresolve true\n";
    let refused = format!(
        "{}{REFUSALS_FAIL}{}",
        outside_graph(&loose.join("unreached.ts")),
        graph_hint(&loose, scratch.walk_stop(), ".")
    );
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "x.ts"]));
    assert_eq!(
        (code, stdout, stderr),
        (Some(1), format!("{ran}computed refused\n"), refused.clone())
    );
    let (code, _, stderr) = run(in_scratch(&scratch, &scratch.0, &["run", "loose/x.ts"]));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.ends_with(&graph_hint(
            &loose,
            scratch.walk_stop(),
            &loose.display().to_string()
        )),
        "{stderr}"
    );
    for flags in [&["--allow-read=."][..], &["-A"]] {
        let args = [&["run"], flags, &["x.ts"]].concat();
        let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &args));
        assert_eq!(
            (code, stdout),
            (Some(0), format!("{ran}unreached ran\ncomputed ok\n")),
            "{flags:?} {stderr}"
        );
    }
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "t.ts"]));
    assert_eq!(
        (code, stdout.as_str()),
        (Some(1), "types refused\n"),
        "{stderr}"
    );
    // below the floor, in no box under `GRO_FALLBACK=all`, the run's loader
    // refuses it all the same
    let command = support::seccomp_refusing(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS);
    let mut command = support::wrapped_fgro_command(command, &["run", "x.ts"]);
    in_env(&mut command, &scratch, &loose);
    command.env("GRO_FALLBACK", "all");
    let (code, stdout, stderr) = run(command);
    assert_eq!(
        (code, stdout),
        (Some(1), format!("{ran}computed refused\n")),
        "{stderr}"
    );
    assert!(
        stderr.starts_with(&format!(
            "note: {BINARY_NAME} run runs in no kernel box here"
        )) && stderr.ends_with(&refused),
        "{stderr}"
    );
}

/// An entry in no project imports a JSON module only from a directory
/// `--allow-read=` names: the walk before the box never reads one, though a
/// string literal names it under the entry's directory, so without the flag
/// the import is refused, the run failing with the read flag's hint, and
/// with it the module loads from disk inside the box.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_imports_json_only_from_a_flag_s_directory() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_json",
        &[
            (
                "loose/x.mjs",
                "import data from './data.json' with { type: 'json' };
console.log(data.a);
",
            ),
            ("loose/data.json", "{\"a\": \"read\"}\n"),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let loose = scratch.0.join("loose");
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "x.mjs"]));
    assert_eq!((code, stdout.as_str()), (Some(1), ""), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: cannot load {}: the entry is in no project, so the run loads a JSON module \
             only from a directory --allow-read= names. Fix: add --allow-read= naming its \
             directory\n",
            file_url(&loose.join("data.json"))
        )),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(&graph_hint(&loose, scratch.walk_stop(), ".")),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &loose,
        &["run", "--allow-read=.", "x.mjs"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(0), "read\n"), "{stderr}");
}

/// An entry in no project's loader serves each module the bytes read
/// before the box: one rewritten in place since runs as it was read, and
/// one replaced by a rename since isn't loaded.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_runs_the_modules_as_read_before_the_box() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_graph_changed",
        &[
            (
                "loose/x.ts",
                "import {fs} from '@fuzdev/gro/fs.ts';\n\
                 const sub = await fs.open_dir(`${import.meta.dirname}/sub`);\n\
                 await sub.write('inplace.ts', \"console.log('rewritten');\\n\");\n\
                 await sub.rename('fresh.ts', 'renamed.ts');\n\
                 await import('./sub/inplace.ts');\n\
                 try { await import('./sub/renamed.ts'); } catch (error) { \
                 console.log(String(error)); }\n",
            ),
            ("loose/sub/inplace.ts", "console.log('as read');\n"),
            ("loose/sub/renamed.ts", "console.log('renamed as read');\n"),
            ("loose/sub/fresh.ts", "console.log('fresh');\n"),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let loose = scratch.0.join("loose");
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &loose,
        &["run", "--allow-write=.", "x.ts"],
    ));
    assert_eq!(
        (code, stdout),
        (
            Some(0),
            format!(
                "as read\nTypeError: cannot load {}: the file at its path isn't the one \
                 the run read before it started, so it isn't loaded\n",
                file_url(&loose.join("sub/renamed.ts"))
            )
        ),
        "{stderr}"
    );
}

/// Beside an entry in no project, whose modules, a project nested in its
/// directory and that project's packages included, the run reads before
/// the box goes up and only beneath that directory or one `--allow-read=`
/// names, neither the run nor a program it starts reads a `node_modules`, a
/// symlink to another checkout's included, which the box neither notes nor
/// refuses whatever it leads to.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_reads_no_node_modules() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_graph_modules",
        &[
            (
                "loose/x.mjs",
                "import {fs} from '@fuzdev/gro/fs.ts';\nimport {spawn} from '@fuzdev/gro/spawn.ts';\n\
                 const cat = await spawn.program('cat').out(['node_modules/pkg/secret.txt']);\n\
                 let realm = 'read';\n\
                 try { await (await fs.open_dir(`${import.meta.dirname}/node_modules`))\
                 .read_text('pkg/secret.txt'); } catch { realm = 'refused'; }\n\
                 console.log(JSON.stringify([cat.code, cat.stdout, realm]));\n",
            ),
            ("other/package.json", "{\"name\": \"other\"}\n"),
            ("other/node_modules/pkg/secret.txt", "secret"),
            ("odd/x.mjs", "console.log('ran');\n"),
            ("odd/target/.keep", ""),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    std::os::unix::fs::symlink(
        "../other/node_modules",
        scratch.0.join("loose/node_modules"),
    )
    .unwrap();
    std::os::unix::fs::symlink("target", scratch.0.join("odd/node_modules")).unwrap();
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("loose"),
        &["run", "--allow-run=cat", "x.mjs"],
    ));
    // the realm's refusal fails the run, and the box notes nothing but,
    // where the host refuses the run a network namespace, that it does
    assert_eq!(
        (code, stdout.as_str()),
        (Some(1), "[1,\"\",\"refused\"]\n"),
        "{stderr}"
    );
    assert!(
        support::past_network_note(&stderr).starts_with("error: fs refused a read: "),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &scratch.0.join("odd"),
        &["run", "x.mjs"],
    ));
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (Some(0), "ran\n", "")
    );
}

/// A JS module tsv can't parse to read its imports, past its depth limits,
/// isn't loaded, naming the read flag, which loads it from disk; a
/// symlinked sibling, a hashbang, and a byte order mark load as read, from
/// a working directory reached through a symlink too, whose hint is `.`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_s_graph_reads_what_v8_runs() {
    let deep = format!(
        "export const d = {}1{};\n",
        "[".repeat(300),
        "]".repeat(300)
    );
    let scratch = Scratch::in_system_temp(
        "run_boxed_graph_parse",
        &[
            (
                "loose/x.mjs",
                "#!/usr/bin/env fgro\nimport {lib} from './link.mjs';\nimport './bom.mjs';\n\
                 console.log('lib', lib);\nawait import('./deep.mjs');\nconsole.log('deep');\n",
            ),
            ("loose/lib.mjs", "export const lib = 'lib';\n"),
            ("loose/bom.mjs", "\u{feff}console.log('bom');\n"),
            ("loose/deep.mjs", &deep),
            ("home/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let loose = scratch.0.join("loose");
    std::os::unix::fs::symlink("lib.mjs", loose.join("link.mjs")).unwrap();
    std::os::unix::fs::symlink("loose", scratch.0.join("alias")).unwrap();
    let alias = scratch.0.join("alias");
    let (code, stdout, stderr) = run(in_scratch(&scratch, &alias, &["run", "x.mjs"]));
    assert_eq!(
        (code, stdout.as_str()),
        (Some(1), "bom\nlib lib\n"),
        "{stderr}"
    );
    assert!(
        stderr.starts_with(&format!(
            "error: Uncaught (in promise) TypeError: cannot parse the JS for its imports: \
             Nesting exceeds tsv's depth limit of 256 wire levels. Fix: add --allow-read= naming \
             the entry's directory, which loads it and what it imports from disk without that \
             parse\n    at {}:1:",
            frame_url(&loose.join("deep.mjs"))
        )) && stderr.ends_with(&graph_hint(&loose, scratch.walk_stop(), ".")),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(
        &scratch,
        &alias,
        &["run", "--allow-read=.", "x.mjs"],
    ));
    assert_eq!(
        (code, stdout.as_str()),
        (Some(0), "bom\nlib lib\ndeep\n"),
        "{stderr}"
    );
}

/// An entry in no project reads nothing outside its directory before the
/// box: a package a project nested there links from outside, by the
/// package's own directory or by its `node_modules`, is refused as the box
/// refuses a read, hinting no flag for the entry's directory, and loads
/// once `--allow-read=` names the directory it lies in; a linked package
/// whose `package.json` links back into the entry's directory is refused
/// at its module; a package installed beneath the entry's directory loads.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_reads_no_package_linked_from_outside_its_directory() {
    let nested = |dir: &str| {
        [
            (
                format!("loose/{dir}.ts"),
                format!("import './{dir}/a.ts';\n"),
            ),
            (
                format!("loose/{dir}/package.json"),
                format!("{{\"name\": \"{dir}\", \"type\": \"module\"}}\n"),
            ),
            (
                format!("loose/{dir}/a.ts"),
                "import {foo} from 'foo';\nconsole.log(foo);\n".to_owned(),
            ),
        ]
    };
    let package = |dir: &str, value: &str| {
        [
            (
                format!("{dir}/foo/package.json"),
                "{\"name\": \"foo\", \"type\": \"module\", \"exports\": \"./index.js\"}\n"
                    .to_owned(),
            ),
            (
                format!("{dir}/foo/index.js"),
                format!("export const foo = '{value}';\n"),
            ),
        ]
    };
    let files: Vec<(String, String)> = [
        nested("pkgdir"),
        nested("nmlink"),
        nested("jsonback"),
        nested("inside"),
    ]
    .into_iter()
    .flatten()
    .chain(package("elsewhere/node_modules", "outside"))
    .chain(package("loose/inside/node_modules", "inside"))
    .chain([
        (
            "loose/fake.json".to_owned(),
            "{\"name\": \"foo\", \"type\": \"module\", \"exports\": \"./index.js\"}\n".to_owned(),
        ),
        (
            "away/foo/index.js".to_owned(),
            "export const foo = 'outside';\n".to_owned(),
        ),
        ("home/.keep".to_owned(), String::new()),
        ("tmp/.keep".to_owned(), String::new()),
    ])
    .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let scratch = Scratch::in_system_temp("run_boxed_graph_nested_link", &files);
    let loose = scratch.0.join("loose");
    std::fs::create_dir(loose.join("pkgdir/node_modules")).unwrap();
    std::os::unix::fs::symlink(
        "../../../elsewhere/node_modules/foo",
        loose.join("pkgdir/node_modules/foo"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../../elsewhere/node_modules",
        loose.join("nmlink/node_modules"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../../loose/fake.json",
        scratch.0.join("away/foo/package.json"),
    )
    .unwrap();
    std::fs::create_dir(loose.join("jsonback/node_modules")).unwrap();
    std::os::unix::fs::symlink("../../../away/foo", loose.join("jsonback/node_modules/foo"))
        .unwrap();
    let json =
        std::fs::canonicalize(scratch.0.join("elsewhere/node_modules/foo/package.json")).unwrap();
    for entry in ["pkgdir.ts", "nmlink.ts"] {
        let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", entry]));
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{entry} {stderr}");
        assert!(
            stderr.contains(&format!(
                "cannot read {}: it lies outside the box's roots. Fix: add --allow-read= naming \
                 its directory",
                json.display()
            )) && !stderr.contains("hint:"),
            "{entry} {stderr}"
        );
        let (code, stdout, stderr) = run(in_scratch(
            &scratch,
            &loose,
            &["run", "--allow-read=../elsewhere", entry],
        ));
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), "outside\n"),
            "{entry} {stderr}"
        );
    }
    let module = std::fs::canonicalize(scratch.0.join("away/foo/index.js")).unwrap();
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "jsonback.ts"]));
    assert_eq!((code, stdout.as_str()), (Some(1), ""), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "{} lies outside the box's roots, so it isn't read. Fix: add --allow-read= naming its \
             directory",
            module.display()
        )) && !stderr.contains("hint:"),
        "{stderr}"
    );
    let (code, stdout, stderr) = run(in_scratch(&scratch, &loose, &["run", "inside.ts"]));
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (Some(0), "inside\n", "")
    );
}

/// [`shell_word`] spells an argument as `shell_quote` does, held to the one
/// case list the binary's `shell_quote` and the TS twin read: every row whose
/// printed form holds no `\u{` escape, which `shell_word` never writes, as no
/// scratch path holds a control character.
#[test]
fn a_hints_word_is_spelled_by_the_shared_case_list() {
    let cases: Vec<(String, String)> =
        serde_json::from_str(include_str!("../../../src/test/fixtures/shell_quote.json")).unwrap();
    let rows: Vec<_> = cases
        .iter()
        .filter(|(_, printed)| !printed.contains("\\u{"))
        .collect();
    assert!(!rows.is_empty());
    for (argument, printed) in rows {
        assert_eq!(shell_word(argument), *printed, "{argument:?}");
    }
}

/// A run whose box would read a package linked from outside is refused,
/// exit 2, naming it and how it's linked, until this machine trusts it for
/// the project, then runs; a package linked from it in turn is refused
/// alone, naming the entry it's linked from; and a write flag holding the
/// trust store's directory refuses the run first.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_linked_package_is_read_only_once_this_machine_trusts_it() {
    let scratch = project(
        "boxed_trusted",
        &[
            ("project/main.mjs", "console.log('ran');\n"),
            ("sibling/package.json", "{}"),
            ("far/package.json", "{}"),
        ],
    );
    let project = scratch.0.join("project");
    let sibling = scratch.0.join("sibling");
    let far = scratch.0.join("far");
    let state = scratch.0.join("state");
    std::fs::create_dir(project.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&sibling, project.join("node_modules/sibling")).unwrap();
    let in_state = |args: &[&str]| {
        let mut command = in_scratch(&scratch, &project, args);
        command.env("XDG_STATE_HOME", &state);
        run(command)
    };
    let refused = |lines: &str| {
        format!(
            "error: the kernel box would read directories outside the project, whole, .env* and \
             .git included, that this machine doesn't trust for it, so {BINARY_NAME} refuses \
             the run:\n{lines}\nhint: trusting them is for whoever owns this machine, with \
             `{BINARY_NAME} trust` in {}\n",
            project.display()
        )
    };
    assert_eq!(
        in_state(&["run", "main.mjs"]),
        (
            Some(2),
            String::new(),
            refused(&format!(
                "  {} (linked as node_modules/sibling)",
                sibling.display()
            ))
        )
    );
    assert!(!state.exists());
    let (code, _, stderr) = in_state(&["trust"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, stdout, stderr) = in_state(&["run", "main.mjs"]);
    assert_eq!((code, stdout.as_str()), (Some(0), "ran\n"), "{stderr}");
    std::fs::create_dir(sibling.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&far, sibling.join("node_modules/far")).unwrap();
    assert_eq!(
        in_state(&["run", "main.mjs"]),
        (
            Some(2),
            String::new(),
            refused(&format!(
                "  {} (linked from {})",
                far.display(),
                sibling.join("node_modules/far").display()
            ))
        )
    );
    let flag = format!("--allow-write={}", state.display());
    assert_eq!(
        in_state(&["run", &flag, "main.mjs"]),
        (
            Some(2),
            String::new(),
            format!(
                "error: this machine's trust store is in {store}, and {flag} holds it, so the \
                 run could write what this machine trusts for every project: narrow \
                 --allow-write to a directory that neither holds nor lies in {store}\n",
                store = state.join("gro").display()
            )
        )
    );
}

/// An entry in no project directly in the home directory runs with this
/// machine's trust store in its default place beneath it, since its
/// box reads none of that directory.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn an_entry_in_no_project_in_the_home_directory_runs_beside_the_default_store() {
    let scratch = Scratch::in_system_temp(
        "run_boxed_loose_store",
        &[
            ("home/x.mjs", "console.log('ran');\n"),
            ("home/.local/state/.keep", ""),
            ("home/out/.keep", ""),
            ("tmp/.keep", ""),
        ],
    );
    let home = scratch.0.join("home");
    let mut command = in_scratch(&scratch, &home, &["run", "x.mjs"]);
    // a relative one names no store, so the store is the default one,
    // beneath `HOME`
    command.env("XDG_STATE_HOME", "relative");
    let (code, stdout, stderr) = run(command);
    assert_eq!((code, stdout.as_str()), (Some(0), "ran\n"), "{stderr}");
    // a write flag takes the hold-out, which still passes over the root
    let mut command = in_scratch(&scratch, &home, &["run", "--allow-write=out", "x.mjs"]);
    command.env("XDG_STATE_HOME", "relative");
    let (code, stdout, stderr) = run(command);
    assert_eq!((code, stdout.as_str()), (Some(0), "ran\n"), "{stderr}");
}

/// A package linked from outside that holds the home directory is refused,
/// exit 2, naming the home directory, before the trust store in its
/// default place beneath it is held out, which moving the store couldn't
/// change.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_linked_package_holding_the_home_directory_is_refused_first() {
    let scratch = project(
        "boxed_holds_home",
        &[
            ("project/main.mjs", "console.log('ran');\n"),
            ("sibling/package.json", "{}"),
            ("sibling/home/.keep", ""),
        ],
    );
    let project = scratch.0.join("project");
    let sibling = scratch.0.join("sibling");
    std::fs::create_dir(project.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&sibling, project.join("node_modules/sibling")).unwrap();
    let mut command = in_scratch(&scratch, &project, &["run", "main.mjs"]);
    command
        .env("HOME", sibling.join("home"))
        .env("XDG_STATE_HOME", "relative");
    assert_eq!(
        run(command),
        (
            Some(2),
            String::new(),
            format!(
                "error: the kernel box would read a directory outside the project, whole, .env* \
                 and .git included, that holds the home directory, {}, which this machine never \
                 trusts for a project, so {BINARY_NAME} refuses the run:\n  {} (linked as \
                 node_modules/sibling)\n",
                sibling.join("home").display(),
                sibling.display()
            )
        )
    );
}

/// A write flag holding the trust store's directory refuses the run
/// however `XDG_STATE_HOME` spells it, a symlink on its path resolved.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn the_store_is_held_out_by_its_real_path() {
    let scratch = project(
        "boxed_store_link",
        &[
            ("project/main.mjs", "console.log('ran');\n"),
            ("state/.keep", ""),
        ],
    );
    let project = scratch.0.join("project");
    let state = scratch.0.join("state");
    std::os::unix::fs::symlink(&state, scratch.0.join("state_link")).unwrap();
    let flag = format!("--allow-write={}", state.display());
    let mut command = in_scratch(&scratch, &project, &["run", &flag, "main.mjs"]);
    command.env("XDG_STATE_HOME", scratch.0.join("state_link"));
    let (code, _, stderr) = run(command);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: this machine's trust store is in {}, and {flag} holds it",
            state.join("gro").display()
        )),
        "{stderr}"
    );
}

/// A run whose box reads a root outside the project is refused, exit 2,
/// where the trust store lies in that root, naming both, and where the
/// store can't be read as one, naming the store's fault and the roots.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_store_in_a_linked_root_or_unreadable_refuses_the_run() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = project(
        "boxed_store_refusals",
        &[
            ("project/main.mjs", "console.log('ran');\n"),
            ("sibling/package.json", "{}"),
            ("sibling/state/.keep", ""),
            ("state/gro/trust.json", "not json"),
        ],
    );
    let project = scratch.0.join("project");
    let sibling = scratch.0.join("sibling");
    let state = scratch.0.join("state");
    std::fs::create_dir(project.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&sibling, project.join("node_modules/sibling")).unwrap();
    std::fs::set_permissions(state.join("gro"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(
        state.join("gro/trust.json"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let mut command = in_scratch(&scratch, &project, &["run", "main.mjs"]);
    command.env("XDG_STATE_HOME", sibling.join("state"));
    assert_eq!(
        run(command),
        (
            Some(2),
            String::new(),
            format!(
                "error: this machine's trust store is in {}, which lies in {}, a directory \
                 the kernel box reads, so the files there would decide what this machine \
                 trusts: point XDG_STATE_HOME outside it\n",
                sibling.join("state/gro").display(),
                sibling.display()
            )
        )
    );
    let mut command = in_scratch(&scratch, &project, &["run", "main.mjs"]);
    command.env("XDG_STATE_HOME", &state);
    let (code, stdout, stderr) = run(command);
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: the kernel box would read directories outside the project, whole, .env* and \
             .git included, and this machine's trust store can't be read to check them, so \
             {BINARY_NAME} refuses the run: {}: ",
            state.join("gro/trust.json").display()
        )),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(&format!(
            "\n  {} (linked as node_modules/sibling)\n",
            sibling.display()
        )),
        "{stderr}"
    );
}

/// Starts the server of `fixtures/child_net/server.py` from `main.mjs`, as
/// its cases ask: the port is the first line it prints.
const SERVE: &str = "import { spawn } from '@fuzdev/gro/spawn.ts';
export const serve = async (host, port, wait) => {
\tconst child = await spawn.program('python3').start(['-I', 'server.py', host, `${port}`, `${wait}`], {stdio: ['ignore', 'pipe', 'inherit']});
\tfor await (const chunk of child.stdout) return {child, port: parseInt(new TextDecoder().decode(chunk), 10)};
\tthrow new Error('the server printed no port');
};
/** A GET's body, or its error's texts and code. */
export const got = async (net, url, init) => {
\ttry {
\t\treturn await (await net.fetch(url, init)).text();
\t} catch (error) {
\t\tif (error.cause?.code) return error.cause.code;
\t\treturn `${error.message}: ${error.cause?.message}`;
\t}
};
";

/// A project with the server, the shared cases, and `main` as `main.mjs`.
fn child_net_project(name: &str, main: &str) -> Scratch {
    project(
        name,
        &[
            (
                "project/server.py",
                include_str!("fixtures/child_net/server.py"),
            ),
            (
                "project/cases.mjs",
                include_str!("fixtures/child_net/cases.js"),
            ),
            ("project/serve.mjs", SERVE),
            ("project/main.mjs", main),
        ],
    )
}

/// A listener on the machine's own loopback, on one port of both families,
/// which answers every request with `the machine's`, and counts the
/// connections it takes.
struct MachineServer {
    port: u16,
    taken: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl MachineServer {
    fn start() -> Self {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        let (v4, v6) = (0..64)
            .find_map(|_| {
                let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
                let port = v4.local_addr().unwrap().port();
                Some((v4, TcpListener::bind(("::1", port)).ok()?))
            })
            .unwrap();
        let port = v4.local_addr().unwrap().port();
        let taken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for listener in [v4, v6] {
            let taken = std::sync::Arc::clone(&taken);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    taken.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let mut head = [0_u8; 4096];
                    let _ = stream.read(&mut head);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\nConnection: close\r\n\r\nthe machine's",
                    );
                }
            });
        }
        Self { port, taken }
    }

    fn taken(&self) -> usize {
        self.taken.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A child's `net` does what the Node module's does, by the cases both run,
/// in the run's box and under `-A`, and sends no `User-Agent`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_child_s_net_answers_as_the_node_module_s() {
    let scratch = child_net_project(
        "run_boxed_child_net_cases",
        "import { run_cases } from './cases.mjs';
import { serve } from './serve.mjs';
console.log(JSON.stringify(await run_cases(serve)));
",
    );
    let dir = scratch.0.join("project");
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/child_net/expected.json")).unwrap();
    let boxed: &[&str] = if support::run_takes_a_network_namespace() {
        &["--allow-run=python3"]
    } else {
        eprintln!("not run in a box: its network has no loopback here");
        &["-A"]
    };
    for grant in [boxed, &["-A"]] {
        let args = [&["run"], grant, &["main.mjs"]].concat();
        let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &args));
        let got: serde_json::Value =
            serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{grant:?}: {stdout}{stderr}"));
        assert_eq!(got["results"], expected, "{grant:?}");
        assert_eq!(got["user_agent"], serde_json::Value::Null, "{grant:?}");
        // a host the program asked for fails the run, and one a server's
        // redirect named doesn't
        assert_eq!(code, Some(1), "{grant:?}: {stderr}");
        assert!(
            stderr.starts_with("error: net refused: not_granted: b.test:80\n"),
            "{grant:?}: {stderr}"
        );
        assert!(!stderr.contains("c.test"), "{grant:?}: {stderr}");
    }
}

/// Every way a program has of asking a child's `net` for the port its first
/// argument names, before a server of the run's listens there and after:
/// each address, a redirect, a `Host`, and a narrowed handle.
const REACHES: &str = "import { args } from '@fuzdev/gro/args.ts';
import { exit } from '@fuzdev/gro/exit.ts';
import {serve, got} from './serve.mjs';
const port = args[0];
// in the box every port is free, and one the kernel picked could be `port`, which is served later
const {child, port: own} = await serve('127.0.0.1', args[1] === 'serve' ? port - 1 : 0, 0);
const {net} = child;
const inner = `http://127.0.0.1:${own}`;
const ways = async () => {
\tconst out = {};
\tfor (const host of ['localhost', '127.0.0.1', '[::1]']) {
\t\tconst url = `http://${host}:${port}/`;
\t\tout[host] = await got(net, url);
\t\tout[`${host} by a redirect`] = await got(net, `${inner}/to?${encodeURIComponent(url)}`);
\t\tout[`${host} narrowed`] = await got(net.narrow({hosts: [`${host}:${port}`]}), url);
\t}
\treturn out;
};
const before = await ways();
const by_host = await got(net, `${inner}/`, {headers: {host: `localhost:${port}`}});
let after = null;
if (args[1] === 'serve') {
\tawait serve('127.0.0.1', port, 0);
\tawait serve('::1', port, 0);
\tafter = await ways();
}
const past = await got(net, `${inner}/to?${encodeURIComponent('http://c.test/')}`);
console.log(JSON.stringify({before, by_host, after, past}));
exit(0);
";

/// A server on the machine's loopback, on a port the run asks its child's
/// `net` for every way it can, is never connected to from the box: nothing
/// answers there until a program of the run's does, on the same port. Under
/// `-A` the same run reaches the machine's, so the requests are ones that
/// would.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_boxed_child_s_net_never_reaches_the_machine_s_loopback() {
    let scratch = child_net_project("run_boxed_child_net_machine", REACHES);
    let dir = scratch.0.join("project");
    let machine = MachineServer::start();
    let port = machine.port.to_string();
    let answers = |answer: &str| {
        let mut all = serde_json::Map::new();
        for host in ["localhost", "127.0.0.1", "[::1]"] {
            for way in ["", " by a redirect", " narrowed"] {
                all.insert(format!("{host}{way}"), answer.into());
            }
        }
        serde_json::Value::Object(all)
    };
    if support::run_takes_a_network_namespace() {
        let args = ["run", "--allow-run=python3", "main.mjs", &port, "serve"];
        let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &args));
        assert_eq!(code, Some(0), "{stderr}");
        let got: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(got["before"], answers("ECONNREFUSED"));
        assert_eq!(got["by_host"], "answered");
        assert_eq!(got["after"], answers("answered"));
        assert_eq!(
            got["past"],
            "not_granted: c.test:80: a redirect leads to c.test:80, which isn't on the loopback \
             the program listens on"
        );
        assert_eq!(machine.taken(), 0, "the machine's server was connected to");
    }
    let args = ["run", "-A", "main.mjs", &port];
    let (code, stdout, stderr) = run(in_scratch(&scratch, &dir, &args));
    assert_eq!(code, Some(0), "{stderr}");
    let got: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(got["before"], answers("the machine's"));
    assert_eq!(machine.taken(), 9);
}

/// Where the run has no loopback of its own a child's `net` connects to
/// nothing, the machine's server on the port it asks for included: a run in
/// no box, by `GRO_FALLBACK=all`, refuses each host, which fails the run,
/// and one whose namespaces are refused says no program of its can listen.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_child_s_net_connects_to_nothing_where_the_run_has_no_loopback() {
    let scratch = child_net_project(
        "run_boxed_child_net_none",
        "import { args } from '@fuzdev/gro/args.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { got } from './serve.mjs';
const child = await spawn.program('true').start([]);
const out = [];
for (const host of ['localhost', '127.0.0.1', '[::1]']) {
\tconst url = `http://${host}:${args[0]}/`;
\tout.push(await got(child.net, url));
\tlet narrowed;
\ttry {
\t\tnarrowed = child.net.narrow({hosts: [`${host}:${args[0]}`]});
\t} catch (error) {
\t\tout.push(`${error.message}: ${error.cause?.message}`);
\t\tcontinue;
\t}
\tout.push(await got(narrowed, url));
}
out.push(await got(child.net, 'http://b.test/'));
console.log(JSON.stringify(out));
",
    );
    let dir = scratch.0.join("project");
    let machine = MachineServer::start();
    let port = machine.port.to_string();
    let args = ["run", "--allow-run=true", "main.mjs", &port];
    let refusing = |filter| {
        let mut command = support::wrapped_fgro_command(filter, &args);
        in_env(&mut command, &scratch, &dir);
        command
    };
    let hosts = ["localhost", "127.0.0.1", "[::1]"];

    let mut command = refusing(support::seccomp_refusing(
        SYS_LANDLOCK_CREATE_RULESET,
        FILTER_ENOSYS,
    ));
    command.env("GRO_FALLBACK", "all");
    let (code, stdout, stderr) = run(command);
    let got: Vec<String> = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}"));
    let no_box = "this run is in no box, so its programs listen on the machine's loopback";
    let mut expected: Vec<String> = hosts
        .iter()
        .flat_map(|host| {
            let refusal = format!("not_granted: {host}:{port}: {no_box}");
            [refusal.clone(), refusal]
        })
        .collect();
    expected.push(
        "not_granted: b.test:80: b.test:80 isn't on the loopback the program listens on".to_owned(),
    );
    assert_eq!(got, expected);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(machine.taken(), 0);

    let (code, stdout, stderr) = run(refusing(support::refusing_namespaces()));
    let got: Vec<String> = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stderr}"));
    let no_loopback = "fetch failed: the box refuses every internet socket here, so no program \
                       the run starts can listen";
    let mut expected = vec![no_loopback.to_owned(); 6];
    expected.push(
        "not_granted: b.test:80: b.test:80 isn't on the loopback the program listens on".to_owned(),
    );
    assert_eq!(got, expected);
    // by the host past the loopback, which no box changes
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("\nerror: net refused: not_granted: b.test:80\nerror: a refusal fails"),
        "{stderr}"
    );
    assert_eq!(machine.taken(), 0);
}

/// A run a program of a boxed run starts, in a box inside it or in none,
/// reaches nothing the machine listens on by a child's `net` either.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_inside_a_run_reaches_no_more_by_a_child_s_net() {
    let scratch = child_net_project(
        "run_boxed_child_net_nested",
        "import { args } from '@fuzdev/gro/args.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
for (const grant of ['--allow-run=true', '-A']) {
\tfor (const env of [{}, {GRO_FALLBACK: 'all'}]) {
\t\tconst inner = await spawn.program(args[1], {env}).out(['run', grant, 'inner.mjs', args[0]]);
\t\tconsole.log(JSON.stringify([grant, env.GRO_FALLBACK ?? '', inner.code, inner.stdout, inner.stderr]));
\t}
}
",
    );
    std::fs::write(
        scratch.0.join("project/inner.mjs"),
        "import { args } from '@fuzdev/gro/args.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { got } from './serve.mjs';
const child = await spawn.program('true').start([]);
console.log(await got(child.net, `http://127.0.0.1:${args[0]}/`));
",
    )
    .unwrap();
    let dir = scratch.0.join("project");
    let machine = MachineServer::start();
    let port = machine.port.to_string();
    let bin = Path::new(support::FGRO);
    let name = bin.file_name().unwrap().to_str().unwrap();
    let grant = format!("--allow-run={name}");
    let args = ["run", &grant, "main.mjs", &port, name];
    let mut command = in_scratch(&scratch, &dir, &args);
    let path = std::env::var("PATH").unwrap();
    command.env(
        "PATH",
        format!("{}:{path}", bin.parent().unwrap().display()),
    );
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout.lines().count(), 4, "{stdout}{stderr}");
    assert!(!stdout.contains("the machine's\\n"), "{stdout}");
    // `-A` has no box, and is in the network of the run that started it
    for line in stdout.lines().filter(|line| line.contains("\"-A\"")) {
        assert!(
            !support::run_takes_a_network_namespace() || line.contains("ECONNREFUSED"),
            "{line}"
        );
    }
    assert_eq!(machine.taken(), 0, "{stdout}");
}
