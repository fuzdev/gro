//! `process_list::enter` from inside a child process: each case runs this
//! binary again, the child, which enters a list and reports what the run sees
//! there, or ends as the case says, while the parent reads how the process it
//! started ended, signals it, or holds what its processes hold. A list takes
//! a process of one thread, which libtest's harness isn't, and the caller of
//! `enter` never goes on, so none is ever entered in this one.
//!
//! They need unprivileged user and pid namespaces and a `/proc` with nothing
//! mounted over it, and fail, naming why, where one is refused. The refused
//! cases start the child under a seccomp filter `python3` installs, or with
//! `unshare`, from `util-linux`, where the machine is made to refuse.

#![expect(clippy::unwrap_used, reason = "a test's setup and its failures panic")]
#![expect(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use gro_sys::namespace::{self, NamespaceError};
use gro_sys::process_list;
use support::{KillOnDrop, chain, or_chain};

fn main() {
    support::dispatch(parent, child);
}

fn parent() {
    sees_its_own();
    leaves_the_callers_proc();
    ends_as_the_run_does();
    leaves_nothing();
    is_counted_to_its_caller();
    is_killed_whole();
    passes_signals_on();
    is_told_of_a_key_typed_as_it_starts();
    goes_on_with_the_caller();
    is_told_of_a_hang_up();
    does_one_thing_when_asked();
    outlasts_a_signal();
    holds_nothing_of_the_callers();
    is_refused_with_nothing_changed();
}

/// The child of `case`, its stdin and stdout piped.
fn start(case: &str) -> KillOnDrop {
    KillOnDrop::spawn(piped(&mut this("child", case)))
}

fn this(role: &str, case: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([role, case]);
    command
}

fn piped(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::piped()).stdout(Stdio::piped())
}

/// Reads one line of `child`'s stdout, whose reader is kept for what follows.
fn hears(case: &str, child: &mut Child) -> (String, BufReader<std::process::ChildStdout>) {
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let _ = send.send((line, reader));
    });
    let Ok((line, reader)) = receive.recv_timeout(support::DEADLINE) else {
        panic!("{case}: nothing said");
    };
    (line.trim_end().to_owned(), reader)
}

/// Whether what `reader` reads from ends within `within`, as it does once nothing
/// holds it to write.
fn ends(mut reader: impl std::io::Read + Send + 'static, within: Duration) -> bool {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(reader.read_to_end(&mut Vec::new()));
    });
    receive.recv_timeout(within).is_ok()
}

fn signal(signal: &str, pid: u32) {
    let sent = Command::new("kill")
        .args([signal, &pid.to_string()])
        .status();
    assert!(sent.unwrap().success());
}

fn ok(case: &str) {
    println!("test {case} ... ok");
}

/// The run is in a list with process 1, its parent, and no other, on a `/proc`
/// that shows them, with a loopback alone, down, and a pid no other run is likely
/// to share.
fn sees_its_own() {
    const CASE: &str = "a_run_sees_its_own_processes_alone";
    let mut pids = BTreeSet::new();
    for _ in 0..4 {
        let output = support::run_bounded(CASE, this("child", "sees"));
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let (pid, seen) = stdout.split_once('\n').unwrap_or_default();
        assert_eq!(
            seen,
            "listed: 1, itself\nparent: 1\nthe caller: no process\nits interfaces: lo\n\
             process 1's interfaces: lo\n\
             held back: no signal\n",
            "{stderr}"
        );
        assert_eq!(output.status.code(), Some(7), "{stderr}");
        pids.insert(pid.to_owned());
    }
    assert!(pids.len() > 1 && !pids.contains("2"), "{pids:?}");
    ok(CASE);
}

/// A run started in a directory of the caller's `/proc` reads its own by a path
/// relative to it, though the directory it was started in isn't there.
fn leaves_the_callers_proc() {
    const CASE: &str = "a_run_started_in_proc_is_in_its_own";
    for case in ["starts in /proc", "starts in /proc/self"] {
        support::run_case(CASE, this("child", case), "itself: true\n");
    }
}

/// The caller's process ends by the code or the signal the run ended by, an exit
/// with a signal's code told apart from the signal, with `SIGCHLD` ignored as the
/// caller starts too.
fn ends_as_the_run_does() {
    const CASE: &str = "the_caller_ends_as_the_run_ended";
    for (case, code, by) in [
        ("exits 0", Some(0), None),
        ("exits 130", Some(130), None),
        ("ends by INT", None, Some(libc::SIGINT)),
        ("ends by KILL", None, Some(libc::SIGKILL)),
        ("ends by ABRT", None, Some(libc::SIGABRT)),
    ] {
        let mut ignoring = Command::new("env");
        ignoring
            .arg("--ignore-signal=CHLD")
            .arg(std::env::current_exe().unwrap())
            .args(["child", case]);
        for command in [this("child", case), ignoring] {
            let output = support::run_bounded(CASE, command);
            let ended = (output.status.code(), output.status.signal());
            assert_eq!(ended, (code, by), "{case}: {output:?}");
        }
    }
    ok(CASE);
}

/// A process the run left in the background has ended once the caller's has.
fn leaves_nothing() {
    const CASE: &str = "nothing_is_left_once_the_caller_ends";
    let mut child = start("leaves");
    let (_, reader) = hears(CASE, &mut child);
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.code(), Some(0), "{CASE}");
    // held by the process left, which would have it for an hour
    assert!(ends(reader, Duration::from_secs(1)), "{CASE}");
    ok(CASE);
}

/// What the run took is counted to the process that waits for the caller's, its
/// processor time and its peak memory, and none of the list's processes is left to
/// one that adopts them, as a container's first process does.
fn is_counted_to_its_caller() {
    const CASE: &str = "what_a_run_took_is_counted_to_its_caller";
    adopts_orphans(true);
    let child = start("works");
    let (code, usage) = waited(CASE, child.id());
    assert_eq!(code, Some(0), "{CASE}");
    let spent = user_time(&usage);
    assert!(spent >= WORK, "{CASE}: {spent:?}");
    let peak = usize::try_from(usage.ru_maxrss).unwrap() * 1024;
    assert!(peak >= WORKING_SET, "{CASE}: {peak} bytes");
    // an orphan is this process's before the caller's end is told
    assert_eq!(child_left(), None, "{CASE}");
    adopts_orphans(false);
    ok(CASE);
}

/// How much processor time `works` takes.
const WORK: Duration = Duration::from_millis(300);

/// How much memory `works` holds, far more than a process that waits does.
const WORKING_SET: usize = 128 << 20;

/// Whether what a descendant of this process leaves running, or unreaped, is this
/// process's child from then on.
#[expect(unsafe_code, reason = "std has no `prctl`")]
fn adopts_orphans(adopts: bool) {
    let zero: libc::c_ulong = 0;
    let adopts = libc::c_ulong::from(adopts);
    // SAFETY: takes integers and touches no memory of the process's
    let set = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, adopts, zero, zero, zero) };
    assert_eq!(set, 0, "{}", std::io::Error::last_os_error());
}

/// Reaps the child `pid`, for its exit code and what it and all it reaped took.
#[expect(unsafe_code, reason = "std's wait drops what a child took")]
fn waited(case: &str, pid: u32) -> (Option<i32>, libc::rusage) {
    let by = Instant::now() + support::DEADLINE;
    let mut status = 0;
    // SAFETY: an all-zero `rusage` is a valid value of the struct of integers
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let pid = libc::pid_t::try_from(pid).unwrap();
    loop {
        // SAFETY: writes only the live locals
        let got = unsafe { libc::wait4(pid, &raw mut status, libc::WNOHANG, &raw mut usage) };
        if got == pid {
            break;
        }
        assert_eq!(got, 0, "{case}: {}", std::io::Error::last_os_error());
        assert!(Instant::now() < by, "{case}: the child goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
    let code = std::process::ExitStatus::from_raw(status).code();
    (code, usage)
}

/// The processor time `usage` says was taken by the code of what it counts.
fn user_time(usage: &libc::rusage) -> Duration {
    Duration::from_secs(usage.ru_utime.tv_sec.unsigned_abs())
        + Duration::from_micros(usage.ru_utime.tv_usec.unsigned_abs())
}

/// A child of this process's: its pid where it has ended and wasn't reaped, 0 where
/// it runs, `None` where there's none.
#[expect(unsafe_code, reason = "std waits only for a child it owns")]
fn child_left() -> Option<libc::pid_t> {
    // SAFETY: asks for no status, so it writes nothing
    let got = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
    (got >= 0).then_some(got)
}

/// A `SIGKILL` of the caller's process ends the run and what it started.
fn is_killed_whole() {
    const CASE: &str = "a_kill_of_the_caller_ends_the_run_and_its_programs";
    let mut child = start("waits");
    let (_, reader) = hears(CASE, &mut child);
    child.kill().unwrap();
    assert!(ends(reader, Duration::from_secs(10)), "{CASE}");
    ok(CASE);
}

/// A signal a process sends the caller reaches the run, which ends by it, and one
/// the terminal sends the group they're in doesn't come twice: a run that left the
/// group isn't told of one.
fn passes_signals_on() {
    const CASE: &str = "a_process_s_signal_is_passed_on_and_a_terminal_s_isn_t";
    for (name, number) in [
        ("-TERM", libc::SIGTERM),
        ("-INT", libc::SIGINT),
        ("-HUP", libc::SIGHUP),
    ] {
        let mut child = start("waits");
        hears(CASE, &mut child);
        let first = only_child(child.id());
        signal(name, child.id());
        let status = support::wait_bounded(CASE, &mut child);
        // the program left running, which the signal wasn't passed on to, keeps the
        // list there, so process 1 is ended here, and it with that
        signal("-KILL", first);
        assert_eq!(status.signal(), Some(number), "{CASE}: {status}");
    }
    let (mut master, mut child) = on_a_terminal("waits apart");
    let (_, reader) = hears(CASE, &mut child);
    // `^C`
    master.write_all(b"\x03").unwrap();
    // it's read before the answer, or the run would be gone
    std::thread::sleep(Duration::from_millis(300));
    drop(child.stdin.take());
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.code(), Some(0), "{CASE}: {status}");
    drop(reader);
    ok(CASE);
}

/// A terminal's `^C` that comes before the run is made reaches the caller's process
/// alone, and the run is told of it all the same.
fn is_told_of_a_key_typed_as_it_starts() {
    const CASE: &str = "a_terminal_s_signal_before_the_run_is_passed_on";
    let (mut master, mut child) = on_a_terminal("starts late");
    let (said, reader) = hears(CASE, &mut child);
    assert_eq!(said, "holding");
    // `^C`, which the child waits to have before it enters a list
    master.write_all(b"\x03").unwrap();
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.signal(), Some(libc::SIGINT), "{CASE}: {status}");
    drop((master, reader));
    ok(CASE);
}

/// A run stopped with the caller's process, as a terminal stops both, goes on once
/// that one alone is told to, so a signal it was sent meanwhile ends it.
fn goes_on_with_the_caller() {
    const CASE: &str = "a_run_stopped_goes_on_with_the_caller";
    let mut child = start("waits");
    let (_, reader) = hears(CASE, &mut child);
    let first = only_child(child.id());
    // the run is process 1's first child, and what it left running is its own
    let run = only_child(first);
    for pid in [run, child.id()] {
        signal("-STOP", pid);
    }
    signal("-TERM", child.id());
    signal("-CONT", child.id());
    let status = support::wait_bounded(CASE, &mut child);
    signal("-KILL", first);
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{CASE}: {status}");
    drop(reader);
    ok(CASE);
}

/// A hang-up of the terminal reaches a run that left the group in its foreground
/// where the caller leads the session, which the kernel tells of it alone.
fn is_told_of_a_hang_up() {
    const CASE: &str = "a_session_leader_s_hang_up_is_passed_on";
    let (master, mut child) = on_a_terminal("waits apart");
    hears(CASE, &mut child);
    drop(master);
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.signal(), Some(libc::SIGHUP), "{CASE}: {status}");
    ok(CASE);
}

/// Whatever the run sends the process that waits for it, that one leaves the
/// terminal's foreground to a group with a process in it, and ends as the run does.
fn does_one_thing_when_asked() {
    const CASE: &str = "the_run_s_messages_take_no_foreground_from_a_live_group";
    let (master, mut child) = on_a_terminal("asks");
    let (said, reader) = hears(CASE, &mut child);
    assert_eq!(said, "answered 3 of 5, the foreground its own: true");
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.code(), Some(7), "{CASE}: {status}");
    drop((master, reader));
    ok(CASE);
}

/// The child of `case` leading a session of its own on a new terminal, its stdin and
/// stdout piped, and that terminal's master.
fn on_a_terminal(case: &str) -> (std::fs::File, KillOnDrop) {
    let (master, terminal) = support::open_pty();
    // the first terminal a session's leader opens is its own
    let name = std::fs::read_link(format!(
        "/proc/self/fd/{}",
        std::os::fd::AsRawFd::as_raw_fd(&terminal)
    ))
    .unwrap();
    let mut command = Command::new("setsid");
    command
        .args(["sh", "-c", "exec \"$@\" 2<>\"$0\""])
        .arg(name)
        .arg(std::env::current_exe().unwrap())
        .args(["child", case]);
    let child = KillOnDrop::spawn(piped(&mut command));
    (master.into(), child)
}

/// A program a signal was passed on to handles it after the run has ended by it, for
/// as long as it takes, while the caller's process ends at once. Process 1 stays
/// with it and ends once it has, and a signal to it from outside the list ends
/// neither.
fn outlasts_a_signal() {
    const CASE: &str = "a_signal_passed_on_is_handled_after_the_run";
    let mut child = start("handles");
    let (_, mut reader) = hears(CASE, &mut child);
    let first = only_child(child.id());
    let sent = Instant::now();
    signal("-TERM", child.id());
    let status = support::wait_bounded(CASE, &mut child);
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{status}");
    assert!(
        sent.elapsed() < Duration::from_secs(1),
        "{:?}",
        sent.elapsed()
    );
    for name in ["-TERM", "-INT", "-HUP"] {
        signal(name, first);
    }
    let mut said = String::new();
    reader.read_to_string(&mut said).unwrap();
    assert_eq!(said, "handled\n");
    // the program takes two seconds to handle it
    assert!(
        sent.elapsed() >= Duration::from_secs(2),
        "{:?}",
        sent.elapsed()
    );
    let by = Instant::now() + support::DEADLINE;
    while is_running(first) {
        assert!(Instant::now() < by, "process 1 goes on");
        std::thread::sleep(Duration::from_millis(10));
    }
    ok(CASE);
}

/// Neither process that waits holds what the caller held: a stream the run closed
/// ends for its reader while they live, one the caller inherited with it. Each has
/// no capability and is closed to a reader of its user.
fn holds_nothing_of_the_callers() {
    const CASE: &str = "what_waits_for_the_run_holds_nothing_else";
    let (reader, writer) = std::io::pipe().unwrap();
    let mut command = Command::new("sh");
    command
        .args(["-c", "exec \"$@\" 5>&2 2>/dev/null", "sh"])
        .arg(std::env::current_exe().unwrap())
        .args(["child", "closes"])
        .stderr(Stdio::from(OwnedFd::from(writer)));
    let mut child = KillOnDrop::spawn(piped(&mut command));
    drop(command);
    let (_, stdout) = hears(CASE, &mut child);
    let outer = child.id();
    let first = only_child(outer);
    for pid in [outer, first] {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        for field in ["CapPrm:", "CapEff:"] {
            let held = status.lines().find_map(|line| line.strip_prefix(field));
            assert_eq!(held.unwrap().trim(), "0000000000000000", "{field}");
        }
        assert!(std::fs::read(format!("/proc/{pid}/environ")).is_err());
        let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
        let core = limits.lines().find(|line| line.starts_with("Max core"));
        // the soft limit and the hard one
        let core: Vec<&str> = core.unwrap().split_whitespace().skip(4).take(2).collect();
        assert_eq!(core, ["0", "0"], "{limits}");
    }
    assert!(ends(stdout, Duration::from_secs(10)), "{CASE}: stdout");
    assert!(
        ends(reader, Duration::from_secs(10)),
        "{CASE}: descriptor 5"
    );
    assert!(matches!(child.try_wait(), Ok(None)), "{CASE}: ended");
    drop(child.stdin.take());
    assert!(support::wait_bounded(CASE, &mut child).success());
    ok(CASE);
}

/// Whether `pid` is a process that hasn't ended.
fn is_running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| !stat.rsplit_once(") ").unwrap().1.starts_with('Z'))
}

/// The one process `pid` started that hasn't been reaped.
fn only_child(pid: u32) -> u32 {
    let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap();
    children.trim().parse().unwrap()
}

/// Where the machine refuses the list, the process is as it was: in its user
/// namespace, holding no signal back, with no process of its own left, and able to
/// enter the namespaces that are left to it. So it is where a limit on processes
/// leaves none to make, the first or the run's, which is said as that, never as a
/// refusal of the namespaces.
fn is_refused_with_nothing_changed() {
    const CASE: &str = "a_list_refused_changes_nothing";
    let exe = std::env::current_exe().unwrap();
    let in_a_namespace = |set_up: &str| {
        let mut command = Command::new("unshare");
        command
            .args([
                "-Urm",
                "sh",
                "-c",
                &format!("{set_up} && exec \"$@\""),
                "sh",
            ])
            .arg(&exe);
        command
    };
    for (mut command, refused) in [
        (
            refusing_clone(&exe, libc::CLONE_NEWPID, libc::EPERM),
            "refused: a seccomp filter on the process refuses new namespaces or the mount calls",
        ),
        (
            in_a_namespace("mount --bind /dev/null /proc/kcore"),
            "refused: a new /proc is refused, as in a container that masks its own",
        ),
        (
            in_a_namespace("echo 0 > /proc/sys/user/max_pid_namespaces"),
            "refused: no namespace is left to make (user.max_user_namespaces, \
             user.max_net_namespaces, user.max_mnt_namespaces, or \
             user.max_pid_namespaces, or nested 32 deep)",
        ),
        (
            refusing_clone(&exe, libc::CLONE_NEWPID, libc::EAGAIN),
            NO_PROCESS,
        ),
        // the flag the C library's `fork` asks for its child's id by
        (
            refusing_clone(&exe, libc::CLONE_CHILD_SETTID, libc::EAGAIN),
            NO_PROCESS,
        ),
    ] {
        command.args(["child", "refused"]);
        let expected = format!(
            "{refused}\nuser namespace: the same\nheld back: no signal\n\
             children: none\nthe rest: entered\n"
        );
        support::run_case(CASE, command, &expected);
    }
}

/// What a limit on processes is said as.
const NO_PROCESS: &str = "failed: failed to make a process for the run's process list: \
                          Resource temporarily unavailable (os error 11)";

/// `exe` under a seccomp filter that answers a `clone` with `flag` among its flags
/// with `errno` and allows every other call.
fn refusing_clone(exe: &Path, flag: libc::c_int, errno: libc::c_int) -> Command {
    const SCRIPT: &str = r#"
import ctypes, os, struct, sys
clone, flag, errno = map(int, sys.argv[1:4])
code = struct.pack("HBBI", 0x20, 0, 0, 0)
code += struct.pack("HBBI", 0x15, 0, 2, clone)
code += struct.pack("HBBI", 0x20, 0, 0, 16)
code += struct.pack("HBBI", 0x45, 1, 0, flag)
code += struct.pack("HBBI", 0x06, 0, 0, 0x7fff0000)
code += struct.pack("HBBI", 0x06, 0, 0, 0x00050000 | errno)
buffer = ctypes.create_string_buffer(code)
class Program(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
program = Program(6, ctypes.cast(buffer, ctypes.c_void_p))
libc = ctypes.CDLL(None, use_errno=True)
ulong = ctypes.c_ulong
assert libc.prctl(38, ulong(1), ulong(0), ulong(0), ulong(0)) == 0
assert libc.prctl(22, ulong(2), ctypes.byref(program), ulong(0), ulong(0)) == 0
os.execv(sys.argv[4], sys.argv[4:])
"#;
    let mut command = Command::new("python3");
    command
        .args(["-I", "-c", SCRIPT])
        .args([
            libc::SYS_clone.to_string(),
            flag.to_string(),
            errno.to_string(),
        ])
        .arg(exe);
    command
}

/// Whether the process holds back no signal, by its status.
fn held_back() -> &'static str {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let blocked = status.lines().find_map(|line| line.strip_prefix("SigBlk:"));
    if blocked.unwrap().trim() == "0000000000000000" {
        "no signal"
    } else {
        "a signal"
    }
}

/// Runs `case`, in the run where it enters a list.
fn child(case: &str) {
    if case == "refused" {
        return child_refused();
    }
    let caller = std::process::id();
    if let Some(dir) = case.strip_prefix("starts in ") {
        std::env::set_current_dir(dir).unwrap();
    }
    if case == "starts late" {
        await_held_interrupt();
    }
    let entered = or_chain(process_list::enter());
    let say = |line: &str| {
        println!("{line}");
        std::io::stdout().flush().unwrap();
    };
    let wait = || {
        let _ = std::io::stdin().read(&mut [0]);
    };
    match case {
        "sees" => {
            let own = std::process::id();
            println!("{own}");
            let mut listed: Vec<u32> = std::fs::read_dir("/proc")
                .unwrap()
                .filter_map(|entry| entry.unwrap().file_name().to_str()?.parse().ok())
                .collect();
            listed.sort_unstable();
            let listed: Vec<String> = listed
                .into_iter()
                .map(|pid| {
                    if pid == own {
                        "itself".to_owned()
                    } else {
                        pid.to_string()
                    }
                })
                .collect();
            println!("listed: {}", listed.join(", "));
            println!("parent: {}", std::os::unix::process::parent_id());
            // the caller's id is as likely another's here as any
            let is_there = caller != own && Path::new(&format!("/proc/{caller}")).exists();
            println!(
                "the caller: {}",
                if is_there { "there" } else { "no process" }
            );
            // process 1's network is as readable here as the run's
            for (whose, pid) in [("its", own), ("process 1's", 1)] {
                let net = std::fs::read_to_string(format!("/proc/{pid}/net/dev")).unwrap();
                let interfaces: Vec<&str> = net
                    .lines()
                    .skip(2)
                    .map(|line| line.split(':').next().unwrap().trim())
                    .collect();
                println!("{whose} interfaces: {}", interfaces.join(" "));
            }
            println!("held back: {}", held_back());
            std::process::exit(7);
        }
        "starts in /proc" | "starts in /proc/self" => {
            let own = std::fs::read_link("self");
            // one listed, not the caller's, which has more
            let listed = std::fs::read_dir(".").unwrap().filter(|entry| {
                let name = entry.as_ref().unwrap().file_name();
                name.to_str()
                    .is_some_and(|name| name.parse::<u32>().is_ok())
            });
            let is_own =
                own.is_ok_and(|own| own.as_os_str() == std::process::id().to_string().as_str());
            println!("itself: {}", is_own && listed.count() == 2);
        }
        "starts late" => {
            // it held the signal back before it entered, and so does the run
            release_interrupt();
            std::thread::sleep(support::DEADLINE);
        }
        "works" => {
            // written, so it's held, and read after, so it's written
            let held = vec![1_u8; WORKING_SET];
            while processor_time() < WORK {
                let read = held.iter().step_by(4096).map(|byte| u64::from(*byte));
                std::hint::black_box(read.sum::<u64>());
            }
        }
        "exits 0" => {}
        "exits 130" => std::process::exit(130),
        "ends by INT" | "ends by KILL" | "ends by ABRT" => {
            let name = case.rsplit(' ').next().unwrap();
            signal(&format!("-{name}"), std::process::id());
            std::thread::sleep(support::DEADLINE);
        }
        "leaves" => {
            left_running();
            say("ready");
        }
        "waits" => {
            left_running();
            say("ready");
            wait();
        }
        "waits apart" => {
            leave_group();
            say("ready");
            wait();
        }
        "asks" => {
            let terminal = entered.terminal.unwrap();
            leave_group();
            take_foreground();
            let end = terminal.as_fd();
            // one byte asks, whatever it is, and a longer message is none of the run's
            let mut answered = 0;
            for message in [&[0][..], &[1], &[255], &[0; 2], &[7; 4096]] {
                gro_sys::helper::send(end, message).unwrap();
                std::thread::sleep(Duration::from_millis(100));
                let answer = gro_sys::helper::receive_message(end, &mut [0]);
                answered += u32::from(answer.is_ok_and(|length| length == 1));
            }
            terminal.take_back();
            say(&format!(
                "answered {answered} of 5, the foreground its own: {}",
                has_foreground()
            ));
            std::process::exit(7);
        }
        "handles" => {
            gro_sys::signal::guard_children_on_signal().unwrap();
            let script = "trap 'sleep 2; echo handled; exit' TERM; echo ready; \
                          while :; do sleep 0.1; done";
            let reserved = gro_sys::signal::SignalForward::reserve().unwrap();
            let mut program = Command::new("sh").args(["-c", script]).spawn().unwrap();
            let _forward = reserved.arm(program.id()).unwrap();
            program.wait().unwrap();
        }
        "closes" => {
            say("ready");
            // each held by the run alone from here, then by nothing
            close(libc::STDOUT_FILENO);
            close(5);
            wait();
        }
        _ => unreachable!("no case {case}"),
    }
}

/// Has the run lead a process group of its own, which a terminal's signal to its
/// caller's then doesn't reach.
#[expect(unsafe_code, reason = "std moves only a child to a group")]
fn leave_group() {
    // SAFETY: takes two integers and touches no memory of the process's
    assert_eq!(unsafe { libc::setpgid(0, 0) }, 0);
}

/// Puts this process's group in the foreground of stderr's terminal, from the
/// background, which stops a process that doesn't ignore the signal it's sent.
#[expect(unsafe_code, reason = "std has no terminal calls")]
fn take_foreground() {
    // SAFETY: sets a disposition that runs no code, then takes two integers, and
    // touches no memory of the process's
    let taken = unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        libc::tcsetpgrp(libc::STDERR_FILENO, libc::getpgrp())
    };
    assert_eq!(taken, 0, "{}", std::io::Error::last_os_error());
}

/// Holds `SIGINT` back, says so, and waits until one has come.
#[expect(unsafe_code, reason = "std has no signal masks")]
fn await_held_interrupt() {
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of integers it is,
    // and each call reads or writes only a live local
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut set);
        libc::sigaddset(&raw mut set, libc::SIGINT);
        libc::sigprocmask(libc::SIG_BLOCK, &raw const set, std::ptr::null_mut());
        println!("holding");
        std::io::stdout().flush().unwrap();
        let mut pending: libc::sigset_t = std::mem::zeroed();
        while libc::sigismember(&raw const pending, libc::SIGINT) != 1 {
            std::thread::sleep(Duration::from_millis(5));
            libc::sigpending(&raw mut pending);
        }
    }
}

/// Has a `SIGINT` held back delivered.
#[expect(unsafe_code, reason = "std has no signal masks")]
fn release_interrupt() {
    // SAFETY: as in `await_held_interrupt`
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut set);
        libc::sigaddset(&raw mut set, libc::SIGINT);
        libc::sigprocmask(libc::SIG_UNBLOCK, &raw const set, std::ptr::null_mut());
    }
}

/// The processor time this process has taken in its own code.
#[expect(unsafe_code, reason = "std has no processor times")]
fn processor_time() -> Duration {
    // SAFETY: an all-zero `rusage` is a valid value of the struct of integers
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: writes only the live local
    let got = unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) };
    assert_eq!(got, 0, "{}", std::io::Error::last_os_error());
    user_time(&usage)
}

/// Whether this process's group has the foreground of stderr's terminal.
#[expect(unsafe_code, reason = "std has no terminal calls")]
fn has_foreground() -> bool {
    // SAFETY: each takes at most an integer and touches no memory of the process's
    unsafe { libc::tcgetpgrp(libc::STDERR_FILENO) == libc::getpgrp() }
}

#[expect(unsafe_code, reason = "std closes no stream of its own")]
fn close(fd: libc::c_int) {
    // SAFETY: nothing in this process writes to it again
    assert_eq!(unsafe { libc::close(fd) }, 0);
}

/// Starts `sleep`, which holds this process's stdout for longer than a case takes.
fn left_running() {
    let program = Command::new("sleep")
        .arg("3600")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    drop(program);
}

fn child_refused() {
    let user = || std::fs::read_link("/proc/self/ns/user").unwrap();
    let before = user();
    match process_list::enter() {
        Err(NamespaceError::Refused(refused)) => println!("refused: {refused}"),
        Err(failed) => println!("failed: {}", chain(&failed)),
        Ok(_) => panic!("entered"),
    }
    let is_same = before == user();
    println!(
        "user namespace: {}",
        if is_same { "the same" } else { "another" }
    );
    println!("held back: {}", held_back());
    let own = std::process::id();
    let children = std::fs::read_to_string(format!("/proc/self/task/{own}/children")).unwrap();
    println!(
        "children: {}",
        if children.is_empty() {
            "none"
        } else {
            &children
        }
    );
    let _entered = or_chain(namespace::enter_user_net_mount_namespace());
    println!("the rest: entered");
}
