//! Console output, the global names, the clock, the event loop and output that ends
//! whole, a sibling import, an `import.defer()` with an async dependency, and
//! `structuredClone` held to Node's.

use std::process::Stdio;

use crate::support::{
    LAZY_STACK_CASES, assert_swept, fgro_command, take_trusted, take_unboxed, web_crypto_expected,
    web_random_expected,
};
use crate::{
    REFUSALS_FAIL, fgro_with_env, fixtures, fixtures_frame_url, fixtures_url, run, run_in,
    run_under_a_data_cap, temp_fixtures,
};

#[test]
fn console_writes_log_to_stdout_and_warn_and_error_to_stderr() {
    let run = run("console.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "log 1 { a: [ 1, \"two\" ] }\ninfo\n");
    assert_eq!(run.stderr, "warn\nerror Map(1) { \"k\" => 1 }\n");
}

/// `console.table` makes rows of the own keys of a value whose iterator throws,
/// a `Proxy` around a `Headers`, a `FormData`, or a `Map` among them, and prints
/// none of what the object behind the `Proxy` holds.
#[test]
fn a_table_of_what_cant_be_iterated_is_its_own_keys() {
    let run = run("console_table.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let expected = std::fs::read_to_string(fixtures().join("console_table.txt")).unwrap();
    assert_eq!(run.stdout, expected);
    assert!(!run.stdout.contains("the-secret"), "{}", run.stdout);
}

/// `console.trace` writes what it's given and the stack to stderr, formatted
/// by an op of its own, which no other method calls.
#[test]
fn console_trace_writes_its_stack_to_stderr() {
    let run = run("console_trace.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "Trace: trace 1\n    at {}/console_trace.js:1:9\n",
            fixtures_frame_url()
        )
    );
}

#[test]
fn top_level_await() {
    let run = run("top_level_await.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "awaited 7\n");
}

/// A top-level `await` on a promise nothing settles ends the run once the
/// event loop drains, exit 1, rather than hanging or exiting 0.
#[test]
fn an_unsettled_top_level_await_exits_1() {
    let run = run("top_level_await_unsettled.js");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "error: Top-level await promise never resolved\n    at \
             {}/top_level_await_unsettled.js:3:1\n",
            fixtures_url()
        )
    );
}

#[test]
fn event_loop_drains_timers() {
    let run = run("timers.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "sync\nmicrotask\ntick 1\ntick 2\ntick 3\ntimeout\n"
    );
}

/// A console write whose reader has left (`EPIPE`, a run piped to `head`)
/// is dropped, and the run goes on to its own exit code, writing to the
/// other stream, stdout's or stderr's; a write that fails otherwise, to a
/// full disk, throws an `Error` naming the stream.
#[test]
fn a_console_write_is_dropped_when_its_reader_left_and_throws_otherwise() {
    let fixtures = temp_fixtures(
        "closed_stream",
        &[(
            "main.js",
            "import {set_exit_code} from '@fuzdev/gro/exit.ts';\n\
             for (let i = 0; i < 3; i++) console.log('out', i);\n\
             console.error('err');\nconsole.log('out', 3);\nconsole.error('err', 2);\n\
             set_exit_code(3);\n",
        )],
    );
    let closed = |stderr: bool| {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let mut command = fgro_command(&["run", "main.js"]);
        command.current_dir(&fixtures.0).stdin(Stdio::null());
        if stderr {
            command.stdout(Stdio::piped()).stderr(writer);
        } else {
            command.stdout(writer).stderr(Stdio::piped());
        }
        let output = command.output().unwrap();
        let other = if stderr { output.stdout } else { output.stderr };
        (output.status.code(), String::from_utf8(other).unwrap())
    };
    assert_eq!(closed(false), (Some(3), "err\nerr 2\n".to_owned()));
    assert_eq!(
        closed(true),
        (Some(3), "out 0\nout 1\nout 2\nout 3\n".to_owned())
    );

    let mut command = fgro_command(&["run", "main.js"]);
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(
            std::fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .unwrap(),
        );
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let dir = fixtures.frame_url();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with(
            "error: Uncaught (in promise) Error: failed to write to stdout: No space left on \
             device (os error 28)\n    at "
        ),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(&format!("\n    at {dir}/main.js:2:37\n")),
        "{stderr}"
    );
}

/// What a run printed is whole when stdout is a file, as when it's a
/// pipe: the process exits without tearing its runtime down, and each of
/// the console's writes was made when it was called, none left for the
/// end.
#[test]
fn output_to_a_file_is_whole_when_the_run_ends() {
    let fixtures = temp_fixtures(
        "output_file",
        &[(
            "main.js",
            "for (let i = 0; i < 3000; i++) console.log('line', i);\n\
             setTimeout(() => console.log('last'), 1);\n",
        )],
    );
    let expected: String = (0..3000)
        .map(|i| format!("line {i}\n"))
        .chain(["last\n".to_owned()])
        .collect();
    let path = fixtures.0.join("out.txt");
    let mut command = fgro_command(&["run", "main.js"]);
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&path).unwrap());
    let output = command.output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, "");
    let written = std::fs::read_to_string(&path).unwrap();
    assert_eq!(written.len(), expected.len());
    assert_eq!(written, expected);
    assert_eq!(run_in(&fixtures, "main.js").stdout, expected);
}

/// What a program printed before `exit` is whole, to a pipe and to a
/// file: the console writes when it's called, and the process ends with
/// nothing of its own left to write.
#[test]
fn output_before_exit_is_whole() {
    let fixtures = temp_fixtures(
        "exit_output",
        &[(
            "main.js",
            "import {exit} from '@fuzdev/gro/exit.ts';\n\
             for (let i = 0; i < 3000; i++) console.log('line', i);\n\
             console.error('to stderr');\nexit(4);\nconsole.log('after');\n",
        )],
    );
    let lines: Vec<String> = (0..3000).map(|i| format!("line {i}")).collect();
    let expected = format!("{}\n", lines.join("\n"));
    let path = fixtures.0.join("out.txt");
    let mut command = fgro_command(&["run", "main.js"]);
    command
        .current_dir(&fixtures.0)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&path).unwrap());
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "to stderr\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 4);
    assert_eq!(run.stdout, expected);
    assert_eq!(run.stderr, "to stderr\n");
}

#[test]
fn host_internals_are_not_visible() {
    let run = run("globals.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.trim_end(),
        concat!(
            r#"{"deno":"undefined","bootstrap":"undefined","deno_core":"undefined","#,
            r#""own":[],"enumerable":[],"fetch":"undefined","report_error":"undefined","#,
            r#""web":["function","function","function","function","function","function","object","function"]}"#,
        )
    );
}

/// What `Intl` and `Temporal` answer from the ICU data linked into V8,
/// where `src/authority_map.json` pins only their members: a locale's dates,
/// months, numbers, plurals, collation, word segments, and region names,
/// a time zone's offset, values `Intl.supportedValuesOf` lists, and
/// `Temporal`'s zones, arithmetic, formats, and calendars, `Temporal.Now`
/// whole, as a run leaves it and eval doesn't. Every call names its locale
/// and time zone, so a run under another host's prints the same.
#[test]
fn intl_and_temporal_answer_from_the_linked_icu_data() {
    const EXPECTED: &str = "date=\"1/1/1970\"\n\
        months=[\"janvier\",\"1\u{6708}\",\"\u{64a}\u{646}\u{627}\u{64a}\u{631}\"]\n\
        tokyo_hour=\"09\"\n\
        numbers=[\"1.234.567,891\",\"12,34,567.891\"]\n\
        plural=\"two\"\n\
        collation=[[\"a\",\"\u{e4}\",\"z\"],[\"a\",\"z\",\"\u{e4}\"]]\n\
        segments=[\"\u{4eca}\u{65e5}\",\"\u{306f}\",\"\u{6674}\u{308c}\"]\n\
        region=\"Japan\"\n\
        supported_locales=[\"fr\",\"ja\",\"ar\"]\n\
        supported_values=[true,true,true,true,true,true]\n\
        temporal_now=[\"instant\",\"plainDateISO\",\"plainDateTimeISO\",\"plainTimeISO\",\
        \"timeZoneId\",\"zonedDateTimeISO\"]\n\
        temporal_instant=true\n\
        temporal_zoned=\"1970-01-01T09:00:00+09:00[Asia/Tokyo]\"\n\
        temporal_add=\"2025-02-28\"\n\
        temporal_locale=\"15. Januar\"\n\
        temporal_era=\"reiwa\"\n";
    let run = run("intl.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, EXPECTED);
    let elsewhere = fgro_with_env(
        &["run", "intl.js"],
        &[
            ("TZ", "Asia/Kolkata"),
            ("LANG", "ar_EG.UTF-8"),
            ("LC_ALL", "ar_EG.UTF-8"),
        ],
    );
    assert!(elsewhere.status.success(), "{elsewhere:?}");
    assert_eq!(String::from_utf8(elsewhere.stdout).unwrap(), EXPECTED);
}

#[test]
fn web_globals_work() {
    let run = run("web_globals.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "url=file:///a/b?q=1#h\nsearch=a=1&b=x+y\npattern=7\nencoding=4\nbase64=gro\nclone=2\n\
         dom_exception=AbortError\nevent=pong\nabort=true\nblob=abc\nfile=f.txt\n\
         stream=streamed\ncompression=150\nperformance=true\n"
    );
}

/// Every web global's constructor and a method or two, the console's
/// methods after them, with the output pinned in `web_surface.txt`: the ops
/// and classes the globals' code calls are called through it, so one the
/// runtime didn't register fails here where it's called. An op a script
/// reads and no global reaches (a message port's, a stream resource's) is
/// held only to being a function, by `gro_runtime`'s tests.
#[test]
fn every_web_global_works() {
    let run = run("web_surface.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let expected = std::fs::read_to_string(fixtures().join("web_surface.txt")).unwrap();
    assert_eq!(run.stdout, expected);
}

/// `crypto.subtle.digest` as Node's, but for the lines
/// `web_crypto_expected` names: SHA-1 and the SHA-2 digests of a
/// corpus, a name matched ASCII case-insensitively, the shape of `crypto`
/// with its `Symbol.toStringTag`s, a detached or out-of-bounds buffer read
/// as no bytes, the bytes read when the call runs, and every refusal's
/// class, code, and text, rejected in Node's order, never thrown.
#[test]
fn crypto_subtle_digest_is_nodes_but_where_it_says() {
    let run = run("web_crypto.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut expected = web_crypto_expected().join("\n");
    expected.push('\n');
    assert_eq!(run.stdout, expected);
}

/// `crypto.getRandomValues` and `crypto.randomUUID` as Node's, but for the
/// lines `web_random_expected` names: every integer-type typed array filled
/// in place, a view's own bytes alone, the 65,536-byte bound, a detached
/// view returned as it is, version 4 UUIDs, the members' shape, and every
/// refusal's class, code, and text in Node's order.
#[test]
fn crypto_random_is_nodes_but_where_it_says() {
    let run = run("web_random.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut expected = web_random_expected().join("\n");
    expected.push('\n');
    assert_eq!(run.stdout, expected);
}

/// The lines of `structured_clone.txt`, what Node prints for
/// `structured_clone.js`, that gro prints otherwise, by design, with gro's:
/// the options' errors in `deno_web`'s words; a `ReadableStream` refused as
/// not transferable, since only a `MessageChannel`, which gro lacks, could
/// carry one; an item after a buffer V8 can't detach checked first,
/// since nothing short of transferring a buffer tells whether it can be; a
/// listed buffer the value's own code moved elsewhere while it serialized
/// refused, by choice, where Node clones an empty buffer, or, for a buffer
/// the value doesn't hold, returns as though it weren't listed; a stream in
/// the value refused in the words of any object with no clone, where Node's
/// ask for it to be listed, which gro refuses; an `ErrorEvent` cloned as the
/// plain object any other event clones as; the listed buffers left whole when
/// an exception's `stack` can't be cloned; a `QuotaExceededError` as a
/// `DOMException` of its name; and an object whose prototype the program
/// replaced told by the one it has now.
const STRUCTURED_CLONE_DIFFERS: &[(&str, &str)] = &[
    (
        "bad_stream",
        "DOMException DataCloneError: Found invalid value in transferList. | 8 false",
    ),
    (
        "bad_not_an_object",
        "TypeError TypeError: Failed to execute 'structuredClone': 'transfer' of \
         'StructuredSerializeOptions' (Argument 2), index 1 is not an object | 8 false",
    ),
    (
        "bad_wasm_memory_then_object",
        "DOMException DataCloneError: Found invalid value in transferList.",
    ),
    (
        "detached_while_serializing",
        "DOMException DataCloneError: An ArrayBuffer is detached and could not be cloned. | 8 true",
    ),
    (
        "detached_by_a_nested_clone",
        "DOMException DataCloneError: An ArrayBuffer is detached and could not be cloned. | 8 true",
    ),
    (
        "detached_while_serializing_not_in_value",
        "DOMException DataCloneError: An ArrayBuffer is detached and could not be cloned. | 8 \
         true 8 false",
    ),
    (
        "detached_by_a_nested_clone_not_in_value",
        "DOMException DataCloneError: An ArrayBuffer is detached and could not be cloned. | 8 \
         true 8 false",
    ),
    (
        "quota_exceeded",
        "DOMException QuotaExceededError 22 undefined",
    ),
    ("readable", UNCLONEABLE),
    ("writable", UNCLONEABLE),
    ("transform", UNCLONEABLE),
    ("error_event", "returned | returned | 0"),
    (
        "exception_stack_detaches",
        "DOMException DataCloneError: An ArrayBuffer is detached and could not be cloned. | true",
    ),
    (
        "exception_stack_throws",
        "RangeError RangeError: from a getter | 8",
    ),
    (
        "exception_stack_holds_a_throw",
        "RangeError RangeError: from a getter | 8",
    ),
    (
        "exception_stack_is_a_function",
        "DOMException DataCloneError: () => {} could not be cloned. | 8",
    ),
    ("swapped_headers", "Object undefined"),
    ("swapped_blob_proxied", "Object undefined"),
    (
        "swapped_blob",
        "DataCloneError: Cannot clone object of unsupported type.",
    ),
    ("swapped_exception", "Error "),
    (
        "options_string",
        "TypeError TypeError: Failed to execute 'structuredClone': Argument 2 can not be \
         converted to a dictionary",
    ),
    (
        "transfer_null",
        "TypeError TypeError: Failed to execute 'structuredClone': 'transfer' of \
         'StructuredSerializeOptions' (Argument 2) can not be converted to sequence.",
    ),
    (
        "transfer_number",
        "TypeError TypeError: Failed to execute 'structuredClone': 'transfer' of \
         'StructuredSerializeOptions' (Argument 2) can not be converted to sequence.",
    ),
    (
        "no_value",
        "TypeError TypeError: Failed to execute 'structuredClone': 1 argument required, but \
         only 0 present",
    ),
];

/// The refusal of an object that has no clone, passed on its own and in a
/// value, the listed buffer beside it left whole.
const UNCLONEABLE: &str = "DOMException DataCloneError: Cannot clone object of unsupported type. | \
     DOMException DataCloneError: Cannot clone object of unsupported type. | 8";

/// `structuredClone` as Node's, but for [`STRUCTURED_CLONE_DIFFERS`]: a
/// transfer detaches what it moves, a view's buffer and a nested one
/// included, and the clone holds the bytes; a bad transfer list or a value
/// that fails to clone leaves every buffer attached, with Node's error, what
/// the value's own code throws thrown as it is; a `SharedArrayBuffer` clones
/// as one sharing its memory; a `WebAssembly.Module`, a `Blob`, a `File`, and
/// a `DOMException` clone as themselves wherever they are, an object on the
/// last's `stack` one with the same object in the value; an object of the
/// platform's with no clone is refused wherever it is; `deno_core`'s
/// host-object key is a key like any other; and no trap of a proxy in the
/// value runs.
#[test]
fn structured_clone_is_nodes_but_where_it_says() {
    let run = run("structured_clone.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let node = std::fs::read_to_string(fixtures().join("structured_clone.txt")).unwrap();
    let mut expected = String::new();
    let mut differs_used = 0;
    for line in node.lines() {
        let (name, _) = line.split_once('=').unwrap();
        let differs = STRUCTURED_CLONE_DIFFERS
            .iter()
            .find(|(differs, _)| *differs == name);
        let line = match differs {
            Some((_, gro)) => {
                differs_used += 1;
                format!("{name}={gro}")
            }
            None => line.to_owned(),
        };
        expected.push_str(&line);
        expected.push('\n');
    }
    assert_eq!(differs_used, STRUCTURED_CLONE_DIFFERS.len());
    assert_eq!(run.stdout, expected);
}

/// A clone whose serialization fails keeps none of the buffers it was
/// handed: failed clones of 6 GiB of buffers, an `ArrayBuffer` in the
/// transfer list and a `SharedArrayBuffer` in the value, with a transfer
/// list and without, each buffer dropped after, run under a 1 GiB data cap
/// ([`run_under_a_data_cap`]). A buffer a failed clone kept
/// for a deserialization that never comes would pile up and end the
/// process.
#[test]
fn failed_structured_clones_stay_within_a_data_cap() {
    let run = run_under_a_data_cap("structured_clone_failed.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "192\n");
}

/// A clone written and not read back, for want of memory, throws V8's error
/// and leaves the buffers it lists attached.
#[test]
fn a_structured_clone_with_no_memory_to_read_it_moves_nothing() {
    let run = run_under_a_data_cap("structured_clone_unread.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "Error: Unable to deserialize cloned data. | false 7\n8 true\n"
    );
}

/// A lone `Uint8Array` on a buffer longer than V8's format holds is refused
/// in V8's words, where a copy made without the format is one gro would
/// have to refuse itself.
#[test]
fn a_structured_clone_of_bytes_past_the_format_is_refused() {
    let run = run("structured_clone_long.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "DataCloneError: #<ArrayBuffer> could not be cloned.\n"
    );
}

/// A lone `Uint8Array` on a buffer longer than a C `int` holds clones whole,
/// through `structuredClone` and a `Response`'s `clone()`, its copy the
/// caller's bytes on both sides of each span it's copied in. It runs with
/// none of the harness's bounds, whose memory it's past.
#[test]
#[ignore = "copies 2 GiB twice: `cargo test -p gro_cli --test run -- --ignored \
            a_structured_clone_of_two_gib`, with 6 GiB of memory free"]
fn a_structured_clone_of_two_gib_is_whole() {
    let mut command = fgro_command(&["run", "structured_clone_spans.js"]);
    command.current_dir(fixtures());
    take_unboxed(&mut command);
    take_trusted(&mut command);
    let output = command.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{}: {stderr}", output.status);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "5 9 2147483725 1 2 3 4 5\nbody 16 2147483725 1 2 3 4 5\n"
    );
}

/// A clone cut short of stack, wherever that is, throws the engine's
/// `RangeError` and leaves the buffers it lists attached and whole; one that
/// returns is whole.
#[test]
fn a_structured_clone_cut_short_of_stack_moves_nothing() {
    let run = run("structured_clone_stack.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "{\"cut_short\":true,\"whole\":true,\"wrong\":[]}\n"
    );
}

/// A clone reads and writes nothing a program can patch: with accessors on
/// `Object.prototype` and `Array.prototype` under names and indexes a clone
/// could touch, and in place of the members of the intrinsics' and the web
/// classes' prototypes, each kind of value clones, or is refused, as it is
/// in an untouched realm, and no accessor is called, but for the array
/// iterator a `File`'s constructor calls, left alone for that case.
#[test]
fn a_structured_clone_calls_nothing_a_program_patched() {
    let run = run("structured_clone_patched.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "plain: two 3 3\n\
         map: true\n\
         error: TypeError: no\n\
         exception: AbortError: no 20\n\
         framed: 1 true true false true\n\
         blob: 4 a/b four\n\
         file: true name c/d 5 fourfive\n\
         module: true\n\
         shared: 4\n\
         transfer: 8 true\n\
         url: DataCloneError: Cannot clone object of unsupported type.\n\
         headers: DataCloneError: Cannot clone object of unsupported type.\n\
         stream: DataCloneError: Cannot clone object of unsupported type.\n\
         pattern: DataCloneError: Cannot clone object of unsupported type.\n\
         function: DataCloneError: f() {} could not be cloned.\n\
         bad_list: DataCloneError: Found invalid value in transferList.\n\
         called: \n"
    );
}

/// The time origin is set per process, so two runs differ, and it agrees with
/// the wall clock: `timeOrigin + now()` is `Date.now()` within a second. A
/// time origin baked into a snapshot fails both.
#[test]
fn time_origin_is_per_process() {
    let origin_and_drift = || {
        let run = run("time_origin.js");
        assert_eq!(run.code, 0, "{}", run.stderr);
        let line = run.stdout.trim_end();
        let field = |name: &str| -> f64 {
            let start = line.find(&format!("\"{name}\":")).unwrap() + name.len() + 3;
            let end = line[start..].find([',', '}']).unwrap() + start;
            line[start..end].parse().unwrap()
        };
        (field("origin"), field("drift"))
    };
    let (first, first_drift) = origin_and_drift();
    let (second, second_drift) = origin_and_drift();
    assert!(first < second, "{first} then {second}");
    for drift in [first_drift, second_drift] {
        assert!(drift.abs() < 1000.0, "drift {drift} ms");
    }
}

#[test]
fn static_import_of_a_sibling() {
    let run = run("import_static.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "static sibling\n");
}

#[test]
fn dynamic_import_of_a_sibling() {
    let run = run("import_dynamic.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "dynamic sibling true\n");
}

/// An `import.defer()` of a module with an async dependency evaluates the
/// dependency first, then settles with the deferred namespace, and the
/// deferred module itself evaluates at its namespace's first property
/// access, as the import defer proposal orders it. `deno_core` settled such
/// an import as an evaluation-phase one, asserting the module evaluated, and
/// aborted the process (`deno_core` patched, `vendor/README.md`).
#[test]
fn an_import_defer_settles_after_its_async_dependency() {
    let run = run("import_defer_async.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "returned\ndep started\ndep ended\nsettled\naccessing\ndeferred evaluated\nvalue async\n"
    );
    assert_eq!(run.stderr, "");
}

/// An `import.defer()` whose async dependency a timer resumes settles in a
/// later turn of the event loop, with the deferred namespace.
#[test]
fn an_import_defer_settles_after_a_timer_resumes_its_async_dependency() {
    let run = run("import_defer_timer.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "dep started\ndep ended\nsettled\ndeferred evaluated\nvalue timer\n"
    );
    assert_eq!(run.stderr, "");
}

/// An `import.defer()` whose async dependency throws rejects with what it
/// threw, and the deferred module never evaluates.
#[test]
fn an_import_defer_rejects_when_its_async_dependency_throws() {
    let run = run("import_defer_rejects.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "dep started\nrejected dep failed\n");
    assert_eq!(run.stderr, "");
}

/// The imports of a module an `import()` loads resolve with no JS frame on
/// the stack, which the check for code compiled from a string must survive
/// (reading a frame of an empty stack trace crashes the process); an
/// `import()` in such code is refused, a `TypeError` the program catches,
/// which fails the run, listed once on stderr, naming no importer.
#[test]
fn dynamic_import_of_a_module_with_imports_and_from_string_code() {
    let run = run("import_string_code.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    let refusal = "cannot import './sibling.js' from code compiled from a string (eval, a \
                   Function constructor, or a string passed to a timer): gro gives such \
                   code no importer, not even the module that compiled it. Fix: call import() \
                   in a module and pass what it returns to the compiled code";
    assert_eq!(
        run.stdout,
        format!("static sibling\ntrue {refusal}\ntrue {refusal}\n")
    );
    assert_eq!(
        run.stderr,
        format!("error: import() refused: {refusal}\n{REFUSALS_FAIL}")
    );
}

/// The lazily loaded globals (`lazy_globals.js`): before any use, each
/// group's globals are accessors, not enumerable, configurable, and the
/// statics `09_file` puts on `URL` enumerable ones; a get makes every global
/// of its group alone the web's data property, the value it returned; the
/// text streams make their `TransformStream` from the global; a set makes
/// its group's data properties and holds the value set, the statics then
/// the script's; and a global the program deleted or redefined before its
/// group loads stays as it left it.
#[test]
fn a_lazy_global_is_an_accessor_until_its_first_use() {
    let accessor =
        r#"{\"get\":\"function\",\"set\":\"function\",\"enumerable\":false,\"configurable\":true}"#;
    let enumerable =
        r#"{\"get\":\"function\",\"set\":\"function\",\"enumerable\":true,\"configurable\":true}"#;
    let data = r#"{"value":"function","writable":true,"enumerable":false,"configurable":true}"#;
    let quoted_data = data.replace('"', "\\\"");
    let static_data =
        r#"{\"value\":\"function\",\"writable\":true,\"enumerable\":true,\"configurable\":true}"#;
    let expected = format!(
        concat!(
            r#"{{"before":{{"url_pattern":["{a}"],"streams":["{a}"],"file":["{a}"],"compression":["{a}"],"fetch_classes":["{a}"],"form_data":["{a}"],"statics":["{e}"]}},"#,
            r#""after_get":{{"value":"function","streams":["{qd}"],"same":true,"others":[["{a}"],["{a}"],["{a}"],["{a}"],["{a}"],["{e}"]]}},"#,
            r#""text_streams":"gro","#,
            r#""after_set":{{"file":[{d},{{"value":7,"writable":true,"enumerable":false,"configurable":true}}],"file_value":7,"statics":["{sd}"],"url":true}},"#,
            r#""left_alone":{{"compression":[{d},null],"readable":true,"url_pattern":{{"value":"mine","writable":false,"enumerable":false,"configurable":true}}}},"#,
            r#""fetch_classes":{{"text":"gro","shapes":["{qd}"],"form_data":["{a}"]}},"#,
            r#""form_data":{{"made":"object","shapes":["{qd}"]}}}}"#,
            "\n"
        ),
        a = accessor,
        e = enumerable,
        d = data,
        qd = quoted_data,
        sd = static_data,
    );
    let run = run("lazy_globals.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, expected);
}

/// A lazily loaded global's script loaded otherwise than by a global
/// (`lazy_globals_first.js`): the text streams as a run's first use of the
/// streams (`lazy_text_streams.js`), which make a `TransformStream` from
/// the global; a response's `body`, which loads the streams' script and
/// leaves their globals accessors; a
/// `TransformStream` the program set is the one the encoder stream makes,
/// and with it deleted the encoder stream can't make one, as before the
/// globals were lazy; and statics on `URL` the program redefined or
/// deleted before `Blob`'s script loads stay as it left them.
#[test]
fn a_lazy_script_s_load_leaves_what_the_program_changed() {
    let text = run("lazy_text_streams.js");
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert_eq!(text.stdout, "gro true\n");
    let run = run("lazy_globals_first.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        concat!(
            r#"{"body":["object","accessor"],"replaced":[1,1,2],"deleted":"ReferenceError","#,
            r#""statics":["function","data 1 false","absent"]}"#,
            "\n"
        )
    );
}

/// The lazily loaded globals in a realm the program hardened before their
/// first use (`lazy_hardened/`): with `URL` frozen or made non-extensible,
/// `Blob` and `File` work and the statics keep their place among `URL`'s
/// keys, an assignment to a frozen one throwing V8's error through a
/// subclass too; statics the program redefined, non-configurable, or
/// deleted from a non-extensible `URL` stay as it left them, `Blob`
/// working; a response's read as a blob loads `Blob`'s script the same way;
/// with the global object frozen or sealed, each global works and stays the
/// accessor, an assignment throwing V8's error, whatever the receiver, or
/// held as the global's property would; the accessors are
/// named as a web accessor's are, and a set through one lands on its
/// receiver, a function receiver named by its own `name` data property and
/// never by a getter or a proxy's trap; the program's code a load reaches
/// can't use the group it loads; no setter on `Object.prototype` or
/// `Array.prototype` hears what a script assigns to webidl's converters or
/// the internals; and no array iterator the program patched runs over a
/// group's own lists.
#[test]
fn a_hardened_realm_keeps_the_lazy_globals_working() {
    let cases = [
        (
            "frozen_url.js",
            concat!(
                r#"{"sizes":[1,2],"url":true,"statics":["accessor false","accessor false"],"#,
                r#""types":["function","function"],"keys":["createObjectURL","revokeObjectURL","mine"],"#,
                r#""assign":"TypeError","#,
                r#""subclass":"TypeError: Cannot assign to read only property 'createObjectURL' of function 'Sub'","#,
                r#""frozen":true}"#
            ),
        ),
        (
            "extensible_url.js",
            concat!(
                r#"{"sizes":[1,2],"stream":"function","#,
                r#""statics":["data function true true","data function true true"],"#,
                r#""keys":["createObjectURL","revokeObjectURL","mine"]}"#
            ),
        ),
        (
            "program_statics.js",
            concat!(
                r#"{"sizes":[1,0],"statics":["data number false false","absent"],"#,
                r#""keys":["createObjectURL","mine"]}"#
            ),
        ),
        (
            "frozen_global.js",
            concat!(
                r#"{"streams":["function",true],"same":true,"blob":2,"pattern":true,"#,
                r#""compression":"object","shape":["accessor false","accessor false"],"#,
                r#""assign":"TypeError: Cannot assign to read only property 'ReadableStream' of object '[object Object]'","#,
                r#""receiver":"TypeError: false"}"#
            ),
        ),
        (
            "sealed_global.js",
            r#"{"first":"function","assigned":5,"sibling":"function","shape":"accessor false"}"#,
        ),
        (
            "receiver.js",
            concat!(
                r#"{"names":["get ReadableStream","set ReadableStream","get createObjectURL","set createObjectURL"],"#,
                r#""global":[1,"function"],"static":[2,"function"]}"#
            ),
        ),
        (
            "reentrant.js",
            concat!(
                r#"{"seen":["TypeError: WritableStream was used while its own script loads"],"#,
                r#""first":"function","later":"function"}"#
            ),
        ),
        ("poison.js", "[]"),
        (
            "response_blob.js",
            r#"{"text":"abc","same":true,"statics":["accessor false","accessor false"]}"#,
        ),
        (
            "frozen_name.js",
            concat!(
                r#"{"messages":["TypeError: Cannot assign to read only property 'revokeObjectURL' of function 'Plain'","#,
                r#""TypeError: Cannot assign to read only property 'revokeObjectURL' of function ''","#,
                r#""TypeError: Cannot assign to read only property 'revokeObjectURL' of function ''","#,
                r#""TypeError: Cannot assign to read only property 'revokeObjectURL' of function ''"],"#,
                r#""ran":0}"#
            ),
        ),
    ];
    for (case, expected) in cases {
        let run = run(&format!("lazy_hardened/{case}"));
        assert_eq!(run.code, 0, "{case}: {}", run.stderr);
        assert_eq!(run.stdout, format!("{expected}\n"), "{case}");
    }
}

/// A value the program's code throws while a web script's top level runs (a
/// setter on `Object.prototype` the streams' script assigns through) reaches
/// the program's `catch` as thrown (`lazy_hardened/thrown.js`): the same
/// value, its class and properties kept, a primitive or `null` as itself, and
/// one whose reads run the program's code (getters, a `Symbol.toPrimitive`, a
/// trapping proxy, a revoked one) never read, each throw leaving the script to
/// load at a later use, which works. A first use of `URLPattern` swept up from
/// the stack's limit inside that setter, nested in the streams' load, throws
/// only V8's own `RangeError` (`nested_stack.js`). Uncaught, the program's
/// error is reported as thrown, its frames once (`uncaught.js`).
#[test]
fn a_throw_a_lazy_load_reaches_is_caught_as_thrown() {
    let cases = [
        (
            "thrown.js",
            concat!(
                r#"{"same":[true,true,true,true,true,true,true],"#,
                r#""caught":["MyError Error: mine","Named Named: named","AggregateError AggregateError: aggregate","#,
                r#""Error toString: to string","number 42","string text","object null"],"#,
                r#""mine":[true,"E_MINE"],"quiet":[true,true,true,true],"reads":0,"#,
                r#""later":"function","loaded":"function"}"#
            ),
        ),
        (
            "nested_stack.js",
            concat!(
                r#"{"kinds":["RangeError: Maximum call stack size exceeded","ok"],"#,
                r#""streams":"function","later":true}"#
            ),
        ),
    ];
    for (case, expected) in cases {
        let run = run(&format!("lazy_hardened/{case}"));
        assert_eq!(run.code, 0, "{case}: {}", run.stderr);
        assert_eq!(run.stdout, format!("{expected}\n"), "{case}");
    }
    let run = run("lazy_hardened/uncaught.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    let url = fixtures_frame_url();
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught (in promise) MyError: from the setter\n    at Object.set ({url}/lazy_hardened/uncaught.js:13:9)\n"
        )),
        "{}",
        run.stderr
    );
    let entry = format!("    at {url}/lazy_hardened/uncaught.js:16:1\n");
    assert_eq!(run.stderr.matches(&entry).count(), 1, "{}", run.stderr);
}

/// A listener's throw while a web script's top level runs, from a setter on
/// `Object.prototype` the streams' script reaches as it loads
/// (`lazy_hardened/listener_throw.js`), stops nothing: the load finishes,
/// the first use returns, and the program's code runs to its end before
/// the throw is reported as uncaught and fails the run.
#[test]
fn a_listener_s_throw_inside_a_lazy_load_is_reported_after_it() {
    let run = run("lazy_hardened/listener_throw.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "returned\nfinally\nafter\n", "{}", run.stderr);
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught Error: from the listener\n    at EventTarget.<anonymous> ({}/lazy_hardened/listener_throw.js:7:8)\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

/// A stop of the isolate while a web script's top level runs stays a stop,
/// here `deno_core`'s report of an uncaught error, which a listener's throw
/// reaches at once when its report nests inside another's, from setters
/// and getters on `Object.prototype` the streams' script and the outer
/// report reach (`lazy_hardened/stopped.js`): nothing of the program runs
/// after it, neither the `catch` nor the `finally` around the first use, as
/// outside a load, and the run fails with the inner listener's error.
#[test]
fn a_stop_inside_a_lazy_load_stays_a_stop() {
    let run = run("lazy_hardened/stopped.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "", "{}", run.stderr);
    assert!(
        run.stderr.starts_with("error: Uncaught Error: inner"),
        "{}",
        run.stderr
    );
}

/// A load that fails while the isolate isn't stopping still throws
/// its own error: the streams' script loaded again from inside its
/// own top level, through a setter on `Object.prototype` it reaches and a
/// `CompressionStream`, whose script loads the streams
/// (`lazy_hardened/circular.js`), throws the circular load's error, which
/// the program catches.
#[test]
fn a_circular_lazy_load_throws_its_error() {
    let run = run("lazy_hardened/circular.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "Error: Circular dependency detected when loading script \"ext:deno_web/06_streams.js\"\n"
    );
}

/// A web script's first load short of stack throws, and a later one works:
/// for each group's first use, and each web script's own load inside a call
/// (a blob's stream, a text encoder stream, a response's body), a first use
/// started in each frame a frame apart up from the stack's limit
/// (`lazy_stack/sweep.js`) throws the engine's own `RangeError` nearest the
/// limit, where loading the script would cut its top level short, and works
/// above, each script compiled once, the run ending with 0. The sweep starts
/// a first use with every amount of stack left a frame apart, so a build
/// whose scripts need more than `LAZY_SCRIPT_STACK` fails here.
#[test]
fn a_web_script_s_first_load_short_of_stack_throws_and_a_later_one_works() {
    let report = gro_runtime::code_cache::testing::REPORT_ENV;
    for (case, later, _) in LAZY_STACK_CASES {
        let path = format!("lazy_stack/{case}");
        let output = fgro_with_env(&["run", &path], &[(report, "1")]);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{case}: {stderr}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let result: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_swept(case, &result, &stderr, later);
    }
}
