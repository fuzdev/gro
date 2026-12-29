//! What the harness-off test binaries share: the dispatch between the parent
//! and its child, a child run bounded in time, and the check of a case's
//! output.

#![allow(dead_code, reason = "each test binary uses only part of this module")]
// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]
#![expect(clippy::panic, reason = "a hung child fails its test by panicking")]

use std::io::{BufRead as _, BufReader, Read};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long a child may run before it's killed and its case fails, generous
/// for a debug build on a loaded machine.
pub const DEADLINE: Duration = Duration::from_secs(60);

/// Runs `child` with its case, the argument after `child`, or empty when
/// there is none, when this binary was started as the child, else `parent`.
/// libtest's own flags (`--test-threads`, a filter) are ignored.
pub fn dispatch(parent: impl FnOnce(), child: impl FnOnce(&str)) {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("child") => child(&args.next().unwrap_or_default()),
        _ => parent(),
    }
}

/// Runs `command`, the child for `case`, bounded by the [`DEADLINE`], and
/// checks that it succeeded with `expected` as its stdout, then reports the
/// case as libtest would.
pub fn run_case(case: &str, command: Command, expected: &str) {
    let output = run_bounded(case, command);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout == expected,
        "{case}: {}\nstdout: {stdout}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    println!("test {case} ... ok");
}

/// Runs `command` with stdout and stderr read on threads of their own while
/// it runs, so output larger than a pipe's buffer can't block it, killing it
/// at the [`DEADLINE`] and failing, naming `case`, so a child that never ends
/// fails its case instead of hanging the suite.
pub fn run_bounded(case: &str, mut command: Command) -> Output {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > DEADLINE {
            child.kill().unwrap();
            child.wait().unwrap();
            // not joined: a grandchild still holding a pipe would block the
            // drains past the deadline
            panic!("{case}: killed after {:?}: {command:?}", start.elapsed());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Output {
        status,
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
    }
}

/// A child killed and reaped when it's dropped, so a case that fails before
/// its child ends leaves none: its own process, and, for one made by
/// [`KillOnDrop::group`], the process group it leads with it, while it lives.
pub struct KillOnDrop {
    /// The child.
    child: Child,
    /// Whether the group it leads is killed too.
    group: bool,
}

impl KillOnDrop {
    /// Spawns `command`, its process alone killed.
    pub fn spawn(command: &mut Command) -> Self {
        Self {
            child: command.spawn().unwrap(),
            group: false,
        }
    }

    /// Spawns `command`, which leads a process group once it runs, killed whole.
    pub fn group(command: &mut Command) -> Self {
        Self {
            child: command.spawn().unwrap(),
            group: true,
        }
    }
}

impl std::ops::Deref for KillOnDrop {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.child
    }
}

impl std::ops::DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        // one reaped already has given its id, and its group's, back
        if !matches!(self.child.try_wait(), Ok(None)) {
            return;
        }
        if self.group {
            let _ = gro_sys::kill_process_group(self.child.id());
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads the first line of `child`'s stdout, which it takes, waiting no longer
/// than the [`DEADLINE`]: past it the child is killed and `case` fails.
pub fn read_line_bounded(case: &str, child: &mut Child) -> String {
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    // the thread outlives a timeout only until the kill closes the pipe
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
        let _ = send.send(result);
    });
    if let Ok(line) = receive.recv_timeout(DEADLINE) {
        return line.unwrap();
    }
    child.kill().unwrap();
    child.wait().unwrap();
    panic!("{case}: the child reported nothing in {DEADLINE:?}");
}

/// Waits for `child` to exit, no longer than the [`DEADLINE`]: past it the
/// child is killed and `case` fails.
pub fn wait_bounded(case: &str, child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > DEADLINE {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("{case}: the child outlived {DEADLINE:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reads `pipe` to its end on a thread of its own.
fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

/// A new pty's master and its terminal, both close-on-exec, the terminal
/// not made the caller's.
#[expect(unsafe_code, reason = "opens a pty by libc's calls")]
pub fn open_pty() -> (std::os::fd::OwnedFd, std::fs::File) {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt as _;

    // SAFETY: opens a new descriptor, owned below
    let fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    assert!(fd >= 0, "{}", std::io::Error::last_os_error());
    // SAFETY: just opened, owned here alone
    let master = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut name = [0; 128];
    // SAFETY: each reads the live descriptor, `ptsname_r` writing at most
    // the live array's length
    unsafe {
        assert_eq!(libc::grantpt(master.as_raw_fd()), 0);
        assert_eq!(libc::unlockpt(master.as_raw_fd()), 0);
        assert_eq!(
            libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()),
            0
        );
    }
    // SAFETY: `ptsname_r` wrote a null-terminated name into the array
    let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
    let terminal = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(path.to_str().unwrap())
        .unwrap();
    (master, terminal)
}

/// `result`'s value, or a panic printing its error's chain of messages,
/// each cause after a `: `, so a kernel that refuses a case prints why,
/// the setting named, rather than a variant's name.
pub fn or_chain<T, E: std::error::Error>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{}", chain(&error)),
    }
}

/// `error`'s message and each cause's, joined by `: `.
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text.push_str(": ");
        text.push_str(&next.to_string());
        cause = next.source();
    }
    text
}
