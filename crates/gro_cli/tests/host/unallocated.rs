//! A copy of what a program passes a builtin, made where memory has no room
//! for it: the call fails as the Node module's does, and the run goes on.

use crate::support::{self, Scratch, spawn};

/// The run's data cap, in MiB.
const CAP_MIB: u64 = 1024;

/// What each script here starts with: `leave`, which holds all but `mib` of
/// what the run's data cap still allows, by the kernel's count of what the
/// run took so far, so what's free doesn't depend on how much the build and
/// its start reserved; `flat`, which has V8 lay a string out while it has the
/// room, since it ends the process where it has none; and `how`, which prints
/// what a call throws, by its label. Filling to a failed allocation instead
/// can leave V8 no room for its own collection, which ends the process.
const FILL: &str = "import { fs } from '@fuzdev/gro/fs.ts';
const MIB = 1 << 20;
const leave = async (mib) => {
\tconst status = await (await fs.open_dir('/proc')).read_text('self/status');
\tconst used = Number(/^VmData:\\s+(\\d+) kB$/m.exec(status)[1]);
\tglobalThis.held = new Uint8Array((CAP_MIB - mib) * MIB - used * 1024);
};
const flat = (string) => {
\tstring.charCodeAt(1);
\treturn string;
};
const how = async (label, call) => {
\ttry {
\t\tawait call();
\t\tconsole.log(`${label}: done`);
\t} catch (error) {
\t\tconsole.log(`${label}: ${error.name} ${error.kind ?? ''} ${(error.cause ?? error).message}`);
\t}
};
";

/// The script [`a_copy_that_can_t_allocate_throws_and_the_run_goes_on`]
/// runs: a string whose UTF-8 is twice its size in V8, and a view, each
/// larger than what's left, passed to every builtin that copies one, and to
/// three that only compare or quote it.
const COPIES: &str = "import { create_derive_key_hasher } from '@fuzdev/gro/blake3.ts';
import { env } from '@fuzdev/gro/env.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { stderr } from '@fuzdev/gro/stderr.ts';
import { stdout } from '@fuzdev/gro/stdout.ts';
import * as tsv from '@fuzdev/gro/tsv.ts';
const text = flat('\\u00e9'.repeat(32 * MIB));
const view = new Uint8Array(64 * MIB);
// two more ways V8 holds a string, each its own copy
const ascii = flat('a'.repeat(32 * MIB));
const wide = flat('\\u20ac'.repeat(16 * MIB));
// its UTF-8 fits, and the most its units could take doesn't
const mixed = flat('ab\\u20ac'.repeat(4 * MIB));
// its UTF-8 fits, and the table of its offsets doesn't
const comment = flat(`/*${'\\u00e9'.repeat(6 * MIB)}*/`);
const out = await fs.open_dir(`${fs.project.path}/out`);
await using file = await out.open_write('opened');
const tool = spawn.program('./tool');
const child = await tool.start([], { stdio: ['pipe', 'ignore', 'ignore'] });
const stack = tsv.create_ignore_stack();
await leave(28);
await how('stdout text', () => stdout.write(text));
await how('stdout ascii', () => stdout.write(ascii));
await how('stdout wide', () => stdout.write(wide));
await how('stdout view', () => stdout.write(view));
await how('stderr text', () => stderr.write(text));
await how('stderr view', () => stderr.write(view));
await how('fs text', () => out.write('kept', text));
await how('fs view', () => out.write('kept', view));
await how('fs refused', () => fs.project.write('kept', text));
await how('file text', () => file.write(text));
await how('file view', () => file.write(view));
await how('fs path', () => fs.project.stat(text));
await how('fs target', () => out.symlink('link', text));
await how('env name', () => env.get(text));
await how('spawn name', () => spawn.program(text));
await how('spawn env', () => spawn.program('./tool', { env: { GRO_VALUE: text } }));
await how('spawn arg', () => tool.run([text]));
await how('spawn stdin', () => tool.out([], { stdin: view }));
await how('child text', () => child.stdin.write(text));
await how('child view', () => child.stdin.write(view));
await how('blake3 context', () => create_derive_key_hasher(text));
await how('blake3 mixed', () => create_derive_key_hasher(mixed));
await how('tsv source', () => tsv.format_typescript(text));
await how('tsv offsets', () => tsv.parse_imports_typescript(comment));
await how('tsv option', () => tsv.format_typescript('', { [text]: 1 }));
await how('tsv value', () => tsv.format_typescript('', { sourceType: text }));
await how('spawn mode', () => tool.out([], { stdin: text }));
await how('tsv layer', () => stack.push_gitignore('', text));
await how('tsv anchor', () => stack.push_gitignore(text, ''));
await how('tsv path', () => stack.is_ignored(text, false));
await child.stdin.close();
console.log(await out.read_text('kept'));
";

/// What [`COPIES`] prints: a string's copy throws a `RangeError` of Node's
/// message for memory it can't allocate and a view's one of V8's for an
/// `ArrayBuffer`, but for a string `fs` writes, `io_error` with the first
/// as its cause. A string a builtin only compares or quotes is refused as a
/// short one is. A write `fs` refuses is refused before its data is copied,
/// and the file a failed write names is as it was.
const COPIED: &str = "stdout text: RangeError  Failed to allocate memory
stdout ascii: RangeError  Failed to allocate memory
stdout wide: RangeError  Failed to allocate memory
stdout view: RangeError  Array buffer allocation failed
stderr text: RangeError  Failed to allocate memory
stderr view: RangeError  Array buffer allocation failed
fs text: FsError io_error Failed to allocate memory
fs view: RangeError  Array buffer allocation failed
fs refused: FsError not_granted not_granted: PROJECT/kept
file text: FsError io_error Failed to allocate memory
file view: RangeError  Array buffer allocation failed
fs path: RangeError  Failed to allocate memory
fs target: RangeError  Failed to allocate memory
env name: RangeError  Failed to allocate memory
spawn name: RangeError  Failed to allocate memory
spawn env: RangeError  Failed to allocate memory
spawn arg: RangeError  Failed to allocate memory
spawn stdin: RangeError  Array buffer allocation failed
child text: RangeError  Failed to allocate memory
child view: RangeError  Array buffer allocation failed
blake3 context: RangeError  Failed to allocate memory
blake3 mixed: done
tsv source: RangeError  Failed to allocate memory
tsv offsets: RangeError  Failed to allocate memory
tsv option: TypeError  unknown format option '\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}…' (expected 'sourceType')
tsv value: TypeError  format option 'sourceType' must be 'script' or 'module' (got '\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}…')
spawn mode: TypeError  `stdin` is 'inherit', 'ignore', or a `Uint8Array`
tsv layer: RangeError  Failed to allocate memory
tsv anchor: RangeError  Failed to allocate memory
tsv path: RangeError  Failed to allocate memory
kept
";

/// How a script [`run_filled`] ran ended.
struct Filled {
    code: Option<i32>,
    /// Its stdout, its project's directory as `PROJECT`.
    stdout: String,
    stderr: String,
}

/// Runs `script` after [`FILL`] with `flags`, under a data cap of
/// [`CAP_MIB`] (`RLIMIT_DATA`, util-linux's `prlimit`), in a project that has
/// `tool`, a program that reads its stdin to its end, and `out/kept`.
fn run_filled(name: &str, flags: &[&str], script: &str) -> Filled {
    let project = Scratch::new(
        name,
        &[
            (
                "package.json",
                "{\"name\": \"filled\", \"type\": \"module\"}\n",
            ),
            (
                "main.js",
                &format!("{}{script}", FILL.replace("CAP_MIB", &CAP_MIB.to_string())),
            ),
            ("tool", "#!/bin/sh\nexec cat\n"),
            ("out/kept", "kept"),
        ],
    );
    project.make_executable("tool");
    let cap = CAP_MIB << 20;
    let mut prlimit = std::process::Command::new("prlimit");
    prlimit.arg(format!("--data={cap}:{cap}"));
    let args: Vec<&str> = [&["run", "--allow-read=/proc"], flags, &["main.js"]].concat();
    let mut command = support::wrapped_fgro_command(prlimit, &args);
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&project.0);
    let output = spawn(command, b"");
    Filled {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout)
            .unwrap()
            .replace(&project.path(""), "PROJECT/"),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Every builtin that copies a string or a view it's passed refuses one
/// that memory has no room for, and the run goes on, where Rust's own
/// answer to memory it can't have is to end the process.
#[test]
fn a_copy_that_can_t_allocate_throws_and_the_run_goes_on() {
    if !support::run_takes_a_proc_grant("a_copy_that_can_t_allocate_throws_and_the_run_goes_on") {
        return;
    }
    let flags = [
        "--allow-write=out",
        "--allow-env=GRO_VALUE",
        "--allow-run=./tool",
        "--allow-run-env=GRO_VALUE",
    ];
    let ran = run_filled("unallocated_copies", &flags, COPIES);
    assert_eq!(ran.stdout, COPIED, "exit {:?}: {}", ran.code, ran.stderr);
    // a refusal that was caught still fails the run
    assert_eq!(ran.code, Some(1), "{}", ran.stderr);
}

/// The console writes an ASCII line from V8's own bytes: one is printed
/// with room for the copies its inspection makes and for no other.
#[test]
fn a_console_line_is_written_without_a_copy() {
    if !support::run_takes_a_proc_grant("a_console_line_is_written_without_a_copy") {
        return;
    }
    let script = "const line = flat('a'.repeat(16 * MIB));\nawait leave(73);\nconsole.log(line);\n";
    let ran = run_filled("unallocated_line", &[], script);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(ran.stdout.len(), (16 << 20) + 1);
}

/// The script [`a_joined_string_is_laid_out_before_its_copy`] runs: two
/// strings joined, which V8 copies into one once it's read, with room for
/// that and for its UTF-8, and none for the most its units could take
/// beside them.
const JOINED: &str = "import { create_derive_key_hasher } from '@fuzdev/gro/blake3.ts';
const joined = flat('a'.repeat(16 * MIB)) + flat('b'.repeat(16 * MIB));
await leave(80);
await how('joined', () => create_derive_key_hasher(joined));
";

/// V8 lays a joined string out before memory for its copy is taken, since it
/// ends the process where it has no room to.
#[test]
fn a_joined_string_is_laid_out_before_its_copy() {
    if !support::run_takes_a_proc_grant("a_joined_string_is_laid_out_before_its_copy") {
        return;
    }
    let ran = run_filled("unallocated_joined", &[], JOINED);
    assert_eq!(
        ran.stdout, "joined: done\n",
        "exit {:?}: {}",
        ran.code, ran.stderr
    );
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
}
