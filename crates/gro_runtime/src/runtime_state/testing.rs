//! Changing a runtime's state between its calls, which only a test does.

use std::rc::Rc;
use std::sync::Arc;

use deno_core::JsRuntime;
use deno_web::BlobStore;

use super::{RunParts, RunState, RuntimeState};
use crate::bootstrap::{Determinism, Instances};
use crate::host::HostData;
use crate::loader::RefusalLog;
use crate::web_script::WebScriptSources;
use crate::{Authority, ConsoleOptions};

/// A run's state granting what `authority` does, holding `data`, over
/// `runtime`'s event loop, everything else as a run's start leaves it but
/// for `exit`, which it has none of.
pub fn run_state(runtime: &JsRuntime, authority: Authority, data: HostData) -> RunState {
    RunState::new(
        runtime,
        RunParts {
            instances: Instances::of(&authority),
            authority,
            data,
            refusals: RefusalLog::default(),
            exit: None,
        },
    )
}

/// Gives `runtime` the run state `run`, or none, returning the one it had: a
/// runtime with no state at all, made by `deno_core` alone, gets one with the
/// defaults.
pub fn put_run(runtime: &mut JsRuntime, run: Option<RunState>) -> Option<RunState> {
    let isolate = runtime.v8_isolate();
    let mut state = isolate.remove_slot::<Rc<RuntimeState>>().map_or_else(
        || RuntimeState {
            console: ConsoleOptions::default(),
            determinism: Determinism::Allowed,
            web_scripts: WebScriptSources {
                table: &[],
                files: None,
                cache: &[],
            },
            blobs: Arc::new(BlobStore::default()),
            run: None,
        },
        |state| Rc::try_unwrap(state).unwrap_or_else(|_| panic!("a call still holds the state")),
    );
    let had = std::mem::replace(&mut state.run, run);
    isolate.set_slot(Rc::new(state));
    had
}

/// Gives `runtime` a new [`run_state`].
pub fn put_new_run(runtime: &mut JsRuntime, authority: Authority, data: HostData) {
    let run = run_state(runtime, authority, data);
    put_run(runtime, Some(run));
}

/// Changes `runtime`'s run state, which it has.
pub fn change_run(runtime: &mut JsRuntime, change: impl FnOnce(&mut RunState)) {
    let mut run = put_run(runtime, None).unwrap();
    change(&mut run);
    put_run(runtime, Some(run));
}

/// What `read` finds in `runtime`'s run state, which it has.
pub fn read_run<T>(runtime: &mut JsRuntime, read: impl FnOnce(&RunState) -> T) -> T {
    let state = super::state_of(runtime.v8_isolate()).unwrap();
    read(state.run.as_ref().unwrap())
}
