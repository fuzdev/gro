//! Settling a native member's promise in a later turn: a member declared
//! `later` (`native.rs`) makes its promise and returns it pending, its work
//! goes on elsewhere (a thread, or a task on the event loop's own runtime),
//! and the work's result comes back to the isolate's thread, where the host
//! settles the promise as the event loop runs.
//!
//! The pieces are `deno_core`'s public API, so nothing here is an op, async
//! or not, nothing is in the snapshot, and no external reference is added.
//! A pending settlement is an entry in the run's table ([`LaterState`], in
//! the run's state): its resolver, a `v8::Global<v8::PromiseResolver>`, for
//! work that's a task, what aborts it, and for work a program's signal ends, what
//! follows the signal (`abort.rs`), under a number. The table counts
//! each in the runtime's `ExternalOpsTracker`, which keeps the event loop
//! from ending while the entry is pending, unless it's told not to
//! ([`LaterState::set_held`]). The work holds a [`Settler`],
//! which is `Send` and holds no V8 value: the number, a [`Poster`] (over
//! `V8CrossThreadTaskSpawner`, the queue `deno_core` drains on the isolate's
//! thread each turn of the event loop, a microtask checkpoint after), and the
//! member's `finish`, which makes the JS value of the work's `Send` result.
//! Settling posts a task that takes the entry out, uncounts it, makes the
//! value, and resolves or rejects; a task that finds no entry does nothing.
//! A post wakes the event loop from any thread at any moment, which
//! `deno_core`'s queue does only with gro's patch to it (`vendor/README.md`).
//!
//! The rules:
//!
//! - **Only the isolate's thread touches the table**, and the table holds
//!   the only V8 values of a settlement: a worker holds plain data, so a
//!   worker can't reach V8 however late it posts.
//! - **The count is the number of entries that are held.** An entry is held,
//!   and counted, when it's made, on the call ([`defer`]), and uncounted when
//!   it's taken out, in the posted task or by what ends it early ([`end`]), or
//!   when it's let go of, each on the isolate's thread, and it says itself
//!   whether it's counted, so whatever the threads do, nothing is uncounted
//!   twice: a second post for one entry, or one after the entry is gone, finds
//!   nothing and uncounts nothing. One that isn't held settles all the same
//!   while the run goes on, and is left pending when the run ends first.
//! - **A settlement always comes, unless its [`Settler`] is leaked.** A
//!   settler dropped unsettled (a worker that ended, a task its runtime
//!   dropped) posts a rejection, so a lost worker never holds the event
//!   loop open; one leaked (`mem::forget`, a cycle, a worker blocked for
//!   good) keeps its entry counted, and the event loop open, until it's
//!   ended early or the process ends.
//! - **A settlement can be ended before its work is done.** [`end`] takes
//!   the entry out, uncounts it, aborts the work when it's a task
//!   ([`defer_task`]), and rejects the promise with the value it's given, as
//!   it is: a rejection reads no `then`. The aborted task's future is dropped
//!   as the event loop's runtime next runs its tasks, whatever it was waiting
//!   for, or with that runtime when the run ends first, and work on a thread
//!   runs on. A result posted but not yet delivered is dropped, as is whatever
//!   the work posts after. Ending one that's settled, being settled, or ended
//!   already does nothing.
//! - **No work's result is settled once a signal is ending the process.** The
//!   signal handler a launch installs kills the run's children, and can take a while
//!   past that to end the process, so what a program would hear of a child is
//!   the handler's doing, not the tool's. A posted task that finds the
//!   process ending is dropped unrun ([`Poster`]): its promise stays pending,
//!   and its entry counted if it's held, so the event loop waits for the
//!   process to die rather than end as if the program had. What the program
//!   has running already, a timer's callback among it, runs on until then, and
//!   [`end`], which only that code reaches, still rejects.
//! - **No borrow is held while V8 runs a program's code.** Settling a value
//!   can read its `then`, which a program can define on a prototype, and that
//!   getter can call a native member, a later one included, so the entry is
//!   out of the table and every borrow of the table dropped before the
//!   promise is resolved or rejected. A call makes its resolver, which can
//!   throw, before it inserts the entry, and hands its [`Deferred`] back only
//!   once the entry is counted, so a call ended at any step leaves the table
//!   and the count agreeing.
//! - **The promise is returned as made.** A later member's body returns a
//!   [`Deferred`], which only [`defer`] makes, so its callback returns the
//!   promise the host made, never one wrapped in another, which would read
//!   its `then`. A check or a body that throws before [`defer`] rejects the
//!   promise it returns, as an `async` member's does ([`settle_later`]).
//!
//! Eval never reaches any of it: eval's runtime holds no `Authority`, so a
//! member's check refuses before its body, the loader refuses every builtin
//! in an eval, and eval's runtime holds no [`LaterState`]. A settlement
//! left pending when a run ends goes with the process: `exit` ends every
//! thread, and a run that fails ends as it does with any work pending. An
//! embedder that drops a [`SpentRuntime`](crate::SpentRuntime) drops the
//! table's resolvers with the runtime's state, and the event loop's
//! runtime with the tasks it runs, whose settlers post into a queue nothing
//! drains, as does a worker that posts after: a post touches no V8 value,
//! and what's posted stays in the queue, which the spawner each post holds
//! keeps, until the process ends.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use deno_core::{ExternalOpsTracker, V8CrossThreadTaskSpawner};
use tokio::task::AbortHandle;

use super::abort::Following;
use super::throw_error;
use crate::runtime_state::{RunState, state_of};

/// What a later member whose work is a task throws outside the event
/// loop's runtime, which only a test's runtime is.
pub const NO_EVENT_LOOP: &str = "a later member's task runs inside the event loop's runtime";

/// The rejection of a settlement whose work ended without a result.
pub const DROPPED: &str = "the host's work for this call ended without a result";

/// What makes the JS value a settlement's result is fulfilled with, on the
/// isolate's thread: `None` with an exception pending rejects with it, and
/// `None` with none fulfils with `undefined`.
pub type Finish<T> = for<'s> fn(&mut v8::PinScope<'s, '_>, T) -> Option<v8::Local<'s, v8::Value>>;

/// Posts tasks to run on the isolate's thread in a later turn, from any
/// thread at any moment: the one way work done elsewhere reaches V8. A task
/// whose turn comes once a signal is ending the process
/// ([`gro_sys::signal::is_ending`]) is dropped unrun, so no program acts on
/// what the signal's handler did to its children.
#[derive(Clone)]
pub struct Poster(V8CrossThreadTaskSpawner);

impl Poster {
    /// Posts `task`, to be run if the runtime is still there to run it. It
    /// leaves no exception pending.
    pub fn post(&self, task: impl FnOnce(&mut v8::PinScope<'_, '_>) + Send + 'static) {
        self.0.spawn(move |scope| {
            // set before the handler kills, so what a kill of its posted
            // always finds it
            if !gro_sys::signal::is_ending() {
                task(scope);
            }
        });
    }
}

/// The run's pending settlements, kept in its state from when it starts,
/// touched only on the isolate's thread.
pub struct LaterState {
    /// The number the next entry takes.
    next: Cell<u64>,
    /// Each pending settlement, by its number.
    pending: RefCell<HashMap<LaterId, Pending>>,
    /// What a settlement is posted by.
    poster: Poster,
    /// The count each entry is in.
    tracker: ExternalOpsTracker,
}

/// The number of a settlement, which no other of its run has: what [`end`]
/// ends it by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LaterId(u64);

/// A pending settlement.
struct Pending {
    /// What settles its promise.
    resolver: v8::Global<v8::PromiseResolver>,
    /// What aborts its work, for work that's a task.
    task: Option<AbortHandle>,
    /// What follows the signal that ends its work, dropped with the entry.
    following: Option<Following>,
    /// Whether it keeps the event loop from ending, and so is counted.
    is_held: bool,
}

impl LaterState {
    /// None pending, each to be posted to `spawner` and counted in
    /// `tracker`, the runtime's own.
    pub fn new(spawner: V8CrossThreadTaskSpawner, tracker: ExternalOpsTracker) -> Self {
        Self {
            next: Cell::default(),
            pending: RefCell::default(),
            poster: Poster(spawner),
            tracker,
        }
    }

    /// Inserts `resolver` under a number of its own, which it returns, and
    /// counts it.
    fn insert(&self, resolver: v8::Global<v8::PromiseResolver>) -> LaterId {
        let number = self.next.get();
        self.next.set(number.wrapping_add(1));
        let id = LaterId(number);
        let pending = Pending {
            resolver,
            task: None,
            following: None,
            is_held: true,
        };
        self.pending.borrow_mut().insert(id, pending);
        self.tracker.ref_op();
        id
    }

    /// Takes entry `id` out and uncounts it, `None` when there is none.
    fn take(&self, id: LaterId) -> Option<Pending> {
        let taken = self.pending.borrow_mut().remove(&id);
        if taken.as_ref().is_some_and(|pending| pending.is_held) {
            self.tracker.unref_op();
        }
        taken
    }

    /// Whether settlement `id` keeps the event loop from ending while it's
    /// pending, as each does from when it's made. Nothing when it isn't pending.
    pub fn set_held(&self, id: LaterId, is_held: bool) {
        let mut entries = self.pending.borrow_mut();
        let Some(pending) = entries.get_mut(&id) else {
            return;
        };
        if std::mem::replace(&mut pending.is_held, is_held) == is_held {
            return;
        }
        if is_held {
            self.tracker.ref_op();
        } else {
            self.tracker.unref_op();
        }
    }

    /// What posts to the isolate's thread, for work that asks a program for
    /// something before it's done.
    pub fn poster(&self) -> Poster {
        self.poster.clone()
    }

    /// Whether settlement `id` is pending.
    pub fn holds(&self, id: LaterId) -> bool {
        self.pending.borrow().contains_key(&id)
    }

    /// How many settlements are pending.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.pending.borrow().len()
    }
}

impl std::fmt::Debug for LaterState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaterState")
            .field("pending", &self.pending.borrow().len())
            .finish_non_exhaustive()
    }
}

/// A promise a later member's body made with [`defer`], pending: the one
/// thing such a body returns, so its callback returns the promise as made.
#[derive(Debug)]
pub struct Deferred<'s> {
    /// The promise.
    promise: v8::Local<'s, v8::Promise>,
    /// Its settlement's number.
    id: LaterId,
}

impl<'s> Deferred<'s> {
    /// The promise, for a value a member makes beside the one it returns,
    /// held as made, as a started child's `closed` is.
    pub const fn promise(&self) -> v8::Local<'s, v8::Promise> {
        self.promise
    }

    /// Its settlement's number, for what may [`end`] it early to keep.
    pub const fn id(&self) -> LaterId {
        self.id
    }
}

/// What a later member's work holds to settle its promise: `Send`, and
/// holding no V8 value. Dropped unsettled, it rejects the promise with
/// [`DROPPED`].
pub struct Settler<T: Send + 'static> {
    /// Its settlement, until it's posted.
    delivery: Option<Delivery<T>>,
}

impl<T: Send + 'static> Settler<T> {
    /// One with no promise, for a test of what holds it.
    #[cfg(test)]
    pub const fn of_nothing() -> Self {
        Self { delivery: None }
    }

    /// Settles the promise with `value`, made into JS by the member's
    /// `finish` on the isolate's thread, in a later turn.
    pub fn settle(mut self, value: T) {
        if let Some(mut delivery) = self.delivery.take() {
            delivery.value = Some(value);
            delivery.post();
        }
    }
}

impl<T: Send + 'static> Drop for Settler<T> {
    fn drop(&mut self) {
        if let Some(delivery) = self.delivery.take() {
            delivery.post();
        }
    }
}

impl<T: Send + 'static> std::fmt::Debug for Settler<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settler").finish_non_exhaustive()
    }
}

/// A settlement on its way to the isolate's thread: its entry's number,
/// what it's posted by, how its value is made, and the value, or none
/// for one whose work ended without a result.
struct Delivery<T: Send + 'static> {
    id: LaterId,
    poster: Poster,
    finish: Finish<T>,
    value: Option<T>,
}

impl<T: Send + 'static> Delivery<T> {
    /// Posts it, to be delivered on the isolate's thread in a later turn,
    /// if the runtime is still there to run it. Touches no V8 value.
    fn post(self) {
        let poster = self.poster.clone();
        poster.post(move |scope| deliver(scope, self));
    }
}

/// On the isolate's thread: takes `delivery`'s entry out, uncounts it, and
/// settles its promise with what `finish` makes of the value, or rejects it
/// with [`DROPPED`] for none. Nothing when the entry is gone.
fn deliver<T: Send + 'static>(scope: &mut v8::PinScope<'_, '_>, delivery: Delivery<T>) {
    // out and uncounted now, whatever settling it does
    let pending = state_of(scope)
        .as_deref()
        .and_then(|state| state.run.as_ref())
        .and_then(|run| run.later.take(delivery.id));
    let Some(Pending { resolver, .. }) = pending else {
        return;
    };
    let Delivery { finish, value, .. } = delivery;
    let resolver = v8::Local::new(scope, resolver);
    v8::tc_scope!(let tc, scope);
    let made = if let Some(value) = value {
        finish(tc, value)
    } else {
        throw_error(tc, DROPPED);
        None
    };
    if tc.has_terminated() {
        return;
    }
    let thrown = if tc.has_caught() {
        tc.exception()
    } else {
        None
    };
    tc.reset();
    match (made, thrown) {
        (_, Some(thrown)) => {
            resolver.reject(tc, thrown);
        }
        (Some(value), None) => {
            resolver.resolve(tc, value);
        }
        (None, None) => {
            let undefined = v8::undefined(tc).into();
            resolver.resolve(tc, undefined);
        }
    }
    tc.reset();
}

/// Makes a pending promise for a later member's call, counted so the event
/// loop waits for it, and hands `start` the [`Settler`] that settles it,
/// for the work to take wherever it runs: the body's last step. `None` with
/// an exception pending when the promise couldn't be made, and then nothing
/// was counted or started.
pub fn defer<'s, T: Send + 'static>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    finish: Finish<T>,
    start: impl FnOnce(Settler<T>),
) -> Option<Deferred<'s>> {
    let later = &state.later;
    let resolver = v8::PromiseResolver::new(scope)?;
    let promise = resolver.get_promise(scope);
    let id = later.insert(v8::Global::new(scope, resolver));
    start(Settler {
        delivery: Some(Delivery {
            id,
            poster: later.poster(),
            finish,
            value: None,
        }),
    });
    Some(Deferred { promise, id })
}

/// [`defer`] for a call that a signal ending the process leaves with nothing
/// to do ([`gro_sys::signal::is_ending`]): its promise stays pending, counted,
/// since the rejection its dropped [`Settler`] posts is never run.
pub fn defer_ending<'s>(state: &RunState, scope: &v8::PinScope<'s, '_>) -> Option<Deferred<'s>> {
    defer(state, scope, |_, ()| None, drop)
}

/// [`defer`] with the work a task on the event loop's own runtime, which
/// needs no thread: a timer, or a descriptor its reactor watches. [`end`]
/// aborts it. `None` with an `Error` thrown outside one.
pub fn defer_task<'s, T, F>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    finish: Finish<T>,
    work: impl FnOnce(Settler<T>) -> F,
) -> Option<Deferred<'s>>
where
    T: Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        throw_error(scope, NO_EVENT_LOOP);
        return None;
    };
    let mut task = None;
    let deferred = defer(state, scope, finish, |settler| {
        task = Some(handle.spawn(work(settler)).abort_handle());
    })?;
    // the entry is there still: only a turn of the event loop delivers
    if let Some(pending) = state.later.pending.borrow_mut().get_mut(&deferred.id) {
        pending.task = task;
    }
    Some(deferred)
}

/// Keeps `following` while settlement `id` is pending, so a signal its call was
/// given ends its work until then and holds nothing of it after.
pub fn keep_following(state: &RunState, id: LaterId, following: Option<Following>) {
    if let Some(pending) = state.later.pending.borrow_mut().get_mut(&id) {
        pending.following = following;
    }
}

/// Ends settlement `id` before its work does: rejects its promise with
/// `reason`, any value, given as it is, and aborts its work when it's a
/// task, which drops what the task holds without waiting for it to wake.
/// Nothing when it isn't pending.
pub fn end(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    id: LaterId,
    reason: v8::Local<'_, v8::Value>,
) {
    let Some(Pending { resolver, task, .. }) = state.later.take(id) else {
        return;
    };
    if let Some(task) = task {
        task.abort();
    }
    v8::Local::new(scope, resolver).reject(scope, reason);
}

/// The promise a later member returns: the one its body made with
/// [`defer`], pending, or, when its check or its body threw before that,
/// one rejected with what it threw, as [`settle`](super::native::settle)
/// rejects. A call V8 terminated keeps its termination and returns no
/// promise.
pub fn settle_later<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    run: impl FnOnce(&mut v8::PinScope<'s, '_>) -> Option<Deferred<'s>>,
) -> Option<v8::Local<'s, v8::Promise>> {
    v8::tc_scope!(let tc, scope);
    let deferred = run(tc);
    if tc.has_terminated() {
        tc.rethrow();
        return None;
    }
    if let Some(Deferred { promise, .. }) = deferred {
        tc.reset();
        return Some(promise);
    }
    let thrown = if tc.has_caught() {
        tc.exception()
    } else {
        None
    };
    tc.reset();
    let resolver = v8::PromiseResolver::new(tc)?;
    if let Some(thrown) = thrown {
        resolver.reject(tc, thrown)?;
    } else {
        let undefined = v8::undefined(tc).into();
        resolver.resolve(tc, undefined)?;
    }
    Some(resolver.get_promise(tc))
}

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;
