//! A `Response` of what the host fetched, made by the fetch classes' own
//! script (`js/fetch_classes.js`), whose private fields hold it: [`make`].
//!
//! The script's exports are reached by the bootstrap's `load`, which its
//! `take_host` returned as the run started (`crate::bootstrap::functions`),
//! the first time a run has a response to make. The script is then handed the
//! functions that read a body that's still arriving (`body.rs`) and returns
//! the one that makes a response, which the run keeps. So a run that fetches
//! nothing makes none of them, and one that uses a `Response` of its own loads
//! no more than it did.
//!
//! **A program is handed none of it.** The script keeps the functions and
//! each body's handle in its own variables and private fields, and `load` is
//! the bootstrap's. That's a guardrail, since the script shares the program's
//! realm, and little rests on it: a handle reads one body, which the program
//! was given anyway, and grants nothing. A program can replace every member of
//! `Response`, so no decision of the host's may read one back: what was
//! fetched, and from where, is what the host knew before it made the response.
//!
//! Making one can run a program's code, where the script loads
//! (`crate::web_script`), so no borrow of the run's state is held over it.

use std::cell::OnceCell;

use url::Url;

use super::body::{self, BodySource};
use super::later::{self, Deferred};
use super::{string, throw_error, throw_range_error};
use crate::bootstrap::FETCH_CLASSES_SPECIFIER;
use crate::bootstrap::functions::{BootstrapFunction, FETCHED_FUNCTIONS};
use crate::runtime_state::{RunState, state_of};

/// The most bytes a read of a whole body takes (`text()`, `bytes()`, and the
/// rest), past which it's a `RangeError`: the read holds them all, and a few
/// times over as it gathers them and hands them on, so without a limit a
/// server decides how much memory the run takes. It's about twice what V8's
/// longest string holds, so text and JSON of a byte a character meet that one
/// first, and a body longer than this is read as a stream.
const WHOLE_LIMIT: usize = 1 << 30;

/// What [`make`] throws in a runtime whose bootstrap was handed nothing,
/// which only one made outside a run's start is.
const NOT_STARTED: &str = "a response is made only in a runtime its bootstrap started";

/// What a run keeps to make its responses with, from when it starts.
#[derive(Default)]
pub struct FetchedState {
    /// The bootstrap's `load`.
    load: OnceCell<v8::Global<v8::Function>>,
    /// The script's `make_fetched`, once the run has made a response.
    make: OnceCell<v8::Global<v8::Function>>,
}

/// What the host fetched.
pub struct Fetched<'a> {
    /// The status, any the wire has, which a program's own can't be: one that
    /// has no body leaves `body` unread.
    pub status: u16,
    /// The status text, a byte a character.
    pub status_text: &'a [u8],
    /// Each header as it came, in order, a repeated name kept apart: its name,
    /// a token, and its value less the blanks around it, a byte a character.
    pub headers: &'a [(&'a str, &'a [u8])],
    /// The body, or none, as the response to a `HEAD` has whatever its status.
    pub body: Option<Box<dyn BodySource>>,
    /// The `AbortSignal` the fetch was given, whose abort ends the body's
    /// reads with its reason, from before the program has the response: one
    /// that aborts while the promise of the response resolves ends them too.
    /// It holds the body weakly, so a body nobody reads is still collected.
    pub signal: Option<v8::Local<'a, v8::Object>>,
    /// The URL that answered, the last of any redirects. A program is shown it
    /// less its fragment.
    pub url: Url,
    /// Whether a redirect led there.
    pub redirected: bool,
}

impl FetchedState {
    /// Keeps `load`, what the bootstrap's `take_host` returned.
    pub fn keep_load(&self, scope: &v8::PinScope<'_, '_>, load: v8::Local<'_, v8::Value>) {
        if let Ok(load) = v8::Local::<v8::Function>::try_from(load) {
            // a runtime's bootstrap is handed the host once
            let _ = self.load.set(v8::Global::new(scope, load));
        }
    }
}

/// A response the program is given.
pub struct Made<'s> {
    pub response: v8::Local<'s, v8::Value>,
    /// Its body's number in the run's table ([`body::BodiesState`]), if it has one.
    pub body: Option<u64>,
}

/// The `Response` of what was `fetched`, its headers immutable and its `type`
/// `'basic'`. `None` with an exception pending when it can't be made, the
/// body's source dropped, or left to the collection of its handle.
pub fn make<'s>(
    state: &RunState,
    scope: &mut v8::PinScope<'s, '_>,
    fetched: Fetched<'_>,
) -> Option<Made<'s>> {
    let Fetched {
        status,
        status_text,
        headers,
        body,
        signal,
        mut url,
        redirected,
    } = fetched;
    let make = make_fetched(state, scope)?;
    let status_text = byte_string(scope, status_text)?;
    // as the script keeps a list: each name lowercased, then as given, and its
    // value
    let mut list: Vec<v8::Local<'_, v8::Value>> = Vec::with_capacity(headers.len() * 3);
    for (name, value) in headers {
        list.push(string(scope, &name.to_ascii_lowercase())?.into());
        list.push(string(scope, name)?.into());
        list.push(byte_string(scope, value)?.into());
    }
    url.set_fragment(None);
    let url = string(scope, url.as_str())?;
    let (body, number) = match body {
        Some(source) => {
            let body = body::make(state, scope, source)?;
            (body.into(), body::number_of(scope, body))
        }
        None => (v8::null(scope).into(), None),
    };
    let signal = signal.map_or_else(
        || v8::null(scope).into(),
        |signal| v8::Local::new(scope, signal).into(),
    );
    let arguments = [
        v8::Integer::new(scope, status.into()).into(),
        status_text.into(),
        v8::Array::new_with_elements(scope, &list).into(),
        body,
        signal,
        url.into(),
        v8::Boolean::new(scope, redirected).into(),
    ];
    let undefined = v8::undefined(scope).into();
    let response = make.call(scope, undefined, &arguments)?;
    Some(Made {
        response,
        body: number,
    })
}

/// The script's `make_fetched`, the script loaded and handed what reads a
/// body when the run has none yet. A load that ends early leaves none, and the
/// next call begins again.
fn make_fetched<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Function>> {
    if let Some(make) = state.fetched.make.get() {
        return Some(v8::Local::new(scope, make));
    }
    let make = open(state, scope, "open_fetched", FETCHED_FUNCTIONS)?;
    let make = v8::Local::<v8::Function>::try_from(make).ok()?;
    // set already only by a response the load's own code had made
    let _ = state.fetched.make.set(v8::Global::new(scope, make));
    Some(make)
}

/// What the script's export `name` returns, handed `functions`, the script loaded
/// if it isn't.
pub fn open<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    name: &str,
    functions: &[BootstrapFunction],
) -> Option<v8::Local<'s, v8::Value>> {
    let Some(load) = state.fetched.load.get() else {
        throw_error(scope, NOT_STARTED);
        return None;
    };
    let undefined = v8::undefined(scope).into();
    let specifier = string(scope, FETCH_CLASSES_SPECIFIER)?;
    let exports = v8::Local::new(scope, load)
        .call(scope, undefined, &[specifier.into()])?
        .to_object(scope)?;
    let open = exports.get(scope, string(scope, name)?.into())?;
    let open = v8::Local::<v8::Function>::try_from(open).ok()?;
    let mut handed: Vec<v8::Local<'_, v8::Value>> = Vec::with_capacity(functions.len());
    for function in functions {
        handed.push(function.make(scope)?.into());
    }
    open.call(scope, undefined, &handed)
}

/// `bytes` as a JS string, each a character, as a header's value and a status
/// text are.
fn byte_string<'s>(
    scope: &v8::PinScope<'s, '_>,
    bytes: &[u8],
) -> Option<v8::Local<'s, v8::String>> {
    let string = v8::String::new_from_one_byte(scope, bytes, v8::NewStringType::Normal);
    if string.is_none() {
        throw_range_error(scope, "Invalid string length");
    }
    string
}

/// `read_next(body)`: a promise of the next chunk ([`body::read`]).
pub fn read_next<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    [body]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    begin(scope, |state, scope| body::read(state, scope, body))
}

/// `read_rest(body)`: a promise of all that's left, as one chunk
/// ([`body::read_whole`]).
pub fn read_rest<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    [body]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    begin(scope, |state, scope| {
        body::read_whole(state, scope, body, WHOLE_LIMIT)
    })
}

/// `cancel(body, reason)` ([`body::cancel`]).
pub fn cancel<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    [body, reason]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    body::cancel(state.run.as_ref()?, scope, body, reason);
    None
}

/// `hold(body, is_held)` ([`body::hold`]).
pub fn hold<'s>(
    scope: &v8::PinScope<'s, '_>,
    [body, is_held]: [v8::Local<'s, v8::Value>; 2],
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    body::hold(state.run.as_ref()?, scope, body, is_held.is_true());
    None
}

/// The promise of the read `begin` begins, one that can't be begun rejected
/// with why.
fn begin<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    begin: impl FnOnce(&RunState, &mut v8::PinScope<'s, '_>) -> Option<Deferred<'s>>,
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope)?;
    let state = state.run.as_ref()?;
    later::settle_later(scope, |scope| begin(state, scope)).map(Into::into)
}

#[cfg(test)]
pub use tests::NATIVE_MEMBERS;

#[cfg(test)]
mod tests;
