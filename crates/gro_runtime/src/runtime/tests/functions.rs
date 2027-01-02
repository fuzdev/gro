//! Tests of the functions the bootstrap is handed: which they are, what
//! eval gets of each, and that nothing of them is left once a runtime has
//! started.

use super::*;
use crate::bootstrap::functions::{
    FETCH_FUNCTIONS, FETCHED_FUNCTIONS, FUNCTIONS, InEval, SIGNAL_FUNCTIONS,
};

/// The functions the bootstrap is handed, and then those the fetch classes'
/// script is (`fetched.`, `fetch.`, `signal.`), each with what eval gets, pinned in
/// `tests/bootstrap_functions.txt` in each table's order, so one added,
/// or one eval comes to keep, fails here and gets a look: one that reads
/// the clock, randomness, or a blob is refused, and one that carries
/// authority checks it first, as `namespace` does. To accept a change
/// deliberately, write the list the assertion prints over the file.
#[test]
fn the_functions_the_bootstrap_is_handed_are_pinned() {
    let pinned = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/bootstrap_functions.txt"
    ))
    .unwrap();
    let mut listed = String::new();
    for (prefix, table) in [
        ("", FUNCTIONS),
        ("fetched.", FETCHED_FUNCTIONS),
        ("fetch.", FETCH_FUNCTIONS),
        ("signal.", SIGNAL_FUNCTIONS),
    ] {
        for function in table {
            let in_eval = match function.in_eval {
                InEval::Kept => "kept",
                InEval::Refused => "refused",
            };
            listed.extend([prefix, function.name, " ", in_eval, "\n"]);
        }
    }
    assert_eq!(
        listed, pinned,
        "the functions the bootstrap is handed differ from tests/bootstrap_functions.txt; \
             update it only if the change is deliberate (see this test's doc)"
    );
}

/// What each function threw, called with no argument on a runtime started
/// as `start` says, in each mode, or `returned`; the functions' keys and the
/// object's prototype; and what `namespace` did in a runtime with no
/// authority, in a run that grants nothing, and in one that grants the
/// script's arguments. No run here grants `exit`.
pub(super) fn handed_functions(start: Start) -> Value {
    let names: Vec<&str> = FUNCTIONS.iter().map(|function| function.name).collect();
    let source = format!(
        "const {{ host }} = __bootstrap;
const thrown = {{}};
for (const name of {}) {{
\ttry {{
\t\thost[name]();
\t\tthrown[name] = 'returned';
\t}} catch (error) {{
\t\tthrown[name] = `${{error.constructor.name}}: ${{error.message}}`;
\t}}
}}
JSON.stringify({{
\tthrown,
\tprototype: Object.getPrototypeOf(host),
\tfunctions: Object.keys(host).filter((key) => typeof host[key] === 'function'),
\tconstructs: Object.keys(host).filter((key) => 'prototype' in Object(host[key])),
}})",
        serde_json::to_string(&names).unwrap()
    );
    let handed = |name: &str, mode: Mode, authority: Option<Authority>| {
        let source = source.clone();
        on_runtime(name, start, mode, move |runtime| {
            if let Some(authority) = authority {
                put_new_run(runtime, authority, host_data());
            }
            script_json(runtime, source)
        })
    };
    let granted = Authority::confined(Grants {
        args: Some(ArgsGrant {}),
        ..Grants::default()
    });
    json!({
        "none_eval": handed("handed_none_eval", Mode::Eval, None),
        "none_run": handed("handed_none_run", Mode::Run, None),
        "empty_run": handed("handed_empty_run", Mode::Run, Some(Authority::default())),
        "granted_run": handed("handed_granted_run", Mode::Run, Some(granted)),
    })
}

/// The bootstrap is handed every function of the table, on an object with no
/// prototype, none a constructor, from either start and in either mode.
/// Eval's object holds the refusal under each name the table refuses and
/// the function itself under every other.
#[test]
fn eval_is_handed_the_refusal_for_each_function_it_refuses() {
    let refusal = format!("Error: {}", bootstrap::REFUSED);
    let names: Vec<&str> = FUNCTIONS.iter().map(|function| function.name).collect();
    for start in STARTS {
        let results = probed("handed_functions", start);
        for case in ["none_eval", "none_run"] {
            assert_eq!(results[case]["functions"], json!(names), "{case} {start:?}");
            assert_eq!(results[case]["prototype"], Value::Null, "{case} {start:?}");
            assert_eq!(results[case]["constructs"], json!([]), "{case} {start:?}");
        }
        for function in FUNCTIONS {
            let name = function.name;
            let eval = &results["none_eval"]["thrown"][name];
            let run = &results["none_run"]["thrown"][name];
            assert_ne!(run, refusal.as_str(), "{name} {start:?}");
            match function.in_eval {
                InEval::Refused => assert_eq!(eval, refusal.as_str(), "{name} {start:?}"),
                InEval::Kept => assert_eq!(eval, run, "{name} {start:?}"),
            }
        }
    }
}

/// `namespace`, called by a runtime that holds no authority (eval's), in
/// either mode and from either start, throws `not_granted` naming itself
/// before its body runs; and runs in a run whatever it grants, nothing
/// included, so its refusals are the missing authority's: called by a script
/// that is no row's, it gets past its check to refuse the caller.
#[test]
fn namespace_refuses_without_an_authority() {
    for start in STARTS {
        let results = probed("handed_functions", start);
        for (cases, expected) in [
            (
                ["none_eval", "none_run"],
                "Error: not_granted: namespace is a host function, and this runtime holds no \
                     authority, so it runs none",
            ),
            (
                ["empty_run", "granted_run"],
                "TypeError: a namespace is asked for by a builtin's own script",
            ),
        ] {
            for case in cases {
                assert_eq!(
                    results[case]["thrown"]["namespace"], expected,
                    "{case} {start:?}"
                );
            }
        }
    }
}

/// Nothing the bootstrap is handed is on the global object once a runtime
/// has started.
#[test]
fn a_started_runtime_s_global_holds_none_of_what_was_handed_over() {
    for mode in [Mode::Eval, Mode::Run] {
        let left = on_started_runtime("handed_left", mode, |runtime| {
            script_json(
                runtime,
                "JSON.stringify(['__bootstrap', 'Deno', 'host', 'take_host'].filter(
\t(name) => name in globalThis
))",
            )
        });
        assert_eq!(left, json!([]), "{mode:?}");
    }
}

/// A digest reads the bytes a buffer or a view spans, whatever the buffer:
/// fixed or resizable, whole or in part, on V8's heap or off it, and none of
/// a detached one's.
#[test]
fn a_digest_reads_the_bytes_of_any_buffer() {
    let digests = on_new_runtime("digests", Mode::Run, |runtime| {
        script_json(
            runtime,
            "const hex = (data) => Array.from(new Uint8Array(__bootstrap.host.digest(1, data))).join();
const filled = (options) => {
\tconst buffer = new ArrayBuffer(300, options);
\tnew Uint8Array(buffer).fill(7);
\treturn buffer;
};
const fixed = filled();
const resizable = filled({ maxByteLength: 600 });
const detached = filled();
const view = new Uint8Array(detached);
detached.transfer();
JSON.stringify([
\t[fixed, resizable, new Uint8Array(300).fill(7), new Uint8Array(resizable)].map(hex),
\t[new Uint8Array(8).fill(7), new DataView(fixed, 3, 8), new DataView(resizable, 3, 8)].map(hex),
\t[new ArrayBuffer(0), detached, view].map(hex),
])",
        )
    });
    for same in digests.as_array().unwrap() {
        let same = same.as_array().unwrap();
        assert!(same.iter().all(|digest| *digest == same[0]), "{same:?}");
    }
    let firsts: Vec<&Value> = digests
        .as_array()
        .unwrap()
        .iter()
        .map(|same| &same[0])
        .collect();
    assert!(firsts[0] != firsts[1] && firsts[1] != firsts[2] && firsts[0] != firsts[2]);
}
