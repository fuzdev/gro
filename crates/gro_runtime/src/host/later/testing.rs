//! What a test of `later` members runs them on: a runtime from source, over
//! an event loop's runtime of its own, that holds the run's table of pending
//! settlements, the test's members its globals.

use std::time::Duration;

use deno_core::{JsRuntime, PollEventLoopOptions, RuntimeOptions};
use serde_json::Value;

use crate::Authority;
use crate::host::HostData;
use crate::host::native::{NativeMember, probe};
use crate::runtime_state::state_of;
use crate::runtime_state::testing::put_new_run;

/// How long a drained event loop may take before a test calls it hung.
pub const HUNG: Duration = Duration::from_secs(10);

/// The JS the tests define first: `results`, each settlement's by its
/// label, and `record`, which records one there.
const HELPERS: &str = "globalThis.results = {};
globalThis.record = (label, promise) => promise.then(
	(value) => { results[label] = ['fulfilled', typeof value === 'object' ? { ...value } : value]; },
	(error) => { results[label] = ['rejected', `${error.constructor.name}: ${error.message}`]; },
);";

/// Makes a runtime from source over a fresh event loop's runtime, entered,
/// with a run's state of `authority` (none for `None`), `members` as globals,
/// and [`HELPERS`] run, and hands both to `test`.
pub fn on_runtime<R>(
    members: &[NativeMember],
    authority: Option<Authority>,
    test: impl FnOnce(&mut JsRuntime, &tokio::runtime::Runtime) -> R,
) -> R {
    let event_loop = event_loop();
    let _entered = event_loop.enter();
    let mut runtime = new_runtime(members, authority);
    test(&mut runtime, &event_loop)
}

/// A current-thread event loop's runtime, as a run's is.
pub fn event_loop() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// [`on_runtime`]'s runtime, made inside the event loop's runtime.
pub fn new_runtime(members: &[NativeMember], authority: Option<Authority>) -> JsRuntime {
    let mut runtime = JsRuntime::new(RuntimeOptions::default());
    if let Some(authority) = authority {
        put_new_run(&mut runtime, authority, HostData::default());
    }
    prepare(&mut runtime, members);
    runtime
}

/// Gives `runtime` `members` as globals, and runs [`HELPERS`].
pub fn prepare(runtime: &mut JsRuntime, members: &[NativeMember]) {
    {
        deno_core::scope!(scope, runtime);
        let global = scope.get_current_context().global(scope);
        for member in members {
            let function = probe::function_of(scope, member).unwrap();
            let key = v8::String::new(scope, member.name).unwrap();
            global.set(scope, key.into(), function.into()).unwrap();
        }
    }
    runtime.execute_script("<test>", HELPERS).unwrap();
}

/// Runs `source`.
pub fn run(runtime: &mut JsRuntime, source: &str) {
    runtime.execute_script("<test>", source.to_owned()).unwrap();
}

/// The settlements recorded so far.
pub fn results(runtime: &mut JsRuntime) -> Value {
    let value = runtime
        .execute_script("<test>", "JSON.stringify(results)")
        .unwrap();
    deno_core::scope!(scope, runtime);
    let json = v8::Local::new(scope, value).to_rust_string_lossy(scope);
    serde_json::from_str(&json).unwrap()
}

/// How many settlements the run's table holds.
pub fn pending(runtime: &mut JsRuntime) -> usize {
    state_of(runtime.v8_isolate())
        .and_then(|state| state.run.as_ref().map(|run| run.later.len()))
        .unwrap_or_default()
}

/// What `source`, run and its settlements waited for, recorded.
pub fn recorded(
    runtime: &mut JsRuntime,
    event_loop: &tokio::runtime::Runtime,
    source: &str,
) -> Value {
    run(runtime, &format!("results = {{}}; {source}"));
    assert!(drain(runtime, event_loop), "the event loop hung: {source}");
    assert_eq!(pending(runtime), 0, "{source}");
    results(runtime)
}

/// Runs the event loop until nothing is pending: `false` when it's still
/// pending after [`HUNG`], or failed.
pub fn drain(runtime: &mut JsRuntime, event_loop: &tokio::runtime::Runtime) -> bool {
    drain_within(runtime, event_loop, HUNG)
}

/// Runs the event loop until nothing is pending: `false` when it's still
/// pending after `limit`, or failed.
pub fn drain_within(
    runtime: &mut JsRuntime,
    event_loop: &tokio::runtime::Runtime,
    limit: Duration,
) -> bool {
    event_loop.block_on(async {
        tokio::time::timeout(
            limit,
            runtime.run_event_loop(PollEventLoopOptions::default()),
        )
        .await
        .is_ok_and(|ended| ended.is_ok())
    })
}
