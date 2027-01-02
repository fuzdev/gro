//! The caps: a module's bytes, the envelope's bytes, V8's heap, the process's
//! memory, the inherited stack limit, and the timeout.

use std::fs::File;
use std::io::{PipeReader, Read as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::support::{self, KillOnDrop, Scratch};
use crate::{
    Eval, Output, eval, eval_long, eval_with, fixtures, long_timeout, memory_heavy_turn, parse,
    spawn, wrapped_command,
};

/// `size` bytes of a module whose first line is `first`, padded with a
/// comment.
fn padded_module(first: &str, size: usize) -> String {
    let mut source = format!("{first}\n//");
    source.push_str(&"x".repeat(size - source.len()));
    source
}

/// A module's source is capped at 16 MiB: one at the cap evaluates, and one
/// a byte over fails to load as `link`, naming the cap and the file, before
/// any of it is parsed or stripped (its syntax error, or its `enum`, isn't
/// reached), whether it's the entry or an import.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_module_past_its_byte_cap_fails_to_load() {
    // `gro_runtime::resolver::MAX_MODULE_SIZE`, which gro_runtime pins; a
    // literal keeps V8 out of this test binary
    let cap: usize = 16 << 20;
    let scratch = Scratch::new(
        "module_cap",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("importer.js", "export {default} from './over.js';\n"),
        ],
    );
    let write = |file: &str, first: &str, size: usize| {
        std::fs::write(scratch.0.join(file), padded_module(first, size)).unwrap();
    };
    write("at.js", "export default 'at the cap';", cap);
    write("over.js", "export default ) 'over';", cap + 1);
    write("over.ts", "enum E { A }", cap + 1);
    eval(&[&scratch.path("at.js")]).assert_value(&json!("at the cap"));
    for file in ["over.js", "over.ts"] {
        let run = eval(&[&scratch.path(file)]);
        run.assert_failed("link", 1);
        let url = format!("{}/{file}", scratch.url());
        assert!(
            run.message().contains(&format!(
                "cannot load {url}: the module is larger than 16 MiB, the cap on a module's \
                 source"
            )),
            "{}",
            run.message()
        );
        assert_eq!(run.envelope["error"]["specifier"], url.as_str());
    }
    let run = eval(&[&scratch.path("importer.js")]);
    run.assert_failed("link", 1);
    assert_eq!(
        run.envelope["error"]["specifier"],
        format!("{}/over.js", scratch.url()).as_str()
    );
    assert_eq!(
        run.envelope["error"]["importer"],
        format!("{}/importer.js", scratch.url()).as_str()
    );
}

/// The envelope is capped at 64 MiB: an envelope of exactly the cap is
/// written, one a byte over fails as `serialize`, naming the cap, and so
/// does a value whose JSON alone passes it, where the serializer stops
/// before reading the string.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn an_envelope_past_its_byte_cap_fails_as_serialize() {
    // strings of 64 MiB, and the envelope written around them
    let _turn = memory_heavy_turn();
    // `gro_runtime::eval::MAX_ENVELOPE_SIZE`, which gro_runtime pins; a
    // literal keeps V8 out of this test binary
    let cap: usize = 64 << 20;
    let scratch = Scratch::new(
        "envelope_cap",
        &[("package.json", r#"{"name": "p", "type": "module"}"#)],
    );
    let module = scratch.path("value.js");
    // the walk over a 64 MiB string is slow in a debug build
    let eval_repeat = |count: usize| {
        std::fs::write(&module, format!("export default 'x'.repeat({count});\n")).unwrap();
        eval_long(&[module.as_str()])
    };
    // the envelope around an empty string, so `count` x's make it that plus `count`
    let empty = eval_repeat(0);
    empty.assert_value(&json!(""));
    let around = empty.stdout.len() - 1;
    let at_cap = eval_repeat(cap - around);
    assert_eq!(at_cap.code, 0, "{}", at_cap.stderr);
    assert_eq!(at_cap.stdout.len() - 1, cap);
    assert_eq!(
        at_cap.envelope["value"].as_str().map(str::len),
        Some(cap - around)
    );
    let over = eval_repeat(cap - around + 1);
    over.assert_failed("serialize", 1);
    assert_eq!(
        over.message(),
        format!(
            "the envelope would be {} bytes, past 64 MiB, the envelope's cap, so the value isn't \
             written; write less data, and keep error messages and import specifiers short",
            cap + 1
        )
    );
    // the value's JSON alone past the cap: its quotes take it over
    let value_over = eval_repeat(cap - 1);
    value_over.assert_failed("serialize", 1);
    assert_eq!(
        value_over.message(),
        "$ takes the value's JSON past 64 MiB, the envelope's cap; write less data"
    );
    assert_eq!(value_over.envelope["error"]["at"], "$");
}

/// A failure's envelope is capped as a value's is, but keeps its kind: a
/// thrown error whose message alone passes 64 MiB fails as `module_threw`,
/// with no `access`, its message cut to 64 KiB and named by its length.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_failure_past_the_envelope_cap_keeps_its_kind() {
    // a message of 64 MiB, and its report copied out of the heap
    let _turn = memory_heavy_turn();
    let scratch = Scratch::new(
        "failure_cap",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("throw.js", "throw new Error('b'.repeat(64 << 20));\n"),
        ],
    );
    let run = eval_long(&[scratch.path("throw.js").as_str()]);
    run.assert_failed("module_threw", 1);
    assert!(run.stdout.len() < 128 << 10, "{}", run.stdout.len());
    let message = run.message();
    let (kept, note) = message.split_once('…').unwrap();
    assert_eq!(kept.len(), 64 << 10);
    assert!(
        kept.starts_with("Uncaught (in promise) Error: bbb"),
        "{}",
        &kept[..64]
    );
    let length: usize = note
        .strip_prefix(" (")
        .and_then(|note| note.strip_suffix(" bytes)"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(length > 64 << 20, "{length}");
    assert_eq!(run.envelope["access"], Value::Null);
}

/// The message of a heap stop, and of the out-of-memory backstop's
/// envelope.
const HEAP_STOPPED: &str = "the eval's heap reached its cap of 512 MiB, and the run was stopped";
pub const HEAP_BACKSTOP: &str = "the eval's heap reached its cap of 512 MiB with nothing left to \
                             give: one operation V8 can't stop ran out of memory, so the process \
                             exited";

/// The heap's cap: growth the interpreter can stop is stopped as `heap`
/// with the run's envelope; in one builtin call, which nothing stops, the
/// out-of-memory backstop writes its prepared `heap` envelope, with no
/// `access`, and exits 1, and under the JIT, which can run on past the stop,
/// either ends it ([`assert_jit_heap_end`]).
/// Run one after another, holding [`MEMORY_HEAVY`], so no two children hold
/// their heaps at once.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_heap_cap_fails_the_eval_as_heap() {
    let _turn = memory_heavy_turn();
    let run = eval_long(&["heap_grow.js"]);
    run.assert_failed("heap", 1);
    assert_eq!(run.message(), HEAP_STOPPED);
    assert_eq!(run.envelope["access"], json!({"dynamic": []}));
    for (args, stoppable) in [
        (&["heap_grow.js", "--jit"][..], true),
        (&["heap_builtin.js"], false),
        (&["heap_builtin.js", "--jit"], false),
    ] {
        let run = eval_long(args);
        if stoppable {
            assert_jit_heap_end(&run, args);
        } else {
            run.assert_failed("heap", 1);
            assert_eq!(run.message(), HEAP_BACKSTOP, "{args:?}");
            assert_eq!(run.envelope["access"], Value::Null, "{args:?}");
        }
        let id = fixtures().canonicalize().unwrap().join(args[0]);
        assert_eq!(
            run.envelope["entry"]["id"],
            id.to_str().unwrap(),
            "{args:?}"
        );
        assert_eq!(run.envelope["eval_protocol"], 3);
    }
}

/// A heap grown to the cap under the JIT fails as `heap` either way it
/// ends: V8 at times acts on the stop, and the run's envelope reports it,
/// with the run's `access`, and at times runs on past it to the
/// out-of-memory backstop, whose prepared envelope has none.
fn assert_jit_heap_end(run: &Eval, args: &[&str]) {
    run.assert_failed("heap", 1);
    let access = if run.message() == HEAP_STOPPED {
        json!({"dynamic": []})
    } else {
        assert_eq!(run.message(), HEAP_BACKSTOP, "{args:?}");
        Value::Null
    };
    assert_eq!(run.envelope["access"], access, "{args:?}");
}

/// How many times the string fixture runs: its heap, read once the run has
/// stopped, is at times all but empty, so a kind decided by a read of it
/// would fail some of the runs.
const HEAP_STRINGS_RUNS: usize = 8;

/// A heap stop is `heap` whatever the heap holds when it's stopped or after:
/// the kind comes from whether an array buffer's allocation failed and
/// whether the process's limit leaves the heap's cap in reach, never from a
/// read of the heap, which V8's collections change. Short strings grown to
/// the cap, jitless, leave a heap that is at times all but empty once the
/// run has stopped, so each of [`HEAP_STRINGS_RUNS`] runs must fail as
/// `heap`; a map grown with the JIT stops on one large table it grows into,
/// and the map, the module's, is garbage once the run is stopped. Either may end in the run's
/// envelope or the out-of-memory backstop's, both `heap`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_heap_stop_is_heap_however_the_heap_reads_after() {
    let _turn = memory_heavy_turn();
    let strings = std::iter::repeat_n(&["heap_strings.js"][..], HEAP_STRINGS_RUNS);
    for args in strings.chain([&["heap_map.js", "--jit"][..]]) {
        let run = eval_long(args);
        run.assert_failed("heap", 1);
        assert!(
            [HEAP_STOPPED, HEAP_BACKSTOP].contains(&run.message()),
            "{args:?}: {}",
            run.message()
        );
    }
}

/// The heap's cap is V8's heap only: an `ArrayBuffer` twice the cap is
/// made, since its bytes live outside the heap, within the process's memory
/// cap.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn array_buffer_memory_sits_outside_the_heap_cap() {
    let _turn = memory_heavy_turn();
    eval_long(&["heap_external.js"]).assert_value(&json!(1_073_741_824_u64));
}

/// `crypto.subtle.digest` hashes a buffer's bytes where they are: a buffer
/// of more than half the process's memory cap is hashed under it, which a copy
/// of the bytes would pass.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_digest_copies_none_of_the_bytes_it_hashes() {
    let _turn = memory_heavy_turn();
    eval_long(&["digest_large.js"]).assert_value(&json!(32));
}

/// The message of a run stopped by an allocation outside the heap, and of
/// the out-of-memory backstop's `memory` envelope.
const MEMORY_STOPPED: &str = "the eval ran out of memory outside the heap's cap: an allocation \
                              failed with the process at its memory cap of 2048 MiB, or a \
                              lower one its caller set, and the run was stopped";
const MEMORY_BACKSTOP: &str = "the eval ran out of memory outside the heap's cap: the process \
                               reached its memory cap of 2048 MiB, or a lower one its caller \
                               set, so it exited";

/// The messages of a heap stopped under a caller's data limit with no room
/// for its cap, by the run's envelope and the backstop's: 700 MiB and
/// 256 MiB, jitless, under the 800 MiB the heap's cap needs.
const OUT_OF_REACH_STOPPED: &str = "the eval's heap stopped growing under the process's data limit \
                                    of 700 MiB, below the 800 MiB its cap of 512 MiB needs with \
                                    the engine beside it, and the run was stopped";
const OUT_OF_REACH_BACKSTOP: &str = "the eval's heap stopped growing under the process's data \
                                     limit of 256 MiB, below the 800 MiB its cap of 512 MiB \
                                     needs with the engine beside it, so the process exited";

/// The process's memory cap, which `gro eval` sets on itself: an
/// `ArrayBuffer` its size can't be made, and the failed allocation, which the
/// isolate's allocator records before V8 runs the near-heap-limit callback
/// as though the heap were full, stops the run as `memory`, not `heap`,
/// jitless or with the JIT. Array buffers made first that hold most of the
/// cap leave the heap's pages to fail long before the heap nears its own,
/// with no callback, so jitless V8 runs out of memory and the out-of-memory
/// backstop writes its prepared `memory` envelope. A lower limit the caller
/// set stands, and one below what the heap's cap needs leaves the cap out of
/// reach: a heap that can't grow under it is `memory`, its message naming the limit and the
/// room the cap needs, whether the near-heap-limit callback stops the run
/// (a limit above what the heap at its cap takes) or the heap's pages run V8 out of memory
/// first, when the out-of-memory backstop writes its prepared envelope, with
/// no `access`, and exits 1 (a limit well under the heap's cap). Which of the two
/// a low limit ends in is whose page fails first: an allocation of the run's own
/// thread is retried through the callback, and a collection's isn't. So
/// `heap_chain.js` reached the backstop in every run measured, where `heap_grow.js`
/// is at times stopped as the array that holds the rest grows, on few or busy CPUs.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_memory_cap_fails_the_eval_as_memory() {
    let _turn = memory_heavy_turn();
    for args in [
        &["memory_external.js"][..],
        &["memory_external.js", "--jit"],
    ] {
        let run = eval_long(args);
        run.assert_failed("memory", 1);
        assert_eq!(run.message(), MEMORY_STOPPED, "{args:?}");
        assert_eq!(run.envelope["access"], json!({"dynamic": []}), "{args:?}");
    }
    let run = eval_long(&["memory_then_heap.js"]);
    run.assert_failed("memory", 1);
    assert_eq!(run.message(), MEMORY_BACKSTOP);
    assert_eq!(run.envelope["access"], Value::Null);
    // the caller's lower limits, set by util-linux's `prlimit` before it
    // runs `fgro`: 700 MiB, above where the heap nears its cap jitless, and
    // 256 MiB, under the heap's cap and above what the runtime takes to start
    let run = eval_under_data_limit(700 << 20, &["heap_grow.js"]);
    run.assert_failed("memory", 1);
    assert_eq!(run.message(), OUT_OF_REACH_STOPPED);
    assert_eq!(run.envelope["access"], json!({"dynamic": []}));
    let run = eval_under_data_limit(256 << 20, &["heap_chain.js"]);
    run.assert_failed("memory", 1);
    assert_eq!(run.message(), OUT_OF_REACH_BACKSTOP);
    assert_eq!(run.envelope["access"], Value::Null);
}

/// A caller's lower limit that still leaves the heap room for its cap, and
/// the engine room beside it (`gro_runtime`'s 800 MiB jitless, 1312 MiB with
/// the JIT), keeps a heap stopped at its cap `heap`: 1536 MiB, well above
/// either, as under `gro eval`'s own 2 GiB.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_lower_limit_with_room_for_the_heap_keeps_a_heap_stop_heap() {
    let _turn = memory_heavy_turn();
    let run = eval_under_data_limit(1536 << 20, &["heap_grow.js"]);
    run.assert_failed("heap", 1);
    assert_eq!(run.message(), HEAP_STOPPED);
    let args = ["heap_grow.js", "--jit"];
    assert_jit_heap_end(&eval_under_data_limit(1536 << 20, &args), &args);
}

/// The least data limit with room for the heap's cap jitless, 800 MiB:
/// `gro_runtime`'s room for the cap, its headroom, and the engine beside
/// them, stated as a literal, which keeps V8 out of this binary.
const HEAP_ROOM_JITLESS: u64 = 800 << 20;

/// The room `gro_runtime` leaves beside the heap's cap still holds what the
/// engine takes: under a data limit of exactly that room, jitless, a heap
/// grown to its cap is `heap`. An engine that came to need more than the room
/// before the heap nears its cap would fail one of the heap's pages first,
/// with no stop, and the run would end as `memory`, failing this test
/// (array buffers held before the heap grows show it, once they take more
/// than the room's spare). With the JIT, a heap page that fails is retried
/// through the near-heap-limit callback and reads as `heap` whatever took the
/// memory, so no run with the JIT shows the room outgrown.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_room_beside_the_heap_s_cap_holds_the_engine() {
    let _turn = memory_heavy_turn();
    let run = eval_under_data_limit(HEAP_ROOM_JITLESS, &["heap_grow.js"]);
    run.assert_failed("heap", 1);
    assert_eq!(run.message(), HEAP_STOPPED);
}

/// An eval of `args` under a data limit (`RLIMIT_DATA`) of `bytes`, soft and
/// hard, which util-linux's `prlimit` sets before it runs `fgro`, with
/// `--timeout` [`long_timeout`], as [`eval_long`] passes it: each fills the
/// heap or the memory the limit leaves.
fn eval_under_data_limit(bytes: u64, args: &[&str]) -> Eval {
    parse(spawn(under_data_limit(bytes, args), None))
}

/// The command [`eval_under_data_limit`] runs.
fn under_data_limit(bytes: u64, args: &[&str]) -> Command {
    let mut prlimit = Command::new("prlimit");
    prlimit.arg(format!("--data={bytes}:{bytes}"));
    let timeout = long_timeout();
    let args = [args, &["--timeout", &timeout]].concat();
    wrapped_command(prlimit, &args)
}

/// How many times [`the_backstop_s_envelope_lands_when_threads_run_out_together`]
/// runs its eval.
const BACKSTOP_RUNS: usize = 16;

/// The out-of-memory backstop's envelope lands when V8 runs out of memory
/// on several threads at once: under a data limit of 256 MiB, jitless, V8's
/// workers committing the heap's pages fail beside the run's thread, each
/// calling the backstop, and only the first writes and exits, so no other's
/// exit ends the process before the write lands. Stdout is a regular file,
/// where an exit cuts a write in progress (one to a pipe is cut only before
/// it starts), and the eval runs [`BACKSTOP_RUNS`] times, since how many
/// threads run out together, and when, varies from run to run. On few or busy CPUs the
/// near-heap-limit callback stops some of the runs first, whose envelope is
/// the run's own, so what each ends in is counted. `heap_chain.js` reached
/// the backstop but gives V8's workers too little to share to run out together.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_backstop_s_envelope_lands_when_threads_run_out_together() {
    let _turn = memory_heavy_turn();
    let scratch = Scratch::new("backstop_to_file", &[]);
    let stopped = OUT_OF_REACH_STOPPED.replace("700 MiB", "256 MiB");
    let mut backstops = 0;
    for run in 0..BACKSTOP_RUNS {
        let path = scratch.0.join(format!("{run}.json"));
        let output = support::spawn_to_file(
            under_data_limit(256 << 20, &["heap_grow.js"]),
            &[],
            File::create(&path).unwrap(),
        );
        let eval = parse(Output {
            code: output.status.code().expect("the eval exits, not killed"),
            stdout: std::fs::read_to_string(&path).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        });
        eval.assert_failed("memory", 1);
        if eval.message() == stopped {
            continue;
        }
        assert_eq!(eval.message(), OUT_OF_REACH_BACKSTOP, "run {run}");
        assert_eq!(eval.envelope["access"], Value::Null, "run {run}");
        backstops += 1;
    }
    assert!(backstops > 0, "no run reached the backstop");
}

/// Linux's `O_NONBLOCK` on `x86_64` and `aarch64`, `libc` being no dependency of
/// the tests.
const O_NONBLOCK: i32 = 0o4000;

/// The bytes a pipe holds room for at a time: a write larger than this is taken
/// in part when there's room for only some of it, and a smaller one whole or not
/// at all.
const PIPE_PAGE: usize = 4096;

/// The data limit the cases of a full stdout run `memory_then_heap.js` under,
/// `gro eval`'s own cap: its array buffers leave the heap's pages to fail long
/// before the heap nears its cap, so the out-of-memory backstop writes the
/// envelope, where `heap_grow.js` under a low limit is at times stopped by the
/// near-heap-limit callback instead, on a loaded machine.
const BACKSTOP_LIMIT: u64 = 2 << 30;

/// Resident memory `memory_then_heap.js` passes only as its heap grows, well
/// under what it has when it runs out.
const BACKSTOP_GROWN_KIB: u64 = 192 << 10;

/// An eval of `module` that ran out of memory and waits in the out-of-memory
/// backstop, its stdout a non-blocking pipe with `room` bytes left, and the
/// pipe's other end, with how many bytes were in it before the eval's.
fn held_backstop(module: &str, room: usize) -> (KillOnDrop, PipeReader, usize) {
    let (mut reader, writer) = std::io::pipe().unwrap();
    // opened again, so only the eval's end is non-blocking
    let writer = File::options()
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(format!("/proc/self/fd/{}", writer.as_raw_fd()))
        .unwrap();
    let filled = support::fill(&writer);
    reader.read_exact(&mut vec![0; room]).unwrap();
    let mut command = under_data_limit(BACKSTOP_LIMIT, &[module]);
    command
        .stdin(Stdio::null())
        .stdout(writer)
        .stderr(Stdio::null());
    let mut child = KillOnDrop(command.spawn().unwrap());
    // its heap has grown, and it has stopped computing
    let started = Instant::now();
    loop {
        let before = support::cpu_ticks(child.id());
        std::thread::sleep(Duration::from_millis(300));
        // one that gave up on the write has ended
        assert!(child.try_wait().unwrap().is_none(), "the eval didn't wait");
        let spent = support::cpu_ticks(child.id()) - before;
        if support::peak_rss_kib(child.id()) > BACKSTOP_GROWN_KIB && spent < 9 {
            break;
        }
        assert!(
            started.elapsed() < support::DEADLINE,
            "the eval never waited"
        );
    }
    (child, reader, filled - room)
}

/// The out-of-memory backstop's envelope reaches a slow reader whole through a
/// stdout something else made non-blocking, full before the eval writes: one
/// the pipe has no room for at all, and one larger than the room it has, which
/// takes the first page alone. It waits asleep, a reader that goes ends it with
/// its own exit code, and a signal ends it where nobody reads.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_backstop_s_envelope_waits_for_a_full_nonblocking_stdout() {
    let _turn = memory_heavy_turn();
    // the envelope names the module as it was asked for, in JSON two bytes for
    // each of these
    let deep = vec!["\"".repeat(200); 12].join("/");
    let source = std::fs::read_to_string(fixtures().join("memory_then_heap.js")).unwrap();
    let scratch = Scratch::new(
        "backstop_full_stdout",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (&format!("{deep}/memory_then_heap.js"), &source),
        ],
    );
    let long = scratch.path(&format!("{deep}/memory_then_heap.js"));
    for (module, room) in [("memory_then_heap.js", 0), (long.as_str(), PIPE_PAGE)] {
        let unhindered = spawn(under_data_limit(BACKSTOP_LIMIT, &[module]), None);
        assert_eq!(unhindered.code, 1);
        assert!(unhindered.stdout.len() > room);
        let (mut child, mut reader, before) = held_backstop(module, room);
        let mut read = Vec::new();
        reader.read_to_end(&mut read).unwrap();
        let status = support::wait_bounded("the eval", &mut child);
        let envelope = String::from_utf8(read.split_off(before)).unwrap();
        assert_eq!(envelope, unhindered.stdout);
        assert_eq!(status.code(), Some(1));
        let eval = parse(Output {
            code: 1,
            stdout: envelope,
            stderr: String::new(),
        });
        eval.assert_failed("memory", 1);
        assert_eq!(eval.message(), MEMORY_BACKSTOP);
    }
    let (mut child, reader, _) = held_backstop("memory_then_heap.js", 0);
    drop(reader);
    let status = support::wait_bounded("the eval", &mut child);
    assert_eq!(status.code(), Some(1));
    for (signal, number) in support::ENDING_SIGNALS {
        let (mut child, _reader, _) = held_backstop("memory_then_heap.js", 0);
        support::signal(&format!("-{signal}"), child.id());
        let status = support::wait_bounded("the eval", &mut child);
        assert_eq!(status.signal(), Some(number), "{signal}");
    }
}

/// A caller's large stack limit doesn't size the engine's threads: glibc
/// sizes a thread started without a size of its own (V8's platform
/// workers) by the `RLIMIT_STACK` the process inherited, each of those
/// stacks counted against the memory cap, so eval lowers the default first.
/// A 4 GiB stack limit, past the cap for one thread alone, set by
/// util-linux's `prlimit`, still gives the value, jitless or with the JIT.
/// An unlimited one, under which glibc takes a small default of its own
/// that eval keeps, is a smoke check that eval still starts.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_large_inherited_stack_limit_still_evaluates() {
    for stack in [(4_u64 << 30).to_string(), "unlimited".to_owned()] {
        for jit in [false, true] {
            let mut prlimit = Command::new("prlimit");
            prlimit.arg(format!("--stack={stack}:{stack}"));
            let args: &[&str] = if jit {
                &["value.js", "--jit"]
            } else {
                &["value.js"]
            };
            let run = parse(spawn(wrapped_command(prlimit, args), None));
            assert!(
                run.code == 0 && run.envelope["ok"] == true,
                "stack {stack}, jit {jit}: exit {}\n{}\n{}",
                run.code,
                run.stdout,
                run.stderr
            );
        }
    }
}

/// The timeout stops a loop that never ends, jitless or with the JIT, as
/// `timeout`, with a hint naming `--jit` only jitless.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_run_past_its_timeout_fails_as_timeout() {
    let run = eval(&["loop.js", "--timeout", "200"]);
    run.assert_failed("timeout", 1);
    assert_eq!(
        run.message(),
        "the eval ran past its timeout of 200 ms, and the run was stopped"
    );
    assert_eq!(
        run.envelope["error"]["hint"],
        "eval runs jitless unless asked, in V8's interpreter alone: --jit runs compute-heavy \
         code faster, or pass a longer --timeout"
    );
    let run = eval(&["loop.js", "--timeout", "200", "--jit"]);
    run.assert_failed("timeout", 1);
    assert!(
        run.envelope["error"].get("hint").is_none(),
        "{}",
        run.stdout
    );
}

/// The timeout stops `console.table` as it iterates a value, and no table is
/// printed, as one is of the value's own keys where its iterator throws.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_a_table_with_nothing_printed() {
    let run = eval(&["table_loop.js", "--timeout", "500"]);
    run.assert_failed("timeout", 1);
    assert!(!run.stderr.contains("row"), "{}", run.stderr);
}

/// The timeout stops a run inside a web script's first load
/// (`lazy_load_timeout.js`, a setter on `Object.prototype` the streams'
/// script reaches loops, having written to stderr that it was reached) as
/// it stops one anywhere else: the program's `catch` and `finally` around
/// the use never run, each looping where it would, and the eval fails as
/// `timeout` within a margin of it that covers the process's start and
/// exit. The run must reach the setter before the timeout fires, so the
/// timeout is seconds long, far wider than a scheduling stall on a loaded
/// machine; the fixture loops wherever it's stopped, so a longer one pins
/// the same stop.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_a_run_inside_a_lazy_load() {
    let timeout = Duration::from_secs(5);
    let started = Instant::now();
    let run = eval(&[
        "lazy_load_timeout.js",
        "--timeout",
        &timeout.as_millis().to_string(),
    ]);
    run.assert_failed("timeout", 1);
    let elapsed = started.elapsed();
    assert!(
        run.stderr.contains("in the load\n"),
        "the setter never ran: {}",
        run.stderr
    );
    assert!(
        elapsed < timeout + Duration::from_secs(10),
        "the run stopped {elapsed:?} after the eval started, past its {timeout:?} timeout"
    );
}

/// The timeout stops the serializer's walk, which runs no JS for a
/// terminate to stop: this value's walk would outlast the test, and the stop
/// comes promptly, within a margin of the timeout that covers the process's
/// start and exit.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_the_serializer_walk() {
    let timeout = Duration::from_millis(500);
    let started = Instant::now();
    let run = eval(&["walk.js", "--timeout", &timeout.as_millis().to_string()]);
    run.assert_failed("timeout", 1);
    let elapsed = started.elapsed();
    assert!(
        elapsed < timeout + Duration::from_secs(10),
        "the walk stopped {elapsed:?} after the eval started, past its {timeout:?} timeout"
    );
}

/// The timeout stops a run that waits with no JS running, as `timeout`, at
/// the deadline: with the JIT, a compile V8 works on in the background for
/// seconds (`slow_compile.js`) keeps the event loop polling with nothing for
/// the watchdog's terminate to stop. Each step the eval awaits fails at the
/// timeout: the drain, the module's evaluation, and a driver's evaluation,
/// call, and `after_drain`. The margin covers the process's start and exit,
/// and is well under the compile's own time, which a step that didn't race
/// the deadline would take.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_a_run_waiting_with_no_js_running() {
    let timeout = Duration::from_millis(500);
    let timeout_ms = timeout.as_millis().to_string();
    let message =
        format!("the eval ran past its timeout of {timeout_ms} ms, and the run was stopped");
    let slow_compile = std::fs::read_to_string(fixtures().join("slow_compile.js")).unwrap();
    let value = "export default 1;\n";
    let read = "export default (namespace) => namespace.default;\n";
    let cases = [
        ("drain", format!("slow_compile();\n{value}"), None),
        ("await", format!("await slow_compile();\n{value}"), None),
        (
            "driver evaluate",
            value.to_owned(),
            Some(format!("await slow_compile();\n{read}")),
        ),
        (
            "driver call",
            value.to_owned(),
            Some("export default async () => {\n\tawait slow_compile();\n};\n".to_owned()),
        ),
        (
            "driver after_drain",
            value.to_owned(),
            Some(format!("{read}export const after_drain = slow_compile;\n")),
        ),
    ];
    for (name, module, driver) in cases {
        let scratch = Scratch::new(
            "slow_compile",
            &[
                ("package.json", r#"{"name": "p", "type": "module"}"#),
                ("module.js", &format!("{slow_compile}{module}")),
                (
                    "driver.js",
                    &format!("{slow_compile}{}", driver.as_deref().unwrap_or("")),
                ),
            ],
        );
        let module = scratch.path("module.js");
        let driver = driver.map(|_| scratch.path("driver.js"));
        let mut args = vec![module.as_str(), "--jit", "--timeout", &timeout_ms];
        if driver.is_some() {
            args.extend(["--driver", "-"]);
        }
        let started = Instant::now();
        let run = eval_with(&args, driver.as_deref(), &[]);
        let elapsed = started.elapsed();
        run.assert_failed("timeout", 1);
        assert_eq!(run.message(), message, "{name}");
        assert!(
            elapsed >= timeout,
            "{name} stopped {elapsed:?} after the eval started, before its {timeout:?} timeout"
        );
        assert!(
            elapsed < timeout + Duration::from_secs(5),
            "{name} stopped {elapsed:?} after the eval started, past its {timeout:?} timeout"
        );
    }
}

/// A streaming compile whose source never settles leaves the eval nothing to
/// wait for: V8 starts no compile for it, so the drain ends at once, the
/// value taken, and a top-level `await` on it fails as one on any promise
/// nothing settles, neither at the timeout.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_streaming_compile_whose_source_never_settles_ends_the_eval() {
    eval(&["wasm_never_drain.js", "--jit"]).assert_value(&json!(1));
    let awaited = eval(&["wasm_never_await.js", "--jit"]);
    awaited.assert_failed("module_threw", 1);
    assert!(
        awaited
            .message()
            .starts_with("Top-level await promise never resolved\n"),
        "{}",
        awaited.message()
    );
}

/// A compile V8 runs in the background and settles still finishes within the
/// timeout: the race at the deadline leaves a wait that ends alone.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_background_compile_that_settles_completes_within_the_timeout() {
    eval(&["wasm_compile.js", "--jit", "--timeout", "5000"]).assert_value(&json!(true));
}

/// Evaluates the fixture `file` with its `spin` replaced by `ended`, so its
/// getter's reads end at once. Run before the fixture itself, it has what of the
/// binary the throw and a read run in memory, which the disk can take longer than
/// a timeout to read, so the fixture's getter is read before its timeout passes.
fn eval_with_reads_that_end(file: &str, spin: &str, ended: &str) -> Eval {
    let source = std::fs::read_to_string(fixtures().join(file)).unwrap();
    let ends = source.replace(spin, ended);
    assert_ne!(ends, source);
    let scratch = Scratch::new(
        file,
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("ends.js", &ends),
        ],
    );
    eval_long(&[&scratch.path("ends.js")])
}

/// The timeout stops JS that starts after the stop: an uncaught error's
/// `message` getter, read again as the error is converted, once the first
/// read was stopped, and the eval fails as `timeout` within a margin of it
/// that covers the process's start and exit. `getter_loop.js`'s getter never
/// returns, so a second read past the stop would run until the test kills it.
/// The getter says on stderr that a read started, or the timeout could have
/// stopped the eval before it. The same module with reads that end shows that
/// the report reads `message` again.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_a_getter_read_after_the_stop() {
    let run = eval_with_reads_that_end("getter_loop.js", "for (;;) {}", "return 'read';");
    run.assert_failed("module_threw", 1);
    assert!(
        run.stderr.matches("read started\n").count() > 1,
        "the report reads `message` once: {}",
        run.stderr
    );
    let timeout = Duration::from_secs(2);
    let started = Instant::now();
    let run = eval(&[
        "getter_loop.js",
        "--timeout",
        &timeout.as_millis().to_string(),
    ]);
    let elapsed = started.elapsed();
    run.assert_failed("timeout", 1);
    assert!(
        run.stderr.contains("read started\n"),
        "the getter never ran: {}",
        run.stderr
    );
    assert!(
        elapsed >= timeout,
        "the run stopped {elapsed:?} after the eval started, before its {timeout:?} timeout"
    );
    assert!(
        elapsed < timeout + Duration::from_secs(10),
        "the run stopped {elapsed:?} after the eval started, past its {timeout:?} timeout"
    );
}

/// A getter that ends stops at the timeout as one that never does: each read
/// of `getter_spin.js`'s `message` spins far past the timeout, then returns,
/// and the eval fails as `timeout` with no read having ended, the one the
/// stop cut and every one after it alike.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_timeout_stops_every_getter_read_that_outlasts_it() {
    let run = eval_with_reads_that_end("getter_spin.js", "1e9", "1");
    run.assert_failed("module_threw", 1);
    assert!(run.stderr.contains("read 1 ended\n"), "{}", run.stderr);
    let timeout = Duration::from_secs(2);
    let started = Instant::now();
    let run = eval(&[
        "getter_spin.js",
        "--timeout",
        &timeout.as_millis().to_string(),
    ]);
    let elapsed = started.elapsed();
    run.assert_failed("timeout", 1);
    assert!(
        run.stderr.contains("read 1 started\n"),
        "the getter never ran: {}",
        run.stderr
    );
    assert!(
        !run.stderr.contains("ended"),
        "a read ended past the stop: {}",
        run.stderr
    );
    assert!(
        elapsed >= timeout,
        "the run stopped {elapsed:?} after the eval started, before its {timeout:?} timeout"
    );
    assert!(
        elapsed < timeout + Duration::from_secs(10),
        "the run stopped {elapsed:?} after the eval started, past its {timeout:?} timeout"
    );
}
