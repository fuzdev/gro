//! Console output, the global names, the clock, the event loop and output that ends
//! whole, a sibling import, and `structuredClone` held to Node's.

use std::process::{Command, Stdio};

use crate::support::{
    fgro_command, spawn, web_crypto_expected, without_unboxed_note, wrapped_fgro_command,
};
use crate::{
    REFUSALS_FAIL, fgro_with_env, fixtures, fixtures_frame_url, fixtures_url, run, run_in,
    temp_fixtures,
};

#[test]
fn console_writes_log_to_stdout_and_warn_and_error_to_stderr() {
    let run = run("console.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "log 1 { a: [ 1, \"two\" ] }\ninfo\n");
    assert_eq!(run.stderr, "warn\nerror Map(1) { \"k\" => 1 }\n");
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
        let other = if stderr {
            output.stdout
        } else {
            without_unboxed_note(output.stderr)
        };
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
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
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
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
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
    assert_eq!(
        String::from_utf8(without_unboxed_note(output.stderr)).unwrap(),
        "to stderr\n"
    );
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

/// Every global name user code sees, pinned in `global_names.txt`, one a line,
/// sorted: a `deno_core` or V8 upgrade that adds a global (V8's flags have
/// brought `Temporal` and `DisposableStack`) fails here rather than widening
/// the surface silently. To accept a change deliberately, rerun it with
/// `UPDATE_FIXTURES=1`, which writes the fixture's output over the file
/// instead of asserting:
/// `UPDATE_FIXTURES=1 cargo test -p gro_cli --test run the_global_names_are_pinned`.
#[test]
fn the_global_names_are_pinned() {
    let run = run("global_names.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    let path = fixtures().join("global_names.txt");
    if std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1") {
        std::fs::write(&path, &run.stdout).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    let names = |text: &str| -> std::collections::BTreeSet<String> {
        text.lines().map(str::to_owned).collect()
    };
    let (seen, pinned) = (names(&run.stdout), names(&expected));
    let added: Vec<&String> = seen.difference(&pinned).collect();
    let removed: Vec<&String> = pinned.difference(&seen).collect();
    assert!(
        added.is_empty() && removed.is_empty() && run.stdout == expected,
        "the global names differ from tests/fixtures/run/global_names.txt\n  added: {added:?}\n  removed: {removed:?}\n\
         update the file only if the change is deliberate (see this test's doc)"
    );
}

/// What `Intl` and `Temporal` answer from the ICU data linked into V8,
/// where `global_names.txt` pins only their names: a locale's dates,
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

/// The lines of `structured_clone.txt`, what Node prints for
/// `structured_clone.js`, that gro prints otherwise, by design, with gro's:
/// the options' errors in `deno_web`'s words; a `ReadableStream` refused as
/// not transferable, since only a `MessageChannel`, which gro lacks, could
/// carry one; an item after a buffer V8 can't detach checked first,
/// since nothing short of transferring a buffer tells whether it can be; a
/// listed buffer the value's own code moved elsewhere while it serialized
/// refused, since a clone holding it would share its bytes, where Node
/// clones an empty buffer, or, for a buffer the value doesn't hold, returns
/// as though it weren't listed; and a value's own or inherited method under
/// `deno_core`'s host-object brand failing the clone, where Node clones the
/// object without it.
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
        "forged_host_object",
        "RangeError RangeError: could not deserialize value",
    ),
    (
        "forged_host_object_with_transfer",
        "RangeError RangeError: could not deserialize value | 0",
    ),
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

/// `structuredClone` as Node's, but for [`STRUCTURED_CLONE_DIFFERS`]: a
/// transfer detaches what it moves, a view's buffer and a nested one
/// included, and the clone holds the bytes; a bad transfer list or a value
/// that fails to clone leaves every buffer attached, with Node's error; a
/// `SharedArrayBuffer` clones as one sharing its memory; and no forged
/// host-object brand ends the process.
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
/// (`RLIMIT_DATA`, util-linux's `prlimit`). A buffer a failed clone kept
/// for a deserialization that never comes would pile up and end the
/// process.
#[test]
fn failed_structured_clones_stay_within_a_data_cap() {
    let cap = 1u64 << 30;
    let mut prlimit = Command::new("prlimit");
    prlimit.arg(format!("--data={cap}:{cap}"));
    let mut command = wrapped_fgro_command(prlimit, &["run", "structured_clone_failed.js"]);
    command.current_dir(fixtures());
    let output = spawn(command, b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{}: {stderr}", output.status);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "192\n");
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
                   Function constructor, or a string passed to a timer): V8 can share such code \
                   between modules that compile the same string, so it has no importer of its \
                   own. Fix: call import() in a module and pass what it returns to the compiled \
                   code";
    assert_eq!(
        run.stdout,
        format!("static sibling\ntrue {refusal}\ntrue {refusal}\n")
    );
    assert_eq!(
        run.stderr,
        format!("error: import() refused: {refusal}\n{REFUSALS_FAIL}")
    );
}
