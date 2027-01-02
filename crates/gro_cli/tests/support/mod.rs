//! What the end-to-end tests share: the fixtures, the `fgro` command, a
//! spawn bounded in time and memory, a child killed on drop, and scratch
//! directories removed on drop.

#![allow(dead_code, reason = "each test binary uses only part of this module")]
// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]
#![expect(clippy::panic, reason = "a hung child fails its test by panicking")]

use std::fmt::Write as _;
use std::fs::{File, FileTimes};
use std::io::{BufRead as _, BufReader, ErrorKind, Read, Write};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use gro_runtime::net_helper::HELPER_ARG;

/// The binary under test.
pub const FGRO: &str = env!("CARGO_BIN_EXE_fgro");

/// How long a child may run before it's killed and its test fails, generous
/// for a debug build on a loaded machine.
pub const DEADLINE: Duration = Duration::from_secs(60);

/// The `--timeout` a test passes an eval it lets run long, the
/// [`DEADLINE`] less a margin, so a hung eval is stopped by its own
/// timeout, and the test sees eval's `timeout` failure rather than the
/// harness's kill.
pub const LONG_TIMEOUT: Duration = Duration::from_secs(DEADLINE.as_secs() - 5);

/// [`LONG_TIMEOUT`] as `--timeout` takes it, in milliseconds.
pub fn long_timeout() -> String {
    LONG_TIMEOUT.as_millis().to_string()
}

/// The most resident memory a child may reach, in KiB, before it's killed
/// and its test fails: 1.5 GiB, twice the most an eval heap test's child
/// reaches, so a cap that stops holding fails its test rather than taking
/// the machine's memory.
pub const MAX_RSS_KIB: u64 = 3 << 19;

/// The reason each operation eval's `determinism: deny` refuses gives, and
/// the text after it, one per reason.
const DENY_WHY: [(&str, &str); 4] = [
    (
        "clock",
        "it reads the clock, so the value would differ from run to run; write the date or time \
         as a literal with its offset, such as new Date('2026-01-01T00:00:00Z')",
    ),
    (
        "random",
        "it is random, so the value would differ from run to run; write the value as a literal, \
         or derive it from the module's own data",
    ),
    (
        "machine",
        "it is a fact of this process or machine, so the value would differ from host to host",
    ),
    (
        "timer",
        "it schedules work on the clock, and eval has no timers; chain promise jobs instead",
    ),
];

/// The hint closing a run's hints when any of them names a grant flag to
/// add, with its newline.
pub const GRANT_FLAGS_GO: &str =
    "hint: grant flags go right after the command word, before any path or other arg\n";

/// The message of eval's refusal of `shown` for `why`, one of
/// [`DENY_WHY`]'s reasons.
pub fn deny_refusal(shown: &str, why: &str) -> String {
    let (_, text) = DENY_WHY.iter().find(|(reason, _)| *reason == why).unwrap();
    format!("{shown} is refused in eval ({why}): {text}")
}

/// What `WebAssembly.compileStreaming` and `instantiateStreaming` reject
/// with for a source that settles to anything but a response, as every
/// source in an eval does.
pub const WASM_NO_RESPONSE: &str = "The \"source\" argument must be an instance of Response or a \
     Promise resolving to Response";

/// The variable naming the defaults a priced build turns off,
/// `gro_runtime::prices`'s, read only with its feature.
pub const PRICES_OFF_ENV: &str = "GRO_PRICES_OFF";

/// The variables `gro run` decides color from, all of them, so a test sets
/// what it needs and the harness's own environment (Claude Code's
/// `CLAUDECODE`, a CI's `FORCE_COLOR`) doesn't leak in; eval reads none.
pub const COLOR_VARS: [&str; 5] = [
    "FORCE_COLOR",
    "NO_COLOR",
    "NODE_DISABLE_COLORS",
    "CLAUDECODE",
    "TERM",
];

/// The version the binary under test names: for the snapshot build, which
/// `cargo xtask build` stamps, the `version` of gro's `package.json`, read
/// here apart from the stamp; for the plain build, Cargo's.
pub fn version() -> String {
    if cfg!(feature = "snapshot") {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../package.json");
        let package: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        package["version"].as_str().unwrap().to_owned()
    } else {
        env!("CARGO_PKG_VERSION").to_owned()
    }
}

/// The fixtures directory `tests/fixtures/<kind>`.
pub fn fixtures(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(kind)
}

/// The lines of `run/web_crypto.txt`, what Node prints for
/// `run/web_crypto.js`, that gro prints otherwise, by design, with gro's:
/// `crypto` a data property of the global object, as `performance` is,
/// where Node's is an accessor; no `Crypto` or `SubtleCrypto` global; and a
/// buffer the digest refuses refused in webidl's words, where Node's are its
/// own.
const WEB_CRYPTO_DIFFERS: &[(&str, &str)] = &[
    (
        "global",
        "value:[object Crypto] writable:true enumerable:false configurable:true",
    ),
    ("constructor_globals", "undefined,undefined"),
    ("data_before_symbol_name", WEB_CRYPTO_NOT_A_BUFFER),
    ("data_before_no_name", WEB_CRYPTO_NOT_A_BUFFER),
    ("data_before_unknown", WEB_CRYPTO_NOT_A_BUFFER),
    ("string_data", WEB_CRYPTO_NOT_A_BUFFER),
    ("number_data", WEB_CRYPTO_NOT_A_BUFFER),
    ("null_data", WEB_CRYPTO_NOT_A_BUFFER),
    ("array_data", WEB_CRYPTO_NOT_A_BUFFER),
    ("shared_buffer", WEB_CRYPTO_NOT_A_BUFFER),
    (
        "shared_view",
        "rejected TypeError TypeError undefined: Failed to execute 'digest' on 'SubtleCrypto': \
         2nd argument is a view on a SharedArrayBuffer, which is not allowed",
    ),
];

/// webidl's refusal of a digest's data that is no buffer or view.
const WEB_CRYPTO_NOT_A_BUFFER: &str = "rejected TypeError TypeError ERR_INVALID_ARG_TYPE: Failed to \
                                       execute 'digest' on 'SubtleCrypto': 2nd argument is not an \
                                       ArrayBuffer or a view on one";

/// webidl's refusal of a view on a `SharedArrayBuffer`, growable or not.
const WEB_RANDOM_SHARED: &str = "threw TypeError TypeError undefined: Failed to execute \
                                 'getRandomValues' on 'Crypto': 1st argument is a view on a \
                                 SharedArrayBuffer, which is not allowed";

/// What `run/web_crypto.js` prints on gro, `gro run`'s stdout and the lines
/// eval's value holds: Node's lines, `run/web_crypto.txt`, but for
/// [`WEB_CRYPTO_DIFFERS`].
pub fn web_crypto_expected() -> Vec<String> {
    node_lines_but("web_crypto.txt", WEB_CRYPTO_DIFFERS)
}

/// The lines of `run/web_random.txt`, what Node prints for
/// `run/web_random.js`, that gro prints otherwise, by design, with gro's:
/// an argument that is no view, or a view on a `SharedArrayBuffer`, growable or not,
/// refused in webidl's words, where Node's are its own, and each member, a
/// method, no constructor, where Node's are functions that check their
/// receiver when called with `new`.
const WEB_RANDOM_DIFFERS: &[(&str, &str)] = &[
    ("undefined", WEB_RANDOM_NOT_A_VIEW),
    ("number", WEB_RANDOM_NOT_A_VIEW),
    ("array", WEB_RANDOM_NOT_A_VIEW),
    ("array_buffer", WEB_RANDOM_NOT_A_VIEW),
    ("shared_view", WEB_RANDOM_SHARED),
    ("growable_shared", WEB_RANDOM_SHARED),
    (
        "new_get_random_values",
        "threw TypeError TypeError undefined: crypto.getRandomValues is not a constructor",
    ),
    (
        "new_random_uuid",
        "threw TypeError TypeError undefined: crypto.randomUUID is not a constructor",
    ),
];

/// webidl's refusal of a `getRandomValues` argument that is no view.
const WEB_RANDOM_NOT_A_VIEW: &str = "threw TypeError TypeError ERR_INVALID_ARG_TYPE: Failed to \
                                     execute 'getRandomValues' on 'Crypto': 1st argument is not \
                                     a view on an ArrayBuffer or SharedArrayBuffer";

/// What `run/web_random.js` prints on gro: Node's lines,
/// `run/web_random.txt`, but for [`WEB_RANDOM_DIFFERS`].
pub fn web_random_expected() -> Vec<String> {
    node_lines_but("web_random.txt", WEB_RANDOM_DIFFERS)
}

/// The lines of `file` in the `run` fixtures, what Node printed, each named
/// by `differs` replaced with gro's; each of `differs` must name a line Node
/// printed.
pub fn node_lines_but(file: &str, differs: &[(&str, &str)]) -> Vec<String> {
    let node = std::fs::read_to_string(fixtures("run").join(file)).unwrap();
    let mut used = 0;
    let lines: Vec<String> = node
        .lines()
        .map(|line| {
            let (name, _) = line.split_once('=').unwrap();
            match differs.iter().find(|(differs, _)| *differs == name) {
                Some((_, gro)) => {
                    used += 1;
                    format!("{name}={gro}")
                }
                None => line.to_owned(),
            }
        })
        .collect();
    assert_eq!(used, differs.len());
    lines
}

/// The `kind` fixtures directory as a `file:` URL prefix, as error positions
/// name it ([`file_url`]).
pub fn fixtures_url(kind: &str) -> String {
    file_url(&fixtures(kind).canonicalize().unwrap())
}

/// The `kind` fixtures directory as a stack frame names it
/// ([`frame_url`]).
pub fn fixtures_frame_url(kind: &str) -> String {
    frame_url(&fixtures(kind).canonicalize().unwrap())
}

/// `argument` as gro's messages print a word of a command to run
/// (`shell_quote` in `src/print.rs`): as it is when it's not empty, doesn't
/// start with `=` or `%`, and holds only letters, digits, and `_ . / , : @ % + - =`,
/// else in single quotes, each `'` written `'\''` and each `\` written
/// `'\\'` outside them, so a hint naming a scratch path matches under any `TMPDIR`.
/// It escapes no control character, which no scratch path holds.
pub fn shell_word(argument: &str) -> String {
    let plain = !argument.is_empty()
        && !argument.starts_with(['=', '%'])
        && argument
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./,:@%+-=".contains(&byte));
    if plain {
        return argument.to_owned();
    }
    let mut quoted = String::from("'");
    for c in argument.chars() {
        match c {
            '\'' => quoted.push_str("'\\''"),
            '\\' => quoted.push_str("'\\\\'"),
            c => quoted.push(c),
        }
    }
    quoted.push('\'');
    quoted
}

/// The `file:` URL of `path`, an absolute path, percent-encoded as the
/// runtime's module URLs are, so a path holding a space, `%`, or `#` is
/// spelled as an error's message, a specifier, and `import.meta.url`
/// spell it.
pub fn file_url(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().into()
}

/// `path`, an absolute path, as a stack frame names its module: the
/// [`file_url`] percent-decoded, as `deno_core` prints a frame, which is
/// `file://` then the path as it is.
pub fn frame_url(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// `fgro` with `args`, as [`fgro_command_in`] sets it up.
pub fn fgro_command(args: &[&str]) -> Command {
    fgro_command_in(Command::new(FGRO), args)
}

/// `fgro` with `args`, run by `wrapper` (`prlimit` with its limits, a shell
/// with its script), which gets `fgro`'s path and `args` after its own
/// arguments, as [`fgro_command_in`] sets it up.
pub fn wrapped_fgro_command(mut wrapper: Command, args: &[&str]) -> Command {
    wrapper.arg(FGRO);
    fgro_command_in(wrapper, args)
}

/// `fgro` with `args`, as [`fgro_command_in`] sets it up, the first process of a
/// pid namespace, as a container's is, with the signals of [`ENDING_SIGNALS`]
/// at their defaults but for the one `ignored` names; it needs unprivileged
/// user namespaces. The first line of its stderr is the pid this process sees
/// it by ([`FirstProcess::start`] reads it), written by the shell it replaces.
/// Its code is `unshare`'s, which starts it, and a kill of `unshare` kills it.
pub fn first_process_command(ignored: Option<&str>, args: &[&str]) -> Command {
    let mut command = Command::new("env");
    command.arg("--default-signal=INT,TERM,HUP");
    if let Some(ignored) = ignored {
        command.arg(format!("--ignore-signal={ignored}"));
    }
    command
        .args(["unshare", "--user", "--map-root-user", "--pid"])
        .args(["--kill-child", "sh", "-c"])
        // `/proc` is still this process's namespace's
        .arg("read -r pid rest < /proc/self/stat; echo \"$pid\" >&2; exec \"$@\"")
        .arg("sh");
    wrapped_fgro_command(command, args)
}

/// The signals that end a run as the first process of a pid namespace, by
/// name and number, `libc` being no dependency of the tests.
pub const ENDING_SIGNALS: [(&str, i32); 3] = [("INT", 2), ("TERM", 15), ("HUP", 1)];

/// A [`first_process_command`] running, killed when dropped.
pub struct FirstProcess {
    /// `unshare`, which `fgro` is the child of.
    child: KillOnDrop,
    /// `fgro`'s pid.
    pub pid: u32,
    /// The lines it prints on stdout.
    pub stdout: Receiver<String>,
    /// The lines it prints on stderr, past its pid's.
    pub stderr: Receiver<String>,
}

impl FirstProcess {
    /// Starts `command`, its stdin a pipe held open, so a read of it waits.
    pub fn start(mut command: Command) -> Self {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = KillOnDrop(command.spawn().unwrap());
        let stdout = lines(child.stdout.take().unwrap());
        let stderr = lines(child.stderr.take().unwrap());
        let pid = stderr.recv_timeout(DEADLINE).unwrap();
        let pid = pid
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("no namespace to be first in: {pid}"));
        Self {
            child,
            pid,
            stdout,
            stderr,
        }
    }

    /// Waits, bounded, until it handles every signal of [`ENDING_SIGNALS`].
    pub fn await_handler(&self) {
        let start = Instant::now();
        while !ENDING_SIGNALS
            .iter()
            .all(|(_, number)| catches(self.pid, *number))
        {
            assert!(start.elapsed() < DEADLINE, "it handles no signal");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Sends it `signal`, by name.
    pub fn signal(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([format!("-{signal}"), self.pid.to_string()])
            .status()
            .unwrap();
        assert!(sent.success(), "{signal}");
    }

    /// Waits, bounded, for it to end, returning its code, and `None` when a
    /// signal ended it.
    pub fn code(&mut self, what: &str) -> Option<i32> {
        wait_bounded(what, &mut self.child).code()
    }
}

/// Whether the process `pid` has a handler for `signal` (`SigCgt` in its
/// `/proc` status).
pub fn catches(pid: u32, signal: i32) -> bool {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let caught = status
        .lines()
        .find_map(|line| line.strip_prefix("SigCgt:"))
        .unwrap();
    let caught = u64::from_str_radix(caught.trim(), 16).unwrap();
    caught & (1 << (signal - 1)) != 0
}

/// Adds `args` to `command`, clears every color variable, and takes a plain
/// build's way to run ([`take_unboxed`]).
fn fgro_command_in(mut command: Command, args: &[&str]) -> Command {
    for name in COLOR_VARS {
        command.env_remove(name);
    }
    command.args(args);
    take_unboxed(&mut command);
    command
}

/// The variable naming which fallbacks gro takes.
pub const GRO_FALLBACK: &str = "GRO_FALLBACK";

/// The variable that, set to `1`, has `gro run` on a build with no snapshot
/// run in no box and print no note (`gro_cli`'s `start.rs`), which only that
/// build reads.
pub const GRO_TEST_UNBOXED: &str = "GRO_TEST_UNBOXED";

/// Sets [`GRO_TEST_UNBOXED`] on `command` for a plain build, whose `gro run`
/// has no snapshot, so its box can't go up and it's otherwise refused. A
/// snapshot build's case runs in the box or is refused, never quietly in
/// none, so the variable is removed there, as it is for `gro run -A`, which
/// reads none, so a case listing the environment lists only its own.
/// [`GRO_FALLBACK`] is removed on every build.
///
/// The harness's own value of either never leaks in, and one the case sets or
/// removes itself is left as it is. [`spawn`] takes this again, after a
/// case's `env_clear`. A case about [`GRO_FALLBACK`], or about the refusal,
/// removes [`GRO_TEST_UNBOXED`] after building its command.
pub fn take_unboxed(command: &mut Command) {
    let is_named =
        |command: &Command, variable: &str| command.get_envs().any(|(name, _)| name == variable);
    if !is_named(command, GRO_FALLBACK) {
        command.env_remove(GRO_FALLBACK);
    }
    if is_named(command, GRO_TEST_UNBOXED) {
        return;
    }
    if cfg!(feature = "snapshot") || runs_unconfined(command) {
        command.env_remove(GRO_TEST_UNBOXED);
    } else {
        command.env(GRO_TEST_UNBOXED, "1");
    }
}

/// Whether `command` runs `gro run -A`: [`FGRO`], `run`, then `-A` among the
/// flags before the file, run directly or by a wrapper.
fn runs_unconfined(command: &Command) -> bool {
    let words: Vec<&std::ffi::OsStr> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .collect();
    words
        .windows(2)
        .position(|pair| pair[0] == FGRO && pair[1] == "run")
        .is_some_and(|at| {
            words[at + 2..]
                .iter()
                .take_while(|word| word.as_encoded_bytes().starts_with(b"-"))
                .any(|word| *word == "-A")
        })
}

/// Unless the case sets `XDG_STATE_HOME` to a value itself, points a boxed
/// run of [`FGRO`] (neither `run -A` nor `eval`, which need no trust, nor
/// `policy`, `trust`, or `untrust`, which read or write the store), run
/// directly or by a wrapper, at this test binary's own trust store, with
/// every directory outside its project trusted there ([`trusting`]), so no
/// case reads the machine's own store, and a case whose subject isn't this
/// machine's trust runs as an owner who trusts them would have it. Its
/// project is taken to be the nearest directory holding a `package.json`
/// at or above the working directory, and at or above `run`'s file, each
/// by its real path, both trusted.
pub fn take_trusted(command: &mut Command) {
    if command
        .get_envs()
        .any(|(name, value)| name == "XDG_STATE_HOME" && value.is_some())
        || runs_unconfined(command)
    {
        return;
    }
    let words: Vec<&std::ffi::OsStr> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .collect();
    let Some(at) = words.iter().position(|word| *word == FGRO) else {
        return;
    };
    let rest = &words[at + 1..];
    if rest.first().is_some_and(|word| {
        ["eval", "policy", "trust", "untrust"]
            .iter()
            .any(|own| *word == *own)
    }) {
        return;
    }
    let dir = command
        .get_current_dir()
        .map_or_else(|| std::env::current_dir().unwrap(), Path::to_owned);
    let file = rest
        .first()
        .filter(|word| **word == "run")
        .and_then(|_| {
            rest[1..]
                .iter()
                .find(|word| !word.as_encoded_bytes().starts_with(b"-"))
        })
        .map(|file| dir.join(file));
    let project = |start: &Path| {
        start.canonicalize().ok().and_then(|start| {
            start
                .ancestors()
                .find(|ancestor| ancestor.join("package.json").is_file())
                .map(Path::to_owned)
        })
    };
    // the working directory's project, and the file's where it's another,
    // as one inside a `node_modules` may be
    let roots: Vec<PathBuf> = std::iter::once(project(&dir))
        .chain(file.map(|file| project(&file)))
        .flatten()
        .collect();
    for root in &roots {
        trusting(command, root);
    }
    command.env("XDG_STATE_HOME", trusted_state());
}

/// Runs `command`, taking a plain build's way to run ([`take_unboxed`]),
/// with `stdin` piped to it and stdout and stderr read on threads of their
/// own while it runs, so output larger than a pipe's buffer can't block it,
/// killing it at the [`DEADLINE`] or past [`MAX_RSS_KIB`] so a run that
/// never ends or grows without bound fails its test instead of hanging the
/// suite or taking the machine's memory.
pub fn spawn(command: Command, stdin: &[u8]) -> Output {
    spawn_with_pid(command, stdin).1
}

/// Runs `command` as [`spawn`] does, returning the child's process id with
/// its output.
pub fn spawn_with_pid(command: Command, stdin: &[u8]) -> (u32, Output) {
    spawn_bounded(command, stdin, Stdio::piped())
}

/// Runs `command` as [`spawn`] does, its stdout written to `stdout`, a
/// file the caller reads after, so the output's stdout is empty.
pub fn spawn_to_file(command: Command, stdin: &[u8], stdout: File) -> Output {
    spawn_bounded(command, stdin, stdout.into()).1
}

/// Runs `command` as [`spawn`] does, its stdout to `stdout`, read to the
/// output's when piped.
fn spawn_bounded(mut command: Command, stdin: &[u8], stdout: Stdio) -> (u32, Output) {
    take_unboxed(&mut command);
    take_trusted(&mut command);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        // a test's stdin is far smaller than a pipe's buffer, so this can't
        // block
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(stdin).unwrap();
    }
    let stdout = child.stdout.take().map(drain);
    let stderr = drain(child.stderr.take().unwrap());
    let read_stdout =
        |stdout: Option<JoinHandle<Vec<u8>>>| stdout.map_or_default(|pipe| pipe.join().unwrap());
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        let rss = peak_rss_kib(child.id());
        if start.elapsed() > DEADLINE || rss > MAX_RSS_KIB {
            child.kill().unwrap();
            child.wait().unwrap();
            let (stdout, stderr) = (read_stdout(stdout), stderr.join().unwrap());
            panic!(
                "killed after {:?} at {rss} KiB resident: {command:?}\n{}\n{}",
                start.elapsed(),
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = Output {
        status,
        stdout: read_stdout(stdout),
        stderr: stderr.join().unwrap(),
    };
    (child.id(), output)
}

/// Python defining `enter_namespace(more)`, which `unshare`s a user, a network,
/// and a mount namespace, then writes their maps, with no check first, and
/// returns `None` once entered, else `refused` and the error's name, or
/// `stranded at` the map file whose write failed and the error's name. Each
/// probe of a namespace of a process's own enters it so, as the box does.
pub const ENTER_NAMESPACE: &str = r"
import ctypes, errno, os
libc = ctypes.CDLL(None, use_errno=True)
def enter_namespace(more=0):
    uid, gid = os.geteuid(), os.getegid()
    if libc.unshare(0x10000000 | 0x40000000 | 0x20000 | more) != 0:
        return 'refused ' + errno.errorcode[ctypes.get_errno()]
    for name, text in (('setgroups', 'deny'), ('uid_map', f'{uid} {uid} 1'), ('gid_map', f'{gid} {gid} 1')):
        try:
            with open(f'/proc/self/{name}', 'w') as f:
                f.write(text)
        except OSError as e:
            return f'stranded at {name} {errno.errorcode[e.errno]}'
    return None
";

/// What an `unshare` of a user, network, and mount namespace, then its maps,
/// does on this host with no check first ([`ENTER_NAMESPACE`]), in a
/// `python3` of its own, which holds this process's seccomp filters:
/// `entered`, `refused` and the error's name, or `stranded at` the map
/// file whose write failed, and the error's name.
pub fn host_namespace_probe() -> String {
    let script = format!("{ENTER_NAMESPACE}print(enter_namespace() or 'entered')\n");
    match Command::new("python3").args(["-I", "-c", &script]).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        Err(error) => format!("python3 failed to start: {error}"),
    }
}

/// The seccomp filters this process holds (`Seccomp_filters` in
/// `/proc/self/status`), which every process it starts inherits beneath
/// any of its own: none on a plain host, more inside a container or under
/// a filter a harness installs, so a child's count is pinned against it.
pub fn own_filters() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Seccomp_filters:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// Whether a run that may start a program takes a network namespace of
/// its own here: a snapshot build's box does where an `unshare` and its
/// maps succeed ([`host_namespace_probe`]), which is where the box's own
/// check lets it (`run_box` holds the two to agree), whatever refuses it (`AppArmor`, a seccomp filter, a sysctl);
/// otherwise it takes the host's network and prints [`NETWORK_NOTE`]. A
/// build with no snapshot runs in no box, and takes neither.
pub fn run_takes_a_network_namespace() -> bool {
    static ENTERED: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "snapshot") && *ENTERED.get_or_init(|| host_namespace_probe() == "entered")
}

/// Whether a run that may start a program has a process list of its own here, as a
/// snapshot build's box does where the host makes one ([`host_makes_a_process_list`]).
/// Elsewhere it sees the machine's processes and says so, and a build with no
/// snapshot runs in no box and says nothing.
pub fn run_makes_a_process_list() -> bool {
    cfg!(feature = "snapshot") && host_makes_a_process_list()
}

/// Whether a run takes a grant of `/proc` here: one in no box, as a build with no
/// snapshot's is, or one with a process list of its own to show. `case`, which needs
/// one, says it isn't run elsewhere ([`says_not_run`]).
pub fn run_takes_a_proc_grant(case: &str) -> bool {
    let takes = !cfg!(feature = "snapshot") || host_makes_a_process_list();
    if !takes {
        says_not_run(case, "this machine makes no process list");
    }
    takes
}

/// [`run_makes_a_process_list`] for `case`, which needs one and says it isn't run
/// elsewhere ([`says_not_run`]).
pub fn needs_a_process_list(case: &str) -> bool {
    let makes = run_makes_a_process_list();
    if !makes {
        says_not_run(case, "a run has no process list of its own here");
    }
    makes
}

/// Says that `case`, or a row of it, isn't run and `why`, on stderr itself: libtest
/// keeps what a passing case prints by `println!` and `eprintln!` to itself.
pub fn says_not_run(case: &str, why: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{case}: not run: {why}");
}

/// Whether a pid namespace is entered here with the others ([`ENTER_NAMESPACE`])
/// and a new `/proc` mounted in it, which a container that masks its own refuses.
pub fn host_makes_a_process_list() -> bool {
    static MADE: OnceLock<bool> = OnceLock::new();
    *MADE.get_or_init(|| {
        let script = format!(
            "{ENTER_NAMESPACE}
def make_process_list():
    failed = enter_namespace(0x20000000)
    if failed:
        return failed
    child = os.fork()
    if child == 0:
        # every mount private, then a /proc with no setuid, device, or program
        libc.mount(None, b'/', None, 0x4000 | 0x40000, None)
        made = libc.mount(b'proc', b'/proc', b'proc', 2 | 4 | 8, None) == 0
        os._exit(0 if made else ctypes.get_errno())
    status = os.waitstatus_to_exitcode(os.waitpid(child, 0)[1])
    return 'refused ' + errno.errorcode[status] if status else 'made'
print(make_process_list())
"
        );
        let output = Command::new("python3").args(["-I", "-c", &script]).output();
        output.is_ok_and(|output| output.stdout == b"made\n")
    })
}

/// The process the run is, `started` the one this process started for it: that one,
/// or where it waits outside the run's own process list, the first child of the
/// list's first process, which is its child.
pub fn the_run(started: u32) -> u32 {
    let namespaces = |pid: u32| {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        let ids = status.lines().find_map(|line| line.strip_prefix("NSpid:"));
        ids.unwrap().split_whitespace().count()
    };
    let children = |pid: u32| -> Vec<u32> {
        let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap();
        children
            .split_whitespace()
            .map(|child| child.parse().unwrap())
            .collect()
    };
    let own = namespaces(started);
    children(started)
        .into_iter()
        .find(|child| namespaces(*child) > own)
        .map_or(started, |first| children(first)[0])
}

/// The error a write beneath no directory a boxed run writes fails with, by
/// name: its own mounts' where the host gives it the namespaces, as
/// [`run_takes_a_network_namespace`] has it, else Landlock's.
pub fn write_refused_outside() -> &'static str {
    if run_takes_a_network_namespace() {
        "EROFS"
    } else {
        "EACCES"
    }
}

/// How the note starts that a run that may start a program prints where
/// the host refuses its box the namespaces, before the cause.
pub const NETWORK_NOTE: &str = "note: no namespaces here (";

/// How the note starts that it prints in that one's place where the host refuses
/// it a process list alone, before the cause.
pub const PROCESS_LIST_NOTE: &str = "note: the run has no process list of its own here (";

/// Whether `gro run` with the grant flags `flags` may start a program in
/// its box, so takes a network namespace or prints [`NETWORK_NOTE`]: one
/// granted by `--allow-run=` or `--allow-run-in=`, without `-A`, which
/// runs in no box.
pub fn run_may_start_a_program(flags: &[&str]) -> bool {
    !flags.contains(&"-A")
        && flags
            .iter()
            .any(|flag| flag.starts_with("--allow-run=") || flag.starts_with("--allow-run-in="))
}

/// `stderr`, of a run that may start a program, without the line of
/// [`NETWORK_NOTE`] or [`PROCESS_LIST_NOTE`], so what a case pins holds on a host
/// that gives the box its namespaces and on one that refuses any.
///
/// # Panics
///
/// Panics unless the one is there exactly where the box took the host's
/// network ([`run_takes_a_network_namespace`]), and the other where it has the
/// machine's processes alone ([`run_makes_a_process_list`]), once, as a whole line.
pub fn past_network_note(stderr: &str) -> String {
    const SEEN: &str =
        "so the programs it starts can read the command line of every process you can see";
    let is_network = |line: &str| {
        line.strip_prefix(NETWORK_NOTE).is_some_and(|rest| {
            rest.contains("), so the box refuses every internet socket (")
                && rest.contains("the mode and times of files the run doesn't write, and the")
                && rest.ends_with("can read the command line of every process you can see")
        })
    };
    let is_list = |line: &str| {
        line.strip_prefix(PROCESS_LIST_NOTE)
            .is_some_and(|rest| rest.contains(SEEN) && rest.ends_with("network state"))
    };
    let is_boxed = cfg!(feature = "snapshot");
    let networked = run_takes_a_network_namespace();
    let count =
        |is_note: &dyn Fn(&str) -> bool| stderr.lines().filter(|line| is_note(line)).count();
    let network = usize::from(is_boxed && !networked);
    assert_eq!(
        count(&is_network),
        network,
        "the network notes in: {stderr}"
    );
    let list = usize::from(is_boxed && networked && !run_makes_a_process_list());
    assert_eq!(count(&is_list), list, "the process list notes in: {stderr}");
    stderr
        .split_inclusive('\n')
        .filter(|line| {
            let line = line.trim_end_matches('\n');
            !is_network(line) && !is_list(line)
        })
        .collect()
}

/// Waits for `child` to exit, no longer than the [`DEADLINE`]: past it the
/// child is killed and the test fails, naming `what` it was waiting for.
pub fn wait_bounded(what: &str, child: &mut Child) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > DEADLINE {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("{what}: the child outlived {DEADLINE:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The most resident memory the process `pid`, or one of its name beneath
/// it, has reached, in KiB, as Linux reports it (`VmHWM`), or 0 when none
/// can be read: a process that runs its work in a fork of itself is as
/// large as that is, and a program it starts is another's.
pub fn peak_rss_kib(pid: u32) -> u64 {
    let field = |status: &str, field: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(field))?;
        Some(line.split_whitespace().next()?.to_owned())
    };
    let status = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/status")).ok();
    let Some(own) = status(pid) else {
        return 0;
    };
    let name = field(&own, "Name:");
    let mut peak = 0;
    let mut left = vec![(pid, own)];
    while let Some((pid, own)) = left.pop() {
        let reached = field(&own, "VmHWM:").and_then(|kib| kib.parse().ok());
        peak = peak.max(reached.unwrap_or(0));
        let beneath = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"));
        left.extend(
            beneath
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|pid| pid.parse().ok())
                .filter_map(|pid| Some((pid, status(pid)?)))
                .filter(|(_, status)| field(status, "Name:") == name),
        );
    }
    peak
}

/// The CPU time, in clock ticks, the process `pid` has spent, its threads'
/// together, from `/proc`.
pub fn cpu_ticks(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    // the fields after the command's name, which can hold spaces: the
    // state, then `utime` and `stime` as the 12th and 13th
    let fields: Vec<&str> = stat[stat.rfind(')').unwrap() + 1..]
        .split_whitespace()
        .collect();
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

/// Writes to `stream`, which is non-blocking, until it takes no more, returning
/// how many bytes, each a `.`, it took.
pub fn fill(mut stream: impl Write) -> usize {
    let mut filled = 0;
    loop {
        match stream.write(&[b'.'; 4096]) {
            Ok(written) => filled += written,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return filled,
            Err(error) => panic!("{error}"),
        }
    }
}

/// A child killed and reaped when dropped, so a test that fails while it
/// runs leaves no process behind.
#[derive(Debug)]
pub struct KillOnDrop(pub Child);

impl Deref for KillOnDrop {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        // an exited child is only reaped
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The fields of `/proc/<pid>/stat` from the state on, after the name.
pub fn stat(pid: u32) -> Option<Vec<String>> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    Some(rest.split(' ').map(str::to_owned).collect())
}

/// The pid of the one network helper beneath the process `run`.
pub fn helper_of(run: u32) -> u32 {
    let found = helpers_of(run);
    let [helper] = found[..] else {
        panic!("{found:?}");
    };
    helper
}

/// The pids of every network helper beneath the process `run`.
pub fn helpers_of(run: u32) -> Vec<u32> {
    processes(|pid, args| args.get(1) == Some(&HELPER_ARG.as_bytes()) && is_beneath(pid, run))
}

/// The processes that `is_one` of, by their pids and arguments.
pub fn processes(is_one: impl Fn(u32, &[&[u8]]) -> bool) -> Vec<u32> {
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().to_str()?.parse().ok())
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|args| {
                let args: Vec<&[u8]> = args.split(|byte| *byte == 0).collect();
                is_one(*pid, &args)
            })
        })
        .collect()
}

/// Whether `pid` is a process still running.
pub fn runs(pid: u32) -> bool {
    stat(pid).is_some_and(|stat| stat[0] != "Z" && stat[0] != "X")
}

/// Sends `pid` the signal `kill` takes as `signal`.
pub fn signal(signal: &str, pid: u32) {
    let mut kill = Command::new("kill");
    let sent = kill.args([signal, &pid.to_string()]).status();
    assert!(sent.unwrap().success());
}

/// Waits until `is_so`, failing with `what` once that has taken far longer than a
/// loaded machine does.
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    // less than the program that holds the pair's end lives for
    let limit = DEADLINE / 4;
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The lines `pipe` prints, each with its newline, read on a thread of its
/// own, so a test waits for one with `recv_timeout` and a child that never
/// prints can't hang it. The channel closes at the pipe's end.
pub fn lines(pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        loop {
            let mut line = String::new();
            if !matches!(reader.read_line(&mut line), Ok(1..)) {
                break;
            }
            // the test may have stopped waiting
            if send.send(line).is_err() {
                break;
            }
        }
    });
    receive
}

/// Reads `pipe` to its end on a thread of its own.
pub fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).unwrap();
        bytes
    })
}

/// `/tmp`, canonical, checked to be world-writable with no `package.json`
/// at or above it, so every walk up from a file under it stops there,
/// having found none.
///
/// # Panics
///
/// Panics when it isn't, which the tests that expect the walks to stop
/// there would fail on misleadingly.
fn checked_tmp() -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let temp = Path::new("/tmp").canonicalize().unwrap();
    let mode = std::fs::metadata(&temp).unwrap().permissions().mode();
    assert!(
        mode & 0o002 != 0,
        "{} isn't world-writable (mode {mode:o}), and the tests in it expect every walk up \
         from their files to stop there",
        temp.display()
    );
    let package_json = temp
        .ancestors()
        .map(|dir| dir.join("package.json"))
        .find(|package_json| package_json.exists());
    if let Some(package_json) = package_json {
        panic!(
            "{} is under a project: {} is at or above it, and the walks from the tests' files \
             would read it",
            temp.display(),
            package_json.display()
        );
    }
    temp
}

/// A fresh directory of files for one test, its path canonical, removed on
/// drop, so a test that panics leaves nothing behind. It's named for the
/// test binary, the process, and the test's `name`; one of the same name a
/// killed run left behind, under a pid since reused, is removed first. Every
/// directory it makes has the mode `0o755`, whatever the umask, so none is
/// world-writable, which would end every walk up from the files at it,
/// unless a test makes it so.
///
/// The second field is the world-writable directory
/// [`Scratch::in_system_temp`] made it in, removed with it.
#[derive(Debug)]
pub struct Scratch(pub PathBuf, Option<PathBuf>);

impl Scratch {
    /// `files`, each at its relative path, under the target's temporary
    /// directory, which no world-writable directory holds.
    pub fn new(name: &str, files: &[(&str, &str)]) -> Self {
        Self::under(Path::new(env!("CARGO_TARGET_TMPDIR")), name, files)
    }

    /// `files`, each at its relative path, in a directory beneath a
    /// world-writable one of the test's own, named for the test under the
    /// system's temporary directory and made with `/tmp`'s mode `0o1777`,
    /// whatever the umask, so every walk up from the files stops at that
    /// one ([`Scratch::walk_stop`]), having found nothing, wherever
    /// `TMPDIR` sits: in a directory that isn't world-writable, or under a
    /// project's `package.json`.
    pub fn in_system_temp(name: &str, files: &[(&str, &str)]) -> Self {
        let stop = std::env::temp_dir().join(format!(
            "gro_cli_{}_{}_{name}",
            env!("CARGO_CRATE_NAME"),
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&stop);
        std::fs::create_dir_all(&stop).unwrap();
        set_mode(&stop, 0o1777);
        let mut scratch = Self::at(&stop.join("files"), files);
        scratch.1 = Some(stop.canonicalize().unwrap());
        scratch
    }

    /// `files`, each at its relative path, under `/tmp`, whatever `TMPDIR`
    /// says, which is world-writable, so every walk up from the files stops
    /// there ([`checked_tmp`]), in a directory named `gro_<name>_<pid>`, so
    /// a test whose output holds the path keeps it short wherever it runs.
    ///
    /// # Panics
    ///
    /// Panics when `/tmp` isn't world-writable or a `package.json` is at or
    /// above it.
    pub fn in_tmp(name: &str, files: &[(&str, &str)]) -> Self {
        let dir = checked_tmp().join(format!("gro_{name}_{}", std::process::id()));
        Self::at(&dir, files)
    }

    fn under(base: &Path, name: &str, files: &[(&str, &str)]) -> Self {
        let dir = base.join(format!(
            "gro_cli_{}_{}_{name}",
            env!("CARGO_CRATE_NAME"),
            std::process::id()
        ));
        Self::at(&dir, files)
    }

    /// `files`, each at its relative path, in `dir`, made afresh.
    fn at(dir: &Path, files: &[(&str, &str)]) -> Self {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        set_mode(dir, 0o755);
        for (file, content) in files {
            let path = dir.join(file);
            for parent in path.ancestors().skip(1) {
                if parent == dir {
                    break;
                }
                std::fs::create_dir_all(parent).unwrap();
                set_mode(parent, 0o755);
            }
            std::fs::write(path, content).unwrap();
        }
        Self(dir.canonicalize().unwrap(), None)
    }

    /// The world-writable directory an [`Scratch::in_system_temp`] scratch
    /// is made in, where every walk up from its files stops.
    ///
    /// # Panics
    ///
    /// Panics for a scratch made otherwise.
    pub fn walk_stop(&self) -> &Path {
        self.1.as_deref().unwrap()
    }

    /// The directory's `file:` URL ([`file_url`]), which a module's in it
    /// extends by `/` and its relative path.
    pub fn url(&self) -> String {
        file_url(&self.0)
    }

    /// The directory as a stack frame names it ([`frame_url`]), which a
    /// module's in it extends by `/` and its relative path.
    pub fn frame_url(&self) -> String {
        frame_url(&self.0)
    }

    /// The path of `file`, relative to the directory, as a string.
    pub fn path(&self, file: &str) -> String {
        self.0.join(file).display().to_string()
    }

    /// Sets the mode of `path`, relative to the directory.
    pub fn set_mode(&self, path: &str, mode: u32) {
        set_mode(&self.0.join(path), mode);
    }

    /// Makes the file at `path`, relative to the directory, an executable
    /// no descriptor of this process has written ([`place_executable`]).
    pub fn make_executable(&self, path: &str) {
        let target = self.0.join(path);
        place_executable(&target, &target);
    }

    /// Copies `source` to `path`, relative to the directory, as an
    /// executable no descriptor of this process has written
    /// ([`place_executable`]); the directory `path` is in must exist.
    pub fn copy_executable(&self, source: &Path, path: &str) {
        place_executable(source, &self.0.join(path));
    }

    /// Sets the access and modification times of the file at `path`,
    /// relative to the directory, to `time`.
    pub fn set_times(&self, path: &str, time: SystemTime) {
        let times = FileTimes::new().set_accessed(time).set_modified(time);
        File::open(self.0.join(path))
            .unwrap()
            .set_times(times)
            .unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.1.as_ref().unwrap_or(&self.0));
    }
}

/// Sets `path`'s mode, whatever the umask.
pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Panics, naming why, unless this user's permissions are bound by the
/// modes: a fresh directory given mode `0o000` must refuse a listing. The
/// test `test` checks what a mode refuses, so it fails here rather than
/// skip, since a skip would report it green. A probe rather than a uid
/// check, so a capability that reads past modes, as root's or a
/// container's `CAP_DAC_OVERRIDE` does, fails it too.
pub fn require_modes_bind(test: &str) {
    let probe = Scratch::new(&format!("{test}_modes"), &[]);
    let shut = probe.0.join("shut");
    std::fs::create_dir(&shut).unwrap();
    set_mode(&shut, 0o000);
    let listed = std::fs::read_dir(&shut).map(drop);
    set_mode(&shut, 0o755);
    match listed {
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
        Err(error) => panic!(
            "{test}: listing {} with mode 0o000 failed otherwise than refused: {error}",
            shut.display()
        ),
        Ok(()) => panic!(
            "{test}: {} was listed with mode 0o000, so this user's permissions aren't bound by \
             the modes (root, or `CAP_DAC_OVERRIDE`), and the test checks what a mode refuses. \
             Run it as a user the modes bind",
            shut.display()
        ),
    }
}

/// Puts a copy of `source` at `target`, mode `0o755`, written by a child
/// process: `cp` makes it beside `target`, and it's renamed over `target`.
///
/// A file this process wrote can't run (`ETXTBSY`) while a spawn on a
/// sibling test thread still holds the copy of the descriptor it was
/// written through, which the spawn's child keeps until it execs; closing
/// the descriptor doesn't help, since the spawn can copy it before the
/// close. `cp` is that copy's only writer, it starts no process, and it
/// has exited when this returns, so no descriptor writes the file at
/// `target`; one written by this process, which a spawn may still hold
/// open, is no longer there.
fn place_executable(source: &Path, target: &Path) {
    let mut copy = target.as_os_str().to_owned();
    copy.push(".executable");
    let copy = PathBuf::from(copy);
    let status = Command::new("cp")
        .arg(source)
        .arg(&copy)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(
        status.success(),
        "cp {} {}: {status}",
        source.display(),
        copy.display()
    );
    set_mode(&copy, 0o755);
    std::fs::rename(&copy, target).unwrap();
}

/// Each first load of a web script swept up from the stack's limit, by its
/// fixture in `lazy_stack/`: a lazily loaded global's first use, a web
/// script's own load inside a call, or the console's first print of a `URL`; the type a use after the sweep gets;
/// and whether eval runs it (eval deletes `Blob`, `File`, `FormData`, and the
/// fetch classes).
pub const LAZY_STACK_CASES: [(&str, &str, bool); 10] = [
    ("url_pattern.js", "function", true),
    ("streams.js", "function", true),
    ("file.js", "function", false),
    ("compression.js", "function", true),
    ("blob_stream.js", "function", false),
    ("text_stream.js", "object", true),
    ("fetch_classes.js", "function", false),
    ("form_data.js", "function", false),
    ("printing.js", "string", true),
    ("response_stream.js", "function", false),
];

/// Holds what a sweep of a lazily loaded global's first use (`sweep.js`)
/// printed, `result`, and the report lines on `stderr` (the code cache's
/// report, `code_cache::testing`, which a test build's `fgro` prints with
/// its variable set): the uses nearest the limit threw the engine's
/// `RangeError`, the rest worked, nothing else failed, a use after the
/// sweep gets `later`, and each script loaded was compiled once, so no
/// load ran short and ran again.
pub fn assert_swept(case: &str, result: &serde_json::Value, stderr: &str, later: &str) {
    assert!(result["engine"].as_u64().unwrap() > 0, "{case}: {result}");
    assert!(result["worked"].as_u64().unwrap() > 0, "{case}: {result}");
    assert_eq!(result["other"], serde_json::json!([]), "{case}: {result}");
    assert_eq!(result["later"], later, "{case}: {result}");
    let prefix = gro_runtime::code_cache::testing::REPORT_PREFIX;
    let mut compiled: Vec<&str> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix(prefix))
        .filter_map(|rest| rest.trim_start().split_once(' '))
        .filter(|(what, _)| matches!(*what, "script" | "unscripted"))
        .map(|(_, specifier)| specifier)
        .collect();
    assert!(
        compiled.iter().any(|specifier| {
            specifier.starts_with("ext:deno_web/")
                || [
                    "ext:gro/fetch_classes.js",
                    "ext:gro/form_data.js",
                    "ext:gro/printing.js",
                ]
                .contains(specifier)
        }),
        "{case}: {stderr}"
    );
    let loads = compiled.len();
    compiled.sort_unstable();
    compiled.dedup();
    assert_eq!(compiled.len(), loads, "{case}: {stderr}");
}

/// The state directory of this test process's own trust store
/// (`gro_runtime::trust_store`), which a run finds by `XDG_STATE_HOME`
/// ([`trusting`]): made at its first use in the process, under the
/// system's temporary directory, in no project or checkout, a case in Gro's
/// own checkout among them, named for the test binary and the process, so
/// two processes of one binary never share one; the ones of processes gone
/// are swept then ([`sweep_gone_states`]), never a live process's.
pub fn trusted_state() -> &'static Path {
    static STATE: OnceLock<PathBuf> = OnceLock::new();
    STATE.get_or_init(|| {
        let prefix = trusted_state_prefix();
        let temp = std::env::temp_dir();
        sweep_gone_states(&temp, &prefix);
        let dir = temp.join(format!("{prefix}{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    })
}

/// What the name of this test binary's trust stores starts with,
/// before the process's id.
pub fn trusted_state_prefix() -> String {
    format!("gro_cli_{}_trusted_state_", env!("CARGO_CRATE_NAME"))
}

/// Removes from `parent` each directory named `prefix` then a process id
/// whose process is gone (no `/proc/<pid>`); one whose process runs, or
/// named otherwise, is kept.
pub fn sweep_gone_states(parent: &Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix(prefix))
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        if !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Trusts, in this test binary's own store ([`trusted_state`]), every
/// directory outside the project at `root`, a real path, that its boxed
/// runs read, as `gro trust` there does, and points `command` at
/// the store by `XDG_STATE_HOME`, so a test whose subject isn't this
/// machine's trust runs as an owner who trusts them would have it.
/// A project the box refuses, or a directory the store never trusts (one
/// holding the home directory), is left to the run to refuse.
pub fn trusting(command: &mut Command, root: &Path) {
    let state = trusted_state();
    if let Ok(roots) = gro_runtime::confine::trust::project_outside_roots(root) {
        let home = std::env::var_os("HOME");
        let store = gro_runtime::trust_store::store_dir(None, Some(state.as_os_str())).unwrap();
        let _ = gro_runtime::confine::trust::trust_roots(root, roots, home.as_deref(), &store);
    }
    command.env("XDG_STATE_HOME", state);
}

/// The checkout's `node_modules`, where Gro's peers are installed, canonical,
/// as the box's note names it.
pub fn checkout_node_modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap()
}

/// Copies the directory `from` to `to`, its files and directories, symlinks
/// followed.
pub fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if std::fs::metadata(entry.path()).unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// `text`, its runs of whitespace one space each.
pub fn unwrapped(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Prints `line` and flushes it, so the parent reads it before the child
/// waits or exits.
pub fn say(line: &str) {
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{line}").unwrap();
    stdout.flush().unwrap();
}

/// `python3` on this process's `PATH`, by its path, so a command whose
/// `PATH` a test sets still finds it.
pub fn python3() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("python3"))
        .find(|path| path.is_file())
        .unwrap()
}

/// `landlock_create_ruleset`'s call number, a call a host's own seccomp
/// filter refuses in these tests.
pub const SYS_LANDLOCK_CREATE_RULESET: u32 = 444;

/// `unshare`'s, `clone`'s, and `clone3`'s call numbers, by the
/// architecture, since a filter matches the number alone.
#[cfg(target_arch = "x86_64")]
const SYS_NAMESPACES: [u32; 3] = [272, 56, 435];
#[cfg(target_arch = "aarch64")]
const SYS_NAMESPACES: [u32; 3] = [97, 220, 435];

/// The flags of `clone` that ask for a namespace: mount, cgroup, UTS, IPC,
/// user, pid, and network.
const NAMESPACE_FLAGS: u32 =
    0x0002_0000 | 0x0200_0000 | 0x0400_0000 | 0x0800_0000 | 0x1000_0000 | 0x2000_0000 | 0x4000_0000;

/// `EPERM` and `ENOSYS`, what such a filter answers.
pub const FILTER_EPERM: u32 = 1;
pub const FILTER_ENOSYS: u32 = 38;

/// The script `python3 -I -c` runs for [`filtering_args`]: installs the
/// seccomp filter `argv[1]` holds in hex, `struct sock_filter`s, then
/// execs the rest.
const SECCOMP_FILTER: &str = r#"
import ctypes, os, sys
code = bytes.fromhex(sys.argv[1])
buffer = ctypes.create_string_buffer(code)
class Program(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
program = Program(len(code) // 8, ctypes.cast(buffer, ctypes.c_void_p))
libc = ctypes.CDLL(None, use_errno=True)
ulong = ctypes.c_ulong
assert libc.prctl(38, ulong(1), ulong(0), ulong(0), ulong(0)) == 0
assert libc.prctl(22, ulong(2), ctypes.byref(program), ulong(0), ulong(0)) == 0
os.execv(sys.argv[2], sys.argv[2:])
"#;

/// A `struct sock_filter`: its code, how many instructions a jump skips
/// when it holds and when it doesn't, and its operand.
type Instruction = (u16, u8, u8, u32);

/// Loads the 32 bits at an offset of `struct seccomp_data`: the call's
/// number at 0, and the low half of its first argument at 16.
const LOAD: u16 = 0x20;
/// Jumps where what's loaded equals the operand.
const IF_EQUAL: u16 = 0x15;
/// Jumps where what's loaded shares a bit with the operand.
const IF_ANY_BIT: u16 = 0x45;
/// Answers the call: allows it, or refuses it with the error in the low bits.
const RETURN: u16 = 0x06;
const ALLOW: u32 = 0x7fff_0000;
const REFUSE: u32 = 0x0005_0000;

/// The command line of `python3` installing `filter`, then executing the
/// program and arguments that follow.
fn filtering_args(filter: &[Instruction]) -> Vec<std::ffi::OsString> {
    let mut hex = String::new();
    for (code, holds, fails, operand) in filter {
        let mut bytes = code.to_ne_bytes().to_vec();
        bytes.extend([*holds, *fails]);
        bytes.extend(operand.to_ne_bytes());
        for byte in bytes {
            write!(hex, "{byte:02x}").unwrap();
        }
    }
    vec![
        python3().into_os_string(),
        "-I".into(),
        "-c".into(),
        SECCOMP_FILTER.into(),
        hex.into(),
    ]
}

/// `args` as a command, its program and arguments to add.
fn command_of(args: &[std::ffi::OsString]) -> Command {
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]);
    command
}

/// The command line of `python3` installing a seccomp filter that answers
/// the call numbered `call` with the error `error` and allows every other,
/// as a container runtime's profile does, then executing the program and
/// arguments that follow. For a wrapper that takes a command line.
pub fn seccomp_refusing_args(call: u32, error: u32) -> Vec<std::ffi::OsString> {
    filtering_args(&[
        (LOAD, 0, 0, 0),
        (IF_EQUAL, 0, 1, call),
        (RETURN, 0, 0, REFUSE | error),
        (RETURN, 0, 0, ALLOW),
    ])
}

/// [`seccomp_refusing_args`] as a command, its program and arguments to
/// add.
pub fn seccomp_refusing(call: u32, error: u32) -> Command {
    command_of(&seccomp_refusing_args(call, error))
}

/// [`seccomp_refusing_args`], the filter one that refuses every new
/// namespace with `EPERM`, as a container runtime's profile does: `unshare`
/// whole, `clone` where its flags ask for one, and `clone3`, whose flags no
/// filter can read, as a call the kernel lacks (`ENOSYS`), which the C
/// library answers by calling `clone`.
pub fn refusing_namespaces_args() -> Vec<std::ffi::OsString> {
    let [unshare, clone, clone3] = SYS_NAMESPACES;
    filtering_args(&[
        (LOAD, 0, 0, 0),
        (IF_EQUAL, 5, 0, unshare),
        (IF_EQUAL, 5, 0, clone3),
        (IF_EQUAL, 0, 2, clone),
        (LOAD, 0, 0, 16),
        (IF_ANY_BIT, 1, 0, NAMESPACE_FLAGS),
        (RETURN, 0, 0, ALLOW),
        (RETURN, 0, 0, REFUSE | FILTER_EPERM),
        (RETURN, 0, 0, REFUSE | FILTER_ENOSYS),
    ])
}

/// [`refusing_namespaces_args`] as a command, its program and arguments to
/// add.
pub fn refusing_namespaces() -> Command {
    command_of(&refusing_namespaces_args())
}

/// `python3` installing a seccomp filter that refuses a new pid namespace alone with
/// `EPERM`, then executing the program and arguments to add: a machine that makes a
/// run every namespace but its own process list.
pub fn refusing_a_process_list() -> Command {
    const NEW_PID: u32 = 0x2000_0000;
    let [_, clone, _] = SYS_NAMESPACES;
    command_of(&filtering_args(&[
        (LOAD, 0, 0, 0),
        (IF_EQUAL, 0, 2, clone),
        (LOAD, 0, 0, 16),
        (IF_ANY_BIT, 1, 0, NEW_PID),
        (RETURN, 0, 0, ALLOW),
        (RETURN, 0, 0, REFUSE | FILTER_EPERM),
    ]))
}

/// The `gro-` private directories in `scratch`'s temporary directory, sorted.
pub fn private_dirs(scratch: &Scratch) -> Vec<String> {
    let mut made: Vec<String> = std::fs::read_dir(scratch.0.join("tmp"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("gro-"))
        .collect();
    made.sort();
    made
}

/// A fifo a run's program opens and holds for as long as it lives, so a case
/// sees it end by the kernel closing it, as an exit or a kill of any kind
/// does. No process is named by its id, which in another pid namespace is
/// another process's, and which another may take once it's free.
///
/// A program takes it by opening it and writing a line to it, in a shell
/// `exec 3> out/a.life` then `echo >&3`, and every process it starts from
/// then on holds it too. One that goes on writing lines to it until it can't
/// ends soon after it's dropped, or this process ends, so a case that leaves
/// a program running has nothing to kill.
#[derive(Debug)]
pub struct Lifeline {
    /// This process's own hold, let go once a program has one.
    own: Option<File>,
    /// The lines written to it, ending when nothing holds it.
    lines: Receiver<String>,
}

impl Lifeline {
    /// One at `file` in `scratch`, made before the run starts.
    pub fn new(scratch: &Scratch, file: &str) -> Self {
        let path = scratch.0.join(file);
        let made = Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(made.success(), "mkfifo {}: {made}", path.display());
        // reading and writing, which waits for no other end, and neither
        // does a program's open of it then
        let own = File::options().read(true).write(true).open(&path).unwrap();
        let lines = lines(File::open(&path).unwrap());
        Self {
            own: Some(own),
            lines,
        }
    }

    /// Waits, bounded, until a program has taken it, `what`.
    pub fn await_held(&mut self, what: &str) {
        if self.own.is_none() {
            return;
        }
        let taken = self.lines.recv_timeout(DEADLINE);
        assert!(taken.is_ok(), "{what} never started");
        self.own = None;
    }

    /// Waits, bounded, until a program has taken it, `what`, then says whether
    /// any process still holds it.
    pub fn is_held(&mut self, what: &str) -> bool {
        self.await_held(what);
        loop {
            match self.lines.try_recv() {
                Ok(_) => {}
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Waits, bounded, until a program has taken it, then until every
    /// process that holds it has ended.
    pub fn await_gone(&mut self, what: &str) {
        self.await_held(what);
        let by = Instant::now() + DEADLINE / 4;
        loop {
            match self
                .lines
                .recv_timeout(by.saturating_duration_since(Instant::now()))
            {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => panic!("{what} is still running"),
            }
        }
    }
}

/// Whether `pid` is `ancestor`, or a process beneath it.
pub fn is_beneath(pid: u32, ancestor: u32) -> bool {
    std::iter::successors(Some(pid), |pid| stat(*pid)?[1].parse().ok()).any(|pid| pid == ancestor)
}

/// The process whose id is `inside` to itself, by its id here: `started`, a
/// process this one started, or one beneath it, which a pid namespace of its
/// own numbers otherwise (`NSpid`, a process's id in each namespace it's in,
/// its own last).
///
/// # Panics
///
/// Panics unless there's exactly one.
pub fn pid_here(started: u32, inside: u32) -> u32 {
    let is_inside = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/status")).is_ok_and(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("NSpid:"))
                .and_then(|ids| ids.split_whitespace().last())
                .is_some_and(|id| id == inside.to_string())
        })
    };
    let found = processes(|pid, _| is_inside(pid) && is_beneath(pid, started));
    let [pid] = found[..] else {
        panic!("{inside} beneath {started}: {found:?}");
    };
    pid
}
