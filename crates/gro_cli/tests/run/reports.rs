//! The report of an uncaught error or rejection: positions, escaping, causes,
//! and stacks, and syntax errors in the entry or an import.

use gro_runtime::BINARY_NAME;

use crate::support::WASM_NO_RESPONSE;
use crate::{fgro, fixtures, fixtures_frame_url, fixtures_url, run, run_in, temp_fixtures};

// A top-level throw reads `Uncaught (in promise)` by design: evaluating a
// module settles a promise, and Deno prints the same.
#[test]
fn uncaught_error_exits_1_with_positions() {
    let run = run("throw.js");
    assert_eq!(run.code, 1);
    assert!(run.stdout.is_empty());
    let url = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: boom\n    at fail ({url}/throw.js:2:8)\n    at {url}/throw.js:4:1\n"
        )
    );
}

/// An uncaught error's report escapes each of its lines whole, the message,
/// each frame of a stack the program set, and each `cause`, so no text of
/// the program's starts a line, like a hint's, and none moves the cursor,
/// breaks a line, hides itself, or reorders the text around it.
#[test]
fn an_uncaught_error_s_report_escapes_each_line_whole() {
    let run = run("throw_controls.js");
    assert_eq!(run.code, 1);
    assert!(run.stdout.is_empty());
    let url = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: boom\\u{{a}}hint: add \
             --allow-read=/\\u{{1b}}[2K\\u{{2028}}\\u{{200b}}\\u{{202e}}\n    \
             at \\u{{1b}}[1Afake\n    at real\\u{{2029}}\n\
             Caused by: Error: the cause\\u{{a}}hint: add --allow-write=/ to grant what fs \
             refused\n    at {url}/throw_controls.js:3:15\n"
        )
    );
}

/// A static import that fails, which isn't a JS error, prints its message
/// escaped, the specifier the program chose in it; and an entry that
/// doesn't resolve names it escaped too.
#[test]
fn a_failed_static_import_and_entry_print_escaped() {
    let run = run("import_static_controls.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve './missing\\u{{1b}}\\u{{2028}}.js' from \
             {}/import_static_controls.js: no such file\n",
            fixtures_url()
        )
    );
    let output = fgro(&["run", "missing\u{1b}\u{2028}.js"]);
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!(
            "error: cannot resolve 'missing\\u{{1b}}\\u{{2028}}.js' from {}: no such file\n",
            fixtures().display()
        )
    );
    assert_eq!(output.status.code(), Some(2));
}

/// A cause's message breaks into lines before a frame's `at` as the
/// error's own does: a strip's refusal names its position on a line of
/// its own.
#[test]
fn a_cause_s_message_breaks_before_a_frame() {
    let run = run("cause_strip.js");
    assert_eq!(run.code, 1);
    let frame = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: wrapped\n    at {frame}/cause_strip.js:5:8\n\
             Caused by: TypeError: cannot strip an enum. Fix: use a union of literal types, \
             or an object with 'as const' (TypeScript's erasableSyntaxOnly option reports \
             these)\n    at {frame}/enum.ts:2:1\n    at async {frame}/cause_strip.js:3:2\n"
        )
    );
}

/// An uncaught `import()` of a module that fails its strip prints the
/// position its message names once, then the `import()`'s frame: the
/// stack's header, which repeats the message, gives no frame.
#[test]
fn an_uncaught_import_of_a_module_failing_its_strip_names_its_position_once() {
    let run = run("import_strip_uncaught.js");
    assert_eq!(run.code, 1);
    let frame = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) TypeError: cannot strip an enum. Fix: use a union of \
             literal types, or an object with 'as const' (TypeScript's erasableSyntaxOnly option \
             reports these)\n    at {frame}/enum.ts:2:1\n    \
             at async {frame}/import_strip_uncaught.js:2:1\n"
        )
    );
}

/// Every position a report prints spells its module as V8's frames do,
/// percent-decoded, under a directory whose name a URL encodes: a strip's
/// refusal, in the entry, an import, and a cause, and a syntax error's
/// location.
#[test]
fn a_report_s_own_positions_print_decoded_as_its_frames_do() {
    let enum_ts = "export const before: number = 1;\nexport enum Color {\n\tRed\n}\n";
    let fixtures = temp_fixtures(
        "sp ace#hash%25",
        &[
            ("enum.ts", enum_ts),
            ("import_enum.js", "import './enum.ts';\n"),
            (
                "cause_strip.js",
                "try {\n\tawait import('./enum.ts');\n} catch (error) {\n\tthrow new \
                 Error('wrapped', { cause: error });\n}\n",
            ),
            ("syntax_error.mjs", "const a = 1;\nconst b = ;\n"),
            ("import_syntax_error.js", "import './syntax_error.mjs';\n"),
        ],
    );
    let frame = fixtures.frame_url();
    assert!(frame.contains("sp ace#hash%25"), "{frame}");
    let refusal = "cannot strip an enum. Fix: use a union of literal types, or an object with \
                   'as const' (TypeScript's erasableSyntaxOnly option reports these)";
    let strip_report = format!("error: {refusal}\n    at {frame}/enum.ts:2:1\n");
    let syntax_report = format!(
        "error: Uncaught SyntaxError: Unexpected token ';'\n    at {frame}/syntax_error.mjs:2:11\n"
    );
    for (entry, expected) in [
        ("enum.ts", strip_report.clone()),
        ("import_enum.js", strip_report),
        (
            "cause_strip.js",
            format!(
                "error: Uncaught (in promise) Error: wrapped\n    at {frame}/cause_strip.js:4:8\n\
                 Caused by: TypeError: {refusal}\n    at {frame}/enum.ts:2:1\n    \
                 at async {frame}/cause_strip.js:2:2\n"
            ),
        ),
        ("syntax_error.mjs", syntax_report.clone()),
        ("import_syntax_error.js", syntax_report),
    ] {
        let run = run_in(&fixtures, entry);
        assert_eq!(
            (run.code, run.stderr.as_str()),
            (1, expected.as_str()),
            "{entry}"
        );
    }
}

/// A frame is one line up to the next, so a module whose file name holds
/// a line break prints its frame whole, the break escaped, naming its
/// line and column.
#[test]
fn a_frame_whose_path_holds_a_line_break_prints_whole() {
    let name = "odd\nhint: x.js";
    let fixtures = temp_fixtures("frame_line_break", &[(name, "throw new Error('odd');\n")]);
    let run = run_in(&fixtures, name);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: odd\n    at {}/odd\\u{{a}}hint: x.js:1:7\n",
            fixtures.frame_url()
        )
    );
}

/// A module's own throw is its report over the rejections of the jobs that
/// ran in the drain it threw in, which reach the event loop first, as on
/// Node: as it runs, after an `await` that settles in that drain, or in a
/// later turn.
#[test]
fn a_module_s_throw_is_reported_over_its_jobs_rejections() {
    let url = fixtures_frame_url();
    for (file, line) in [
        ("throw_after_jobs.js", 8),
        ("throw_after_jobs_await.js", 8),
        ("throw_after_jobs_later_turn.js", 9),
    ] {
        let run = run(file);
        assert_eq!(run.code, 1, "{file}");
        assert_eq!(
            run.stderr,
            format!("error: Uncaught (in promise) Error: top\n    at {url}/{file}:{line}:7\n"),
            "{file}"
        );
    }
    // matched as the same value, which `NaN` is to itself
    let nan = run("throw_nan_after_jobs.js");
    assert_eq!(nan.code, 1);
    assert_eq!(nan.stderr, "error: Uncaught (in promise) NaN\n");
}

/// The module's error reported over its jobs' rejections is read once, by
/// the report: its getters run as often as on Node, the report shows what
/// they returned, and one that throws prints nothing of its own.
#[test]
fn a_module_s_throw_over_its_jobs_is_read_once() {
    let url = fixtures_frame_url();
    let getters = run("throw_after_jobs_getters.js");
    assert_eq!(getters.code, 1);
    assert_eq!(getters.stdout, "message read 1\nmessage read 2\n");
    assert_eq!(
        getters.stderr,
        format!(
            "error: Uncaught (in promise) Error: m1\n    at {url}/throw_after_jobs_getters.js:5:15\n"
        )
    );
    let throwing = run("throw_after_jobs_throwing_getter.js");
    assert_eq!(throwing.code, 1);
    assert_eq!(
        throwing.stderr,
        format!(
            "error: Uncaught (in promise) Error\n    at {url}/throw_after_jobs_throwing_getter.js:3:15\n"
        )
    );
}

/// A rejection of the evaluation's drain is reported before the event
/// loop's next turn runs a timer due by then, as on Node, so a throw the
/// timer would resume never runs, and neither does the timer's callback.
#[test]
fn a_rejection_before_a_module_s_throw_is_reported() {
    let url = fixtures_frame_url();
    let early = run("reject_before_throw.js");
    assert_eq!(early.code, 1);
    assert_eq!(
        early.stderr,
        format!(
            "error: Uncaught (in promise) TypeError: early\n    at {url}/reject_before_throw.js:5:8\n"
        )
    );
    let timer = run("reject_before_timer.js");
    assert_eq!(timer.code, 1);
    assert!(timer.stdout.is_empty(), "{}", timer.stdout);
    assert_eq!(
        timer.stderr,
        format!(
            "error: Uncaught (in promise) Error: rejected\n    at {url}/reject_before_timer.js:3:16\n"
        )
    );
}

/// The first rejection no one handled is the report however many came with
/// it, as on Node, the handled ones before it passed over.
#[test]
fn the_first_of_very_many_rejections_is_reported() {
    let run = run("reject_many.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: e2\n    at {}/reject_many.js:4:49\n",
            fixtures_frame_url()
        )
    );
}

/// A setter the program defines on `Array.prototype` neither hides a rejection
/// no one handled nor changes the report of it.
#[test]
fn an_index_setter_hides_no_rejection() {
    let run = run("reject_index_setter.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: mine\n    at {}/reject_index_setter.js:12:16\n",
            fixtures_frame_url()
        )
    );
}

/// Very many rejections handled in the turn they were made in are no failure,
/// and a handler costs no walk of the others, which would run past the
/// harness's deadline.
#[test]
fn very_many_rejections_handled_in_their_turn_are_no_failure() {
    let run = run("reject_many_handled.js");
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    assert_eq!(run.stdout, "300000 299999\n300000 299999\n");
}

/// A `queueMicrotask` callback's throw in the evaluation's drain is the
/// report over the module's throw, an uncaught error as on Node.
#[test]
fn a_microtask_s_throw_is_reported_over_a_module_s_throw() {
    let run = run("microtask_throw_before_throw.js");
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught TypeError: micro\n    at {}/microtask_throw_before_throw.js:4:8\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

/// A `queueMicrotask` callback's throw is the run's error when another job
/// that calls a function follows it in its drain, as on Node: over a
/// rejection no one handled from the same drain, the job a handler or an
/// `await`'s continuation, and before the event loop runs anything more,
/// a timer due by then or a task's handler, whether the drain is the
/// evaluation's, a timer's callback's, an op's handler's, or an `import()`'s
/// handler's.
#[test]
fn a_microtask_s_throw_is_reported_over_its_drain_s_later_work() {
    let url = fixtures_frame_url();
    for (fixture, position) in [
        ("microtask_throw_trailing_rejection.js", "5:8"),
        ("microtask_throw_trailing_await.js", "5:8"),
        ("microtask_throw_trailing_timer.js", "8:8"),
        ("microtask_throw_trailing_compile.js", "7:8"),
        ("microtask_throw_timer_rejection.js", "6:9"),
        ("microtask_throw_op_rejection.js", "6:10"),
        ("microtask_throw_import_rejection.js", "4:9"),
        ("microtask_throw_import_timer.js", "9:9"),
    ] {
        let run = run(fixture);
        assert_eq!(run.code, 1, "{fixture}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{fixture}");
        assert!(
            run.stderr.starts_with(&format!(
                "error: Uncaught Error: mt\n    at {url}/{fixture}:{position}\n"
            )),
            "{fixture}: {}",
            run.stderr
        );
    }
}

/// The first uncaught error dispatched is the run's: a `queueMicrotask`
/// callback's throw in the evaluation's drain is reported over a listener's
/// throw dispatched before it in the evaluation, whose report waits for the
/// drain, as on Node, whether a later job follows the callback or not.
#[test]
fn a_microtask_s_throw_is_reported_over_a_listener_s_throw_before_it() {
    let url = fixtures_frame_url();
    for (fixture, position) in [
        ("listener_throw_before_microtask_throw.js", "10:8"),
        ("listener_throw_before_microtask_throw_last.js", "9:8"),
    ] {
        let run = run(fixture);
        assert_eq!(run.code, 1, "{fixture}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{fixture}");
        assert!(
            run.stderr.starts_with(&format!(
                "error: Uncaught Error: mt\n    at {url}/{fixture}:{position}\n"
            )),
            "{fixture}: {}",
            run.stderr
        );
    }
}

/// A `queueMicrotask` callback's throw in the drain that starts an
/// `import()` is the run's error, as on Node, and no import work follows
/// it: the import's module never evaluates and none of its handlers runs,
/// whether it was started by the module or by another import's handler in
/// the same turn, or names a module a static `import defer` linked, the
/// callback queued by the module or by the handler of an import that
/// failed in the same drain, or followed by another job that leaves no
/// stop pending.
#[test]
fn a_microtask_s_throw_is_reported_over_an_import_started_in_its_drain() {
    let url = fixtures_frame_url();
    for (fixture, position) in [
        ("microtask_throw_import.js", "5:8"),
        ("microtask_throw_import_handled.js", "6:8"),
        ("microtask_throw_import_nested.js", "7:9"),
        ("microtask_throw_import_linked.js", "11:8"),
        ("microtask_throw_import_failed.js", "8:9"),
        ("microtask_throw_import_trailing.js", "5:8"),
    ] {
        let run = run(fixture);
        assert_eq!(run.code, 1, "{fixture}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{fixture}");
        assert!(
            run.stderr.starts_with(&format!(
                "error: Uncaught Error: mt\n    at {url}/{fixture}:{position}\n"
            )),
            "{fixture}: {}",
            run.stderr
        );
    }
}

#[test]
fn unhandled_rejection_exits_1() {
    let run = run("reject.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: rejected\n    at {}/reject.js:1:16\n",
            fixtures_frame_url()
        )
    );
}

/// A streaming compile's refusal nothing catches is reported as any
/// unhandled rejection is, exit 1, and names the call.
#[test]
fn an_uncaught_wasm_streaming_refusal_exits_1_naming_the_call() {
    let run = run("wasm_streaming_uncaught.js");
    assert_eq!(run.code, 1);
    assert!(run.stdout.is_empty());
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught (in promise) TypeError: {WASM_NO_RESPONSE}\n    at "
        )) && run.stderr.contains("WebAssembly.compileStreaming"),
        "{}",
        run.stderr
    );
}

#[test]
fn error_in_a_timer_exits_1() {
    let run = run("timer_throw.js");
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught TypeError: late\n    at {}/timer_throw.js:2:8\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

/// A listener's throw is reported as the program's own uncaught error, as
/// a throw in a timer or a microtask is, once the code that dispatched has
/// run: the listeners after it run, and `dispatchEvent` returns, the event
/// not canceled.
#[test]
fn a_listener_s_throw_is_reported_after_its_dispatch() {
    let run = run("listener_throw.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "second listener\ndispatched true\nafter dispatch\n"
    );
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught Error: mine\n    at EventTarget.<anonymous> ({}/listener_throw.js:5:8)\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

/// The report of a listener's throw runs none of the program's code: a
/// `Promise[Symbol.species]` that throws neither runs inside the dispatch
/// nor stops it, and the program's own error is reported.
#[test]
fn a_listener_s_report_runs_no_program_species() {
    let run = run("listener_species.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "dispatched true\n", "{}", run.stderr);
    assert!(
        run.stderr.starts_with("error: Uncaught Error: mine\n"),
        "{}",
        run.stderr
    );
}

/// A listener's throw is reported where Node reports it, from its
/// next-tick queue: once the microtask queue is empty when the dispatch ran
/// in a microtask or the module's evaluation, so the microtasks queued
/// after it and the code after a later `await` run first, and as a timer's
/// callback returns when it ran there, before the callback's microtasks.
#[test]
fn a_listener_s_throw_is_reported_where_node_reports_it() {
    let url = fixtures_frame_url();
    for (file, stdout, position) in [
        (
            "listener_throw_at_top_level.js",
            "sync after dispatch\nmicrotask queued before dispatch\nmicrotask queued after dispatch\nafter await\n",
            "6:8",
        ),
        (
            "listener_throw_in_microtask.js",
            "sync after dispatch\nmicrotask queued before dispatch\nmicrotask queued after dispatch\n",
            "6:9",
        ),
        ("listener_throw_in_timer.js", "sync after dispatch\n", "6:9"),
    ] {
        let run = run(file);
        assert_eq!(run.code, 1, "{file}: {}", run.stderr);
        assert_eq!(run.stdout, stdout, "{file}");
        assert!(
            run.stderr.starts_with(&format!(
                "error: Uncaught Error: listener\n    at EventTarget.<anonymous> ({url}/{file}:{position})\n"
            )),
            "{file}: {}",
            run.stderr
        );
    }
}

/// An index accessor the program puts on `Array.prototype` reaches no slot
/// of the queue the report of a listener's throw waits in: it neither takes
/// the report nor hands the queue a tick of its own, and the throw is
/// reported before a later timer runs. A guardrail against a program's own
/// patch, not a boundary.
#[test]
fn a_program_s_index_accessor_reaches_no_queued_report() {
    let run = run("listener_throw_prototype_slot.js");
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "captured false\n", "{}", run.stderr);
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught Error: listener\n    at EventTarget.<anonymous> ({}/listener_throw_prototype_slot.js:25:8)\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

/// A module's own throw is reported over a listener's from the same drain,
/// in its evaluation or in a later turn whose one timer resumed it, as on
/// Node, and a listener's over the rejections no one handled from its
/// drain, before its dispatch or after.
#[test]
fn a_listener_s_throw_is_reported_between_a_module_s_throw_and_rejections() {
    let url = fixtures_frame_url();
    for (file, line) in [
        ("listener_throw_before_throw.js", 8),
        ("listener_throw_before_later_throw.js", 9),
    ] {
        let run = run(file);
        assert_eq!(run.code, 1, "{file}");
        assert_eq!(
            run.stderr,
            format!("error: Uncaught (in promise) Error: top\n    at {url}/{file}:{line}:7\n"),
            "{file}"
        );
    }
    let rejections = run("listener_throw_beside_rejections.js");
    assert_eq!(rejections.code, 1);
    assert!(
        rejections.stderr.starts_with(&format!(
            "error: Uncaught Error: listener\n    at EventTarget.<anonymous> ({url}/listener_throw_beside_rejections.js:6:8)\n"
        )),
        "{}",
        rejections.stderr
    );
}

/// A listener's throw is reported over a module's own throw from the same
/// drain when a timer resumed the module and another timer is due after it
/// in that turn: `deno_core`'s timer loop drains the ticks between the two
/// callbacks, before the module's rejection is reported. The fixture spins
/// past both timers' delay before the timer phase reads its clock, so the
/// second is due with the first on any runner. Node reports the
/// module's throw; this pins the difference `run.md` states, so a change
/// to the order either way is seen.
#[test]
fn a_listener_s_throw_is_reported_over_a_module_s_throw_when_a_timer_is_due_after_it() {
    let file = "listener_throw_before_throw_timer_due.js";
    let run = run(file);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stderr.starts_with(&format!(
            "error: Uncaught Error: listener\n    at EventTarget.<anonymous> ({}/{file}:14:8)\n",
            fixtures_frame_url()
        )),
        "{}",
        run.stderr
    );
}

#[test]
fn syntax_error_in_the_entry_has_its_position() {
    let run = run("syntax_error.mjs");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught SyntaxError: Unexpected token ';'\n    at {}/syntax_error.mjs:2:11\n",
            fixtures_frame_url()
        )
    );
}

#[test]
fn syntax_error_in_an_import_has_the_importee_position() {
    let run = run("import_syntax_error.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught SyntaxError: Unexpected token ';'\n    at {}/syntax_error.mjs:2:11\n",
            fixtures_frame_url()
        )
    );
}

#[test]
fn causes_print_by_name_and_message() {
    let run = run("cause.js");
    assert_eq!(run.code, 1);
    let url = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: outer\n    at {url}/cause.js:1:7\n\
             Caused by: TypeError: inner\n    at {url}/cause.js:1:35\n"
        )
    );
}

/// An `AggregateError` prints its members after its frames in Node's form,
/// as `console.error` prints it, each member's frames and `[cause]` deeper,
/// so the report reads as the console does.
#[test]
fn an_aggregate_s_members_print_as_the_console_prints_them() {
    let run = run("aggregate.js");
    assert_eq!(run.code, 1);
    let url = fixtures_frame_url();
    let printed = format!(
        "AggregateError: all
    at {url}/aggregate.js:2:15 {{
  [errors]: [
    Error: a
        at {url}/aggregate.js:1:18,
    TypeError: b
        at {url}/aggregate.js:1:34 {{
      [cause]: RangeError: c
          at {url}/aggregate.js:1:62
    }}
  ]
}}
"
    );
    assert_eq!(
        run.stderr,
        format!("{printed}error: Uncaught (in promise) {printed}")
    );
}

/// A cause whose name is empty prints its message alone, as its stack
/// starts.
#[test]
fn a_cause_with_an_empty_name_prints_its_message_alone() {
    let run = run("cause_unnamed.js");
    assert_eq!(run.code, 1);
    let url = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: outer\n    at {url}/cause_unnamed.js:3:7\n\
             Caused by: unnamed\n    at {url}/cause_unnamed.js:1:15\n"
        )
    );
}

#[test]
fn a_cyclic_cause_chain_ends_at_the_repeat() {
    let run = run("cause_cycle.js");
    assert_eq!(run.code, 1);
    let url = fixtures_frame_url();
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: b\n    at {url}/cause_cycle.js:2:11\n\
             Caused by: Error: a\n    at {url}/cause_cycle.js:1:11\n\
             Caused by: Error: b\n    at {url}/cause_cycle.js:2:11\n"
        )
    );
}

#[test]
fn errors_made_at_one_site_all_print() {
    let run = run("cause_retry.js");
    assert_eq!(run.code, 1);
    let url = fixtures_frame_url();
    let frame = format!("\n    at {url}/cause_retry.js:2:37");
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) Error: retry failed{frame}\n\
             Caused by: Error: retry failed{frame}\n\
             Caused by: Error: retry failed{frame}\n"
        )
    );
}

/// The reports beyond a plain throw: an async rejection across modules, its
/// path holding a space and non-ASCII letters, printed decoded; a thrown
/// value that isn't an error, which has no frames; an error whose stack a
/// program's `Error.prepareStackTrace` formats with no frames in its text,
/// reported at its first frame, read from the call sites kept on it; a web
/// API's `DOMException`, built by the builder the bootstrap registers for its
/// class; and a throw in a module with an inline source map, at its position
/// in the code that ran.
#[test]
fn reports_carry_their_stacks() {
    let fixtures = temp_fixtures(
        "reports",
        &[
            (
                "sub d\u{ed}r/m.js",
                "export async function load() { await null; throw new TypeError('async boom'); }\n",
            ),
            (
                "async_nested.js",
                "import {load} from './sub d\u{ed}r/m.js';\nasync function main() { await load(); }\nmain();\n",
            ),
            ("non_error.js", "function f() { throw {code: 42}; }\nf();\n"),
            (
                "user_prepare.js",
                "Error.prepareStackTrace = (error, sites) => `custom ${sites.length}`;\n\
                 function f() { throw new Error('x'); }\nf();\n",
            ),
            ("atob.js", "function decode() { atob('!'); }\ndecode();\n"),
            (
                "mapped_lib.js",
                "export function fail() { throw new Error('mapped'); }\n\
                 //# sourceMappingURL=data:application/json;base64,eyJ2ZXJzaW9uIjozLCJzb3VyY2VzIjpbIm9yaWdpbmFsLnRzIl0sIm5hbWVzIjpbXSwibWFwcGluZ3MiOiJBQVNJLDBCQUFBIn0=\n",
            ),
            (
                "mapped.js",
                "const {fail} = await import('./mapped_lib.js');\nfail();\n",
            ),
        ],
    );
    // the reports print a module's URL percent-decoded, so as its path
    let dir = fixtures.frame_url();
    let url = fixtures.url();
    let cases = [
        (
            "async_nested.js",
            format!(
                "error: Uncaught (in promise) TypeError: async boom\n    at load ({dir}/sub d\u{ed}r/m.js:1:50)\n    at async main ({dir}/async_nested.js:2:25)\n"
            ),
        ),
        (
            "non_error.js",
            "error: Uncaught (in promise) #<Object>\n".to_owned(),
        ),
        (
            "user_prepare.js",
            // the frame read from the call sites kept on the error names the module's URL
            format!("error: Uncaught (in promise) Error: x\n    at {url}/user_prepare.js:2:22\n"),
        ),
        (
            "atob.js",
            format!(
                "error: Uncaught (in promise) InvalidCharacterError: Failed to decode base64\n    at atob (ext:deno_web/05_base64.js:21:12)\n    at decode ({dir}/atob.js:1:21)\n    at {dir}/atob.js:2:1\n"
            ),
        ),
        // the map would place `fail` at original.ts:10:5; gro applies none
        (
            "mapped.js",
            format!(
                "error: Uncaught (in promise) Error: mapped\n    at fail ({dir}/mapped_lib.js:1:32)\n    at {dir}/mapped.js:2:1\n"
            ),
        ),
    ];
    for (file, expected) in cases {
        let run = run_in(&fixtures, file);
        assert_eq!(run.code, 1, "{file}");
        assert_eq!(run.stderr, expected, "{file}");
    }
}

/// No source map applies to the call sites a program's
/// `Error.prepareStackTrace` reads, even in a dynamically imported module's
/// top-level code, which runs before `deno_core` finishes that import's load.
#[test]
fn no_source_map_applies_in_a_dynamic_imports_top_level() {
    let fixtures = temp_fixtures(
        "dynamic_top_level",
        &[
            (
                "top.js",
                "Error.prepareStackTrace = (error, sites) => sites.map((site) => \
                 `${site.getLineNumber()}:${site.getColumnNumber()}`).join(','); \
                 console.log(new Error('top').stack); delete Error.prepareStackTrace;\n\
                 //# sourceMappingURL=data:application/json;base64,eyJ2ZXJzaW9uIjozLCJzb3VyY2VzIjpbIm9yaWdpbmFsLnRzIl0sIm5hbWVzIjpbXSwibWFwcGluZ3MiOiJBQVNJLDBCQUFBIn0=\n",
            ),
            ("main.js", "await import('./top.js');\n"),
        ],
    );
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    // the map would place line 1 at original.ts:10:5
    assert_eq!(run.stdout, "1:141\n");
}

/// An uncaught `ReferenceError` for a global a ported script reaches for
/// ends with the hint saying what stands for it, after the report; a
/// caught one, a `TypeError` with the same message, and a name outside the
/// set print none.
#[test]
fn an_uncaught_free_global_hints_at_what_stands_for_it() {
    let fixtures = temp_fixtures(
        "free_global",
        &[
            ("process.js", "console.log(process.env.HOME);\n"),
            (
                "fetch.js",
                "const get = async () => fetch('http://127.0.0.1:9');\nawait get();\n",
            ),
            (
                "caught.js",
                "try { process.exit(); } catch (error) { console.log(error.name); }\n",
            ),
            (
                "type.js",
                "throw new TypeError('process is not defined');\n",
            ),
            ("other.js", "navigator.userAgent;\n"),
        ],
    );
    let url = fixtures.frame_url();
    let run = run_in(&fixtures, "process.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught (in promise) ReferenceError: process is not defined\n    at \
             {url}/process.js:1:13\nhint: {BINARY_NAME} has no global 'process': Gro's process \
             modules are imports, and {BINARY_NAME} has '@fuzdev/gro/env.ts', \
             '@fuzdev/gro/args.ts', '@fuzdev/gro/exit.ts', '@fuzdev/gro/stdin.ts', \
             '@fuzdev/gro/stdout.ts', '@fuzdev/gro/stderr.ts', '@fuzdev/gro/cwd.ts', '@fuzdev/gro/pid.ts', and \
             '@fuzdev/gro/runtime_version.ts'\n"
        )
    );
    let run = run_in(&fixtures, "fetch.js");
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.ends_with(&format!(
            ":2:7\nhint: {BINARY_NAME} has no global 'fetch': the network is an import, net.fetch \
             from '@fuzdev/gro/net.ts'\n"
        )),
        "{}",
        run.stderr
    );
    let run = run_in(&fixtures, "caught.js");
    assert_eq!(
        (run.code, run.stdout.as_str(), run.stderr.as_str()),
        (0, "ReferenceError\n", "")
    );
    for file in ["type.js", "other.js"] {
        let run = run_in(&fixtures, file);
        assert_eq!(run.code, 1);
        assert!(!run.stderr.contains("hint:"), "{file}: {}", run.stderr);
    }
}
