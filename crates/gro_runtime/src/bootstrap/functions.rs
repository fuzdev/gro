//! What the host hands the bootstrap as each runtime starts: one object,
//! `host`, of the native functions the bootstrap and the scripts it loads
//! call, and of the run's choices its start reads.
//!
//! No snapshot holds any of it. [`hand_over`] makes the object once the
//! runtime's state is in place, from a snapshot or not, and calls the
//! bootstrap's `take_host`, which keeps what it needs (`js/bootstrap.js`) and
//! returns its `load`, which a run's state keeps (`crate::host::fetched`).
//! So none of these functions can be called while the bootstrap is
//! evaluated, which is when a snapshot is made. A script loaded later (the
//! fetch classes', a builtin's backing script) reads the object off the
//! bootstrap object it's called with. No program's code reaches the object
//! or a function on it: it's on `__bootstrap`, which the start deletes.
//! What reads a body the host fetched isn't on it, since only a run that
//! fetches has a use for that: it's a table of its own, [`FETCHED_FUNCTIONS`],
//! which `crate::host::fetched` hands to the fetch classes' script, as
//! `crate::host::net::client` does [`FETCH_FUNCTIONS`] and
//! `crate::host::abort` does [`SIGNAL_FUNCTIONS`].
//!
//! [`FUNCTIONS`] is the object's table: each function's name, its callback, and
//! what eval's runtime gets under the name, the function or
//! [`refused`], which throws as an op eval refuses does. The table is pinned
//! in `tests/bootstrap_functions.txt`.
//!
//! A function's body is in the module it's the native half of, and reads
//! each argument as the JS value passed. All but `namespace` are ungated:
//! they read only the run's own settings, write its output, compute over
//! what they're handed, or run the binary's own scripts. `namespace` makes
//! the builtins, so its first step is a native member's, the check that the
//! runtime holds an authority ([`crate::host::namespace`]).

use deno_core::JsRuntime;
use deno_core::error::JsError;

use super::{Determinism, Ops, console_target, is_all_stderr, throw_refused};
use crate::host::native::arguments;
use crate::host::throw_type_error;
use crate::report::report_js;
use crate::runtime_state::state_of;

/// What eval's runtime gets under a function's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InEval {
    /// The function.
    Kept,
    /// [`refused`] in its place.
    Refused,
}

/// A function the bootstrap is handed.
pub struct BootstrapFunction {
    /// Its name on the object.
    pub name: &'static str,
    /// Its callback, as V8 takes one.
    callback: fn() -> v8::FunctionCallback,
    /// What eval gets.
    pub in_eval: InEval,
}

/// Declares a table of them, each `Kept name = body;` or
/// `Refused name = body;`, by what eval gets. A body is a
/// `fn(&mut v8::PinScope<'s, '_>, [v8::Local<'s, v8::Value>; N]) ->
/// Option<v8::Local<'s, v8::Value>>`, or takes the scope shared, given its first `N` arguments,
/// `undefined` for one not passed, whose `None` is `undefined`, or what it
/// threw.
macro_rules! bootstrap_functions {
    ($(#[$doc:meta])* $table:ident: $($in_eval:ident $name:ident = $body:path;)*) => {
        $(#[$doc])*
        pub const $table: &[BootstrapFunction] = &[$(
            BootstrapFunction {
                name: stringify!($name),
                callback: || {
                    fn callback<'s>(
                        scope: &mut v8::PinScope<'s, '_>,
                        args: v8::FunctionCallbackArguments<'s>,
                        mut result: v8::ReturnValue<'s, v8::Value>,
                    ) {
                        if let Some(value) = $body(scope, arguments(&args)) {
                            result.set(value);
                        }
                    }
                    v8::MapFnTo::map_fn_to(callback)
                },
                in_eval: InEval::$in_eval,
            }
        ),*];
    };
}

bootstrap_functions! {
    /// Every function the bootstrap is handed.
    FUNCTIONS:
    Kept print = super::print;
    Kept check_headroom = super::check_headroom;
    Kept digest = crate::web_crypto::digest;
    Refused random_fill = crate::web_crypto::random_fill;
    Refused blob_bytes = crate::blob::blob_bytes;
    Refused parse_form = crate::form_data::parse_form;
    Kept structured_clone = crate::structured_clone::structured_clone;
    Kept load_script = crate::web_script::load_script;
    Kept namespace = crate::host::namespace;
}

bootstrap_functions! {
    /// Every function the fetch classes' script is handed with a run's first
    /// fetched response, in the order its `open_fetched` takes them. Eval has no
    /// run, so it's handed none.
    FETCHED_FUNCTIONS:
    Refused read_next = crate::host::fetched::read_next;
    Refused read_rest = crate::host::fetched::read_rest;
    Refused cancel = crate::host::fetched::cancel;
    Refused hold = crate::host::fetched::hold;
}

bootstrap_functions! {
    /// Every function the fetch classes' script is handed with a run's first
    /// `net.fetch`, in the order its `open_fetch` takes them: what a fetch's
    /// signal and its body's stream call.
    FETCH_FUNCTIONS:
    Refused end_fetch = crate::host::net::client::end_fetch;
    Refused give_chunk = crate::host::net::client::give_chunk;
    Refused fail_upload = crate::host::net::client::fail_upload;
}

bootstrap_functions! {
    /// Every function the fetch classes' script is handed with a run's first
    /// signal given a watch or a `spawn` call, in the order its `open_signal` takes them.
    SIGNAL_FUNCTIONS:
    Refused end_signaled = crate::host::abort::end_signaled;
}

impl BootstrapFunction {
    /// The function, made in `scope`'s context.
    pub fn make<'s>(&self, scope: &v8::PinScope<'s, '_>) -> Option<v8::Local<'s, v8::Function>> {
        make((self.callback)(), scope)
    }
}

/// `callback` as a function no code can construct with.
fn make<'s>(
    callback: v8::FunctionCallback,
    scope: &v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Function>> {
    v8::Function::builder_raw(callback)
        .constructor_behavior(v8::ConstructorBehavior::Throw)
        .build(scope)
}

/// The function eval gets in place of a refused one: it throws what an op
/// eval refuses throws, whatever it's passed.
fn refused(
    scope: &mut v8::PinScope<'_, '_>,
    _args: v8::FunctionCallbackArguments<'_>,
    _result: v8::ReturnValue<'_, v8::Value>,
) {
    throw_refused(scope);
}

/// Hands `runtime`'s bootstrap the host's object, before anything else runs
/// there: with [`Ops::Refused`], eval's, each function eval refuses is
/// [`refused`]. The runtime's state must be in place, since the object holds
/// the choices the bootstrap's start reads: each stream's color, whether
/// every level of the console goes to stderr, whether `console.clear()` does
/// nothing, and whether the start installs `determinism: deny`.
///
/// # Errors
///
/// Returns the report of what failed.
pub fn hand_over(runtime: &mut JsRuntime, ops: Ops) -> Result<(), String> {
    deno_core::scope!(scope, runtime);
    v8::tc_scope!(let scope, scope);
    if handed(scope, ops).is_some() {
        return Ok(());
    }
    Err(scope.exception().map_or_else(
        || "the bootstrap took no host functions".to_owned(),
        |thrown| report_js(&JsError::from_v8_exception(scope, thrown)).into(),
    ))
}

/// [`hand_over`], `None` with what failed thrown.
fn handed(scope: &v8::PinScope<'_, '_>, ops: Ops) -> Option<()> {
    let state = state_of(scope);
    let console = state.as_ref().map(|state| state.console);
    let choices = [
        (
            "color_stdout",
            console.is_some_and(|console| console.stdout.colors),
        ),
        (
            "color_stderr",
            console.is_some_and(|console| console.stderr.colors),
        ),
        ("all_to_stderr", is_all_stderr(scope)),
        ("keeps_screen", console_target(scope, false).1),
        (
            "deny",
            state
                .as_ref()
                .is_none_or(|state| state.determinism == Determinism::Denied),
        ),
    ];
    let len = FUNCTIONS.len() + choices.len();
    let mut names: Vec<v8::Local<'_, v8::Name>> = Vec::with_capacity(len);
    let mut values: Vec<v8::Local<'_, v8::Value>> = Vec::with_capacity(len);
    for function in FUNCTIONS {
        let made = if ops == Ops::Refused && function.in_eval == InEval::Refused {
            make(v8::MapFnTo::map_fn_to(refused), scope)?
        } else {
            function.make(scope)?
        };
        names.push(v8::String::new(scope, function.name)?.into());
        values.push(made.into());
    }
    for (name, choice) in choices {
        names.push(v8::String::new(scope, name)?.into());
        values.push(v8::Boolean::new(scope, choice).into());
    }
    let null = v8::null(scope).into();
    let host = v8::Object::with_prototype_and_properties(scope, null, &names, &values);

    let global = scope.get_current_context().global(scope);
    let key = v8::String::new(scope, "__bootstrap")?;
    let bootstrap = global.get(scope, key.into())?.to_object(scope)?;
    let key = v8::String::new(scope, "host")?;
    bootstrap.set(scope, key.into(), host.into())?;
    let key = v8::String::new(scope, "take_host")?;
    let take = bootstrap.get(scope, key.into())?;
    let take = v8::Local::<v8::Function>::try_from(take).ok()?;
    let load = take.call(scope, bootstrap.into(), &[])?;
    if let Some(run) = state.as_deref().and_then(|state| state.run.as_ref()) {
        run.fetched.keep_load(scope, load);
    }
    Some(())
}

/// `value`, an argument of a function of [`FUNCTIONS`], as the `T` its
/// callers pass, or `None` with a `TypeError` thrown, which only a script
/// out of step with the function could meet.
pub fn passed<'s, T>(
    scope: &v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, T>>
where
    v8::Local<'s, T>: TryFrom<v8::Local<'s, v8::Value>>,
{
    let passed = value.try_into().ok();
    if passed.is_none() {
        throw_type_error(scope, "a host function was passed a value it doesn't take");
    }
    passed
}
