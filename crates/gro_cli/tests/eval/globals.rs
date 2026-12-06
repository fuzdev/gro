//! What eval's code sees: the JIT and `WebAssembly`'s streaming functions,
//! code generation from strings, the locale, the console, the pinned global
//! names, and the lazily loaded globals' first use short of stack.

use serde_json::json;

use crate::support::{LAZY_STACK_CASES, WASM_STREAMING_REFUSAL, assert_swept};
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
/// reject with the `TypeError` a run's do, since eval's start registers the
/// same streaming handler, and a source that rejects with its own reason;
/// jitless there is no `WebAssembly` to call.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn wasm_streaming_rejects_with_a_type_error_with_the_jit() {
    let refusal = format!("TypeError: {WASM_STREAMING_REFUSAL}");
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

/// Every global name eval's code sees, pinned: jitless in
/// `global_names_jitless.txt`, and with `--jit` in `global_names.txt`, which
/// adds only `WebAssembly`. Each is `gro run`'s list, `run/global_names.txt`,
/// without the timers, `Blob`, and `File`, which eval deletes (and jitless,
/// without `WebAssembly`). To accept a change deliberately, rerun it with
/// `UPDATE_FIXTURES=1`, which writes both values over their files, one name
/// a line, instead of comparing them, then checks the two lists against
/// each other and `run`'s: `UPDATE_FIXTURES=1 cargo xtask build --verify`
/// (update `run`'s list first).
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_global_names_are_pinned() {
    let names = |args: &[&str]| -> String {
        let run = eval(args);
        assert_eq!(run.code, 0, "{}\n{}", run.stdout, run.stderr);
        let names: Vec<&str> = run.envelope["value"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        lines(&names)
    };
    let (jitless_path, jit_path) = (
        fixtures().join("global_names_jitless.txt"),
        fixtures().join("global_names.txt"),
    );
    let (seen_jitless, seen_jit) = (
        names(&["global_names.js"]),
        names(&["global_names.js", "--jit"]),
    );
    if std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1") {
        std::fs::write(&jitless_path, &seen_jitless).unwrap();
        std::fs::write(&jit_path, &seen_jit).unwrap();
    }
    let jitless = std::fs::read_to_string(&jitless_path).unwrap();
    assert_eq!(
        seen_jitless, jitless,
        "the global names differ from tests/fixtures/eval/global_names_jitless.txt; update it \
         only if the change is deliberate (see this test's doc)"
    );
    let jit = std::fs::read_to_string(&jit_path).unwrap();
    assert_eq!(
        seen_jit, jit,
        "the global names differ from tests/fixtures/eval/global_names.txt; update it only if \
         the change is deliberate (see this test's doc)"
    );
    let without_wasm: Vec<&str> = jit.lines().filter(|name| *name != "WebAssembly").collect();
    assert_eq!(jitless, lines(&without_wasm));
    let deleted = [
        "Blob",
        "File",
        "clearInterval",
        "clearTimeout",
        "setInterval",
        "setTimeout",
    ];
    let run = std::fs::read_to_string(fixtures().join("../run/global_names.txt")).unwrap();
    let run: Vec<&str> = run.lines().filter(|name| !deleted.contains(name)).collect();
    assert_eq!(jit, lines(&run));
}

/// `names`, one a line, each line ended.
fn lines(names: &[&str]) -> String {
    let mut text = names.join("\n");
    text.push('\n');
    text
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
