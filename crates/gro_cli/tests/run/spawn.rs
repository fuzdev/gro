//! A spawned child's life past its call, with real processes, each wait
//! bounded: what the run kills when it ends, by `exit`, an uncaught throw,
//! or a signal, what a call kills at the drain bound, past its cap, and
//! after a timeout's grace, what a call's `signal` stops, keeps, and holds,
//! the pin's checks at launch, the working
//! directory a call names, a real `git`, `stdin` data in a view of a
//! detached buffer refused before a launch, a herd of children up to the
//! signal handler's cap, and the descriptors a finished started child lets
//! go. Each child the run must kill takes a [`Lifeline`], and the test
//! waits, bounded, for its end.

use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::{run_with, temp_fixtures};
use crate::support::{
    self, KillOnDrop, Lifeline, Scratch, fgro_command, run_takes_a_proc_grant, spawn,
};

/// How long the children a case waits for may take to run, and one to write
/// what it got.
const BOUND: Duration = Duration::from_secs(10);

/// The signals a test sends, by Linux's numbers, `libc` being no
/// dependency of the tests.
const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

/// The lifelines of the two children [`ENDINGS`] and [`STARTED_ENDINGS`]
/// start, the one that leads a group of its own, then the one in the run's.
fn ending_lifelines(fixtures: &Scratch) -> [Lifeline; 2] {
    ["out/grouped.life", "out/shared.life"].map(|file| Lifeline::new(fixtures, file))
}

/// Defines `goes_on`, which a program calls last: it prints what it's given
/// as a line of JSON, then goes on until there's a file `end`
/// ([`GoingOn`]).
const GOES_ON: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const goes_on = async (shown) => {
\tconsole.log(JSON.stringify(shown));
\twhile (!(await fs.project.exists('end'))) await new Promise((resolve) => setTimeout(resolve, 5));
};
";

/// A run whose program has called `goes_on` ([`GOES_ON`]), so what ends
/// among its children until [`GoingOn::end`] is ended by a call of its, not
/// by the run's end.
struct GoingOn {
    run: KillOnDrop,
    stderr: std::thread::JoinHandle<Vec<u8>>,
    /// The file the program waits for.
    end: std::path::PathBuf,
}

impl GoingOn {
    /// Starts `gro run` with `flags` of `main.js` in `fixtures`, returning
    /// it with what its program printed.
    #[expect(
        clippy::panic,
        reason = "a run whose program prints nothing fails its test by panicking"
    )]
    fn start(fixtures: &Scratch, flags: &[&str]) -> (Self, serde_json::Value) {
        let mut command = fgro_command(&[&["run"], flags, &["main.js"]].concat());
        command
            .current_dir(&fixtures.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut run = KillOnDrop(command.spawn().unwrap());
        let stdout = support::lines(run.stdout.take().unwrap());
        let stderr = support::drain(run.stderr.take().unwrap());
        let end = fixtures.0.join("end");
        let going_on = Self { run, stderr, end };
        match stdout.recv_timeout(support::DEADLINE) {
            Ok(line) => (going_on, serde_json::from_str(&line).unwrap()),
            Err(error) => {
                drop(going_on.run);
                let stderr = going_on.stderr.join().unwrap();
                panic!("{error}: {}", String::from_utf8_lossy(&stderr));
            }
        }
    }

    /// Lets the run end, which it does with 0.
    fn end(mut self) {
        std::fs::write(&self.end, "").unwrap();
        let status = support::wait_bounded("the run let end", &mut self.run);
        let stderr = self.stderr.join().unwrap();
        assert_eq!(
            status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&stderr)
        );
    }
}

/// A run that launches two children and then ends as its first argument
/// says: a captured one, which leads a group of its own with another
/// process in it, and a `run`, in the run's group; each takes its lifeline
/// ([`ending_lifelines`]), then sleeps, its output going nowhere, so no pipe
/// of the test's waits for it.
const ENDINGS: &str = "import { args } from '@fuzdev/gro/args.ts';
import { exit } from '@fuzdev/gro/exit.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
sh.out(['-c', 'exec 3> out/grouped.life; sleep 30 & echo >&3; : > out/grouped.held; exec sleep 30']);
sh.run(['-c', 'exec 3> out/shared.life; echo >&3; : > out/shared.held; exec sleep 30 > /dev/null 2>&1']);
while (true) {
\tconst found = await sh.out(['-c', 'test -e out/grouped.held && test -e out/shared.held']);
\tif (found.code === 0) break;
}
if (args[0] === 'exit') exit(5);
if (args[0] === 'throw') throw new Error('ended');
await new Promise(() => setInterval(() => {}, 1000));
";

/// `exit` kills every child the run launched before the process ends, and
/// so does an uncaught throw's end of the run: the group a captured child
/// leads, and a `run`'s child in the run's own group.
#[test]
fn no_child_outlives_a_run_that_exits_or_throws() {
    for (ending, code) in [("exit", 5), ("throw", 1)] {
        let fixtures = temp_fixtures(
            &format!("spawn_ending_{ending}"),
            &[("main.js", ENDINGS), ("out/.keep", "")],
        );
        let [mut grouped, mut shared] = ending_lifelines(&fixtures);
        let mut command = fgro_command(&[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.js",
            ending,
        ]);
        command.current_dir(&fixtures.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(code), "{ending}: {output:?}");
        grouped.await_gone(&format!("{ending}: the grouped child"));
        shared.await_gone(&format!("{ending}: the child sharing the run's group"));
    }
}

/// As [`ENDINGS`], its child in the run's group writing each `SIGINT`,
/// `SIGTERM`, or `SIGHUP` it gets to `out/shared.signal`, a line each, and
/// running until its lifeline is dropped.
fn reporting_endings() -> String {
    let endings = ENDINGS.replace(
        "exec 3> out/shared.life; echo >&3; : > out/shared.held; exec sleep 30 > /dev/null 2>&1",
        "exec 3> out/shared.life > /dev/null 2>&1; \
         for s in INT HUP TERM; do trap \"echo $s >> out/shared.signal\" $s; done; \
         echo >&3; : > out/shared.held; \
         while echo >&3; do sleep 0.1; done",
    );
    assert_ne!(endings, ENDINGS);
    endings
}

/// What the child in the run's group wrote to `out/shared.signal` in
/// `fixtures`, read once it has written something and a second has passed,
/// many times its loop, so a second signal shows; waited for, bounded.
fn read_signals(fixtures: &Scratch) -> String {
    let path = fixtures.0.join("out/shared.signal");
    let by = Instant::now() + BOUND;
    while std::fs::read_to_string(&path)
        .unwrap_or_default()
        .is_empty()
    {
        assert!(Instant::now() < by, "nothing in {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_secs(1));
    std::fs::read_to_string(&path).unwrap()
}

/// A signal a process sends that ends the run kills the groups its
/// children lead, as a terminal's interrupt or hangup never reaches them,
/// and is passed on to a child in the run's own group, once, which the
/// signal of the run alone doesn't reach. The run dies by the signal, its
/// box's last line saying a program that looked stuck may have been
/// waiting on a wall, once, where a snapshot build boxes it.
#[test]
fn a_signal_ending_the_run_kills_its_groups_and_is_passed_on() {
    let endings = reporting_endings();
    for (signal, number) in [("INT", SIGINT), ("TERM", SIGTERM), ("HUP", SIGHUP)] {
        let fixtures = temp_fixtures(
            &format!("spawn_signal_{signal}"),
            &[("main.js", &endings), ("out/.keep", "")],
        );
        let [mut grouped, mut shared] = ending_lifelines(&fixtures);
        let mut command = std::process::Command::new("env");
        command.arg("--default-signal=INT,TERM,HUP");
        let mut command = support::wrapped_fgro_command(
            command,
            &[
                "run",
                "--allow-run=sh",
                "--allow-run-write=sh:out",
                "main.js",
                "signal",
            ],
        );
        command
            .current_dir(&fixtures.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = KillOnDrop(command.spawn().unwrap());
        let stderr = support::drain(child.stderr.take().unwrap());
        grouped.await_held("the grouped child");
        shared.await_held("the child sharing the run's group");
        let status = std::process::Command::new("kill")
            .args([&format!("-{signal}"), &child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let status = support::wait_bounded(signal, &mut child);
        assert_eq!(status.signal(), Some(number), "{signal}: {status}");
        grouped.await_gone(&format!("{signal}: the grouped child"));
        let signals = read_signals(&fixtures);
        drop(shared);
        assert_eq!(
            signals,
            format!("{signal}\n"),
            "{signal}: what the child sharing the run's group got"
        );
        let stderr = String::from_utf8(stderr.join().unwrap()).unwrap();
        // a runner with no user namespace prints the box's network note first
        let noted = stderr.lines().filter(|line| *line == INTERRUPTED).count();
        if cfg!(feature = "snapshot") {
            assert_eq!(
                stderr.lines().last(),
                Some(INTERRUPTED),
                "{signal}: {stderr}"
            );
            assert_eq!(noted, 1, "{signal}: {stderr}");
        } else {
            assert_eq!(noted, 0, "{signal}: {stderr}");
        }
    }
}

/// A terminal's interrupt ends the run by `SIGINT` and reaches a child in
/// the run's own group from the terminal, its line showing it once: the
/// run is started on `script`'s pty, in the foreground group of a session
/// whose leader, a shell, ignores the terminal's interrupt and says how the
/// run ended, and Ctrl-C is written to the pty. The child's line counts what
/// its shell's trap ran, which runs once for two signals it takes between
/// two of its commands, so the line shows a second one only when the two
/// arrive apart; `gro_sys`'s own tests pin that the run passes no
/// terminal's signal on.
#[test]
fn a_terminal_s_interrupt_ends_the_run_and_reaches_a_child_in_its_group() {
    use std::io::Write as _;

    let fixtures = temp_fixtures(
        "spawn_signal_terminal",
        &[("main.js", &reporting_endings()), ("out/.keep", "")],
    );
    let [mut grouped, mut shared] = ending_lifelines(&fixtures);
    let mut run = std::process::Command::new("env");
    run.arg("--default-signal=INT,TERM,HUP");
    let run = support::wrapped_fgro_command(
        run,
        &[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.js",
            "signal",
        ],
    );
    let words: Vec<String> = std::iter::once(run.get_program())
        .chain(run.get_args())
        .map(|word| support::shell_word(word.to_str().unwrap()))
        .collect();
    let mut command = std::process::Command::new("script");
    command
        .args([
            "--quiet",
            "--command",
            &format!(
                "trap '' INT; {}; echo \"status $?\"; exec sleep 30",
                words.join(" ")
            ),
            "/dev/null",
        ])
        .env("SHELL", "/bin/sh");
    for (name, value) in run.get_envs() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = KillOnDrop(command.spawn().unwrap());
    let lines = support::lines(child.stdout.take().unwrap());
    grouped.await_held("the grouped child");
    shared.await_held("the child sharing the run's group");
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"\x03").unwrap();
    stdin.flush().unwrap();
    let ended = loop {
        let line = lines.recv_timeout(support::DEADLINE).unwrap();
        // after the terminal's echo of the Ctrl-C, `^C`, on its line
        if let Some((_, status)) = line.trim_end().split_once("status ") {
            break status.to_owned();
        }
    };
    // the run died by the terminal's `SIGINT`, as a shell counts it
    assert_eq!(ended, (128 + SIGINT).to_string());
    grouped.await_gone("the grouped child");
    let signals = read_signals(&fixtures);
    drop(shared);
    drop(stdin);
    assert_eq!(
        signals, "INT\n",
        "what the child sharing the run's group got"
    );
}

/// A program that prints `ready` once its children run, then a line for
/// anything of theirs that reaches it, its argument saying what: the
/// `calls` that run a program to its end, a `started` child's end, output,
/// and stdin, `launches` made on a timer, and an `upload` to a server a
/// child runs, whose body's stream is cancelled when its connection ends.
const RUNS_ON: &str = "import { args } from '@fuzdev/gro/args.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const sleep = spawn.program('sleep');
const say = (what) => console.log(`ran on: ${what}`);
const told = (what, promise) => promise.then(() => say(what), (error) => say(`${what}, ${error}`));
const cases = {
\tcalls: () => {
\t\ttold('out', sleep.out(['30']));
\t\ttold('out_bytes', sleep.out_bytes(['30']));
\t\ttold('run', sleep.run(['30']));
\t},
\tstarted: async () => {
\t\tconst child = await sleep.start(['30'], { stdio: 'pipe' });
\t\ttold('closed', child.closed);
\t\ttold('stdout', child.stdout[Symbol.asyncIterator]().next());
\t\ttold('stderr', child.stderr[Symbol.asyncIterator]().next());
\t\ttold('write', child.stdin.write(new Uint8Array(1024 * 1024)));
\t\ttold('close', child.stdin.close());
\t},
\tlaunches: async () => {
\t\t// the first launch installs the signal's handler
\t\tawait sleep.start(['30'], { stdio: 'ignore' });
\t\t// few enough that a slow machine stays under the cap on children
\t\tlet left = 200;
\t\tsetInterval(() => {
\t\t\tif (left-- <= 0) return;
\t\t\ttold('out', sleep.out(['30']));
\t\t\ttold('run', sleep.run(['30']));
\t\t\ttold('start', sleep.start(['30'], { stdio: 'ignore' }).then((child) => child.closed));
\t\t}, 20);
\t},
\tupload: async () => {
\t\tconst server = `import socket, time
s = socket.create_server((\"127.0.0.1\", 0))
s.settimeout(30)
print(s.getsockname()[1], flush=True)
c = s.accept()[0]
c.recv(1)
print(\"asked\", flush=True)
time.sleep(30)`;
\t\tconst child = await spawn.program('python3').start(['-I', '-c', server], { stdio: ['ignore', 'pipe', 'ignore'] });
\t\tconst lines = child.stdout[Symbol.asyncIterator]();
\t\tconst port = new TextDecoder().decode((await lines.next()).value).trim();
\t\tconst body = new ReadableStream({
\t\t\tpull: (controller) => controller.enqueue(new Uint8Array(65536)),
\t\t\tcancel: () => say('cancel')
\t\t});
\t\ttold('fetch', child.net.fetch(`http://127.0.0.1:${port}/`, { method: 'POST', body, duplex: 'half' }));
\t\tawait lines.next();
\t}
};
await cases[args[0]]();
console.log('ready');
await new Promise(() => {});
";

/// Fills `pipe` until it takes no more, by a `dd` that writes to it without
/// waiting, through a description of its own, so the pipe's other writers
/// still wait.
fn fill(pipe: std::io::PipeWriter) {
    let filled = std::process::Command::new("dd")
        .args([
            "if=/dev/zero",
            "of=/proc/self/fd/1",
            "oflag=nonblock",
            "bs=4096",
            "count=1024",
        ])
        .stdout(pipe)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    // refused a write, so full, well before the count
    assert!(!filled.success());
}

/// No promise settles for what a signal ending the run does to its children,
/// which it kills first, and no stream is told of it: not the end of a
/// call's child or a started one, its output, a write to it, a launch the
/// signal's handler refuses, or the cancelling of a stream sent to a server
/// a child ran. A stderr that's full holds the handler, past its kills, for as long as it
/// waits to write the interrupted line, so what would reach the program has
/// time to. The run dies by the signal all the same, printing nothing
/// more, on stderr either.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a run writes the line that holds its handler only in its box, from a snapshot build"
)]
fn a_signal_ending_the_run_settles_nothing_of_the_children_it_kills() {
    let mut reached = Vec::new();
    for case in ["calls", "started", "launches", "upload"] {
        if case == "upload" && !support::run_takes_a_network_namespace() {
            eprintln!("{case}: not run: the box has no loopback here");
            continue;
        }
        let fixtures = temp_fixtures(&format!("spawn_runs_on_{case}"), &[("main.js", RUNS_ON)]);
        let mut command = std::process::Command::new("env");
        command.arg("--default-signal=INT,TERM,HUP");
        let mut command = support::wrapped_fgro_command(
            command,
            &["run", "--allow-run=sleep,python3", "main.js", case],
        );
        let (stderr, full) = std::io::pipe().unwrap();
        command
            .current_dir(&fixtures.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(full.try_clone().unwrap());
        let mut child = KillOnDrop(command.spawn().unwrap());
        // the command holds a copy of the pipe's end
        drop(command);
        let stdout = support::lines(child.stdout.take().unwrap());
        assert_eq!(
            stdout.recv_timeout(support::DEADLINE).unwrap(),
            "ready\n",
            "{case}"
        );
        fill(full);
        let status = std::process::Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let status = support::wait_bounded(case, &mut child);
        reached.extend(stdout.iter().map(|line| (case, line)));
        assert_eq!(status.signal(), Some(SIGINT), "{case}: {status}");
        let stderr = support::drain(stderr).join().unwrap();
        assert_eq!(
            stderr.last(),
            Some(&0),
            "{case}: printed past what filled it"
        );
    }
    assert!(reached.is_empty(), "{reached:?}");
}

/// A run that fails after a program it started was interrupted, exiting
/// 130 or 129 or killed by its own `SIGINT`, `SIGTERM`, or `SIGHUP`, ends
/// with the interrupted line in the walls note's place, once; one whose
/// program exited 2 ends with the walls note, and so does one whose
/// programs ended both ways, in either order, a failure outranking an
/// interrupt. A plain build runs in no box and prints neither.
#[test]
fn a_failed_run_whose_program_was_interrupted_says_so_in_one_line() {
    let cases: [(&str, &[&str], bool); 8] = [
        ("exited_130", &["exit 130"], true),
        ("exited_129", &["exit 129"], true),
        ("killed_by_sigint", &["kill -INT $$; sleep 30"], true),
        ("killed_by_sigterm", &["kill -TERM $$; sleep 30"], true),
        ("killed_by_sighup", &["kill -HUP $$; sleep 30"], true),
        ("exited_2", &["exit 2"], false),
        ("failed_then_interrupted", &["exit 3", "exit 130"], false),
        ("interrupted_then_failed", &["exit 130", "exit 3"], false),
    ];
    for (name, scripts, interrupted) in cases {
        let calls = scripts
            .iter()
            .map(|script| format!("await sh.out(['-c', '{script}']);"))
            .collect::<Vec<_>>()
            .join("\n");
        let source = format!(
            "import {{ spawn }} from '@fuzdev/gro/spawn.ts';\n\
             const sh = spawn.program('sh');\n\
             {calls}\n\
             throw new Error('failed');\n"
        );
        let fixtures = temp_fixtures(
            &format!("spawn_interrupted_{name}"),
            &[("main.js", &source)],
        );
        let mut command = fgro_command(&["run", "--allow-run=sh", "main.js"]);
        command.current_dir(&fixtures.0);
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let noted = stderr.lines().filter(|line| *line == INTERRUPTED).count();
        let walls = stderr
            .lines()
            .filter(|line| line.starts_with("note: a program the run started ended"))
            .count();
        if !cfg!(feature = "snapshot") {
            assert_eq!((noted, walls), (0, 0), "{name}: {stderr}");
        } else if interrupted {
            assert_eq!(stderr.lines().last(), Some(INTERRUPTED), "{name}: {stderr}");
            assert_eq!((noted, walls), (1, 0), "{name}: {stderr}");
        } else {
            assert_eq!((noted, walls), (0, 1), "{name}: {stderr}");
        }
    }
}

/// The line a run its box holds prints when a signal ends it while a
/// program it started is alive.
const INTERRUPTED: &str = "note: interrupted; a boxed program that looked stuck may have been \
                           waiting on the network or an unreadable directory (--allow-read=)";

/// What a call kills of what its child left behind: a grandchild holding
/// the pipes past the child's exit is killed with its group at the drain
/// bound, and one holding them while the child writes past its cap is
/// killed with the group then, both while the run goes on; each call's
/// result is `truncated`.
#[test]
fn a_group_left_holding_the_pipes_is_killed_at_the_drain_bound_and_the_cap() {
    let fixtures = temp_fixtures(
        "spawn_drain",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const started = Date.now();
const drained = await sh.out(['-c', 'exec 3> out/drained.life; echo >&3; sleep 30 &']);
const waited = Date.now() - started;
const capped = await sh.out(['-c', 'exec 3> out/capped.life; echo >&3; sleep 30 & yes'], {{ max_bytes: 100000 }});
await goes_on({{
\tdrained: [drained.kind, drained.code, drained.truncated, waited >= 1900 && waited < 9000],
\tcapped: [capped.kind, capped.signal, capped.truncated]
}});
"
                ),
            ),
        ],
    );
    let mut drained = Lifeline::new(&fixtures, "out/drained.life");
    let mut capped = Lifeline::new(&fixtures, "out/capped.life");
    let (run, printed) = GoingOn::start(&fixtures, &["--allow-run=sh", "--allow-run-write=sh:out"]);
    assert_eq!(
        printed["drained"],
        serde_json::json!(["exited", 0, true, true])
    );
    assert_eq!(
        printed["capped"],
        serde_json::json!(["signaled", "SIGKILL", true])
    );
    drained.await_gone("the grandchild holding the pipes at the bound");
    capped.await_gone("the grandchild holding the pipes past the cap");
    run.end();
}

/// A child that ignores the timeout's `SIGTERM` is killed with its group
/// once the grace has passed, while the run goes on: `timed_out` by
/// `SIGKILL`, the call settling after the grace and well before its child
/// would have ended.
#[test]
fn a_child_that_ignores_the_timeout_s_sigterm_is_killed_after_the_grace() {
    let fixtures = temp_fixtures(
        "spawn_grace",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const started = Date.now();
const result = await sh.out(['-c', 'trap \"\" TERM; exec 3> out/child.life; echo >&3; sleep 30'], {{ timeout_ms: 100 }});
const waited = Date.now() - started;
await goes_on([result.kind, result.code, result.signal, waited >= 2000 && waited < 9000]);
"
                ),
            ),
        ],
    );
    let mut child = Lifeline::new(&fixtures, "out/child.life");
    let (run, printed) = GoingOn::start(&fixtures, &["--allow-run=sh", "--allow-run-write=sh:out"]);
    assert_eq!(
        printed,
        serde_json::json!(["timed_out", null, "SIGKILL", true])
    );
    child.await_gone("the child that ignored the timeout");
    run.end();
}

/// The pin is checked as the child launches: a script whose path now
/// leads to another file is refused, as is one whose path no longer
/// resolves, its cause carrying what the OS said, a native binary or a
/// script rewritten in place, which keeps its identity but not its change
/// time, one whose mode changed, and a native binary renamed over, whose
/// file, unlinked, lost a link, said to be replaced or removed; each
/// refusal is `launch_failed`, its cause saying why, and fails only that
/// call.
#[test]
fn the_pin_is_checked_as_the_child_launches() {
    let fixtures = temp_fixtures(
        "spawn_pins",
        &[
            ("bin/script", "#!/bin/sh\nexit 0\n"),
            ("bin/swapped", "#!/bin/sh\nexit 0\n"),
            ("bin/removed", "#!/bin/sh\nexit 0\n"),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const bin = await fs.open_dir(`${fs.project.path}/bin`);
const show = async (call) => {
\ttry {
\t\tconst result = await call();
\t\treturn [result.kind, result.code];
\t} catch (error) {
\t\tconst shown = [error.kind, error.cause.message.replaceAll(fs.project.path, '{project}')];
\t\treturn error.cause.cause ? [...shown, error.cause.cause.message] : shown;
\t}
};
const native = spawn.program('./bin/native');
const renamed = spawn.program('./bin/renamed');
const script = spawn.program('./bin/script');
const swapped = spawn.program('./bin/swapped');
const removed = spawn.program('./bin/removed');
const before = [await show(() => native.run([])), await show(() => script.run([]))];
await bin.copy('false', 'replacement');
await bin.rename('replacement', 'renamed');
await bin.write('swapped.new', '#!/bin/sh\\nexit 9\\n');
await bin.set_mode('swapped.new', 0o755);
await bin.rename('swapped.new', 'swapped');
await bin.remove('removed');
await bin.write('script', '#!/bin/sh\\nexit 7\\n');
await bin.set_mode('native', 0o700);
console.log(JSON.stringify({
\tbefore,
\trenamed: await show(() => renamed.run([])),
\tswapped: await show(() => swapped.run([])),
\tremoved: await show(() => removed.run([])),
\trewritten: await show(() => script.run([])),
\tremoded: await show(() => native.run([]))
}));
",
            ),
        ],
    );
    for name in ["bin/native", "bin/renamed"] {
        fixtures.copy_executable(Path::new("/bin/true"), name);
    }
    fixtures.copy_executable(Path::new("/bin/false"), "bin/false");
    fixtures.make_executable("bin/script");
    fixtures.make_executable("bin/swapped");
    fixtures.make_executable("bin/removed");
    let mut command = fgro_command(&[
        "run",
        "--allow-run=./bin/native,./bin/renamed,./bin/script,./bin/swapped,./bin/removed",
        "--allow-write=bin",
        "main.js",
    ]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!({
            "before": [["exited", 0], ["exited", 0]],
            "renamed": [
                "launch_failed",
                "./bin/renamed at {project}/bin/renamed was replaced or removed after the run \
                 pinned it"
            ],
            "swapped": [
                "launch_failed",
                "./bin/swapped at {project}/bin/swapped is no longer the file pinned"
            ],
            "removed": [
                "launch_failed",
                "./bin/removed at {project}/bin/removed no longer resolves, pinned to \
                 {project}/bin/removed",
                "No such file or directory (os error 2)"
            ],
            "rewritten": [
                "launch_failed",
                "./bin/script at {project}/bin/script changed after the run pinned it"
            ],
            "remoded": [
                "launch_failed",
                "./bin/native at {project}/bin/native changed after the run pinned it"
            ],
        })
    );
}

/// A script at a `node_modules/.bin` name runs under the `node` the run
/// pinned, as `node`, with its line's flags and its real path before the
/// call's arguments, never the `node` a `node_modules/.bin` entry of the
/// child's `PATH` holds, which `/usr/bin/env node` would find first; and
/// the script replaced since its pin refuses the launch. The `node` is
/// `cat`, which prints the script, then its own `argv` from
/// `/proc/self/cmdline`.
#[test]
fn a_package_bin_script_runs_under_the_pinned_node() {
    let fixtures = temp_fixtures(
        "spawn_node_pin",
        &[
            ("pkg/cli.js", "#!/usr/bin/env -S node -u\n"),
            ("pkg/next.js", "#!/usr/bin/env node\n"),
            ("node_modules/.bin/node", "#!/bin/sh\necho PLANTED\n"),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const pkg = await fs.open_dir(`${fs.project.path}/pkg`);
const shown = (text) => text.replaceAll(fs.project.path, '{project}');
const cli = spawn.program('node_modules/.bin/cli');
const ran = await cli.out(['/proc/self/cmdline']);
await pkg.rename('next.js', 'cli.js');
let replaced;
try {
\tawait cli.out([]);
} catch (error) {
\treplaced = [error.kind, shown(error.cause.message)];
}
console.log(JSON.stringify({ path: shown(cli.path), stdout: shown(ran.stdout), replaced }));
",
            ),
        ],
    );
    fixtures.make_executable("pkg/cli.js");
    fixtures.make_executable("pkg/next.js");
    fixtures.make_executable("node_modules/.bin/node");
    std::os::unix::fs::symlink("../../pkg/cli.js", fixtures.0.join("node_modules/.bin/cli"))
        .unwrap();
    std::fs::create_dir(fixtures.0.join("tools")).unwrap();
    std::os::unix::fs::symlink("/bin/cat", fixtures.0.join("tools/node")).unwrap();
    let root = fixtures.0.to_str().unwrap();
    let path = format!("{root}/node_modules/.bin:{root}/tools:/usr/bin:/bin");
    let run = run_with(
        &fixtures,
        &["--allow-run=node_modules/.bin/cli", "--allow-write=pkg"],
        "main.js",
        &[("PATH", &path)],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    let printed: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!({
            "path": "{project}/pkg/cli.js",
            "stdout": "#!/usr/bin/env -S node -u\nnode\u{0}-u\u{0}{project}/pkg/cli.js\u{0}\
                       /proc/self/cmdline\u{0}",
            "replaced": [
                "launch_failed",
                "node_modules/.bin/cli at {project}/pkg/cli.js is no longer the file pinned"
            ],
        })
    );
}

/// A call's `cwd` is the directory its fs handle names, opened beneath the
/// handle's root, and with none it's the project's, whatever directory
/// the run was started in; a handle whose directory is gone by the call
/// fails the launch.
#[test]
fn a_child_runs_in_its_call_s_directory_or_the_project_s() {
    let fixtures = temp_fixtures(
        "spawn_cwd",
        &[
            ("sub/inner/.keep", ""),
            ("started/.keep", ""),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const at = async (options) => {
\ttry {
\t\treturn (await sh.out(['-c', 'pwd'], options)).stdout.trim().replaceAll(fs.project.path, '{project}');
\t} catch (error) {
\t\treturn [error.kind, error.cause.message.endsWith(\" didn't start\"), error.cause.cause.message.replaceAll(fs.project.path, '{project}').split(':')[0]];
\t}
};
const sub = await fs.open_dir(`${fs.project.path}/sub`);
await sub.mkdir('gone');
const gone = sub.dir('gone');
const named = await at({ cwd: gone });
await sub.remove('gone');
console.log(JSON.stringify([await at(), await at({ cwd: sub.dir('inner') }), named, await at({ cwd: gone })]));
",
            ),
        ],
    );
    let mut command = fgro_command(&[
        "run",
        "--allow-run=sh",
        "--allow-write=../sub",
        "../main.js",
    ]);
    command.current_dir(fixtures.0.join("started"));
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!([
            "{project}",
            "{project}/sub/inner",
            "{project}/sub/gone",
            [
                "launch_failed",
                true,
                "its working directory {project}/sub/gone can't be opened"
            ]
        ])
    );
}

/// A real `git` runs as gro's library runs it: a status read through
/// `out`, and a commit through `out` with `stdin: 'inherit'`, in the
/// run's group, then the log read back.
#[test]
fn a_real_git_reads_and_commits() {
    let fixtures = temp_fixtures(
        "spawn_git",
        &[
            ("file.txt", "text\n"),
            (
                "main.js",
                "import { spawn } from '@fuzdev/gro/spawn.ts';
const git = spawn.program('git');
const config = ['-c', 'user.name=gro', '-c', 'user.email=gro@example.invalid', '-c', 'commit.gpgsign=false'];
const status = await git.out(['status', '--porcelain']);
const add = await git.out(['add', 'file.txt']);
const commit = await git.out([...config, 'commit', '-q', '-m', 'first'], { stdin: 'inherit' });
const log = await git.out(['log', '--format=%s']);
console.log(JSON.stringify([status.stdout, add.code, commit.code, commit.stderr, log.stdout]));
",
            ),
        ],
    );
    // a home of the test's beside the project, so no configuration of the
    // machine's is read
    let home = Scratch::in_system_temp("spawn_git_home", &[]);
    let init = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&fixtures.0)
        .env("HOME", &home.0)
        .status()
        .unwrap();
    assert!(init.success());
    let mut command = fgro_command(&[
        "run",
        "--allow-run=git",
        "--allow-run-write=git:.git",
        "main.js",
    ]);
    command.current_dir(&fixtures.0).env("HOME", &home.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!([
            "?? file.txt\n?? main.js\n?? package.json\n",
            0,
            0,
            "",
            "first\n"
        ])
    );
}

/// `out` and `out_bytes` refuse `stdin` data in a view of a detached
/// buffer with a `TypeError` before anything launches, where Node's own
/// spawn sends nothing; a live view is sent whole.
#[test]
fn stdin_data_in_a_view_of_a_detached_buffer_is_refused() {
    let fixtures = temp_fixtures(
        "spawn_detached_stdin",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const cat = spawn.program('cat');
const detached = new Uint8Array([104, 105]);
detached.buffer.transfer();
const how = async (call) => {
\ttry {
\t\tconst result = await call();
\t\treturn ['fulfilled', result.code, result.stdout];
\t} catch (error) {
\t\treturn ['rejected', error.constructor.name, error.message];
\t}
};
console.log(JSON.stringify([
\tawait how(() => cat.out([], { stdin: detached })),
\tawait how(() => cat.out_bytes([], { stdin: detached })),
\tawait how(() => cat.out([], { stdin: new Uint8Array([104, 105]) })),
]));
",
        )],
    );
    let mut command = fgro_command(&["run", "--allow-run=cat", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let refused = serde_json::json!([
        "rejected",
        "TypeError",
        "stdin can't write a view of a detached buffer"
    ]);
    assert_eq!(
        printed,
        serde_json::json!([refused, refused, ["fulfilled", 0, "hi"]])
    );
}

/// A herd of children: a few hundred launched at once, each exiting with
/// its own code; then, in one turn, as many group-leading children as the
/// signal handler guards, none of them reaped before the turn ends, and one
/// more, which fails its launch rather than run unguarded, the others each
/// exiting as it would.
#[test]
fn a_herd_of_children_launches_up_to_the_guard_cap() {
    let fixtures = temp_fixtures(
        "spawn_herd",
        &[(
            "main.js",
            &format!(
                "import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const cap = {cap};
const quick = await Promise.all(Array.from({{ length: 200 }}, (_, i) => sh.out(['-c', `exit ${{i % 7}}`])));
const held = Array.from({{ length: cap }}, () => sh.out(['-c', 'exit 3']));
let over;
try {{
\tawait sh.out(['-c', 'exit 0']);
\tover = 'launched';
}} catch (error) {{
\tover = [error.kind, error.cause.cause.message];
}}
const settled = await Promise.all(held);
console.log(JSON.stringify({{
\tquick: quick.every((result, i) => result.kind === 'exited' && result.code === i % 7),
\tover,
\theld: settled.every((result) => result.kind === 'exited' && result.code === 3)
}}));
",
                cap = gro_sys::signal::GUARDED_GROUPS
            ),
        )],
    );
    let mut command = fgro_command(&["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!({
            "quick": true,
            "over": [
                "launch_failed",
                format!(
                    "the run guards {} process groups, the most it holds at once",
                    gro_sys::signal::GUARDED_GROUPS
                )
            ],
            "held": true,
        })
    );
}

/// A run that grants a program hands its child no descriptor gro
/// inherited above stderr, and reads how its child ended though gro was
/// started with `SIGCHLD` ignored, which would have the kernel reap the
/// child itself.
#[test]
fn a_child_gets_no_inherited_descriptor_and_is_reaped_with_sigchld_ignored() {
    let fixtures = temp_fixtures(
        "spawn_inherited",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const held = await sh.out(['-c', 'for fd in 3 4 5 6 7 8 9; do [ -e /proc/self/fd/$fd ] && printf \"%s \" $fd; done; exit 4']);
console.log(JSON.stringify([held.kind, held.code, held.stdout]));
",
        )],
    );
    let mut command = std::process::Command::new("bash");
    command.args([
        "-c",
        r#"exec 7<"$1"; shift; exec env --ignore-signal=CHLD "$@""#,
        "bash",
        &fixtures.path("main.js"),
    ]);
    let mut command = support::wrapped_fgro_command(command, &["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, serde_json::json!(["exited", 4, ""]));
}

/// A captured child leads a process group of its own unless its stdin is
/// `'inherit'`, which leaves it in the run's group, as the Node module's
/// `is_grouped` decides: a child in a background group would stop on
/// `SIGTTIN` reading the terminal it was handed.
#[test]
fn a_captured_child_shares_the_run_s_group_only_with_stdin_inherit() {
    let fixtures = temp_fixtures(
        "spawn_group",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const script = 'set -- $(sed \"s/.*) //\" /proc/$$/stat); mine=$3; set -- $(sed \"s/.*) //\" /proc/$PPID/stat); [ \"$mine\" = \"$3\" ] && echo shared || echo own';
const show = async (stdin) => (await sh.out(['-c', script], { stdin })).stdout.trim();
console.log(JSON.stringify([await show('inherit'), await show('ignore'), await show(new Uint8Array(1))]));
",
        )],
    );
    let mut command = fgro_command(&["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed, serde_json::json!(["shared", "own", "own"]));
}

/// A group whose leader exits on the timeout's `SIGTERM`, leaving a member
/// that ignores it and holds no pipe, settles the call at once, and the
/// group's `SIGKILL` still follows once the grace has passed, while the run
/// goes on: the leader held unreaped until then, as the Node module's grace
/// outlasts its result.
#[test]
fn a_group_s_grace_kill_outlasts_the_call_s_result() {
    let fixtures = temp_fixtures(
        "spawn_grace_after",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const member = \"trap '' TERM; exec 3> out/member.life; echo >&3; exec sleep 30\";
const result = await sh.out(['-c', 'trap \"exit 0\" TERM; sh -c \"$0\" > /dev/null 2>&1 < /dev/null & sleep 30 & wait', member], {{ timeout_ms: 300 }});
await goes_on([result.kind, result.code]);
"
                ),
            ),
        ],
    );
    let mut member = Lifeline::new(&fixtures, "out/member.life");
    let (run, printed) = GoingOn::start(&fixtures, &["--allow-run=sh", "--allow-run-write=sh:out"]);
    assert_eq!(printed, serde_json::json!(["timed_out", 0]));
    member.await_gone("the group's member past the grace");
    run.end();
}

/// Whether `pid` runs `sleep` with `mark`, its only argument, a value no
/// other process's is: a child a run launched, or an orphan of one, that
/// hasn't ended.
fn is_marked(pid: u32, mark: &str) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .is_ok_and(|cmdline| cmdline == format!("sleep\0{mark}\0").as_bytes())
        && support::runs(pid)
}

/// The processes marked `mark` ([`is_marked`]), by their ids here.
fn marked(mark: &str) -> Vec<u32> {
    support::processes(|pid, _| is_marked(pid, mark))
}

/// The children marked `mark` left running once their run has ended,
/// waited for, bounded, to be gone, then killed: none, unless the run
/// missed some. Each is killed by a pidfd opened before its mark is read
/// again, so an id since another's is never signaled.
fn left_running(mark: &str) -> Vec<u32> {
    let gone_by = Instant::now() + Duration::from_secs(2);
    loop {
        let left = marked(mark);
        if left.is_empty() || Instant::now() >= gone_by {
            for pid in &left {
                if let Ok(pidfd) = gro_sys::child::Pidfd::open(*pid)
                    && is_marked(*pid, mark)
                {
                    let _ = pidfd.send_signal(SIGKILL);
                }
            }
            return left;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A run of `main.js` in `fixtures` granted `sleep`, its argument `mark`,
/// started with the signals the handler guards against at their default
/// however the test was launched, its streams null.
fn guarded_run(fixtures: &Scratch, mark: &str) -> KillOnDrop {
    let mut command = std::process::Command::new("env");
    command.arg("--default-signal=INT,TERM,HUP");
    let mut command =
        support::wrapped_fgro_command(command, &["run", "--allow-run=sleep", "main.js", mark]);
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    KillOnDrop(command.spawn().unwrap())
}

/// Waits, bounded, until at least `count` processes are marked `mark`.
fn await_marked(mark: &str, count: usize) {
    let by = Instant::now() + BOUND;
    while marked(mark).len() < count {
        assert!(
            Instant::now() < by,
            "fewer than {count} children marked {mark}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A `SIGTERM` that arrives while the run is launching children, one
/// group-leading child and one in the run's group after another, at a
/// different point of the burst in each trial, kills every child launched:
/// the handler waits for a launch between its slot's reservation and its
/// arming, no launch is made once it has begun, and a handler that lands
/// on the launching thread hands the signal on to the main thread. The
/// run dies by the signal.
#[test]
fn a_signal_during_a_burst_of_launches_kills_every_child() {
    const TRIALS: u64 = 16;
    let fixtures = temp_fixtures(
        "spawn_signal_burst",
        &[(
            "main.js",
            "import { args } from '@fuzdev/gro/args.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const sleep = spawn.program('sleep');
const launched = [];
for (let i = 0; i < 1000; i++) {
\tlaunched.push(sleep.out([args[0]]).catch(() => {}));
\tlaunched.push(sleep.run([args[0]]).catch(() => {}));
}
await Promise.all(launched);
",
        )],
    );
    let mut missed = Vec::new();
    for trial in 0..TRIALS {
        let mark = format!("41.{}{trial:02}", std::process::id());
        let mut run = guarded_run(&fixtures, &mark);
        await_marked(&mark, 1);
        // spread over the burst, from its first launches on
        std::thread::sleep(Duration::from_millis(trial * 15));
        let status = std::process::Command::new("kill")
            .args(["-TERM", &run.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let status = support::wait_bounded("the burst", &mut run);
        assert_eq!(status.signal(), Some(SIGTERM), "trial {trial}: {status}");
        let left = left_running(&mark);
        if !left.is_empty() {
            missed.push((trial, left.len()));
        }
    }
    assert!(
        missed.is_empty(),
        "trials that left children running, and how many: {missed:?}"
    );
}

/// A second `SIGTERM` about a millisecond after the first, while the
/// handler kills the groups of the run's many children, waits for it or
/// runs the handler again on another thread, rather than end the run
/// mid-scan: every group is killed.
#[test]
fn a_second_sigterm_during_the_handler_s_scan_kills_every_group() {
    const TRIALS: u64 = 3;
    const HELD: usize = 1000;
    let fixtures = temp_fixtures(
        "spawn_signal_twice",
        &[(
            "main.js",
            &format!(
                "import {{ args }} from '@fuzdev/gro/args.ts';
import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sleep = spawn.program('sleep');
await Promise.all(Array.from({{ length: {HELD} }}, () => sleep.out([args[0]])));
"
            ),
        )],
    );
    let mut missed = Vec::new();
    for trial in 0..TRIALS {
        let mark = format!("42.{}{trial:02}", std::process::id());
        let mut run = guarded_run(&fixtures, &mark);
        await_marked(&mark, HELD);
        // the shell's `kill` is a builtin, and `sleep` a program, about a
        // millisecond to start
        let status = std::process::Command::new("sh")
            .args([
                "-c",
                r#"kill -TERM "$0"; sleep 0.001; kill -TERM "$0""#,
                &run.id().to_string(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let status = support::wait_bounded("the held children", &mut run);
        assert_eq!(status.signal(), Some(SIGTERM), "trial {trial}: {status}");
        let left = left_running(&mark);
        if !left.is_empty() {
            missed.push((trial, left.len()));
        }
    }
    assert!(
        missed.is_empty(),
        "trials that left groups running, and how many: {missed:?}"
    );
}

/// A run that grants a program raises its soft limit on open descriptors
/// to the hard one as it starts, as Node does, so a child, which inherits
/// it, shows it raised.
#[test]
fn a_run_that_grants_a_program_raises_its_open_files_limit() {
    let fixtures = temp_fixtures(
        "spawn_open_files",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
console.log((await sh.out(['-c', 'echo $(ulimit -Sn) $(ulimit -Hn)'])).stdout.trim());
",
        )],
    );
    let mut command = std::process::Command::new("prlimit");
    command.arg("--nofile=1024:4096");
    let mut command = support::wrapped_fgro_command(command, &["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4096 4096\n");
}

/// As [`ENDINGS`], with `start`'s children: one with nothing inherited,
/// which leads a group of its own, and one inheriting stdin, in the run's
/// group, each held by its `SpawnChild`, never awaited to its end.
const STARTED_ENDINGS: &str = "import { args } from '@fuzdev/gro/args.ts';
import { exit } from '@fuzdev/gro/exit.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
await sh.start(['-c', 'exec 3> out/grouped.life; sleep 30 & echo >&3; : > out/grouped.held; exec sleep 30'], { stdio: 'ignore' });
await sh.start(['-c', 'exec 3> out/shared.life; echo >&3; : > out/shared.held; exec sleep 30'], { stdio: ['inherit', 'ignore', 'ignore'] });
while (true) {
\tconst found = await sh.out(['-c', 'test -e out/grouped.held && test -e out/shared.held']);
\tif (found.code === 0) break;
}
if (args[0] === 'exit') exit(5);
if (args[0] === 'throw') throw new Error('ended');
await new Promise(() => setInterval(() => {}, 1000));
";

/// `start`'s children end with the run as `run`'s do: `exit` and an
/// uncaught throw kill both, and a signal that ends the run kills the
/// group and passes the signal on to the child in the run's own group.
#[test]
fn no_started_child_outlives_its_run() {
    for (ending, code) in [("exit", 5), ("throw", 1)] {
        let fixtures = temp_fixtures(
            &format!("spawn_started_ending_{ending}"),
            &[("main.js", STARTED_ENDINGS), ("out/.keep", "")],
        );
        let [mut grouped, mut shared] = ending_lifelines(&fixtures);
        let mut command = fgro_command(&[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.js",
            ending,
        ]);
        command.current_dir(&fixtures.0).stdin(Stdio::null());
        let output = spawn(command, b"");
        assert_eq!(output.status.code(), Some(code), "{ending}: {output:?}");
        grouped.await_gone(&format!("{ending}: the grouped child"));
        shared.await_gone(&format!("{ending}: the child in the run's group"));
    }
    let fixtures = temp_fixtures(
        "spawn_started_signal",
        &[("main.js", STARTED_ENDINGS), ("out/.keep", "")],
    );
    let [mut grouped, mut shared] = ending_lifelines(&fixtures);
    let mut command = std::process::Command::new("env");
    command.arg("--default-signal=INT,TERM,HUP");
    let mut command = support::wrapped_fgro_command(
        command,
        &[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.js",
            "signal",
        ],
    );
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = KillOnDrop(command.spawn().unwrap());
    grouped.await_held("the grouped child");
    shared.await_held("the child in the run's group");
    let status = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let status = support::wait_bounded("TERM", &mut child);
    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
    grouped.await_gone("the grouped child");
    shared.await_gone("the child in the run's group");
}

/// A started child's stops, each with a real process: `kill` sends its
/// signal, once, and `closed` says so; a disposal stops a child, and one
/// that ignores the `SIGTERM` is killed with its group once the grace has
/// passed; `timeout_ms` stops one as `run`'s does, `timed_out`; and a
/// grandchild left holding the piped stdout is killed with its group at
/// the drain bound, `closed` settling then, the stream ending, what it
/// held read. Both are killed while the run goes on.
#[test]
fn a_started_child_is_stopped_by_kill_disposal_timeout_and_the_drain_bound() {
    let fixtures = temp_fixtures(
        "spawn_started_stops",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const read = async (stream) => {{
\tlet text = '';
\tfor await (const chunk of stream) text += new TextDecoder().decode(chunk);
\treturn text;
}};
const killed = await sh.start(['-c', 'exec sleep 30'], {{ stdio: 'ignore' }});
const sent = [killed.kill('SIGUSR1'), (await killed.closed).signal, killed.kill()];
const stubborn = await sh.start(['-c', 'trap \"\" TERM; exec 3> out/stubborn.life; echo >&3; echo up; sleep 30'], {{ stdio: ['ignore', 'pipe', 'ignore'] }});
await stubborn.stdout[Symbol.asyncIterator]().next();
let started = Date.now();
await stubborn[Symbol.asyncDispose]();
const disposed = [(await stubborn.closed).signal, Date.now() - started >= 1900];
const timed = await sh.start(['-c', 'exec sleep 30'], {{ stdio: 'ignore', timeout_ms: 100 }});
const timed_out = await timed.closed;
const lingering = await sh.start(['-c', 'exec 3> out/lingering.life; echo >&3; sleep 30 & echo held'], {{ stdio: ['ignore', 'pipe', 'ignore'] }});
started = Date.now();
const [held, closed] = await Promise.all([read(lingering.stdout), lingering.closed]);
const waited = Date.now() - started;
await goes_on({{
\tsent,
\tdisposed,
\ttimed_out: [timed_out.kind, timed_out.signal],
\tlingering: [closed.kind, closed.code, waited >= 1900 && waited < 9000, held]
}});
"
                ),
            ),
        ],
    );
    let mut stubborn = Lifeline::new(&fixtures, "out/stubborn.life");
    let mut lingering = Lifeline::new(&fixtures, "out/lingering.life");
    let (run, printed) = GoingOn::start(&fixtures, &["--allow-run=sh", "--allow-run-write=sh:out"]);
    assert_eq!(printed["sent"], serde_json::json!([true, "SIGUSR1", false]));
    assert_eq!(printed["disposed"], serde_json::json!(["SIGKILL", true]));
    assert_eq!(
        printed["timed_out"],
        serde_json::json!(["timed_out", "SIGTERM"])
    );
    assert_eq!(
        printed["lingering"],
        serde_json::json!(["exited", 0, true, "held\n"])
    );
    stubborn.await_gone("the child that ignored the disposal's SIGTERM");
    lingering.await_gone("the grandchild holding the pipe at the bound");
    run.end();
}

/// A started child holds no descriptor once it has ended and been reaped,
/// though its handle lives on: a run whose descriptors are capped well
/// below its count of children starts each in turn, keeping every handle,
/// and ends 0.
#[test]
fn a_finished_started_child_holds_no_descriptor() {
    let fixtures = temp_fixtures(
        "spawn_started_finished",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const kept = [];
for (let i = 0; i < 400; i++) {
\tconst child = await sh.start(['-c', 'exit 0'], { stdio: 'ignore' });
\tkept.push(child);
\tconst closed = await child.closed;
\tif (closed.kind !== 'exited' || closed.code !== 0) throw Error(JSON.stringify(closed));
}
console.log(kept.length);
",
        )],
    );
    let mut prlimit = std::process::Command::new("prlimit");
    prlimit.arg("--nofile=256:256");
    let mut command = support::wrapped_fgro_command(prlimit, &["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap().as_str(),
        ),
        (Some(0), "400\n"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A herd of started children, each read whole as it runs, its stdin
/// written and closed at once, many at a time: every one's output, every
/// `closed`, and every write's settlement comes, in order, none lost.
#[test]
fn a_herd_of_started_children_each_reads_and_settles_whole() {
    let fixtures = temp_fixtures(
        "spawn_started_herd",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const read = async (stream) => {
\tconst parts = [];
\tfor await (const chunk of stream) parts.push(new TextDecoder().decode(chunk));
\treturn parts.join('');
};
const one = async (i) => {
\tconst child = await sh.start(['-c', 'cat; echo $1', 'sh', String(i)], { stdio: 'pipe' });
\tconst writes = [child.stdin.write(`${i}:`), child.stdin.write('x'.repeat(i % 5)), child.stdin.close()];
\tconst [stdout, stderr, closed, written] = await Promise.all([read(child.stdout), read(child.stderr), child.closed, Promise.all(writes)]);
\treturn stdout === `${i}:${'x'.repeat(i % 5)}${i}\\n` && stderr === '' && closed.kind === 'exited' && closed.code === 0 && written[0] && written[1];
};
let ok = 0;
for (let round = 0; round < 10; round++) {
\tconst results = await Promise.all(Array.from({ length: 40 }, (_, i) => one(round * 40 + i)));
\tok += results.filter(Boolean).length;
}
console.log(JSON.stringify(ok));
",
        )],
    );
    let mut command = fgro_command(&["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "400");
}

/// A native binary the run writes, under an exec root that is also a
/// directory it writes, runs: copied byte for byte from `/usr/bin` into the
/// write root, given execute permission, then found there by `program_in`
/// and run.
#[test]
fn a_binary_the_run_builds_in_a_write_root_that_is_an_exec_root_runs() {
    let fixtures = temp_fixtures(
        "spawn_built",
        &[(
            "main.js",
            "import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { cwd } from '@fuzdev/gro/cwd.ts';
const bin = await fs.open_dir('/usr/bin');
const out = await fs.open_dir(`${cwd()}/out`);
await out.write('built', await bin.read('true'));
await out.set_mode('built', 0o755);
const built = spawn.program_in(out, 'built');
const result = await built.run([]);
console.log(JSON.stringify([built.name, result.kind, result.code]));
",
        )],
    );
    std::fs::create_dir(fixtures.0.join("out")).unwrap();
    let mut command = fgro_command(&[
        "run",
        "--allow-read=/usr/bin",
        "--allow-write=out",
        "--allow-run-in=out",
        "main.js",
    ]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        r#"["built","exited",0]"#
    );
}

/// A started child's piped output nobody reads is read only so far ahead
/// of its reader, so a child writing more than that and the pipe hold
/// blocks until its reader takes some; then it runs on, and every byte is
/// read, in order.
#[test]
fn a_stream_nobody_reads_pauses_its_child() {
    let fixtures = temp_fixtures(
        "spawn_started_pause",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const child = await sh.start(['-c', 'head -c 3000000 /dev/zero; touch out/done'], { stdio: ['ignore', 'pipe', 'ignore'] });
await new Promise((resolve) => setTimeout(resolve, 1000));
const blocked = (await sh.out(['-c', 'test -e out/done'])).code;
let length = 0;
for await (const chunk of child.stdout) length += chunk.length;
const closed = await child.closed;
const finished = (await sh.out(['-c', 'test -e out/done'])).code;
console.log(JSON.stringify([blocked, length, closed.kind, closed.code, finished]));
",
        ), ("out/.keep", "")],
    );
    let mut command = fgro_command(&[
        "run",
        "--allow-run=sh",
        "--allow-run-write=sh:out",
        "main.js",
    ]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "[1,3000000,\"exited\",0,0]"
    );
}

/// A started child's stdin lets go when the child exits, as the Node
/// module's does: a write pending then, and one after, settle `false` at the
/// exit, though a grandchild holds the pipe's other end and reads nothing, and
/// the run ends then, not when the grandchild does.
#[test]
fn a_started_child_s_stdin_lets_go_when_it_exits() {
    let fixtures = temp_fixtures(
        "spawn_started_stdin_exit",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
// it runs until its lifeline is dropped, or the run's process list ends it
const grandchild = 'exec 4> out/grandchild.life; while echo >&4; do sleep 0.1; done';
const child = await sh.start(['-c', 'exec 3<&0; sh -c \"$0\" <&3 >/dev/null 2>&1 & sleep 0.2', grandchild], {
\tstdio: ['pipe', 'ignore', 'ignore']
});
const started = Date.now();
const pending = child.stdin.write(new Uint8Array(1024 * 1024));
await child.closed;
const after = await child.stdin.write('x');
const written = await pending;
console.log(JSON.stringify({ writes: [written, after], soon: Date.now() - started < 5000 }));
",
        ), ("out/.keep", "")],
    );
    let mut grandchild = Lifeline::new(&fixtures, "out/grandchild.life");
    let mut command = fgro_command(&[
        "run",
        "--allow-run=sh",
        "--allow-run-write=sh:out",
        "main.js",
    ]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    grandchild.await_held("the grandchild holding the pipe");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["writes"], serde_json::json!([false, false]));
    assert_eq!(printed["soon"], serde_json::json!(true));
}

/// A disposal's grace outlasts `closed`: a group whose leader died of the
/// `SIGTERM`, leaving a member that ignores it with no pipe of the child's,
/// settles at once, the member still alive when the disposal settles, read
/// from its `/proc` entry rather than by a clock, and the member is killed
/// with the group once the grace has passed, while the run goes on, the
/// leader held unreaped until then.
#[test]
fn a_started_group_s_grace_outlasts_its_closed() {
    if !run_takes_a_proc_grant("a_started_group_s_grace_outlasts_its_closed") {
        return;
    }
    let fixtures = temp_fixtures(
        "spawn_started_grace",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const proc = await fs.open_dir('/proc');
const sh = spawn.program('sh');
// the member prints its id, as the run would read it, once it ignores the SIGTERM
const member = \"trap '' TERM; exec 3> out/member.life; echo >&3; echo $$ >&2; exec sleep 30 >/dev/null 2>&1\";
const child = await sh.start(['-c', 'sh -c \"$0\" & sleep 30', member], {{
\tstdio: ['ignore', 'ignore', 'pipe']
}});
const pid = new TextDecoder().decode((await child.stderr[Symbol.asyncIterator]().next()).value).trim();
/** The member's state letter from its `stat`, `null` once it's gone. */
const state = async () => (await proc.read_text_if_exists(`${{pid}}/stat`))?.split(') ')[1]?.[0] ?? null;
await child[Symbol.asyncDispose]();
const disposed = await state();
await goes_on({{ closed: (await child.closed).signal, disposed }});
"
                ),
            ),
        ],
    );
    let mut member = Lifeline::new(&fixtures, "out/member.life");
    let (run, printed) = GoingOn::start(
        &fixtures,
        &[
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "--allow-read=/proc",
        ],
    );
    assert_eq!(printed["closed"], serde_json::json!("SIGTERM"));
    // alive, not a zombie, when the disposal settled: a disposal that waited
    // out the grace would find it killed
    let disposed = printed["disposed"].as_str().unwrap_or_default();
    assert!(matches!(disposed, "S" | "R" | "D"), "{printed}");
    member.await_gone("the group's member past the grace");
    run.end();
}

/// A stream its reader is behind on at the drain bound keeps what it
/// holds, the pipe read on once the reader catches up, and gets the bound
/// again from then: here a child in the run's group, which no group kill
/// reaches, leaves a writer that writes past the pause and then holds the
/// pipe, so every byte is read, and the stream ends within the bound past
/// the catch-up, not when the writer lets go.
#[test]
fn a_reader_behind_at_the_drain_bound_reads_on_within_the_bound() {
    let fixtures = temp_fixtures(
        "spawn_started_behind",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
// it holds the pipe until its lifeline is dropped, or the run's process list ends it
const writer = 'exec 3> out/writer.life; head -c 3000000 /dev/zero; while echo >&3; do sleep 0.1; done';
const child = await sh.start(
\t['-c', 'sh -c \"$0\" & exit 0', writer],
\t{ stdio: ['inherit', 'pipe', 'ignore'] }
);
const iterator = child.stdout[Symbol.asyncIterator]();
await wait(2600);
const closed = await Promise.race([child.closed.then((result) => result.kind), wait(10).then(() => 'pending')]);
const resumed = Date.now();
let length = 0;
for (;;) {
\tconst result = await iterator.next();
\tif (result.done) break;
\tlength += result.value.length;
}
console.log(JSON.stringify({ closed, length, bounded: Date.now() - resumed < 5000 }));
",
        ), ("out/.keep", "")],
    );
    let mut writer = Lifeline::new(&fixtures, "out/writer.life");
    let mut command = fgro_command(&[
        "run",
        "--allow-run=sh",
        "--allow-run-write=sh:out",
        "main.js",
    ]);
    command.current_dir(&fixtures.0);
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    writer.await_held("the writer holding the pipe");
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["closed"], serde_json::json!("exited"));
    assert_eq!(printed["length"], serde_json::json!(3_000_000));
    assert_eq!(printed["bounded"], serde_json::json!(true));
}

/// A call's signal stops the child as `timeout_ms` does: a group member that
/// ignores the `SIGTERM` is killed after the grace, though its leader exited
/// and the call's result came, and a child in the run's group is stopped
/// alone, what it started living on.
#[test]
fn an_abort_stops_a_child_s_group_or_the_child_alone() {
    let fixtures = temp_fixtures(
        "spawn_abort_group",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                &format!(
                    "{GOES_ON}import {{ spawn }} from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const held = async (file) => {{
\twhile (!(await fs.project.exists(file))) await new Promise((resolve) => setTimeout(resolve, 5));
}};
const controller = new AbortController();
const {{ signal }} = controller;
const member = \"trap '' TERM; exec 3> out/member.life; echo >&3; : > out/member.held; exec sleep 30\";
const grouped = sh.out(['-c', 'trap \"exit 0\" TERM; sh -c \"$0\" > /dev/null 2>&1 < /dev/null & sleep 30 & wait', member], {{ signal }});
const left = 'exec 3> out/left.life; echo >&3; : > out/left.held; while test -e out/left.held && test ! -e out/let_go; do sleep 0.05; done';
const alone = sh.run(['-c', 'sh -c \"$0\" > /dev/null 2>&1 < /dev/null & exec sleep 30', left], {{ signal }});
await held('out/member.held');
await held('out/left.held');
controller.abort();
const results = [await grouped, await alone];
await goes_on(results.map((result) => [result.kind, result.code, result.signal]));
"
                ),
            ),
        ],
    );
    let mut member = Lifeline::new(&fixtures, "out/member.life");
    let mut left = Lifeline::new(&fixtures, "out/left.life");
    let (run, printed) = GoingOn::start(&fixtures, &["--allow-run=sh", "--allow-run-write=sh:out"]);
    assert_eq!(
        printed,
        serde_json::json!([["aborted", 0, null], ["aborted", null, "SIGTERM"]])
    );
    member.await_gone("the group's member past the grace");
    // past the grace, what the child alone started still runs, until it's let go
    assert!(left.is_held("what the child in the run's group started"));
    std::fs::write(fixtures.0.join("out/let_go"), "").unwrap();
    left.await_gone("what the child in the run's group started");
    run.end();
}

/// A signal lets go of each call that's over: after a collection none of
/// their followers is left on it, while what follows it for a child still
/// running is, so its abort stops that child. And no signal keeps a run
/// going: one nothing will abort, nor an `AbortSignal.timeout`.
#[test]
fn a_signal_holds_no_call_that_s_over_and_no_run() {
    let fixtures = temp_fixtures(
        "spawn_abort_held",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';
const sh = spawn.program('sh');
const controller = new AbortController();
const { signal } = controller;
// the signal's own set of what follows it
const followers = () => {
\tconst key = Object.getOwnPropertySymbols(signal).find((key) => key.description === '[[dependentSignals]]');
\treturn signal[key]?.size ?? 0;
};
const running = sh.run(['-c', 'exec sleep 30'], { signal });
const child = await sh.start(['-c', 'exec sleep 30'], { stdio: 'ignore', signal });
for (let i = 0; i < 20; i++) {
\tawait sh.out(['-c', ':'], { signal });
\tawait (await sh.start(['-c', ':'], { stdio: 'ignore', signal })).closed;
\tawait sh.out(['-c', ':'], { signal, max_bytes: -1 }).catch(() => {});
}
const before = followers();
const until = Date.now() + 20000;
while (followers() > 2 && Date.now() < until) {
\tnew ArrayBuffer(50_000_000);
\tawait new Promise((resolve) => setTimeout(resolve, 0));
}
const after = followers();
controller.abort();
console.log(JSON.stringify([before > 2, after, (await running).kind, (await child.closed).kind]));
await sh.run(['-c', ':'], { signal: AbortSignal.timeout(600000) });
await sh.run(['-c', ':'], { signal: new AbortController().signal });
console.log('over');
",
        )],
    );
    let mut command = fgro_command(&["run", "--allow-run=sh", "main.js"]);
    command.current_dir(&fixtures.0);
    // a run a signal kept open would outlast this call's own bound
    let output = spawn(command, b"");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[true,2,\"aborted\",\"aborted\"]\nover\n"
    );
}

/// A `SIGTERM` to the run in the grace of an abort: the handler kills the
/// stopped child's group, which ignored its own, and the run ends by the
/// signal.
#[test]
fn a_signal_in_an_abort_s_grace_leaves_no_child() {
    let fixtures = temp_fixtures(
        "spawn_abort_signaled",
        &[
            ("out/.keep", ""),
            (
                "main.js",
                "import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
const controller = new AbortController();
const child = await spawn.program('sh').start(
\t['-c', 'trap \"\" TERM; exec 3> out/child.life; echo >&3; : > out/child.held; exec sleep 30'],
\t{ stdio: 'ignore', signal: controller.signal }
);
while (!(await fs.project.exists('out/child.held'))) await new Promise((resolve) => setTimeout(resolve, 5));
controller.abort();
// a later turn, the abort's `SIGTERM` sent by then
setTimeout(() => console.log('aborted'), 50);
console.log(await child.closed);
",
            ),
        ],
    );
    let mut child = Lifeline::new(&fixtures, "out/child.life");
    let mut command = std::process::Command::new("env");
    command.arg("--default-signal=INT,TERM,HUP");
    let mut command = support::wrapped_fgro_command(
        command,
        &[
            "run",
            "--allow-run=sh",
            "--allow-run-write=sh:out",
            "main.js",
        ],
    );
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut run = KillOnDrop(command.spawn().unwrap());
    let stdout = support::lines(run.stdout.take().unwrap());
    assert_eq!(stdout.recv_timeout(support::DEADLINE).unwrap(), "aborted\n");
    let status = std::process::Command::new("kill")
        .args(["-TERM", &run.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let status = support::wait_bounded("TERM", &mut run);
    assert_eq!(status.signal(), Some(SIGTERM), "{status}");
    child.await_gone("the child in its abort's grace");
    assert!(stdout.recv().is_err(), "`closed` settled first");
}
