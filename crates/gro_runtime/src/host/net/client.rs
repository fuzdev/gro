//! The program's side of `net`: its handles, and each `fetch` from the call to
//! the `Response`.
//!
//! A handle holds a [`Hosts`], and decides from it alone. Its `fetch` is a
//! frozen function of its own that carries what the handle holds, so it's the
//! same capability wherever it's passed, with no receiver, and one kept past its
//! handle still works. The run's root handle reaches the hosts of the run's grant,
//! read where it's first used ([`root_reached`]), so no run has the one without the
//! other. Each child's `net` is made from the loopback the run's programs listen on
//! ([`child_net`]), and every other handle by `narrow`, which only shrinks and goes
//! the way its parent does. A run granted no host makes no root, and nothing here
//! but a child's.
//!
//! Kind: a boundary where a [`Dialer`] is a helper's, which checks every host and
//! address again in a process of its own. The checks here are a guardrail beside
//! it: they give a refusal its words, and end a fetch before anything is asked of
//! the helper. For a child's `net` the boundary is the run's network namespace
//! ([`ProgramLoopback`]). In a run in no box the checks are all there is.
//!
//! A fetch, in order:
//!
//! 1. The fetch classes' script (`js/fetch_classes.js`) makes the `Request` of
//!    what the call was given, once, and gives what it holds from its private
//!    fields, so no program's code runs between the check and the send, and none
//!    it has put on `Request.prototype` runs at all.
//! 2. The URL is checked ([`Hop::first`]), then the signal, one that has aborted
//!    rejecting the fetch with its reason, then the headers the connection
//!    decides ([`sending::take_framing`]). Nothing is sent before all three.
//! 3. A task sends it and follows its redirects ([`sending`]). The run holds what
//!    the task can't, V8's values, as a [`Fetch`]: the signal, and what reads a
//!    body that is a stream.
//! 4. Back on the isolate's thread, the response is made by `host/fetched.rs`,
//!    which has the signal end its body. A request the server answered before its
//!    end goes on being sent by a task of its own, which holds the run open and
//!    the response with it, so that no collection of one the program has let go
//!    of cuts the request short. An abort ends it, and so does cancelling the
//!    response's body.
//!
//! An abort ends whichever task there is ([`end_fetch`]): the task is dropped
//! where it waits, with its connection and its slot, and the promise is rejected
//! with the signal's reason. A server that says nothing for too long
//! ([`WAIT_LIMITS`]) fails the fetch, or the read of its body, and closes the
//! connection the same way, a stream it was being sent cancelled.
//!
//! A body that is a stream is read by the script as the connection takes it, one
//! chunk at a time: [`Uploading`] asks for one by a task posted to the isolate's
//! thread, and the script gives it to its [`Slot`].

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use deno_core::JsRuntime;
use url::Url;

use super::addresses::{Reach, reachable};
use super::code;
use super::connect::{Connector, TIME_LIMITS};
use super::dial::{Connection, Dialer};
use super::helper::ReadyHelper;
use super::hosts::{HostFault, Hosts, NarrowRefusal, Requested};
use super::http1::exchange::{ChunkSource, ExchangeError, RequestBody, ResponseBody, SourceFailed};
use super::http1::waiting::{WAIT_LIMITS, WaitLimits};
use super::link::{Link, WAIT_LIMIT};
use super::loopback::ProgramLoopback;
use super::redirects::{Body, FirstRefusal, Hop, RedirectMode, RequestHead};
use super::referrer::Referrer;
use super::refusal::{NamedBy, NetRefusal};
use super::sending::{self, Cache, Failure, Framed, Incoming, Outgoing, Unanswered};
use super::tls::Tls;
use crate::bootstrap::functions::FETCH_FUNCTIONS;
use crate::error_chain::with_causes;
use crate::host::body::{BodySource, FaultCause, Pulled, SourceFault};
use crate::host::copied::{bytes_of, text_of};
use crate::host::error_class::DeclaredFamily;
use crate::host::fetched::{self, Fetched};
use crate::host::handle::{self, HandleKind, NET, NativeTable, SPAWN_NET};
use crate::host::later::{self, Deferred, LaterId, Poster};
use crate::host::native;
use crate::host::{
    own_data, string, system_error, throw_error, throw_type_error, throw_type_error_for,
    throw_unallocated,
};
use crate::loader::refused::{NOT_GRANTED, NetNeed, NotGranted};
use crate::runtime_state::{RunState, state_of};
use crate::{Authority, NetGrant};

/// What a method called on anything but a net handle throws.
const NOT_A_HANDLE: &str = "net's methods are called on a net handle, not another object";

/// What `narrow` throws for options that aren't its own.
const NOT_OPTIONS: &str = "net.narrow takes `{hosts: [...]}`";

/// What making the root throws in a boxed run that was given no helper, which gro
/// never starts. One granted no host is refused by the member's own check first.
const NO_HELPER: &str = "net can't connect: the gro process that reaches the network for the run \
                         wasn't started, which is a bug of Gro's";

/// The message of a fetch that failed, its `cause` saying why, as Fetch has it.
const FAILED: &str = "fetch failed";

/// About how many bytes a response's body keeps while it waits to be read: what
/// one read of its connection gives.
const BODY_HELD: usize = super::http1::exchange::READ_SIZE;

/// What every handle but the root and its `fetch` hold: a handle no program is
/// handed, naming a [`Reached`] of the run's table, which lives until neither is
/// left. The root and its `fetch` hold `null`, for the run's own.
const HELD: HandleKind = HandleKind {
    brand: "gro_runtime/host/net/client.rs#Reached",
    parent: None,
    fields: &[],
};

/// What a handle reaches, and how.
#[derive(Debug, Clone)]
pub struct Reached {
    pub hosts: Hosts,
    pub dialer: Arc<Dialer>,
}

/// What a run keeps of its `net` and its children's, empty in one that reaches
/// nothing.
#[derive(Default)]
pub struct NetState {
    /// What the root reaches, once it's asked for ([`root_reached`]).
    root: OnceCell<Reached>,
    /// How the root connects, where it isn't by the run's own process.
    dialer: OnceCell<Arc<Dialer>>,
    /// What each child's `net` reaches.
    children: OnceCell<Reached>,
    /// What each handle but the root reaches.
    held: OnceCell<Rc<NativeTable<Reached>>>,
    script: OnceCell<Script>,
    /// How long a server is waited for, where it isn't [`WAIT_LIMITS`].
    limits: OnceCell<WaitLimits>,
    /// The number the next fetch takes, an integer exact as a JS number.
    next: Cell<u32>,
    /// Each fetch whose task is running.
    fetches: RefCell<HashMap<FetchId, Fetch>>,
}

/// A fetch's number, which the script gives back to name it. It comes round only
/// after four thousand million fetches.
type FetchId = u32;

/// A fetch under way: what its task can't hold.
struct Fetch {
    /// The task's settlement: the fetch's own, or once it's settled that of the
    /// rest of its request.
    task: LaterId,
    /// The signal that ends it, which only this holds.
    signal: Option<v8::Global<v8::Object>>,
    upload: Option<Upload>,
    /// The response, while the rest of its request is sent.
    answered: Option<Answered>,
}

/// A response whose request is still being sent.
struct Answered {
    /// Held, since its body's collection would close their connection.
    _response: v8::Global<v8::Value>,
    /// Its body's number, which fails if the request's does.
    body: Option<u64>,
}

impl Fetch {
    /// Has the response's body fail with what the request's stream has, if both
    /// are there.
    fn blame_body(&self, state: &RunState, scope: &v8::PinScope<'_, '_>) {
        let error = self
            .upload
            .as_ref()
            .and_then(|upload| upload.error.as_ref());
        let body = self.answered.as_ref().and_then(|answered| answered.body);
        if let (Some(error), Some(body)) = (error, body) {
            let _ = state.bodies.blame(scope, body, error);
        }
    }
}

/// A request's body that is a stream.
struct Upload {
    /// The script's reader of it.
    reader: v8::Global<v8::Value>,
    slot: Arc<Mutex<Slot>>,
    /// What the stream failed with.
    error: Option<v8::Global<v8::Value>>,
}

/// The fetch classes' script's side, each function its `open_fetch` returned.
struct Script {
    ask: v8::Global<v8::Function>,
    heed: v8::Global<v8::Function>,
    pull_upload: v8::Global<v8::Function>,
    stop_upload: v8::Global<v8::Function>,
    release_upload: v8::Global<v8::Function>,
}

impl NetState {
    /// Has the run's root connect by `dialer`, once, before it's made.
    pub fn dial_by(&self, dialer: Arc<Dialer>) {
        let _ = self.dialer.set(dialer);
    }

    /// Has the run's fetches wait for a server as long as `limits` has it.
    #[cfg(test)]
    pub fn wait_by(&self, limits: WaitLimits) {
        let _ = self.limits.set(limits);
    }

    /// How many fetches' tasks are running.
    #[cfg(test)]
    pub fn under_way(&self) -> usize {
        self.fetches.borrow().len()
    }

    /// How many handles but the root are held.
    #[cfg(test)]
    pub fn handles(&self) -> usize {
        self.held.get().map_or(0, |held| held.len())
    }

    /// Drops what every handle but the root reaches ([`NativeTable::clear`]).
    pub fn clear(&self) {
        if let Some(held) = self.held.get() {
            held.clear();
        }
    }

    fn number(&self) -> FetchId {
        let number = self.next.get();
        self.next.set(number.wrapping_add(1));
        number
    }

    /// Takes `id`'s upload, if its body is one still being read.
    fn take_upload(&self, id: FetchId) -> Option<Upload> {
        self.fetches.borrow_mut().get_mut(&id)?.upload.take()
    }
}

/// Has `runtime`'s run, started and with none of its program run, connect by its
/// `helper`. Called in the event loop's runtime, which watches the pair.
///
/// # Errors
///
/// Returns why the pair can't be watched.
pub fn connect_by(runtime: &mut JsRuntime, helper: ReadyHelper) -> std::io::Result<()> {
    let link = Link::new(helper, WAIT_LIMIT)?;
    if let Some(run) = state_of(runtime.v8_isolate())
        .as_deref()
        .and_then(|state| state.run.as_ref())
    {
        run.net.dial_by(Arc::new(Dialer::Helper {
            link,
            apart: has_own_loopback(run),
        }));
    }
    Ok(())
}

/// Whether the run's programs listen on a loopback of its own, in its box, where
/// `localhost` in its grant is the machine's.
fn has_own_loopback(run: &RunState) -> bool {
    let spawn = run.data.spawn.as_ref();
    !run.data.in_no_box && spawn.is_some_and(|spawn| spawn.loopback() == ProgramLoopback::Reached)
}

/// The hosts `authority` grants the run's root, `None` where it grants none.
fn granted(authority: &Authority) -> Option<Hosts> {
    match authority {
        Authority::Unconfined => Some(Hosts::unconfined()),
        Authority::Confined { project, .. } => project
            .net
            .as_ref()
            .map(|NetGrant { hosts }| (**hosts).clone()),
    }
}

/// What the run's root reaches: the hosts of its grant, by the dialer it was given,
/// or by the run's own process where the run is in no box. `None` where it's granted
/// no host, or is boxed and was given no dialer.
fn root_reached(state: &RunState) -> Option<&Reached> {
    let net = &state.net;
    if net.root.get().is_none() {
        let hosts = granted(&state.authority)?;
        let dialer = match net.dialer.get() {
            Some(dialer) => Arc::clone(dialer),
            None if state.data.in_no_box => Arc::new(Dialer::InProcess(Connector::new(
                hosts.clone(),
                Tls::system(),
                TIME_LIMITS,
            ))),
            None => return None,
        };
        let _ = net.root.set(Reached { hosts, dialer });
    }
    net.root.get()
}

/// What the handle that holds `held` reaches, or `None` for a root that reaches
/// nothing ([`root_reached`]).
fn reached_by(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    held: v8::Local<'_, v8::Value>,
) -> Option<Reached> {
    if held.is_null() {
        return root_reached(state).cloned();
    }
    let id = handle::read_number(scope, &HELD, held)?;
    state.net.held.get()?.with(id, |reached| reached.clone())
}

/// The root handle, made of `prototype`.
pub fn root<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    prototype: v8::Local<'s, v8::Object>,
) -> Option<v8::Local<'s, v8::Object>> {
    if root_reached(state).is_none() {
        throw_error(scope, NO_HELPER);
        return None;
    }
    make(scope, &NET, prototype, v8::null(scope).into())
}

/// A child's `net`, made of `prototype`, of the loopback the run's programs
/// listen on, which is `loopback`.
pub fn child_net<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    prototype: v8::Local<'s, v8::Object>,
    loopback: ProgramLoopback,
) -> Option<v8::Local<'s, v8::Object>> {
    let reached = state
        .net
        .children
        .get_or_init(|| loopback.reached(granted(&state.authority).as_ref()));
    hold(state, scope, &SPAWN_NET, prototype, reached.clone())
}

/// A handle of `kind` that reaches `reached`, made of `prototype`.
fn hold<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    kind: &'static HandleKind,
    prototype: v8::Local<'s, v8::Object>,
    reached: Reached,
) -> Option<v8::Local<'s, v8::Object>> {
    let table = state.net.held.get_or_init(Rc::default);
    let null = v8::null(scope);
    let held = table.make(scope, &HELD, null, reached, &[])?;
    make(scope, kind, prototype, held.into())
}

/// A handle of `kind` that holds `held`, as its `fetch` does, made of
/// `prototype`.
fn make<'s>(
    scope: &v8::PinScope<'s, '_>,
    kind: &'static HandleKind,
    prototype: v8::Local<'s, v8::Object>,
    held: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Object>> {
    let fetch = crate::host::NATIVE_MEMBERS
        .iter()
        .find(|member| member.place == native::Place::Own(kind))?;
    let fetch = native::own_function(scope, fetch, held)?;
    handle::make(scope, kind, prototype, held, &[fetch.into()])
}

/// `receiver.narrow(options)`, `receiver` a handle of `kind`. `hosts` is an array
/// of the options' own data, and each host a string of its own data, so no
/// accessor and no proxy runs.
pub fn narrow<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    kind: &'static HandleKind,
    receiver: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Object>> {
    let Some((parent, held)) = handle::read(scope, kind, receiver) else {
        throw_type_error(scope, NOT_A_HANDLE);
        return None;
    };
    let Reached { hosts, dialer } = reached_by(state, scope, held)?;
    let options = v8::Local::<v8::Object>::try_from(options).ok();
    let listed = match options {
        Some(options) => own_data(scope, options, string(scope, "hosts")?.into()).ok()?,
        None => None,
    };
    let Some(listed) = listed.and_then(|listed| v8::Local::<v8::Array>::try_from(listed).ok())
    else {
        throw_type_error(scope, NOT_OPTIONS);
        return None;
    };
    let mut requested = Vec::new();
    for index in 0..listed.length() {
        let key = string(scope, &index.to_string())?;
        let host = own_data(scope, listed.into(), key.into()).ok()?;
        let Some(host) = host.and_then(|host| v8::Local::<v8::String>::try_from(host).ok()) else {
            throw_type_error(scope, "a host must be a string");
            return None;
        };
        match text_of(scope, host) {
            Ok(host) => requested.push(host),
            Err(unallocated) => {
                throw_unallocated(scope, unallocated);
                return None;
            }
        }
    }
    match hosts.narrow(requested.iter().map(String::as_str)) {
        Ok(hosts) => {
            let prototype = handle::prototype_of(scope, parent)?;
            hold(state, scope, kind, prototype, Reached { hosts, dialer })
        }
        Err(NarrowRefusal::Invalid(invalid)) => {
            let glob = requested.get(invalid.index).map_or("", String::as_str);
            throw_type_error(
                scope,
                &match invalid.fault {
                    HostFault::Glob => format!(
                        "a '*' in a host stands alone, for every host at a public address, or \
                         is the whole first part of a name, like '*.example.com': {glob}"
                    ),
                    _ => "a host is `hostname` or `hostname:port`".to_owned(),
                },
            );
            None
        }
        Err(NarrowRefusal::NotGranted(refusal)) => {
            refuse(state, scope, errors, &refusal, held.is_null());
            None
        }
    }
}

/// Throws `refusal`, `not_granted`, by the run's root where `is_root`, and records
/// it where it fails the run, or else what it needed for where nothing catches it.
fn refuse(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    errors: DeclaredFamily,
    refusal: &NetRefusal,
    is_root: bool,
) {
    let need = need_of(state, refusal, is_root);
    let target = refusal.target();
    if let (Some(text), Some(why)) = (string(scope, &target), string(scope, &refusal.to_string())) {
        let cause = v8::Exception::error(scope, why);
        state
            .classes
            .throw(scope, errors, NOT_GRANTED, text, Some(cause));
    }
    if refusal.fails_run() {
        let address = match refusal {
            NetRefusal::Address { refused, .. } => Some(*refused),
            _ => None,
        };
        // a program it started may be what it asked for
        let apart = need.is_some()
            && refusal.is_loopback()
            && state.net.children.get().is_some()
            && has_own_loopback(state);
        let refused = NotGranted::Net {
            address,
            need,
            apart,
        };
        state.refusals.record_not_granted(refused, &target);
    } else if let Some(need) = need {
        state.refusals.record_net_answer(&target, need);
    }
}

/// What would have let through what `refusal` refused, by the run's root where
/// `is_root`, if a grant would.
fn need_of(state: &RunState, refusal: &NetRefusal, is_root: bool) -> Option<NetNeed> {
    // it's granted everything already
    if matches!(state.authority, Authority::Unconfined) {
        return None;
    }
    match refusal {
        // a handle the program narrowed is widened by no grant
        NetRefusal::Narrow(Requested::Every) => is_root.then_some(NetNeed::Every),
        NetRefusal::Narrow(Requested::Hosts(_))
        | NetRefusal::Host {
            named_by: NamedBy::Program,
            ..
        } => is_root.then_some(NetNeed::Host),
        // one narrowed to less than the run was granted refuses what it was
        NetRefusal::Host {
            endpoint,
            named_by: NamedBy::Redirect,
        } => {
            let root = state.net.root.get()?;
            let is_granted = root.hosts.reach(endpoint).is_some();
            // naming the machine's own, or its network's, would let any server it asks
            // send the run there
            let is_public = endpoint
                .own_addresses()
                .is_none_or(|addresses| reachable(addresses, Reach::Public).is_ok());
            (!is_granted && is_public).then_some(NetNeed::Redirect)
        }
        NetRefusal::Address {
            endpoint,
            named_by,
            is_asked,
            ..
        } => match (endpoint.own_addresses(), named_by) {
            // a handle narrowed to `*` has it by no name, whatever the run is granted
            (Some(_), NamedBy::Program) => is_asked.then_some(NetNeed::Named),
            // as for a redirect's host above
            (Some(_), NamedBy::Redirect) => None,
            (None, _) => Some(NetNeed::Address),
        },
        NetRefusal::Scheme(_) | NetRefusal::OffLoopback { .. } | NetRefusal::NoBox { .. } => None,
    }
}

/// `held`'s `fetch`, given `input` and `init`.
pub fn fetch<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    held: v8::Local<'s, v8::Value>,
    [input, init]: [v8::Local<'s, v8::Value>; 2],
    errors: DeclaredFamily,
) -> Option<Deferred<'s>> {
    let Some(Reached { hosts, dialer }) = reached_by(state, scope, held) else {
        throw_error(scope, NO_HELPER);
        return None;
    };
    let script = script(state, scope)?;
    let id = state.net.number();
    let number = v8::Integer::new_from_unsigned(scope, id).into();
    let asked = call(scope, &script.ask, &[input, init, number])?;
    let asked = Asked::read(scope, asked)?;
    // from here no program's code runs until the task is there
    let hop = match Hop::first(hosts, asked.head) {
        Ok(hop) => hop,
        Err(refusal) => {
            // nothing was sent, so a stream the program gave is its own again
            if let SentBody::Stream(reader) = asked.body {
                let _ = call(scope, &script.release_upload, &[reader]);
            }
            match refusal {
                FirstRefusal::NotGranted(refusal) => {
                    refuse(state, scope, errors, &refusal, held.is_null());
                }
                refusal @ FirstRefusal::BadPort => {
                    throw(state, scope, errors, refusal.into(), None);
                }
            }
            return None;
        }
    };
    if let Some(signal) = asked.signal {
        let reason = call(scope, &script.heed, &[signal.into(), number])?;
        if !reason.is_undefined() {
            if let SentBody::Stream(reader) = asked.body {
                let _ = call(scope, &script.stop_upload, &[reader, reason]);
            }
            scope.throw_exception(reason);
            return None;
        }
    }
    let mut fields = asked.fields;
    let framed = match &asked.body {
        SentBody::None => sending::take_framing(&mut fields, Framed::Nothing),
        SentBody::Bytes(bytes) => sending::take_framing(&mut fields, Framed::Bytes(bytes.len())),
        SentBody::Stream(_) => sending::take_framing(&mut fields, Framed::Stream),
    };
    let length = match framed {
        Ok(length) => length,
        Err(failure) => {
            // nothing was sent here either
            if let SentBody::Stream(reader) = asked.body {
                let _ = call(scope, &script.release_upload, &[reader]);
            }
            throw(state, scope, errors, Unanswered::Failed(failure), None);
            return None;
        }
    };
    let mut upload = None;
    let body = match asked.body {
        SentBody::None => RequestBody::None,
        SentBody::Bytes(bytes) => RequestBody::Bytes(Arc::new(bytes)),
        SentBody::Stream(reader) => {
            let slot = Arc::default();
            upload = Some(Upload {
                reader: v8::Global::new(scope, reader),
                slot: Arc::clone(&slot),
                error: None,
            });
            let source = Uploading {
                id,
                slot,
                poster: state.later.poster(),
            };
            match length {
                None => RequestBody::Chunks(source),
                Some(length) => RequestBody::Counted(source, length),
            }
        }
    };
    let outgoing = Outgoing {
        hop,
        fields,
        cache: asked.cache,
        referrer: asked.referrer,
        body,
    };
    let limits = *state.net.limits.get().unwrap_or(&WAIT_LIMITS);
    let deferred = later::defer_task(state, scope, finish, |settler| async move {
        let sent = sending::send(outgoing, &dialer, limits).await;
        settler.settle(Settled { id, errors, sent });
    })?;
    let signal = asked.signal.map(|signal| v8::Global::new(scope, signal));
    state.net.fetches.borrow_mut().insert(
        id,
        Fetch {
            task: deferred.id(),
            signal,
            upload,
            answered: None,
        },
    );
    Some(deferred)
}

/// What a fetch's task ends with, on its way to the isolate's thread.
struct Settled {
    id: FetchId,
    errors: DeclaredFamily,
    sent: Result<Incoming<Uploading>, Unanswered>,
}

/// The `Response`, or what a fetch that has none rejects with. What's left of
/// the request is sent from here on.
fn finish<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    settled: Settled,
) -> Option<v8::Local<'s, v8::Value>> {
    let Settled { id, errors, sent } = settled;
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let fetch = state.net.fetches.borrow_mut().remove(&id)?;
    let Fetch { signal, upload, .. } = fetch;
    let Incoming {
        hop,
        response,
        codings,
    } = match sent {
        Ok(incoming) => incoming,
        Err(unanswered) => {
            let error = upload.and_then(|upload| upload.error);
            let error = error.map(|error| v8::Local::new(scope, error));
            throw(state, scope, errors, unanswered, error);
            return None;
        }
    };
    let signal = signal.map(|signal| v8::Local::new(scope, signal));
    let held = if response.rest.is_some() {
        3 * BODY_HELD
    } else {
        BODY_HELD
    };
    if let Some(rest) = response.rest {
        let rest = later::defer_task(state, scope, finish_rest, |settler| async move {
            rest.await;
            settler.settle(id);
        })?;
        // nobody hears of it: what fails is told by the response's body
        rest.promise().mark_as_handled();
        state.net.fetches.borrow_mut().insert(
            id,
            Fetch {
                task: rest.id(),
                signal: signal.map(|signal| v8::Global::new(scope, signal)),
                upload,
                answered: None,
            },
        );
    }
    let headers: Vec<(&str, &[u8])> = response
        .head
        .fields
        .iter()
        .map(|field| (&*field.name, &*field.value))
        .collect();
    let has_body = hop.head().method != "HEAD";
    let made = fetched::make(
        state,
        scope,
        Fetched {
            status: response.head.status,
            status_text: &response.head.reason,
            headers: &headers,
            body: has_body.then(|| {
                codings.decode(Downloading {
                    body: response.body,
                    held,
                })
            }),
            signal,
            url: hop.head().url.clone(),
            redirected: hop.is_redirected(),
        },
    )?;
    // there only where the rest of the request is
    if let Some(fetch) = state.net.fetches.borrow_mut().get_mut(&id) {
        fetch.answered = Some(Answered {
            _response: v8::Global::new(scope, made.response),
            body: made.body,
        });
        // the stream may have failed since the answer came
        fetch.blame_body(state, scope);
    }
    Some(made.response)
}

/// The rest of fetch `id`'s request is sent, or can't be.
fn finish_rest<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    id: FetchId,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let fetch = state.run.as_ref()?.net.fetches.borrow_mut().remove(&id);
    drop(fetch);
    None
}

/// Throws what a fetch that is `unanswered` rejects with, `error` what its body's
/// stream failed with.
fn throw(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    errors: DeclaredFamily,
    unanswered: Unanswered,
    error: Option<v8::Local<'_, v8::Value>>,
) {
    let cause = match unanswered {
        Unanswered::NotGranted(refusal) => {
            // a host the program named was judged as it asked, so this one's need
            // is the same by any handle
            return refuse(state, scope, errors, &refusal, false);
        }
        Unanswered::Redirect(message) => return throw_type_error(scope, &message),
        Unanswered::Failed(Failure { why, code }) => system_error(scope, &why, code),
        Unanswered::Source => error.map(|error| v8::Local::new(scope, error)),
    };
    throw_type_error_for(scope, FAILED, cause);
}

/// What a call asks for, read from what the script's `ask` returned.
struct Asked<'s> {
    head: RequestHead,
    fields: Vec<super::http1::Field>,
    cache: Cache,
    referrer: Referrer,
    body: SentBody<'s>,
    signal: Option<v8::Local<'s, v8::Object>>,
}

/// A request's body, as the script gives it.
enum SentBody<'s> {
    None,
    Bytes(Vec<u8>),
    /// The script's reader of a stream.
    Stream(v8::Local<'s, v8::Value>),
}

/// The most of an [`Asked`]'s parts.
const PARTS: usize = 9;

impl<'s> Asked<'s> {
    /// `None` with an exception pending when it can't be read, for its size. A
    /// header whose value a program's accessor on `Array.prototype` has taken is
    /// left out.
    fn read(scope: &v8::PinScope<'s, '_>, asked: v8::Local<'s, v8::Value>) -> Option<Self> {
        let asked = v8::Local::<v8::Array>::try_from(asked).ok()?;
        let mut parts = [v8::undefined(scope).into(); PARTS];
        for (part, index) in parts.iter_mut().zip(0..) {
            *part = element(scope, asked, index)?;
        }
        let [
            method,
            url,
            redirect,
            cache,
            referrer,
            policy,
            headers,
            body,
            signal,
        ] = parts;
        let headers = v8::Local::<v8::Array>::try_from(headers).ok()?;
        let mut list = Vec::with_capacity(headers.length() as usize / 3);
        for index in (0..headers.length()).step_by(3) {
            let name = text(scope, element(scope, headers, index + 1)?)?;
            let value = v8::Local::<v8::String>::try_from(element(scope, headers, index + 2)?);
            let Ok(value) = value else { continue };
            // each unit a byte, as `Headers` has checked
            let mut bytes = vec![0; value.length()];
            value.write_one_byte_v2(scope, 0, &mut bytes, v8::WriteFlags::empty());
            list.push((name, bytes));
        }
        let fields = sending::combined(list);
        let body = if body.is_null() {
            SentBody::None
        } else if let Ok(bytes) = v8::Local::<v8::Uint8Array>::try_from(body) {
            match bytes_of(bytes) {
                Ok(bytes) => SentBody::Bytes(bytes),
                Err(unallocated) => {
                    throw_unallocated(scope, unallocated);
                    return None;
                }
            }
        } else {
            SentBody::Stream(body)
        };
        let url = text(scope, url)?;
        let Ok(url) = Url::parse(&url) else {
            throw_type_error(scope, "a request has an invalid URL");
            return None;
        };
        Some(Self {
            head: RequestHead {
                method: text(scope, method)?,
                url,
                header_names: fields.iter().map(|field| field.name.to_string()).collect(),
                body: match body {
                    SentBody::None => Body::None,
                    SentBody::Bytes(_) => Body::Replayable,
                    SentBody::Stream(_) => Body::Stream,
                },
                redirect: match &*text(scope, redirect)? {
                    "manual" => RedirectMode::Manual,
                    "error" => RedirectMode::Error,
                    _ => RedirectMode::Follow,
                },
            },
            fields,
            cache: Cache::of(&text(scope, cache)?),
            referrer: Referrer::new(&text(scope, referrer)?, &text(scope, policy)?),
            body,
            signal: v8::Local::<v8::Object>::try_from(signal).ok(),
        })
    }
}

/// The element of `array` at `index` that is its own data, else `undefined`.
fn element<'s>(
    scope: &v8::PinScope<'s, '_>,
    array: v8::Local<'s, v8::Array>,
    index: u32,
) -> Option<v8::Local<'s, v8::Value>> {
    let key = string(scope, &index.to_string())?;
    let element = own_data(scope, array.into(), key.into()).ok()?;
    Some(element.unwrap_or_else(|| v8::undefined(scope).into()))
}

/// The text of `value`, a string of the script's, `None` with an exception
/// pending when there's no room for it.
fn text(scope: &v8::PinScope<'_, '_>, value: v8::Local<'_, v8::Value>) -> Option<String> {
    let Ok(value) = v8::Local::<v8::String>::try_from(value) else {
        return Some(String::new());
    };
    text_of(scope, value)
        .map_err(|unallocated| throw_unallocated(scope, unallocated))
        .ok()
}

/// The script's functions, the script loaded and handed [`FETCH_FUNCTIONS`] at
/// the run's first fetch.
fn script<'a>(state: &'a RunState, scope: &v8::PinScope<'_, '_>) -> Option<&'a Script> {
    let held = &state.net.script;
    if held.get().is_none() {
        let opened = fetched::open(state, scope, "open_fetch", FETCH_FUNCTIONS)?;
        let opened = v8::Local::<v8::Array>::try_from(opened).ok()?;
        let function = |index| {
            let function = element(scope, opened, index)?;
            let function = v8::Local::<v8::Function>::try_from(function).ok()?;
            Some(v8::Global::new(scope, function))
        };
        // set already only by a fetch the load's own code had made
        let _ = held.set(Script {
            ask: function(0)?,
            heed: function(1)?,
            pull_upload: function(2)?,
            stop_upload: function(3)?,
            release_upload: function(4)?,
        });
    }
    held.get()
}

fn call<'s>(
    scope: &v8::PinScope<'s, '_>,
    function: &v8::Global<v8::Function>,
    arguments: &[v8::Local<'s, v8::Value>],
) -> Option<v8::Local<'s, v8::Value>> {
    let undefined = v8::undefined(scope).into();
    v8::Local::new(scope, function).call(scope, undefined, arguments)
}

/// The number of the fetch `id` is.
fn fetch_id(id: v8::Local<'_, v8::Value>) -> Option<FetchId> {
    v8::Local::<v8::Uint32>::try_from(id)
        .ok()
        .map(|id| id.value())
}

/// `end_fetch(id, reason)`: the fetch's signal aborted for `reason`. Its promise
/// is rejected with that, unless it's settled, its task dropped, and its body's
/// stream cancelled.
pub fn end_fetch<'s>(
    scope: &v8::PinScope<'s, '_>,
    [id, reason]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    let fetch = state.net.fetches.borrow_mut().remove(&fetch_id(id)?)?;
    later::end(state, scope, fetch.task, reason);
    if let Some(upload) = fetch.upload {
        stop(state, scope, &upload, reason);
    }
    None
}

/// Cancels the stream `upload` reads, for `reason`.
fn stop(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    upload: &Upload,
    reason: v8::Local<'_, v8::Value>,
) {
    if let Some(script) = state.net.script.get() {
        let reader = v8::Local::new(scope, &upload.reader);
        let reason = v8::Local::new(scope, reason);
        let _ = call(scope, &script.stop_upload, &[reader, reason]);
    }
}

/// `give_chunk(id, chunk)`: the next bytes of the fetch's body, or its end for
/// `undefined`. Throws where there's no room for them.
pub fn give_chunk<'s>(
    scope: &v8::PinScope<'s, '_>,
    [id, chunk]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let given = match v8::Local::<v8::Uint8Array>::try_from(chunk) {
        Ok(chunk) => match bytes_of(chunk) {
            Ok(bytes) => Slot::Chunk(bytes),
            Err(unallocated) => {
                throw_unallocated(scope, unallocated);
                return None;
            }
        },
        Err(_) => Slot::Ended,
    };
    give(scope, id, given, None);
    None
}

/// `fail_upload(id, error)`: the stream of the fetch's body failed.
pub fn fail_upload<'s>(
    scope: &v8::PinScope<'s, '_>,
    [id, error]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let error = v8::Global::new(scope, error);
    give(scope, id, Slot::Failed, Some(error));
    None
}

/// Leaves `given` for the task that sends fetch `id`'s body, if it's there.
fn give(
    scope: &v8::PinScope<'_, '_>,
    id: v8::Local<'_, v8::Value>,
    given: Slot,
    error: Option<v8::Global<v8::Value>>,
) {
    let (Some(state), Some(id)) = (state_of(scope), fetch_id(id)) else {
        return;
    };
    let Some(state) = state.run.as_ref() else {
        return;
    };
    let mut fetches = state.net.fetches.borrow_mut();
    let Some(fetch) = fetches.get_mut(&id) else {
        return;
    };
    let Some(upload) = fetch.upload.as_mut() else {
        return;
    };
    upload.error = error;
    let was = std::mem::replace(&mut *lock(&upload.slot), given);
    // before the task that fails the response is woken
    fetch.blame_body(state, scope);
    drop(fetches);
    if let Slot::Asked(waker) = was {
        waker.wake();
    }
}

/// What the task that sends a body and the script that reads it pass each other.
#[derive(Default)]
enum Slot {
    /// Nothing: the last chunk was taken.
    #[default]
    Empty,
    /// The next was asked for, and wakes this.
    Asked(Waker),
    Chunk(Vec<u8>),
    Ended,
    Failed,
}

fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Fetch `id`'s body, given a chunk at a time as its connection takes them.
/// Dropped before its end, it has the stream cancelled.
struct Uploading {
    id: FetchId,
    slot: Arc<Mutex<Slot>>,
    poster: Poster,
}

impl std::fmt::Debug for Uploading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Uploading").finish_non_exhaustive()
    }
}

impl ChunkSource for Uploading {
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Vec<u8>, SourceFailed>>> {
        let mut slot = lock(&self.slot);
        match std::mem::take(&mut *slot) {
            Slot::Chunk(chunk) => return Poll::Ready(Some(Ok(chunk))),
            Slot::Ended => {
                *slot = Slot::Ended;
                return Poll::Ready(None);
            }
            Slot::Failed => {
                *slot = Slot::Failed;
                return Poll::Ready(Some(Err(SourceFailed)));
            }
            Slot::Asked(_) => *slot = Slot::Asked(cx.waker().clone()),
            Slot::Empty => {
                *slot = Slot::Asked(cx.waker().clone());
                drop(slot);
                let id = self.id;
                self.poster.post(move |scope| {
                    v8::tc_scope!(let scope, scope);
                    pull(scope, id);
                });
            }
        }
        Poll::Pending
    }
}

impl Drop for Uploading {
    fn drop(&mut self) {
        if !matches!(&*lock(&self.slot), Slot::Ended | Slot::Failed) {
            let id = self.id;
            self.poster.post(move |scope| {
                // nothing the script throws is left for the next task
                v8::tc_scope!(let scope, scope);
                let state = state_of(scope);
                let Some(run) = state.as_deref().and_then(|state| state.run.as_ref()) else {
                    return;
                };
                if let Some(upload) = run.net.take_upload(id) {
                    let undefined = v8::undefined(scope).into();
                    stop(run, scope, &upload, undefined);
                }
            });
        }
    }
}

/// Has the script read the next chunk of fetch `id`'s body.
fn pull(scope: &v8::PinScope<'_, '_>, id: FetchId) {
    let state = state_of(scope);
    let Some(net) = state
        .as_deref()
        .and_then(|state| state.run.as_ref())
        .map(|run| &run.net)
    else {
        return;
    };
    let reader = {
        let fetches = net.fetches.borrow();
        let upload = fetches.get(&id).and_then(|fetch| fetch.upload.as_ref());
        upload.map(|upload| v8::Local::new(scope, &upload.reader))
    };
    if let (Some(reader), Some(script)) = (reader, net.script.get()) {
        let _ = call(scope, &script.pull_upload, &[reader]);
    }
}

/// A response's body, as the program's reads pull it.
struct Downloading {
    body: ResponseBody<Connection>,
    /// About how many bytes it keeps.
    held: usize,
}

impl BodySource for Downloading {
    fn pull(&mut self) -> std::pin::Pin<Box<dyn Future<Output = Pulled> + Send + '_>> {
        Box::pin(async {
            self.body.chunk().await.map_err(|error| SourceFault {
                message: with_causes(&error),
                cause: match &error {
                    ExchangeError::Source => FaultCause::Blamed,
                    ExchangeError::BodyTime(_) => {
                        FaultCause::System(error.to_string(), code::TIMED_OUT)
                    }
                    ExchangeError::Read(error) => code::of_io(error)
                        .map_or(FaultCause::None, |code| {
                            FaultCause::System(error.to_string(), code)
                        }),
                    _ => FaultCause::None,
                },
            })
        })
    }

    fn held(&self) -> usize {
        self.held
    }
}

#[cfg(any(test, feature = "testing"))]
pub mod testing;
