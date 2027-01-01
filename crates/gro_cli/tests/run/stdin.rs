//! `@fuzdev/gro/stdin.ts` past what a differential case can hold: a read that
//! waits on a pipe nobody writes, however the run ends; what's left for a child
//! or the shell; a descriptor that's non-blocking or can't be read; a
//! terminal; and a package's import of it.

use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::support::{
    COLOR_VARS, DEADLINE, FGRO, KillOnDrop, Scratch, fgro_command, lines, spawn, wait_bounded,
};
use crate::{REFUSALS_FAIL, run_in, run_with, temp_fixtures};

/// How long a run with a read pending may take to end once it's told to, far
/// more than it takes and far less than [`DEADLINE`], when it's killed.
const PROMPTLY: Duration = Duration::from_secs(10);

/// Takes stdin's reader, so a script below begins with it.
const READS: &str = "import { stdin } from '@fuzdev/gro/stdin.ts';\n\
                     import { exit } from '@fuzdev/gro/exit.ts';\n\
                     const iterator = stdin[Symbol.asyncIterator]();\n\
                     const text = ({ done, value }) => (done ? null : new TextDecoder().decode(value));\n";

/// A project of `main.js`, [`READS`] then `body`.
fn project(name: &str, body: &str) -> Scratch {
    temp_fixtures(name, &[("main.js", &format!("{READS}{body}"))])
}

/// `main.js` of `fixtures` under `gro run` with `flags`, its output piped.
fn command(fixtures: &Scratch, flags: &[&str]) -> Command {
    let mut command = fgro_command(&[&["run"][..], flags, &["main.js"]].concat());
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// A read waiting on a pipe held open and never written holds back no way a
/// run ends: an `exit`, called as the read starts or once it waits, an
/// uncaught error, and a signal. Each is timed from the line the run prints
/// with its read pending.
#[test]
fn a_pending_read_never_holds_the_process() {
    let ends = [
        ("exit_at_once", "exit(3);\n", None, Some(3)),
        ("exit", "setTimeout(() => exit(3), 100);\n", None, Some(3)),
        (
            "throw",
            "setTimeout(() => {\n\tthrow new Error('thrown');\n}, 100);\n",
            None,
            Some(1),
        ),
        ("signal", "", Some("-TERM"), None),
    ];
    for (name, body, signal, code) in ends {
        let fixtures = project(
            &format!("stdin_held_{name}"),
            &format!("iterator.next();\nconsole.log('pending');\n{body}"),
        );
        let mut child = KillOnDrop(command(&fixtures, &[]).spawn().unwrap());
        // held until the run has ended
        let held = child.stdin.take().unwrap();
        let stdout = lines(child.stdout.take().unwrap());
        assert_eq!(
            stdout.recv_timeout(DEADLINE).unwrap(),
            "pending\n",
            "{name}"
        );
        let told = Instant::now();
        if let Some(signal) = signal {
            crate::support::signal(signal, child.id());
        }
        let status = wait_bounded(name, &mut child);
        assert!(told.elapsed() < PROMPTLY, "{name}: {:?}", told.elapsed());
        assert_eq!(status.code(), code, "{name}");
        drop(held);
    }
}

/// A pending read keeps the run going, awaited or not, and settles once its
/// bytes come, each `next()` with what one read finds.
#[test]
fn a_pending_read_keeps_the_run_until_its_bytes_come() {
    let fixtures = project(
        "stdin_waits",
        "iterator.next().then((first) => {\n\
         \tconsole.log(text(first));\n\
         \titerator.next().then((second) => console.log(text(second)));\n\
         });\n\
         console.log('pending');\n",
    );
    let mut child = KillOnDrop(command(&fixtures, &[]).spawn().unwrap());
    let mut stdin = child.stdin.take().unwrap();
    let stdout = lines(child.stdout.take().unwrap());
    let line = || stdout.recv_timeout(DEADLINE).unwrap();
    assert_eq!(line(), "pending\n");
    // it would have ended by now, had nothing held it
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().unwrap().is_none());
    stdin.write_all(b"one").unwrap();
    assert_eq!(line(), "one\n");
    stdin.write_all(b"two").unwrap();
    assert_eq!(line(), "two\n");
    // it ends with the pipe open, no read being asked for
    assert_eq!(wait_bounded("the run", &mut child).code(), Some(0));
}

/// A `return()` made while a `next()` is pending waits for it, so the chunk
/// that read takes is given out, not lost. After it nothing is read: the run
/// ends with the pipe open.
#[test]
fn a_return_waits_for_a_pending_read() {
    let fixtures = project(
        "stdin_return_waits",
        "iterator.next().then((first) => console.log(text(first)));\n\
         iterator.return().then(() => console.log('returned'));\n\
         console.log('pending');\n",
    );
    let mut child = KillOnDrop(command(&fixtures, &[]).spawn().unwrap());
    let mut stdin = child.stdin.take().unwrap();
    let stdout = lines(child.stdout.take().unwrap());
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "pending\n");
    // a `return()` that settles on its own would have by now
    let early = stdout.recv_timeout(Duration::from_millis(300));
    assert!(early.is_err(), "{early:?}");
    stdin.write_all(b"one").unwrap();
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "one\n");
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "returned\n");
    assert_eq!(wait_bounded("the run", &mut child).code(), Some(0));
}

/// Input past what one read takes comes whole and in order, in chunks of no
/// more than 64 KiB.
#[test]
fn a_large_input_comes_whole_in_bounded_chunks() {
    let fixtures = project(
        "stdin_large",
        "let size = 0;\n\
         let largest = 0;\n\
         let in_order = true;\n\
         for (let result = await iterator.next(); !result.done; result = await iterator.next()) {\n\
         \tlargest = Math.max(largest, result.value.length);\n\
         \tfor (const byte of result.value) in_order &&= byte === size++ % 251;\n\
         }\n\
         console.log(size, largest <= 65536, in_order);\n",
    );
    let input: Vec<u8> = (0..1_000_000_u32)
        .map(|at| u8::try_from(at % 251).unwrap())
        .collect();
    let output = spawn(command(&fixtures, &[]), &input);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1000000 true true\n",
        "{output:?}"
    );
}

/// Nothing is read ahead: a loop left at its first chunk leaves the rest of
/// a file to a child that inherits stdin, from where the chunk ended.
#[test]
fn what_a_loop_leaves_is_a_child_s_to_read() {
    let fixtures = temp_fixtures(
        "stdin_left",
        &[(
            "main.js",
            "import { spawn } from '@fuzdev/gro/spawn.ts';\n\
             import { stdin } from '@fuzdev/gro/stdin.ts';\n\
             let read = 0;\n\
             for await (const chunk of stdin) {\n\
             \tread = chunk.length;\n\
             \tbreak;\n\
             }\n\
             const rest = await spawn.program('cat').out_bytes([], { stdin: 'inherit' });\n\
             console.log(read, rest.stdout.length, rest.stdout.every((byte) => byte === 98));\n",
        )],
    );
    let file = fixtures.0.join("input");
    std::fs::write(&file, ["a".repeat(65536), "b".repeat(65536)].concat()).unwrap();
    let mut command = command(&fixtures, &["--allow-run=cat"]);
    command.stdin(std::fs::File::open(&file).unwrap());
    let child = command.spawn().unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "65536 65536 true\n",
        "{output:?}"
    );
}

/// A stdin something else made non-blocking, a socket here, is waited for
/// when it has nothing, and read once it does, to its end.
#[test]
fn a_nonblocking_stdin_is_waited_for() {
    let fixtures = project(
        "stdin_nonblocking",
        "const first = iterator.next();\n\
         console.log('pending');\n\
         console.log(text(await first), text(await iterator.next()));\n",
    );
    let (mut writer, reader) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    let mut command = command(&fixtures, &[]);
    command.stdin(OwnedFd::from(reader));
    let mut child = KillOnDrop(command.spawn().unwrap());
    drop(command);
    let stdout = lines(child.stdout.take().unwrap());
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "pending\n");
    std::thread::sleep(Duration::from_millis(300));
    writer.write_all(b"late").unwrap();
    drop(writer);
    assert_eq!(stdout.recv_timeout(DEADLINE).unwrap(), "late null\n");
    assert_eq!(wait_bounded("the run", &mut child).code(), Some(0));
}

/// A read the OS refuses, of a directory or of a descriptor open only for
/// writing, rejects with `StdioError` `io_error`, its target `stdin` and its
/// `cause` what the OS said, and ends the input; a stdin closed as the run
/// starts is empty, std having opened `/dev/null` there.
#[test]
fn a_read_that_fails_is_an_io_error_and_ends_the_input() {
    let fixtures = project(
        "stdin_fails",
        "const failed = await iterator.next().then(text, (error) =>\n\
         \t[error.name, error.kind, error.target, error.message, error.cause.message].join('; '));\n\
         console.log(failed, text(await iterator.next()));\n",
    );
    let ran = |redirect: &str| {
        let mut shell = Command::new("sh");
        shell
            .args(["-c", &format!("exec '{FGRO}' run main.js {redirect}")])
            .current_dir(&fixtures.0);
        String::from_utf8(spawn(shell, b"").stdout).unwrap()
    };
    let failed = "StdioError; io_error; stdin; io_error: stdin";
    // the run's box refuses a directory there before anything runs
    if !cfg!(feature = "snapshot") {
        assert_eq!(
            ran("< /"),
            format!("{failed}; Is a directory (os error 21) null\n")
        );
    }
    assert_eq!(
        ran("0> /dev/null"),
        format!("{failed}; Bad file descriptor (os error 9) null\n")
    );
    assert_eq!(ran("<&-"), "null null\n");
}

/// On a terminal `is_terminal` is `true` and a read gets a line once it's
/// entered, in a run that can start a program, whose process list may be its
/// own, and in one that can't.
#[test]
fn a_terminal_is_read_a_line_at_a_time() {
    let fixtures = project(
        "stdin_terminal",
        "console.log(stdin.is_terminal, JSON.stringify(text(await iterator.next())));\n",
    );
    for flags in ["", "--allow-run=cat "] {
        let mut script = Command::new("script");
        script
            .args(["-qec", &format!("'{FGRO}' run {flags}main.js"), "/dev/null"])
            .current_dir(&fixtures.0);
        for name in COLOR_VARS {
            script.env_remove(name);
        }
        script.env("NO_COLOR", "1");
        let output = spawn(script, b"typed\n");
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(shown.contains("true \"typed\\n\"\r\n"), "{flags}: {shown}");
        assert!(output.status.success(), "{flags}: {output:?}");
    }
}

/// A package's import of it is refused, naming the grant, until the policy
/// file accepts it, and the project's own is granted in the same run; `-A`
/// grants a package the project's.
#[test]
fn a_package_is_refused_stdin_until_it_s_accepted() {
    let files = [
        ("package.json", r#"{"name": "app", "type": "module"}"#),
        (
            "node_modules/dep/package.json",
            r#"{"name": "dep", "type": "module", "exports": "./index.js"}"#,
        ),
        (
            "node_modules/dep/index.js",
            "export const load = () => import('@fuzdev/gro/stdin.ts');\n",
        ),
        (
            "main.js",
            "import { stdin } from '@fuzdev/gro/stdin.ts';\n\
             import { load } from 'dep';\n\
             console.log(await load().then((ns) => ns.stdin === stdin, (error) => error.message));\n",
        ),
    ];
    let fixtures = temp_fixtures("stdin_package", &files);
    let run = run_in(&fixtures, "main.js");
    let refusal = format!(
        "cannot import '@fuzdev/gro/stdin.ts' from {}/node_modules/dep/index.js: it needs the \
         grant 'stdin', which package 'dep' isn't granted: gro.policy.json doesn't accept it\n",
        fixtures.url()
    );
    assert_eq!((run.code, &run.stdout), (1, &refusal));
    assert_eq!(
        run.stderr,
        format!(
            "error: import() refused: {refusal}{REFUSALS_FAIL}hint: set packages[\"dep\"].stdin \
             to true in the project's gro.policy.json to grant what packages imported\n"
        )
    );
    let run = run_with(&fixtures, &["-A"], "main.js", &[]);
    assert_eq!((run.code, run.stdout.as_str()), (0, "true\n"));
    std::fs::write(
        fixtures.0.join("gro.policy.json"),
        r#"{"packages": {"dep": {"stdin": true}}}"#,
    )
    .unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "true\n", "")
    );
}
