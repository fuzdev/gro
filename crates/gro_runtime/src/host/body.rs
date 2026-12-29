//! A body that arrives in pieces: a handle (`handle.rs`) whose state is its
//! source, in a table of the run's state ([`BodiesState`]), read a piece at
//! a time ([`read`]) or whole ([`read_whole`]), each read one `later`
//! settlement (`later.rs`).
//!
//! A source is pulled only by a read, so nothing is taken ahead of what's
//! asked for, and a peer that sends faster than its body is read is held
//! back by its connection. A read takes the source from the table into its
//! task on the event loop's own runtime, and its settlement puts it back:
//! one read at a time holds it, and only a pending read is counted, so an
//! unread body holds no run open, nor does a read nothing waits on any more
//! ([`hold`]), which goes on and gives what it gets to whatever reads next.
//!
//! What a read finds, by where the body is:
//!
//! - **More to come**: the next chunk, or, read whole, the rest as one.
//! - **A read pending**: a `TypeError`. The pending one goes on.
//! - **Its end**: the end again, `{ done: true, value: undefined }`, read
//!   whole too.
//! - **Lost**: a `TypeError`. A body is lost once its source fails or
//!   panics, a chunk can't be made into its value, it's longer than a whole
//!   read takes, or it's cancelled, so no read gives what's after a gap, or
//!   an end that never came.
//!
//! The source is dropped at the end, when the body is lost, and when its
//! handle is collected. A read pending as the handle is collected settles as
//! it would have, since the promise may be all the program kept, and then
//! the source is dropped. [`cancel`] ends a pending read early
//! ([`later::end`]), and its source goes with its task, or with its result
//! when that was posted already.
//!
//! A read settles with a null-prototype record ([`chunk_result`]), never
//! with the bytes bare, whose `then` a program could define on a prototype.
//!
//! V8 is told what a body's source keeps while it waits to be read (a
//! connection's buffer, a coding's window), again after each read, until the
//! source is dropped or the handle is collected, since that's what collecting
//! the handle frees. What a pending read has taken isn't counted: no collection
//! frees it, so counting it would only bring collections on. A whole read's
//! limit bounds what it gives, and it can take a few times that: its buffer
//! grows by doubling, and is copied into V8's. Once delivered, the bytes are in
//! a buffer of V8's own, which V8 counts.

use std::cell::OnceCell;
use std::pin::Pin;
use std::rc::Rc;

use super::copied::Unallocated;
use super::handle::{self, HandleKind, NativeTable};
use super::later::{self, Deferred, LaterId};
use super::{
    chunk_result, system_error, throw_range_error, throw_type_error, throw_type_error_for,
    throw_unallocated,
};
use crate::runtime_state::{RunState, state_of};

/// What anything but a body is refused with.
const NOT_A_BODY: &str = "only a body the host made is read or cancelled";

/// What a read is refused with while another is pending.
const PENDING: &str = "another read of this body is pending";

/// What a read of a lost body is refused with.
const LOST: &str = "this body failed or was cancelled, so the rest of it can't be read";

/// A body, which no program is handed, only the host's own scripts.
const BODY: HandleKind = HandleKind {
    brand: "gro_runtime/host/body.rs#Body",
    parent: None,
    fields: &[],
};

/// The private symbol a body's handle holds what it's blamed on under
/// ([`BodiesState::blame`]).
const BLAMED: &str = "gro_runtime/host/body.rs#blamed";

/// What a source's pull gives: its next chunk, never an empty one, `None` at
/// its end, or why it failed.
pub type Pulled = Result<Option<Vec<u8>>, SourceFault>;

/// The `TypeError` a read rejects with where its source failed.
#[derive(Debug)]
pub struct SourceFault {
    /// Its message.
    pub message: String,
    /// Its `cause`.
    pub cause: FaultCause,
}

/// What a [`SourceFault`] came from.
#[derive(Debug)]
pub enum FaultCause {
    /// Nothing the message doesn't say.
    None,
    /// The system's error: its message, and its name.
    System(String, &'static str),
    /// What the body was blamed on ([`BodiesState::blame`]), if anything.
    Blamed,
}

/// Where a body's chunks come from. Object-safe.
pub trait BodySource: Send {
    /// The next chunk, waited for on the event loop's own runtime. Not
    /// called again after an end or a failure, and its future is dropped
    /// unfinished only with the source.
    fn pull(&mut self) -> Pin<Box<dyn Future<Output = Pulled> + Send + '_>>;

    /// About how many bytes it keeps while it waits to be read, which can
    /// change with each pull.
    fn held(&self) -> usize;
}

/// The run's bodies, kept in its state from when it starts, empty: the table
/// joins when a run makes its first.
#[derive(Default)]
pub struct BodiesState {
    table: OnceCell<Rc<NativeTable<Body>>>,
}

/// A body, in the run's table until its handle is collected.
struct Body {
    state: State,
    /// The bytes its source keeps, as counted to V8: none once it's dropped.
    held: usize,
}

/// What a body is doing.
enum State {
    /// Waiting to be read.
    Idle(Rest),
    /// Being read, by the settlement named. One that's pending no more left
    /// without putting the source back, so the body is lost.
    Reading(LaterId),
}

/// What's left of a body.
enum Rest {
    /// What its source gives.
    More(Box<dyn BodySource>),
    /// Nothing: it was read to its end.
    End,
    /// What can't be read.
    Lost,
}

/// What a read ends with, on its way to the isolate's thread.
struct Arrived {
    /// Its body's number in the table.
    body: u64,
    got: Got,
}

/// What a read gives: its chunk, `None` for the end, and what it left of the
/// body, or why it gives none, which leaves the body lost.
type Got = Result<(Option<Vec<u8>>, Rest), Fault>;

/// Why a read gives nothing.
enum Fault {
    /// The source failed.
    Source(SourceFault),
    /// The body is longer than the whole read's limit, in bytes.
    TooLong(usize),
    /// A whole read's memory can't be had.
    Unallocated,
}

impl Fault {
    /// Throws it through `scope`, `blamed` what its body was blamed on.
    fn throw(&self, scope: &v8::PinScope<'_, '_>, blamed: Option<v8::Local<'_, v8::Value>>) {
        match self {
            Self::Source(SourceFault { message, cause }) => {
                let cause = match cause {
                    FaultCause::None => None,
                    FaultCause::System(message, code) => system_error(scope, message, Some(code)),
                    FaultCause::Blamed => blamed.map(|error| v8::Local::new(scope, error)),
                };
                throw_type_error_for(scope, message, cause);
            }
            Self::TooLong(limit) => {
                throw_range_error(scope, &format!("the body is longer than {limit} bytes"));
            }
            Self::Unallocated => throw_unallocated(scope, Unallocated::Bytes),
        }
    }
}

impl BodiesState {
    /// The table, once the run has made a body.
    #[cfg(test)]
    fn table(&self) -> Option<Rc<NativeTable<Body>>> {
        self.table.get().cloned()
    }

    /// Drops every body with its source ([`NativeTable::clear`]).
    pub fn clear(&self) {
        if let Some(table) = self.table.get() {
            table.clear();
        }
    }

    /// Has body `id`, whose source is to fail for `error`, fail with it as its
    /// `cause`, where its fault says so ([`FaultCause::Blamed`]). Nothing for one
    /// with no source left.
    ///
    /// The body's handle holds it until then, and nothing else does: an error's
    /// stack can hold the functions it was made in, and so the response, which
    /// is collected with it.
    pub fn blame(
        &self,
        scope: &v8::PinScope<'_, '_>,
        id: u64,
        error: &v8::Global<v8::Value>,
    ) -> Option<()> {
        let table = self.table.get()?;
        let has_source = table.with(id, |body| {
            !matches!(body.state, State::Idle(Rest::End | Rest::Lost))
        })?;
        if has_source {
            let error = v8::Local::new(scope, error);
            let blamed = v8::Private::for_api(scope, Some(v8::String::new(scope, BLAMED)?));
            table.handle(scope, id)?.set_private(scope, blamed, error)?;
        }
        Some(())
    }

    /// What body `id` was blamed on.
    fn take_blamed<'s>(
        &self,
        scope: &v8::PinScope<'s, '_>,
        id: u64,
    ) -> Option<v8::Local<'s, v8::Value>> {
        let handle = self.table.get()?.handle(scope, id)?;
        let blamed = v8::Private::for_api(scope, Some(v8::String::new(scope, BLAMED)?));
        if !handle.has_private(scope, blamed)? {
            return None;
        }
        let error = handle.get_private(scope, blamed);
        handle.delete_private(scope, blamed);
        error
    }

    /// Leaves body `id` idle with `rest`, returning what it was doing, and
    /// counts what its source keeps now, nothing unless `rest` has it. `None`,
    /// `rest` dropped, when the body was collected.
    fn leave(&self, scope: &mut v8::PinScope<'_, '_>, id: u64, rest: Rest) -> Option<State> {
        let table = self.table.get()?;
        if !matches!(rest, Rest::More(_)) {
            self.take_blamed(scope, id);
        }
        let held = match &rest {
            Rest::More(source) => source.held(),
            Rest::End | Rest::Lost => 0,
        };
        let (was, counted) = table.with(id, |body| {
            (
                std::mem::replace(&mut body.state, State::Idle(rest)),
                std::mem::replace(&mut body.held, held),
            )
        })?;
        if held > counted {
            table.grow(scope, id, held - counted);
        } else if held < counted {
            table.shrink(scope, id, counted - held);
        }
        Some(was)
    }
}

/// A new body read from `source`. `None` with an exception pending when V8
/// failed to make it.
pub fn make<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    source: Box<dyn BodySource>,
) -> Option<v8::Local<'s, v8::Object>> {
    let table = state.bodies.table.get_or_init(Rc::default);
    let held = source.held();
    let body = Body {
        state: State::Idle(Rest::More(source)),
        held,
    };
    let null = v8::null(scope);
    let made = table.make(scope, &BODY, null, body, &[])?;
    let id = handle::read_number(scope, &BODY, made.into())?;
    table.grow(scope, id, held);
    Some(made)
}

/// The number `body`, one [`make`] made, has in the run's table.
pub fn number_of(scope: &v8::PinScope<'_, '_>, body: v8::Local<'_, v8::Object>) -> Option<u64> {
    handle::read_number(scope, &BODY, body.into())
}

/// Reads the next chunk of `body`: `{ done: false, value }`, a `Uint8Array`
/// of its own buffer, or `{ done: true, value: undefined }` at its end.
pub fn read<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    body: v8::Local<'s, v8::Value>,
) -> Option<Deferred<'s>> {
    begin(state, scope, body, |mut source| async move {
        let chunk = source.pull().await.map_err(Fault::Source)?;
        let rest = if chunk.is_some() {
            Rest::More(source)
        } else {
            Rest::End
        };
        Ok((chunk, rest))
    })
}

/// Reads all that's left of `body` as one chunk, `{ done: false, value }`,
/// empty when nothing was: a `RangeError`, the body lost, once it's longer
/// than `limit` bytes, of which no more than one chunk past it is taken.
pub fn read_whole<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    body: v8::Local<'s, v8::Value>,
    limit: usize,
) -> Option<Deferred<'s>> {
    begin(state, scope, body, move |mut source| async move {
        let mut whole = Vec::new();
        while let Some(chunk) = source.pull().await.map_err(Fault::Source)? {
            if chunk.len() > limit - whole.len() {
                return Err(Fault::TooLong(limit));
            }
            whole
                .try_reserve(chunk.len())
                .map_err(|_| Fault::Unallocated)?;
            whole.extend_from_slice(&chunk);
            // a source that's always ready leaves the event loop its turns
            tokio::task::coop::consume_budget().await;
        }
        Ok((Some(whole), Rest::End))
    })
}

/// Cancels `body`: a pending read is rejected with `reason`, as it is, and
/// the source is dropped. Nothing once it's at its end or lost. A
/// `TypeError` is thrown for what's no body.
pub fn cancel(
    state: &RunState,
    scope: &mut v8::PinScope<'_, '_>,
    body: v8::Local<'_, v8::Value>,
    reason: v8::Local<'_, v8::Value>,
) {
    let (Some(id), Some(table)) = (
        handle::read_number(scope, &BODY, body),
        state.bodies.table.get(),
    ) else {
        throw_type_error(scope, NOT_A_BODY);
        return;
    };
    if table.with(id, |body| matches!(body.state, State::Idle(Rest::End))) == Some(true) {
        return;
    }
    if let Some(State::Reading(read)) = state.bodies.leave(scope, id, Rest::Lost) {
        later::end(state, scope, read, reason);
    }
}

/// Whether a pending read of `body` holds the run open, as each does from its
/// start. Nothing when none is pending. A `TypeError` is thrown for what's no
/// body.
pub fn hold(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    body: v8::Local<'_, v8::Value>,
    is_held: bool,
) {
    let (Some(id), Some(table)) = (
        handle::read_number(scope, &BODY, body),
        state.bodies.table.get(),
    ) else {
        throw_type_error(scope, NOT_A_BODY);
        return;
    };
    let read = table.with(id, |body| match body.state {
        State::Reading(read) => Some(read),
        State::Idle(_) => None,
    });
    if let Some(read) = read.flatten() {
        state.later.set_held(read, is_held);
    }
}

/// Whether `value` is a body's handle.
#[cfg(test)]
pub fn is_body(scope: &v8::PinScope<'_, '_>, value: v8::Local<'_, v8::Value>) -> bool {
    handle::read_number(scope, &BODY, value).is_some()
}

/// Begins a read of `body`: `work` on its source, a task whose end is
/// settled with, or what the module's doc says of a body with none to give.
fn begin<'s, F>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    body: v8::Local<'s, v8::Value>,
    work: impl FnOnce(Box<dyn BodySource>) -> F,
) -> Option<Deferred<'s>>
where
    F: Future<Output = Got> + Send + 'static,
{
    let (Some(id), Some(table)) = (
        handle::read_number(scope, &BODY, body),
        state.bodies.table.get(),
    ) else {
        throw_type_error(scope, NOT_A_BODY);
        return None;
    };
    let taken = table.with(id, |body| {
        match std::mem::replace(&mut body.state, State::Idle(Rest::Lost)) {
            State::Idle(Rest::More(source)) => Ok(Some(source)),
            State::Idle(Rest::End) => {
                body.state = State::Idle(Rest::End);
                Ok(None)
            }
            State::Reading(read) if state.later.holds(read) => {
                body.state = State::Reading(read);
                Err(PENDING)
            }
            State::Reading(_) | State::Idle(Rest::Lost) => Err(LOST),
        }
    });
    // a live handle's body is in the table, unless the handle is another run's
    let source = match taken.unwrap_or(Err(NOT_A_BODY)) {
        Ok(source) => source,
        Err(refusal) => {
            throw_type_error(scope, refusal);
            return None;
        }
    };
    let Some(source) = source else {
        return later::defer(state, scope, finish, |settler| {
            settler.settle(Arrived {
                body: id,
                got: Ok((None, Rest::End)),
            });
        });
    };
    let deferred = later::defer_task(state, scope, finish, |settler| {
        let work = work(source);
        async move {
            let got = work.await;
            settler.settle(Arrived { body: id, got });
        }
    });
    if let Some(deferred) = &deferred {
        table.with(id, |body| body.state = State::Reading(deferred.id()));
    } else {
        state.bodies.leave(scope, id, Rest::Lost);
    }
    deferred
}

/// A read's value, its body left with what the read left of it, or lost when
/// the chunk can't be made into a value.
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    arrived: Arrived,
) -> Option<v8::Local<'s, v8::Value>> {
    let Arrived { body, got } = arrived;
    let state = state_of(scope);
    let run = state.as_deref().and_then(|state| state.run.as_ref());
    let (record, rest) = match got {
        Ok((chunk, rest)) => (chunk_result(scope, chunk), rest),
        Err(fault) => {
            let blamed = run.and_then(|run| run.bodies.take_blamed(scope, body));
            fault.throw(scope, blamed);
            (None, Rest::Lost)
        }
    };
    // a chunk with no value is a gap
    let rest = if record.is_some() { rest } else { Rest::Lost };
    if let Some(run) = run {
        run.bodies.leave(scope, body, rest);
    }
    record
}

#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;
