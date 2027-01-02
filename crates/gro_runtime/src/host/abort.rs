//! What a program's `AbortSignal` ends: a watch ([`super::fs::watch`]), or the
//! child of a `spawn` call ([`super::spawn::launch`]).
//!
//! The host follows the signal with one of its own ([`follow`]), made by the
//! fetch classes' script (`js/fetch_classes.js`'s `open_signal`), loaded at the
//! run's first, so no listener of the program's stops what the abort ends. The
//! program's signal holds its follower weakly, and the run's table
//! ([`SignalState`]) holds it until what it ends is over, when its [`Following`]
//! is dropped. So a signal passed to many calls keeps nothing of one that's over
//! but a weak reference, gone once the follower is collected, and a follower
//! holds no run open, nor does the timer of an `AbortSignal.timeout`.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Waker};

use super::fetched;
use super::fs::watch::{self, WatchNumber};
use super::{name, own_data, throw_type_error};
use crate::bootstrap::functions::SIGNAL_FUNCTIONS;
use crate::runtime_state::{RunState, state_of};

/// What an option that's no signal throws, the Node modules' message.
const NOT_A_SIGNAL: &str = "`signal` is an `AbortSignal`";

/// The number of a follower, which no other in the run's table has.
type FollowerNumber = u32;

/// The run's followers of its program's signals, touched only on the isolate's
/// thread.
#[derive(Default)]
pub struct SignalState {
    /// The script's functions, once a signal was given.
    script: OnceCell<Script>,
    /// The number the next follower takes.
    next: Cell<FollowerNumber>,
    followed: Rc<RefCell<HashMap<FollowerNumber, Followed>>>,
}

/// The fetch classes' script's functions for a signal.
struct Script {
    /// A follower of a signal, `undefined` for anything else.
    follow: v8::Global<v8::Function>,
    /// A follower's reason when it aborted, else [`end_signaled`] called when it
    /// does.
    heed: v8::Global<v8::Function>,
}

/// A follower, and what its abort ends.
struct Followed {
    ends: Ends,
    /// The program's signal holds it weakly.
    _follower: v8::Global<v8::Value>,
}

/// What an abort ends.
pub enum Ends {
    /// A watch.
    Watch(WatchNumber),
    /// A call's child, stopped by the task that watches it.
    Child(Arc<Abort>),
}

/// A follower's place in the run's table, which it leaves when this is dropped.
pub struct Following {
    number: FollowerNumber,
    followed: Rc<RefCell<HashMap<FollowerNumber, Followed>>>,
}

impl Drop for Following {
    fn drop(&mut self) {
        let followed = self.followed.borrow_mut().remove(&self.number);
        // once the borrow ended
        drop(followed);
    }
}

/// What following a signal found.
pub enum Heeded<'s> {
    /// It hasn't aborted, and ends what it was given for when it does.
    Following(Following),
    /// It had aborted, for this reason.
    Aborted(v8::Local<'s, v8::Value>),
}

/// Tells a child's task, from the isolate's thread, that its call's signal
/// aborted.
#[derive(Debug, Default)]
pub struct Abort(Mutex<AbortState>);

/// What [`Abort`] holds.
#[derive(Debug, Default)]
struct AbortState {
    /// Whether the signal aborted and the task hasn't heard.
    aborted: bool,
    /// The task's waker.
    waker: Option<Waker>,
}

impl Abort {
    /// The signal aborted.
    pub(super) fn abort(&self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.aborted = true;
        let waker = state.waker.take();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Whether the signal aborted, `true` once, else the task of `cx` woken when it
    /// does.
    pub fn poll(&self, cx: &Context<'_>) -> bool {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if std::mem::take(&mut state.aborted) {
            return true;
        }
        match &mut state.waker {
            Some(waker) => waker.clone_from(cx.waker()),
            None => state.waker = Some(cx.waker().clone()),
        }
        false
    }
}

/// A follower of `signal`, or a `TypeError` thrown for what isn't one. Making it
/// can run code a program put as `AbortSignal`'s parent class.
pub fn follow<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    signal: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
    let follower = call(scope, &script(state, scope)?.follow, &[signal])?;
    if follower.is_undefined() {
        throw_type_error(scope, NOT_A_SIGNAL);
        return None;
    }
    Some(follower)
}

/// Has `follower` end what `ends` says when it aborts, unless it has, or what it's
/// given for is over first. `None` with an exception pending when V8 threw.
pub fn heed<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    follower: v8::Local<'s, v8::Value>,
    ends: Ends,
) -> Option<Heeded<'s>> {
    let signals = &state.signals;
    let number = signals.next.get();
    signals.next.set(number.wrapping_add(1));
    let argument = v8::Integer::new_from_unsigned(scope, number).into();
    let reason = call(scope, &script(state, scope)?.heed, &[follower, argument])?;
    if !reason.is_undefined() {
        return Some(Heeded::Aborted(reason));
    }
    let followed = Followed {
        ends,
        _follower: v8::Global::new(scope, follower),
    };
    signals.followed.borrow_mut().insert(number, followed);
    Some(Heeded::Following(Following {
        number,
        followed: Rc::clone(&signals.followed),
    }))
}

/// What `function` returns for `arguments`.
fn call<'s>(
    scope: &v8::PinScope<'s, '_>,
    function: &v8::Global<v8::Function>,
    arguments: &[v8::Local<'s, v8::Value>],
) -> Option<v8::Local<'s, v8::Value>> {
    let undefined = v8::undefined(scope).into();
    v8::Local::new(scope, function).call(scope, undefined, arguments)
}

/// The script's functions for a signal, the script loaded at the run's first.
fn script<'a>(state: &'a RunState, scope: &v8::PinScope<'_, '_>) -> Option<&'a Script> {
    let held = &state.signals.script;
    if held.get().is_none() {
        let opened = fetched::open(state, scope, "open_signal", SIGNAL_FUNCTIONS)?;
        let opened = v8::Local::<v8::Object>::try_from(opened).ok()?;
        let function = |key: &str| {
            let function = own_data(scope, opened, name(scope, key)?).ok()??;
            let function = v8::Local::<v8::Function>::try_from(function).ok()?;
            Some(v8::Global::new(scope, function))
        };
        let _ = held.set(Script {
            follow: function("0")?,
            heed: function("1")?,
        });
    }
    held.get()
}

/// `end_signaled(number)`: the follower of this number aborted.
pub fn end_signaled<'s>(
    scope: &v8::PinScope<'s, '_>,
    [number]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let number = v8::Local::<v8::Uint32>::try_from(number).ok()?.value();
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let followed = state.signals.followed.borrow_mut().remove(&number);
    match followed?.ends {
        Ends::Watch(watch) => watch::end(state, scope, watch),
        Ends::Child(abort) => abort.abort(),
    }
    None
}
