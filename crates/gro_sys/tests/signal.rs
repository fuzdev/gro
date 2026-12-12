//! `guard_children_on_signal` from inside a child process: the child
//! installs the handler, spawns two groups, guards one and releases the
//! other's guard, spawns a third child in its own group and names it for a
//! `SIGTERM`, and reports their ids; the parent interrupts it, as a
//! terminal's Ctrl-C would, or sends it a `SIGTERM`, as a supervisor would,
//! and checks the child died by that signal, the guarded group with it, the
//! released group lived, and the named child was ended by the `SIGTERM`
//! alone. A handled signal never reaches this process, nor libtest's
//! harness, which it would end.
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
//! (`signal_thread`), and its named child doesn't get it.
//! The note cases give the handler a note (`note_on_signal`): ended by
//! `SIGINT`, `SIGTERM`, or `SIGHUP` while it guards a group, the child
//! writes the note to stderr once and dies by the signal; with no note set,
//! or guarding no child, it writes nothing; and a `SIGHUP` it inherits
//! ignored stays ignored, writing nothing, until a `SIGINT` ends it, writing
//! the note once.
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
const CASES: [(&str, &str, libc::c_int); 2] = [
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
        },
        |case| match case {
            "noted" => child_noted(true, true),
            "unnoted" => child_noted(false, true),
            "childless" => child_noted(true, false),
            "named" => child_noted_named(),
            "in_flight" => child_in_flight(false),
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
    let mut child = Command::new("env")
        .args(["--default-signal=INT", "--default-signal=TERM"])
        .arg(&exe)
        .args(["child", arg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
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
    let mut child = Command::new("env")
        .args(["--default-signal=INT", term])
        .arg(&exe)
        .args(["child", arg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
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
        let mut child = Command::new("env")
            .args(["--default-signal=INT", dispositions])
            .arg(&exe)
            .args(["child", arg])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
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
        let mut child = Command::new("env")
            .args(["--default-signal=INT", "--default-signal=TERM"])
            .arg(&exe)
            .arg("child")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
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
        if number == libc::SIGTERM {
            await_gone(case, named, "the named child");
        } else {
            assert!(
                is_running(named),
                "{case}: the named child {named} was signaled"
            );
            signal("-KILL", &named.to_string());
        }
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

/// Installs the handler, names a child sharing its group for a `SIGTERM`,
/// and, on a thread, reserves a guard and reports the named child; then
/// reserves and frees another guard until one is refused, once the
/// parent's `SIGINT` has begun the handler, which waits for the guard held,
/// sends a `SIGTERM` by `send_term`, which leaves it pending on the main
/// thread, and frees the guard held, reporting the refusal on stderr. The
/// main thread waits on stdin, where the handler waits.
fn child_pending(send_term: impl FnOnce() + Send + 'static) {
    gro_sys::signal::guard_children_on_signal().unwrap();
    let forward = gro_sys::signal::TermForward::reserve().unwrap();
    // its `SIGTERM` at the default, where an ignored one this process
    // inherited would stay ignored
    let named = Command::new("env")
        .args(["--default-signal=TERM", "sleep", "60"])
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
/// names a child sharing its group for a `SIGTERM`, reports all three, and
/// waits on stdin for the parent's signal.
fn child() {
    gro_sys::signal::guard_children_on_signal().unwrap();
    let guarded = spawn_sleep(true);
    let _guard = gro_sys::signal::guard_group(guarded).unwrap();
    let released = spawn_sleep(true);
    drop(gro_sys::signal::guard_group(released).unwrap());
    let forward = gro_sys::signal::TermForward::reserve().unwrap();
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

/// Interrupts a child that names a child for a `SIGTERM` and guards no
/// group: it writes the note once, though an interrupt isn't passed on.
fn parent_noted_named() {
    use std::io::Read as _;

    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new("env")
        .args(["--default-signal=INT,TERM,HUP"])
        .arg(&exe)
        .args(["child", "named"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let named: u32 = support::read_line_bounded(NAMED, &mut child)
        .trim_end()
        .parse()
        .unwrap();
    signal("-INT", &child.id().to_string());
    let status = support::wait_bounded(NAMED, &mut child);
    signal("-KILL", &named.to_string());
    let mut reported = String::new();
    stderr.read_to_string(&mut reported).unwrap();
    assert_eq!(status.signal(), Some(libc::SIGINT), "{NAMED}: {status}");
    assert_eq!(reported, NOTE, "{NAMED}");
    println!("test {NAMED} ... ok");
}

/// Installs the handler, sets the note, names a child in a group of its
/// own for a `SIGTERM`, reports its id, and waits for the signal.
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
    let _forward = gro_sys::signal::TermForward::reserve()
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
    let mut child = Command::new("env")
        .args(["--default-signal=INT,TERM,HUP"])
        .arg(&exe)
        .args(["child", "noted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(write.try_clone().unwrap()))
        .spawn()
        .unwrap();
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
