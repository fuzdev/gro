//! The network helper beside a run in its box, each case in processes this
//! binary is run again as: the run, which takes its steps from its one thread
//! with its helper started among them (`gro_runtime::net_helper`), and the
//! helper, which the run starts from its own file as it does in `gro`.
//!
//! - The helper's box from inside it, each call it refuses made by a process
//!   with no box first, where it works.
//! - A run in its box, in its own network and in the host's, that reaches what
//!   it was granted through the helper and nothing by itself, whose programs
//!   hold none of the helper's sockets, and whose box doesn't go up with a
//!   socket beside the helper's.
//! - The helper's life: gone once the run is killed, though a program the run
//!   started holds the run's end of the pair, and though the run sent it what it
//!   waits to close; and killed itself, its connections cut and the run going on.
//! - A run stopped and continued as it waits for its helper, and one that comes to
//!   its limit of descriptors, or whose helper does.
//! - Names looked up from inside the box, by the hosts file and by DNS over UDP
//!   and TCP, in a network with nothing in it but this test's own name server
//!   (`names.rs`), where `unshare` can make one. No lookup leaves the machine.
//! - A program's `net.fetch` from inside the box (`fetches.rs`): the cases both
//!   runtimes run, through the helper alone, and what a refused one is listed as,
//!   by `http:` and `https:`; and by the authorities of the system's own bundle,
//!   which `unshare` puts this test's in place of, where it can. Beside them, one from
//!   a run in no box, which has no helper, and what a boxed run that was given none
//!   is told.
//! - The web-platform-tests of `fetch`, by the program's `net.fetch` from inside
//!   the box, against upstream's own server on loopback (`served.rs`), which needs
//!   `python3` and the files `cargo xtask fetch-wpt` puts in `target/wpt/`.
//!
//! The binary runs without libtest's harness, whose threads would refuse the
//! box, and of libtest's flags takes `--exact <case>`.

// clippy's test allowance covers `#[test]` functions, and this binary has none
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test's setup and its failures panic"
)]

#[path = "../wpt/suite.rs"]
mod suite;
#[path = "../support/mod.rs"]
mod support;

mod attacks;
mod fetches;
mod names;
mod served;

use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::fd::{AsFd as _, AsRawFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use gro_runtime::confine::plan::{BoxFacts, BoxInputs, BoxPlan, DirFlag, GrantedFlagDir};
use gro_runtime::confine::run::{RunClosed, RunConfined, RunNetwork, probe_floor};
use gro_runtime::net_helper::testing::{Client, first_message, grants, serve_trusting};
use gro_runtime::net_helper::{Asked, HELPER_ARG, ReadyHelper, await_ready, serve, start};
use gro_runtime::net_testing::tls_server::AUTHORITY;
use gro_sys::child::Pidfd;
use gro_sys::helper::{
    control_pair, peek_message, receive_message, receive_with_fd, send, send_with_fd,
};

use support::{
    DEADLINE, KillOnDrop, Scratch, helper_of, pid_here, runs, say, signal, stat, wait_bounded,
    wait_until,
};

/// The host whose grant has a run's helper trust the authority of this test's
/// servers, and none of the system's. Nothing connects to it.
const TRUSTS_OURS: &str = "ours.test";

/// `SIGKILL`'s number, `libc` being no dependency of the tests.
const SIGKILL: i32 = 9;

/// The cases, by name.
const CASES: [(&str, fn()); 19] = [
    ("box", attacks::case),
    ("run_namespace", || run_reaches_its_grant("namespace")),
    ("run_host_network", || run_reaches_its_grant("host")),
    ("stray_socket", stray_socket),
    ("run_killed", run_killed),
    ("run_killed_stalling", run_killed_stalling),
    ("run_interrupted", run_interrupted),
    ("no_room", no_room),
    ("inherited", inherited),
    ("unread_grant", unread_grant),
    ("helper_killed", helper_killed),
    ("names", names::case),
    ("fetches", fetches::case),
    ("fetch_authorities", fetches::authorities),
    ("fetch_refusals", fetches::refusals),
    ("fetch_let_go", fetches::let_go),
    ("fetch_unboxed", fetches::unboxed),
    ("fetch_unhelped", fetches::unhelped),
    ("web_platform_tests", served::case),
];

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(HELPER_ARG.as_ref()) {
        // it's told nothing of the run's but its grant, by the pair, or no case has a
        // helper
        let env: Vec<_> = std::env::vars_os().collect();
        assert_eq!(env, [("RES_OPTIONS".into(), "single-request".into())]);
        assert_eq!(std::env::current_dir().unwrap(), Path::new("/"));
        assert_eq!(args.count(), 0);
        let asked = Asked::of_this_process().unwrap();
        // the helper is told nothing but its grant, so what it trusts is said there
        let code = if grants(&asked, TRUSTS_OURS) {
            serve_trusting(AUTHORITY.into(), asked)
        } else {
            serve(asked)
        };
        return ExitCode::from(code);
    }
    let args: Vec<String> = first
        .into_iter()
        .chain(args)
        .map(|arg| arg.into_string().unwrap())
        .collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["attacks", confined, granted, other, scratch] => attacks::attack(
            confined == "confined",
            granted.parse().unwrap(),
            other.parse().unwrap(),
            Path::new(scratch),
        ),
        ["run", network, project, hosts] => run(network, project, hosts),
        ["stray", project] => stray(project),
        ["snapshot", dir] => fetches::make_snapshot(Path::new(dir)),
        ["fetches", snapshot, project, hosts] => fetches::run(Path::new(snapshot), project, hosts),
        ["unboxed", project, hosts] => fetches::run_unboxed(project, hosts),
        ["leak", project] => leak(project),
        ["stall", project] => stall(project),
        ["wait"] => wait_for_helper(),
        ["late"] => late_helper(),
        ["serve"] => return ExitCode::from(serve(Asked::of_this_process().unwrap())),
        ["unhelped", snapshot, project] => fetches::run_unhelped(Path::new(snapshot), project),
        _ => {
            let exact = words
                .iter()
                .position(|word| *word == "--exact")
                .map(|at| words[at + 1]);
            for (name, case) in CASES {
                if exact.is_none_or(|exact| exact == name) {
                    case();
                    println!("{name} ... ok");
                }
            }
        }
    }
    ExitCode::SUCCESS
}

/// This binary, run again with `args`.
fn again(args: &[&str]) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(args);
    command
}

/// A child spoken to by lines.
struct Spoken {
    child: KillOnDrop,
    lines: Receiver<String>,
}

impl Spoken {
    fn start(mut command: Command) -> Self {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = KillOnDrop(command.spawn().unwrap());
        let lines = support::lines(child.stdout.take().unwrap());
        Self { child, lines }
    }

    fn hear(&self) -> String {
        let line = self.lines.recv_timeout(DEADLINE).unwrap();
        line.trim_end().to_owned()
    }

    /// Asks `line` and gives its answer.
    fn ask(&mut self, line: &str) -> String {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
        self.hear()
    }

    fn end(mut self) {
        drop(self.child.stdin.take());
        assert!(wait_bounded("the run", &mut self.child).success());
    }
}

/// A directory whose path fits the arguments a child is given.
fn shown(scratch: &Scratch) -> &str {
    scratch.0.to_str().unwrap()
}

fn project(name: &str) -> Scratch {
    Scratch::new(name, &[("package.json", "{}")])
}

/// The run's steps to its box, `project` its root and `hosts` its grant, in the
/// host's network or, where it may, its own.
fn confined(network: &str, project: &str, hosts: &str) -> Result<RunConfined, String> {
    let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    confine(closed, network, project, hosts)
}

fn confine(
    closed: RunClosed,
    network: &str,
    project: &str,
    hosts: &str,
) -> Result<RunConfined, String> {
    let hosts: Vec<String> = hosts.split(',').map(str::to_owned).collect();
    confine_as_is(start(closed, &hosts).unwrap(), network, project)
}

/// [`confine`]'s steps past the helper's start.
fn confine_as_is(closed: RunClosed, network: &str, project: &str) -> Result<RunConfined, String> {
    let inputs = BoxInputs {
        root: std::fs::canonicalize(project).unwrap(),
        writes_root: true,
        // the box of a run that starts no program reads only its own process there,
        // and `descriptors` starts one
        flags: vec![GrantedFlagDir {
            flag: DirFlag::Read,
            dir: "/proc".to_owned(),
            real: "/proc".into(),
        }],
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let networked = match network {
        "host" => closed.host_network().unwrap(),
        _ => closed.enter_network().unwrap(),
    };
    let prepared = networked.harden().unwrap().prepare(&plan, None).unwrap();
    let mounted = prepared.mount().unwrap();
    mounted.confine().map_err(|error| error.to_string())
}

/// The helper of a run in its box, taken once.
fn ready(confined: &mut RunConfined) -> ReadyHelper {
    let helper = confined.take_helper().unwrap();
    assert!(confined.take_helper().is_none());
    await_ready(helper).unwrap()
}

/// A run in its box, which says the network it took, then answers each line it's
/// asked in one:
///
/// - `fetch <host> <port>`: writes `ask`, and says all it reads
/// - `open <host> <port>`, then `read`: says the address, then all it reads, with
///   nothing written
/// - `fill <host> <port>`: connects until it fails, and says how
/// - `hoard <host> <port>`: takes every descriptor there's room for, connects, lets
///   them go, and says how it failed
/// - `connect <port>`: a socket of this process's own, to loopback
/// - `descriptors`: those of a program it starts
fn run(network: &str, project: &str, hosts: &str) {
    let mut confined = confined(network, project, hosts).unwrap();
    let form = match confined.network() {
        RunNetwork::Namespace => "namespace",
        _ => "host",
    };
    let client = Client::new(ready(&mut confined)).unwrap();
    say(form);
    let mut open = None;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let words: Vec<&str> = line.split(' ').collect();
        say(&match words[..] {
            ["fetch", host, port] => client.connect(host, port.parse().unwrap()).map_or_else(
                |error| error,
                |mut stream| {
                    client.write(&mut stream, b"ask").unwrap();
                    said(client.read(&mut stream))
                },
            ),
            ["open", host, port] => {
                let stream = client.connect(host, port.parse().unwrap()).unwrap();
                open.insert(stream).address.to_string()
            }
            ["read"] => said(client.read(open.as_mut().unwrap())),
            ["fill", host, port] => {
                let port = port.parse().unwrap();
                let mut held = Vec::new();
                let error = loop {
                    match client.connect(host, port) {
                        Ok(stream) => held.push(stream),
                        Err(error) => break error,
                    }
                };
                drop(held);
                error
            }
            ["hoard", host, port] => {
                let mut hoard = Vec::new();
                while let Ok(file) = std::fs::File::open("/dev/null") {
                    hoard.push(file);
                }
                // enough for none of a stream's pair, or for one end
                let (none, one) = {
                    let connect = || client.connect(host, port.parse().unwrap()).map(drop);
                    let none = connect();
                    hoard.pop();
                    (none, connect())
                };
                drop(hoard);
                assert_eq!(none, one);
                none.unwrap_err()
            }
            ["connect", port] => {
                let port: u16 = port.parse().unwrap();
                TcpStream::connect(("127.0.0.1", port))
                    .map_or_else(|error| error.to_string(), |_| "connected".to_owned())
            }
            ["descriptors"] => descriptors(),
            _ => panic!("{line}"),
        });
    }
}

/// A server's answer, or how it was cut.
fn said(read: std::io::Result<Vec<u8>>) -> String {
    match read {
        Ok(bytes) => String::from_utf8(bytes).unwrap(),
        Err(error) => format!("cut: {error}"),
    }
}

/// What each descriptor of a program this process starts names.
fn descriptors() -> String {
    let listed = Command::new("/bin/sh")
        .args(["-c", "for fd in /proc/$$/fd/*; do readlink \"$fd\"; done"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    String::from_utf8(listed.stdout).unwrap().replace('\n', " ")
}

/// A server on loopback that answers each connection that sends `ask` and ends
/// with `answer`, and its port. Its thread goes on to the test's end.
fn server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        // held, so each connection stays open until the run ends it
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut asked = Vec::new();
                let _ = stream.read_to_end(&mut asked);
                if asked == b"ask" {
                    stream.write_all(b"answer").unwrap();
                }
            });
        }
    });
    port
}

fn run_reaches_its_grant(network: &str) {
    let project = project(network);
    let (granted, other) = (server(), server());
    let hosts = format!("127.0.0.1:{granted},localhost");
    let mut run = Spoken::start(again(&["run", network, shown(&project), &hosts]));
    let form = run.hear();
    if network == "host" || has_namespaces() {
        assert_eq!(form, network);
    }
    // the helper answers for what was granted, and for nothing else
    let mut fetch = |host: &str, port: u16| run.ask(&format!("fetch {host} {port}"));
    assert_eq!(fetch("127.0.0.1", granted), "answer");
    assert_eq!(fetch("localhost", other), "answer");
    let not_granted = "the host isn't one the run was granted";
    assert_eq!(fetch("127.0.0.1", other), not_granted);
    assert_eq!(fetch("a.test", granted), not_granted);
    // the run connects to none itself, though a process with no box does
    drop(TcpStream::connect(("127.0.0.1", other)).unwrap());
    assert_ne!(run.ask(&format!("connect {other}")), "connected");
    // with a connection open, a program holds neither it nor the pair
    run.ask(&format!("open localhost {other}"));
    let descriptors = run.ask("descriptors");
    assert!(descriptors.contains("pipe:"), "{descriptors}");
    assert!(!descriptors.contains("socket:"), "{descriptors}");
    run.end();
}

/// A run with a socket of its own beside the helper's: says the socket's
/// descriptor, and the error its box doesn't go up with.
fn stray(project: &str) {
    let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    say(&socket.as_raw_fd().to_string());
    say(&confine(closed, "namespace", project, "a.test").unwrap_err());
}

fn stray_socket() {
    let project = project("stray");
    let run = Spoken::start(again(&["stray", shown(&project)]));
    let held = run.hear();
    let error = run.hear();
    let named: Vec<&str> = error
        .split(|c: char| !c.is_ascii_digit())
        .filter(|word| !word.is_empty())
        .collect();
    assert_eq!(named, [held], "{error}");
    run.end();
}

/// A run in its box that hands its end of the helper's pair to a program, says
/// the program's pid, and waits. It has no process list of its own, which would end
/// the program with it.
fn leak(project: &str) {
    let mut confined = confined("host", project, "a.test").unwrap();
    hold(confined.take_helper().unwrap().into());
}

/// Whether a process may make namespaces here, so a run has a network of its own.
fn has_namespaces() -> bool {
    support::host_namespace_probe() == "entered"
}

/// A run in its box that sends its helper a TCP socket whose close waits for bytes
/// its peer never takes, the peer sent out over stdin, a socket, to be held past
/// the run, once it's told to, and as [`leak`] from there.
fn stall(project: &str) {
    let mut confined = confined("namespace", project, "a.test").unwrap();
    let end = OwnedFd::from(confined.take_helper().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (peer, _) = listener.accept().unwrap();
    stream.set_nonblocking(true).unwrap();
    while stream.write(&[0; 4096]).is_ok() {}
    stream.set_nonblocking(false).unwrap();
    let hour = Some(Duration::from_secs(3600));
    socket2::SockRef::from(&stream).set_linger(hour).unwrap();
    say("ready");
    let _ = std::io::stdin().read(&mut [0]);
    send_with_fd(end.as_fd(), b"no request", stream.as_fd()).unwrap();
    drop(stream);
    send_with_fd(std::io::stdin().as_fd(), b"peer", peer.as_fd()).unwrap();
    drop(peer);
    hold(end);
}

/// Hands `end` to a program, says its pid, and waits.
fn hold(end: OwnedFd) {
    let mut program = Command::new("sleep")
        .arg(DEADLINE.as_secs().to_string())
        .stdin(Stdio::from(end))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    say(&program.id().to_string());
    let _ = std::io::stdin().read(&mut [0]);
    program.kill().unwrap();
    program.wait().unwrap();
}

fn kill(pid: u32) {
    signal("-KILL", pid);
}

/// The program a run started and named by the id it has there ([`hold`]), by its
/// id here and by a pidfd, both taken while the run waits, holding it, so what's
/// killed once the run is gone is that program whatever has its id.
struct Program {
    pid: u32,
    pidfd: Pidfd,
}

impl Program {
    fn of(run: &Spoken, said: &str) -> Self {
        let pid = pid_here(run.child.id(), said.parse().unwrap());
        let pidfd = Pidfd::open(pid).unwrap();
        Self { pid, pidfd }
    }

    /// Kills it, which lives on past its run.
    fn end(self) {
        assert!(runs(self.pid));
        self.pidfd.send_signal(SIGKILL).unwrap();
    }
}

/// The helper ends with a run that's killed, by the run's pidfd alone: its end
/// of the pair is still held by a program that lives on.
fn run_killed() {
    let project = project("killed");
    let mut run = Spoken::start(limited("-Sn 512", &["leak", shown(&project)]));
    let program = Program::of(&run, &run.hear());
    let helper = helper_of(run.child.id());
    // a session of its own, and no terminal, once it has got that far
    wait_until("the helper kept its session", || {
        stat(helper).is_some_and(|stat| stat[3] == helper.to_string() && stat[4] == "0")
    });
    // no other process of its user's reads it, as one reads the program, once that
    // has let go of the memory it's started with, the run's, which none reads
    wait_until("the program isn't readable", || is_readable(program.pid));
    wait_until("the helper is readable", || !is_readable(helper));
    // as many descriptors as it may have, and no memory dumped
    let limits = std::fs::read_to_string(format!("/proc/{helper}/limits")).unwrap();
    let limit = |name: &str| {
        let line = limits.lines().find_map(|line| line.strip_prefix(name));
        let mut words = line.unwrap().split_whitespace();
        [words.next().unwrap(), words.next().unwrap()]
    };
    let [soft, hard] = limit("Max open files");
    assert_eq!(soft, hard);
    assert_eq!(limit("Max core file size"), ["0", "0"]);
    run.child.kill().unwrap();
    run.child.wait().unwrap();
    wait_until("the helper outlived the run", || !runs(helper));
    program.end();
}

/// The helper ends with a run that's killed though its other thread waits to close
/// a socket the run sent.
fn run_killed_stalling() {
    if !has_namespaces() {
        println!("run_killed_stalling: not run: the box makes no TCP socket here");
        return;
    }
    let project = project("stalled");
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut command = again(&["stall", shown(&project)]);
    command.stdin(Stdio::from(OwnedFd::from(theirs)));
    let mut run = KillOnDrop(command.stdout(Stdio::piped()).spawn().unwrap());
    drop(command);
    let lines = support::lines(run.stdout.take().unwrap());
    assert_eq!(lines.recv_timeout(DEADLINE).unwrap().trim_end(), "ready");
    let helper = helper_of(run.id());
    // the last to close the socket is who waits, so the helper takes it only once
    // the run has let go of it
    signal("-STOP", helper);
    wait_until("the helper wasn't stopped", || {
        stat(helper).is_some_and(|stat| stat[0] == "T")
    });
    (&ours).write_all(b"\n").unwrap();
    // it has let go of both by now
    lines.recv_timeout(DEADLINE).unwrap();
    let (_, peer) = receive_with_fd(ours.as_fd(), &mut [0; 4]).unwrap();
    signal("-CONT", helper);
    // a message that's no request ends it, but for that wait
    std::thread::sleep(Duration::from_millis(200));
    assert!(runs(helper));
    run.kill().unwrap();
    run.wait().unwrap();
    wait_until("the helper outlived the run", || !runs(helper));
    drop(peer.unwrap());
}

/// This binary, run again with `args` under a shell's `ulimit <limit>`.
fn limited(limit: &str, args: &[&str]) -> Command {
    let mut command = Command::new("sh");
    command
        .args(["-c", &format!("ulimit {limit} && exec \"$0\" \"$@\"")])
        .arg(std::env::current_exe().unwrap())
        .args(args);
    command
}

/// A run waiting for a helper that stops it, continues it, and only then says it's
/// ready.
fn wait_for_helper() {
    let mut closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    closed = closed
        .start_helper(b"first", |control| {
            // there before anything is started that could look for it
            let mut first = [0; 5];
            assert_eq!(peek_message(control.as_fd(), &mut first).unwrap(), 5);
            assert_eq!(&first, b"first");
            let mut late = again(&["late"]);
            late.stdin(Stdio::from(control)).spawn().map(drop)
        })
        .unwrap();
    let networked = closed.host_network().unwrap();
    let inputs = BoxInputs {
        root: std::env::temp_dir().canonicalize().unwrap(),
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::read(&inputs).unwrap()).unwrap();
    let prepared = networked.harden().unwrap().prepare(&plan, None).unwrap();
    let mut confined = prepared.mount().unwrap().confine().unwrap();
    say("waiting");
    await_ready(confined.take_helper().unwrap()).unwrap();
}

/// The helper of [`wait_for_helper`], which waits to be told that it's waited for.
fn late_helper() {
    let run = std::os::unix::process::parent_id();
    let is = |state: &str| stat(run).is_some_and(|stat| stat[0] == state);
    // asleep for as long as a read is, and as nothing before it is
    let mut asleep = 0;
    wait_until("the run never waited", || {
        asleep = if is("S") { asleep + 1 } else { 0 };
        asleep > 20
    });
    signal("-STOP", run);
    wait_until("the run wasn't stopped", || is("T"));
    signal("-CONT", run);
    wait_until("the run ended", || is("S"));
    send(std::io::stdin().as_fd(), &[0]).unwrap();
}

/// A run stopped and continued as it waits, as `^Z` and `fg` do, goes on waiting.
fn run_interrupted() {
    let run = Spoken::start(again(&["wait"]));
    assert_eq!(run.hear(), "waiting");
    run.end();
}

/// A connection there's no descriptor for, in the run or in its helper, fails
/// alone: those open go on, and the next is made once there's room.
fn no_room() {
    let project = project("room");
    let port = server();
    // the helper runs out first, whose connections take more, at each of the
    // steps that take one
    for limit in 60..64 {
        let args = ["run", "namespace", shown(&project), "localhost"];
        let mut run = Spoken::start(limited(&format!("-n {limit}"), &args));
        run.hear();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let opened = listener.local_addr().unwrap().port();
        run.ask(&format!("open localhost {opened}"));
        let (mut held, _) = listener.accept().unwrap();
        for full in ["fill", "hoard"] {
            let failed = run.ask(&format!("{full} localhost {port}"));
            assert!(
                failed.starts_with(&format!("failed to connect to localhost:{port}"))
                    && failed.ends_with(": Too many open files (os error 24)"),
                "{full}: {failed}"
            );
            // asked as the helper still holds its ends of those just closed
            assert_eq!(
                run.ask(&format!("fetch localhost {port}")),
                "answer",
                "{full}"
            );
        }
        held.write_all(b"held").unwrap();
        drop(held);
        assert_eq!(run.ask("read"), "held");
        run.end();
    }
}

/// The helper closes every descriptor it inherits but its own.
fn inherited() {
    let (ours, theirs) = control_pair().unwrap();
    send(ours.as_fd(), &first_message(&["localhost"])).unwrap();
    let mut helper = Command::new("sh");
    helper
        .args(["-c", "exec \"$0\" serve 3>&1 >/dev/null"])
        .arg(std::env::current_exe().unwrap())
        .stdin(Stdio::from(theirs))
        .stdout(Stdio::piped());
    let mut helper = KillOnDrop(helper.spawn().unwrap());
    let inherited = support::lines(helper.stdout.take().unwrap());
    let ended = inherited.recv_timeout(DEADLINE).unwrap_err();
    assert_eq!(ended, std::sync::mpsc::RecvTimeoutError::Disconnected);
    let mut message = [0; 512];
    wait_until("the helper never started", || {
        receive_message(ours.as_fd(), &mut message).is_ok()
    });
    assert_eq!(message[0], 0);
    assert!(runs(helper.id()));
}

/// A grant with what is no host in it has the helper say so and end, reaching
/// nothing, though a run sends none.
fn unread_grant() {
    let (ours, theirs) = control_pair().unwrap();
    send(ours.as_fd(), &first_message(&["localhost", "a b"])).unwrap();
    let mut helper = again(&["serve"]);
    helper.stdin(Stdio::from(theirs)).stdout(Stdio::null());
    let mut helper = KillOnDrop(helper.spawn().unwrap());
    assert_eq!(wait_bounded("the helper", &mut helper).code(), Some(1));
    let mut message = [0; 512];
    let length = receive_message(ours.as_fd(), &mut message).unwrap();
    let said = String::from_utf8_lossy(&message[..length]);
    assert!(said.contains("its grant can't be read"), "{said}");
}

/// Whether this process may read `pid`'s memory, by its environment there.
fn is_readable(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/environ")).is_ok()
}

/// A run whose helper is killed has its connection cut, fails to make another,
/// and goes on.
fn helper_killed() {
    let project = project("cut");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut run = Spoken::start(again(&["run", "namespace", shown(&project), "localhost"]));
    run.hear();
    let address = run.ask(&format!("open localhost {port}"));
    assert_eq!(address, format!("127.0.0.1:{port}"));
    let (mut server, _) = listener.accept().unwrap();
    server.write_all(b"part").unwrap();
    kill(helper_of(run.child.id()));
    let ended =
        "the process that reaches the network for the run ended, so net.fetch connects no more";
    assert_eq!(run.ask("read"), format!("cut: {ended}"));
    assert_eq!(run.ask(&format!("fetch localhost {port}")), ended);
    run.end();
}
