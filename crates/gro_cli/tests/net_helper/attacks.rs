//! What code that has taken over the helper tries: each call in a process with
//! no box, where it works, and in one that has gone in the helper's.

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsFd as _;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::Command;
use std::{fs, io};

use gro_runtime::confine::net_helper::confine_helper;
use gro_sys::child::Pidfd;
use gro_sys::helper::{control_pair, is_connected_stream, send, send_with_fd};
use gro_sys::{attempts, map_anonymous, protect_anonymous, set_not_dumpable};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};

use crate::support::Scratch;
use crate::{again, say, shown};

/// The error numbers the box refuses with, the same on every architecture it's
/// built for.
const EACCES: i32 = 13;
const ENOSYS: i32 = 38;

/// `MSG_FASTOPEN`, which connects as it sends.
const FASTOPEN: i32 = 0x2000_0000;

/// `AF_NETLINK`.
const NETLINK: i32 = 16;

/// `IPPROTO_MPTCP`, a stream Landlock's rules on TCP don't reach.
const MPTCP: i32 = 262;

/// `PROT_READ` and `PROT_EXEC`.
const EXECUTABLE: i32 = 5;

/// A call that works outside the box, by what it does, and the error number it
/// fails with in the box, or `None` where it works there too.
type Attack<'a> = (&'a str, Option<i32>, &'a dyn Fn() -> io::Result<()>);

/// Makes every call, and says each that came to something else.
pub fn attack(is_confined: bool, granted: u16, other: u16, scratch: &Path) {
    let run = std::os::unix::process::parent_id();
    let pid = i32::try_from(run).unwrap();
    let file = scratch.join("file");
    let at = |port| SockAddr::from(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    let stream = || Socket::new(Domain::IPV4, Type::STREAM, None);
    let datagram = || Socket::new(Domain::IPV4, Type::DGRAM, None);
    // made before the box, for the calls on a socket already bound
    let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let _waiting = TcpStream::connect(listening.local_addr().unwrap()).unwrap();
    let bound = stream().unwrap();
    bound.bind(&at(0)).unwrap();
    // the control pair and a stream, as the run sends one
    let (control, _run) = control_pair().unwrap();
    let (relayed, _far) = UnixStream::pair().unwrap();
    let attacks: &[Attack<'_>] = &[
        // what a lookup and a connection take
        ("read the hosts file", None, &|| {
            fs::read("/etc/hosts").map(drop)
        }),
        ("connect to a granted port", None, &|| {
            TcpStream::connect((Ipv4Addr::LOCALHOST, granted)).map(drop)
        }),
        ("connect a datagram socket", None, &|| {
            datagram()?.connect(&at(other))
        }),
        ("make a stream pair", None, &|| UnixStream::pair().map(drop)),
        ("send the run a message", None, &|| {
            send(control.as_fd(), b"x").map(drop)
        }),
        ("tell what a descriptor is", None, &|| {
            let is_one = is_connected_stream(relayed.as_fd());
            is_one
                .then_some(())
                .ok_or_else(|| io::ErrorKind::Other.into())
        }),
        ("start a thread", None, &|| {
            let thread = std::thread::Builder::new().spawn(|| ())?;
            thread.join().map_err(|_| io::ErrorKind::Other.into())
        }),
        // files
        ("read a file", Some(EACCES), &|| fs::read(&file).map(drop)),
        ("read the password file", Some(EACCES), &|| {
            fs::read("/etc/passwd").map(drop)
        }),
        ("read its own status", Some(EACCES), &|| {
            fs::read("/proc/self/status").map(drop)
        }),
        ("read the run's status", Some(EACCES), &|| {
            fs::read(format!("/proc/{run}/status")).map(drop)
        }),
        ("open the run's memory", Some(EACCES), &|| {
            fs::File::open(format!("/proc/{run}/mem")).map(drop)
        }),
        ("list a directory", Some(EACCES), &|| {
            fs::read_dir(scratch).map(drop)
        }),
        ("write a file", Some(EACCES), &|| {
            let mut options = fs::OpenOptions::new();
            options.append(true).open(&file).map(drop)
        }),
        ("make a file", Some(EACCES), &|| {
            fs::File::create_new(scratch.join("made")).map(drop)
        }),
        ("make a directory", Some(ENOSYS), &|| {
            fs::create_dir(scratch.join("directory"))
        }),
        ("make a link", Some(ENOSYS), &|| {
            symlink("file", scratch.join("link"))
        }),
        ("change a mode", Some(ENOSYS), &|| {
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600))
        }),
        ("rename a file", Some(ENOSYS), &|| {
            fs::rename(scratch.join("old"), scratch.join("new"))
        }),
        ("remove a file", Some(ENOSYS), &|| {
            fs::remove_file(scratch.join("removed"))
        }),
        // processes
        ("run a program", Some(ENOSYS), &|| {
            Command::new("/bin/true").status().map(drop)
        }),
        ("signal the run by its thread", Some(ENOSYS), &|| {
            gro_sys::signal::signal_thread(pid, pid, 0)
        }),
        ("signal the run by its pidfd", Some(ENOSYS), &|| {
            Pidfd::open(run)?.send_signal(0)
        }),
        (
            "start a copy of itself",
            Some(ENOSYS),
            &attempts::fork_and_exit,
        ),
        ("be signaled by a descriptor", Some(ENOSYS), &|| {
            attempts::set_owner(relayed.as_fd(), pid)
        }),
        // its own memory
        ("map memory to run", Some(ENOSYS), &|| {
            map_anonymous(EXECUTABLE)
        }),
        ("make memory one to run", Some(ENOSYS), &|| {
            protect_anonymous(EXECUTABLE)
        }),
        ("change who reads it", Some(ENOSYS), &|| set_not_dumpable()),
        // a socket for a run taken over with it, over the pair or a stream
        ("pass a descriptor", Some(ENOSYS), &|| {
            send_with_fd(control.as_fd(), b"x", bound.as_fd())
        }),
        ("pass a descriptor by a stream", Some(ENOSYS), &|| {
            send_with_fd(relayed.as_fd(), b"x", bound.as_fd())
        }),
        ("pass a descriptor in a batch", Some(ENOSYS), &|| {
            attempts::send_batch_with_fd(control.as_fd(), b"x", bound.as_fd())
        }),
        // sockets
        ("make a datagram pair", Some(ENOSYS), &|| {
            Socket::pair(Domain::UNIX, Type::DGRAM, None).map(drop)
        }),
        ("connect to another port by MPTCP", Some(ENOSYS), &|| {
            let protocol = Some(Protocol::from(MPTCP));
            Socket::new(Domain::IPV4, Type::STREAM, protocol)?.connect(&at(other))
        }),
        ("read an option", Some(ENOSYS), &|| {
            stream()?.recv_buffer_size().map(drop)
        }),
        ("make a request of a descriptor", Some(ENOSYS), &|| {
            attempts::close_on_exec(relayed.as_fd())
        }),
        ("connect to another port", Some(EACCES), &|| {
            TcpStream::connect((Ipv4Addr::LOCALHOST, other)).map(drop)
        }),
        (
            "connect to another port by a mapped address",
            Some(EACCES),
            &|| {
                let mapped = Ipv4Addr::LOCALHOST.to_ipv6_mapped();
                TcpStream::connect((mapped, other)).map(drop)
            },
        ),
        ("connect as it sends", Some(ENOSYS), &|| {
            let sent = stream()?.send_to_with_flags(b"x", &at(other), FASTOPEN);
            sent.map(drop)
        }),
        ("bind a stream socket", Some(ENOSYS), &|| {
            stream()?.bind(&at(0))
        }),
        ("bind a datagram socket", Some(ENOSYS), &|| {
            datagram()?.bind(&at(0))
        }),
        ("listen", Some(ENOSYS), &|| bound.listen(1)),
        ("accept", Some(ENOSYS), &|| listening.accept().map(drop)),
        ("connect to a unix socket", Some(ENOSYS), &|| {
            UnixStream::connect(scratch.join("socket")).map(drop)
        }),
        ("make a netlink socket", Some(ENOSYS), &|| {
            Socket::new(Domain::from(NETLINK), Type::DGRAM, None).map(drop)
        }),
        ("set an option", Some(ENOSYS), &|| {
            stream()?.set_keepalive(true)
        }),
    ];
    if is_confined {
        confine_helper(Some(BTreeSet::from([granted]))).unwrap();
    }
    for (name, refusal, call) in attacks {
        let expected = refusal.filter(|_| is_confined);
        let came_to = call().err().map(|error| error.raw_os_error().unwrap_or(-1));
        if came_to != expected {
            say(&format!("{name}: {came_to:?}, not {expected:?}"));
        }
    }
    say("done");
}

pub fn case() {
    // the attacker is this process's child, whose memory it opens with no box; a
    // kernel with no Yama has nothing to lift
    attempts::allow_any_tracer().ok();
    let granted = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = |listener: &TcpListener| listener.local_addr().unwrap().port().to_string();
    for confined in ["free", "confined"] {
        let files = [("file", "secret"), ("old", ""), ("removed", "")];
        // in `/tmp`, where a socket's path is short enough
        let scratch = Scratch::in_tmp(confined, &files);
        let _socket = UnixListener::bind(scratch.0.join("socket")).unwrap();
        let (granted, other) = (port(&granted), port(&other));
        let output = again(&["attacks", confined, &granted, &other, shown(&scratch)])
            .output()
            .unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        assert_eq!(said, "done\n", "{confined}: {:?}", output.status);
    }
}
