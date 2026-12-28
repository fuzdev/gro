//! The one way to a `net` handle: a run a test starts, given one as the global
//! `net`, since no program can import the module. No release build has it.

pub mod cases;
pub mod site;
pub mod tls_server;

#[cfg(feature = "testing")]
mod next_run;

#[cfg(feature = "testing")]
pub use next_run::{Way, give_next_run, install_next};

use deno_core::JsRuntime;

use super::{NATIVE_MEMBERS, Reached};
use crate::host::native;
use crate::runtime_state::state_of;

/// Defines the root handle of `reached` as `runtime`'s global `net`.
pub fn install(runtime: &mut JsRuntime, reached: Reached) -> Option<()> {
    deno_core::scope!(scope, runtime);
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    state.net.reach(reached);
    let global = scope.get_current_context().global(scope);
    // what a row's own script hands over
    let error = global.get(scope, v8::String::new(scope, "Error")?.into())?;
    state.classes.hand_over(scope, error);
    let namespace = native::unlisted_namespace(state, scope, NATIVE_MEMBERS)?;
    let name = v8::String::new(scope, "net")?.into();
    let net = namespace.get(scope, name)?;
    global.set(scope, name, net).map(drop)
}
