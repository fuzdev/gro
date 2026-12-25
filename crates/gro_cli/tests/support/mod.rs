//! What the end-to-end tests share: the fixtures, the `fgro` command, a
//! spawn bounded in time and memory, a child killed on drop, and scratch
//! directories removed on drop.

#![allow(dead_code, reason = "each test binary uses only part of this module")]
// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]
#![expect(clippy::panic, reason = "a hung child fails its test by panicking")]

use std::fs::{File, FileTimes};
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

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
/// with, in a run and in an eval with `--jit`: the message of the
/// `TypeError` the bootstrap's streaming handler aborts the compile with.
pub const WASM_STREAMING_REFUSAL: &str = "WebAssembly.compileStreaming() and \
     instantiateStreaming() need a Response, which isn't a global yet; compile the module's \
     bytes with WebAssembly.compile() or WebAssembly.instantiate()";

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
fn node_lines_but(file: &str, differs: &[(&str, &str)]) -> Vec<String> {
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

/// Adds `args` to `command`, clears every color variable, and takes the
/// build's fallback ([`take_build_fallback`]).
fn fgro_command_in(mut command: Command, args: &[&str]) -> Command {
    for name in COLOR_VARS {
        command.env_remove(name);
    }
    command.args(args);
    take_build_fallback(&mut command);
    command
}

/// The variable naming which fallbacks gro takes.
pub const GRO_FALLBACK: &str = "GRO_FALLBACK";

/// Sets `GRO_FALLBACK` on `command` as the build's cases take it, unless the
/// case sets or removes the variable itself, so the harness's own never
/// leaks in: a plain build's `gro run` has no snapshot, so its box can't go
/// up, a fallback refused by default, and a case there takes it,
/// `GRO_FALLBACK=all`, running in no box after the note [`spawn`] strips
/// ([`unboxed_note`]); a snapshot build's case runs in the box or is
/// refused, never quietly in none, so the variable is removed, as it is for
/// `gro run -A`, which reads none, so a case listing the environment lists
/// only its own. [`spawn`] takes it again, after a case's `env_clear`; a
/// case about the refusal removes the variable, after building its command.
pub fn take_build_fallback(command: &mut Command) {
    if command.get_envs().any(|(name, _)| name == GRO_FALLBACK) {
        return;
    }
    if cfg!(feature = "snapshot") || runs_unconfined(command) {
        command.env_remove(GRO_FALLBACK);
    } else {
        command.env(GRO_FALLBACK, "all");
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

/// Runs `command`, taking the build's fallback ([`take_build_fallback`]),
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
    take_build_fallback(&mut command);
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
        stderr: without_unboxed_note(stderr.join().unwrap()),
    };
    (child.id(), output)
}

/// The note a plain build's `gro run` prints first on stderr before it
/// runs in no kernel box, its programs' clause aside, which `run_boxed.rs`
/// holds it to.
pub fn unboxed_note() -> String {
    format!(
        "note: {} run runs in no kernel box, since this build has no startup snapshot (cargo \
         xtask build makes one), so only the runtime's own checks hold its grants",
        gro_runtime::BINARY_NAME
    )
}

/// Python defining `enter_namespace()`, which `unshare`s a user, a network,
/// and a mount namespace, then writes their maps, with no check first, and
/// returns `None` once entered, else `refused` and the error's name, or
/// `stranded at` the map file whose write failed and the error's name. Each
/// probe of a namespace of a process's own enters it so, as the box does.
pub const ENTER_NAMESPACE: &str = r"
import ctypes, errno, os
def enter_namespace():
    libc = ctypes.CDLL(None, use_errno=True)
    uid, gid = os.geteuid(), os.getegid()
    if libc.unshare(0x10000000 | 0x40000000 | 0x20000) != 0:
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
/// [`NETWORK_NOTE`], so what a case pins holds on a host that gives the
/// box a network namespace and on one that refuses it.
///
/// # Panics
///
/// Panics unless the note is there exactly where the box took the host's
/// network ([`run_takes_a_network_namespace`]), once, as a whole line.
pub fn past_network_note(stderr: &str) -> String {
    let is_note = |line: &str| {
        line.strip_prefix(NETWORK_NOTE).is_some_and(|rest| {
            rest.contains("), so the box refuses every internet socket (")
                && rest.ends_with("the mode and times of files the run doesn't write")
        })
    };
    let notes = stderr.lines().filter(|line| is_note(line)).count();
    let expected = usize::from(cfg!(feature = "snapshot") && !run_takes_a_network_namespace());
    assert_eq!(notes, expected, "the network notes in: {stderr}");
    stderr
        .split_inclusive('\n')
        .filter(|line| !is_note(line.trim_end_matches('\n')))
        .collect()
}

/// `stderr`, for a build with no snapshot, without the first line that
/// is [`unboxed_note`], with or without its programs' clause, ended by a
/// line feed or, on a terminal, a carriage return and one, so a case reads
/// what the run printed in either build; as it is for the snapshot build,
/// which prints none.
pub fn without_unboxed_note(stderr: Vec<u8>) -> Vec<u8> {
    if cfg!(feature = "snapshot") {
        return stderr;
    }
    let note = unboxed_note();
    let spawning = format!(
        "{note}, and the programs it starts run in no box of their own, writing wherever you can"
    );
    let mut start = 0;
    for line in stderr.split_inclusive(|byte| *byte == b'\n') {
        let end = start + line.len();
        let bare = line.strip_suffix(b"\n").unwrap_or(line);
        let bare = bare.strip_suffix(b"\r").unwrap_or(bare);
        if bare == note.as_bytes() || bare == spawning.as_bytes() {
            let mut kept = stderr[..start].to_vec();
            kept.extend_from_slice(&stderr[end..]);
            return kept;
        }
        start = end;
    }
    stderr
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

/// The most resident memory the process `pid` has reached, in KiB, as
/// Linux reports it (`VmHWM`), or 0 when it can't be read.
fn peak_rss_kib(pid: u32) -> u64 {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
            line.split_whitespace().nth(1)?.parse().ok()
        })
        .unwrap_or(0)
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

/// The lines `pipe` prints, each with its newline, read on a thread of its
/// own, so a test waits for one with `recv_timeout` and a child that never
/// prints can't hang it, a plain build's note left out
/// ([`without_unboxed_note`]). The channel closes at the pipe's end.
pub fn lines(pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut first = true;
        loop {
            let mut line = String::new();
            if !matches!(reader.read_line(&mut line), Ok(1..)) {
                break;
            }
            // a plain build's note, which a run in its box doesn't print
            if std::mem::take(&mut first)
                && without_unboxed_note(line.clone().into_bytes()).is_empty()
            {
                continue;
            }
            // the test may have stopped waiting
            if send.send(line).is_err() {
                break;
            }
        }
    });
    receive
}

/// Reads `pipe` to its end on a thread of its own, without a plain
/// build's note ([`without_unboxed_note`]).
pub fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).unwrap();
        without_unboxed_note(bytes)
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
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {}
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
/// fixture in `lazy_stack/`: a lazily loaded global's first use, or a web
/// script's own load inside a call; the type a use after the sweep gets;
/// and whether eval runs it (eval deletes `Blob` and `File`).
pub const LAZY_STACK_CASES: [(&str, &str, bool); 7] = [
    ("url_pattern.js", "function", true),
    ("streams.js", "function", true),
    ("file.js", "function", false),
    ("compression.js", "function", true),
    ("transfer.js", "object", true),
    ("blob_stream.js", "function", false),
    ("text_stream.js", "object", true),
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
        compiled
            .iter()
            .any(|specifier| specifier.starts_with("ext:deno_web/")),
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

/// `unshare`'s and `landlock_create_ruleset`'s call numbers, the calls a
/// host's own seccomp filter refuses in these tests, by the architecture,
/// since the filter matches the number alone.
#[cfg(target_arch = "x86_64")]
pub const SYS_UNSHARE: u32 = 272;
#[cfg(target_arch = "aarch64")]
pub const SYS_UNSHARE: u32 = 97;
pub const SYS_LANDLOCK_CREATE_RULESET: u32 = 444;

/// `EPERM` and `ENOSYS`, what such a filter answers.
pub const FILTER_EPERM: u32 = 1;
pub const FILTER_ENOSYS: u32 = 38;

/// The script `python3 -I -c` runs for [`seccomp_refusing_args`]: installs
/// a seccomp filter answering the call `argv[1]` numbers with the error
/// `argv[2]` numbers and allowing every other call, then execs the rest.
/// The filter is `struct sock_filter`s: load the call number, the refused
/// one's returns the error, any other is allowed.
const SECCOMP_REFUSING: &str = r#"
import ctypes, os, struct, sys
number, error = int(sys.argv[1]), int(sys.argv[2])
code = struct.pack("HBBI", 0x20, 0, 0, 0)
code += struct.pack("HBBI", 0x15, 0, 1, number)
code += struct.pack("HBBI", 0x06, 0, 0, 0x00050000 | error)
code += struct.pack("HBBI", 0x06, 0, 0, 0x7fff0000)
buffer = ctypes.create_string_buffer(code)
class Program(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
program = Program(4, ctypes.cast(buffer, ctypes.c_void_p))
libc = ctypes.CDLL(None, use_errno=True)
ulong = ctypes.c_ulong
assert libc.prctl(38, ulong(1), ulong(0), ulong(0), ulong(0)) == 0
assert libc.prctl(22, ulong(2), ctypes.byref(program), ulong(0), ulong(0)) == 0
os.execv(sys.argv[3], sys.argv[3:])
"#;

/// The command line of `python3` installing a seccomp filter that answers
/// the call numbered `call` with the error `error` and allows every other,
/// as a container runtime's profile does, then executing the program and
/// arguments that follow. For a wrapper that takes a command line; the
/// filter is one call only, so a test that filters on a call's arguments
/// writes its own.
pub fn seccomp_refusing_args(call: u32, error: u32) -> Vec<std::ffi::OsString> {
    vec![
        python3().into_os_string(),
        "-I".into(),
        "-c".into(),
        SECCOMP_REFUSING.into(),
        call.to_string().into(),
        error.to_string().into(),
    ]
}

/// [`seccomp_refusing_args`] as a command, its program and arguments to
/// add.
pub fn seccomp_refusing(call: u32, error: u32) -> Command {
    let args = seccomp_refusing_args(call, error);
    let mut command = Command::new(&args[0]);
    command.args(&args[1..]);
    command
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
