//! What eval's code sees: the JIT and `WebAssembly`'s streaming functions,
//! code generation from strings, the locale, the console, and the lazily
//! loaded globals' first use short of stack; every global and member is
//! `src/authority_map.json`'s, held by the escape suite.

use serde_json::json;

use crate::support::{LAZY_STACK_CASES, WASM_NO_RESPONSE, assert_swept};
use crate::{eval, eval_with, fixtures};

/// Jitless by default, so `WebAssembly` is absent; `--jit` brings it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn webassembly_comes_only_with_the_jit() {
    eval(&["wasm.js"]).assert_value(&json!("undefined"));
    eval(&["wasm.js", "--jit"]).assert_value(&json!("object"));
}

/// With `--jit`, `WebAssembly.compileStreaming` and `instantiateStreaming`
/// reject what their source settles to, since eval has no `Response`, with
/// the `TypeError` a run's give for what isn't one, and a source that rejects
/// with its own reason; jitless there is no `WebAssembly` to call.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn wasm_streaming_rejects_with_a_type_error_with_the_jit() {
    let refusal = format!("TypeError: {WASM_NO_RESPONSE}");
    eval(&["wasm_streaming.js", "--jit"]).assert_value(&json!([refusal, refusal, "mine"]));
}

/// Code generation from strings throws an `EvalError` in both modes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn code_generation_from_strings_throws_in_both_modes() {
    let thrown = json!({
        "eval": "EvalError",
        "indirect_eval": "EvalError",
        "function": "EvalError",
        "async_function": "EvalError",
    });
    eval(&["codegen.js"]).assert_value(&thrown);
    eval(&["codegen.js", "--jit"]).assert_value(&thrown);
}

/// The locale is `en-US` whatever the host's, which `gro run` would take.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn intl_is_en_us_whatever_the_host_locale() {
    let run = eval_with(&["intl.js"], None, &[("LC_ALL", "de_DE.UTF-8")]);
    run.assert_value(&json!({
        "number_locale": "en-US",
        "date_locale": "en-US",
        "number": "1,234.5",
    }));
}

/// Every console level goes to stderr, uncolored, even with `FORCE_COLOR`,
/// leaving stdout to the envelope.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_console_writes_to_stderr_uncolored() {
    let run = eval_with(&["console.js"], None, &[("FORCE_COLOR", "1")]);
    run.assert_value(&json!("logged"));
    assert_eq!(run.stderr, "1001\n1002\n1003\n1004\n");
}

/// Every web global eval has: its constructor and a method or two, the
/// value pinned in `web_surface.json` and the console's output in
/// `web_surface.txt`. The ops and classes the globals' code calls are called
/// through it, so one the runtime didn't register fails here where it's
/// called, and the timers, `Blob`, `File`, and the clock are as absent or
/// refused as `determinism: deny` leaves them.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn every_web_global_works() {
    let read = |file: &str| std::fs::read_to_string(fixtures().join(file)).unwrap();
    let run = eval(&["web_surface.js"]);
    run.assert_value(&serde_json::from_str(&read("web_surface.json")).unwrap());
    assert_eq!(run.stderr, read("web_surface.txt"));
}

/// Eval keeps `crypto.subtle.digest`, a function of its input alone: the
/// digests, shape, and refusals `gro run` holds to Node's
/// (`support::web_crypto_expected`), jitless and with `--jit`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn crypto_subtle_digest_is_kept() {
    let expected = json!(crate::support::web_crypto_expected());
    eval(&["../run/web_crypto.js"]).assert_value(&expected);
    eval(&["../run/web_crypto.js", "--jit"]).assert_value(&expected);
}

/// A web script's first load short of stack throws, and a later one works,
/// in eval as in a run (`run/lazy_stack/sweep.js`), on either engine: each
/// case eval runs, swept up from the stack's limit a frame apart, throws the
/// engine's `RangeError` nearest the limit and works above, each script
/// compiled once.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_web_script_s_first_load_short_of_stack_throws_and_a_later_one_works() {
    let report = gro_runtime::code_cache::testing::REPORT_ENV;
    for (case, later, in_eval) in LAZY_STACK_CASES {
        if !in_eval {
            continue;
        }
        let path = format!("../run/lazy_stack/{case}");
        for jit in [&[][..], &["--jit"]] {
            let args = [&[path.as_str()][..], jit].concat();
            let run = eval_with(&args, None, &[(report, "1")]);
            assert_eq!(
                run.code, 0,
                "{case} {jit:?}: {}\n{}",
                run.stdout, run.stderr
            );
            assert_swept(case, &run.envelope["value"], &run.stderr, later);
        }
    }
}
