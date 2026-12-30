//! The one way to a `net` handle: a run a test starts, given one as the global
//! `net`, since no program can import the module. No release build has it.
//!
//! A run `gro` starts, or a test's own process, is given it by a variable
//! ([`define_if_asked`]).

pub mod cases;
pub mod site;
pub mod tls_server;

use std::sync::Arc;

use deno_core::JsRuntime;

use super::super::dial::Dialer;
use crate::host::native;
use crate::runtime_state::state_of;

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
    define_in(scope)
}

fn define_in(scope: &v8::PinScope<'_, '_>) -> Option<()> {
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

/// Defines the root handle as [`define`] does where this process was started with
/// `net_helper::TEST_NET_ENV`, and where making the handle throws, what it threw in
/// its place.
///
/// # Panics
///
/// Panics if neither can be defined.
#[cfg(feature = "testing")]
#[expect(clippy::expect_used, reason = "only a test calls it")]
pub fn define_if_asked(runtime: &mut JsRuntime) {
    use super::super::helper::TEST_NET_ENV;

    if std::env::var_os(TEST_NET_ENV).is_none() {
        return;
    }
    deno_core::scope!(scope, runtime);
    v8::tc_scope!(let scope, scope);
    if define_in(scope).is_some() {
        return;
    }
    let threw = scope.exception().expect("making the net handle threw");
    let name = v8::String::new(scope, "net").expect("a short string");
    let global = scope.get_current_context().global(scope);
    global.set(scope, name.into(), threw).expect("it's defined");
}
