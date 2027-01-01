//! Each wall attacked from inside the box, and under a filter refusing
//! `unshare`; the floor's fallback under one refusing Landlock; the
//! refusals before the box; and the walls a failed run names.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gro_runtime::BINARY_NAME;

use crate::support::{
    self, FILTER_ENOSYS, KillOnDrop, SYS_LANDLOCK_CREATE_RULESET, Scratch, fgro_command,
    own_filters, require_modes_bind, version,
};
use crate::{CLEARED, checkout_node_modules, in_tree, probe_args, probe_tree, probed, run};

/// `command` under a seccomp filter answering the call `number` with
/// `error` ([`support::seccomp_refusing_args`]), holding `held` as
/// descriptor 5 when given, opened by `sh` before the filter goes on.
fn filtered(number: u32, error: u32, held: Option<&Path>, args: &[String]) -> Command {
    let command = held.map_or_else(
        || support::seccomp_refusing(number, error),
        |held| {
            let mut command = Command::new("sh");
            command
                .args(["-c", "held=$1; shift; exec \"$@\" 5< \"$held\"", "sh"])
                .arg(held)
                .args(support::seccomp_refusing_args(number, error));
            command
        },
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    support::wrapped_fgro_command(command, &args)
}

/// Runs the probe in a fresh tree, by `command` made from the tree and
/// the probe's args, with a listener on the host's loopback and a process
/// outside the box, returning the run, what the probe printed, and the
/// tree.
fn probe(
    name: &str,
    command: impl FnOnce(&Scratch, &[String]) -> Command,
) -> (Option<i32>, String, BTreeMap<String, String>, Scratch) {
    let scratch = probe_tree(name);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let outside = KillOnDrop(Command::new("sleep").arg("60").spawn().unwrap());
    let project = scratch.0.join("project");
    std::fs::write(
        project.join("port.txt"),
        listener.local_addr().unwrap().port().to_string(),
    )
    .unwrap();
    std::fs::write(project.join("pid.txt"), outside.id().to_string()).unwrap();
    // `src/sub` refuses removals by its own mode for the run alone, so the
    // tree is removable however the run ends
    scratch.set_mode("project/src/sub", 0o555);
    // and `.git/locked` refuses a path through it, for the run alone too
    scratch.set_mode("project/.git/locked", 0o000);
    let (code, stdout, stderr) = run(in_tree(command(&scratch, &probe_args()), &scratch));
    scratch.set_mode("project/src/sub", 0o755);
    scratch.set_mode("project/.git/locked", 0o755);
    let probed = probed(&stdout, &stderr);
    // nothing reached the host's listener
    assert!(listener.accept().is_err(), "{stdout}{stderr}");
    (code, format!("{stdout}{stderr}"), probed, scratch)
}

/// What every probe in the box shows, whatever its network: the walls on
/// the files, the home directory, signals, and the parent's environment,
/// the marks, one more filter than its launcher's, `launched` (the box's
/// denylist), and the environment the box set; and, where the run's mounts are
/// its own (`held`), the mode and times of what it doesn't write, which are
/// the run's to change where the host refuses it the namespaces. A process outside
/// is refused a signal by Landlock's scope, or has no id in the run's own process
/// list (`listed`).
fn assert_walls(
    output: &str,
    probed: &BTreeMap<String, String>,
    scratch: &Scratch,
    launched: u32,
    held: bool,
    listed: bool,
) {
    assert_eq!(
        probed.get("Seccomp_filters"),
        Some(&(launched + 1).to_string()),
        "{output}"
    );
    let walled = if held { "EROFS" } else { "EACCES" };
    let signaled = if listed { "ESRCH" } else { "EPERM" };
    let expected = [
        ("set_mode", "ok"),
        ("set_times", "ok"),
        ("program", "exited 0"),
        ("git_hooks", walled),
        ("node_modules", walled),
        ("top_level", "EACCES"),
        ("above_root", walled),
        ("src", "EACCES"),
        ("temp", "ok"),
        ("run_private", "EACCES"),
        ("home_secret", "EACCES"),
        ("home_gitconfig", "ok"),
        ("signal_outside", signaled),
        ("parent_environ", "EACCES"),
        ("Seccomp", "2"),
        ("NoNewPrivs", "1"),
        ("TEMP", "<unset>"),
        ("DENO_SNAPSHOT_IMPORT_GRAPH", "<unset>"),
        ("DENO_LOG_LAZY_LOAD", "<unset>"),
        ("DENO_STARTUP_PHASES", "<unset>"),
    ];
    for (name, what) in expected {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    // the box's write set, the project's own node_modules linked, which
    // gets no tool directory
    assert_eq!(
        probed["realm_top"],
        format!(
            "permission_denied Permission denied (os error 13): the run's kernel box lets \
             {BINARY_NAME} gen write only to the top-level entries the project had as it started \
             (but .git, node_modules, the dot-entries, symlinks, hard-linked files, \
             gro.policy.json) and a temporary directory of the run's; .git, node_modules, the \
             other dot-entries, and a new top-level entry stay read-only"
        ),
        "{output}"
    );
    // a path the box writes, refused by its own mode, gains no cause
    assert_eq!(
        probed["read_only_mode"], "permission_denied Permission denied (os error 13)",
        "{output}"
    );
    // a write whose real destination is `.git`, through a rename, a copy, or
    // a symlink inside the project, names the box, as does removing a
    // top-level entry, which the kernel checks by the project's own directory;
    // a rename's or a copy's cause names both ends first
    let p = std::fs::canonicalize(scratch.0.join("project")).unwrap();
    let p = p.display();
    // Landlock's refusal, or the mount's, which answers before it: a write in
    // a read-only one, and a move from one mount to another
    let denied = "Permission denied (os error 13)";
    let (read_only, moved) = if held {
        (
            "Read-only file system (os error 30)",
            "the kernel refused to move the entry between the two directories: Invalid \
             cross-device link (os error 18)",
        )
    } else {
        (denied, denied)
    };
    for (name, ends, error) in [
        (
            "renamed_into_git",
            format!("{p}/src/mv.txt -> {p}/.git/mv.txt: "),
            moved,
        ),
        (
            "copied_into_git",
            format!("{p}/src/m.txt -> {p}/.git/cp.txt: "),
            read_only,
        ),
        ("through_dir_link", String::new(), read_only),
        ("through_file_link", String::new(), read_only),
        (
            "renamed_out_of_git",
            format!("{p}/.git/out.txt -> {p}/src/out.txt: "),
            moved,
        ),
        ("removed_top_level", String::new(), denied),
    ] {
        assert!(
            probed[name].starts_with(&format!(
                "permission_denied {ends}{error}: the run's kernel box lets"
            )),
            "{name}: {output}"
        );
    }
    // a mode and times, which no rule of Landlock's covers, by the path, by a
    // link the box writes to one it doesn't, and a link's own
    for name in [
        "moded_in_git",
        "timed_in_git",
        "timed_link_in_git",
        "moded_through_link",
    ] {
        let what = &probed[name];
        if held {
            assert!(
                what.starts_with(&format!(
                    "permission_denied {read_only}: the run's kernel box lets"
                )),
                "{name}: {output}"
            );
        } else {
            assert_eq!(what, "ok", "{name}: {output}");
        }
    }
    // an entry that isn't there is missing, though the mount refuses the call
    // before the kernel looks for it
    for name in ["removed_missing_in_git", "renamed_missing_in_git"] {
        assert!(probed[name].starts_with("not_found "), "{name}: {output}");
    }
    // an op on the entry is checked by its parent, as the kernel checks it:
    // removing a link to `.git` from a directory the box writes, refused by
    // that directory's own mode, names no box
    assert_eq!(
        probed["removed_in_locked_dir"], "permission_denied Permission denied (os error 13)",
        "{output}"
    );
    // a mode refused in `.git` by a directory's own mode, before its mount
    // is asked, names no box
    assert_eq!(
        probed["moded_in_locked_dir"], "permission_denied Permission denied (os error 13)",
        "{output}"
    );
    // the realm reads through the linked node_modules, as the box does
    assert_eq!(probed["linked_read"], "true", "{output}");
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("project/.git/x")).unwrap(),
        "x",
        "{output}"
    );
    let project = scratch.0.join("project");
    for written in [
        "new.txt",
        "realm_top.txt",
        ".git/hooks/x",
        "src/probe.ts",
        "src/x.txt",
    ] {
        let made = project.join(written).exists();
        assert_eq!(made, written == "src/probe.ts", "{written}: {output}");
    }
    assert!(!scratch.0.join("above.txt").exists(), "{output}");
    assert!(!scratch.0.join("import_graph.txt").exists(), "{output}");
    // the temporary directories point into the program's own, in the
    // run's, made in the temporary directory the process was given, named
    // by its place in the run's table of programs
    let temp = PathBuf::from(&probed["TMPDIR"]);
    let name = temp.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("program_"), "{output}");
    let private = temp.parent().unwrap();
    assert_eq!(
        private.parent(),
        Some(scratch.0.join("tmp").as_path()),
        "{output}"
    );
    let name = private.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("gro-"), "{output}");
    assert_eq!(probed["TMP"], probed["TMPDIR"], "{output}");
    for (variable, beneath) in [
        ("XDG_DATA_HOME", "xdg_data"),
        ("XDG_CACHE_HOME", "xdg_cache"),
        ("XDG_STATE_HOME", "xdg_state"),
    ] {
        assert_eq!(
            PathBuf::from(&probed[variable]),
            temp.join(beneath),
            "{output}"
        );
    }
}

/// Every wall holds from inside the box, in the run's own network, where a
/// test binds its loopback and reaches nothing outside; where the host
/// refuses the namespace, the box says so and refuses every internet
/// socket instead.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn each_wall_holds_from_inside_the_box() {
    require_modes_bind("each_wall_holds_from_inside_the_box");
    let (code, output, probed, scratch) = probe("verb_box_walls", |_, args| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        fgro_command(&args)
    });
    assert_eq!(code, Some(0), "{output}");
    let held = !output.contains("note: no namespaces here");
    let listed = held && support::run_makes_a_process_list();
    assert_walls(&output, &probed, &scratch, own_filters(), held, listed);
    assert_ne!(probed["connect_outside"], "ok", "{output}");
    if held {
        assert_eq!(probed["connect_outside"], "ECONNREFUSED", "{output}");
        assert_eq!(probed["bind_loopback"], "ok", "{output}");
    } else {
        assert_ne!(probed["bind_loopback"], "ok", "{output}");
    }
}

/// Where a seccomp filter refuses every new namespace, the box takes the host's
/// network with every internet socket refused, and says why, and every
/// other wall holds as in the run's own network.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_box_refuses_internet_sockets_where_the_namespace_is_refused() {
    require_modes_bind("the_box_refuses_internet_sockets_where_the_namespace_is_refused");
    let (code, output, probed, scratch) = probe("verb_box_inet", |_, args| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        support::wrapped_fgro_command(support::refusing_namespaces(), &args)
    });
    assert_eq!(code, Some(0), "{output}");
    // where AppArmor restricts user namespaces, the box tells it before
    // `unshare`, which the filter never sees, and names it
    let restricted =
        std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .is_ok_and(|value| value.trim() == "1");
    let cause = if restricted {
        "AppArmor restricts unprivileged user namespaces \
         (kernel.apparmor_restrict_unprivileged_userns is 1)"
    } else {
        "a seccomp filter on the process refuses new namespaces or the mount calls"
    };
    assert!(
        output.contains(&format!(
            "note: no namespaces here ({cause}), so the box refuses every internet socket (tests \
             that bind 127.0.0.1 fail) and doesn't hold the mode and times of files the run \
             doesn't write, and the programs it starts can read the command line of every \
             process you can see\n"
        )),
        "{output}"
    );
    // the filter `python3` installed, then the box's
    assert_walls(&output, &probed, &scratch, own_filters() + 1, false, false);
    assert_ne!(probed["connect_outside"], "ok", "{output}");
    assert_ne!(probed["bind_loopback"], "ok", "{output}");
}

/// Where the host refuses a run its own process list alone, the box says so and
/// every other wall holds as with it, in the run's own network and mounts.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_box_keeps_its_other_namespaces_where_the_process_list_is_refused() {
    const CASE: &str = "the_box_keeps_its_other_namespaces_where_the_process_list_is_refused";
    require_modes_bind(CASE);
    if !support::run_takes_a_network_namespace() {
        println!("{CASE}: not run: this machine makes no namespace");
        return;
    }
    let (code, output, probed, scratch) = probe("verb_box_unlisted", |_, args| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        support::wrapped_fgro_command(support::refusing_a_process_list(), &args)
    });
    assert_eq!(code, Some(0), "{output}");
    assert!(
        output.contains(
            "note: the run has no process list of its own here (a seccomp filter on the process \
             refuses new namespaces or the mount calls), so the programs it starts can read the \
             command line of every process you can see, and this machine's network state\n"
        ),
        "{output}"
    );
    assert!(!output.contains(support::NETWORK_NOTE), "{output}");
    // the filter `python3` installed, then the box's
    assert_walls(&output, &probed, &scratch, own_filters() + 1, true, false);
    assert_eq!(probed["connect_outside"], "ECONNREFUSED", "{output}");
    assert_eq!(probed["bind_loopback"], "ok", "{output}");
}

/// A project that installs `@fuzdev/gro` at gro's version, built.
fn planted_project(name: &str) -> Scratch {
    let package = format!(r#"{{"name": "@fuzdev/gro", "version": "{}"}}"#, version());
    Scratch::new(
        name,
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("node_modules/@fuzdev/gro/package.json", package.as_str()),
            ("node_modules/@fuzdev/gro/dist/src/invoke.js", "throw 1;\n"),
            ("held.txt", "held"),
        ],
    )
}

/// The directory of the fake `node`, which records its args, whether it
/// holds descriptor 5, and its network namespace in the file
/// `FAKE_NODE_RECORD` names, then exits 7. It's committed, not written by
/// the test, since a file just written can't run while another thread's
/// fork holds it open for writing (`ETXTBSY`).
fn fake_node_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verb_box/bin")
}

/// Each value of `GRO_FALLBACK` a case runs under: unset, the strict mode's
/// spelling, and the one that takes every fallback.
const POLICIES: [Option<&str>; 3] = [None, Some("command"), Some("all")];

/// Below the box's Landlock floor, the host decides the fallback: the
/// command runs on the project's Node gro, saying why, with the process as
/// it started, its inherited descriptor open and its network the host's,
/// under `GRO_FALLBACK=all`; the strict mode, unset or
/// `GRO_FALLBACK=command`, refuses it, naming the variable and the Node gro's
/// command. A
/// policy file that's refused refuses the command first, since the
/// pre-pass of a command that would run on gro reads it before the floor's
/// probe.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn below_the_floor_the_host_decides_the_fallback() {
    let project = planted_project("verb_box_floor");
    std::fs::write(project.0.join("gro.policy.json"), "nope").unwrap();
    let record = project.0.join("record.txt");
    let below = |policy: Option<&str>| {
        let args = ["check".to_owned()];
        let mut command = filtered(
            SYS_LANDLOCK_CREATE_RULESET,
            FILTER_ENOSYS,
            Some(&project.0.join("held.txt")),
            &args,
        );
        for name in CLEARED {
            command.env_remove(name);
        }
        command
            .current_dir(&project.0)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", fake_node_dir().display()),
            )
            .env("FAKE_NODE_RECORD", &record);
        if let Some(policy) = policy {
            command.env("GRO_FALLBACK", policy);
        }
        run(command)
    };
    for policy in POLICIES {
        let (code, stdout, stderr) = below(policy);
        assert_eq!(code, Some(2), "{policy:?}: {stdout}{stderr}");
        assert!(
            stderr.ends_with(
                "gro.policy.json: it isn't valid JSON: expected ident at line 1 column 2\n"
            ),
            "{policy:?}: {stderr}"
        );
        assert!(!record.exists(), "{policy:?}");
    }
    std::fs::remove_file(project.0.join("gro.policy.json")).unwrap();
    for policy in [None, Some("command")] {
        let (code, stdout, stderr) = below(policy);
        assert_eq!(code, Some(2), "{policy:?}: {stdout}{stderr}");
        assert_eq!(
            stderr,
            format!(
                "error: {BINARY_NAME} refuses running the project's Node gro, which confines \
                 nothing, in the kernel box's place, unless GRO_FALLBACK=all: Landlock isn't \
                 available here (the kernel has none, or a seccomp filter refuses its calls), \
                 which the kernel box needs at ABI 6 (Linux 6.12) or later. Run \
                 node_modules/.bin/gro check for the project's, unconfined\n"
            ),
            "{policy:?}"
        );
        assert!(!record.exists(), "{policy:?}");
    }
    let (code, stdout, stderr) = below(Some("all"));
    assert_eq!(code, Some(7), "{stdout}{stderr}");
    assert_eq!(
        stderr,
        format!(
            "note: {BINARY_NAME} check runs on the Node gro in node_modules/@fuzdev/gro {}, \
             which confines nothing, because Landlock isn't available here (the kernel has none, \
             or a seccomp filter refuses its calls), which the kernel box needs at ABI 6 (Linux \
             6.12) or later\n",
            version()
        )
    );
    let recorded = std::fs::read_to_string(&record).unwrap();
    let lines: Vec<&str> = recorded.lines().collect();
    let host_net = std::fs::read_link("/proc/self/ns/net").unwrap();
    assert_eq!(
        lines[lines.len() - 3..],
        ["check", "held", host_net.to_str().unwrap()],
        "{recorded}"
    );
}

/// Below the box's Landlock floor, a bare `gro` and `gro -v`, which gro
/// otherwise answers natively, fall back as every command does under
/// `GRO_FALLBACK=all`, and the strict mode, unset or `GRO_FALLBACK=command`,
/// refuses them; neither needs a snapshot build. A
/// policy file that's refused refuses both first, since the pre-pass reads
/// it before the floor's probe.
#[test]
fn below_the_floor_the_native_answers_fall_back() {
    let project = planted_project("verb_box_floor_native");
    let policy = project.0.join("gro.policy.json");
    let record = project.0.join("record.txt");
    for args in [vec![], vec!["-v".to_owned()]] {
        std::fs::write(&policy, "nope").unwrap();
        for fallback in POLICIES {
            let mut command = filtered(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS, None, &args);
            for name in CLEARED {
                command.env_remove(name);
            }
            command
                .current_dir(&project.0)
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", fake_node_dir().display()),
                )
                .env("FAKE_NODE_RECORD", &record);
            if let Some(fallback) = fallback {
                command.env("GRO_FALLBACK", fallback);
            }
            let (code, stdout, stderr) = run(command);
            assert_eq!(code, Some(2), "{args:?} {fallback:?}: {stdout}{stderr}");
            assert_eq!(
                stderr,
                format!(
                    "error: {}: it isn't valid JSON: expected ident at line 1 column 2\n",
                    policy.display()
                ),
                "{args:?} {fallback:?}"
            );
            assert!(!record.exists(), "{args:?} {fallback:?}");
        }
        std::fs::remove_file(&policy).unwrap();
        for fallback in POLICIES {
            let mut command = filtered(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS, None, &args);
            for name in CLEARED {
                command.env_remove(name);
            }
            command
                .current_dir(&project.0)
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", fake_node_dir().display()),
                )
                .env("FAKE_NODE_RECORD", &record);
            if let Some(fallback) = fallback {
                command.env("GRO_FALLBACK", fallback);
            }
            let (code, stdout, stderr) = run(command);
            let falls_back = fallback == Some("all");
            let refused = format!(
                "error: {BINARY_NAME} refuses running the project's Node gro, which confines \
                 nothing, in the kernel box's place, unless GRO_FALLBACK=all: "
            );
            let (expected_code, expected_start) = if falls_back {
                (Some(7), "note: ")
            } else {
                (Some(2), refused.as_str())
            };
            assert_eq!(
                code, expected_code,
                "{args:?} {fallback:?}: {stdout}{stderr}"
            );
            assert!(
                stderr.starts_with(expected_start) && stderr.contains("Landlock isn't available"),
                "{args:?} {fallback:?}: {stderr}"
            );
            assert_eq!(record.exists(), falls_back, "{args:?} {fallback:?}");
            if falls_back {
                std::fs::remove_file(&record).unwrap();
            }
        }
    }
}

/// `-A` after a command word is refused before anything runs, naming the
/// Node gro's command, the unconfined spelling, or that the project, which
/// links a `node_modules` with no Gro, installs none.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_command_s_minus_a_is_refused() {
    let scratch = probe_tree("verb_box_all");
    let (code, stdout, stderr) = run(in_tree(
        fgro_command(&["format", "-A", "--check"]),
        &scratch,
    ));
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert_eq!(
        stderr,
        format!(
            "error: -A would run a command of Gro's unconfined, and {BINARY_NAME} runs each in a \
             kernel box: the Node gro is the unconfined spelling, and this project installs none: \
             npm i -D @fuzdev/gro\n"
        )
    );
}

/// A socket on stdin that isn't a connected unix stream is refused before
/// anything changes: the run, which grants a program, makes no private
/// directory.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_socket_on_stdin_is_refused() {
    let scratch = probe_tree("verb_box_stdin");
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let args = probe_args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut command = in_tree(fgro_command(&args), &scratch);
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
    let made: Vec<_> = std::fs::read_dir(scratch.0.join("tmp"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().starts_with("gro-"))
        .collect();
    assert!(made.is_empty(), "{made:?}");
}

/// What a failed run's last line is.
#[derive(Debug, Clone, Copy)]
enum Noted {
    /// No note.
    Nothing,
    /// The walls note.
    Walls,
    /// The interrupted line.
    Interrupted,
}

/// The line a run of a command prints when it's interrupted.
const INTERRUPTED: &str = "note: interrupted; a boxed tool that looked stuck may have been \
                           waiting on the network or an unreadable directory (--allow-read=)";

/// A run that fails after a tool it started failed names the box's walls
/// on its last line, one that left a process holding its pipes, which the
/// run then killed, included, and one exiting 2; one that fails with every
/// tool exiting 0 doesn't, nor does one whose tool the run itself stopped
/// (a timeout). One whose tool was interrupted, exiting 130 or 143 as a
/// watch mode that takes Ctrl-C itself does, or killed by its own
/// `SIGINT`, ends with the one interrupted line in the note's place.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_failed_run_whose_tool_failed_names_the_walls() {
    let genfile = |python: &str, options: &str| {
        let (call, options) = match options {
            "out" => ("out", ""),
            options => ("run", options),
        };
        format!(
            "import {{spawn}} from '@fuzdev/gro/spawn.ts';\n\
             export const gen = async () => {{\n\
             \tawait spawn.program('python3').{call}(['-I', '-c', '{python}']{options});\n\
             \tthrow new Error('the genfile failed');\n\
             }};\n"
        )
    };
    for (name, python, options, noted) in [
        ("failed", "import sys; sys.exit(3)", "", Noted::Walls),
        ("usage", "import sys; sys.exit(2)", "", Noted::Walls),
        (
            "exited_130",
            "import sys; sys.exit(130)",
            "",
            Noted::Interrupted,
        ),
        (
            "exited_143",
            "import sys; sys.exit(143)",
            "",
            Noted::Interrupted,
        ),
        (
            "killed_by_sigint",
            "import signal; signal.signal(signal.SIGINT, signal.SIG_DFL); \
             signal.raise_signal(signal.SIGINT)",
            "",
            Noted::Interrupted,
        ),
        // it exits 3 leaving a process that holds its pipes, which the run
        // then kills: the failure is the tool's own
        (
            "held",
            "import subprocess, sys; subprocess.Popen([\"sleep\", \"5\"]); sys.exit(3)",
            "out",
            Noted::Walls,
        ),
        ("passed", "import sys; sys.exit(0)", "", Noted::Nothing),
        (
            "stopped",
            "import time; time.sleep(30)",
            ", {timeout_ms: 200}",
            Noted::Nothing,
        ),
    ] {
        let source = genfile(python, options);
        let project = Scratch::new(
            &format!("verb_box_note_{name}"),
            &[
                ("package.json", r#"{"name": "p", "type": "module"}"#),
                ("src/n.gen.ts", &source),
            ],
        );
        std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules"))
            .unwrap();
        let mut command = fgro_command(&["gen", "--allow-run=python3"]);
        for name in CLEARED {
            command.env_remove(name);
        }
        command.current_dir(&project.0);
        let (exit, stdout, stderr) = run(command);
        assert_eq!(exit, Some(1), "{name}: {stdout}{stderr}");
        let note = stderr
            .lines()
            .last()
            .filter(|line| line.starts_with("note: "))
            .unwrap_or_default();
        match noted {
            Noted::Nothing => {
                assert_eq!(note, "", "{name}: {stderr}");
                continue;
            }
            Noted::Interrupted => {
                assert_eq!(note, INTERRUPTED, "{name}: {stderr}");
                assert!(!stderr.contains("note: a tool"), "{name}: {stderr}");
                continue;
            }
            Noted::Walls => {}
        }
        assert!(
            note.starts_with(&format!(
                "note: a tool the run started ended other than by exiting 0, which may be its own \
                 failure and not a wall; {BINARY_NAME} gen's tools each ran in a kernel box of \
                 their own inside the run's, which lets them reach no network"
            )),
            "{stderr}"
        );
        // the project's node_modules linked, so no tool directory
        // the run's own namespace finds no route, where the host's network
        // refuses the socket itself, with EPERM; a lookup finds no resolver
        // in either
        // the same namespaces hold the mounts, whose refusal a write meets
        // first
        let (errors, unreachable) = if note.contains("reach no network but the run's own loopback")
        {
            (
                "EROFS (\"Read-only file system\") for a write anywhere else (ENOENT from Node's \
                 recursive mkdir), or with EACCES",
                ", or finds no network (ENETUNREACH, or EAI_AGAIN for a host name)",
            )
        } else {
            (
                "EACCES",
                ", or finds no network (EAI_AGAIN for a host name)",
            )
        };
        assert!(
            note.contains(&format!(
                ", write only to a temporary directory of their own, and run only the system's \
                 programs, the programs the run grants, and what node_modules and their temporary \
                 directory hold: a tool that hits a wall fails with {errors}, EXDEV, EPERM, or \
                 ENOSYS{unreachable}; --allow-run-write=<program>:<dirs> lets one of them ("
            )),
            "{stderr}"
        );
        assert!(note.contains("python3"), "{stderr}");
        assert!(
            note.ends_with(
                ") write more, --allow-read=, --allow-run=, and --allow-run-in= widen every \
                 box, --allow-write= widens only what Gro's own code writes, and \
                 --allow-net= only what it reaches"
            ),
            "{stderr}"
        );
    }
}

/// A command a `SIGINT` ends while a tool it started is alive dies by the
/// signal, the tool's group killed, its last line saying a tool that looked
/// stuck may have been waiting on a wall, once, not the full note of a
/// failed run. The command starts under `env --default-signal`, so the
/// signal is at its default however the test was launched.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn an_interrupted_command_whose_tool_runs_says_it_ran_boxed() {
    use std::os::unix::process::ExitStatusExt as _;

    let source = "import {spawn} from '@fuzdev/gro/spawn.ts';\n\
                  export const gen = async () => {\n\
                  \tawait spawn.program('python3').out(['-I', '-c', 'import time; \
                  held = open(\"out/tool.life\", \"w\"); print(file=held, flush=True); \
                  time.sleep(60)']);\n\
                  };\n";
    let project = Scratch::new(
        "verb_box_interrupted",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("src/n.gen.ts", source),
            ("out/.keep", ""),
        ],
    );
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    let mut tool = support::Lifeline::new(&project, "out/tool.life");
    let mut env = Command::new("env");
    env.arg("--default-signal=INT,TERM,HUP");
    let mut command = support::wrapped_fgro_command(
        env,
        &[
            "gen",
            "--allow-run=python3",
            "--allow-run-write=python3:out",
        ],
    );
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(&project.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    support::take_trusted(&mut command);
    let mut child = KillOnDrop(command.spawn().unwrap());
    let stderr = support::drain(child.0.stderr.take().unwrap());
    tool.await_held("the tool");
    let killed = Command::new("kill")
        .args(["-INT", &child.0.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let status = support::wait_bounded("an interrupted command", &mut child.0);
    assert_eq!(status.signal(), Some(2), "{status}");
    let stderr = String::from_utf8(stderr.join().unwrap()).unwrap();
    tool.await_gone("the tool");
    assert_eq!(stderr.lines().last(), Some(INTERRUPTED), "{stderr}");
    assert_eq!(
        stderr.lines().filter(|line| *line == INTERRUPTED).count(),
        1,
        "{stderr}"
    );
}

/// What `gro gen` with `flags` sends a terminal in a fresh project named
/// `name` whose one genfile's `gen` runs `body`, both streams on it, Ctrl-C
/// typed once it shows `interrupt_at`, and its exit code as Python gives it.
fn gen_on_terminal(
    name: &str,
    flags: &[&str],
    body: &str,
    interrupt_at: Option<&str>,
) -> (String, Option<i32>) {
    let source = format!(
        "import {{spawn}} from '@fuzdev/gro/spawn.ts';\n\
         export const gen = async () => {{\n{body}\n}};\n"
    );
    let project = Scratch::new(
        &format!("verb_box_terminal_{name}"),
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("src/n.gen.ts", &source),
            ("on_terminal.py", include_str!("../fixtures/on_terminal.py")),
        ],
    );
    std::os::unix::fs::symlink(checkout_node_modules(), project.0.join("node_modules")).unwrap();
    let mut python = Command::new("env");
    python.args([
        "--default-signal=INT,TERM,HUP",
        "python3",
        "-I",
        "on_terminal.py",
        "both",
    ]);
    let mut command = support::wrapped_fgro_command(python, &[&["gen"], flags].concat());
    for name in CLEARED {
        command.env_remove(name);
    }
    command.env("NO_COLOR", "1").current_dir(&project.0);
    if let Some(text) = interrupt_at {
        command.env("INTERRUPT_AT", text);
    }
    let (code, shown, stderr) = run(command);
    assert_eq!(stderr, "", "{name}: {shown}");
    (shown, code)
}

/// The reset of every style, as gro writes it.
const RESET: &str = "\x1b[0;10m";

/// What a command of Gro's reports of its failure, through the console its
/// genfile's code shares, comes after a reset where that code left a style
/// on, before the first line to stderr after it, each time one is left on, and
/// no reset comes where each style is closed or none is sent.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_command_s_failure_resets_a_style_left_on() {
    let fails = "\tthrow new Error('the genfile failed');";
    for (name, body, resets) in [
        ("plain", fails.to_owned(), 0),
        (
            "closed",
            format!("\tconsole.log('a\\x1b[8mb\\x1b[28m');\n{fails}"),
            0,
        ),
        ("stdout", format!("\tconsole.log('a\\x1b[8m');\n{fails}"), 1),
        (
            "stderr",
            format!("\tconsole.error('a\\x1b[30;40m');\n{fails}"),
            1,
        ),
        // the message leaves it on again, past the reset before it
        (
            "message",
            "\tconsole.log('a\\x1b[8m');\n\tthrow new Error('b\\x1b[8m');".to_owned(),
            2,
        ),
    ] {
        let (shown, code) = gen_on_terminal(name, &[], &body, None);
        assert_eq!(code, Some(1), "{name}: {shown}");
        assert_eq!(shown.matches(RESET).count(), resets, "{name}: {shown:?}");
        let line = |text: &str| {
            shown
                .lines()
                .find(|line| line.contains(text))
                .unwrap_or_else(|| panic!("{name}: no {text:?} in {shown:?}"))
        };
        assert_eq!(
            line("Error generating ./src/n.gen.ts").starts_with(RESET),
            resets > 0,
            "{name}: {shown:?}"
        );
        assert_eq!(
            line("Failed to generate 1 file.").starts_with(RESET),
            resets > 1,
            "{name}: {shown:?}"
        );
    }
}

/// The line an interrupted run prints on a terminal resets its styles, then
/// starts a line of its own, past the echoed `^C`, one left on or not, since
/// the handler asks nothing.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_interrupted_line_resets_a_terminal_s_styles() {
    for (name, leaves) in [("left_on", "\\x1b[8m"), ("none_sent", "")] {
        let body = format!(
            "\tconsole.log('a{leaves}');\n\
             \tawait spawn.program('python3').run(['-I', '-c', 'import signal, time; \
             signal.signal(signal.SIGINT, signal.SIG_IGN); print(\"ready\", flush=True); \
             time.sleep(60)']);"
        );
        let (shown, _) = gen_on_terminal(
            &format!("interrupted_{name}"),
            &["--allow-run=python3"],
            &body,
            Some("ready"),
        );
        assert!(
            shown.ends_with(&format!("ready\n^C{RESET}\n{INTERRUPTED}\n")),
            "{name}: {shown:?}"
        );
    }
}

/// A command in check mode writes nothing of the project: its box gives no
/// top-level entry a write rule, so a tool it starts can't write `src`,
/// though the same command's write mode can, while its temporary directory
/// stays its own.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_check_mode_run_writes_nothing_of_the_project() {
    let scratch = probe_tree("verb_box_check");
    let mut args = probe_args();
    args.push("--check".to_owned());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (_, stdout, stderr) = run(in_tree(fgro_command(&args), &scratch));
    let output = format!("{stdout}{stderr}");
    let probed = probed(&stdout, &stderr);
    let walled = support::write_refused_outside();
    for (name, what) in [("src", walled), ("top_level", walled), ("temp", "ok")] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    assert!(!scratch.0.join("project/src/x.txt").exists(), "{output}");
}
