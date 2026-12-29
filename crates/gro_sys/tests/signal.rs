//! `guard_children_on_signal` from inside a child process: the child
//! installs the handler, spawns two groups, guards one and releases the
//! other's guard, spawns a third child in its own group and names it, and
//! reports their ids; the parent sends it a `SIGINT`, a `SIGTERM`, or a
//! `SIGHUP`, as a supervisor would, and checks the child died by that
//! signal, the guarded group with it, the released group lived, and the
//! named child was ended by the signal passed on. A handled signal never
//! reaches this process, nor libtest's harness, which it would end.
//! The passing cases run the child on a terminal of their own (a pty), in
//! the foreground group of a session whose leader, a shell, outlives an
//! interrupt and ends on a hangup, as a terminal's shell does, and name two
//! children that write each signal they get to a file: one sharing the
//! child's group, the terminal's foreground group, and one in a group of
//! its own. A process's `SIGINT` (`kill`) or `SIGHUP` (`sigqueue`) is
//! passed on to both, once each; the terminal's interrupt (Ctrl-C written
//! to the pty) or hangup (the pty closed, ending the leader, on which the
//! kernel hangs up the foreground group) reaches the one sharing the group
//! from the terminal, once, and isn't passed on to the other. The handed-off
//! cases block the signals on the main thread until a thread of the child
//! has handled the signal and handed it on, so the main thread's handler
//! reads what sent it from the hand-off's record.
//! A third case signals the child while a thread of its holds a guard
//! reserved and not armed: the handler waits for the arming, during which
//! no guard is reserved, `Unreserved::Ending` refusing it, and the group the
//! thread then spawns and arms is killed with the rest. With the `testing`
//! feature, a fourth has that thread signal itself (`signal_thread`), so the
//! handler runs on it, mid-launch, and hands the signal on to the main
//! thread, which waits for the arming as before.
//! A fifth interrupts the child while a thread of its holds a guard
//! reserved, and the thread, once the handler is waiting, sends the child a
//! `SIGTERM`, left pending behind the `SIGINT`, before it frees the guard:
//! the child dies by the `SIGINT`, and its named child gets the `SIGTERM`.
//! With the `testing` feature, a sixth does the same with the child's
//! `SIGTERM` ignored, the thread sending it to the main thread alone
//! (`signal_thread`), and its named child doesn't get it. The named child
//! ignores the `SIGINT` passed on, so only a `SIGTERM` ends it.
//! The note cases give the handler a note (`note_on_signal`): ended by
//! `SIGINT`, `SIGTERM`, or `SIGHUP` while it guards a group, the child
//! writes the note to stderr once and dies by the signal; with no note set,
//! or guarding no child, it writes nothing; and a `SIGHUP` it inherits
//! ignored stays ignored, writing nothing, until a `SIGINT` ends it, writing
//! the note once.
//! Another runs the child as the first process of a pid namespace, as
//! a container's is, which the kernel lets no signal's default action end:
//! the handler exits it. It needs unprivileged user namespaces, as
//! `tests/namespace.rs` does, and fails without them.
//! The last checks that a case that fails leaves none of its child's processes.
//! The handler leaves a signal the process inherits ignored as it is, so the
//! child starts under `env`, `SIGINT` at its default and `SIGTERM` at the
//! case's, however the test was launched.

#![expect(clippy::unwrap_used, reason = "a test's setup and its failures panic")]

mod support;

use std::io::Write as _;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The cases, each by the signal the parent sends, which the bounded waits
/// fail under.
const CASES: [(&str, &str, libc::c_int); 3] = [
    (
        "a_guarded_group_dies_with_its_interrupted_parent",
        "INT",
        libc::SIGINT,
    ),
    (
        "a_named_child_gets_its_parent_s_sigterm",
        "TERM",
        libc::SIGTERM,
    ),
    (
        "a_named_child_gets_its_parent_s_hangup",
        "HUP",
        libc::SIGHUP,
    ),
];

/// How long a killed group's process may take to be gone.
const DEADLINE: Duration = Duration::from_secs(10);

/// The case of a launch in flight as the signal arrives.
const IN_FLIGHT: &str = "a_launch_in_flight_is_waited_for_and_no_other_is_made";

/// The case of the signal handled on the thread of the launch in flight.
#[cfg(feature = "testing")]
const HANDED_OFF: &str = "a_signal_on_the_launching_thread_is_handed_to_the_main_thread";

/// The note the note cases set, written whole or not at all.
const NOTE: &str = "note: interrupted while a child ran\n";

/// The note cases: each one's name, the child's argument, its signals'
/// dispositions, the signals the parent sends in order, by name, and
/// whether the child writes the note.
const NOTED: [(&str, &str, &str, &[&str], bool); 6] = [
    (
        "an_interrupt_writes_the_note_once",
        "noted",
        "--default-signal=INT,TERM,HUP",
        &["INT"],
        true,
    ),
    (
        "a_sigterm_writes_the_note_once",
        "noted",
        "--default-signal=INT,TERM,HUP",
        &["TERM"],
        true,
    ),
    (
        "a_hangup_writes_the_note_once",
        "noted",
        "--default-signal=INT,TERM,HUP",
        &["HUP"],
        true,
    ),
    (
        "no_note_set_writes_nothing",
        "unnoted",
        "--default-signal=INT,TERM,HUP",
        &["INT"],
        false,
    ),
    (
        "no_child_held_writes_nothing",
        "childless",
        "--default-signal=INT,TERM,HUP",
        &["INT"],
        false,
    ),
    (
        "an_ignored_hangup_writes_nothing_until_an_interrupt_ends_it",
        "noted",
        "--ignore-signal=HUP",
        &["HUP", "INT"],
        true,
    ),
];

/// The case of a `SIGTERM` pending behind the `SIGINT` being handled.
const PENDING: &str = "a_sigterm_pending_behind_an_interrupt_is_passed_on";

/// The case of a `SIGTERM` the child ignores, pending behind the `SIGINT`.
#[cfg(feature = "testing")]
const IGNORED: &str = "an_ignored_sigterm_pending_behind_an_interrupt_is_not_passed_on";

/// The case of a process no signal's default action ends.
const FIRST: &str = "the_first_process_of_a_pid_namespace_is_exited";

/// The case of a child a failed case would leave.
const LEFT: &str = "a_child_a_failed_case_leaves_is_killed";

fn main() {
    support::dispatch(
        || {
            parent();
            parent_in_flight(IN_FLIGHT, "in_flight");
            #[cfg(feature = "testing")]
            parent_in_flight(HANDED_OFF, "handed_off");
            parent_pending(PENDING, "pending", "--default-signal=TERM", true);
            #[cfg(feature = "testing")]
            parent_pending(IGNORED, "ignored", "--ignore-signal=TERM", false);
            parent_noted();
            parent_noted_named();
            parent_noted_full();
            parent_passing();
            parent_first();
            parent_left();
        },
        |case| match case {
            "noted" => child_noted(true, true),
            "unnoted" => child_noted(false, true),
            "childless" => child_noted(true, false),
            "named" => child_noted_named(),
            "passing" => child_passing(false),
            "passing_handed_off" => child_passing(true),
            "in_flight" => child_in_flight(false),
            "first" => child_first(),
            "stuck" => child_stuck(),
            // by the `kill` utility, whose handler, on the sending thread,
            // the main one blocking it, hands it on to the main thread
            "pending" => child_pending(|| signal("-TERM", &std::process::id().to_string())),
            // to the main thread alone, which blocks it while the handler
            // runs, so the kernel holds it pending rather than another
            // thread taking it and discarding it
            #[cfg(feature = "testing")]
            "ignored" => child_pending(|| {
                let pid = libc::pid_t::try_from(std::process::id()).unwrap();
                gro_sys::signal::signal_thread(pid, pid, libc::SIGTERM).unwrap();
            }),
            #[cfg(feature = "testing")]
            "handed_off" => child_in_flight(true),
            _ => child(),
        },
    );
}

/// Runs the child of `case`, `arg` for it, which reports once a thread of
/// its holds a guard reserved, then sends it a `SIGTERM`, unless the
/// thread signals itself, and checks what the thread saw while the
/// handler waited, and that the group it armed then died with the child.
fn parent_in_flight(case: &str, arg: &str) {
    use std::io::Read as _;

    let exe = std::env::current_exe().unwrap();
    let mut child = support::KillOnDrop::spawn(
        Command::new("env")
            .args(["--default-signal=INT", "--default-signal=TERM"])
            .arg(&exe)
            .args(["child", arg])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut stderr = child.stderr.take().unwrap();
    let line = support::read_line_bounded(case, &mut child);
    assert_eq!(line, "reserved\n", "{case}");
    if arg == "in_flight" {
        signal("-TERM", &child.id().to_string());
    }
    let status = support::wait_bounded(case, &mut child);
    assert_eq!(status.signal(), Some(libc::SIGTERM), "{case}: {status}");
    let mut reported = String::new();
    stderr.read_to_string(&mut reported).unwrap();
    let reported = reported.trim_end();
    let (refused, armed) = reported.split_once(' ').unwrap_or((reported, ""));
    assert_eq!(refused, "Ending", "{case}: {reported:?}");
    await_gone(
        case,
        armed.parse().unwrap(),
        "the group armed while the handler waited",
    );
    println!("test {case} ... ok");
}

/// Interrupts the child of `case`, `arg` for it, started with `term` for
/// its `SIGTERM`, once it reports its named child and a guard reserved,
/// and checks that the child died by the `SIGINT`, after the `SIGTERM` its
/// thread sent while the handler waited, and that the named child got that
/// `SIGTERM` when `passed` says it's passed on.
fn parent_pending(case: &str, arg: &str, term: &str, passed: bool) {
    use std::io::Read as _;

    let exe = std::env::current_exe().unwrap();
    let mut child = support::KillOnDrop::spawn(
        Command::new("env")
            .args(["--default-signal=INT", term])
            .arg(&exe)
            .args(["child", arg])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut stderr = child.stderr.take().unwrap();
    let line = support::read_line_bounded(case, &mut child);
    let named: u32 = line.trim_end().parse().unwrap();
    signal("-INT", &child.id().to_string());
    let status = support::wait_bounded(case, &mut child);
    // the `SIGTERM`, if sent, was sent before the child died: a second is
    // ample for the named child to be gone by it
    let passed_on = await_gone_or_not(
        named,
        if passed {
            DEADLINE
        } else {
            Duration::from_secs(1)
        },
    );
    if !passed_on {
        signal("-KILL", &named.to_string());
    }
    // read once the named child is gone, which holds the pipe's write end
    let mut reported = String::new();
    stderr.read_to_string(&mut reported).unwrap();
    assert_eq!(status.signal(), Some(libc::SIGINT), "{case}: {status}");
    assert_eq!(reported.trim_end(), "Ending sent", "{case}");
    assert_eq!(
        passed_on, passed,
        "{case}: whether the named child {named} got the SIGTERM"
    );
    println!("test {case} ... ok");
}

/// Runs each note case's child, `INT` at its default, and signals it once
/// it reports, each signal but the last checked not to end it, then checks
/// it died by the last, its stderr the note or nothing, and the group it
/// guarded gone.
fn parent_noted() {
    use std::io::Read as _;

    for (case, arg, dispositions, signals, noted) in NOTED {
        let exe = std::env::current_exe().unwrap();
        let mut child = support::KillOnDrop::spawn(
            Command::new("env")
                .args(["--default-signal=INT", dispositions])
                .arg(&exe)
                .args(["child", arg])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        );
        let mut stderr = child.stderr.take().unwrap();
        let line = support::read_line_bounded(case, &mut child);
        let guarded: Option<u32> = line.trim_end().parse().ok();
        let (last, before) = signals.split_last().unwrap();
        for name in before {
            signal(&format!("-{name}"), &child.id().to_string());
            // ample for the handler to have run, had the signal reached it
            std::thread::sleep(Duration::from_millis(500));
            assert!(
                child.try_wait().unwrap().is_none(),
                "{case}: SIG{name} ended the child"
            );
        }
        signal(&format!("-{last}"), &child.id().to_string());
        let status = support::wait_bounded(case, &mut child);
        if let Some(guarded) = guarded {
            await_gone(case, guarded, "the guarded group's leader");
        }
        let mut reported = String::new();
        stderr.read_to_string(&mut reported).unwrap();
        let number = match *last {
            "INT" => libc::SIGINT,
            "TERM" => libc::SIGTERM,
            _ => libc::SIGHUP,
        };
        assert_eq!(status.signal(), Some(number), "{case}: {status}");
        assert_eq!(reported, if noted { NOTE } else { "" }, "{case}");
        println!("test {case} ... ok");
    }
}

/// Installs the handler, sets the note when `noted` says, and, when
/// `guarding` says, guards a group, then reports it, or an empty line, and
/// waits on stdin for the parent's signals. The group's output goes
/// nowhere, so the child's stderr is its own.
fn child_noted(noted: bool, guarding: bool) {
    gro_sys::signal::guard_children_on_signal().unwrap();
    if noted {
        gro_sys::signal::note_on_signal(NOTE.as_bytes().to_vec()).unwrap();
        assert_eq!(
            gro_sys::signal::note_on_signal(b"again".to_vec())
                .unwrap_err()
                .raw_os_error(),
            Some(libc::EEXIST)
        );
    }
    let guarded = guarding.then(|| {
        Command::new("sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap()
            .id()
    });
    let _guard = guarded.map(|group| gro_sys::signal::guard_group(group).unwrap());
    let mut stdout = std::io::stdout().lock();
    match guarded {
        Some(group) => writeln!(stdout, "{group}").unwrap(),
        None => writeln!(stdout).unwrap(),
    }
    stdout.flush().unwrap();
    drop(stdout);
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    unreachable!("the signal didn't end the child");
}

/// Waits, at most `within`, for `pid` to be gone, returning whether it
/// went.
fn await_gone_or_not(pid: u32, within: Duration) -> bool {
    let gone_by = Instant::now() + within;
    while is_running(pid) {
        if Instant::now() >= gone_by {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The calling thread's id, from `/proc/thread-self`, which names it as
/// `<pid>/task/<tid>`.
#[cfg(feature = "testing")]
fn thread_id() -> libc::pid_t {
    let link = std::fs::read_link("/proc/thread-self").unwrap();
    link.file_name().unwrap().to_str().unwrap().parse().unwrap()
}

/// Signals the child once it reports its children, by each case's signal,
/// and checks which survived.
fn parent() {
    for (case, name, number) in CASES {
        let exe = std::env::current_exe().unwrap();
        let mut child = support::KillOnDrop::spawn(
            Command::new("env")
                .args(["--default-signal=INT,TERM,HUP"])
                .arg(&exe)
                .arg("child")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        );
        let line = support::read_line_bounded(case, &mut child);
        let ids: Vec<u32> = line
            .split_whitespace()
            .map(|id| id.parse().unwrap())
            .collect();
        assert_eq!(ids.len(), 3, "{case}: the child reported {line:?}");
        let (guarded, released, named) = (ids[0], ids[1], ids[2]);
        signal(&format!("-{name}"), &child.id().to_string());
        let status = support::wait_bounded(case, &mut child);
        assert_eq!(status.signal(), Some(number), "{case}: {status}");
        await_gone(case, guarded, "the guarded group's leader");
        await_gone(case, named, "the named child");
        assert!(
            is_running(released),
            "{case}: the released group's leader {released} was killed"
        );
        signal("-KILL", &format!("-{released}"));
        println!("test {case} ... ok");
    }
}

/// Waits, bounded, for `pid`, `what`, to be gone.
fn await_gone(case: &str, pid: u32, what: &str) {
    let gone_by = Instant::now() + DEADLINE;
    while is_running(pid) {
        assert!(
            Instant::now() < gone_by,
            "{case}: {what} {pid} outlived its parent"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Sends `signal` to `target` by the `kill` utility, since the test
/// itself has no `unsafe`.
fn signal(signal: &str, target: &str) {
    let status = Command::new("kill")
        .args([signal, "--", target])
        .status()
        .unwrap();
    assert!(status.success(), "kill {signal} {target}: {status}");
}

/// Whether `pid` is a process that hasn't exited: present in `/proc`
/// and no zombie, which the reparented orphan is until its new parent
/// reaps it.
fn is_running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
    })
}

/// Spawns `sleep`, as the leader of a group of its own when `group` says,
/// returning its id; the child never reaps it, its parent's job once the
/// child is gone.
fn spawn_sleep(group: bool) -> u32 {
    let mut command = Command::new("sleep");
    command.arg("60").stdin(Stdio::null()).stdout(Stdio::null());
    if group {
        command.process_group(0);
    }
    command.spawn().unwrap().id()
}

/// Installs the handler, then, on a thread, reserves a guard and reports
/// it, then, when `self_signaled`, sends itself a `SIGTERM`, whose handler,
/// on a thread holding a reservation, hands it on to the main thread; then
/// reserves and frees another guard until one is refused, which happens
/// once a `SIGTERM`, the parent's or its own, has begun the handler, spawns
/// a group and arms the guard held with it, and reports the refusal and
/// the group on stderr. The main thread waits on stdin, where the handler
/// waits for the arming.
fn child_in_flight(self_signaled: bool) {
    gro_sys::signal::guard_children_on_signal().unwrap();
    std::thread::spawn(move || {
        let held = gro_sys::signal::GroupGuard::reserve().unwrap();
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "reserved").unwrap();
        stdout.flush().unwrap();
        drop(stdout);
        if self_signaled {
            #[cfg(feature = "testing")]
            gro_sys::signal::signal_thread(
                libc::pid_t::try_from(std::process::id()).unwrap(),
                thread_id(),
                libc::SIGTERM,
            )
            .unwrap();
        }
        let refused = loop {
            match gro_sys::signal::GroupGuard::reserve() {
                Ok(again) => drop(again),
                Err(refused) => break refused,
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let group = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap()
            .id();
        let _guard = held.arm(group).unwrap();
        eprintln!("{refused:?} {group}");
        loop {
            std::thread::park();
        }
    });
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    unreachable!("the signal didn't end the child");
}

/// Installs the handler, names a child sharing its group, which ignores
/// the parent's `SIGINT` passed on, and, on a thread, reserves a guard and reports the named child; then
/// reserves and frees another guard until one is refused, once the
/// parent's `SIGINT` has begun the handler, which waits for the guard held,
/// sends a `SIGTERM` by `send_term`, which leaves it pending on the main
/// thread, and frees the guard held, reporting the refusal on stderr. The
/// main thread waits on stdin, where the handler waits.
fn child_pending(send_term: impl FnOnce() + Send + 'static) {
    gro_sys::signal::guard_children_on_signal().unwrap();
    let forward = gro_sys::signal::SignalForward::reserve().unwrap();
    // its `SIGTERM` at the default, where an ignored one this process
    // inherited would stay ignored, and its `SIGINT` ignored, so only the
    // `SIGTERM` ends it
    let named = Command::new("env")
        .args([
            "--ignore-signal=INT",
            "--default-signal=TERM",
            "sleep",
            "60",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
        .id();
    let _forward = forward.arm(named).unwrap();
    std::thread::spawn(move || {
        let held = gro_sys::signal::GroupGuard::reserve().unwrap();
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{named}").unwrap();
        stdout.flush().unwrap();
        drop(stdout);
        let refused = loop {
            match gro_sys::signal::GroupGuard::reserve() {
                Ok(again) => drop(again),
                Err(refused) => break refused,
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        send_term();
        eprintln!("{refused:?} sent");
        drop(held);
        loop {
            std::thread::park();
        }
    });
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    unreachable!("the signal didn't end the child");
}

/// Installs the handler, guards one group, releases the other's guard,
/// names a child sharing its group, reports all three, and waits on stdin
/// for the parent's signal.
fn child() {
    gro_sys::signal::guard_children_on_signal().unwrap();
    let guarded = spawn_sleep(true);
    let _guard = gro_sys::signal::guard_group(guarded).unwrap();
    let released = spawn_sleep(true);
    drop(gro_sys::signal::guard_group(released).unwrap());
    let forward = gro_sys::signal::SignalForward::reserve().unwrap();
    let named = spawn_sleep(false);
    let _forward = forward.arm(named).unwrap();
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{guarded} {released} {named}").unwrap();
    stdout.flush().unwrap();
    drop(stdout);
    // the parent never writes, so this returns only should the signal not
    // end the process
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    unreachable!("the signal didn't end the child");
}

/// The case of a child the handler only names, guarding no group.
const NAMED: &str = "a_named_child_alone_writes_the_note_once";

/// The case of a stderr filled and never read.
const FULL: &str = "a_full_stderr_is_given_up_on_and_the_child_still_dies";

/// Interrupts a child that names a child and guards no group: it writes
/// the note once, and the interrupt, a process's, is passed on.
fn parent_noted_named() {
    use std::io::Read as _;

    let exe = std::env::current_exe().unwrap();
    let mut child = support::KillOnDrop::spawn(
        Command::new("env")
            .args(["--default-signal=INT,TERM,HUP"])
            .arg(&exe)
            .args(["child", "named"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut stderr = child.stderr.take().unwrap();
    let named: u32 = support::read_line_bounded(NAMED, &mut child)
        .trim_end()
        .parse()
        .unwrap();
    signal("-INT", &child.id().to_string());
    let status = support::wait_bounded(NAMED, &mut child);
    await_gone(NAMED, named, "the named child");
    let mut reported = String::new();
    stderr.read_to_string(&mut reported).unwrap();
    assert_eq!(status.signal(), Some(libc::SIGINT), "{NAMED}: {status}");
    assert_eq!(reported, NOTE, "{NAMED}");
    println!("test {NAMED} ... ok");
}

/// Installs the handler, sets the note, names a child in a group of its
/// own, reports its id, and waits for the signal.
fn child_noted_named() {
    gro_sys::signal::guard_children_on_signal().unwrap();
    gro_sys::signal::note_on_signal(NOTE.as_bytes().to_vec()).unwrap();
    let named = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap()
        .id();
    let _forward = gro_sys::signal::SignalForward::reserve()
        .unwrap()
        .arm(named)
        .unwrap();
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{named}").unwrap();
    stdout.flush().unwrap();
    drop(stdout);
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    unreachable!("the signal didn't end the child");
}

/// Interrupts a guarding child whose stderr is a pipe the parent filled
/// and never reads: the handler gives up on the note, and the child still
/// dies by the signal, its group with it.
#[expect(unsafe_code, reason = "makes, fills, and flags a pipe")]
fn parent_noted_full() {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};

    let mut fds = [0; 2];
    // SAFETY: `pipe` writes two descriptors into the live array
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    // SAFETY: each just made, owned here alone
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    let exe = std::env::current_exe().unwrap();
    let mut child = support::KillOnDrop::spawn(
        Command::new("env")
            .args(["--default-signal=INT,TERM,HUP"])
            .arg(&exe)
            .args(["child", "noted"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(write.try_clone().unwrap())),
    );
    let guarded: u32 = support::read_line_bounded(FULL, &mut child)
        .trim_end()
        .parse()
        .unwrap();
    let fd = write.as_raw_fd();
    // SAFETY: flags of a live descriptor
    unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) };
    let chunk = [b'x'; 4096];
    // SAFETY: writes from the live array into the live descriptor
    while unsafe { libc::write(fd, chunk.as_ptr().cast(), chunk.len()) } > 0 {}
    // SAFETY: as above
    unsafe { libc::fcntl(fd, libc::F_SETFL, 0) };
    signal("-INT", &child.id().to_string());
    let status = support::wait_bounded(FULL, &mut child);
    await_gone(FULL, guarded, "the guarded group's leader");
    assert_eq!(status.signal(), Some(libc::SIGINT), "{FULL}: {status}");
    drop(read);
    println!("test {FULL} ... ok");
}

/// Runs the child as the first process of a pid namespace, which signals
/// itself, and checks that it exited with the signal's code, as a shell
/// counts it, since the signal's default action doesn't end it.
fn parent_first() {
    let output = support::run_bounded(FIRST, first_process("first"));
    assert_eq!(
        output.status.code(),
        Some(128 + libc::SIGINT),
        "{FIRST}: {output:?}"
    );
    println!("test {FIRST} ... ok");
}

/// The child of `arg` as the first process of a pid namespace, killed with
/// the `unshare` that starts it, which a kill of the command reaches alone.
fn first_process(arg: &str) -> Command {
    let mut command = Command::new("env");
    command
        .args(["--default-signal=INT,TERM,HUP", "unshare"])
        .args(["--user", "--map-root-user", "--pid", "--kill-child"])
        .arg(std::env::current_exe().unwrap())
        .args(["child", arg]);
    command
}

/// Drops the guard of a child that never ends in time, of each kind a case
/// starts, as a case that fails does, and checks that nothing of it is left:
/// each process holds the pipe the parent reads, so it ends once all are
/// gone.
fn parent_left() {
    use std::io::Read as _;

    type Start = fn(&mut Command) -> support::KillOnDrop;

    let exe = std::env::current_exe().unwrap();
    let mut alone = Command::new(&exe);
    alone.args(["child", "stuck"]);
    // the shell stays, its child in the group it leads
    let mut led = Command::new("sh");
    led.args(["-c", "\"$@\"; exit 1", "sh"])
        .arg(&exe)
        .args(["child", "stuck"])
        .process_group(0);
    let kinds: [(&str, Command, Start); 3] = [
        ("alone", alone, support::KillOnDrop::spawn),
        ("in a group", led, support::KillOnDrop::group),
        (
            "first of a namespace",
            first_process("stuck"),
            support::KillOnDrop::spawn,
        ),
    ];
    for (kind, mut command, start) in kinds {
        let mut child = start(command.stdin(Stdio::null()).stdout(Stdio::piped()));
        let mut stdout = child.stdout.take().unwrap();
        let mut started = [0; 6];
        stdout.read_exact(&mut started).unwrap();
        assert_eq!(&started, b"stuck\n", "{LEFT}: {kind}");
        drop(child);
        let (send, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(stdout.read(&mut [0])));
        let ended = ended.recv_timeout(DEADLINE);
        assert!(matches!(ended, Ok(Ok(0))), "{LEFT}: {kind}: {ended:?}");
    }
    println!("test {LEFT} ... ok");
}

/// Says it started, then ends only past every deadline.
fn child_stuck() {
    println!("stuck");
    std::thread::sleep(6 * DEADLINE);
}

/// Installs the handler and interrupts itself, then says it lived on.
fn child_first() {
    assert_eq!(std::process::id(), 1);
    gro_sys::signal::guard_children_on_signal().unwrap();
    signal("-INT", "1");
    std::thread::sleep(Duration::from_secs(5));
    println!("survived");
}

/// How a passing case signals its child.
#[derive(Debug, Clone, Copy)]
enum Sent {
    /// A process's `SIGINT`, by `kill`.
    Kill,
    /// A process's `SIGHUP`, by `sigqueue`.
    Queue,
    /// The terminal's interrupt, Ctrl-C written to the pty.
    Interrupt,
    /// The terminal's hangup, the pty closed.
    Hangup,
}

/// The passing cases: each one's name, how its child is signaled, whether
/// a thread of the child hands the signal off, the signal the child dies
/// by, and what the named child sharing its group and the one in a group of
/// its own write.
const PASSING: [(&str, Sent, bool, libc::c_int, &str, &str); 7] = [
    (
        "a_process_s_interrupt_is_passed_on",
        Sent::Kill,
        false,
        libc::SIGINT,
        "INT\n",
        "INT\n",
    ),
    (
        "a_process_s_queued_hangup_is_passed_on",
        Sent::Queue,
        false,
        libc::SIGHUP,
        "HUP\n",
        "HUP\n",
    ),
    (
        "a_terminal_s_interrupt_is_not_passed_on",
        Sent::Interrupt,
        false,
        libc::SIGINT,
        "INT\n",
        "",
    ),
    (
        "a_terminal_s_hangup_is_not_passed_on",
        Sent::Hangup,
        false,
        libc::SIGHUP,
        "HUP\n",
        "",
    ),
    (
        "a_process_s_interrupt_handed_off_is_passed_on",
        Sent::Kill,
        true,
        libc::SIGINT,
        "INT\n",
        "INT\n",
    ),
    (
        "a_terminal_s_interrupt_handed_off_is_not_passed_on",
        Sent::Interrupt,
        true,
        libc::SIGINT,
        "INT\n",
        "",
    ),
    (
        "a_terminal_s_hangup_handed_off_is_not_passed_on",
        Sent::Hangup,
        true,
        libc::SIGHUP,
        "HUP\n",
        "",
    ),
];

/// The shell leading a passing case's session, its arguments the child's
/// command, which it runs in a subshell in its group: it ignores the
/// terminal's interrupt, and its hangup ends it, as it ends a terminal's
/// shell, so the kernel then hangs up its group, the terminal's
/// foreground group; the subshell ignores both, reports how the child
/// ended, and stays until the case kills it.
const LEADER: &str =
    "trap '' INT; (trap '' INT HUP; \"$@\"; echo \"status $?\"; exec sleep 60) & wait";

/// A named child of a passing case: it writes each of the three signals it
/// gets to the file its argument names, a line each, and runs until killed,
/// or for a minute, should a failed case leave it.
const REPORTER: &str = "for s in INT HUP TERM; do trap \"echo $s >> \\\"\\$1\\\"\" $s; done
echo ready
i=0; while [ $i -lt 600 ]; do sleep 0.1; i=$((i + 1)); done";

/// How long a passing case waits, once a named child has written a signal
/// or would have, for a second: many times the reporter's loop, in which
/// it runs its traps.
const SETTLE: Duration = Duration::from_secs(1);

/// Runs each passing case's child on a pty of its own, its session led by
/// [`LEADER`], signals it once it reports its pid and its two named
/// children, and checks it died by the signal and what each named child
/// got.
fn parent_passing() {
    for (case, sent, handed_off, number, shared_got, own_got) in PASSING {
        let dir =
            std::env::temp_dir().join(format!("gro_sys_signal_{}_{case}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let (master, terminal) = support::open_pty();
        // held open until the case ends, as closing it hangs up
        let mut master = Some(std::fs::File::from(master));
        let exe = std::env::current_exe().unwrap();
        let mut leader = support::KillOnDrop::group(
            Command::new("setsid")
                .args(["--ctty", "sh", "-c", LEADER, "sh"])
                .args(["env", "--default-signal=INT,TERM,HUP"])
                .arg(&exe)
                .arg("child")
                .arg(if handed_off {
                    "passing_handed_off"
                } else {
                    "passing"
                })
                .arg(&dir)
                .stdin(Stdio::from(terminal))
                .stdout(Stdio::piped())
                .stderr(Stdio::null()),
        );
        let lines = read_lines(leader.stdout.take().unwrap());
        let ids: Vec<u32> = next_line(case, &lines)
            .split_whitespace()
            .map(|id| id.parse().unwrap())
            .collect();
        assert_eq!(ids.len(), 3, "{case}: the child reported {ids:?}");
        let (child, shared, own) = (ids[0], ids[1], ids[2]);
        match sent {
            Sent::Kill => signal("-INT", &child.to_string()),
            Sent::Queue => signal_queued("HUP", child),
            Sent::Interrupt => master.as_mut().unwrap().write_all(b"\x03").unwrap(),
            Sent::Hangup => drop(master.take()),
        }
        assert_eq!(
            next_line(case, &lines).trim_end(),
            format!("status {}", 128 + number),
            "{case}"
        );
        let shared_report = await_report(&dir.join("shared"));
        let own_report = if own_got.is_empty() {
            std::thread::sleep(SETTLE);
            std::fs::read_to_string(dir.join("own")).unwrap_or_default()
        } else {
            await_report(&dir.join("own"))
        };
        signal("-KILL", &format!("-{own}"));
        signal("-KILL", &format!("-{}", leader.id()));
        support::wait_bounded(case, &mut leader);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            shared_report, shared_got,
            "{case}: what the named child {shared} sharing the group got"
        );
        assert_eq!(
            own_report, own_got,
            "{case}: what the named child {own} in a group of its own got"
        );
        println!("test {case} ... ok");
    }
}

/// Each line of `pipe`, read on a thread of its own.
fn read_lines(pipe: impl std::io::Read + Send + 'static) -> std::sync::mpsc::Receiver<String> {
    use std::io::BufRead as _;

    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(pipe).lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    receive
}

/// The next line of `lines`, waited for no longer than the deadline.
fn next_line(case: &str, lines: &std::sync::mpsc::Receiver<String>) -> String {
    let line = lines.recv_timeout(support::DEADLINE);
    assert!(line.is_ok(), "{case}: no line in {:?}", support::DEADLINE);
    line.unwrap()
}

/// What a named child wrote to `file`, read once it has written something
/// and [`SETTLE`] has passed, so a second signal shows; waited for,
/// bounded.
fn await_report(file: &std::path::Path) -> String {
    let by = Instant::now() + DEADLINE;
    while std::fs::read_to_string(file).unwrap_or_default().is_empty() {
        assert!(Instant::now() < by, "nothing in {}", file.display());
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(SETTLE);
    std::fs::read_to_string(file).unwrap()
}

/// Sends `name` to `pid` by `sigqueue`, through the `kill` utility's
/// `--queue`.
fn signal_queued(name: &str, pid: u32) {
    let status = Command::new("kill")
        .args(["--queue", "0", "-s", name, "--", &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill --queue 0 -s {name} {pid}: {status}");
}

/// Installs the handler, starts two named children that write the signals
/// they get to files in the directory its third argument names ([`REPORTER`]),
/// one sharing its group and one in a group of its own, and reports its pid
/// and theirs; when `handed_off` says, it first blocks the three signals on
/// the main thread, leaving a thread of its own to take them, and unblocks
/// them once that thread's handler has handed one on, the main thread's
/// own pending signal. Then it waits, bounded, for the signal to end it.
fn child_passing(handed_off: bool) {
    let dir = std::env::args().nth(3).unwrap();
    gro_sys::signal::guard_children_on_signal().unwrap();
    let shared = spawn_reporter(&format!("{dir}/shared"), false);
    let own = spawn_reporter(&format!("{dir}/own"), true);
    let _forwards = [shared, own].map(|pid| {
        gro_sys::signal::SignalForward::reserve()
            .unwrap()
            .arm(pid)
            .unwrap()
    });
    if handed_off {
        set_guarded_mask(libc::SIG_BLOCK);
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            set_guarded_mask(libc::SIG_UNBLOCK);
            send.send(()).unwrap();
            loop {
                std::thread::park();
            }
        });
        receive.recv().unwrap();
    }
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{} {shared} {own}", std::process::id()).unwrap();
    stdout.flush().unwrap();
    drop(stdout);
    if handed_off {
        let by = Instant::now() + DEADLINE;
        while !handed_on_to_this_thread() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(1));
        }
        set_guarded_mask(libc::SIG_UNBLOCK);
    }
    std::thread::sleep(DEADLINE);
    unreachable!("the signal didn't end the child");
}

/// Starts [`REPORTER`] writing to `file`, in a group of its own when
/// `group` says, and returns its pid once its traps are set.
#[expect(
    clippy::zombie_processes,
    reason = "reaped once the child that starts it, which a signal ends, is gone"
)]
fn spawn_reporter(file: &str, group: bool) -> u32 {
    use std::io::BufRead as _;

    let mut command = Command::new("sh");
    command
        .args(["-c", REPORTER, "sh", file])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if group {
        command.process_group(0);
    }
    let mut reporter = command.spawn().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(reporter.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line, "ready\n");
    reporter.id()
}

/// Blocks or unblocks, as `how` says, `SIGINT`, `SIGTERM`, and `SIGHUP` on
/// the calling thread.
#[expect(unsafe_code, reason = "sets the calling thread's signal mask")]
fn set_guarded_mask(how: libc::c_int) {
    // SAFETY: an all-zero `sigset_t` is a valid value of the array of
    // integers it is
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: each writes or reads only the live local, each signal valid
    unsafe {
        libc::sigemptyset(&raw mut set);
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::sigaddset(&raw mut set, signal);
        }
        assert_eq!(
            libc::pthread_sigmask(how, &raw const set, std::ptr::null_mut()),
            0
        );
    }
}

/// Whether one of the three signals is pending for the calling thread
/// alone (`SigPnd`, never the process's `ShdPnd`), as a hand-off's `tgkill`
/// leaves it while the thread blocks it.
fn handed_on_to_this_thread() -> bool {
    let status = std::fs::read_to_string("/proc/thread-self/status").unwrap();
    let pending = status
        .lines()
        .find_map(|line| line.strip_prefix("SigPnd:"))
        .and_then(|bits| u64::from_str_radix(bits.trim(), 16).ok())
        .unwrap();
    [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
        .iter()
        .any(|signal| pending & (1 << (signal - 1)) != 0)
}
