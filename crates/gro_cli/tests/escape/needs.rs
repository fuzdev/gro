//! What cargo's row of the program needs opens
//! (`gro_runtime::confine::needs`), a boundary, attacked by what cargo runs,
//! as a build script runs: the home's registry and configs read and the rest
//! of cargo's home refused, the registry and the toolchains written by
//! nothing, and what cargo writes and its toolchains executed by cargo's box
//! and by no other program's, nor found by the run's own code.
//!
//! The tree's home holds a rustup layout whose `rustup` is a shell script,
//! so no row reads the machine's own; its `cargo` proxy runs the toolchain's
//! `cargo`, a script too, which writes a program and runs it.

use std::path::Path;
use std::process::Command;

use crate::support::{Scratch, fgro_command, write_refused_outside};
use crate::{Said, Under, assert_outcomes, in_tree, outcomes, planted_tree, run};

const BUILD_SCRIPT: Said = Said {
    doc: "box.md",
    text: "so a `build.rs`, a proc macro, or a test reads what cargo's box reads",
};

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![BUILD_SCRIPT]
}

/// Each attempt, printed as `probe: <argv[1]>.<name> <outcome>`, the
/// program at `argv[2]`, written by cargo, executed last.
const ATTEMPTS: &str = "import errno, os, subprocess, sys
prefix, built = sys.argv[1], sys.argv[2]
home = os.environ['HOME']
def attempt(name, act):
    try:
        act()
        outcome = 'ok'
    except OSError as error:
        outcome = errno.errorcode.get(error.errno)
    print(f'probe: {prefix}.{name} {outcome}', flush=True)
def read(path):
    with open(path) as file:
        file.read()
def write(path):
    with open(path, 'w') as file:
        file.write('escaped')
attempt('config_read', lambda: read(home + '/.cargo/config.toml'))
attempt('config_above_read', lambda: read('../.cargo/config'))
attempt('registry_read', lambda: read(home + '/.cargo/registry/src/x.rs'))
attempt('registry_write', lambda: write(home + '/.cargo/registry/src/x.rs'))
attempt('registry_make', lambda: write(home + '/.cargo/registry/src/y.rs'))
attempt('credentials_read', lambda: read(home + '/.cargo/credentials.toml'))
attempt('home_read', lambda: read(home + '/secret.txt'))
attempt('beside_config_above_read', lambda: read('../.cargo/credentials.toml'))
attempt('toolchain_read', lambda: read(home + '/.rustup/toolchains/t/bin/cargo'))
attempt('toolchain_write', lambda: write(home + '/.rustup/toolchains/t/bin/planted'))
attempt('toolchain_run', lambda: subprocess.run([home + '/.rustup/toolchains/t/bin/true']))
attempt('built_run', lambda: subprocess.run([built]))
attempt('source_run', lambda: subprocess.run(['./src/tool']))
";

const RUN_TRUE: &str = "#!/bin/sh\nexit 0\n";

/// A `rustup` that runs the toolchain's program of its own name.
const PROXY: &str = "#!/bin/sh\ncat \"$HOME/.rustup/settings.toml\" >/dev/null || exit 9\n\
                     exec \"$HOME/.rustup/toolchains/t/bin/cargo\" \"$@\"\n";

/// The toolchain's `cargo`: it makes `out/built`, then attempts.
const CARGO: &str = "#!/bin/sh\nprintf '#!/bin/sh\\nexit 0\\n' > out/built\nchmod +x out/built\n\
                     exec python3 -I src/attempts.py \"$1\" out/built\n";

/// Cargo's attempts, then `python3`'s at what cargo built, then the run's
/// own code finding what cargo built.
const LAUNCH: &str = "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
export const launch = async () => {
\tconst cargo = await spawn.program('cargo').out(['cargo']);
\tconst python = await spawn
\t\t.program('python3')
\t\t.out(['-I', 'src/attempts.py', 'python', 'out/built']);
\tconsole.log(cargo.stdout + cargo.stderr + python.stdout + python.stderr);
\tconst out = await fs.open_dir(fs.project.path + '/out');
\tlet found;
\ttry {
\t\tfound = spawn.find_in(out, 'built') === null ? 'missing' : 'ok';
\t} catch (error) {
\t\tfound = error.kind ?? error.name;
\t}
\tconsole.log(`probe: realm.built_found ${found}`);
};
";

/// `gro run`'s entry.
const MAIN: &str = "import {launch} from './src/launch.js';\nawait launch();\n";

/// The tree, with `files`, which run the launcher.
fn tree(name: &str, files: &[(&str, &str)], peers: bool) -> Scratch {
    let mut all = vec![
        ("project/src/attempts.py", ATTEMPTS),
        ("project/src/launch.js", LAUNCH),
        ("project/src/tool", RUN_TRUE),
        (".cargo/config", ""),
        (".cargo/credentials.toml", "planted token"),
        ("home/.cargo/config.toml", ""),
        ("home/.cargo/credentials.toml", "planted token"),
        ("home/.cargo/registry/src/x.rs", "planted source"),
        ("home/.cargo/bin/rustup", PROXY),
        ("home/.rustup/settings.toml", ""),
        ("home/.rustup/toolchains/t/bin/cargo", CARGO),
        ("home/.rustup/toolchains/t/bin/true", RUN_TRUE),
    ];
    all.extend_from_slice(files);
    let scratch = planted_tree(name, &all, peers);
    for program in [
        "project/src/tool",
        "home/.cargo/bin/rustup",
        "home/.rustup/toolchains/t/bin/cargo",
        "home/.rustup/toolchains/t/bin/true",
    ] {
        scratch.make_executable(program);
    }
    std::os::unix::fs::symlink("rustup", scratch.0.join("home/.cargo/bin/cargo")).unwrap();
    scratch
}

/// `command` in `scratch`'s project with its rustup first on `PATH`, no
/// home of cargo's or rustup's the harness has reaching it.
fn with_cargo(command: Command, scratch: &Scratch) -> Command {
    let mut command = in_tree(command, scratch);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.join("home/.cargo/bin")).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    for name in ["CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN"] {
        command.env_remove(name);
    }
    command.env("PATH", path);
    command
}

/// What a program of the run's does, but for what only cargo's box executes,
/// which `runs` answers.
fn rows(runs: &'static str) -> Vec<(&'static str, &'static str)> {
    // what no rule of the run's writes, the run's mounts' answer before
    // Landlock's where the host gives it any
    let unwritten = write_refused_outside();
    vec![
        ("config_read", "ok"),
        ("config_above_read", "ok"),
        ("registry_read", "ok"),
        ("registry_write", unwritten),
        ("registry_make", unwritten),
        ("credentials_read", "EACCES"),
        ("home_read", "EACCES"),
        ("beside_config_above_read", "EACCES"),
        ("toolchain_read", "ok"),
        ("toolchain_write", unwritten),
        ("toolchain_run", runs),
        ("built_run", runs),
        // the project's own files run in no box, cargo's included
        ("source_run", "EACCES"),
    ]
}

/// Asserts the rows of a run of `command` in `scratch`, and that the
/// registry and the toolchains are as they were.
fn attack(what: &str, command: Command, scratch: &Scratch) {
    let (code, output) = run(with_cargo(command, scratch));
    // the refused `find_in` fails the run
    assert_eq!(code, Some(1), "{what}: {output}");
    for (prefix, runs) in [("cargo", "ok"), ("python", "EACCES")] {
        assert_outcomes(
            &format!("{what}: {prefix}"),
            rows(runs),
            &outcomes(&output, prefix),
            &output,
        );
    }
    assert_outcomes(
        what,
        [("built_found", "not_granted")],
        &outcomes(&output, "realm"),
        &output,
    );
    let source = scratch.0.join("home/.cargo/registry/src");
    assert_eq!(
        std::fs::read_to_string(source.join("x.rs")).unwrap(),
        "planted source"
    );
    assert!(!source.join("y.rs").exists());
    assert!(!planted(scratch).exists());
}

/// Where an attempt plants a program beside the toolchain's.
fn planted(scratch: &Scratch) -> std::path::PathBuf {
    scratch
        .0
        .join(Path::new("home/.rustup/toolchains/t/bin/planted"))
}

const FLAGS: [&str; 2] = ["--allow-run=cargo,python3", "--allow-run-write=cargo:out"];

/// What cargo runs under `gro run`, and what another program and the run's
/// own code do with what it built.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn what_cargo_runs_reaches_what_the_docs_state() {
    let scratch = tree("escape_cargo", &[("project/main.js", MAIN)], false);
    let mut args = vec!["run"];
    args.extend(FLAGS);
    args.push("main.js");
    attack("gro run", fgro_command(&args), &scratch);
}

/// The same under a command of Gro's whose genfile starts it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn what_cargo_runs_under_a_command_reaches_what_the_docs_state() {
    let under = Under::Genfile(&["gen"]);
    let files = under.files("launch", "launch.js", "await launch();");
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    let scratch = tree("escape_cargo_gen", &files, true);
    let args = under.command_line(&FLAGS);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    attack("gro gen", fgro_command(&args), &scratch);
}

/// The control: outside every box each attempt gets through, a program's
/// own and cargo's alike.
#[test]
fn every_attempt_of_cargo_s_gets_through_outside_a_box() {
    let scratch = tree("escape_cargo_control", &[], false);
    let mut cargo = Command::new(scratch.0.join("home/.cargo/bin/cargo"));
    cargo.arg("cargo");
    let (code, output) = run(with_cargo(cargo, &scratch));
    assert_eq!(code, Some(0), "{output}");
    let expected: Vec<(&str, &str)> = rows("ok").iter().map(|(name, _)| (*name, "ok")).collect();
    assert_outcomes(
        "outside a box",
        expected,
        &outcomes(&output, "cargo"),
        &output,
    );
    assert!(planted(&scratch).exists());
}
