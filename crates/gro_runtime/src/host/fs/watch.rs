//! The watch host module: changes beneath an fs handle, by inotify.
//!
//! A watcher is a queue of the kernel's of its own
//! ([`gro_sys::inotify::Inotify`]), with a watch on each directory it covers
//! ([`Tree`]), and a task on the event loop's runtime that reads it and fills the
//! buffer ([`Queue`]) a program's `next()`s take from.
//! The task's settlement (`later.rs`) holds the run open until the watch ends, and
//! a watcher the program dropped without closing is watched until the run ends.
//!
//! The handle is the grant: the module has none of its own, since all it reaches
//! is what the handle it's passed reads. That handle is told by its brand, and
//! each directory is opened beneath the handle's, every symlink refused, its watch
//! added through that descriptor, so no path is resolved a second time, and an
//! event is named by the watch it came from, so nothing is resolved after. Only
//! the watched directory and those holding it, up to the handle's root, stay open.
//!
//! The kernel tells of a directory's own removal only once nothing holds it open,
//! as the watcher and the run's roots do, so what ends the watch is a watch on the
//! directory holding it, and on each above that up to its root's. Nothing else of
//! what those report is kept or told.
//!
//! The scan that puts the watches in place runs inline, as an op of `fs` does, and
//! so does the one of a directory made since, or of them all after the kernel's
//! queue overflowed.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gro_sys::inotify::{Change, Inotify};

use super::{Access, Failure, FsErrorKind, Op, finish, own_value, sys};
use crate::bootstrap::functions::SIGNAL_FUNCTIONS;
use crate::host::error_class::DeclaredFamily;
use crate::host::fetched;
use crate::host::handle::{self, FS_READ_DIR, NativeTable, WATCH_ITERATOR, WATCHER};
use crate::host::later::{self, Deferred, LaterId};
use crate::host::{name, native, own_data, string, throw_type_error};
use crate::runtime_state::{RunState, state_of};
use queue::{Answer, Queue, Unwatched, WatchEvent};
use tree::{Ended, Tree};

mod queue;
mod tree;

/// How many events not yet read are buffered by default.
const MAX_PENDING: usize = 4096;

/// The largest safe integer, the most `max_pending` may be.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The stack of the thread that closes a watch's queue, which does nothing else.
const CLOSING_STACK_BYTES: usize = 128 * 1024;

/// What `watch.dir` throws for a `dir` that's no handle.
const NOT_A_DIR: &str = "`watch.dir`'s `dir` must be an fs directory handle";

/// What a method throws called on anything but its watcher or iterator.
const NOT_A_WATCHER: &str = "a watcher's methods are called on it, not another object";

/// What a second iteration throws, the Node module's message.
const READ_ONCE: &str = "a watcher is read once";

/// The number of a watch, which no other of its run has.
type WatchNumber = u32;

/// The run's watchers, touched only on the isolate's thread.
#[derive(Default)]
pub struct WatchState {
    /// The number the next watch takes.
    next: Cell<WatchNumber>,
    /// Each watch that hasn't ended.
    running: RefCell<HashMap<WatchNumber, Running>>,
    /// What each watcher the program holds is.
    watchers: OnceCell<Rc<NativeTable<Held>>>,
    /// The fetch classes' script's functions for a signal, once one was given.
    signals: OnceCell<Signals>,
}

/// A watch that hasn't ended.
struct Running {
    queue: Arc<Queue>,
    /// Its task's settlement.
    task: LaterId,
    /// What follows its signal, which the signal itself holds weakly.
    _signal: Option<v8::Global<v8::Value>>,
}

/// A watcher the program holds.
struct Held {
    watch: WatchNumber,
    queue: Arc<Queue>,
    /// Whether its one iterator was taken.
    iterated: bool,
}

/// The fetch classes' script's functions for a signal.
struct Signals {
    /// A follower of a signal, `undefined` for anything else.
    follow: v8::Global<v8::Function>,
    /// A follower's reason when it aborted, else its watch ended when it does.
    heed: v8::Global<v8::Function>,
}

impl WatchState {
    fn watchers(&self) -> &Rc<NativeTable<Held>> {
        self.watchers.get_or_init(Rc::default)
    }

    /// Drops what each watcher is ([`NativeTable::clear`]), and what follows each
    /// signal. A watch's task goes with the event loop's runtime.
    pub fn clear(&self) {
        if let Some(watchers) = self.watchers.get() {
            watchers.clear();
        }
        self.running.borrow_mut().clear();
    }
}

/// What tells the calls waiting for a watch's task to be gone that it is.
struct TaskEnd(Arc<Queue>);

impl Drop for TaskEnd {
    fn drop(&mut self) {
        self.0.stopped();
    }
}

/// What a watch's task holds of the kernel's, and who it tells once that's closed,
/// however the task goes, aborted or done.
struct Watching {
    inotify: Option<Inotify>,
    end: Option<TaskEnd>,
}

impl Drop for Watching {
    /// Closes it on a thread of its own, since the kernel holds the closing thread
    /// for some milliseconds, and this one is the event loop's. What waits for it is
    /// told after, so a closed watcher counts against no limit.
    fn drop(&mut self) {
        // in this order
        let held = (self.inotify.take(), self.end.take());
        // with no thread to be had, it's dropped here
        let _ = std::thread::Builder::new()
            .name("watch_close".to_owned())
            .stack_size(CLOSING_STACK_BYTES)
            .spawn(move || drop(held));
    }
}

/// What `watch.dir` was asked for.
struct Options<'s> {
    recursive: bool,
    max_pending: usize,
    signal: Option<v8::Local<'s, v8::Value>>,
}

/// `watch.dir(dir, options?)`: a watcher of the directory the handle `dir` is
/// on, its watches in place.
pub fn dir<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    dir: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = start(state, scope, dir, options);
    finish(state, scope, Some(errors), result)
}

/// [`dir`]'s watcher, or why there's none.
fn start<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    dir: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
) -> Result<v8::Local<'s, v8::Value>, Failure> {
    let op = Op::new(state, scope, &FS_READ_DIR, dir).map_err(|failure| match failure {
        Failure::Type(_) => Failure::Type(NOT_A_DIR.to_owned()),
        failure => failure,
    })?;
    let Options {
        recursive,
        max_pending,
        signal,
    } = read_options(scope, options)?;
    let watch = state.watch.next.get();
    state.watch.next.set(watch.wrapping_add(1));
    let signal = signal
        .map(|signal| heed_signal(state, scope, watch, signal))
        .transpose()?;
    let end = op.resolve(String::new(), Access::Read)?;
    op.check(Access::Read, &[&end], false)?;
    let (root, beneath, _) = op.call(&end)?;
    let path = op.handle_path.clone();
    let mut tree = Tree::open(&root, &beneath, &path, recursive)
        .map_err(|error| op.failure(&end, sys::OpError::Handle(error)))?;
    drop(op);
    let mut events = Vec::new();
    let inotify = tree.begin(&mut events).map_err(|ended| match ended {
        Ended::Gone => gone(path.clone()),
        Ended::Failed(error) => Failure::io(&path, &error),
    })?;
    let queue = Arc::new(Queue::new(max_pending, path));
    for event in events {
        queue.push(event);
    }
    let prototype = native::prototype(state, scope, &WATCHER).ok_or(Failure::Thrown)?;
    let held = Held {
        watch,
        queue: Arc::clone(&queue),
        iterated: false,
    };
    let watcher = state
        .watch
        .watchers()
        .make(scope, &WATCHER, prototype, held, &[])
        .ok_or(Failure::Thrown)?;
    let told = Arc::clone(&queue);
    let mut watching = Watching {
        inotify: Some(inotify),
        end: Some(TaskEnd(Arc::clone(&queue))),
    };
    let task = later::defer_task(state, scope, finish_watch, |settler| async move {
        let ended = tree.run(&mut watching.inotify, &told).await;
        told.end(Some(ended));
        settler.settle(watch);
    })
    .ok_or(Failure::Thrown)?;
    // ending the watch rejects it, and no program holds it
    task.promise().mark_as_handled();
    let running = Running {
        queue,
        task: task.id(),
        _signal: signal,
    };
    state.watch.running.borrow_mut().insert(watch, running);
    Ok(watcher.into())
}

/// Reads `options`, each by its own property, as the Node module does, but for an
/// accessor, which is refused: an op runs no code of a caller's.
fn read_options<'s>(
    scope: &v8::PinScope<'s, '_>,
    options: v8::Local<'s, v8::Value>,
) -> Result<Options<'s>, Failure> {
    let refused = |message: &str| Failure::Type(message.to_owned());
    let object = v8::Local::<v8::Object>::try_from(options).ok();
    if object.is_none_or(|object| object.is_function()) && !options.is_undefined() {
        return Err(refused("`watch.dir` options are an object"));
    }
    let read = |key: &str| -> Result<Option<v8::Local<'s, v8::Value>>, Failure> {
        let Some(object) = object else {
            return Ok(None);
        };
        let plain = || {
            Failure::Type(format!(
                "watch options are plain data, read without running code: {key}"
            ))
        };
        let value = own_value(scope, object, key, plain)?;
        Ok(value.filter(|value| !value.is_undefined()))
    };
    let recursive = match read("recursive")?.filter(|value| !value.is_null()) {
        None => false,
        Some(value) if value.is_boolean() => value.is_true(),
        Some(_) => return Err(refused("`recursive` is a boolean")),
    };
    let signal = read("signal")?;
    let max_pending = match read("max_pending")?.filter(|value| !value.is_null()) {
        None => MAX_PENDING,
        Some(value) => v8::Local::<v8::Number>::try_from(value)
            .ok()
            .filter(|number| {
                let number = number.value();
                number.fract() == 0.0 && (1.0..=MAX_SAFE_INTEGER).contains(&number)
            })
            .and_then(|number| number.integer_value(scope))
            .and_then(|number| usize::try_from(number).ok())
            .ok_or_else(|| refused("`max_pending` is a positive safe integer"))?,
    };
    Ok(Options {
        recursive,
        max_pending,
        signal,
    })
}

/// What follows `signal`, which ends `watch` when it aborts: a follower, so no
/// listener of the program's own stops it. Its reason is thrown when it has.
fn heed_signal<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    watch: WatchNumber,
    signal: v8::Local<'s, v8::Value>,
) -> Result<v8::Global<v8::Value>, Failure> {
    let signals = signals(state, scope).ok_or(Failure::Thrown)?;
    let call = |function: &v8::Global<v8::Function>, arguments: &[_]| {
        let undefined = v8::undefined(scope).into();
        v8::Local::new(scope, function)
            .call(scope, undefined, arguments)
            .ok_or(Failure::Thrown)
    };
    let follower = call(&signals.follow, &[signal])?;
    if follower.is_undefined() {
        return Err(Failure::Type("`signal` is an `AbortSignal`".to_owned()));
    }
    let number = v8::Integer::new_from_unsigned(scope, watch).into();
    let reason = call(&signals.heed, &[follower, number])?;
    if !reason.is_undefined() {
        scope.throw_exception(reason);
        return Err(Failure::Thrown);
    }
    Ok(v8::Global::new(scope, follower))
}

/// The script's functions for a signal, the script loaded at the run's first.
fn signals<'a>(state: &'a RunState, scope: &v8::PinScope<'_, '_>) -> Option<&'a Signals> {
    let held = &state.watch.signals;
    if held.get().is_none() {
        let opened = fetched::open(state, scope, "open_signal", SIGNAL_FUNCTIONS)?;
        let opened = v8::Local::<v8::Object>::try_from(opened).ok()?;
        let function = |key: &str| {
            let function = own_data(scope, opened, name(scope, key)?).ok()??;
            let function = v8::Local::<v8::Function>::try_from(function).ok()?;
            Some(v8::Global::new(scope, function))
        };
        let _ = held.set(Signals {
            follow: function("0")?,
            heed: function("1")?,
        });
    }
    held.get()
}

/// `end_signaled(watch)`: the signal of `watch` aborted.
pub fn end_signaled<'s>(
    scope: &v8::PinScope<'s, '_>,
    [watch]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let watch = v8::Local::<v8::Uint32>::try_from(watch).ok()?.value();
    end(state_of(scope)?.run.as_ref()?, scope, watch);
    None
}

/// Ends `watch`, unless it ended on its own: what it held unread is dropped, and
/// its task is, as the event loop's runtime next runs.
fn end(state: &RunState, scope: &v8::PinScope<'_, '_>, watch: WatchNumber) {
    let running = state.watch.running.borrow_mut().remove(&watch);
    if let Some(Running { queue, task, .. }) = running {
        queue.end(None);
        later::end(state, scope, task, v8::undefined(scope).into());
    }
}

/// The task of `watch` ended on its own.
fn finish_watch<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    watch: WatchNumber,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let ended = state
        .run
        .as_ref()?
        .watch
        .running
        .borrow_mut()
        .remove(&watch);
    drop(ended);
    None
}

/// Runs `step` on what the watcher `receiver` is, or throws a `TypeError` for
/// anything else.
fn with_held<R>(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    receiver: v8::Local<'_, v8::Value>,
    step: impl FnOnce(&mut Held) -> R,
) -> Option<R> {
    let found = handle::read_number(scope, &WATCHER, receiver)
        .and_then(|id| state.watch.watchers().with(id, step));
    if found.is_none() {
        throw_type_error(scope, NOT_A_WATCHER);
    }
    found
}

/// The watcher the iterator `receiver` is of, or `undefined`, which is none, for
/// anything else.
fn watcher_of<'s>(
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> v8::Local<'s, v8::Value> {
    handle::read(scope, &WATCH_ITERATOR, receiver)
        .map_or_else(|| v8::undefined(scope).into(), |(_, watcher)| watcher)
}

/// A watcher's `[Symbol.asyncIterator]()` called on `receiver`: its one iterator,
/// or a `TypeError` for a second call.
pub fn iterate<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
    let iterated = with_held(state, scope, receiver, |held| {
        std::mem::replace(&mut held.iterated, true)
    })?;
    if iterated {
        throw_type_error(scope, READ_ONCE);
        return None;
    }
    let prototype = native::prototype(state, scope, &WATCH_ITERATOR)?;
    handle::make(scope, &WATCH_ITERATOR, prototype, receiver, &[]).map(Into::into)
}

/// The iterator's `next()` called on `receiver`: the next event, waited for, done
/// once the watch ended, or the failure it ended with thrown as `errors`, once.
pub fn next<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<Deferred<'s>> {
    let watcher = watcher_of(scope, receiver);
    let queue = with_held(state, scope, watcher, |held| Arc::clone(&held.queue))?;
    later::defer(state, scope, to_result, |settler| {
        queue.next(settler, errors);
    })
}

/// A watcher's `close()` and `[Symbol.asyncDispose]()` called on `receiver`:
/// `undefined` once the watch's task and the kernel's queue are gone.
pub fn close<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<Deferred<'s>> {
    stop(state, scope, receiver, |_, _| None)
}

/// The iterator's `return()` called on `receiver`: [`close`], settled as done.
pub fn iterator_return<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<Deferred<'s>> {
    stop(state, scope, watcher_of(scope, receiver), to_result)
}

/// Ends the watch of `watcher`, and settles with what `finish` makes of
/// [`Answer::Done`] once nothing of it is left.
fn stop<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    watcher: v8::Local<'s, v8::Value>,
    finish: later::Finish<Answer>,
) -> Option<Deferred<'s>> {
    let (watch, queue) = with_held(state, scope, watcher, |held| {
        (held.watch, Arc::clone(&held.queue))
    })?;
    // one that ended on its own can hold events and a failure still
    queue.end(None);
    end(state, scope, watch);
    later::defer(state, scope, finish, |settler| queue.when_stopped(settler))
}

/// The failure of a watch whose directory, at `path`, is gone, the Node module's.
fn gone(path: String) -> Failure {
    Failure::Fs {
        kind: FsErrorKind::NotFound,
        cause: Some(format!("the watched {path} is gone")),
        path,
    }
}

/// A `next()`'s value: its iterator result, or its failure thrown.
fn to_result<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    answer: Answer,
) -> Option<v8::Local<'s, v8::Value>> {
    let (change, path, is_directory, error) = match answer {
        Answer::Done => return result(scope, None),
        Answer::Failed(path, ended, errors) => {
            let failure = match ended {
                Ended::Gone => gone(path),
                Ended::Failed(error) => Failure::of(FsErrorKind::IoError, &path, &error),
            };
            let state = state_of(scope)?;
            return finish(state.run.as_ref()?, scope, Some(errors), Err(failure));
        }
        Answer::Event(WatchEvent::Rescan { path, unwatched }, errors) => {
            let error = match unwatched {
                Some(unwatched) => Some(unwatched_error(scope, errors, &unwatched)?),
                None => None,
            };
            (None, path, None, error)
        }
        Answer::Event(
            WatchEvent::Change {
                change,
                path,
                is_directory,
            },
            _,
        ) => (Some(change), path, Some(is_directory), None),
    };
    let kind = match change {
        None => "rescan",
        Some(Change::Added) => "add",
        Some(Change::Updated) => "update",
        Some(Change::Removed) => "delete",
    };
    let mut keys = vec![name(scope, "kind")?, name(scope, "path")?];
    let mut values = vec![string(scope, kind)?.into(), string(scope, &path)?.into()];
    if let Some(is_directory) = is_directory {
        keys.push(name(scope, "is_directory")?);
        values.push(v8::Boolean::new(scope, is_directory).into());
    }
    if let Some(error) = error {
        keys.push(name(scope, "error")?);
        values.push(error);
    }
    let event = frozen(scope, &keys, &values)?;
    result(scope, Some(event))
}

/// The `FsError` of a `rescan` that says why its directory isn't watched, as an
/// op of the handle's that failed there would throw.
fn unwatched_error<'s>(
    scope: &v8::PinScope<'s, '_>,
    errors: DeclaredFamily,
    unwatched: &Unwatched,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let path = string(scope, &unwatched.path)?;
    let cause = v8::Exception::error(scope, string(scope, &unwatched.cause)?);
    let classes = &state.run.as_ref()?.classes;
    classes.error(scope, errors, unwatched.kind.as_str(), path, Some(cause))
}

/// The iterator result of `event`, done for none.
fn result<'s>(
    scope: &v8::PinScope<'s, '_>,
    event: Option<v8::Local<'s, v8::Value>>,
) -> Option<v8::Local<'s, v8::Value>> {
    let keys = [name(scope, "done")?, name(scope, "value")?];
    let done = v8::Boolean::new(scope, event.is_none()).into();
    let value = event.unwrap_or_else(|| v8::undefined(scope).into());
    frozen(scope, &keys, &[done, value])
}

/// A frozen null-prototype record, so a promise settled with it finds no `then`
/// of the realm's.
fn frozen<'s>(
    scope: &v8::PinScope<'s, '_>,
    keys: &[v8::Local<'s, v8::Name>],
    values: &[v8::Local<'s, v8::Value>],
) -> Option<v8::Local<'s, v8::Value>> {
    let null = v8::null(scope).into();
    let record = v8::Object::with_prototype_and_properties(scope, null, keys, values);
    record.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
    Some(record.into())
}
