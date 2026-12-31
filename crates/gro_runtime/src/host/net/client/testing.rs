//! What tests of `net.fetch` share: the cases both runtimes run, the servers they
//! ask, and, in this crate's own, the root handle as the global `net` of a run that
//! imports no module.

pub mod cases;
pub mod site;
pub mod tls_server;

#[cfg(test)]
use {
    super::super::dial::Dialer, crate::host::native, crate::runtime_state::state_of,
    deno_core::JsRuntime, std::sync::Arc,
};

/// Defines the root handle of `runtime`'s run, which connects by `dialer`, as its
/// global `net`. `None`, with an exception pending, where the run isn't granted it.
#[cfg(test)]
pub fn install(runtime: &mut JsRuntime, dialer: Arc<Dialer>) -> Option<()> {
    let state = state_of(runtime.v8_isolate())?;
    state.run.as_ref()?.net.dial_by(dialer);
    define(runtime)
}

/// Defines the root handle of `runtime`'s run as its global `net`, as [`install`]
/// does, connecting as the run's own box has it.
#[cfg(test)]
pub fn define(runtime: &mut JsRuntime) -> Option<()> {
    deno_core::scope!(scope, runtime);
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let global = scope.get_current_context().global(scope);
    // what a row's own script hands over
    let error = global.get(scope, v8::String::new(scope, "Error")?.into())?;
    state.classes.hand_over(scope, error);
    let namespace = native::unheld_namespace(state, scope, "@fuzdev/gro/net.ts")?;
    let name = v8::String::new(scope, "net")?.into();
    let net = namespace.get(scope, name)?;
    global.set(scope, name, net).map(drop)
}
