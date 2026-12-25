//! The terminal on stdin, stdout, and stderr opened again, from inside a
//! child process: each case runs this binary again, the child, which enters
//! a mount namespace, makes its mounts read-only, puts terminals of its own
//! making on its three streams, opens them again, and reports on its first
//! stdout what each is then. The namespace and the streams are the whole
//! process's, so neither is changed in this one, nor under libtest's
//! harness, whose threads would refuse the `unshare`.
//!
//! They need unprivileged user and mount namespaces, as `tests/mounts.rs`
//! does, and touch no terminal but the ones they make.

#![expect(clippy::unwrap_used, reason = "a test's setup and its failures panic")]
#![expect(
    unsafe_code,
    reason = "puts descriptors on the streams and reads their flags by libc's calls"
)]

mod support;

use std::fs::File;
use std::io::{Read as _, Seek as _, Write as _};
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_sys::{capabilities, namespace, reopen_stdio_terminals};

fn main() {
    support::dispatch(parent, child);
}

/// Runs each case in a child and checks what it reports.
fn parent() {
    let exe = std::env::current_exe().unwrap();
    for (case, expected) in [
        // each stream, whatever it was opened to do, refuses its terminal's
        // mode and times by the descriptor and by its link, keeps its flags
        // but `O_ASYNC`, is passed on, and shares its flags with none
        (
            "held",
            "0: mode 30, times 30, link 30, reads, blocking, no signals, passed on, shares no \
             flags\n1: mode 30, times 30, link 30, writes, non-blocking, no signals, passed on, \
             shares no flags\n2: mode 30, times 30, link 30, reads and writes, blocking, no \
             signals, passed on, shares no flags\nthe session's own terminal: 6\nthe old one's \
             mode: ok\nwritten: out\nread: typed\n",
        ),
        // what isn't a terminal, or can't be opened again as the same one,
        // is the one the process was handed, and one set exclusive isn't,
        // and stays exclusive
        (
            "kept",
            "a file: kept\nits offset: 6\na pipe: kept\nno mode to open it by: kept\nset \
             exclusive: opened again\nexclusive after: 1\na master: kept\n/dev/tty: \
             kept\nanother terminal at its path: kept\nhung up: kept\na terminal, as a control: \
             opened again\n",
        ),
        // on a mount that writes, opening it again would hold nothing
        ("writable", "its mount writes: kept\n"),
    ] {
        let mut command = Command::new(&exe);
        command.args(["child", case]);
        support::run_case(case, command, expected);
    }
}

/// Runs `case` in this process, the child.
fn child(case: &str) {
    // what the parent reads, off the streams the case changes
    let mut report = File::from(std::io::stdout().as_fd().try_clone_to_owned().unwrap());
    match case {
        "held" => held(&mut report),
        "kept" => kept(&mut report),
        "writable" => {
            let (_master, terminal) = support::open_pty();
            let _mounts = support::or_chain(namespace::enter_user_mount_namespace());
            say(&mut report, "its mount writes", &terminal);
        }
        _ => unreachable!("no case {case}"),
    }
}

/// One terminal on the three streams, each opened to do something else.
fn held(report: &mut File) {
    let (master, terminal) = support::open_pty();
    let mut master = File::from(master);
    let path = path_of(&terminal);
    let open = |read, write, flags| {
        File::options()
            .read(read)
            .write(write)
            .custom_flags(libc::O_NOCTTY | flags)
            .open(&path)
            .unwrap()
    };
    let old = [
        open(true, false, 0),
        open(false, true, libc::O_NONBLOCK),
        open(true, true, 0),
    ];
    // input then signals the flag's owner, this process
    // SAFETY: ignores one signal, whose default ends the process
    unsafe { libc::signal(libc::SIGIO, libc::SIG_IGN) };
    // SAFETY: starts a session, which has no terminal until it opens one
    assert!(unsafe { libc::setsid() } > 0);
    set_flags(&old[2], flags(&old[2]) | libc::O_ASYNC);
    let mounts = support::or_chain(namespace::enter_user_mount_namespace());
    mounts.make_root_read_only().unwrap();
    support::or_chain(capabilities::drop_capabilities());
    for (fd, old) in (0..).zip(&old) {
        put(old, fd);
    }
    reopen_stdio_terminals();
    for (fd, old) in (0..).zip(&old) {
        let stream = stream(fd);
        let mode = || std::fs::Permissions::from_mode(0o600);
        let by_link = std::fs::set_permissions(format!("/proc/self/fd/{fd}"), mode());
        let flags = flags(&stream);
        writeln!(
            report,
            "{fd}: mode {}, times {}, link {}, {}, {}, {}, {}, {}",
            answer(stream.set_permissions(mode())),
            answer(stream.set_modified(std::time::SystemTime::now())),
            answer(by_link),
            match flags & libc::O_ACCMODE {
                libc::O_RDONLY => "reads",
                libc::O_WRONLY => "writes",
                _ => "reads and writes",
            },
            if flags & libc::O_NONBLOCK == 0 {
                "blocking"
            } else {
                "non-blocking"
            },
            if flags & libc::O_ASYNC == 0 {
                "no signals"
            } else {
                "signals"
            },
            // SAFETY: reads one descriptor's flags
            if unsafe { libc::fcntl(fd, libc::F_GETFD) } == 0 {
                "passed on"
            } else {
                "not passed on"
            },
            if shares_flags(&stream, old) {
                "shares its flags"
            } else {
                "shares no flags"
            },
        )
        .unwrap();
    }
    let own = File::open("/dev/tty").map(drop);
    writeln!(report, "the session's own terminal: {}", answer(own)).unwrap();
    let by_old = old[0].set_permissions(std::fs::Permissions::from_mode(0o600));
    writeln!(report, "the old one's mode: {}", answer(by_old)).unwrap();
    stream(1).write_all(b"out").unwrap();
    let mut out = [0; 3];
    master.read_exact(&mut out).unwrap();
    writeln!(report, "written: {}", str::from_utf8(&out).unwrap()).unwrap();
    master.write_all(b"typed\n").unwrap();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    write!(report, "read: {line}").unwrap();
}

/// What stays the one the process was handed on stdin, and what's opened
/// again.
fn kept(report: &mut File) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gro_sys_terminal_kept.txt");
    let mut file = File::create(path).unwrap();
    let (pipe, _writer) = std::io::pipe().unwrap();
    let (_masters, terminals): (Vec<_>, Vec<_>) = (0..6).map(|_| support::open_pty()).unzip();
    let [closed, exclusive, own, covered, covering, control] = terminals.try_into().unwrap();
    let (hung_master, hung) = support::open_pty();
    let (master, _terminal) = support::open_pty();
    closed
        .set_permissions(std::fs::Permissions::from_mode(0o0))
        .unwrap();
    // SAFETY: each takes integers and touches no memory: the hangup that
    // ends this session with its terminal's master ignored, the session
    // started, one terminal made its own, and one opened by no one else from
    // here on
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        assert!(libc::setsid() > 0);
        assert_eq!(libc::ioctl(own.as_raw_fd(), libc::TIOCSCTTY, 0), 0);
        assert_eq!(libc::ioctl(exclusive.as_raw_fd(), libc::TIOCEXCL), 0);
    }
    let current = File::options()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .unwrap();

    let mounts = support::or_chain(namespace::enter_user_mount_namespace());
    let over = File::open(path_of(&covering)).unwrap();
    let onto = File::open(path_of(&covered)).unwrap();
    let clone = mounts.clone_tree(over.as_fd()).unwrap();
    drop(clone.move_onto(onto.as_fd()).unwrap());
    mounts.make_root_read_only().unwrap();
    support::or_chain(capabilities::drop_capabilities());

    say(report, "a file", &file);
    file.write_all(b"before").unwrap();
    writeln!(
        report,
        "its offset: {}",
        stream(0).stream_position().unwrap()
    )
    .unwrap();
    say(report, "a pipe", &File::from(OwnedFd::from(pipe)));
    say(report, "no mode to open it by", &closed);
    say(report, "set exclusive", &exclusive);
    let mut after: libc::c_int = 0;
    // SAFETY: writes one int to a live local
    let read = unsafe { libc::ioctl(exclusive.as_raw_fd(), libc::TIOCGEXCL, &raw mut after) };
    assert_eq!(read, 0);
    writeln!(report, "exclusive after: {after}").unwrap();
    say(report, "a master", &File::from(master));
    say(report, "/dev/tty", &current);
    say(report, "another terminal at its path", &covered);
    drop(hung_master);
    say(report, "hung up", &hung);
    say(report, "a terminal, as a control", &control);
}

/// Puts `file` on stdin, opens the streams again, and prints whether stdin
/// is still `file`'s own opening.
fn say(report: &mut File, what: &str, file: &File) {
    put(file, 0);
    reopen_stdio_terminals();
    let became = if shares_flags(&stream(0), file) {
        "kept"
    } else {
        "opened again"
    };
    writeln!(report, "{what}: {became}").unwrap();
}

/// Makes the number `fd`, one of the three streams, name what `file` does.
fn put(file: &File, fd: RawFd) {
    // SAFETY: both numbers are open, and the swap closes neither
    assert_eq!(unsafe { libc::dup2(file.as_raw_fd(), fd) }, fd);
}

/// The stream `fd`, one of the three, by a number of its own.
fn stream(fd: RawFd) -> File {
    // SAFETY: the three streams are open for the process's life
    let stream = unsafe { BorrowedFd::borrow_raw(fd) };
    File::from(stream.try_clone_to_owned().unwrap())
}

/// Whether `one` and `other` are one opening of a file, which a status flag
/// set by either shows on both.
fn shares_flags(one: &File, other: &File) -> bool {
    let was = flags(other);
    let before = flags(one);
    set_flags(other, was ^ libc::O_NONBLOCK);
    let shared = flags(one) != before;
    set_flags(other, was);
    shared
}

/// The status flags of `file`.
fn flags(file: &File) -> libc::c_int {
    // SAFETY: reads an open descriptor's flags
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0, "{}", std::io::Error::last_os_error());
    flags
}

/// Sets the status flags of `file`.
fn set_flags(file: &File, flags: libc::c_int) {
    // SAFETY: sets an open descriptor's flags from an integer
    let set = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags) };
    assert_eq!(set, 0, "{}", std::io::Error::last_os_error());
}

/// The path `file`'s link in `/proc` names.
fn path_of(file: &File) -> PathBuf {
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap()
}

/// How a change ended: `ok`, or its error's number.
fn answer(result: std::io::Result<()>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(error) => error
            .raw_os_error()
            .map_or_else(|| error.to_string(), |code| code.to_string()),
    }
}
