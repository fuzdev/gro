//! `gro run` granted a host, from its command line on: the network helper its start
//! starts, what ends the run where that fails, how the two end, the runs that have
//! none, and what a person who types the helper's argument gets.
//!
//! No flag grants a host yet and no program can import the module, so a run is
//! granted one, and given its handle as the global `net`, by a variable
//! (`gro_runtime::net_helper::TEST_NET_ENV`), which only the build these tests make
//! reads. The helper itself, its box, and what a fetch does are `net_helper`'s.
//!
//! A run starts in its box only from a snapshot build, so most of these run from
//! `cargo xtask build --verify` and are ignored in a plain `cargo test`. They need
//! Landlock ABI 6, `python3`, and `prlimit`, for a user who isn't root, and
//! where a process may make namespaces, `unshare`. Every server is on loopback.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::io::Write as _;
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;

use gro_runtime::net_helper::testing::first_message;
use gro_runtime::net_helper::{HELPER_ARG, TEST_NET_ENV};
use gro_runtime::net_testing::site::Site;
use gro_sys::helper::{control_pair, send};
use support::{
    DEADLINE, FILTER_ENOSYS, FILTER_EPERM, FirstProcess, GRO_FALLBACK, GRO_TEST_UNBOXED,
    KillOnDrop, NETWORK_NOTE, SYS_LANDLOCK_CREATE_RULESET, SYS_UNSHARE, Scratch, fgro_command,
    first_process_command, helper_of, helpers_of, host_namespace_probe, processes, runs,
    seccomp_refusing, signal, spawn, stat, wait_bounded, wait_until, wrapped_fgro_command,
};

/// `setsid`, which the helper calls as it starts and the run never does, and
/// `epoll_create1`, which the helper calls before it says anything and the run
/// after it has heard.
#[cfg(target_arch = "x86_64")]
const SYS_SETSID: u32 = 112;
#[cfg(target_arch = "aarch64")]
const SYS_SETSID: u32 = 157;
#[cfg(target_arch = "x86_64")]
const SYS_EPOLL_CREATE1: u32 = 291;
#[cfg(target_arch = "aarch64")]
const SYS_EPOLL_CREATE1: u32 = 20;

/// The signals that stop a process and continue it, by Linux's numbers, `libc`
/// being no dependency of the tests.
const SIGSTOP: i32 = 19;
const SIGCONT: i32 = 18;

/// What a run whose helper didn't start prints, before why.
const NO_HELPER: &str =
    "error: failed to start the gro process that reaches the network for the run: ";

/// A project of three programs. `main.mjs` prints what `net.fetch` gives of each of
/// its arguments, or why it gives nothing; `waits.mjs` of its one argument, then
/// again once there's a file `ask`; and `idles.mjs` what `net` is, then goes on.
fn project(name: &str) -> Scratch {
    Scratch::new(
        name,
        &[
            ("package.json", "{\"name\": \"p\"}\n"),
            (
                "main.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
for (const url of args) {
	const said = (error) => error.cause?.message ?? error.message;
	console.log(await net.fetch(url).then((response) => response.text(), said));
}
",
            ),
            (
                "waits.mjs",
                "import {args} from '@fuzdev/gro/args.ts';
import {fs} from '@fuzdev/gro/fs.ts';
const said = (error) => error.cause?.message ?? error.message;
const fetched = () => net.fetch(args[0]).then((response) => response.text(), said);
console.log(await fetched());
while (!(await fs.project.exists('ask'))) await new Promise((resolve) => setTimeout(resolve, 5));
console.log(await fetched());
",
            ),
            (
                "idles.mjs",
                "console.log(typeof net);\nsetInterval(() => {}, 1000);\n",
            ),
        ],
    )
}

/// `command` run in `project`, granted `hosts`.
fn granted(mut command: Command, project: &Scratch, hosts: &str) -> Command {
    command.current_dir(&project.0).env(TEST_NET_ENV, hosts);
    command
}

/// The code, stdout, and stderr of `command`, its note on namespaces left out.
fn ended(command: Command) -> (Option<i32>, String, String) {
    let output = spawn(command, b"");
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr)
            .unwrap()
            .split_inclusive('\n')
            .filter(|line| !line.starts_with(NETWORK_NOTE))
            .collect(),
    )
}

/// A run going on, and the lines it prints.
struct Going {
    run: KillOnDrop,
    lines: Receiver<String>,
}

impl Going {
    fn start(mut command: Command) -> Self {
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut run = KillOnDrop(command.spawn().unwrap());
        let lines = support::lines(run.stdout.take().unwrap());
        Self { run, lines }
    }

    fn hear(&self) -> String {
        let line = self.lines.recv_timeout(DEADLINE).unwrap();
        line.trim_end().to_owned()
    }
}

/// The kinds of run there are in a box: one that starts no program, in the host's
/// network, and one that may, in its own where it can.
const BOXED: [&[&str]; 2] = [&["run"], &["run", "--allow-run=true"]];

/// A boxed run fetches from the host it's granted and no other, by one helper, which
/// names itself, and says nothing of the grant where another process could read it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_boxed_run_fetches_by_its_helper() {
    let project = project("run_net_boxed");
    let [a, b] = [Site::start().unwrap(), Site::start().unwrap()];
    for flags in BOXED {
        let [ok, other] = [&a, &b].map(|site| format!("{}/ok", site.origin));
        let args = [flags, &["main.mjs", &ok]].concat();
        assert_eq!(
            ended(granted(fgro_command(&args), &project, &a.host)),
            (Some(0), "ok\n".to_owned(), String::new()),
            "{flags:?}"
        );
        let args = [flags, &["main.mjs", &other]].concat();
        let (code, stdout, _) = ended(granted(fgro_command(&args), &project, &a.host));
        assert_eq!(code, Some(1), "{flags:?}");
        assert!(stdout.contains(&b.host) && stdout != "ok\n", "{stdout}");

        let args = [flags, &["idles.mjs"]].concat();
        let going = Going::start(granted(fgro_command(&args), &project, &a.host));
        assert_eq!(going.hear(), "object");
        let helper = helper_of(going.run.id());
        let of = |file: &str| std::fs::read(format!("/proc/{helper}/{file}")).unwrap();
        assert_eq!(of("cmdline"), format!("gro\0{HELPER_ARG}\0").into_bytes());
        assert_eq!(of("comm"), b"gro\n");
    }
}

/// A run granted no host starts no process.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_granted_no_host_has_no_helper() {
    let project = project("run_net_none");
    for flags in BOXED {
        let mut command = fgro_command(&[flags, &["idles.mjs"]].concat());
        command.current_dir(&project.0).env_remove(TEST_NET_ENV);
        let going = Going::start(command);
        assert_eq!(going.hear(), "undefined");
        assert_eq!(helpers_of(going.run.id()), [0; 0], "{flags:?}");
    }
}

/// A run in no box, under `-A` or where the box can't go up, fetches by its own
/// process, with no helper.
#[test]
fn a_run_in_no_box_has_no_helper() {
    let project = project("run_net_unboxed");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let below_the_floor = |args: &[&str]| {
        let filter = seccomp_refusing(SYS_LANDLOCK_CREATE_RULESET, FILTER_ENOSYS);
        let mut command = wrapped_fgro_command(filter, args);
        command
            .env_remove(GRO_TEST_UNBOXED)
            .env(GRO_FALLBACK, "all");
        command
    };
    for how in ["-A", "all"] {
        let command = |args: &[&str]| match how {
            "-A" => fgro_command(&[&["run", "-A"], args].concat()),
            _ => below_the_floor(&[&["run"], args].concat()),
        };
        let (code, stdout, stderr) =
            ended(granted(command(&["main.mjs", &ok]), &project, &site.host));
        assert_eq!((code, &*stdout), (Some(0), "ok\n"), "{how}: {stderr}");
        assert_eq!(stderr.is_empty(), how == "-A", "{stderr}");
        let going = Going::start(granted(command(&["idles.mjs"]), &project, &site.host));
        assert_eq!(going.hear(), "object", "{how}");
        assert_eq!(helpers_of(going.run.id()), [0; 0], "{how}");
    }
}

/// Where the kernel refuses the run its namespaces, its helper connects for it all
/// the same.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_box_without_namespaces_has_its_helper() {
    let project = project("run_net_no_namespaces");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    for flags in BOXED {
        let filter = seccomp_refusing(SYS_UNSHARE, FILTER_EPERM);
        let command = wrapped_fgro_command(filter, &[flags, &["main.mjs", &ok]].concat());
        assert_eq!(
            ended(granted(command, &project, &site.host)),
            (Some(0), "ok\n".to_owned(), String::new()),
            "{flags:?}"
        );
    }
}

/// A helper that can't be started, one that can't get ready, one that ends with
/// nothing said, and one given what isn't a host each end the run before any of its
/// code, with 1 and why.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_whose_helper_fails_doesn_t_start() {
    let project = project("run_net_fails");
    for flags in BOXED {
        for (wrapper, hosts, why) in [
            (None, "localhost,a b", "its grant can't be read"),
            (
                Some(seccomp_refusing(SYS_SETSID, FILTER_EPERM)),
                "localhost",
                "it can't leave the terminal: Operation not permitted (os error 1)",
            ),
            (
                Some(seccomp_refusing(SYS_EPOLL_CREATE1, FILTER_EPERM)),
                "localhost",
                "it ended as it started",
            ),
            (
                Some({
                    let mut command = Command::new("prlimit");
                    command.arg("--nproc=1");
                    command
                }),
                "localhost",
                "Resource temporarily unavailable (os error 11)",
            ),
        ] {
            let args = [flags, &["idles.mjs"]].concat();
            let command = wrapper.map_or_else(
                || fgro_command(&args),
                |wrapper| wrapped_fgro_command(wrapper, &args),
            );
            assert_eq!(
                ended(granted(command, &project, hosts)),
                (Some(1), String::new(), format!("{NO_HELPER}{why}\n")),
                "{flags:?}"
            );
        }
    }
}

/// A run whose helper is killed has its fetches fail, and goes on to its end.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_goes_on_without_its_helper() {
    let project = project("run_net_helper_killed");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let command = fgro_command(&["run", "waits.mjs", &ok]);
    let mut going = Going::start(granted(command, &project, &site.host));
    assert_eq!(going.hear(), "ok");
    let helper = helper_of(going.run.id());
    signal("-KILL", helper);
    wait_until("the helper wasn't killed", || !runs(helper));
    std::fs::write(project.0.join("ask"), "").unwrap();
    assert_eq!(
        going.hear(),
        "the process that reaches the network for the run ended, so net.fetch connects no more"
    );
    assert_eq!(wait_bounded("the run", &mut going.run).code(), Some(0));
}

/// The helper ends with its run, killed or done.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn the_helper_ends_with_its_run() {
    let project = project("run_net_run_killed");
    for flags in BOXED {
        for sent in ["-KILL", "-INT", "-TERM"] {
            let command = fgro_command(&[flags, &["idles.mjs"]].concat());
            let mut going = Going::start(granted(command, &project, "localhost"));
            assert_eq!(going.hear(), "object");
            let helper = helper_of(going.run.id());
            signal(sent, going.run.id());
            wait_bounded("the run", &mut going.run);
            wait_until("the helper outlived the run", || !runs(helper));
        }
    }
}

/// A run stopped and continued, as `^Z` and `fg` do, every process of its group,
/// fetches on; its helper, in a session of its own, never stops.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_stopped_and_continued_keeps_its_helper() {
    let project = project("run_net_stopped");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let ask = project.0.join("ask");
    for flags in BOXED {
        let mut command = fgro_command(&[flags, &["waits.mjs", &ok]].concat());
        // the run's group is its own, as a shell's job's is
        command.process_group(0);
        let mut going = Going::start(granted(command, &project, &site.host));
        assert_eq!(going.hear(), "ok");
        let (run, helper) = (going.run.id(), helper_of(going.run.id()));
        // a terminal's `^Z` goes to a whole group, each process the run is made of
        let group = run.to_string();
        let members = || processes(|pid, _| stat(pid).is_some_and(|stat| stat[2] == group));
        assert!(!members().contains(&helper), "{flags:?}");
        gro_sys::signal_process_group(run, SIGSTOP).unwrap();
        wait_until("the run wasn't stopped", || {
            let members = members();
            let is_stopped = |pid: &u32| stat(*pid).is_some_and(|stat| stat[0] == "T");
            members.contains(&run) && members.iter().all(is_stopped)
        });
        assert_ne!(stat(helper).unwrap()[0], "T", "{flags:?}");
        std::fs::write(&ask, "").unwrap();
        gro_sys::signal_process_group(run, SIGCONT).unwrap();
        assert_eq!(going.hear(), "ok", "{flags:?}");
        assert_eq!(wait_bounded("the run", &mut going.run).code(), Some(0));
        std::fs::remove_file(&ask).unwrap();
    }
}

/// A run started with any of its standard streams closed has its helper.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_with_closed_stdio_has_its_helper() {
    let project = project("run_net_closed");
    for closed in ["<&-", ">&-", "2>&-", "<&- >&- 2>&-"] {
        let site = Site::start().unwrap();
        let ok = format!("{}/ok", site.origin);
        let mut shell = Command::new("sh");
        shell.args(["-c", &format!("exec \"$0\" \"$@\" {closed}")]);
        let command = wrapped_fgro_command(shell, &["run", "main.mjs", &ok]);
        let (code, _, stderr) = ended(granted(command, &project, &site.host));
        assert_eq!((code, &*stderr), (Some(0), ""), "{closed}");
        // what reached the server, which a closed stdout can't say
        let mut asked = std::net::TcpStream::connect(&site.host).unwrap();
        write!(asked, "GET /seen HTTP/1.1\r\nHost: a\r\n\r\n").unwrap();
        let mut seen = String::new();
        std::io::Read::read_to_string(&mut asked, &mut seen).unwrap();
        assert!(seen.contains("/ok"), "{closed}: {seen}");
    }
}

/// A run that's the first process of its pid namespace, as a container's is, has its
/// helper, and each signal that ends the run ends both.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_that_is_the_first_process_has_its_helper() {
    if host_namespace_probe() != "entered" {
        println!("not run: no namespace to be first in");
        return;
    }
    let project = project("run_net_first");
    let site = Site::start().unwrap();
    let ok = format!("{}/ok", site.origin);
    let command = first_process_command(None, &["run", "waits.mjs", &ok]);
    let mut run = FirstProcess::start(granted(command, &project, &site.host));
    let said = run.stdout.recv_timeout(DEADLINE).unwrap();
    assert_eq!(said, "ok\n");
    let helper = helper_of(run.pid);
    run.signal("TERM");
    assert_eq!(run.code("the run"), Some(128 + 15));
    wait_until("the helper outlived the run", || !runs(helper));
}

/// The helper's argument with no run's message on stdin is a command of Gro's that
/// doesn't exist, whatever stdin is, answered as at once and as any other is.
#[test]
fn the_helper_s_argument_typed_by_hand_is_an_unknown_command() {
    let project = project("run_net_typed");
    let typed = |word: &str, stdin: Stdio| {
        let mut command = fgro_command(&[word]);
        command
            .current_dir(&project.0)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut typed = KillOnDrop(command.spawn().unwrap());
        let stdout = support::drain(typed.stdout.take().unwrap());
        let stderr = support::drain(typed.stderr.take().unwrap());
        let code = wait_bounded(word, &mut typed).code();
        let text = |read: std::thread::JoinHandle<Vec<u8>>| {
            String::from_utf8(read.join().unwrap()).unwrap()
        };
        (code, text(stdout), text(stderr))
    };
    let other = typed("net-helpex", Stdio::null());
    let expected = (
        other.0,
        other.1.replace("net-helpex", HELPER_ARG),
        other.2.replace("net-helpex", HELPER_ARG),
    );
    assert_ne!(expected.0, Some(0));
    assert_eq!(typed(HELPER_ARG, Stdio::null()), expected);
    // held open and silent, as a program that starts it by a socket would
    let (held, stream) = UnixStream::pair().unwrap();
    let same = stream.try_clone().unwrap();
    assert_eq!(typed(HELPER_ARG, OwnedFd::from(stream).into()), expected);
    // no stream is a pair a run made, whatever is written there
    (&held).write_all(&first_message(&["localhost"])).unwrap();
    assert_eq!(typed(HELPER_ARG, OwnedFd::from(same).into()), expected);
    let (_held, silent) = control_pair().unwrap();
    assert_eq!(typed(HELPER_ARG, silent.into()), expected);
    let (held, spoken) = control_pair().unwrap();
    send(held.as_fd(), b"gro net-helper").unwrap();
    assert_eq!(typed(HELPER_ARG, spoken.into()), expected);
    // nor is any other command a helper, whatever a run's message on its stdin says
    let (held, asked) = control_pair().unwrap();
    send(held.as_fd(), &first_message(&["localhost"])).unwrap();
    assert_eq!(typed("net-helpex", asked.into()), other);
}
