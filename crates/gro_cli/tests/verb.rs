//! End-to-end tests of a command of Gro's on gro: its routing, a run on
//! gro from the generated entry with its closure's grants, the
//! fallback to the Node gro the project installed or Gro's own checkout's
//! build, and the refusals before anything runs. A run on gro starts in the
//! run's kernel box, which only a snapshot build does, so those tests run
//! from `cargo xtask build --verify`, and a plain build's refusal is held
//! here instead; the box's walls are `verb_box`'s.
//!
//! A project that runs on gro links the checkout's `node_modules`
//! whole, where Gro's embedded library finds its peers. One that falls back
//! plants its own `@fuzdev/gro` at gro's version, or is a checkout of Gro
//! with a stub build, and finds on `PATH` a committed `node` that records
//! what it was run with.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gro_runtime::BINARY_NAME;
use gro_runtime::net_testing::site::Site;
use support::{Scratch, checkout_node_modules, fgro_command, spawn, version};

/// The variables the verb reads, cleared so the harness's own don't leak in.
const VERB_VARS: [&str; 4] = [
    "GRO_FALLBACK",
    "NODE_ENV",
    "PUBLIC_LOG_LEVEL",
    "FAKE_NODE_RECORD",
];

/// A project named `name` with `files`, its `package.json` a project's,
/// linking the checkout's `node_modules` whole.
fn linked_project(name: &str, files: &[(&str, &str)]) -> Scratch {
    let mut all = vec![("package.json", r#"{"name": "p", "type": "module"}"#)];
    all.extend_from_slice(files);
    let project = Scratch::new(name, &all);
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    project
}

/// `fgro` with `args` in `dir`, the verb's variables cleared.
fn fgro_in(dir: &Path, args: &[&str]) -> Command {
    let mut command = fgro_command(args);
    command.current_dir(dir);
    for name in VERB_VARS {
        command.env_remove(name);
    }
    command
}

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

/// Bare `gro` lists Gro's builtins and `-v` prints Gro's version, both
/// natively, and `--version` keeps gro's own line.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn every_first_argument_but_the_binary_s_own_is_a_command_of_gro_s() {
    let project = linked_project("verb_routing", &[]);
    let (code, stdout, stderr) = run(fgro_in(&project.0, &[]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        format!("{stdout}{stderr}").contains("builtin tasks"),
        "{stdout}{stderr}"
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["-v"]));
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        format!("{stdout}{stderr}").contains(&format!("v{}", version())),
        "{stdout}{stderr}"
    );
    let (code, stdout, _) = run(fgro_in(&project.0, &["--version"]));
    assert_eq!(code, Some(0));
    assert!(stdout.starts_with(&format!("{BINARY_NAME} ")), "{stdout}");
    let (code, stdout, _) = run(fgro_in(&project.0, &["--help"]));
    assert_eq!(code, Some(0));
    assert!(stdout.contains("<command>"), "{stdout}");
}

/// A bare `gro` and `gro -v` are answered natively, the bytes Gro's CLI
/// prints on gro, plain when piped and colored under `FORCE_COLOR=1`, as
/// Gro's CLI decides its colors, reading neither the config nor Gro's
/// peers, so a broken config and a project that installs no peers fail
/// neither, as neither fails the refusal of a name that's no builtin in a
/// project that installs no Gro, and printing no note of the box's for a linked
/// `node_modules`, nor holding stdio to the box's rules; any other spelling
/// of `-v`, like `--v`, runs Gro's CLI, which fails on each, and so do both
/// under a `PUBLIC_LOG_LEVEL` that's set, which Gro's CLI applies.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn the_listing_and_v_are_answered_natively() {
    let label = "[gro]";
    let version_line = format!("{label} v{}\n", version());
    let broken = ("gro.config.ts", "export default {\n");
    let unlinked = Scratch::new(
        "verb_native",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            broken,
        ],
    );
    let linked = linked_project("verb_native_linked", &[broken]);
    for project in [&unlinked, &linked] {
        let (code, stdout, stderr) = run(fgro_in(&project.0, &["-v"]));
        assert_eq!(
            (code, stdout, stderr),
            (Some(0), version_line.clone(), String::new())
        );
        let (code, stdout, stderr) = run(fgro_in(&project.0, &[]));
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{stdout}");
        assert!(
            stdout.starts_with(&format!("{label} \n\n"))
                && stdout.ends_with(" defaults to src/\n\n"),
            "{stdout}"
        );
        let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
        assert_eq!(code, Some(1), "{stdout}{stderr}");
    }
    // a name that's no builtin is named as one, not as a missing peer, and so
    // is a command only a build with no snapshot has, given what it takes there
    let made = unlinked.0.join("made");
    let made = made.to_str().unwrap();
    for project in [&unlinked, &linked] {
        for args in [
            &["nope"][..],
            &["make-snapshot", ".", made],
            &["make-embed", ".", made],
            &["make-script-cache", "run", made],
        ] {
            let (code, stdout, stderr) = run(fgro_in(&project.0, args));
            assert_eq!((code, stdout.as_str()), (Some(1), ""), "{stderr}");
            let refusal = format!("error: no builtin `{}`; the builtins are build, ", args[0]);
            assert!(stderr.starts_with(&refusal), "{stderr}");
        }
    }
    assert!(!Path::new(made).exists());
    // colored, each in the bytes Gro's CLI colors them with
    let colored = |args: &[&str]| {
        let mut command = fgro_in(&unlinked.0, args);
        command.env("FORCE_COLOR", "1");
        run(command)
    };
    assert_eq!(
        colored(&["-v"]),
        (
            Some(0),
            format!(
                "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m \x1b[90mv\x1b[39m\x1b[36m{}\x1b[39m\n",
                version()
            ),
            String::new()
        )
    );
    let (code, stdout, stderr) = colored(&[]);
    assert_eq!((code, stderr.as_str()), (Some(0), ""), "{stdout}");
    assert!(
        stdout.starts_with("\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m \n\n")
            && stdout.contains("\n\x1b[36mcheck")
            && stdout.contains("\n\x1b[90mRun a builtin:\x1b[39m "),
        "{stdout}"
    );
    // a log level that's set leaves both to Gro's CLI, which needs Gro's
    // peers, and which applies it, or refuses one that's none as the Node
    // gro does
    let configured = linked_project("verb_native_level", &[]);
    let leveled = |args: &[&str], level: &str| {
        let mut command = fgro_in(&configured.0, args);
        command.env("PUBLIC_LOG_LEVEL", level);
        run(command)
    };
    for args in [&[][..], &["-v"]] {
        let (code, stdout, stderr) = leveled(args, "warn");
        assert_eq!((code, stdout.as_str()), (Some(0), ""), "{args:?}: {stderr}");
        assert!(!stderr.contains("[gro]"), "{args:?}: {stderr}");
        let (code, stdout, stderr) = leveled(args, "bogus");
        assert_eq!(code, Some(1), "{args:?}: {stdout}{stderr}");
        assert!(
            stderr.contains(
                "`PUBLIC_LOG_LEVEL` is 'bogus', not one of off, error, warn, info, debug"
            ),
            "{args:?}: {stderr}"
        );
    }
    // an empty one is unset, so both are still answered natively
    assert_eq!(leveled(&["-v"], ""), (Some(0), version_line, String::new()));
    // a socket on stdin, which the box refuses, refuses `--v` and not `-v`
    for (args, code) in [(&["-v"][..], 0), (&["--v"], 2)] {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let output = fgro_in(&linked.0, args)
            .stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(
                socket,
            )))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
    }
}

/// `format --check` reads the project with no write, and fails on a file
/// it would format; the grant flags never reach gro's args, where the
/// Node gro would warn of them.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn format_check_runs_on_the_binary() {
    let project = linked_project("verb_format", &[("src/lib/a.ts", "export const a = 1;\n")]);
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["format", "--allow-env=HOME", "--check"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("grant flags"), "{stderr}");
    std::fs::write(project.0.join("src/lib/b.ts"), "export const   b=1\n").unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["format", "--check"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(
        std::fs::read_to_string(project.0.join("src/lib/b.ts")).unwrap(),
        "export const   b=1\n"
    );
}

/// Gro's CLI on gro colors its logger and its printed styles only as both
/// streams are colored, plain when piped and colored under
/// `FORCE_COLOR=1`, and logs at the level `PUBLIC_LOG_LEVEL` sets, which
/// gro reads natively and hands it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn the_cli_s_colors_and_level_follow_the_process() {
    let project = linked_project(
        "verb_colors_level",
        &[("src/lib/a.ts", "export const a = 1;\n")],
    );
    let format_check = |vars: &[(&str, &str)]| {
        let mut command = fgro_in(&project.0, &["format", "--check"]);
        command.envs(vars.iter().copied());
        run(command)
    };
    for vars in [&[][..], &[("NO_COLOR", "1")], &[("FORCE_COLOR", "0")]] {
        let (code, stdout, stderr) = format_check(vars);
        assert_eq!(code, Some(0), "{vars:?}: {stdout}{stderr}");
        assert!(
            stdout.contains("[format] invoking format"),
            "{vars:?}: {stdout}"
        );
        assert!(
            !stdout.contains('\x1b') && !stderr.contains('\x1b'),
            "{vars:?}: {stdout}{stderr}"
        );
    }
    let (code, stdout, stderr) = format_check(&[("FORCE_COLOR", "1")]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "\x1b[90m[\x1b[39m\x1b[35mformat\x1b[39m\x1b[90m]\x1b[39m invoking \x1b[36mformat\x1b[39m"
        ),
        "{stdout}"
    );
    let (code, stdout, stderr) = format_check(&[("PUBLIC_LOG_LEVEL", "error")]);
    assert_eq!((code, stdout.as_str()), (Some(0), ""), "{stderr}");
    let (code, stdout, stderr) = format_check(&[("PUBLIC_LOG_LEVEL", "bogus")]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("`PUBLIC_LOG_LEVEL` is 'bogus', not one of off, error, warn, info, debug"),
        "{stderr}"
    );
}

/// `gen --check` runs the project's genfiles with no write to the
/// project, which `gen` grants: a genfile's own write is refused there,
/// failing the run, and made under `gen`, beneath a top-level directory,
/// which the box writes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn gen_check_holds_a_genfile_to_reads() {
    let genfile = "import { fs } from '@fuzdev/gro/fs.ts';\n\
                   export const gen = async () => {\n\
                   \tawait fs.project.write('src/lib/wrote.txt', 'x');\n\
                   \treturn '// w\\n';\n\
                   };\n";
    let project = linked_project(
        "verb_gen",
        &[("src/lib/w.gen.ts", genfile), ("src/lib/w.ts", "// w\n")],
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("fs refused a write"), "{stdout}{stderr}");
    assert!(!project.0.join("src/lib/wrote.txt").exists());
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(project.0.join("src/lib/wrote.txt").exists());
}

/// A genfile fetches from a host `gen` is granted by its flag, where the machine
/// makes the run a process list, and from none without it, which the import is
/// refused for. Where it makes none, the flag is refused before anything runs, since
/// `gen` may start programs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_genfile_fetches_from_a_granted_host() {
    let site = Site::start().unwrap();
    let genfile = format!(
        "import {{ net }} from '@fuzdev/gro/net.ts';\n\
         export const gen = async () =>\n\
         \t`// ${{await (await net.fetch('{}/ok')).text()}}\\n`;\n",
        site.origin
    );
    let project = linked_project(
        "verb_gen_net",
        &[
            ("src/lib/n.gen.ts", genfile.as_str()),
            ("src/lib/n.ts", "// ok\n"),
        ],
    );
    let grant = format!("--allow-net={}", site.host);
    let args = ["gen", &grant, "--check"];
    if support::needs_a_process_list("a_genfile_fetches_from_a_granted_host") {
        let (code, stdout, stderr) = run(fgro_in(&project.0, &args));
        assert_eq!(code, Some(0), "{stdout}{stderr}");
    }
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("it needs the grant 'net', which this run doesn't grant"),
        "{stdout}{stderr}"
    );
    for refusing in [
        support::refusing_namespaces,
        support::refusing_a_process_list,
    ] {
        let mut command = support::wrapped_fgro_command(refusing(), &args);
        command.current_dir(&project.0);
        for name in VERB_VARS {
            command.env_remove(name);
        }
        let (code, stdout, stderr) = run(command);
        assert_eq!((code, &*stdout), (Some(2), ""), "{stderr}");
        assert!(
            stderr.contains(
                "\nerror: --allow-net beside the programs gro gen starts needs a process list of \
                 the run's own, and this machine refuses one ("
            ) && stderr.contains(
                "): those programs could read the command line of every process you can see, for \
                 the run to send. Drop --allow-net, have this machine allow the list, or run it \
                 in no box: the Node gro is the unconfined spelling, and this project installs \
                 none: npm i -D @fuzdev/gro\n"
            ),
            "{stderr}"
        );
    }
}

/// A genfile that narrows to `*` under a grant of less is refused, with the hint a run
/// of its own gives.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_genfile_refused_every_host_hints_at_both_ways_out() {
    if !support::needs_a_process_list("a_genfile_refused_every_host_hints_at_both_ways_out") {
        return;
    }
    let genfile = "import { net } from '@fuzdev/gro/net.ts';\n\
                   export const gen = () => `// ${typeof net.narrow({hosts: ['*']})}\\n`;\n";
    let project = linked_project(
        "verb_gen_net_star",
        &[
            ("src/lib/n.gen.ts", genfile),
            ("src/lib/n.ts", "// object\n"),
        ],
    );
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["gen", "--allow-net=*.b.test", "--check"],
    ));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    let hints: Vec<&str> = stderr
        .lines()
        .filter(|line| line.starts_with("hint: "))
        .collect();
    assert_eq!(
        hints,
        [
            "hint: only a run granted '*' narrows to '*': add --allow-net='*' to grant what net \
             refused, or narrow to the hosts the run is granted",
            "hint: grant flags go right after the command word, before any path or other arg",
        ],
        "{stdout}{stderr}"
    );
}

/// A genfile reads `HOME`, which `gen` grants, in the box of `gen --check`,
/// and no variable its grants leave out.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn gen_check_reads_home_and_no_other_variable() {
    let genfile = |name: &str| {
        format!(
            "import {{ env }} from '@fuzdev/gro/env.ts';\n\
             export const gen = () => `// ${{typeof env.get('{name}')}}\\n`;\n"
        )
    };
    let project = linked_project(
        "verb_gen_home",
        &[
            ("src/lib/h.gen.ts", genfile("HOME").as_str()),
            ("src/lib/h.ts", "// string\n"),
        ],
    );
    let check = || {
        let mut command = fgro_in(&project.0, &["gen", "--check"]);
        command.env("GRO_TEST_OTHER", "x");
        run(command)
    };
    let (code, stdout, stderr) = check();
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    std::fs::write(
        project.0.join("src/lib/h.gen.ts"),
        genfile("GRO_TEST_OTHER"),
    )
    .unwrap();
    let (code, stdout, stderr) = check();
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("not_granted: GRO_TEST_OTHER"),
        "{stdout}{stderr}"
    );
}

/// A build with no snapshot refuses a command of Gro's that would run on
/// gro, before anything runs: started from source, the runtime
/// reads its JS from the build tree, which the run's box doesn't admit. The
/// tests' own way to run `gro run` in no box there doesn't change it.
#[cfg(not(feature = "snapshot"))]
#[test]
fn a_plain_build_refuses_a_command_of_gro_s() {
    let project = linked_project("verb_plain", &[]);
    let mut command = fgro_in(&project.0, &["format", "--check"]);
    command.env(support::GRO_TEST_UNBOXED, "1");
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: {BINARY_NAME} format runs in a kernel box, which starts only from a startup \
             snapshot embedded in the binary, and this build has none: started from source, the \
             runtime reads its JS from the build tree, outside the box. Build {BINARY_NAME} with \
             its snapshot: cargo xtask build\n"
        )
    );
}

/// A build with no snapshot still answers `gro -v` and a bare `gro`,
/// natively, since neither runs in the box, once the policy file is read:
/// what it needs is the kernel's
/// Landlock at the box's floor, below which they're refused, or under
/// `GRO_FALLBACK=all` fall back, as every command is, as CI's rust job has it.
#[cfg(not(feature = "snapshot"))]
#[test]
fn a_plain_build_answers_the_listing_and_v() {
    let project = Scratch::new(
        "verb_plain_native",
        &[("package.json", r#"{"name": "p", "type": "module"}"#)],
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["-v"]));
    assert_eq!(
        (code, stdout, stderr),
        (Some(0), format!("[gro] v{}\n", version()), String::new())
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &[]));
    assert_eq!((code, stderr.as_str()), (Some(0), ""), "{stdout}");
    assert!(stdout.contains(" builtin tasks:\n"), "{stdout}");
    // any other spelling runs Gro's CLI, which a plain build refuses
    let (code, _, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(1), "{stderr}");
    // and so does either under a log level that's set, which Gro's CLI applies
    for args in [&[][..], &["-v"]] {
        let mut command = fgro_in(&project.0, args);
        command.env("PUBLIC_LOG_LEVEL", "info");
        let (code, _, stderr) = run(command);
        assert_eq!(code, Some(1), "{args:?}: {stderr}");
    }
    // a policy file that's refused refuses both, as every command
    std::fs::write(project.0.join("gro.policy.json"), "nope").unwrap();
    for args in [&[][..], &["-v"]] {
        let (code, stdout, stderr) = run(fgro_in(&project.0, args));
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{args:?}: {stderr}");
        assert!(stderr.contains("gro.policy.json"), "{args:?}: {stderr}");
    }
}

/// A project that installs `@fuzdev/gro` at `gro_version`, built or not.
fn planted_project(name: &str, gro_version: &str, built: bool) -> Scratch {
    let package = format!(r#"{{"name": "@fuzdev/gro", "version": "{gro_version}"}}"#);
    let mut files = vec![
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("node_modules/@fuzdev/gro/package.json", package.as_str()),
    ];
    if built {
        files.push(("node_modules/@fuzdev/gro/dist/src/invoke.js", "throw 1;\n"));
    }
    Scratch::new(name, &files)
}

/// The directory of the fake `node`, which records its args and its
/// working directory in the file `FAKE_NODE_RECORD` names, a variable only
/// the whole environment passes, then exits 7. It's committed, not written
/// by the test, since a file just written can't run while another
/// thread's fork holds it open for writing (`ETXTBSY`).
fn fake_node_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verb/bin")
}

/// `fgro` with `args` in the planted `project`, `PATH` the fake `node`'s
/// directory alone, recording in the project's `record.txt`.
fn planted_fgro(project: &Scratch, args: &[&str]) -> Command {
    let mut command = fgro_in(&project.0, args);
    command
        .env("PATH", fake_node_dir())
        .env("FAKE_NODE_RECORD", project.0.join("record.txt"));
    command
}

/// The strict mode's refusal of `command` in a planted project that installs
/// Gro `0.0.1-older`, as its line on stderr starts.
fn mismatch_refusal(command: &str) -> String {
    let version = version();
    format!(
        "error: {BINARY_NAME} refuses running the project's Node gro, which its files pick, \
         unless GRO_FALLBACK=all: the project installed @fuzdev/gro 0.0.1-older, and this is \
         {version}, so the project's own runs. Install @fuzdev/gro@{version} to run this one, or \
         run node_modules/.bin/gro {command} for the project's, unconfined"
    )
}

/// A command gro leaves to Node execs `node` from `PATH` over the
/// installed Gro's `dist/src/invoke.js` with its loader registered, the
/// command line as written, grant flags included, in the same directory
/// and with the whole environment, after one line saying why.
#[test]
fn a_fallback_execs_the_installed_node_gro() {
    let project = planted_project("verb_fallback", &version(), true);
    let (code, stdout, stderr) = run(planted_fgro(&project, &["dev", "--allow-read=.", "--x"]));
    assert_eq!(code, Some(7), "{stdout}{stderr}");
    let gro = project.0.join("node_modules/@fuzdev/gro");
    assert_eq!(
        stderr,
        format!(
            "note: {BINARY_NAME} dev runs on the Node gro in node_modules/@fuzdev/gro {}, which \
             confines nothing, because `dev` declares no grants: it serves and watches the \
             project with Vite and its plugins\n",
            version()
        )
    );
    let record = std::fs::read_to_string(project.0.join("record.txt")).unwrap();
    let lines: Vec<&str> = record.lines().collect();
    assert_eq!(lines[0], "--import");
    assert!(
        lines[1].starts_with("data:text/javascript,import%20%7BregisterHooks%7D"),
        "{record}"
    );
    let invoke = gro.join("dist/src/invoke.js");
    assert_eq!(
        lines[2..],
        [
            "--experimental-import-meta-resolve",
            "-C",
            "development",
            invoke.to_str().unwrap(),
            "dev",
            "--allow-read=.",
            "--x",
            project.0.to_str().unwrap(),
        ]
    );
}

/// A fallback reads no policy file, nor does deciding one: beside a file that
/// would refuse a run, and beside one accepting a package, another installed
/// Gro decides it the same under `GRO_FALLBACK=all`, and the strict mode, the
/// default, refuses it the same.
#[test]
fn a_fallback_reads_no_policy() {
    for policy in [
        None,
        Some("nope"),
        Some(r#"{"packages": {"@fuzdev/fuz_util": {"stdout": true}}}"#),
    ] {
        let project = planted_project("verb_fallback_policy", "0.0.1-older", true);
        if let Some(policy) = policy {
            std::fs::write(project.0.join("gro.policy.json"), policy).unwrap();
        }
        let mut command = planted_fgro(&project, &["check"]);
        command.env("GRO_FALLBACK", "all");
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(7), "{policy:?}: {stdout}{stderr}");
        assert_eq!(stderr.lines().count(), 1, "{policy:?}: {stderr}");
        assert!(project.0.join("record.txt").exists());
        let (code, _, stderr) = run(planted_fgro(&project, &["check"]));
        assert_eq!(code, Some(2), "{policy:?}: {stderr}");
        assert!(
            stderr.starts_with(&mismatch_refusal("check")),
            "{policy:?}: {stderr}"
        );
    }
}

/// A command of Gro's reads the project's policy file as it starts, its own
/// `--help`, the listing, and `-v` included, the last two answered natively:
/// a file that's refused refuses it, exit 2, before any of it, and the rest
/// run beside one that isn't.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_command_reads_the_policy_before_it_runs() {
    let project = linked_project("verb_policy", &[("src/lib/a.ts", "export const a = 1;\n")]);
    let path = project.0.join("gro.policy.json");
    for args in [
        &["format", "--check"][..],
        &["format", "--help"],
        &[],
        &["-v"],
    ] {
        std::fs::write(&path, r#"{"packages": {}, "x": 1}"#).unwrap();
        let (code, stdout, stderr) = run(fgro_in(&project.0, args));
        assert_eq!(code, Some(2), "{args:?}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{args:?}");
        assert_eq!(
            stderr,
            format!(
                "error: {}: x isn't a key here: the ones taken are \"packages\" and \"tasks\"\n",
                path.display()
            ),
            "{args:?}"
        );
        std::fs::write(&path, r#"{"packages": {"gone": {"stdout": true}}}"#).unwrap();
        let (code, stdout, stderr) = run(fgro_in(&project.0, args));
        assert_eq!(code, Some(0), "{args:?}: {stdout}{stderr}");
    }
}

/// A genfile's package is granted what the policy file accepts it, and
/// refused the rest under `gen` as under `gro run`: what the file could accept
/// with a hint, what it can't saying so and naming the fix that needs no
/// acceptance, and neither naming the Node gro.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_genfile_s_package_is_accepted_under_gen() {
    let project = Scratch::new(
        "verb_policy_gen",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "node_modules/dep/package.json",
                r#"{"name": "dep", "type": "module", "exports": "./index.js"}"#,
            ),
            (
                "node_modules/dep/index.js",
                "export const load = (name) => import(`@fuzdev/gro/${name}.ts`);\n",
            ),
            (
                "src/lib/w.gen.ts",
                "import { load } from 'dep';\n\
                 const got = await load('stdout').then((ns) => typeof ns.stdout, (e) => e.message);\n\
                 const refused = await load('env').catch((e) => e.message);\n\
                 console.log(`got ${got}`);\n\
                 console.log(`refused ${refused}`);\n\
                 export const gen = () => '// w\\n';\n",
            ),
            ("src/lib/w.ts", "// w\n"),
        ],
    );
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        let link = project.0.join("node_modules").join(package);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(checkout_node_modules().join(package), link).unwrap();
    }
    let path = project.0.join("gro.policy.json");
    let cannot = "refused cannot import '@fuzdev/gro/env.ts' from";
    let env = "which package 'dep' isn't granted: gro.policy.json can't accept 'env' for a \
               package yet. Fix: hand the package what it needs from the project's code, or use a \
               version of 'dep' that doesn't import it\n";
    std::fs::write(&path, r#"{"packages": {"dep": {"stdout": true}}}"#).unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(output.contains("got object"), "{output}");
    assert!(output.contains(cannot) && output.contains(env), "{output}");
    assert!(!output.contains("hint: set packages"), "{output}");
    assert!(!output.contains("Node gro"), "{output}");
    std::fs::write(&path, r#"{"packages": {"dep": {"exit": true}}}"#).unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(
        output.contains("which package 'dep' isn't granted: gro.policy.json doesn't accept it\n"),
        "{output}"
    );
    assert!(!output.contains("Node gro"), "{output}");
    assert!(
        output.contains(
            "hint: set packages[\"dep\"].stdout to true in the project's gro.policy.json to grant \
             what packages imported\n"
        ),
        "{output}"
    );
}

/// The strict mode, unset or `GRO_FALLBACK=command`, refuses a fallback
/// another installed Gro decides, running nothing, naming each way through;
/// `GRO_FALLBACK=all` runs it; any value it doesn't take is refused before
/// anything runs; and a fallback with no built Gro, or none at all, is
/// refused.
#[test]
fn a_fallback_is_refused_before_anything_runs() {
    let older = planted_project("verb_strict", "0.0.1-older", true);
    for policy in [None, Some("command")] {
        let mut command = planted_fgro(&older, &["check"]);
        if let Some(policy) = policy {
            command.env("GRO_FALLBACK", policy);
        }
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(2), "{policy:?}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{policy:?}");
        assert_eq!(
            stderr,
            format!("{}\n", mismatch_refusal("check")),
            "{policy:?}"
        );
        assert!(!older.0.join("record.txt").exists(), "{policy:?}");
    }
    let mut command = planted_fgro(&older, &["check"]);
    command.env("GRO_FALLBACK", "all");
    let (code, _, stderr) = run(command);
    assert_eq!(code, Some(7), "{stderr}");
    assert!(older.0.join("record.txt").exists());
    for value in ["", "none"] {
        let mut command = planted_fgro(&older, &["dev"]);
        command.env("GRO_FALLBACK", value);
        let (code, _, stderr) = run(command);
        assert_eq!(code, Some(2), "{value:?}: {stderr}");
        assert_eq!(
            stderr,
            format!("error: GRO_FALLBACK is \"{value}\", and it takes all or command\n")
        );
    }
    let unbuilt = planted_project("verb_unbuilt", &version(), false);
    let (code, _, stderr) = run(planted_fgro(&unbuilt, &["dev"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.ends_with(
            "dist/src/invoke.js is missing: the installed @fuzdev/gro isn't built, \
             or is older than this gro\n"
        ),
        "{stderr}"
    );
    assert!(!unbuilt.0.join("record.txt").exists());
    let none = Scratch::new("verb_no_gro", &[("package.json", "{\"name\": \"p\"}")]);
    let (code, _, stderr) = run(fgro_in(&none.0, &["dev"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.ends_with("this project installs none: npm i -D @fuzdev/gro\n"),
        "{stderr}"
    );
}

/// A checkout of Gro, its `package.json` naming Gro's package at another
/// version than gro's, with `dist/src/invoke.js` and `dist/src/loader.js` when
/// `built`.
fn checkout_project(name: &str, built: bool) -> Scratch {
    let mut files = vec![(
        "package.json",
        r#"{"name": "@fuzdev/gro", "version": "0.0.1-other", "type": "module"}"#,
    )];
    if built {
        files.push(("dist/src/invoke.js", "throw 1;\n"));
        files.push(("dist/src/loader.js", "throw 1;\n"));
    }
    Scratch::new(name, &files)
}

/// In Gro's own checkout, which installs no Gro, a fallback execs `node`
/// over the checkout's own `dist/src/invoke.js` with its `dist/src/loader.js`
/// registered, as for an installed Gro, after one line naming the build,
/// under `GRO_FALLBACK=command` too, whatever the checkout's version.
#[test]
fn a_fallback_in_gro_s_own_checkout_execs_its_build() {
    let project = checkout_project("verb_checkout_fallback", true);
    let loader = project.0.join("dist/src/loader.js");
    let invoke = project.0.join("dist/src/invoke.js");
    for policy in [None, Some("command")] {
        let mut command = planted_fgro(&project, &["task", "--allow-read=.", "src/a b.task.ts"]);
        if let Some(policy) = policy {
            command.env("GRO_FALLBACK", policy);
        }
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(7), "{policy:?}: {stdout}{stderr}");
        assert_eq!(
            stderr,
            format!(
                "note: {BINARY_NAME} task runs on the Node gro in ./dist, this checkout's own \
                 build, which confines nothing, because gro.policy.json's tasks don't list src/a \
                 b.task.ts; gro runs a task listed there, in the kernel box\n"
            )
        );
        let record = std::fs::read_to_string(project.0.join("record.txt")).unwrap();
        let lines: Vec<&str> = record.lines().collect();
        assert_eq!(lines[0], "--import");
        // the loader's file URL, its `/` encoded as `encodeURIComponent` does
        assert!(
            lines[1].contains(&loader.to_str().unwrap().replace('/', "%2F")),
            "{record}"
        );
        assert_eq!(
            lines[2..],
            [
                "--experimental-import-meta-resolve",
                "-C",
                "development",
                invoke.to_str().unwrap(),
                "task",
                "--allow-read=.",
                "src/a b.task.ts",
                project.0.to_str().unwrap(),
            ],
            "{policy:?}"
        );
        std::fs::remove_file(project.0.join("record.txt")).unwrap();
    }
}

/// In Gro's own checkout with no build, or a partial one, a fallback is
/// refused before anything runs, naming the missing file and the build.
#[test]
fn a_fallback_in_an_unbuilt_checkout_is_refused() {
    let project = checkout_project("verb_checkout_unbuilt", false);
    let refusal = |file: &str| {
        format!(
            "error: {BINARY_NAME} dev runs on the Node gro, and {} is missing: this checkout of \
             @fuzdev/gro isn't built. Build it with npm i and npm run bootstrap\n",
            project.0.join("dist/src").join(file).display()
        )
    };
    let (code, _, stderr) = run(planted_fgro(&project, &["dev"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(stderr, refusal("invoke.js"));
    std::fs::create_dir_all(project.0.join("dist/src")).unwrap();
    std::fs::write(project.0.join("dist/src/invoke.js"), "").unwrap();
    let (code, _, stderr) = run(planted_fgro(&project, &["dev"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(stderr, refusal("loader.js"));
    assert!(!project.0.join("record.txt").exists());
}

/// The working directory is the project's root: one with no
/// `package.json`, or one that only marks a module type, is refused.
#[test]
fn the_working_directory_holds_a_project() {
    let empty = Scratch::new("verb_no_package", &[("a.txt", "")]);
    let (code, _, stderr) = run(fgro_in(&empty.0, &["check"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.ends_with("holds no package.json\n"), "{stderr}");
    let marker = Scratch::new("verb_marker", &[("package.json", r#"{"type": "module"}"#)]);
    let (code, _, stderr) = run(fgro_in(&marker.0, &[]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("only marks a module type"), "{stderr}");
}

/// A bare `gro` and `gro -v` in a project that installs another Gro fall
/// back to it under `GRO_FALLBACK=all` as every command does, the note
/// naming its version, and the strict mode, the default, refuses them
/// before anything runs.
#[test]
fn a_mismatched_gro_runs_the_listing_and_v() {
    let older = planted_project("verb_native_mismatch", "0.0.1-older", true);
    let record = older.0.join("record.txt");
    for args in [&[][..], &["-v"]] {
        let mut command = planted_fgro(&older, args);
        command.env("GRO_FALLBACK", "all");
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(7), "{args:?}: {stdout}{stderr}");
        assert!(stderr.contains("0.0.1-older"), "{args:?}: {stderr}");
        assert!(record.exists(), "{args:?}");
        std::fs::remove_file(&record).unwrap();
        let (code, stdout, stderr) = run(planted_fgro(&older, args));
        assert_eq!(code, Some(2), "{args:?}: {stdout}{stderr}");
        assert!(
            stderr.starts_with(&format!(
                "error: {BINARY_NAME} refuses running the project's Node gro, which its files \
                 pick, unless GRO_FALLBACK=all: "
            )),
            "{args:?}: {stderr}"
        );
        assert!(!record.exists(), "{args:?}");
    }
}

/// The fallback runs the `node` its `PATH` walk finds, never one in a
/// `node_modules/.bin` entry, where a project can plant one.
#[test]
fn a_fallback_skips_a_node_the_project_plants() {
    let project = planted_project("verb_planted_node", &version(), true);
    std::fs::create_dir_all(project.0.join("node_modules/.bin")).unwrap();
    std::fs::write(
        project.0.join("node_modules/.bin/node"),
        "#!/bin/sh\nexit 9\n",
    )
    .unwrap();
    project.make_executable("node_modules/.bin/node");
    let mut command = planted_fgro(&project, &["dev"]);
    command.env(
        "PATH",
        format!(
            "{}:{}",
            project.0.join("node_modules/.bin").display(),
            fake_node_dir().display()
        ),
    );
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(7), "{stdout}{stderr}");
}

/// A command's run and `gro run`'s match the `development` condition unless
/// `NODE_ENV` is `production`, as the Node gro's loader does.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_command_s_run_matches_the_development_condition() {
    let package = r##"{"name": "p", "type": "module", "imports": {"#c": {"development": "./dev.js", "default": "./prod.js"}}}"##;
    let report = "import { which } from '#c';\nconsole.error(`which: ${which}`);\n";
    let config = format!("{report}export default (config: unknown) => config;\n");
    let project = Scratch::new(
        "verb_development",
        &[
            ("package.json", package),
            ("dev.js", "export const which = 'dev';\n"),
            ("prod.js", "export const which = 'prod';\n"),
            ("gro.config.ts", config.as_str()),
            ("r.js", report),
        ],
    );
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    // `--v`, which Gro's CLI reads as `-v`, runs it, where `-v` alone is
    // answered natively
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("which: dev"), "{stderr}");
    let mut production = fgro_in(&project.0, &["--v"]);
    production.env("NODE_ENV", "production");
    let (code, stdout, stderr) = run(production);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("which: prod"), "{stderr}");
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["run", "r.js"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("which: dev"), "{stderr}");
    let mut production = fgro_in(&project.0, &["run", "r.js"]);
    production.env("NODE_ENV", "production");
    let (code, stdout, stderr) = run(production);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stderr.contains("which: prod"), "{stderr}");
}

/// A run that fails after a Node built-in was refused, caught or not, a
/// bare name Node resolves as one included, says how to run the command on
/// the Node gro, or that the project installs none, as this one, which
/// links a `node_modules` with no Gro, does; one that fails otherwise
/// doesn't.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_refused_node_builtin_hints_at_the_node_gro() {
    let genfile = "export const gen = async () => {\n\
                   \ttry { await import('events'); } catch {}\n\
                   \tthrow new Error('the genfile failed');\n\
                   };\n";
    let project = linked_project("verb_node_hint", &[("src/lib/a b/n.gen.ts", genfile)]);
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["gen", "--allow-env=HOME", "src/lib/a b", "--check"],
    ));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.ends_with(
            "hint: a Node built-in's import was refused in this run; the Node gro runs it, \
             unconfined, and this project installs none: npm i -D @fuzdev/gro\n"
        ),
        "{stdout}{stderr}"
    );
    std::fs::write(
        project.0.join("src/lib/a b/n.gen.ts"),
        "export const gen = () => { throw new Error('the genfile failed'); };\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(!stderr.contains("hint:"), "{stderr}");
}

/// In Gro's own checkout, its `package.json` naming Gro's package, a
/// refused Node built-in's fix says Gro's source is written for Node, and
/// the hint names the checkout's own CLI.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn gro_s_own_checkout_runs_its_source_under_node() {
    let project = Scratch::new(
        "verb_gro_checkout",
        &[
            (
                "package.json",
                r#"{"name": "@fuzdev/gro", "type": "module"}"#,
            ),
            (
                "src/lib/node_reader.ts",
                "import 'node:fs/promises';\nexport const reader = 1;\n",
            ),
            (
                "src/lib/n.gen.ts",
                "import { reader } from './node_reader.ts';\nexport const gen = () => String(reader);\n",
            ),
        ],
    );
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["gen", "--allow-env=HOME", "src/lib", "--check"],
    ));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains(
            "src/lib/node_reader.ts: a node: specifier names a Node built-in, and there is no Node \
             compat. Gro's own source is written for Node. Fix: run this unconfined on the Node \
             gro from the checkout's root (./dist/src/gro.js <args>)\n"
        ),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.ends_with(
            "hint: a Node built-in's import was refused in this run; the Node gro runs it, \
             unconfined: ./dist/src/gro.js gen src/lib --check\n"
        ),
        "{stdout}{stderr}"
    );
}

/// In Gro's own checkout, a genfile importing a host module's own file in
/// `src/lib`, by a relative or a `#` specifier, gets the builtin, so the
/// Node file, which imports a Node built-in, never loads, and gen passes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn gro_s_own_checkout_imports_a_host_module_s_file_as_its_builtin() {
    let project = Scratch::new(
        "verb_gro_checkout_host",
        &[
            (
                "package.json",
                r##"{"name": "@fuzdev/gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
            ),
            (
                "src/lib/fs.ts",
                "import 'node:fs/promises';\nexport const fs = 1;\n",
            ),
            (
                "src/lib/n.gen.txt.ts",
                "import { fs } from './fs.ts';\nexport const gen = () => typeof fs.project;\n",
            ),
            (
                "src/lib/h.gen.txt.ts",
                "import { fs } from '#lib/fs.ts';\nexport const gen = () => typeof fs.project;\n",
            ),
        ],
    );
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "src/lib"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    for output in ["src/lib/n.txt", "src/lib/h.txt"] {
        assert_eq!(
            std::fs::read_to_string(project.0.join(output)).unwrap(),
            "object",
            "{output}: {stdout}{stderr}"
        );
    }
}

/// A flag's directory refused under a command of gro's names no `gro run`
/// help, and the command word is the closure's, past a flag before it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_command_s_refusals_name_the_command() {
    let project = linked_project("verb_refusals", &[]);
    let (code, _, stderr) = run(fgro_in(
        &project.0,
        &["format", "--allow-read=missing", "--check"],
    ));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with("error: a --allow-read directory doesn't exist: "),
        "{stderr}"
    );
    assert!(!stderr.contains("--help"), "{stderr}");
    let (code, _, stderr) = run(fgro_in(&project.0, &["--x=1", "task"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: {BINARY_NAME} task runs on the Node gro, because `task` lists the project's tasks"
        )),
        "{stderr}"
    );
}

/// A command whose project root, the working directory, is or holds the
/// home directory is refused before anything runs, its help included,
/// naming the command; a bare `gro` and `-v`, answered natively in no box,
/// and a fallback to the Node gro, which no box holds, aren't.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_command_s_root_that_is_or_holds_the_home_directory_is_refused() {
    let config = "console.log('ran');\nexport default {};\n";
    let project = linked_project("verb_home", &[("gro.config.ts", config)]);
    let root = project.0.canonicalize().unwrap();
    let shown = root.display();
    let at = |home: &Path, args: &[&str]| {
        let mut command = fgro_in(&project.0, args);
        command.env("HOME", home);
        run(command)
    };
    let (code, stdout, stderr) = at(&root, &["gen", "--check"]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: {BINARY_NAME} gen's project root, {shown}, is your home directory, since \
             {shown}/package.json is in the working directory, which a command of Gro's takes \
             as its root, and the run reads its root whole: run it from a project of its own, \
             or remove that package.json\n"
        )
    );
    let (code, stdout, stderr) = at(&root.join("sub"), &["gen", "--help"]);
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: {BINARY_NAME} gen's project root, {shown}, holds your home directory, since "
        )),
        "{stderr}"
    );
    for args in [&[][..], &["-v"]] {
        let (code, _, stderr) = at(&root, args);
        assert_eq!((code, stderr.as_str()), (Some(0), ""), "{args:?}");
    }
    // the listing of the project's tasks falls back, refused here for want
    // of a Node gro to run, never for the home directory
    let (code, _, stderr) = at(&root, &["task"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with(&format!("error: {BINARY_NAME} task runs on the Node gro")),
        "{stderr}"
    );
    // beside it, the command runs
    let (code, stdout, stderr) = at(&root.join("../elsewhere"), &["gen", "--check"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stdout.starts_with("ran\n"), "{stdout}{stderr}");
}

/// A `#` specifier the project's `"imports"` map to a Node built-in's bare
/// name is refused as the built-in: caught, it fails the command, its fix
/// naming Gro's host module, never the built-in's name, and the hint
/// names the Node gro. A `node:` specifier naming no built-in gro knows of
/// fails it too, saying so, with no hint.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_hash_specifier_mapped_to_a_node_builtin_hints_at_the_node_gro() {
    let config = "try { await import('#fs'); } catch {}\n\
                  export default (config: unknown) => config;\n";
    let project = linked_project(
        "verb_node_hint_imports",
        &[
            (
                "package.json",
                r##"{"name": "p", "type": "module", "imports": {"#fs": "fs"}}"##,
            ),
            ("gro.config.ts", config),
        ],
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains(
            ": the \"imports\" target \"fs\" for '#fs' names the Node built-in 'node:fs', and \
             there is no Node compat. Fix: import '@fuzdev/gro/fs.ts', Gro's host module for it, \
             or run this unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a \
             project that installs @fuzdev/gro)\n"
        ),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.ends_with(
            "hint: a Node built-in's import was refused in this run; the Node gro runs it, \
             unconfined, and this project installs none: npm i -D @fuzdev/gro\n"
        ),
        "{stdout}{stderr}"
    );
    let config = "try { await import('node:nonexistent'); } catch {}\n\
                  export default (config: unknown) => config;\n";
    let project = linked_project("verb_node_hint_unknown", &[("gro.config.ts", config)]);
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains(": it names no Node built-in that gro knows of. Fix: correct the name"),
        "{stdout}{stderr}"
    );
    assert!(!stderr.contains("hint:"), "{stdout}{stderr}");
}

/// The `node:` hint follows only a failed command of Gro's: a run that
/// refused a `node:` specifier and still passed, as a caught
/// `import.meta.resolve` of one does, prints none, and so does `gro run`, which has no
/// Node gro to name. A caught `import()` of one fails the command, listed
/// as a refusal, the hint after it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn the_node_hint_follows_only_a_failed_command() {
    let config = "try { import.meta.resolve('node:fs'); } catch {}\n\
                  export default (config: unknown) => config;\n";
    let project = linked_project("verb_node_hint_passed", &[("gro.config.ts", config)]);
    // `--v` runs Gro's CLI, which loads the config, where `-v` alone doesn't
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("hint:"), "{stderr}");
    let config = "try { await import('node:fs'); } catch {}\n\
                  export default (config: unknown) => config;\n";
    let project = linked_project("verb_node_hint_caught", &[("gro.config.ts", config)]);
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["--v"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    let refused = stderr
        .find("error: import() refused: cannot resolve 'node:fs' from ")
        .unwrap_or_else(|| panic!("{stderr}"));
    let fails = stderr
        .find("error: a refusal fails the run, whether or not the program caught it\n")
        .unwrap_or_else(|| panic!("{stderr}"));
    let hint = stderr
        .find("hint: a Node built-in's import was refused in this run; the Node gro runs it")
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(refused < fails && fails < hint, "{stderr}");
    let script = Scratch::new(
        "run_node_hint",
        &[(
            "a.mjs",
            "try { await import('node:fs'); } catch {}\nthrow new Error('x');\n",
        )],
    );
    let (code, stdout, stderr) = run(fgro_in(&script.0, &["run", "a.mjs"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(!stderr.contains("hint:"), "{stderr}");
}

/// A project task module that writes `contents` to the project's `path`,
/// catching a refusal, and then invokes each of `invokes`, catching a
/// refusal of each.
fn task_module(path: &str, invokes: &[&str]) -> String {
    let invokes: Vec<String> = invokes
        .iter()
        .map(|name| {
            format!(
                "\t\ttry {{ await invoke_task('{name}'); }} catch (e) {{ console.log('caught', e.message); }}\n"
            )
        })
        .collect();
    format!(
        "import {{ fs }} from '@fuzdev/gro/fs.ts';\n\
         export const task = {{\n\
         \tsummary: 'a task',\n\
         \trun: async ({{ invoke_task }}) => {{\n\
         \t\ttry {{ await fs.project.write('{path}', 'x'); }} catch (e) {{ console.log('caught', e.message); }}\n\
         {}\
         \t}}\n\
         }};\n",
        invokes.concat()
    )
}

/// The policy file the listed tasks' cases share.
const LISTED_POLICY: &str = r#"{"tasks": {
    "src/routes/post.task.ts": {"invokes": {"gen": {}}},
    "src/routes/read.task.ts": {},
    "src/routes/git.task.ts": {"invokes": {"gen": {}}},
    "src/routes/fmt.task.ts": {"invokes": {"gen": {}}},
    "src/routes/a.task.ts": {"invokes": {"gen": {}}}
}}"#;

/// A linked project with the listed tasks' policy, their tasks, and a
/// genfile.
fn listed_project(name: &str) -> Scratch {
    let post = task_module("src/routes/post.txt", &["gen"]);
    let read = task_module("src/routes/read.txt", &[]);
    let git = task_module(".git/planted", &[]);
    let fmt = task_module("src/routes/fmt.txt", &["format"]);
    let a = task_module("src/routes/a.txt", &["src/routes/b.task.ts"]);
    let b = task_module("src/routes/b.txt", &["test"]);
    linked_project(
        name,
        &[
            ("gro.policy.json", LISTED_POLICY),
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("src/routes/post.task.ts", post.as_str()),
            ("src/routes/read.task.ts", read.as_str()),
            ("src/routes/git.task.ts", git.as_str()),
            ("src/routes/fmt.task.ts", fmt.as_str()),
            ("src/routes/a.task.ts", a.as_str()),
            ("src/routes/b.task.ts", b.as_str()),
            ("src/routes/other.task.ts", read.as_str()),
            ("src/lib/w.gen.ts", "export const gen = () => '// w\\n';\n"),
        ],
    )
}

/// A `SIGINT`, `SIGTERM`, or `SIGHUP` ends a command that's the first process
/// of a pid namespace, as a container's is, with 128 plus its number, here a
/// listed task that never ends and has started no child. It needs
/// unprivileged user namespaces.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_command_that_is_the_first_process_exits_with_a_signal_s_code() {
    let project = linked_project(
        "verb_first_process",
        &[
            (
                "gro.policy.json",
                r#"{"tasks": {"src/routes/wait.task.ts": {}}}"#,
            ),
            (
                "src/routes/wait.task.ts",
                "export const task = {summary: 'waits', run: () => {\n\
                 \tconsole.log('ready');\n\
                 \treturn new Promise(() => setInterval(() => {}, 1000));\n\
                 }};\n",
            ),
        ],
    );
    for (signal, number) in support::ENDING_SIGNALS {
        let mut command =
            support::first_process_command(None, &["task", "src/routes/wait.task.ts"]);
        command.current_dir(&project.0);
        for name in VERB_VARS {
            command.env_remove(name);
        }
        support::take_trusted(&mut command);
        let mut task = support::FirstProcess::start(command);
        let printed = std::iter::from_fn(|| task.stdout.recv_timeout(support::DEADLINE).ok())
            .find(|line| line == "ready\n");
        assert!(
            printed.is_some(),
            "{signal}: {:?}",
            task.stderr.try_iter().collect::<Vec<_>>()
        );
        task.signal(signal);
        assert_eq!(task.code(signal), Some(128 + number), "{signal}");
    }
}

/// The lines a listed task's refused invoke prints, naming the entry.
fn unlisted_invoke(invoked: &str, entry: &str) -> String {
    format!(
        "invokes `{invoked}`, which gro.policy.json's tasks[\"{entry}\"].invokes doesn't list: \
         list it there."
    )
}

/// The line a caught refusal of an unlisted invoke of `entry`'s task fails
/// the run with.
fn unlisted_invoke_fails(entry: &str) -> String {
    format!(
        "an invoke gro.policy.json's tasks[\"{entry}\"].invokes doesn't list fails the run, \
         whether or not the task caught it"
    )
}

/// A task the policy file lists runs on gro in the run's box, by any
/// spelling of its path that names its key, holding the grants of the
/// builtins its entry lists: `gen`'s write on the project, with no note of
/// a fallback; `{}` reads the project alone, its caught refusal failing the
/// run, and the box keeps `.git` unwritable.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_listed_task_runs_on_gro_with_its_entry_s_grants() {
    let project = listed_project("verb_listed");
    let root = project.0.to_str().unwrap().to_owned();
    let up = format!(
        "../{}/src/routes/post.task.ts",
        project.0.file_name().unwrap().to_str().unwrap()
    );
    let absolute = format!("{root}/src/routes/post.task.ts");
    for path in [
        "src/routes/post.task.ts",
        "./src/routes/post.task.ts",
        absolute.as_str(),
        up.as_str(),
    ] {
        let _ = std::fs::remove_file(project.0.join("src/routes/post.txt"));
        let _ = std::fs::remove_file(project.0.join("src/lib/w.ts"));
        let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", path, "Title"]));
        let output = format!("{stdout}{stderr}");
        assert_eq!(code, Some(0), "{path}: {output}");
        assert!(!output.contains("runs on the Node gro"), "{path}: {output}");
        assert!(!output.contains("caught"), "{path}: {output}");
        assert_eq!(
            std::fs::read_to_string(project.0.join("src/routes/post.txt")).unwrap(),
            "x",
            "{path}"
        );
        assert_eq!(
            std::fs::read_to_string(project.0.join("src/lib/w.ts")).unwrap(),
            "// w\n",
            "{path}"
        );
    }
    // `{}`: the project is read-only to the run, so the caught refusal fails it
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", "src/routes/read.task.ts"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(output.contains("caught"), "{output}");
    assert!(!project.0.join("src/routes/read.txt").exists());
    // a write flag widens it, as any command's
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["task", "--allow-write=.", "src/routes/read.task.ts"],
    ));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(project.0.join("src/routes/read.txt").exists());
    // `.git` stays unwritable under `gen`'s write: the kernel box refuses it, as for any command
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", "src/routes/git.task.ts"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains("caught permission_denied"), "{output}");
    assert!(!project.0.join(".git/planted").exists());
}

/// A project linking the checkout's packages one by one, Gro's peers
/// among them, that installs `@fuzdev/gro` at this build's version, so a
/// command runs on gro and an unlisted task could fall back to its Node gro.
fn installed_linked_project(name: &str, files: &[(&str, &str)]) -> Scratch {
    let package = format!(r#"{{"name": "@fuzdev/gro", "version": "{}"}}"#, version());
    let mut all = vec![
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("node_modules/@fuzdev/gro/package.json", package.as_str()),
        ("node_modules/@fuzdev/gro/dist/src/invoke.js", "throw 1;\n"),
    ];
    all.extend_from_slice(files);
    let project = Scratch::new(name, &all);
    let checkout = checkout_node_modules();
    for entry in std::fs::read_dir(&checkout).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "@fuzdev" {
            for scoped in std::fs::read_dir(entry.path()).unwrap() {
                let scoped = scoped.unwrap();
                std::os::unix::fs::symlink(
                    scoped.path(),
                    project
                        .0
                        .join("node_modules/@fuzdev")
                        .join(scoped.file_name()),
                )
                .unwrap();
            }
        } else {
            std::os::unix::fs::symlink(entry.path(), project.0.join("node_modules").join(&name))
                .unwrap();
        }
    }
    project
}

/// A listed task whose module imports a module of Gro's that runs only on
/// Node is
/// refused with the fix that fits its run: in a project with a Node gro,
/// dropping its entry from the policy file, so `gro task` falls back to
/// it, never a command typed by hand, which would leave the entry in
/// place; in one with none, where that fallback is refused, the installed
/// Node gro's, as for any run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_listed_task_s_node_only_module_names_its_entry() {
    let files = [
        (
            "gro.policy.json",
            r#"{"tasks": {"src/routes/n.task.ts": {}}}"#,
        ),
        (
            "src/routes/n.task.ts",
            "import * as invoke from '@fuzdev/gro/invoke.ts';\n\
             export const task = {summary: 'n', run: () => console.log(typeof invoke)};\n",
        ),
    ];
    let refused = "it names Gro's module 'invoke.ts', which runs only on Node, so gro doesn't carry \
                   it, and a specifier of Gro's never resolves to a package. Fix: run this \
                   unconfined on the Node gro";
    let installed = installed_linked_project("verb_listed_node_only", &files);
    let (code, stdout, stderr) = run(fgro_in(&installed.0, &["task", "./src/routes/n.task.ts"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains(&format!(
            "{refused}, by dropping src/routes/n.task.ts from gro.policy.json's tasks, so gro \
             task falls back to it\n"
        )),
        "{stdout}{stderr}"
    );
    assert!(
        !stderr.contains("node_modules/.bin/gro"),
        "{stdout}{stderr}"
    );
    let none = linked_project("verb_listed_node_only_none", &files);
    let (code, stdout, stderr) = run(fgro_in(&none.0, &["task", "./src/routes/n.task.ts"]));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains(&format!(
            "{refused} (node_modules/.bin/gro <args> at the root of a project that installs \
             @fuzdev/gro)\n"
        )),
        "{stdout}{stderr}"
    );
    assert!(!stderr.contains("by dropping"), "{stdout}{stderr}");
}

/// A listed task's invoke of a builtin its entry doesn't list is refused
/// before the builtin runs, from the task and from a project task it
/// invokes by path, naming the entry, and fails the run though the task
/// caught it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_listed_task_s_unlisted_invoke_fails_the_run() {
    let project = listed_project("verb_listed_invoke");
    std::fs::write(project.0.join("src/lib/b.ts"), "export const   b=1\n").unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", "src/routes/fmt.task.ts"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(
        output.contains(&unlisted_invoke("format", "src/routes/fmt.task.ts")),
        "{output}"
    );
    assert!(
        output.contains(&unlisted_invoke_fails("src/routes/fmt.task.ts")),
        "{output}"
    );
    // the task wrote before it invoked, and `format` never ran
    assert!(project.0.join("src/routes/fmt.txt").exists());
    assert_eq!(
        std::fs::read_to_string(project.0.join("src/lib/b.ts")).unwrap(),
        "export const   b=1\n"
    );
    // invoked by path, the inner task is held to the outer one's entry
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", "src/routes/a.task.ts"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(
        output.contains(&unlisted_invoke("test", "src/routes/a.task.ts")),
        "{output}"
    );
    assert!(output.contains("src/routes/b.task.ts"), "{output}");
    assert!(
        output.contains(&unlisted_invoke_fails("src/routes/a.task.ts")),
        "{output}"
    );
    assert!(project.0.join("src/routes/b.txt").exists());
}

/// The run's plan reaches Gro's CLI as gro read it, whatever its strings
/// hold: a listed task whose key holds quotes and text outside ASCII,
/// U+2028 among it, is named by that key when its unlisted invoke fails
/// the run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_listed_task_s_key_reaches_gro_s_cli_as_written() {
    let entry = "src/routes/\u{e9}'\"\u{2028}.task.ts";
    let key = serde_json::to_string(entry).unwrap();
    let policy = format!("{{\"tasks\": {{{key}: {{}}}}}}");
    let task = task_module("src/routes/w.txt", &["gen"]);
    let project = linked_project(
        "verb_listed_plan",
        &[
            ("gro.policy.json", policy.as_str()),
            (".git/HEAD", "ref: refs/heads/main\n"),
            (entry, task.as_str()),
        ],
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", entry]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(
        output.contains(&unlisted_invoke_fails(&key[1..key.len() - 1])),
        "{output}"
    );
}

/// A task the policy file doesn't list runs on the Node gro, its reason
/// saying why and where the file could list it, under
/// `GRO_FALLBACK=command` too; here, with no Node gro, it's refused saying
/// so; `-A` after the command word is refused for a listed task, as for any
/// command gro runs in its box.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn an_unlisted_task_falls_back_and_a_listed_one_refuses_a() {
    let project = listed_project("verb_unlisted");
    for (path, reason) in [
        (
            "src/routes/other.task.ts",
            "gro.policy.json's tasks don't list src/routes/other.task.ts; gro runs a task listed \
             there, in the kernel box",
        ),
        (
            "node_modules/x/y.task.js",
            "node_modules/x/y.task.js is a package's task, which gro.policy.json can't list",
        ),
        (
            "../elsewhere.task.ts",
            "gro.policy.json's tasks don't list ../elsewhere.task.ts",
        ),
    ] {
        let (code, stdout, stderr) = run(fgro_in(&project.0, &["task", path]));
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{path}: {stderr}");
        assert_eq!(
            stderr,
            format!(
                "error: {BINARY_NAME} task runs on the Node gro, because {reason}, and this \
                 project installs none: npm i -D @fuzdev/gro\n"
            ),
            "{path}"
        );
    }
    let (code, stdout, stderr) = run(fgro_in(
        &project.0,
        &["task", "-A", "src/routes/post.task.ts"],
    ));
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert_eq!(
        stderr,
        "error: -A would run a command of Gro's unconfined, and gro runs each in a kernel box: the \
         Node gro is the unconfined spelling, and this project installs none: npm i -D @fuzdev/gro\n"
    );
    assert!(!project.0.join("src/routes/post.txt").exists());
}

/// In a project that installs a Gro, an unlisted task, `-A` included, falls
/// back to it after the note, under every policy; a listed one falls back for
/// another installed version under `GRO_FALLBACK=all`, which the strict mode,
/// the default, refuses; and a policy file that's refused refuses `gro task <path>`
/// whatever it lists, while a fallback of another command reads none.
#[test]
fn a_project_task_s_fallback_follows_the_policy_file() {
    let project = planted_project("verb_task_fallback", &version(), true);
    std::fs::write(project.0.join("gro.policy.json"), LISTED_POLICY).unwrap();
    let note = format!(
        "note: {BINARY_NAME} task runs on the Node gro in node_modules/@fuzdev/gro {}, which \
         confines nothing, because gro.policy.json's tasks don't list src/routes/other.task.ts; \
         gro runs a task listed there, in the kernel box\n",
        version()
    );
    for (args, policy) in [
        (&["task", "src/routes/other.task.ts"][..], None),
        (&["task", "./src/routes/other.task.ts"], Some("command")),
        (&["task", "src/routes/other.task.ts"], Some("all")),
        (&["task", "-A", "src/routes/other.task.ts"], None),
    ] {
        let _ = std::fs::remove_file(project.0.join("record.txt"));
        let mut command = planted_fgro(&project, args);
        if let Some(policy) = policy {
            command.env("GRO_FALLBACK", policy);
        }
        let (code, stdout, stderr) = run(command);
        assert_eq!(code, Some(7), "{args:?}: {stdout}{stderr}");
        assert_eq!(stderr, note, "{args:?}");
        assert!(project.0.join("record.txt").exists(), "{args:?}");
    }
    let older = planted_project("verb_task_older", "0.0.1-older", true);
    std::fs::write(older.0.join("gro.policy.json"), LISTED_POLICY).unwrap();
    let mut all = planted_fgro(&older, &["task", "src/routes/post.task.ts"]);
    all.env("GRO_FALLBACK", "all");
    let (code, _, stderr) = run(all);
    assert_eq!(code, Some(7), "{stderr}");
    assert!(
        stderr.contains("because the project installed @fuzdev/gro 0.0.1-older"),
        "{stderr}"
    );
    let (code, _, stderr) = run(planted_fgro(&older, &["task", "src/routes/post.task.ts"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.starts_with(&format!(
            "error: {BINARY_NAME} refuses running the project's Node gro, which its files pick, \
             unless GRO_FALLBACK=all: "
        )),
        "{stderr}"
    );
    // a refused file refuses a task, listed or not, and no other command's fallback
    std::fs::write(
        project.0.join("gro.policy.json"),
        r#"{"tasks": {"src/routes/other.task.ts": {"invokes": {"check": {}}}}}"#,
    )
    .unwrap();
    for path in ["src/routes/other.task.ts", "src/routes/post.task.ts"] {
        let _ = std::fs::remove_file(project.0.join("record.txt"));
        let (code, stdout, stderr) = run(planted_fgro(&project, &["task", path]));
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{path}: {stderr}");
        assert_eq!(
            stderr,
            format!(
                "error: {}: tasks[\"src/routes/other.task.ts\"].invokes.check is no builtin a \
                 listed task invokes: it invokes only format, gen, lint, test, and typecheck\n",
                project.0.join("gro.policy.json").display()
            ),
            "{path}"
        );
        assert!(!project.0.join("record.txt").exists(), "{path}");
    }
    let (code, _, stderr) = run(planted_fgro(&project, &["dev"]));
    assert_eq!(code, Some(7), "{stderr}");
}

/// A genfile that catches the refusal of the Svelte config, which only the
/// Node gro has, fails the run all the same, saying so once; one that asks
/// for nothing of the kind passes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_caught_refusal_of_what_only_node_has_fails_the_run() {
    let genfile = "export const gen = async ({ svelte_config }) => {\n\
                   \ttry { await svelte_config; } catch (e) { console.log('caught', e.message); }\n\
                   \treturn '// w\\n';\n\
                   };\n";
    let project = linked_project(
        "verb_node_only_caught",
        &[("src/lib/w.gen.ts", genfile), ("src/lib/w.ts", "// w\n")],
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(1), "{output}");
    assert!(output.contains("caught"), "{output}");
    assert_eq!(
        output
            .matches(
                "a refusal of the Svelte config, which only the Node gro has, fails the run, \
                 whether or not the code caught it, and this project installs none: \
                 npm i -D @fuzdev/gro"
            )
            .count(),
        1,
        "{output}"
    );
    std::fs::write(
        project.0.join("src/lib/w.gen.ts"),
        "export const gen = () => '// w\\n';\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "--check"]));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
}

/// The pre-pass reads the policy file before the box's start refuses `-A`
/// after the command word, so a file it doesn't take is the refusal named.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn a_refused_policy_file_comes_before_a_refused_a() {
    let project = linked_project("verb_policy_before_a", &[("gro.policy.json", "nope")]);
    let (code, stdout, stderr) = run(fgro_in(&project.0, &["gen", "-A"]));
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: {}: it isn't valid JSON: expected ident at line 1 column 2\n",
            project.0.join("gro.policy.json").display()
        )
    );
    std::fs::remove_file(project.0.join("gro.policy.json")).unwrap();
    let (code, _, stderr) = run(fgro_in(&project.0, &["gen", "-A"]));
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.starts_with("error: -A would run"), "{stderr}");
}

/// `check` with every step but the policy file's diff turned off, so what it
/// prints is the diff's, and no genfile runs.
const CHECK_DIFF_ONLY: [&str; 7] = [
    "check",
    "--no-typecheck",
    "--no-test",
    "--no-gen",
    "--no-format",
    "--no-package_json",
    "--no-lockfile",
];

/// A project whose genfile `genfile` reaches the package `dep`, whose
/// `index.js` is `dep`, beside links to Gro's peers in the checkout's
/// `node_modules`.
fn diffed_project(name: &str, genfile: &str, dep: &str) -> Scratch {
    let project = Scratch::new(
        name,
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "node_modules/dep/package.json",
                r#"{"name": "dep", "type": "module", "exports": "./index.js"}"#,
            ),
            ("node_modules/dep/index.js", dep),
            ("src/lib/x.gen.ts", genfile),
        ],
    );
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        let link = project.0.join("node_modules").join(package);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(checkout_node_modules().join(package), link).unwrap();
    }
    project
}

/// `check` on gro diffs the policy file before anything else runs, and
/// fails, exit 1, printing the diff's rows, on a package that needs what
/// the file could accept, with no file as with one that doesn't accept it;
/// the file accepting it passes, and `--no-policy_diff`, given directly or
/// in a forwarded `gro check` section, skips the diff, saying so only where
/// the project has a file.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn check_fails_on_a_need_the_policy_file_could_accept() {
    let project = diffed_project(
        "verb_check_policy",
        "import 'dep';\nexport const gen = () => '';\n",
        "import { fs } from '@fuzdev/gro/fs.ts';\nimport { net } from '@fuzdev/gro/net.ts';\n\
         export const a = [fs, net];\n",
    );
    let path = project.0.join("gro.policy.json");
    // a file's entry that accepts what nothing needs prints for pruning
    let rows = |file: Option<&str>| {
        let unneeded = if file.is_some() {
            "accepted, needed by nothing gro runs:\n  dep: exit\n"
        } else {
            ""
        };
        format!(
            "needs acceptance:
  dep: fs, net
    fs: src/lib/x.gen.ts -> node_modules/dep/index.js
    net: src/lib/x.gen.ts -> node_modules/dep/index.js
{unneeded}error: {BINARY_NAME} check fails because gro.policy.json doesn't accept what the \
             packages above need ({BINARY_NAME} policy prints the whole diff)
"
        )
    };
    let skipped = "--no-policy_diff skips diffing gro.policy.json against what gro runs here";
    for file in [None, Some(r#"{"packages": {"dep": {"exit": true}}}"#)] {
        if let Some(file) = file {
            std::fs::write(&path, file).unwrap();
        }
        let (code, stdout, stderr) = run(fgro_in(&project.0, &CHECK_DIFF_ONLY));
        assert_eq!(code, Some(1), "{file:?}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{file:?}: no JS ran");
        assert!(stderr.ends_with(&rows(file)), "{file:?}: {stderr}");
        let no_policy = [&CHECK_DIFF_ONLY[..], &["--no-policy_diff"]].concat();
        let forwarded = [
            &CHECK_DIFF_ONLY[..],
            &["--", "gro", "check", "--no-policy_diff"],
        ]
        .concat();
        for args in [no_policy, forwarded] {
            let (code, stdout, stderr) = run(fgro_in(&project.0, &args));
            assert_eq!(code, Some(0), "{file:?} {args:?}: {stdout}{stderr}");
            assert!(!stderr.contains("needs acceptance"), "{args:?}: {stderr}");
            assert_eq!(
                stdout.contains(skipped),
                file.is_some(),
                "{file:?} {args:?}: {stdout}"
            );
            assert!(!stdout.contains(NOT_DIFFED), "{args:?}: {stdout}");
        }
    }
    // accepted one of the two, the other still fails it
    std::fs::write(&path, r#"{"packages": {"dep": {"fs": {"read": ["."]}}}}"#).unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &CHECK_DIFF_ONLY));
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("needs acceptance:\n  dep: net\n    net: src/lib/x.gen.ts"),
        "{stderr}"
    );
    std::fs::write(
        &path,
        r#"{"packages": {"dep": {"fs": {"read": ["."]}, "net": {"hosts": ["a.test"]}}}}"#,
    )
    .unwrap();
    let (code, stdout, stderr) = run(fgro_in(&project.0, &CHECK_DIFF_ONLY));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("needs acceptance"), "{stderr}");
    assert!(!stdout.contains(skipped), "{stdout}");
    // gro diffed it, so gro's own `check` says nothing of the Node gro's line
    assert!(!stdout.contains(NOT_DIFFED), "{stdout}");
}

/// The line the Node gro's `check` prints where the project has a policy
/// file, which gro's never does.
const NOT_DIFFED: &str = "gro.policy.json wasn't diffed";

/// What no edit to the policy file accepts, a kind no package can be
/// accepted yet, prints apart, its chain's `import()` marked, and `check`
/// goes on, saying why.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs on gro only from a snapshot build"
)]
fn check_goes_on_past_a_need_no_edit_accepts() {
    let project = diffed_project(
        "verb_check_policy_env",
        "await import('dep');\nexport const gen = () => '';\n",
        "import { env } from '@fuzdev/gro/env.ts';\nexport const a = env;\n",
    );
    let (code, stdout, stderr) = run(fgro_in(&project.0, &CHECK_DIFF_ONLY));
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let rows = format!(
        "needs what gro.policy.json can't accept:
  dep: env (env can't be accepted for a package yet)
    env: src/lib/x.gen.ts -> import() node_modules/dep/index.js
note: {BINARY_NAME} check goes on, because no package needs what gro.policy.json could \
         accept ({BINARY_NAME} policy prints the whole diff)
"
    );
    assert!(stderr.contains(&rows), "{stderr}");
}
