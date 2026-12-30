//! Names looked up by the helper in its box, in user, mount, network, and
//! process namespaces of this test's own: the loopback there holds a public
//! address, and `/etc/hosts`, `nsswitch.conf`, and the resolver's config are
//! this test's, so the one name server there is, [`SERVER`], answers for every
//! name asked.

use std::process::Command;

use crate::support::{Scratch, processes, stat};
use crate::{HELPER_ARG, Spoken, has_namespaces, project, shown};

/// A public address, which this namespace has.
const PUBLIC: &str = "93.184.215.14";

/// `unshare`'s flags. A process namespace too, whose every process ends with the
/// `unshare` that made it, so a case that fails leaves no server behind.
const ENTERED: [&str; 3] = ["-rmnpf", "--mount-proc", "--kill-child"];

/// Makes the namespace's network and files, starts the name server, and is
/// then the run: `sh -c <this> <binary> <files> <project> <hosts>`.
const ENTER: &str = r#"
set -e
ip link set lo up
ip addr add 93.184.215.14/32 dev lo
ip addr add fe80::53/64 dev lo nodad
mount --bind "$1/hosts" /etc/hosts
mount --bind "$1/nsswitch.conf" /etc/nsswitch.conf
mount --bind "$1/resolv.conf" "$(readlink -f /etc/resolv.conf)"
python3 -I "$1/server.py" "$1/asked" </dev/null >/dev/null &
while ! [ -e "$1/asked" ]; do sleep 0.01; done
"$0" run host "$2" "$3"
kill $!
"#;

/// A name server on UDP and TCP, at an IPv4 address and a link-local one,
/// answering for the names it lists; one that takes queries and never answers; and
/// a web server at each address, which answers with it. It makes the file it writes
/// each question to once it listens.
const SERVER: &str = r"
import socket, struct, sys, threading
PUBLIC = '93.184.215.14'
NAMES = {
    'a.test': [PUBLIC],
    'long.test': [PUBLIC],
    'private.test': ['10.0.0.5'],
    'loopback.test': ['127.0.0.1'],
    'mixed.test': ['127.0.0.1', PUBLIC],
    'localhost': [PUBLIC],
}
def answer(query, transport):
    labels, at = [], 12
    while query[at]:
        labels.append(query[at + 1:at + 1 + query[at]].decode())
        at += 1 + query[at]
    name, end = '.'.join(labels), at + 5
    kind = struct.unpack('!H', query[at + 1:at + 3])[0]
    log.write(f'{name} {kind} {transport}\n')
    def reply(flags, found):
        head = query[:2] + flags + struct.pack('!HHHH', 1, len(found), 0, 0)
        return head + query[12:end] + b''.join(
            b'\xc0\x0c\0\1\0\1\0\0\0\0\0\4' + socket.inet_aton(address) for address in found)
    if name == 'long.test' and transport == 'udp':
        return reply(b'\x83\x80', [])
    if name not in NAMES:
        return reply(b'\x81\x83', [])
    return reply(b'\x81\x80', NAMES[name] if kind == 1 else [])
def tcp(names):
    def serve():
        while True:
            stream, _ = names.accept()
            while size := stream.recv(2):
                reply = answer(stream.recv(struct.unpack('!H', size)[0]), 'tcp')
                stream.sendall(struct.pack('!H', len(reply)) + reply)
    return serve
def udp(names):
    def serve():
        while True:
            query, peer = names.recvfrom(4096)
            names.sendto(answer(query, 'udp'), peer)
    return serve
def bound(family, kind, address):
    names = socket.socket(family, kind)
    names.bind(address)
    if kind == socket.SOCK_STREAM:
        names.listen()
    return names
def web(at):
    listener = socket.create_server((at, 8000))
    def serve():
        while True:
            stream, _ = listener.accept()
            while stream.recv(100):
                pass
            stream.sendall(at.encode())
            stream.close()
    return serve
LINK = ('fe80::53', 53, 0, socket.if_nametoindex('lo'))
silent = bound(socket.AF_INET, socket.SOCK_DGRAM, ('127.0.0.3', 53))
servers = [web(PUBLIC), web('127.0.0.1')]
for family, address in [(socket.AF_INET, ('127.0.0.1', 53)), (socket.AF_INET6, LINK)]:
    servers.append(udp(bound(family, socket.SOCK_DGRAM, address)))
    servers.append(tcp(bound(family, socket.SOCK_STREAM, address)))
log = open(sys.argv[1], 'w', buffering=1)
for serve in servers:
    threading.Thread(target=serve, daemon=True).start()
threading.Event().wait()
";

/// A resolver's configs, each with what carries its questions. The helper's box
/// passes no descriptor, which glibc's way of asking two questions at once takes,
/// so each has it ask otherwise.
const CONFIGS: [(&str, &str); 4] = [
    ("nameserver 127.0.0.1\n", "udp"),
    // whose interface the kernel numbers
    ("nameserver fe80::53%lo\n", "udp"),
    ("nameserver 127.0.0.1\noptions use-vc\n", "tcp"),
    // one nothing listens at, one that never answers, and options that have to do
    // with how questions are asked. `timeout:1` gives up on the one that answers as
    // soon as on the silent one, so it's asked more often than the default twice, or
    // a machine that stalls for a few seconds fails a lookup
    (
        "nameserver 127.0.0.2\nnameserver 127.0.0.3\nnameserver 127.0.0.1\n\
         options timeout:1 attempts:4 rotate edns0 trust-ad single-request-reopen\n",
        "udp",
    ),
];

pub fn case() {
    if !can_enter() {
        assert!(
            !has_namespaces(),
            "`unshare` or `ip` failed, where a process may make namespaces"
        );
        println!("names: not run: `unshare` can't enter the namespaces here");
        return;
    }
    let files = [
        ("hosts", "127.0.0.1 localhost\n93.184.215.14 listed.test\n"),
        // services no module answers for in the box, as many desktops list
        (
            "nsswitch.conf",
            "hosts: files mdns4_minimal [NOTFOUND=return] mymachines dns\n",
        ),
        ("server.py", SERVER),
    ];
    let project = project("names");
    // every port, and one
    let one_port = "localhost,loopback.test:8000,a.test:8000";
    let runs = CONFIGS.map(|config| ("*", config));
    for (hosts, (config, transport)) in std::iter::once((one_port, CONFIGS[0])).chain(runs) {
        let files = Scratch::new("files", &files);
        std::fs::write(files.0.join("resolv.conf"), config).unwrap();
        let mut command = Command::new("unshare");
        command
            .args(ENTERED)
            .args(["sh", "-c", ENTER])
            .arg(std::env::current_exe().unwrap())
            .args([shown(&files), shown(&project), hosts]);
        let mut run = Spoken::start(command);
        assert_eq!(run.hear(), "host");
        let helper = helper_beneath(run.child.id());
        assert_no_capability(helper);
        if hosts == one_port {
            // looked up by the thread it has, there by its first answer, with room
            // for no other
            assert_eq!(run.ask("fetch localhost. 8000"), "127.0.0.1");
            let mut limit = Command::new("prlimit");
            limit.args(["--nproc=1", "--pid", &helper.to_string()]);
            assert!(limit.status().unwrap().success());
        }
        let mut fetch = |host: &str| run.ask(&format!("fetch {host} 8000"));
        assert_eq!(fetch("a.test"), PUBLIC);
        assert_eq!(fetch("loopback.test"), "127.0.0.1 is a loopback address");
        if hosts == "*" {
            assert_eq!(fetch("listed.test"), PUBLIC);
            assert_eq!(fetch("long.test"), PUBLIC);
            // the one of its addresses that may be reached
            assert_eq!(fetch("mixed.test"), PUBLIC);
            assert_eq!(fetch("private.test"), "10.0.0.5 is a private address");
            assert_eq!(fetch("localhost."), "::1 is a loopback address");
            let missing = fetch("missing.test");
            assert_eq!(
                missing,
                "failed to look up missing.test: Name or service not known"
            );
        }
        run.end();
        let asked = std::fs::read_to_string(files.0.join("asked")).unwrap();
        // both kinds of address, and by TCP what UDP has no room for
        for kind in [1, 28] {
            let question = format!("a.test {kind} {transport}\n");
            assert!(asked.contains(&question), "{config}{asked}");
            let long = asked.contains(&format!("long.test {kind} tcp\n"));
            assert_eq!(long, hosts == "*", "{config}{asked}");
        }
        assert!(!asked.contains("listed.test"), "{asked}");
        assert!(!asked.contains("localhost"), "{asked}");
    }
}

/// The pid of the one helper beneath `ancestor`.
fn helper_beneath(ancestor: u32) -> u32 {
    let is_beneath = |pid: u32| {
        std::iter::successors(Some(pid), |pid| stat(*pid)?[1].parse().ok())
            .any(|pid| pid == ancestor)
    };
    let helpers: Vec<u32> =
        processes(|pid, args| args.get(1) == Some(&HELPER_ARG.as_bytes()) && is_beneath(pid));
    let [helper] = helpers[..] else {
        panic!("{helpers:?}");
    };
    helper
}

/// `helper` has no capability, though it's started with every one of its user
/// namespace's.
fn assert_no_capability(helper: u32) {
    let status = std::fs::read_to_string(format!("/proc/{helper}/status")).unwrap();
    for set in ["CapPrm:", "CapEff:"] {
        let held = status.lines().find_map(|line| line.strip_prefix(set));
        assert_eq!(held.unwrap().trim().trim_matches('0'), "", "{set}");
    }
}

/// Whether this process may make the namespaces.
fn can_enter() -> bool {
    Command::new("unshare")
        .args(ENTERED)
        .args(["ip", "link", "set", "lo", "up"])
        .output()
        .is_ok_and(|output| output.status.success())
}
