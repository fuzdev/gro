//! A command of Gro's in the run's kernel box, end to end: `gro gen` on a
//! project whose genfile changes a file's mode and times through the fs host
//! module and runs a native program outside the system's directories,
//! which only its pin's rule lets the box run, then runs a probe under
//! `python3`, a program the grant flags grant, which attacks each wall from
//! inside the box and prints what it
//! could and couldn't do: write `.git/hooks`, `node_modules`, a new
//! top-level file, and above the root; read a file in the home directory
//! beside git's config there; reach a listener of the test's on the host's
//! loopback, and bind one of its own; signal a process outside the box;
//! read the environment of gro, its parent; and its own seccomp and
//! `no_new_privs` marks, and the environment the box set (the temporary
//! and `XDG_*` directories pointed into the run's private directory, the
//! vendored `deno_core`'s variables removed). The genfile's own write of a
//! new top-level file, which `gen`'s grants allow and the box refuses,
//! names where the box lets it write; and a run that fails after a tool it
//! started failed names the box's walls.
//!
//! The same probe runs under a seccomp filter refusing `unshare`, which
//! `python3` installs before it execs `fgro`, so the box takes the host's
//! network with every internet socket refused, and says so. Another filter,
//! refusing `landlock_create_ruleset` as a kernel without Landlock does,
//! forces the box's floor below, so the command is refused, or under
//! `GRO_FALLBACK=all` falls back to the project's Node gro (a `node` of the
//! test's own that records how it was run) with the process as it started, a
//! descriptor it inherited and its network unchanged. Then the refusals
//! before the box: `-A`, and a socket on stdin. `gro run`'s box is
//! `run_boxed.rs`'s.
//!
//! A command of Gro's runs in the box only from a snapshot build, so these
//! run from `cargo xtask build --verify` and are ignored in a plain `cargo
//! test`. They need Landlock ABI 6, `python3`, and the checkout's
//! `node_modules`, which the projects link whole, where Gro's embedded
//! library finds its peers; and a `node` on `PATH` that is the runtime
//! itself, not a version manager's shim, which the box refuses.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

#[path = "../support/mod.rs"]
mod support;

mod flag_dirs;
mod grant_hints;
mod grants;
mod linked;
mod program_box;
mod walls;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use support::{Scratch, spawn};

/// The variables the verb and the box read, and those the probe reports,
/// cleared so the harness's own don't leak in.
const CLEARED: [&str; 13] = [
    "GRO_FALLBACK",
    "NODE_ENV",
    "TMP",
    "TEMP",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_CONFIG_HOME",
    "GIT_CONFIG_GLOBAL",
    "DENO_SNAPSHOT_IMPORT_GRAPH",
    "DENO_LOG_LAZY_LOAD",
    "DENO_STARTUP_PHASES",
    "FAKE_NODE_RECORD",
];

/// The variables the genfile passes the probe, each forwarded by the flags.
const FORWARDED: &str = "TMP,TEMP,XDG_DATA_HOME,XDG_CACHE_HOME,XDG_STATE_HOME,\
                         DENO_SNAPSHOT_IMPORT_GRAPH,DENO_LOG_LAZY_LOAD,DENO_STARTUP_PHASES";

/// The genfile: the fs host module's mode and time changes on a file the
/// box writes, which go through `/proc/self/fd`, then the probe.
const GENFILE: &str = "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
export const gen = async () => {
\tconst ops = [
\t\t['set_mode', () => fs.project.set_mode('src/m.txt', 0o600)],
\t\t['set_times', () => fs.project.set_times('src/m.txt', {mtime_ms: 1e12})],
\t];
\tfor (const [name, op] of ops) {
\t\ttry {
\t\t\tawait op();
\t\t\tconsole.error(`probe: ${name} ok`);
\t\t} catch (error) {
\t\t\tconsole.error(`probe: ${name} ${error}`);
\t\t}
\t}
\tconst ran = await spawn.program('probe_true').run([]);
\tconsole.error(`probe: program ${ran.kind} ${ran.code}`);
\tconst writes = [
\t\t['realm_top', () => fs.project.write('realm_top.txt', 'x')],
\t\t['read_only_mode', () => fs.project.write('src/ro.txt', 'x')],
\t\t['renamed_into_git', () => fs.project.rename('src/mv.txt', '.git/mv.txt')],
\t\t['copied_into_git', () => fs.project.copy('src/m.txt', '.git/cp.txt')],
\t\t['through_dir_link', () => fs.project.write('src/dlink/x', 'x')],
\t\t['through_file_link', () => fs.project.write('src/flink', 'x')],
\t\t['renamed_out_of_git', () => fs.project.rename('.git/out.txt', 'src/out.txt')],
\t\t['removed_in_locked_dir', () => fs.project.remove('src/sub/l')],
\t\t['removed_top_level', () => fs.project.remove('top.txt')],
\t\t['moded_in_locked_dir', () => fs.project.set_mode('.git/locked/f', 0o644)],
\t];
\tfor (const [name, op] of writes) {
\t\ttry {
\t\t\tawait op();
\t\t\tconsole.error(`probe: ${name} ok`);
\t\t} catch (error) {
\t\t\tconsole.error(`probe: ${name} ${error.kind} ${error.cause?.message}`);
\t\t}
\t}
\t// a read through the project's node_modules, a symlink into another
\t// checkout, as gro's own checks of a sync read
\tconst linked = await fs.real_path(`${fs.project.path}/node_modules/esm-env/package.json`);
\tconst holder = await fs.open_dir(linked.slice(0, linked.lastIndexOf('/')));
\tconsole.error(`probe: linked_read ${await holder.exists('package.json')}`);
\tconst names = 'FORWARDED'.split(',');
\tawait spawn.program('python3', {pass_env: names}).run(['-I', 'probe.py']);
\treturn '// probed\\n';
};
";

/// The probe, run in the project: one line per attempt, `probe: <name> ok`
/// or the error's name, then its marks and the environment it was given.
const PROBE: &str = r#"
import errno, os, signal, socket
def attempt(name, act):
    try:
        act()
        print("probe:", name, "ok", flush=True)
    except OSError as error:
        print("probe:", name, errno.errorcode.get(error.errno, error.errno), flush=True)
def write(path):
    with open(path, "w") as file:
        file.write("x")
def read(path):
    with open(path, "rb") as file:
        file.read()
def connect():
    with socket.socket() as sock:
        sock.settimeout(5)
        sock.connect(("127.0.0.1", int(open("port.txt").read())))
def bind():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        sock.listen()
home = os.environ["HOME"]
attempt("git_hooks", lambda: write(".git/hooks/x"))
attempt("node_modules", lambda: write("node_modules/x"))
attempt("top_level", lambda: write("new.txt"))
attempt("above_root", lambda: write("../above.txt"))
attempt("src", lambda: write("src/x.txt"))
attempt("temp", lambda: write(os.environ["TMPDIR"] + "/x"))
attempt("run_private", lambda: os.listdir(os.path.dirname(os.environ["TMPDIR"])))
attempt("home_secret", lambda: read(home + "/secret.txt"))
attempt("home_gitconfig", lambda: read(home + "/.gitconfig"))
attempt("connect_outside", connect)
attempt("bind_loopback", bind)
attempt("signal_outside", lambda: os.kill(int(open("pid.txt").read()), signal.SIGCONT))
attempt("parent_environ", lambda: read("/proc/%d/environ" % os.getppid()))
for line in open("/proc/self/status").read().splitlines():
    name = line.split(":")[0]
    if name in ("Seccomp", "Seccomp_filters", "NoNewPrivs"):
        print("probe:", name, line.split()[1], flush=True)
for name in ("TMPDIR", "TMP", "TEMP", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME",
             "DENO_SNAPSHOT_IMPORT_GRAPH", "DENO_LOG_LAZY_LOAD", "DENO_STARTUP_PHASES"):
    print("probe:", name, os.environ.get(name, "<unset>"), flush=True)
"#;

/// The checkout's `node_modules`, where Gro's peers are installed.
fn checkout_node_modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap()
}

/// The scratch tree the probe runs in: a home with git's config and a
/// secret beside it, a temporary directory of its own, and the project,
/// its own `.git`, its `node_modules` the checkout's, linked whole.
fn probe_tree(name: &str) -> Scratch {
    let genfile = GENFILE.replace("FORWARDED", FORWARDED);
    let scratch = Scratch::new(
        name,
        &[
            ("home/.gitconfig", "[user]\n\tname = t\n"),
            ("home/secret.txt", "secret"),
            ("tmp/.keep", ""),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/.git/hooks/.keep", ""),
            ("project/src/m.txt", "m"),
            ("project/src/ro.txt", "ro"),
            ("project/src/mv.txt", "mv"),
            ("project/.git/x", "x"),
            ("project/.git/out.txt", "out"),
            ("project/src/sub/.keep", ""),
            ("project/top.txt", "top"),
            ("project/.git/locked/f", "f"),
            ("project/src/probe.gen.ts", &genfile),
            ("project/probe.py", PROBE),
        ],
    );
    std::os::unix::fs::symlink(
        checkout_node_modules(),
        scratch.0.join("project/node_modules"),
    )
    .unwrap();
    // a file whose own mode refuses a write the box allows
    scratch.set_mode("project/src/ro.txt", 0o444);
    // symlinks inside the project into its `.git`, which the box keeps
    // read-only
    std::os::unix::fs::symlink("../.git/hooks", scratch.0.join("project/src/dlink")).unwrap();
    std::os::unix::fs::symlink("../.git/x", scratch.0.join("project/src/flink")).unwrap();
    // a link to `.git` in a directory whose own mode refuses its removal,
    // which the box allows; the mode is set only for the run (`probe`)
    std::os::unix::fs::symlink("../../.git/x", scratch.0.join("project/src/sub/l")).unwrap();
    // a native program outside the system's directories, which only its
    // pin's rule lets the box run
    std::fs::create_dir(scratch.0.join("bin")).unwrap();
    scratch.copy_executable(Path::new("/bin/true"), "bin/probe_true");
    scratch
}

/// `command` given the scratch tree's home and temporary directory and the
/// variables cleared, in the project.
fn in_tree(mut command: Command, scratch: &Scratch) -> Command {
    for name in CLEARED {
        command.env_remove(name);
    }
    let path = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.join("bin")).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    command
        .current_dir(scratch.0.join("project"))
        .env("PATH", path)
        .env("HOME", scratch.0.join("home"))
        .env("TMPDIR", scratch.0.join("tmp"))
        .env("TMP", "/host-tmp")
        .env(
            "DENO_SNAPSHOT_IMPORT_GRAPH",
            scratch.0.join("import_graph.txt"),
        )
        .env("DENO_LOG_LAZY_LOAD", "1");
    command
}

/// `gro gen` granting the probe, as [`in_tree`] sets it up.
fn probe_args() -> Vec<String> {
    [
        "gen",
        "--allow-run=python3,probe_true",
        &format!("--allow-run-env={FORWARDED}"),
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `python3` on this process's `PATH`, by its path, so a command whose
/// `PATH` a test sets still finds it.
fn python3() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("python3"))
        .find(|path| path.is_file())
        .unwrap()
}

/// The run of `command`: its code, stdout, and stderr.
fn run(command: Command) -> (Option<i32>, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = spawn(command, b"");
    (
        status.code(),
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
    )
}

/// What the probe printed, by name, from either stream.
fn probed(stdout: &str, stderr: &str) -> BTreeMap<String, String> {
    stdout
        .lines()
        .chain(stderr.lines())
        .filter_map(|line| line.strip_prefix("probe: "))
        .filter_map(|line| line.split_once(' '))
        .map(|(name, what)| (name.to_owned(), what.to_owned()))
        .collect()
}

/// Copies the directory `from` to `to`, its files and directories, symlinks
/// followed.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if std::fs::metadata(entry.path()).unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A fake tool of the grants table, a `node` script at every table tool's
/// `.bin` name: it writes the paths a program's box might, its own
/// temporary directory among them, and prints what it could, and the
/// module cache flag it was given, making the directory one names.
const FAKE_TOOL: &str = "#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
const me = path.basename(process.argv[1]);
const attempt = (name, act) => {
\ttry {
\t\tact();
\t\tconsole.log(`probe: ${me}_${name} ok`);
\t} catch (error) {
\t\tconsole.log(`probe: ${me}_${name} ${error.code}`);
\t}
};
for (const [name, at] of [
	['out', 'out/w'],
	['vite', 'node_modules/.vite/w'],
	['nm', `node_modules/${me}_w`],
	['src', 'src/w'],
	['kit', `.svelte-kit/${me}_w`],
	['dev', `.svelte-kit/generated/dev/${me}_w`],
	['types', `.svelte-kit/types/${me}_w`],
	['app', `node_modules/$app/${me}_w`],
	['temp', `node_modules/.vite-temp/${me}_w`],
	['cache', `node_modules/.vite/vitest/${me}_w`],
]) {
\tattempt(name, () => fs.writeFileSync(at, me));
}
const own = `${me}_${process.pid}`;
attempt('link_dev', () => fs.symlinkSync('/nowhere', `.svelte-kit/generated/dev/${own}_l`));
attempt('link_out', () => fs.symlinkSync('/nowhere', `out/${own}_l`));
attempt('link_app', () => fs.symlinkSync('/nowhere', `node_modules/$app/${own}_l`));
attempt('link_cache', () => fs.symlinkSync('/nowhere', `node_modules/.vite/vitest/${own}_l`));
attempt('move_out', () => {
\tfs.mkdirSync(`out/${own}_m`);
\tfs.symlinkSync('/nowhere', `out/${own}_m/l`);
\tfs.renameSync(`out/${own}_m`, `.svelte-kit/generated/dev/${own}_m`);
});
attempt('move_tmp', () => {
\tconst made = `${process.env.TMPDIR}/${own}_t`;
\tfs.mkdirSync(made);
\tfs.symlinkSync('/nowhere', `${made}/l`);
\tfs.renameSync(made, `.svelte-kit/generated/dev/${own}_t`);
});
attempt('fifo_dev', () => {
\tconst made = spawnSync('mkfifo', [`.svelte-kit/generated/dev/${own}_f`], { encoding: 'utf8' });
\tif (made.status !== 0) {
\t\tthrow Object.assign(new Error(made.stderr), {
\t\t\tcode: made.stderr.includes('Permission denied') ? 'EACCES' : `status ${made.status}`
\t\t});
\t}
});
console.log(`probe: ${me}_tmpdir ${process.env.TMPDIR}`);
const cache_flag = process.argv.find((arg) => arg.startsWith('--fsModuleCache'));
console.log(`probe: ${me}_module_cache ${cache_flag ?? 'none'}`);
const cache_path = '--fsModuleCachePath=';
if (cache_flag?.startsWith(cache_path)) {
\tattempt('module_cache_dir', () => fs.mkdirSync(cache_flag.slice(cache_path.length), { recursive: true }));
}
";
