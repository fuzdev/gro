//! A body's tests, over members of their own table and a source of theirs,
//! on runtimes from source that hold the run's state.

use std::time::Duration;

use deno_core::JsRuntime;
use serde_json::json;

use super::testing::{DROPPED_SOURCES, Fake, HELD, PULLED, bodies, counts};
use super::{LOST, NOT_A_BODY, PENDING, cancel, hold, make, read, read_whole};
use crate::Authority;
use crate::host::later::testing::{
    drain, drain_within, event_loop, new_runtime, on_runtime, pending, recorded, results, run,
};
use crate::host::later::{DROPPED, NO_EVENT_LOOP};
use crate::host::native::native_members;
use crate::runtime::SpentRuntime;
use crate::runtime_state::testing::read_run;

native_members! {
    /// `body(steps)`: a body of the [`Fake`] `steps` spells.
    fn body(state; scope, steps) for "@fuzdev/gro/blake3.ts" {
        let steps = steps.to_rust_string_lossy(scope);
        make(state, scope, Box::new(Fake::new(&steps))).map(Into::into)
    }

    /// `read(body)` ([`read`]).
    later read(state; scope, body) for "@fuzdev/gro/blake3.ts" {
        read(state, scope, body)
    }

    /// `read_whole(body, limit)` ([`read_whole`]).
    later read_whole(state; scope, body, limit) for "@fuzdev/gro/blake3.ts" {
        let limit = usize::try_from(limit.uint32_value(scope)?).ok()?;
        read_whole(state, scope, body, limit)
    }

    /// `cancel(body, reason)` ([`cancel`]).
    fn cancel(state; scope, body, reason) for "@fuzdev/gro/blake3.ts" {
        cancel(state, scope, body, reason);
        None
    }

    /// `hold(body, is_held)` ([`hold`]).
    fn hold(state; scope, body, is_held) for "@fuzdev/gro/blake3.ts" {
        hold(state, scope, body, is_held.is_true());
        None
    }
}

/// The JS these tests define: `take`, which records a read as its `done` and
/// its chunk as text, or what it rejected with.
const TAKE: &str = "globalThis.take = (label, promise) => promise.then(
	({ done, value }) => { results[label] = done ? ['end', value] : String.fromCharCode(...value); },
	(error) => { results[label] = error instanceof Error ? `${error.name}: ${error.message}` : [error]; },
);";

/// [`on_runtime`] with this table's members and [`TAKE`], the counts begun
/// again.
fn on_bodies<R>(test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R) -> R {
    PULLED.set(0);
    DROPPED_SOURCES.set(0);
    on_runtime(
        NATIVE_MEMBERS,
        Some(Authority::default()),
        |runtime, event_loop| {
            run(runtime, TAKE);
            test(runtime, event_loop)
        },
    )
}

/// The external memory V8 counts, read as a change of nothing.
fn external(runtime: &mut JsRuntime) -> i64 {
    runtime
        .v8_isolate()
        .adjust_amount_of_external_allocated_memory(0)
}

/// A `TypeError` as the tests record it.
fn type_error(message: &str) -> String {
    format!("TypeError: {message}")
}

/// Each read gives the next chunk, pulling once, so nothing is taken ahead;
/// the end drops the source, and every read after it, whole too, gives the
/// end again, pulling nothing.
#[test]
fn a_body_is_read_a_chunk_at_a_time_to_its_end() {
    on_bodies(|runtime, event_loop| {
        run(runtime, "globalThis.b = body('+ab ~cd');");
        assert_eq!(counts(), (0, 0));
        for (expected, after) in [
            (json!({"r": "ab"}), (1, 0)),
            (json!({"r": "cd"}), (2, 0)),
            (json!({"r": ["end", null]}), (3, 1)),
            (json!({"r": ["end", null]}), (3, 1)),
        ] {
            let got = recorded(runtime, event_loop, "take('r', read(b));");
            assert_eq!((got, counts()), (expected, after));
        }
        let got = recorded(
            runtime,
            event_loop,
            "take('whole', read_whole(b, 9)); take('beside it', read(b));",
        );
        assert_eq!(
            got,
            json!({"whole": ["end", null], "beside it": ["end", null]})
        );
        assert_eq!(counts(), (3, 1));
    });
}

/// A body nobody reads holds no run open and is never pulled; a pending read
/// does hold it, alone, until it settles or is cancelled.
#[test]
fn only_a_pending_read_holds_the_run_open() {
    on_bodies(|runtime, event_loop| {
        run(runtime, "globalThis.b = body('+ab');");
        assert!(drain(runtime, event_loop), "an unread body held the run");
        assert_eq!(counts(), (0, 0));
        let got = recorded(runtime, event_loop, "take('r', read(body('~ab')));");
        assert_eq!(got, json!({"r": "ab"}));
        run(
            runtime,
            "results = {}; globalThis.n = body('never'); take('r', read(n));",
        );
        assert!(!drain_within(
            runtime,
            event_loop,
            Duration::from_millis(100)
        ));
        run(runtime, "cancel(n, 'enough');");
        assert!(drain(runtime, event_loop), "the event loop hung");
        assert_eq!(results(runtime), json!({"r": ["enough"]}));
    });
}

/// A pending read holds the run open only while it's held, however often it's
/// told either, is counted once, and settles held or not. One let go of when the
/// run ends stays pending, and is held again by the next to want it.
#[test]
fn a_read_let_go_of_holds_no_run_and_settles_all_the_same() {
    on_bodies(|runtime, event_loop| {
        run(
            runtime,
            "globalThis.b = body('~ab +cd'); hold(b, false); take('r', read(b));
hold(b, false); hold(b, false);",
        );
        assert!(drain(runtime, event_loop), "a read let go of held the run");
        assert_eq!((results(runtime), pending(runtime)), (json!({}), 1));
        run(runtime, "hold(b, true); hold(b, true);");
        assert!(drain(runtime, event_loop), "the event loop hung");
        assert_eq!(
            (results(runtime), pending(runtime)),
            (json!({"r": "ab"}), 0)
        );
        // beside another that's held
        let got = recorded(
            runtime,
            event_loop,
            "globalThis.o = body('~ef'); take('b', read(b)); hold(b, false); take('o', read(o));",
        );
        assert_eq!(got, json!({"b": "cd", "o": "ef"}));
        for ended in ["", "hold(n, false);"] {
            run(
                runtime,
                &format!(
                    "results = {{}}; globalThis.n = body('never'); take('n', read(n)); {ended} cancel(n, 'enough');"
                ),
            );
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(results(runtime), json!({"n": ["enough"]}));
        }
        // the count is as it was: a read alone still holds the run
        run(runtime, "take('n', read(body('never')));");
        assert!(!drain_within(
            runtime,
            event_loop,
            Duration::from_millis(100)
        ));
    });
}

/// A read while one is pending is refused, whole or not, and the pending one
/// settles as it would have.
#[test]
fn a_second_read_while_one_is_pending_is_refused() {
    on_bodies(|runtime, event_loop| {
        for first in ["read(b)", "read_whole(b, 9)"] {
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "globalThis.b = body('~ab');
take('first', {first}); take('second', read(b)); take('third', read_whole(b, 9));"
                ),
            );
            assert_eq!(
                got,
                json!({
                    "first": "ab",
                    "second": type_error(PENDING),
                    "third": type_error(PENDING),
                })
            );
        }
        assert_eq!(PULLED.get(), 3);
    });
}

/// A source that fails or panics rejects its read, whole or not, and is
/// dropped, and no read after says more than that the body is lost.
#[test]
fn a_body_whose_source_fails_or_panics_is_lost() {
    on_bodies(|runtime, event_loop| {
        let cases = [
            ("+ab !cut +cd", type_error("cut")),
            ("+ab panic +cd", format!("Error: {DROPPED}")),
        ];
        for (dropped, (steps, error, whole)) in cases
            .into_iter()
            .flat_map(|(steps, error)| [(steps, error.clone(), false), (steps, error, true)])
            .enumerate()
        {
            run(runtime, &format!("globalThis.b = body('{steps}');"));
            if whole {
                let got = recorded(runtime, event_loop, "take('r', read_whole(b, 9));");
                assert_eq!(got, json!({"r": error}));
            } else {
                let got = recorded(runtime, event_loop, "take('r', read(b));");
                assert_eq!(got, json!({"r": "ab"}));
                let got = recorded(runtime, event_loop, "take('r', read(b));");
                assert_eq!(got, json!({"r": error}));
            }
            assert_eq!(counts(), (2 * (dropped + 1), dropped + 1), "{steps}");
            let got = recorded(
                runtime,
                event_loop,
                "take('r', read(b)); take('whole', read_whole(b, 9)); cancel(b, 'late');",
            );
            let lost = type_error(LOST);
            assert_eq!(got, json!({"r": lost, "whole": lost}), "{steps}");
            assert_eq!(counts(), (2 * (dropped + 1), dropped + 1), "{steps}");
        }
    });
}

/// A whole read gives what's left as one chunk, up to its limit and no byte
/// past it, and one refused for its length stops pulling and loses the body.
#[test]
fn a_whole_read_is_one_chunk_within_its_limit() {
    on_bodies(|runtime, event_loop| {
        for (steps, limit, expected, after) in [
            ("+ab ~cd +e", 5, json!("abcde"), json!(["end", null])),
            ("", 0, json!(""), json!(["end", null])),
            (
                "+ab +cd +never_read",
                3,
                json!("RangeError: the body is longer than 3 bytes"),
                json!(type_error(LOST)),
            ),
            (
                "+a",
                0,
                json!("RangeError: the body is longer than 0 bytes"),
                json!(type_error(LOST)),
            ),
        ] {
            let got = recorded(
                runtime,
                event_loop,
                &format!("globalThis.b = body('{steps}'); take('r', read_whole(b, {limit}));"),
            );
            assert_eq!(got, json!({"r": expected}), "{steps}");
            let got = recorded(runtime, event_loop, "take('r', read(b));");
            assert_eq!(got, json!({"r": after}), "{steps}");
        }
        // each to its end, or to the chunk past its limit
        assert_eq!(counts(), (4 + 1 + 2 + 1, 4));
        run(runtime, "globalThis.b = body('+ab +cd');");
        recorded(runtime, event_loop, "take('r', read(b));");
        let got = recorded(runtime, event_loop, "take('r', read_whole(b, 2));");
        assert_eq!(got, json!({"r": "cd"}));
    });
}

/// A whole read of a source that never waits leaves the event loop its turns:
/// a read begun after it settles first.
#[test]
fn a_whole_read_of_a_ready_source_lets_others_settle() {
    on_bodies(|runtime, event_loop| {
        let steps = "+a ".repeat(1000);
        run(
            runtime,
            &format!(
                "results = [];
read_whole(body('{steps}'), 1000).then(() => results.push('whole'));
read(body('+b')).then(() => results.push('after'));"
            ),
        );
        assert!(drain(runtime, event_loop), "the event loop hung");
        assert_eq!(results(runtime), json!(["after", "whole"]));
    });
}

/// A chunk, the end, and a whole body each settle with a record of no
/// prototype, so a `then` a program defines on `Object.prototype` is never
/// read of one, nor of the bytes.
#[test]
fn a_read_s_value_shows_no_then_of_a_program_s() {
    on_bodies(|runtime, event_loop| {
        run(
            runtime,
            "globalThis.seen = 0;
Object.defineProperty(Object.prototype, 'then', { get() { seen++; return undefined; } });
globalThis.b = body('+ab');
globalThis.look = (record) => [
	Object.getPrototypeOf(record) === null,
	Reflect.ownKeys(record),
	record.value instanceof Uint8Array && record.value.byteLength === record.value.buffer.byteLength,
];
(async () => {
	results.chunk = look(await read(b));
	results.end = look(await read(b));
	results.whole = look(await read_whole(body('+ab +cd'), 9));
	results.seen = seen;
})();",
        );
        assert!(drain(runtime, event_loop), "the event loop hung");
        let keys = json!(["done", "value"]);
        assert_eq!(
            results(runtime),
            json!({
                "chunk": [true, keys, true],
                "end": [true, keys, false],
                "whole": [true, keys, true],
                "seen": 0,
            })
        );
    });
}

/// Only a body is read or cancelled: a look-alike, a proxy of one, and
/// anything else are refused, a read by its promise.
#[test]
fn what_is_no_body_is_refused() {
    on_bodies(|runtime, event_loop| {
        // before the run made its first, and after
        for made in ["{}", "body('+ab')"] {
            let got = recorded(
                runtime,
                event_loop,
                &format!(
                    "globalThis.b = {made};
[undefined, 0, {{}}, Object.create(b), new Proxy(b, {{}})].forEach((value, index) => {{
	take(`read ${{index}}`, read(value));
	take(`whole ${{index}}`, read_whole(value, 9));
	try {{ cancel(value); }} catch (error) {{ results[`cancel ${{index}}`] = String(error); }}
	try {{ hold(value, true); }} catch (error) {{ results[`hold ${{index}}`] = String(error); }}
}});"
                ),
            );
            let got = got.as_object().unwrap();
            assert_eq!(got.len(), 20);
            for (label, refusal) in got {
                assert_eq!(refusal, &json!(type_error(NOT_A_BODY)), "{label}");
            }
        }
        assert_eq!(PULLED.get(), 0);
    });
}

/// Cancelling drops an idle body's source at once, and a pending read's with
/// its task, its promise rejected with the reason as given, wherever the
/// read's work is: not begun, waiting, or done and not delivered.
#[test]
fn cancelling_drops_the_source_and_ends_a_pending_read() {
    on_bodies(|runtime, event_loop| {
        let turn = || event_loop.block_on(tokio::task::yield_now());
        run(runtime, "globalThis.b = body('+ab'); cancel(b, 'why');");
        assert_eq!(counts(), (0, 1));
        let lost = json!({"r": type_error(LOST)});
        assert_eq!(recorded(runtime, event_loop, "take('r', read(b));"), lost);
        for (at, (steps, begin, whole)) in [
            ("never", false, false),
            ("never", true, false),
            ("+ab", true, false),
            ("+ab never", true, true),
        ]
        .into_iter()
        .enumerate()
        {
            let read = if whole { "read_whole(b, 9)" } else { "read(b)" };
            run(
                runtime,
                &format!("results = {{}}; globalThis.b = body('{steps}'); take('r', {read});"),
            );
            if begin {
                turn();
            }
            assert_eq!(pending(runtime), 1);
            run(runtime, "cancel(b, 7); cancel(b, 8);");
            assert_eq!(pending(runtime), 0);
            turn();
            // a chunk posted has its source beside it until the post is run
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(DROPPED_SOURCES.get(), 2 + at, "{steps}");
            assert_eq!(results(runtime), json!({"r": [7]}), "{steps}");
            assert_eq!(recorded(runtime, event_loop, "take('r', read(b));"), lost);
        }
        // one at its end stays there
        let got = recorded(
            runtime,
            event_loop,
            "globalThis.b = body(''); take('first', read(b));",
        );
        assert_eq!(got, json!({"first": ["end", null]}));
        let got = recorded(runtime, event_loop, "cancel(b, 9); take('r', read(b));");
        assert_eq!(got, json!({"r": ["end", null]}));
    });
}

/// A body whose handle is collected drops its source, and one collected
/// while a read is pending drops it once the read has settled as it would
/// have, whole or not.
#[test]
fn a_collected_body_s_source_is_dropped_after_its_pending_read() {
    on_bodies(|runtime, event_loop| {
        run(runtime, "(() => { body('+ab'); })();");
        assert_eq!(bodies(runtime), 1);
        runtime.v8_isolate().low_memory_notification();
        assert_eq!((bodies(runtime), counts()), (0, (0, 1)));
        for (at, (read, expected)) in [
            ("read(body('~ab +cd'))", "ab"),
            ("read_whole(body('~ab +cd'), 9)", "abcd"),
        ]
        .into_iter()
        .enumerate()
        {
            run(
                runtime,
                &format!("results = {{}}; (() => {{ take('r', {read}); }})();"),
            );
            event_loop.block_on(tokio::task::yield_now());
            runtime.v8_isolate().low_memory_notification();
            assert_eq!((bodies(runtime), DROPPED_SOURCES.get()), (0, 1 + at));
            assert_eq!(pending(runtime), 1);
            assert!(drain(runtime, event_loop), "the event loop hung");
            assert_eq!(results(runtime), json!({"r": expected}));
            assert_eq!(DROPPED_SOURCES.get(), 2 + at);
        }
    });
}

/// Bodies made and dropped leave nothing in the table, and V8 counts what
/// each one's source keeps until it's collected.
#[test]
fn bodies_made_and_dropped_leave_nothing() {
    const MADE: usize = 10_000;
    on_bodies(|runtime, _| {
        runtime.v8_isolate().low_memory_notification();
        let before = external(runtime);
        run(
            runtime,
            &format!("(() => {{ for (let i = 0; i < {MADE}; i++) body('+ab'); }})();"),
        );
        let live = bodies(runtime);
        assert_eq!(live + DROPPED_SOURCES.get(), MADE);
        let each = i64::try_from(HELD + size_of::<super::Body>()).unwrap();
        assert_eq!(
            external(runtime) - before,
            i64::try_from(live).unwrap() * each
        );
        runtime.v8_isolate().low_memory_notification();
        assert_eq!(bodies(runtime), 0);
        assert_eq!(DROPPED_SOURCES.get(), MADE);
        assert_eq!(external(runtime), before);
    });
}

/// V8 stops counting what a source keeps once it's dropped, at the end,
/// failed, or cancelled, while the handle lives, and counts it on while a
/// read is pending and once a chunk came.
#[test]
fn a_dropped_source_is_counted_no_more() {
    on_bodies(|runtime, event_loop| {
        let held = i64::try_from(HELD).unwrap();
        run(runtime, "globalThis.b = body('+ab');");
        runtime.v8_isolate().low_memory_notification();
        let before = external(runtime);
        run(runtime, "read(b);");
        assert!(drain(runtime, event_loop), "the event loop hung");
        runtime.v8_isolate().low_memory_notification();
        assert_eq!(external(runtime), before);
        for (steps, end) in [
            ("", "read(b)"),
            ("+ab", "read_whole(b, 9)"),
            ("!cut", "read(b)"),
            ("+ab", "read_whole(b, 1)"),
            ("+ab", "cancel(b)"),
            ("never", "(read(b).catch(() => {}), cancel(b))"),
        ] {
            run(runtime, &format!("globalThis.b = body('{steps}');"));
            runtime.v8_isolate().low_memory_notification();
            let before = external(runtime);
            run(
                runtime,
                &format!("Promise.resolve({end}).then(() => {{}}, () => {{}});"),
            );
            if end.starts_with("read") {
                assert_eq!(external(runtime), before, "{steps} {end}");
            }
            assert!(drain(runtime, event_loop), "the event loop hung");
            runtime.v8_isolate().low_memory_notification();
            assert_eq!(external(runtime), before - held, "{steps} {end}");
        }
    });
}

/// A read that can't begin, called outside the event loop's runtime, rejects
/// naming what's missing, and loses the body, its source dropped and counted
/// no more.
#[test]
fn a_read_that_cannot_begin_loses_the_body() {
    PULLED.set(0);
    DROPPED_SOURCES.set(0);
    let event_loop = event_loop();
    let mut runtime = {
        let _entered = event_loop.enter();
        new_runtime(NATIVE_MEMBERS, Some(Authority::default()))
    };
    run(&mut runtime, TAKE);
    run(&mut runtime, "globalThis.b = body('+ab');");
    let before = external(&mut runtime);
    run(&mut runtime, "take('first', read(b));");
    assert_eq!(counts(), (0, 1));
    assert_eq!(
        external(&mut runtime),
        before - i64::try_from(HELD).unwrap()
    );
    let _entered = event_loop.enter();
    run(&mut runtime, "take('second', read(b));");
    assert!(drain(&mut runtime, &event_loop), "the event loop hung");
    assert_eq!(
        results(&mut runtime),
        json!({"first": format!("Error: {NO_EVENT_LOOP}"), "second": type_error(LOST)})
    );
}

/// A run's end drops every body's source: one unread while the isolate
/// lives, and one being read with the event loop's runtime.
#[test]
fn a_spent_runtime_dropped_drops_every_source() {
    PULLED.set(0);
    DROPPED_SOURCES.set(0);
    let event_loop = event_loop();
    let mut runtime = {
        let _entered = event_loop.enter();
        let mut runtime = new_runtime(NATIVE_MEMBERS, Some(Authority::default()));
        run(
            &mut runtime,
            "globalThis.unread = body('+ab');
globalThis.reading = body('never');
read(reading);",
        );
        runtime
    };
    event_loop.block_on(tokio::task::yield_now());
    assert_eq!((bodies(&mut runtime), counts()), (2, (1, 0)));
    let table = read_run(&mut runtime, |run| run.bodies.table()).unwrap();
    drop(SpentRuntime::new(runtime, event_loop));
    assert_eq!((table.len(), counts()), (0, (1, 2)));
}
