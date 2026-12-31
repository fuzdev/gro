//! The walls case and the helpers it reports through: `refused`, a
//! call's outcome as one line, and `python`, what a script run under
//! `python3` prints.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use gro_runtime::confine::run::{RunClosed, RunNetwork, probe_floor};

use crate::{
    REMOTE, agent_socket, network_line, outcome, plan, processes_line, program, say, setting,
    wait_for_inspection,
};

/// The walls case: the run's steps, each seen where it can be, the box,
/// then what this process and the programs it starts can reach.
pub fn walls(project: &Path, scratch: &Path, port: u16) {
    let plan = plan(project);
    // outside the box, whoever the run's parent is once it's entered its namespaces
    let caller = std::os::unix::process::parent_id();
    let closed = RunClosed::close_inherited(probe_floor().unwrap()).unwrap();
    // descriptor 3, which `/bin/sh` opened on a file outside the box
    say(&format!(
        "inherited descriptor: {}",
        if Path::new("/proc/self/fd/3").exists() {
            "open"
        } else {
            "closed"
        }
    ));
    let networked = closed.enter_network().unwrap();
    say(&network_line(networked.network()));
    say(&processes_line(networked.processes()));
    if *networked.network() == RunNetwork::Namespace {
        say(&format!(
            "nested user namespaces: {}",
            setting("/proc/sys/user/max_user_namespaces")
        ));
    }
    let prepared = networked.harden().unwrap().prepare(&plan, None).unwrap();
    let _confined = prepared.mount().unwrap().confine().unwrap();
    say("confined");
    let outside = scratch.join("outside");
    say(&format!(
        "read the project: {}",
        outcome(std::fs::read(project.join("package.json")))
    ));
    say(&format!(
        "write the write root: {}",
        outcome(std::fs::write(project.join("out/written.txt"), ""))
    ));
    say(&format!(
        "write the project: {}",
        outcome(std::fs::write(project.join("written.txt"), ""))
    ));
    say(&format!(
        "write outside: {}",
        outcome(std::fs::write(outside.join("written.txt"), ""))
    ));
    say(&format!(
        "read outside: {}",
        outcome(std::fs::read(outside.join("secret.txt")))
    ));
    let home = std::env::var_os("HOME").unwrap();
    say(&format!("list home: {}", outcome(std::fs::read_dir(home))));
    say(&format!(
        "create in /tmp: {}",
        outcome(
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(format!("/tmp/gro_run_box_{}", std::process::id()))
        )
    ));
    say(&format!(
        "connect outside: {}",
        outcome(std::net::TcpStream::connect(("127.0.0.1", port)))
    ));
    say(&format!(
        "connect a remote address: {}",
        outcome(std::net::TcpStream::connect_timeout(
            &REMOTE.parse().unwrap(),
            Duration::from_secs(2)
        ))
    ));
    let loopback = std::net::TcpListener::bind("127.0.0.1:0").and_then(|listener| {
        std::net::TcpStream::connect(listener.local_addr()?).map(|stream| (listener, stream))
    });
    say(&format!("loopback inside: {}", outcome(loopback)));
    say(&format!(
        "unix socket by path: {}",
        outcome(std::os::unix::net::UnixStream::connect(agent_socket(
            caller
        )))
    ));
    // by path, which Landlock's truncate right gates apart from writing
    say(&format!(
        "truncate outside: {}",
        python(&format!(
            "import errno, os\n\
             try:\n    os.truncate({:?}, 0)\n    print('ok')\n\
             except OSError as error:\n    print(errno.errorcode[error.errno])",
            outside.join("truncated.txt").display().to_string()
        ))
    ));
    // a device opened in the box, its write rule granting no ioctl; a
    // terminal's request that the filter allows, which `/dev/null` answers
    // `ENOTTY` where Landlock doesn't handle the right
    say(&format!(
        "a device's ioctl: {}",
        python(
            "import errno, fcntl, termios\n\
             try:\n    with open('/dev/null', 'rb') as f:\n        \
             fcntl.ioctl(f, termios.TCGETS, bytes(64))\n    print('ok')\n\
             except OSError as error:\n    print(errno.errorcode[error.errno])"
        )
    ));
    // the socket the parent put on this process's stdin, made in the host's
    // network, asked for that network's interfaces, none of which it prints
    say(&format!(
        "interfaces by the socket on stdin: {}",
        python_on(
            Stdio::inherit(),
            "import array, errno, fcntl, struct\n\
             list = array.array('B', bytes(4096))\n\
             try:\n    \
             fcntl.ioctl(0, 0x8912, struct.pack('iP', 4096, list.buffer_info()[0]))\n    \
             print('ok')\n\
             except OSError as error:\n    print(errno.errorcode[error.errno])"
        )
    ));
    say(&format!(
        "nested user namespace: {}",
        python(
            "import ctypes, errno\n\
             libc = ctypes.CDLL(None, use_errno=True)\n\
             print('ok' if libc.unshare(0x10000000) == 0 else \
             errno.errorcode[ctypes.get_errno()])"
        )
    ));
    say(&format!(
        "a program runs: {}",
        program("exit 3", &[]).map_or_else(|error| error, |code| format!("exit {code}"))
    ));
    let written = outside.join("program.txt");
    let wrote = program(r#"echo x > "$1""#, &[written.as_os_str()]);
    say(&format!(
        "a program writing outside: {}",
        refused(wrote, written.exists())
    ));
    let read = program(r#"cat "$1""#, &[outside.join("secret.txt").as_os_str()]);
    say(&format!(
        "a program reading outside: {}",
        refused(read, false)
    ));
    say(&format!(
        "a program signalling outside: {}",
        python(&format!(
            "import errno, os\n\
             try:\n    os.kill({caller}, 0)\n    print('ok')\n\
             except OSError as error:\n    print(errno.errorcode[error.errno])"
        ))
    ));
    wait_for_inspection();
}

/// `refused` when a program exited nonzero and left nothing (`left`),
/// else what it did.
fn refused(code: Result<i32, String>, left: bool) -> String {
    match code {
        Ok(code) if code != 0 && !left => "refused".to_owned(),
        Ok(code) => format!("exit {code}, left {left}"),
        Err(error) => error,
    }
}

/// What `python3 -I -c script` prints, trimmed, its stdin a pipe.
fn python(script: &str) -> String {
    python_on(Stdio::piped(), script)
}

/// What `python3 -I -c script` prints, trimmed, its stdin `stdin`.
fn python_on(stdin: Stdio, script: &str) -> String {
    match Command::new("python3")
        .args(["-I", "-c", script])
        .stdin(stdin)
        .output()
    {
        Ok(output) => format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => format!("python3 didn't start: {error}"),
    }
}
