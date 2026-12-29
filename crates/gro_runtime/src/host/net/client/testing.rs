//! The one way to a `net` handle: a run a test starts, given one as the global
//! `net`, since no program can import the module. No release build has it.

pub mod cases;
pub mod site;
pub mod tls_server;

#[cfg(feature = "testing")]
mod next_run;

#[cfg(feature = "testing")]
pub use next_run::{Way, give_next_run, install_next};

use std::sync::Arc;

use deno_core::JsRuntime;

use super::super::dial::Dialer;
use super::super::hosts::Hosts;
use crate::NetGrant;
use crate::host::native;
use crate::runtime_state::state_of;

/// A grant of `hosts`, each as `Hosts::granted` takes it, `None` where one isn't a
/// host.
pub fn grant<'a>(hosts: impl IntoIterator<Item = &'a str>) -> Option<NetGrant> {
    let hosts = Hosts::granted(hosts).ok()?;
    Some(NetGrant { hosts })
}

/// Defines the root handle of `runtime`'s run, which connects by `dialer`, as its
/// global `net`. `None`, with an exception pending, where the run isn't granted it.
pub fn install(runtime: &mut JsRuntime, dialer: Arc<Dialer>) -> Option<()> {
    let state = state_of(runtime.v8_isolate())?;
    state.run.as_ref()?.net.dial_by(dialer);
    define(runtime)
}

/// Defines the root handle of `runtime`'s run as its global `net`, as [`install`]
/// does, connecting as the run's own box has it.
pub fn define(runtime: &mut JsRuntime) -> Option<()> {
    deno_core::scope!(scope, runtime);
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let global = scope.get_current_context().global(scope);
    // what a row's own script hands over
    let error = global.get(scope, v8::String::new(scope, "Error")?.into())?;
    state.classes.hand_over(scope, error);
    let namespace = native::unbuilt_namespace(state, scope, "@fuzdev/gro/net.ts")?;
    let name = v8::String::new(scope, "net")?.into();
    let net = namespace.get(scope, name)?;
    global.set(scope, name, net).map(drop)
}
