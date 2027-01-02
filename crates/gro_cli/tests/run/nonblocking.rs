//! What a child inherits of a stdin, stdout, or stderr that something made
//! non-blocking: a blocking one, for every process that holds the open file
//! while the run goes on, non-blocking again once the run has ended, by any end
//! but a `SIGKILL`. Each stream is one end of a socket pair here, since std
//! makes no pipe non-blocking, and its flags are read from `/proc`.

use std::io::{Read as _, Write as _};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt as _;
use std::process::Stdio;
use std::time::Duration;

use super::temp_fixtures;
use crate::support::{
    self, DEADLINE, KillOnDrop, Scratch, drain, fgro_command, lines, wait_bounded, wait_until,
};

/// Linux's `O_NONBLOCK`, `libc` being no dependency of the tests.
pub const O_NONBLOCK: i32 = 0o4000;

/// What a program below begins with: `reports`, which runs a child that
/// inherits the three streams and prints whether each is non-blocking, and
/// `makes_nonblocking`, which runs one with `stdio` that makes the stream it's
/// given non-blocking and leaves it so.
const PRELUDE: &str = "import { exit } from '@fuzdev/gro/exit.ts';\n\
    import { spawn } from '@fuzdev/gro/spawn.ts';\n\
    import { stdin } from '@fuzdev/gro/stdin.ts';\n\
    const python = spawn.program('python3');\n\
    const flags = 'import fcntl, os, sys\\nget = lambda fd: fcntl.fcntl(fd, fcntl.F_GETFL)\\n';\n\
    const reports = () => python.run(['-I', '-c', `${flags}print([int(get(fd) & os.O_NONBLOCK != 0) for fd in (0, 1, 2)])`]);\n\
    const makes_nonblocking = async (fd, stdio) => {\n\
    \tconst child = await python.start(['-I', '-c', `${flags}fcntl.fcntl(${fd}, fcntl.F_SETFL, get(${fd}) | os.O_NONBLOCK)`], { stdio });\n\
    \tawait child.closed;\n\
    };\n";

/// A project of `main.js`, [`PRELUDE`] then `body`.
fn project(name: &str, body: &str) -> Scratch {
    temp_fixtures(name, &[("main.js", &format!("{PRELUDE}{body}"))])
}

/// The flags of the open file `fd` names.
fn status_flags(fd: &impl AsRawFd) -> i32 {
    let info = format!("/proc/self/fdinfo/{}", fd.as_raw_fd());
    let info = std::fs::read_to_string(info).unwrap();
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    i32::from_str_radix(flags.unwrap().trim(), 8).unwrap()
}

/// A run and its three streams, each a socket.
struct Run {
    child: KillOnDrop,
    /// This process's own handles on the open files the run was given.
    given: [UnixStream; 3],
    /// The other ends.
    peers: [UnixStream; 3],
}

impl Run {
    /// Starts `main.js` of `fixtures`, each stream non-blocking as
    /// `nonblocking` says.
    fn start(fixtures: &Scratch, nonblocking: [bool; 3]) -> Self {
        let pairs = nonblocking.map(|nonblocking| {
            let (given, peer) = UnixStream::pair().unwrap();
            given.set_nonblocking(nonblocking).unwrap();
            (given, peer)
        });
        let [stdin, stdout, stderr] = pairs;
        Self::start_on(
            fixtures,
            [stdin.0, stdout.0, stderr.0],
            [stdin.1, stdout.1, stderr.1],
        )
    }

    /// Starts `main.js` of `fixtures` on `given`, the ends of `peers`.
    fn start_on(fixtures: &Scratch, given: [UnixStream; 3], peers: [UnixStream; 3]) -> Self {
        let mut command = fgro_command(&["run", "--allow-run=python3,cat,head,true", "main.js"]);
        let handed = |stream: &UnixStream| OwnedFd::from(stream.try_clone().unwrap());
        command
            .current_dir(&fixtures.0)
            .stdin(handed(&given[0]))
            .stdout(handed(&given[1]))
            .stderr(handed(&given[2]));
        Self {
            child: KillOnDrop(command.spawn().unwrap()),
            given,
            peers,
        }
    }

    /// Whether each of its streams is non-blocking now.
    fn nonblocking(&self) -> [bool; 3] {
        self.given
            .each_ref()
            .map(|stream| status_flags(stream) & O_NONBLOCK != 0)
    }

    /// Waits, bounded, for its end, returning its code, whether each stream
    /// is non-blocking then, and its whole stdout and stderr.
    fn ended(mut self, what: &str) -> (Option<i32>, [bool; 3], String, String) {
        let [_stdin, stdout, stderr] = self.peers.each_ref().map(|peer| peer.try_clone().unwrap());
        let (stdout, stderr) = (drain(stdout), drain(stderr));
        let code = wait_bounded(what, &mut self.child).code();
        let after = self.nonblocking();
        // the last handles on the run's ends, so the peers read to their end
        drop(self.given);
        let text = |read: std::thread::JoinHandle<Vec<u8>>| {
            String::from_utf8(read.join().unwrap()).unwrap()
        };
        (code, after, text(stdout), text(stderr))
    }
}

/// A child sees each stream it inherits blocking, and once the run has ended
/// each is as it was, whether the program ran out, called `exit`, or threw.
#[test]
fn a_child_inherits_blocking_streams_which_are_set_back_as_the_run_ends() {
    for (end, code) in [("", 0), ("exit(3);\n", 3), ("throw new Error('x');\n", 1)] {
        let fixtures = project("nonblocking_ends", &format!("await reports();\n{end}"));
        for given in [
            [true; 3],
            [true, false, true],
            [false, true, false],
            [false; 3],
        ] {
            let what = format!("{end:?} {given:?}");
            let (ended, after, stdout, stderr) = Run::start(&fixtures, given).ended(&what);
            assert_eq!(stdout, "[0, 0, 0]\n", "{what}: {stderr}");
            assert_eq!((ended, after), (Some(code), given), "{what}: {stderr}");
        }
    }
}

/// A `SIGTERM`, a `SIGINT`, or a `SIGHUP` that ends the run sets them back
/// too, and a `SIGKILL`, which nothing handles, leaves them blocking.
#[test]
fn a_signal_ending_the_run_sets_the_streams_back() {
    let fixtures = project(
        "nonblocking_signals",
        "await spawn.program('cat').start([]);\nconsole.log('ready');\n",
    );
    for (signal, number, set_back) in [
        ("-TERM", 15, true),
        ("-INT", 2, true),
        ("-HUP", 1, true),
        ("-KILL", 9, false),
    ] {
        let mut run = Run::start(&fixtures, [true; 3]);
        let stdout = lines(run.peers[1].try_clone().unwrap());
        assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "ready\n");
        assert_eq!(run.nonblocking(), [false; 3], "{signal}");
        support::signal(signal, support::the_run(run.child.id()));
        let status = wait_bounded(signal, &mut run.child);
        assert!(
            status.signal() == Some(number) || status.code() == Some(128 + number),
            "{signal}: {status:?}"
        );
        assert_eq!(run.nonblocking(), [set_back; 3], "{signal}");
    }
}

/// Only what a child inherits is made blocking, and a stream a later child
/// inherits is too, while the first still runs. A child that inherits none
/// fixes nothing of what's set back: stdin, non-blocking only after one, is so
/// again as the run ends.
#[test]
fn only_an_inherited_stream_is_made_blocking() {
    let fixtures = project(
        "nonblocking_only",
        "const cat = spawn.program('cat');\n\
         await cat.out([], { stdin: new Uint8Array(1) });\n\
         console.log('none');\n\
         await stdin[Symbol.asyncIterator]().next();\n\
         await cat.start([], { stdio: ['ignore', 'ignore', 'inherit'] });\n\
         const first = await cat.start([], { stdio: ['inherit', 'ignore', 'ignore'] });\n\
         console.log('two');\n\
         await first.closed;\n",
    );
    let mut run = Run::start(&fixtures, [false, true, true]);
    let stdout = lines(run.peers[1].try_clone().unwrap());
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "none\n");
    assert_eq!(run.nonblocking(), [false, true, true]);
    run.given[0].set_nonblocking(true).unwrap();
    run.peers[0].write_all(b"x").unwrap();
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "two\n");
    assert_eq!(run.nonblocking(), [false, true, false]);
    run.peers[0].shutdown(std::net::Shutdown::Write).unwrap();
    let (code, after, _, stderr) = run.ended("the run");
    assert_eq!((code, after), (Some(0), [true; 3]), "{stderr}");
}

/// What's set back is how the streams were before the first child: one a child
/// made non-blocking is blocking for the next child and as the run ends,
/// through whichever of the three it was set, all one open file as a
/// terminal's are.
#[test]
fn a_flag_a_child_sets_is_never_set_back() {
    let fixtures = project(
        "nonblocking_child_sets",
        "await makes_nonblocking(2, ['ignore', 'ignore', 'inherit']);\nawait reports();\n",
    );
    for nonblocking in [false, true] {
        let (given, peer) = UnixStream::pair().unwrap();
        given.set_nonblocking(nonblocking).unwrap();
        let three = |stream: &UnixStream| [(); 3].map(|()| stream.try_clone().unwrap());
        let run = Run::start_on(&fixtures, three(&given), three(&peer));
        drop((given, peer));
        let (code, after, stdout, stderr) = run.ended("the run");
        // one socket, so either's reader got the line
        let shown = stdout + &stderr;
        assert!(shown.contains("[0, 0, 0]\n"), "{nonblocking}: {shown}");
        assert_eq!((code, after), (Some(0), [nonblocking; 3]), "{shown}");
    }
}

/// A stream's other flags are kept: one that appends still does, in the child
/// and once the run has ended.
#[test]
fn a_stream_s_other_flags_are_kept() {
    let fixtures = project("nonblocking_appends", "await reports();\n");
    let log = fixtures.0.join("log");
    std::fs::write(&log, "kept\n").unwrap();
    let appends = std::fs::File::options()
        .append(true)
        .custom_flags(O_NONBLOCK)
        .open(&log)
        .unwrap();
    let before = status_flags(&appends);
    assert_eq!(before & O_NONBLOCK, O_NONBLOCK);
    let mut command = fgro_command(&["run", "--allow-run=python3,cat,head,true", "main.js"]);
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(appends.try_clone().unwrap())
        .stderr(Stdio::null());
    let mut child = KillOnDrop(command.spawn().unwrap());
    assert_eq!(wait_bounded("the run", &mut child).code(), Some(0));
    assert_eq!(status_flags(&appends), before);
    let written = std::fs::read_to_string(&log).unwrap();
    assert_eq!(written, "kept\n[0, 0, 0]\n");
}

/// A child that reads before there's anything to read waits for it, and one
/// that writes more than the stream holds waits for its reader.
#[test]
fn a_child_waits_on_a_stream_that_was_nonblocking() {
    const SIZE: usize = 4 << 20;
    let fixtures = project(
        "nonblocking_waits",
        &format!(
            "console.log('ready');\n\
             const ran = await spawn.program('cat').run([]);\n\
             const wrote = await spawn.program('head').run(['-c', '{SIZE}', '/dev/zero']);\n\
             exit(ran.code + wrote.code);\n"
        ),
    );
    let mut run = Run::start(&fixtures, [true; 3]);
    let mut ready = [0; 6];
    run.peers[1].set_read_timeout(Some(DEADLINE)).unwrap();
    run.peers[1].read_exact(&mut ready).unwrap();
    wait_until("a child holds the streams", || {
        run.nonblocking() == [false; 3]
    });
    // `cat` would have read, and failed, by then
    std::thread::sleep(Duration::from_millis(500));
    run.peers[0].write_all(b"late").unwrap();
    run.peers[0].shutdown(std::net::Shutdown::Write).unwrap();
    // the stream is full well before it's read
    std::thread::sleep(Duration::from_millis(500));
    let (code, after, stdout, stderr) = run.ended("the run");
    assert_eq!((code, after), (Some(0), [true; 3]), "{stderr}");
    assert!(stdout.starts_with("late"), "{:?}", stdout.get(..20));
    assert_eq!(stdout.len(), SIZE + 4);
}

/// A `next()` waiting on a non-blocking stdin as a child makes it blocking
/// gets the bytes that come later, and one waiting then holds back no `exit`.
#[test]
fn a_pending_read_goes_on_as_a_child_makes_stdin_blocking() {
    let fixtures = project(
        "nonblocking_pending",
        "const iterator = stdin[Symbol.asyncIterator]();\n\
         const first = iterator.next();\n\
         // the read waits by then\n\
         await new Promise((resolve) => setTimeout(resolve, 300));\n\
         await spawn.program('true').run([]);\n\
         console.log('ran');\n\
         console.log(new TextDecoder().decode((await first).value));\n\
         iterator.next();\n\
         setTimeout(() => exit(3), 300);\n",
    );
    let mut run = Run::start(&fixtures, [true; 3]);
    let stdout = lines(run.peers[1].try_clone().unwrap());
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "ran\n");
    assert_eq!(run.nonblocking(), [false; 3]);
    run.peers[0].write_all(b"late").unwrap();
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "late\n");
    // its stdin is held open until it has ended
    assert_eq!(wait_bounded("the run", &mut run.child).code(), Some(3));
    assert_eq!(run.nonblocking(), [true; 3]);
}
