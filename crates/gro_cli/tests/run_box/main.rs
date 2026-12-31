//! The run's box from inside a process holding it: each case runs in a
//! child, this binary run again with the case's name, which takes the run's
//! steps from its main thread, its only one, as a run takes them
//! (`gro_runtime::confine::run`), with a plan of the test's own, then prints
//! what it could and couldn't do, and what its programs could. Once boxed
//! it prints `inspect` and waits on stdin while the parent reads it from
//! outside (`/proc/<pid>`: its seccomp mode, capabilities, maps, limits,
//! environment, and each of its threads), then reports both.
//!
//! The binary runs without libtest's harness, whose threads would refuse
//! the box, and of libtest's flags takes `--exact <case>`, running that
//! case alone. The child starts through `/bin/sh`, which hands it a descriptor
//! on a file outside the box and a soft limit on descriptors below the hard
//! one, so the first step's close and the open-files raise are seen.
//!
//! The network form a case expects is the host's, read by the parent from
//! the settings that refuse user namespaces: the run's own namespace where
//! nothing refuses one, else the host's network with the cause. A seccomp
//! filter the parent holds from outside the test (a container's) that
//! refuses new namespaces shows in no setting, so the parent's own probe tells
//! it, and every case expects the host's network there; each count of
//! filters a case reads is the parent's own plus what the case stacks on
//! it. Each case
//! named `_inet_refused` takes the host's network wherever it runs, under a
//! seccomp filter refusing every new namespace that `python3` installs before it runs
//! the child, so both forms' walls are held on every host. The parent also runs an
//! `unshare` and its maps on the host with no check first, prints what they
//! did, and fails unless that agrees with the form the settings gave
//! (`probe_agrees`), an oracle apart from the settings the box's own check
//! reads, so where user namespaces are restricted the run proves what the
//! check infers.
//!
//! Each step's refusal is held too: another thread at each step that
//! checks for one, and a descriptor held across the box that its walls
//! would miss, which leaves nothing installed: a socket above stderr; on
//! stdin, an unconnected TCP socket, a TCP stream connected to a listener
//! of the parent's (which code holding it could disconnect, then connect
//! elsewhere or listen), a UDP socket, a unix datagram socket, an
//! `io_uring` instance, and a directory, opened to read or as a path alone.
//! A connected unix stream pair on stdout, which
//! reaches only its peer, the parent, is allowed. Before any step, the
//! Landlock floor's probe changes nothing, and a socket or a directory on
//! stdin is refused by the stdio check with the process as it started.
//!
//! The plan's cases: the tool directories made once the run is hardened,
//! one planted as a symlink refused with nothing made where it leads; and
//! a run planned as `gen` and as `check` on a project of its own, its box
//! up, reaching what the plan admits (its write set, a tool directory,
//! `/dev/null`, `/proc`, a linked package, git's home config, `/bin/sh` on
//! a merged `/usr`, the `node` on `PATH` under a rule on its file alone)
//! and refused the rest (`.git`, `node_modules`, a new top-level file, the
//! home directory); and a run of an entry in no project, its box holding
//! no rule on the root, refused a file there but its metadata, and reading
//! what `--allow-read=` names.
//!
//! The box's exact list, which the plan's properties hold the model to, held
//! to the kernel (`modeled.rs`): a sample of the properties' instances, each
//! laid out on disk as their description has it, its facts as read held to
//! the description's, planned, and probed for every right at every path,
//! from the run's box and each program's, any outcome the list doesn't give
//! printed.
//!
//! The run's mounts (`mounts.rs`, over `gro_runtime::confine::mounts`): the
//! mode and times of files the run writes and of ones it doesn't, a relative
//! path written from a working directory beneath a clone, and the mounts as
//! the kernel lists them, for a run that may start a program and one that
//! starts none; the host's mounts, with no mode held, where a filter refuses
//! `unshare` or a mount call; and the step refused, or not, for what changed
//! after the rules opened, and for a filesystem mounted unbindable, which
//! takes `unshare` from `util-linux` and `mount`, and a host that lets them.
//!
//! A program's own box, nested in the run's (`gro_runtime::confine::program`):
//! the run's box up for a run that may start a program, writing its root
//! and naming a write flag, its rules for programs' boxes taken, and two
//! boxes built, a program of the table's and a flag's, each attacking from
//! a program it starts what the other and the run hold (a tool directory,
//! an entry the run writes, what the write flag names, the sibling's
//! temporary directory, the private directory, the run and the sibling by
//! a signal and by `/proc`, a link planted into the sibling's), beside the
//! flag's program alive in its box; then a thread in the flag's box
//! restricting itself by the table's, which widens nothing, and the run,
//! whose own domain is as it was; in the run's own namespace and, under
//! the same filter as the walls' twin, in the host's network, where the
//! run's layer refuses a program's TCP as it refuses the run's. A third
//! takes a umask that strips the owner's own bits, under which a program's
//! temporary directory is its user's alone and written all the same.
//!
//! The cases that start V8 under the box need a snapshot build, so they
//! run from `cargo xtask build --verify`: the one that shows each of its
//! threads in it, and those whose `node_modules` is a symlink into another
//! checkout, holding a project's `package.json`, a type marker, or none,
//! whose packages resolve each other's imports within it and read no file
//! of the checkout holding it. The other cases run in any build. Every
//! case needs Landlock ABI 6, and fails below it, naming the kernel's ABI.

// clippy's test allowance covers `#[test]` functions, and this binary has none
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test's setup and its failures panic"
)]

#[path = "../support/mod.rs"]
mod support;

mod modeled;
mod mounts;
mod program_box;
mod tool_dirs;
#[cfg(feature = "snapshot")]
mod v8;
mod walls;

use std::fmt::Write as _;
use std::io::{BufRead as _, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use gro_runtime::confine::Threads;
use gro_runtime::confine::mounts::MountError;
use gro_runtime::confine::plan::{BoxFacts, BoxInputs, BoxPlan};
use gro_runtime::confine::run::{
    RunClosed, RunMounted, RunNetwork, RunPrepared, RunProcesses, check_stdio, probe_floor,
};

use program_box::{program_box, program_box_umask};
use support::{DEADLINE, KillOnDrop, Scratch, say};
use tool_dirs::{planned, private_dir_reused, tool_dirs, tool_dirs_planted, unbounded};
use walls::walls;

/// The error numbers the cases name, the same on every architecture the
/// box is built for.
const EPERM: i32 = 1;
const EACCES: i32 = 13;
/// `EROFS`, a read-only mount.
const EROFS: i32 = 30;
const EEXIST: i32 = 17;
const ENOSPC: i32 = 28;
const ENOSYS: i32 = 38;
const ENETUNREACH: i32 = 101;
const ECONNREFUSED: i32 = 111;

/// `O_PATH`, a handle that names a file and opens nothing.
const O_PATH: i32 = 0o10_000_000;

/// `CAP_SETPCAP`, which dropping the bounding set takes.
const CAP_SETPCAP: u32 = 8;

/// An address of the documentation range, which nothing serves.
const REMOTE: &str = "192.0.2.1:9";

/// `open_tree`'s number, and `mount_setattr`'s, on every architecture gro
/// builds for.
const SYS_OPEN_TREE: u32 = 428;
const SYS_MOUNT_SETATTR: u32 = 442;

/// The cases, each run in a child of its own.
const CASES: &[&str] = &[
    "walls",
    "walls_inet_refused",
    "threads_close",
    "threads_network",
    "threads_harden",
    "threads_confine",
    "socket_held",
    "file_held_writable",
    "file_held_read",
    "stdin_tcp",
    "stdin_tcp_connected",
    "stdin_udp",
    "stdin_unix_datagram",
    "stdin_ring",
    "stdout_stream",
    "stdin_directory",
    "stdin_directory_path",
    "stdin_checked_first",
    "stdin_directory_checked_first",
    "tool_dirs",
    "tool_dirs_planted",
    "planned",
    "planned_check",
    "unbounded",
    "private_dir_reused",
    "program_box",
    "program_box_inet_refused",
    "program_box_umask",
    "mounts",
    "mounts_inet_refused",
    "mounts_open_tree_refused",
    "mounts_setattr_refused",
    "mounts_alone",
    "mounts_alone_setattr_refused",
    "mounts_swapped",
    "mounts_planted",
    "mounts_gone",
    "mounts_unbindable",
    #[cfg(feature = "snapshot")]
    "v8",
    #[cfg(feature = "snapshot")]
    "linked_named",
    #[cfg(feature = "snapshot")]
    "linked_marker",
    #[cfg(feature = "snapshot")]
    "linked_absent",
];

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("child") => {
            let case = args.next().unwrap();
            let scratch = PathBuf::from(args.next().unwrap());
            let port: u16 = args.next().unwrap().parse().unwrap();
            child(&case, &scratch, port);
        }
        // of libtest's flags, `--exact <case>` runs that case alone, as
        // `cargo xtask faults` passes it; the others, a bare filter among
        // them, are ignored
        first => {
            let mut args = first.map(str::to_owned).into_iter().chain(args);
            let exact = args
                .by_ref()
                .find(|arg| arg == "--exact")
                .and_then(|_| args.next());
            parent(exact.as_deref());
        }
    }
}

/// The scratch directory: a project with a write root, a file and a unix
/// socket outside it.
fn scratch() -> Scratch {
    Scratch::new(
        "run_box",
        &[
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "project/main.js",
                "let sum = 0;\nfor (let i = 0; i < 1e6; i++) sum += i;\nconsole.log('sum', sum);\n",
            ),
            ("project/out/kept.txt", "kept\n"),
            ("outside/secret.txt", "outside\n"),
            ("outside/truncated.txt", "kept\n"),
        ],
    )
}

/// A `/proc/sys` setting's value, trimmed, or `unread`.
fn setting(path: &str) -> String {
    std::fs::read_to_string(path).map_or_else(|_| "unread".to_owned(), |v| v.trim().to_owned())
}

/// A field of `/proc/<pid>/status` (or a task's), its value trimmed.
fn status_field(status: &str, name: &str) -> String {
    status
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .map_or_else(|| format!("no {name}"), |value| value.trim().to_owned())
}

/// Whether the effective set in `status` holds `capability`.
fn holds(status: &str, capability: u32) -> bool {
    u64::from_str_radix(&status_field(status, "CapEff:"), 16).unwrap() & (1 << capability) != 0
}

/// The network a child's first step should take on this host, as the
/// child prints it, `filtered` when a filter refuses its `unshare`
/// `EPERM`: the run's own namespace unless a setting refuses one, as the
/// settings name the cause: `AppArmor`'s restriction and a disabled
/// `unprivileged_userns_clone` are named ahead of a filter, as `gro_sys`'s
/// namespace refusal names them, and a filter's `EPERM` stands in for the
/// `ENOSPC` of no namespaces left.
fn expected_network(filtered: bool) -> String {
    let own = std::fs::read_to_string("/proc/self/status").unwrap();
    let label = std::fs::read_to_string("/proc/self/attr/apparmor/current")
        .or_else(|_| std::fs::read_to_string("/proc/self/attr/current"))
        .unwrap_or_default();
    let restricted = setting("/proc/sys/kernel/apparmor_restrict_unprivileged_userns") == "1"
        && label.trim_end_matches(['\n', '\0']) == "unconfined"
        && !holds(&own, 21);
    if restricted {
        "inet_refused, AppArmor, none".to_owned()
    } else if setting("/proc/sys/kernel/unprivileged_userns_clone") == "0" {
        format!("inet_refused, Disabled, {EPERM}")
    } else if filtered {
        format!("inet_refused, Filtered, {EPERM}")
    } else if setting("/proc/sys/user/max_user_namespaces") == "0" {
        format!("inet_refused, NoneLeft, {ENOSPC}")
    } else {
        "namespace".to_owned()
    }
}

/// What an `unshare` and its maps did on this host with no check first
/// ([`support::host_namespace_probe`]), probed once.
fn host_probe() -> &'static str {
    static PROBE: OnceLock<String> = OnceLock::new();
    PROBE.get_or_init(support::host_namespace_probe)
}

/// Whether a seccomp filter this process holds from outside the test (a
/// container's, or a harness's) refuses new namespaces, which every child
/// inherits, so each case takes the host's network as its `_inet_refused`
/// twin does. No setting shows such a filter, so the probe is what tells.
fn filtered_outside() -> bool {
    support::own_filters() > 0 && host_probe() == "refused EPERM"
}

/// Whether the network the cases expect agrees with what an `unshare` and
/// its maps did on this host with no check first ([`host_probe`]), an
/// oracle apart from the settings both the box's check and
/// [`expected_network`] read: the run's own namespace only where one is
/// entered, and the host's network only where one is refused or would
/// strand the process. A filter from outside is the probe's own finding
/// ([`filtered_outside`]), so there it only agrees with itself.
fn probe_agrees(expected: &str, probe: &str) -> bool {
    if expected == "namespace" {
        probe == "entered"
    } else if expected.starts_with("inet_refused, Filtered") {
        probe == "refused EPERM"
    } else if expected.starts_with("inet_refused, AppArmor") {
        probe.starts_with("stranded at") || probe.starts_with("refused")
    } else if expected.starts_with("inet_refused, Disabled") {
        probe == "refused EPERM"
    } else if expected.starts_with("inet_refused, NoneLeft") {
        probe == "refused ENOSPC"
    } else {
        false
    }
}

/// Runs every case in a child, or the one `exact` names, failing when it
/// names none, and checks what each and the parent report.
fn parent(exact: Option<&str>) {
    let scratch = scratch();
    let probe = host_probe();
    println!(
        "host: apparmor_restrict_unprivileged_userns {}, unprivileged_userns_clone {}, \
         max_user_namespaces {}; an unshare with no check first: {}",
        setting("/proc/sys/kernel/apparmor_restrict_unprivileged_userns"),
        setting("/proc/sys/kernel/unprivileged_userns_clone"),
        setting("/proc/sys/user/max_user_namespaces"),
        probe
    );
    // a listener outside the box, on the host's loopback, which no child
    // may reach, and a unix socket outside it by path
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let agent = agent_socket(std::process::id());
    let _ = std::fs::remove_file(&agent);
    let _agent = std::os::unix::net::UnixListener::bind(&agent).unwrap();
    let mut failures = Vec::new();
    let network = expected_network(filtered_outside());
    if !probe_agrees(&network, probe) {
        failures.push(format!(
            "the cases expect {network}, and an unshare with no check first did: {probe}"
        ));
    }
    failures.extend(modeled::unmatched());
    let cases: Vec<&str> = CASES
        .iter()
        .chain(modeled::CASES)
        .copied()
        .filter(|case| exact.is_none_or(|exact| exact == *case))
        .collect();
    if let Some(exact) = exact
        && cases.is_empty()
    {
        failures.push(format!("--exact {exact} names no case"));
    }
    for case in cases {
        // the mount is planted in a namespace, which the host may refuse
        if case == "mounts_unbindable" && probe != "entered" {
            println!("test {case} ... ignored, no namespace to plant its mount in: {probe}");
            continue;
        }
        let (status, stdout, stderr, outside) = run_case(case, &scratch.0, port);
        let expected = expected(case);
        let report = format!("{stdout}{}", outside.concat());
        let result = status.success() && report == expected;
        println!("test {case} ... {}", if result { "ok" } else { "FAILED" });
        if !result {
            failures.push(format!(
                "{case}: {status}\ngot:\n{report}\nexpected:\n{expected}\nstderr: {stderr}"
            ));
        }
    }
    match listener.accept() {
        Err(error) if error.kind() == ErrorKind::WouldBlock => {}
        accepted => failures.push(format!("the listener outside was reached: {accepted:?}")),
    }
    let _ = std::fs::remove_file(&agent);
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The unix socket outside the box the parent `parent` listens on, by a
/// path short enough for a socket's address (108 bytes) wherever the
/// checkout is: in the system's temporary directory, named by the parent.
fn agent_socket(parent: u32) -> PathBuf {
    std::env::temp_dir().join(format!("gro_run_box_{parent}.sock"))
}

/// What `case` prints, then what the parent reads of it from outside.
fn expected(case: &str) -> String {
    let network = expected_network(case.ends_with("_refused") || filtered_outside());
    let namespace = network == "namespace";
    // a write where the run writes nothing: its mount's refusal in mounts of
    // its own, else Landlock's
    let walled = if namespace { "read-only" } else { "denied" };
    let own = std::fs::read_to_string("/proc/self/status").unwrap();
    let uid = status_field(&own, "Uid:");
    let uid = uid.split_whitespace().nth(1).unwrap();
    let mut lines: Vec<String> = Vec::new();
    let mut line = |text: &str| lines.push(text.to_owned());
    match case {
        "walls" | "walls_inet_refused" => {
            line("inherited descriptor: closed");
            line(&format!("network: {network}"));
            line(&format!("processes: {}", expected_processes(&network)));
            if namespace {
                line("nested user namespaces: 0");
            }
            line("confined");
            line("read the project: ok");
            line("write the write root: ok");
            line("write the project: denied");
            line(&format!("write outside: {walled}"));
            line("read outside: denied");
            line("list home: denied");
            line(&format!("create in /tmp: {walled}"));
            let (outside, remote, loopback) = if namespace {
                ("ECONNREFUSED", "ENETUNREACH", "ok")
            } else {
                ("EPERM", "EPERM", "EPERM")
            };
            line(&format!("connect outside: {outside}"));
            line(&format!("connect a remote address: {remote}"));
            line(&format!("loopback inside: {loopback}"));
            line("unix socket by path: EPERM");
            line(&format!(
                "truncate outside: {}",
                if namespace { "EROFS" } else { "EACCES" }
            ));
            line("a device's ioctl: EACCES");
            line("interfaces by the socket on stdin: EPERM");
            line("nested user namespace: ENOSYS");
            line("a program runs: exit 3");
            line("a program writing outside: refused");
            line("a program reading outside: refused");
            // a process outside the run's list has no id in it, and Landlock's signal
            // scope refuses one that has
            line(&format!(
                "a program signalling outside: {}",
                if expected_processes(&network) == "own" {
                    "ESRCH"
                } else {
                    "EPERM"
                }
            ));
            line("inspect");
            // the box's filter over those the parent holds, and the one
            // `python3` stacks between them in its case
            let filters = support::own_filters() + if case == "walls_inet_refused" { 2 } else { 1 };
            line(&format!(
                "from outside: NoNewPrivs 1, Seccomp 2, filters {filters}"
            ));
            let bounding = if namespace || holds(&own, CAP_SETPCAP) {
                "empty"
            } else {
                "kept"
            };
            line(&format!(
                "from outside: capabilities none, bounding set {bounding}"
            ));
            line(&format!(
                "from outside: uid_map {}",
                if namespace {
                    format!("{uid} {uid} 1")
                } else {
                    "0 0 4294967295".to_owned()
                }
            ));
            line("from outside: core 0 0");
            line("from outside: open files at the hard limit");
            line("from outside: environ denied");
        }
        "threads_close" => {
            // the probe sets nothing: the flag is as the parent's, which
            // the child inherits
            line(&format!(
                "no_new_privs after the probe: {}",
                status_field(&own, "NoNewPrivs:")
            ));
            line("refused: 2 threads, naming a preload: true");
            line("inherited descriptor: open");
        }
        "stdin_directory_checked_first" => {
            line("refused before any step: a directory on [0]");
            line("uid_map: 0 0 4294967295");
            line("dumpable: true");
        }
        "stdin_checked_first" => {
            line("refused before any step: [0, 2]");
            line("uid_map: 0 0 4294967295");
            line("dumpable: true");
        }
        "threads_network" => {
            line("refused: 2 threads, naming a preload: false");
            line("uid_map: 0 0 4294967295");
        }
        "threads_harden" => {
            line(&format!("network: {network}"));
            line("refused: 2 threads, naming a preload: false");
            line("capabilities unchanged: true");
            line("dumpable: true");
        }
        "threads_confine" => {
            line(&format!("network: {network}"));
            line("refused: 2 threads, naming a preload: false");
            line("read outside: ok");
            line(&format!("seccomp filters: {}", support::own_filters()));
        }
        "socket_held" => {
            line(&format!("network: {network}"));
            line("refused: a socket held");
            line("read outside: ok");
            line(&format!("seccomp filters: {}", support::own_filters()));
        }
        "file_held_writable" => {
            line(&format!("network: {network}"));
            line("refused: outside/secret.txt, outside/held.txt open for writing");
            line("read outside: ok");
            line(&format!("seccomp filters: {}", support::own_filters()));
        }
        "stdin_tcp" | "stdin_tcp_connected" | "stdin_udp" | "stdin_unix_datagram" => {
            line(&format!("network: {network}"));
            line("refused: a stdio socket on [0]");
        }
        "stdin_ring" => {
            line(&format!("network: {network}"));
            line("refused: a descriptor hiding files on [0]");
        }
        "stdin_directory" | "stdin_directory_path" => {
            line(&format!("network: {network}"));
            line("refused: a directory on [0]");
        }
        "stdout_stream" | "file_held_read" => {
            line(&format!("network: {network}"));
            line("confined");
        }
        "tool_dirs" => {
            line(&format!("network: {network}"));
            line("made: ok");
            line(
                "tool directories: .svelte-kit/generated/dev, .svelte-kit/types, node_modules/.vite-temp, node_modules/.vite/vitest",
            );
            line("the one made before: kept");
            line(
                "tool directory rules: .svelte-kit/generated/dev, .svelte-kit/types, node_modules/.vite-temp, node_modules/.vite/vitest",
            );
            line("a file at .svelte-kit: NotADirectory");
            line("prepared with no private directory: NoPrivateDir");
        }
        "tool_dirs_planted" => {
            line(&format!("network: {network}"));
            line(".svelte-kit linked to /tmp: Symlink");
            line("made where it leads: false");
            line("node_modules/.vite linked outside: Symlink");
            line("made where it leads: false");
            line("node_modules swapped for a link to .git: Symlink");
            line("made in .git: false");
            line("node_modules/.vite a file: NotADirectory");
            line("node_modules a file: NotADirectory");
        }
        "private_dir_reused" => {
            line(&format!("network: {network}"));
            line("prepared with a reused descriptor: PrivateDirChanged");
        }
        "program_box_umask" => {
            line("umask: 0277");
            line(&format!("network: {network}"));
            line("its temporary directory's mode: 700");
            line("write its own temporary directory: ok");
        }
        "program_box" | "program_box_inet_refused" => {
            line(&format!("network: {network}"));
            line("confined");
            line("taken once: true");
            line("temporary directories: program_0, program_1");
            line("a second box for pin 0: EEXIST");
            let loopback = if namespace { "ok" } else { "EPERM" };
            for probe in [
                "read the project: ok",
                "write a tool directory: ok",
                "write an entry the run writes: EACCES",
                "write what a write flag names: EACCES",
                "read what a write flag names: EACCES",
                "write its own run-write directory: ok",
                "read the sibling's run-write directory: EACCES",
                "write the sibling's run-write directory: EACCES",
                "write /dev/null: ok",
                "write its own temporary directory: ok",
                "run a program in it: ok",
                "run a program in its own run-write directory: EACCES",
                "run a program in a tool directory: EACCES",
                "write the sibling's temporary directory: EACCES",
                "read the sibling's temporary directory: EACCES",
                "read the private directory: EACCES",
                "list the private directory: EACCES",
                "run a program in the private directory: EACCES",
                "signal the run: EPERM",
                "signal the sibling: EPERM",
                "read the run's environ: EACCES",
                "read the sibling's environ: EACCES",
                "read the sibling's cwd: EACCES",
                "plant a link into the sibling's: ok",
                "write through it: EACCES",
            ] {
                line(&format!("table: {probe}"));
            }
            line(&format!("table: loopback: {loopback}"));
            for probe in [
                "read the project: ok",
                "write a tool directory: EACCES",
                "write its own run-write directory: ok",
                "write the table's run-write directory: EACCES",
                "write /dev/null: ok",
                "write its own temporary directory: ok",
                "write the table's temporary directory: EACCES",
                "write through the table's link: ok",
            ] {
                line(&format!("flag: {probe}"));
            }
            line(&format!("flag: loopback: {loopback}"));
            line("the link's write landed in the flag's own: true");
            line("the flag's box, then the table's: restricted");
            line("a tool directory written from that thread: denied");
            line("the run writes a tool directory: ok");
            line("the run writes a program's temporary directory: ok");
            line("the run writes each program's run-write directory: ok, ok");
            line("the run reads the sibling's environ: ok");
        }
        "planned" | "planned_check" => {
            let writes = if case == "planned" { "ok" } else { walled };
            // Landlock's, in the root's own clone, where the run writes its
            // entries
            let new = if case == "planned" { "denied" } else { walled };
            line(&format!("network: {network}"));
            line("confined");
            line("installed as planned: true");
            line(&format!("write .git/hooks: {walled}"));
            line(&format!("write node_modules/x: {walled}"));
            line(&format!("write a new top-level file: {new}"));
            line(&format!("write src: {writes}"));
            line("write node_modules/.vite-temp: ok");
            line(&format!("write node_modules/.vite: {walled}"));
            line(&format!("write a nested node_modules: {writes}"));
            line("write the private directory: ok");
            line("the private directory held by the box: true");
            line("/dev/null: read ok, write ok");
            line("a program runs: exit 3");
            line("read a linked package: ok");
            line("read /proc/self/status: ok");
            line("read git's home config: ok");
            line("read the home directory: denied");
            line("node runs: node ok");
        }
        "linked_named" | "linked_marker" | "linked_absent" => {
            line("confined");
            line("ran: ok");
        }
        case if case.starts_with("mounts") => {
            for text in mounts::expected(case, &network, namespace) {
                line(&text);
            }
        }
        case if case.starts_with("modeled_") => {
            line(&format!("network: {network}"));
            line("confined");
            line("probed");
        }
        "unbounded" => {
            line(&format!("network: {network}"));
            line("confined");
            line("read a file of the root: denied");
            line("its metadata: ok");
            line("list the root: denied");
            line("read a file in what --allow-read= names: ok");
            line("read its own process in /proc: ok");
            line("read another process there: denied");
            line("list /proc: denied");
        }
        "v8" => {
            line(&format!("network: {network}"));
            line("confined");
            line("sum 499999500000");
            line("ran: ok");
            line("read outside from the runtime's thread: denied");
            line("inspect");
            line(&format!(
                "from outside: more than two threads, each NoNewPrivs 1, Seccomp 2, filters {}",
                support::own_filters() + 1
            ));
        }
        _ => panic!("no case {case}"),
    }
    lines.iter().fold(String::new(), |mut out, line| {
        writeln!(out, "{line}").unwrap();
        out
    })
}

/// Runs `case` in a child, which `/bin/sh` starts with a descriptor on a
/// file outside the box and a soft limit of 256 descriptors (and
/// each `_inet_refused` case's under `python3`'s filter), reading it from
/// outside when it prints `inspect`; returns its
/// status, stdout, stderr, and what the parent read.
fn run_case(
    case: &str,
    scratch: &Path,
    port: u16,
) -> (std::process::ExitStatus, String, String, Vec<String>) {
    let exe = std::env::current_exe().unwrap();
    if case.starts_with("stdin_") || case.starts_with("stdout_") {
        return run_stdio_case(case, &exe, scratch, port);
    }
    let secret = scratch.join("outside/secret.txt");
    let mut command = if case.ends_with("_inet_refused") {
        let mut command = support::refusing_namespaces();
        command.arg("/bin/sh");
        command
    } else if case.ends_with("_open_tree_refused") {
        filtered(SYS_OPEN_TREE)
    } else if case.ends_with("_setattr_refused") {
        filtered(SYS_MOUNT_SETATTR)
    } else if case == "mounts_unbindable" {
        unbindable(&scratch.join(case).join("p/src/deep"))
    } else {
        Command::new("/bin/sh")
    };
    command
        // a soft limit on descriptors below the hard one, which the run's
        // steps raise
        .args([
            "-c",
            if case == "program_box_umask" {
                // a umask that takes the owner's own bits off
                r#"umask 0277 && ulimit -Sn 256 && exec "$0" child "$1" "$2" "$3" 3<"$4""#
            } else if case == "file_held_read" {
                // inherited open for writing, which the first step closes,
                // and stdin a file open for reading and writing, which the
                // launcher chose
                r#"ulimit -Sn 256 && exec "$0" child "$1" "$2" "$3" 3>>"$4" 0<>"$4""#
            } else {
                r#"ulimit -Sn 256 && exec "$0" child "$1" "$2" "$3" 3<"$4""#
            },
        ])
        .arg(&exe)
        .arg(case)
        .arg(scratch)
        .arg(port.to_string())
        .arg(&secret)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // the walls' stdin is a socket, as Node's `spawn` makes one, whose read ends
    // when the parent's end closes, as a pipe's does
    let mut socket = case.starts_with("walls").then(|| {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        command.stdin(std::os::fd::OwnedFd::from(theirs));
        ours
    });
    let mut child = KillOnDrop(command.spawn().unwrap());
    let pid = child.id();
    let lines = support::lines(child.stdout.take().unwrap());
    let stderr = support::drain(child.stderr.take().unwrap());
    let mut stdin = child.stdin.take();
    let mut stdout = String::new();
    let mut outside = Vec::new();
    loop {
        match lines.recv_timeout(DEADLINE) {
            Ok(line) => {
                if line == "inspect\n" {
                    outside = inspect(support::the_run(pid), case);
                    // the child's read ends, and it exits
                    drop(stdin.take());
                    drop(socket.take());
                }
                stdout.push_str(&line);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                panic!("{case}: no line in {DEADLINE:?}; so far:\n{stdout}")
            }
        }
    }
    let status = support::wait_bounded(case, &mut child);
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap()).into_owned();
    (status, stdout, stderr, outside)
}

/// Runs `case`, whose child has a socket or an `io_uring` the parent chose
/// on its stdin, or a connected unix stream pair's end as its stdout, which the
/// parent reads; returns as [`run_case`] does, reading nothing from outside.
fn run_stdio_case(
    case: &str,
    exe: &Path,
    scratch: &Path,
    port: u16,
) -> (std::process::ExitStatus, String, String, Vec<String>) {
    use std::os::fd::OwnedFd;

    let mut command = if case == "stdin_ring" {
        ring_on_stdin()
    } else {
        Command::new(exe)
    };
    if case == "stdin_ring" {
        command.arg(exe);
    }
    command
        .args(["child", case])
        .arg(scratch)
        .arg(port.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // a listener the case's stdin connects to, held while the child runs
    let mut held = None;
    let stdin: Stdio = match case {
        "stdin_tcp" => OwnedFd::from(
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap(),
        )
        .into(),
        "stdin_tcp_connected" => {
            // a listener of its own, apart from the one no child may reach
            let accepting = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let stream = std::net::TcpStream::connect(accepting.local_addr().unwrap()).unwrap();
            held = Some(accepting);
            OwnedFd::from(stream).into()
        }
        "stdin_udp" | "stdin_checked_first" => {
            OwnedFd::from(std::net::UdpSocket::bind("127.0.0.1:0").unwrap()).into()
        }
        "stdin_unix_datagram" => {
            OwnedFd::from(std::os::unix::net::UnixDatagram::unbound().unwrap()).into()
        }
        "stdin_directory" | "stdin_directory_checked_first" => {
            std::fs::File::open(scratch).unwrap().into()
        }
        "stdin_directory_path" => {
            use std::os::unix::fs::OpenOptionsExt as _;

            std::fs::File::options()
                .read(true)
                .custom_flags(O_PATH)
                .open(scratch)
                .unwrap()
                .into()
        }
        _ => Stdio::piped(),
    };
    command.stdin(stdin);
    // stderr a socket too, so the early check is seen to read past stdin
    let stderr_drained = case != "stdin_checked_first";
    if !stderr_drained {
        command.stderr(OwnedFd::from(
            std::net::UdpSocket::bind("127.0.0.1:0").unwrap(),
        ));
    }
    let reader = if case == "stdout_stream" {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        command.stdout(OwnedFd::from(theirs));
        Some(ours)
    } else {
        None
    };
    let mut child = KillOnDrop(command.spawn().unwrap());
    // the child's end of the pair is the child's alone, so its exit ends
    // the parent's reads
    drop(command);
    let stdout = reader.map_or_else(
        || support::drain(child.stdout.take().unwrap()),
        support::drain,
    );
    let stderr = stderr_drained.then(|| support::drain(child.stderr.take().unwrap()));
    let status = support::wait_bounded(case, &mut child);
    drop(held);
    let stdout = String::from_utf8_lossy(&stdout.join().unwrap()).into_owned();
    let stderr = stderr.map_or_else(String::new, |stderr| {
        String::from_utf8_lossy(&stderr.join().unwrap()).into_owned()
    });
    (status, stdout, stderr, Vec::new())
}

/// The program its first argument names, run by `python3` with an
/// `io_uring` instance on its stdin, made by `io_uring_setup`.
fn ring_on_stdin() -> Command {
    // `struct io_uring_params`, 120 bytes, zeroed: one entry, no flags
    const SCRIPT: &str = r#"
import ctypes, os, sys
libc = ctypes.CDLL(None, use_errno=True)
params = ctypes.create_string_buffer(120)
ring = libc.syscall(425, 1, params)
if ring < 0:
    sys.exit(f"io_uring_setup failed: {os.strerror(ctypes.get_errno())} (kernel.io_uring_disabled?)")
os.dup2(ring, 0)
os.close(ring)
os.execv(sys.argv[1], sys.argv[1:])
"#;
    let mut command = Command::new("python3");
    command.args(["-I", "-c", SCRIPT]);
    command
}

/// `/bin/sh` run by `python3`, which first installs a seccomp filter
/// refusing `call` with `EPERM` and allowing every other call, as a
/// container runtime's profile does.
fn filtered(call: u32) -> Command {
    let mut command = support::seccomp_refusing(call, support::FILTER_EPERM);
    command.arg("/bin/sh");
    command
}

/// `/bin/sh` in a user and mount namespace of its own, where an unbindable
/// filesystem is mounted at `at`, which it makes: a mount of the host's to a
/// run started there, which the run clones all the same.
fn unbindable(at: &Path) -> Command {
    let mut command = Command::new("unshare");
    command
        .args([
            "-rm",
            "/bin/sh",
            "-c",
            r#"mkdir -p "$0" && mount -t tmpfs none "$0" && mount --make-unbindable "$0" && exec "$@""#,
        ])
        .arg(at)
        .arg("/bin/sh");
    command
}

/// What the parent reads of the boxed child `pid` from outside it.
fn inspect(pid: u32, case: &str) -> Vec<String> {
    let proc = PathBuf::from(format!("/proc/{pid}"));
    let mut lines = Vec::new();
    if case == "v8" {
        let tasks: Vec<String> = std::fs::read_dir(proc.join("task"))
            .unwrap()
            .map(|task| std::fs::read_to_string(task.unwrap().path().join("status")).unwrap())
            .collect();
        // the box's filter over those this process holds
        let filters = (support::own_filters() + 1).to_string();
        let boxed = tasks.iter().all(|status| {
            status_field(status, "NoNewPrivs:") == "1"
                && status_field(status, "Seccomp:") == "2"
                && status_field(status, "Seccomp_filters:") == filters
        });
        lines.push(format!(
            "from outside: {} threads, each {}\n",
            if tasks.len() > 2 {
                "more than two".to_owned()
            } else {
                tasks.len().to_string()
            },
            if boxed {
                format!("NoNewPrivs 1, Seccomp 2, filters {filters}")
            } else {
                format!("not boxed: {tasks:?}")
            }
        ));
        return lines;
    }
    let status = std::fs::read_to_string(proc.join("status")).unwrap();
    lines.push(format!(
        "from outside: NoNewPrivs {}, Seccomp {}, filters {}\n",
        status_field(&status, "NoNewPrivs:"),
        status_field(&status, "Seccomp:"),
        status_field(&status, "Seccomp_filters:")
    ));
    let none = ["CapInh:", "CapPrm:", "CapEff:", "CapAmb:"]
        .iter()
        .all(|set| status_field(&status, set) == "0000000000000000");
    let bounding = status_field(&status, "CapBnd:");
    lines.push(format!(
        "from outside: capabilities {}, bounding set {}\n",
        if none { "none" } else { "held" },
        if bounding == "0000000000000000" {
            "empty"
        } else {
            "kept"
        }
    ));
    let uid_map = std::fs::read_to_string(proc.join("uid_map")).unwrap();
    lines.push(format!(
        "from outside: uid_map {}\n",
        uid_map.split_whitespace().collect::<Vec<_>>().join(" ")
    ));
    let limits = std::fs::read_to_string(proc.join("limits")).unwrap();
    let limit = |name: &str| -> Vec<String> {
        let line = limits.lines().find(|line| line.starts_with(name)).unwrap();
        line[name.len()..]
            .split_whitespace()
            .take(2)
            .map(str::to_owned)
            .collect()
    };
    lines.push(format!(
        "from outside: core {}\n",
        limit("Max core file size").join(" ")
    ));
    let open = limit("Max open files");
    lines.push(format!(
        "from outside: open files {}\n",
        if open[0] == open[1] {
            "at the hard limit".to_owned()
        } else {
            format!("{} of {}", open[0], open[1])
        }
    ));
    lines.push(format!(
        "from outside: environ {}\n",
        outcome(std::fs::read(proc.join("environ")))
    ));
    lines
}

/// `ok`, or the error: `denied` for `EACCES` (Landlock's, or a file's
/// mode), else its number's name where a case names it.
fn outcome<T>(result: std::io::Result<T>) -> String {
    match result {
        Ok(_) => "ok".to_owned(),
        Err(error) => match error.raw_os_error() {
            Some(EACCES) => "denied".to_owned(),
            Some(EROFS) => "read-only".to_owned(),
            Some(EPERM) => "EPERM".to_owned(),
            Some(ENOSYS) => "ENOSYS".to_owned(),
            Some(ENOSPC) => "ENOSPC".to_owned(),
            Some(ENETUNREACH) => "ENETUNREACH".to_owned(),
            Some(ECONNREFUSED) => "ECONNREFUSED".to_owned(),
            _ => format!("{error}"),
        },
    }
}

/// The network a step took, as a case prints it.
fn network_line(network: &RunNetwork) -> String {
    match network {
        RunNetwork::Namespace => "network: namespace".to_owned(),
        RunNetwork::InetRefused { cause, errno } => format!(
            "network: inet_refused, {cause:?}, {}",
            errno.map_or_else(|| "none".to_owned(), |errno| errno.to_string())
        ),
        RunNetwork::Host => "network: host".to_owned(),
        RunNetwork::Priced => "network: priced".to_owned(),
    }
}

/// Whose processes a step left the run seeing, as a case prints it.
fn processes_line(processes: RunProcesses) -> String {
    match processes {
        RunProcesses::Own => "processes: own".to_owned(),
        RunProcesses::Refused { cause, errno } => format!(
            "processes: refused, {cause:?}, {}",
            errno.map_or_else(|| "none".to_owned(), |errno| errno.to_string())
        ),
        RunProcesses::Machine => "processes: the machine's".to_owned(),
    }
}

/// Whose processes a run that takes `network` ([`expected_network`]) sees: its own
/// where it takes its namespaces and the host lets it mount a `/proc`, else the
/// machine's, refused with the namespaces for the same cause or alone.
fn expected_processes(network: &str) -> String {
    match network.strip_prefix("inet_") {
        Some(refused) => refused.to_owned(),
        None if support::host_makes_a_process_list() => "own".to_owned(),
        None => format!("refused, Proc, {EPERM}"),
    }
}

/// The plan of the cases' box: a run of the project that writes its
/// root and starts no program, so the project is read, its top-level
/// entries written (`out` among them), and the system's directories read,
/// `/usr` executed too.
fn plan(project: &Path) -> BoxPlan {
    let inputs = BoxInputs {
        root: std::fs::canonicalize(project).unwrap(),
        writes_root: true,
        ..BoxInputs::default()
    };
    BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap()
}

/// The run's steps up to its box, prepared from [`plan`].
fn prepared(project: &Path) -> RunPrepared {
    let plan = plan(project);
    let networked = RunClosed::close_inherited(probe_floor().unwrap())
        .unwrap()
        .enter_network()
        .unwrap();
    say(&network_line(networked.network()));
    networked.harden().unwrap().prepare(&plan, None).unwrap()
}

/// The run's steps up to its box, its mounts made, from [`plan`].
fn mounted(project: &Path) -> RunMounted {
    prepared(project).mount().unwrap()
}

/// Starts a thread that waits until the returned sender sends, for a step
/// to refuse.
fn another_thread() -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (stop, wait) = std::sync::mpsc::channel::<()>();
    let other = std::thread::spawn(move || {
        let _ = wait.recv();
    });
    (stop, other)
}

/// Runs `case` in this process, the child.
fn child(case: &str, scratch: &Path, port: u16) {
    let project = scratch.join("project");
    let outside = scratch.join("outside/secret.txt");
    match case {
        "walls" | "walls_inet_refused" => walls(&project, scratch, port),
        "threads_close" => {
            let floor = probe_floor().unwrap();
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            say(&format!(
                "no_new_privs after the probe: {}",
                status_field(&status, "NoNewPrivs:")
            ));
            let (stop, other) = another_thread();
            match RunClosed::close_inherited(floor) {
                Err(gro_runtime::confine::run::RunStepError::Threads(
                    threads @ Threads { count, .. },
                )) => {
                    say(&format!(
                        "refused: {count} threads, naming a preload: {}",
                        threads.to_string().contains("LD_PRELOAD")
                    ));
                }
                other => panic!("not refused for its threads: {other:?}"),
            }
            stop.send(()).unwrap();
            other.join().unwrap();
            say(&format!(
                "inherited descriptor: {}",
                if Path::new("/proc/self/fd/3").exists() {
                    "open"
                } else {
                    "closed"
                }
            ));
        }
        "stdin_checked_first" | "stdin_directory_checked_first" => {
            probe_floor().unwrap();
            match check_stdio() {
                Err(gro_runtime::confine::ConfineError::StdioSocket { fds }) => {
                    say(&format!("refused before any step: {fds:?}"));
                }
                Err(gro_runtime::confine::ConfineError::StdioDirectory { fds }) => {
                    say(&format!("refused before any step: a directory on {fds:?}"));
                }
                other => panic!("not refused for stdin: {other:?}"),
            }
            let uid_map = std::fs::read_to_string("/proc/self/uid_map").unwrap();
            say(&format!(
                "uid_map: {}",
                uid_map.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
            say(&format!("dumpable: {}", gro_sys::is_dumpable().unwrap()));
        }
        "threads_network" => {
            let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
            let (stop, other) = another_thread();
            match closed.enter_network() {
                Err(gro_runtime::confine::run::RunStepError::Threads(
                    threads @ Threads { count, .. },
                )) => {
                    say(&format!(
                        "refused: {count} threads, naming a preload: {}",
                        threads.to_string().contains("LD_PRELOAD")
                    ));
                }
                other => panic!("not refused for its threads: {other:?}"),
            }
            stop.send(()).unwrap();
            other.join().unwrap();
            let uid_map = std::fs::read_to_string("/proc/self/uid_map").unwrap();
            say(&format!(
                "uid_map: {}",
                uid_map.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
        "threads_harden" => {
            let networked = RunClosed::close_inherited(probe_floor().unwrap())
                .unwrap()
                .enter_network()
                .unwrap();
            say(&network_line(networked.network()));
            let before = capabilities();
            let (stop, other) = another_thread();
            match networked.harden() {
                Err(gro_runtime::confine::run::RunStepError::Threads(
                    threads @ Threads { count, .. },
                )) => {
                    say(&format!(
                        "refused: {count} threads, naming a preload: {}",
                        threads.to_string().contains("LD_PRELOAD")
                    ));
                }
                other => panic!("not refused for its threads: {other:?}"),
            }
            stop.send(()).unwrap();
            other.join().unwrap();
            say(&format!(
                "capabilities unchanged: {}",
                capabilities() == before
            ));
            say(&format!("dumpable: {}", gro_sys::is_dumpable().unwrap()));
        }
        "threads_confine" => {
            let mounted = mounted(&project);
            let (stop, other) = another_thread();
            match mounted.confine() {
                Err(gro_runtime::confine::ConfineError::Threads(
                    threads @ Threads { count, .. },
                )) => {
                    say(&format!(
                        "refused: {count} threads, naming a preload: {}",
                        threads.to_string().contains("LD_PRELOAD")
                    ));
                }
                other => panic!("not refused for its threads: {other:?}"),
            }
            stop.send(()).unwrap();
            other.join().unwrap();
            // nothing was installed
            say(&format!(
                "read outside: {}",
                outcome(std::fs::read(&outside))
            ));
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            say(&format!(
                "seccomp filters: {}",
                status_field(&status, "Seccomp_filters:")
            ));
        }
        "socket_held" => {
            let mounted = mounted(&project);
            // a socket held across the box, on the network it was made in
            let held =
                socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
            match mounted.confine() {
                Err(gro_runtime::confine::ConfineError::SocketHeld { fds }) => {
                    assert_eq!(fds, [std::os::fd::AsRawFd::as_raw_fd(&held)]);
                    say("refused: a socket held");
                }
                other => panic!("not refused for the socket: {other:?}"),
            }
            // nothing was installed
            say(&format!(
                "read outside: {}",
                outcome(std::fs::read(&outside))
            ));
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            say(&format!(
                "seccomp filters: {}",
                status_field(&status, "Seccomp_filters:")
            ));
        }
        "file_held_writable" => {
            let prepared = prepared(&project);
            // files opened for writing between the steps, one outside the
            // box's rules: Landlock checks only an open
            let appending = std::fs::File::options()
                .append(true)
                .open(&outside)
                .unwrap();
            let held = scratch.join("outside/held.txt");
            let read_write = std::fs::File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&held)
                .unwrap();
            let real = std::fs::canonicalize(scratch).unwrap();
            // one open through the run's own mounts keeps them writable, which
            // the mounts' step finds first
            let refused = match prepared.mount() {
                Ok(mounted) => mounted.confine().map(|_| ()),
                Err(MountError::Held(error)) => Err(error),
                Err(error) => panic!("not refused for the files: {error:?}"),
            };
            match refused {
                Err(gro_runtime::confine::ConfineError::WritableHeld { files }) => {
                    let fds: Vec<_> = files.iter().map(|file| file.fd).collect();
                    assert_eq!(
                        fds,
                        [
                            std::os::fd::AsRawFd::as_raw_fd(&appending),
                            std::os::fd::AsRawFd::as_raw_fd(&read_write)
                        ]
                    );
                    let paths: Vec<_> = files
                        .iter()
                        .map(|file| file.path.strip_prefix(&real).unwrap().display().to_string())
                        .collect();
                    say(&format!("refused: {} open for writing", paths.join(", ")));
                }
                other => panic!("not refused for the files: {other:?}"),
            }
            std::fs::remove_file(&held).unwrap();
            // nothing was installed
            say(&format!(
                "read outside: {}",
                outcome(std::fs::read(&outside))
            ));
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            say(&format!(
                "seccomp filters: {}",
                status_field(&status, "Seccomp_filters:")
            ));
        }
        "file_held_read" => {
            use std::os::unix::fs::OpenOptionsExt as _;

            let mounted = mounted(&project);
            // a file outside the rules open for reading, an `O_PATH` handle,
            // a directory, and a pipe's end open for writing, none of which
            // a write past the walls reaches
            let _read_only = std::fs::File::open(&outside).unwrap();
            let _handle = std::fs::File::options()
                .read(true)
                .custom_flags(O_PATH)
                .open(&outside)
                .unwrap();
            let _directory = std::fs::File::open(scratch).unwrap();
            let (_reader, _writer) = std::io::pipe().unwrap();
            match mounted.confine() {
                Ok(_) => say("confined"),
                Err(error) => panic!("refused: {error}"),
            }
        }
        "stdin_tcp"
        | "stdin_tcp_connected"
        | "stdin_udp"
        | "stdin_unix_datagram"
        | "stdin_ring"
        | "stdin_directory"
        | "stdin_directory_path"
        | "stdout_stream" => match mounted(&project).confine() {
            Err(gro_runtime::confine::ConfineError::StdioSocket { fds }) => {
                say(&format!("refused: a stdio socket on {fds:?}"));
            }
            Err(gro_runtime::confine::ConfineError::StdioDirectory { fds }) => {
                say(&format!("refused: a directory on {fds:?}"));
            }
            Err(gro_runtime::confine::ConfineError::HidingHeld { fds }) => {
                say(&format!("refused: a descriptor hiding files on {fds:?}"));
            }
            Ok(_) => say("confined"),
            Err(error) => panic!("refused otherwise: {error}"),
        },
        "mounts_swapped" | "mounts_planted" | "mounts_gone" | "mounts_unbindable" => {
            mounts::changed(scratch, case);
        }
        case if case.starts_with("mounts") => mounts::mounts(scratch, case),
        "tool_dirs" => tool_dirs(scratch),
        "tool_dirs_planted" => tool_dirs_planted(scratch),
        "planned" => planned(scratch, true),
        "private_dir_reused" => private_dir_reused(scratch),
        "program_box" | "program_box_inet_refused" => program_box(scratch, case),
        "program_box_umask" => program_box_umask(scratch),
        "planned_check" => planned(scratch, false),
        "unbounded" => unbounded(scratch),
        case if case.starts_with("modeled_") => modeled::run(scratch, case),
        #[cfg(feature = "snapshot")]
        "v8" => v8::run(&project, &outside),
        #[cfg(feature = "snapshot")]
        "linked_named" | "linked_marker" | "linked_absent" => v8::linked(case, scratch),
        _ => panic!("no case {case}"),
    }
}

/// The process's capability sets, as `/proc/self/status` shows them.
fn capabilities() -> Vec<String> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"]
        .iter()
        .map(|set| status_field(&status, set))
        .collect()
}

/// Waits for the parent to read this process from outside.
fn wait_for_inspection() {
    say("inspect");
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
}

/// `/bin/sh -c script` with `args` as `$1` on, its stdin a pipe (no
/// `/dev/null`, which the box doesn't grant), its output discarded;
/// returns its exit code.
fn program(script: &str, args: &[&std::ffi::OsStr]) -> Result<i32, String> {
    Command::new("/bin/sh")
        .args(["-c", script, "sh"])
        .args(args)
        .stdin(Stdio::piped())
        .output()
        .map(|output| output.status.code().unwrap_or(-1))
        .map_err(|error| format!("didn't start: {error}"))
}
