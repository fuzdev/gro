//! The host's half of the builtins: the native members every builtin's
//! namespace holds (`native.rs`), the functions and values that reach past
//! pure computation on a host module's behalf, and the one function a row's
//! script asks for its namespace by ([`namespace`]).
//!
//! Every native member is declared through `native_members!`, whose first
//! step is a check in `grant.rs`: [`require`](grant::require) of the grant
//! it names, the one place a [`Granted`](grant::Granted) token is made,
//! refusing a run that doesn't hold it, or, for a grant-free module's
//! member, [`require_run`], which refuses only a runtime that holds
//! no authority at all, eval's, so every run's importers reach it and an
//! eval reaches none.
//!
//! [`namespace`]'s first step is [`require_run`] too. It serves every row,
//! the row its calling script's, and checks the row's grant before it makes
//! anything.
//!
//! Nothing the host serves is a `deno_core` op: not [`namespace`], not
//! an `async` member, whose promise the host makes and settles before
//! returning it (`native::settle`), so nothing of the call is left to the
//! event loop, and not a `later` member, whose promise the host settles in
//! a later turn through `deno_core`'s task queue, counted while it's
//! pending so the event loop waits for it (`later.rs`).
//!
//! The loader refuses an ungranted builtin at link time already, and every
//! builtin in an eval, so a refusal here is the second check, for a path to
//! a member past the loader.

pub mod abort;
pub mod blake3;
pub mod body;
pub mod copied;
pub mod env;
pub mod error_class;
pub mod exit;
pub mod fetched;
pub mod fs;
mod grant;
pub mod handle;
pub mod later;
pub mod native;
pub mod net;
pub mod spawn;
pub mod stdin;
pub mod stdio;
pub mod tsv;

use copied::{UNALLOCATED_BUFFER, Unallocated, bytes_of, well_formed_of};
use error_class::{ENV_ERROR, FS_ERROR, NET_ERROR, SPAWN_ERROR, STDIO_ERROR};
use exit::{NOT_A_CODE, to_exit_code};
use grant::require_run;
use gro_v8::PendingArrayBuffer;
use handle::{
    BLAKE3_HASHER, ENV_HANDLE, FS_DIR, FS_LISTING, FS_READ_DIR, FS_READ_FILE, FS_ROOT, FS_TEMP_DIR,
    FS_WRITE_FILE, NET, SPAWN, SPAWN_CHILD, SPAWN_NET, SPAWN_OUTPUT, SPAWN_OUTPUT_ITERATOR,
    SPAWN_PROGRAM, SPAWN_STDIN, STDERR, STDIN, STDIN_ITERATOR, STDOUT, TSV_IGNORE_STACK, WATCH,
    WATCH_ITERATOR, WATCHER,
};
use native::native_members;
use native::{ASYNC_DISPOSE, ASYNC_ITERATOR};

use crate::runtime_state::state_of;
use crate::{
    ArgsGrant, EnvGrant, EnvVars, ExitGrant, FsGrant, NetGrant, SpawnGrant, StderrGrant,
    StdinGrant, StdoutGrant,
};

/// What `exit`'s functions throw in a runtime started without the exit
/// host module's state, which only a runtime made outside a run's start is: a
/// run that grants `exit` holds it.
const NO_EXIT_STATE: &str = "exit is granted, but this runtime was started without its state";

/// The largest safe integer, `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// What `cwd` throws when the working directory's path isn't UTF-8.
const CWD_NOT_UTF8: &str = "the working directory's path isn't UTF-8, so Gro can't name it";

/// What the native members make of the run, kept in the run's
/// state with its [`Authority`](crate::Authority) from when `gro run`'s
/// runtime starts: data the embedder gives, none of it read from the
/// process here.
#[derive(Debug, Clone, Default)]
pub struct HostData {
    /// The script's arguments.
    pub args: Vec<String>,
    /// The working directory the run was started in, unset when its path
    /// isn't UTF-8, which a JS string can't hold.
    pub cwd: Option<String>,
    /// The runtime's name and version, as the `runtime_version` host module
    /// exports it.
    pub runtime_version: String,
    /// The environment variables the embedder read for the env host
    /// module's root handle, of which it holds the names the run grants.
    pub env: EnvVars,
    /// The project's root, the entry's, a real path: the fs host module's
    /// first root, opened when the run first makes the fs namespace.
    pub project: Option<std::path::PathBuf>,
    /// Whether the project's root is the entry's own directory because no
    /// project's `package.json` is at or above it (`EntryBound::Unbounded`):
    /// the root then reads and writes only what the run's fs grant joins to
    /// it, a flag naming it, never on its own.
    pub project_unbounded: bool,
    /// The OS's temporary directory, as the embedder names it for a run
    /// whose `fs` grant makes temporary directories
    /// ([`RuntimeOptions::temp_dir`](crate::RuntimeOptions::temp_dir)).
    pub temp_dir: Option<std::path::PathBuf>,
    /// What a write the kernel refuses gains as its cause, in a run the
    /// embedder boxed
    /// ([`RuntimeOptions::denied_write_cause`](crate::RuntimeOptions::denied_write_cause)).
    pub denied_write_cause: Option<crate::DeniedWriteCause>,
    /// The run's spawn state, made as it starts, for a run that grants
    /// `spawn` ([`spawn::SpawnRun`]).
    pub spawn: Option<std::rc::Rc<spawn::SpawnRun>>,
    /// Whether the run is in no box, so its `net` connects in its own process
    /// ([`net::client`]).
    pub in_no_box: bool,
}

/// Throws `message` as a `TypeError` through `scope`, for a value a
/// function refuses: the realm's own, made by V8 from its intrinsic,
/// whatever `globalThis.TypeError` has become; a `RangeError` when `message` is
/// longer than V8's longest string, as [`string`] throws, so a throw is
/// never lost.
pub fn throw_type_error(scope: &v8::PinScope<'_, '_>, message: &str) {
    if let Some(message) = string(scope, message) {
        let error = v8::Exception::type_error(scope, message);
        scope.throw_exception(error);
    }
}

/// Throws `message` as a `TypeError`, as [`throw_type_error`] does, with `cause`
/// as its `cause`, an own property as an error's own option defines it.
pub fn throw_type_error_for(
    scope: &v8::PinScope<'_, '_>,
    message: &str,
    cause: Option<v8::Local<'_, v8::Value>>,
) {
    let Some(message) = string(scope, message) else {
        return;
    };
    let error = v8::Exception::type_error(scope, message);
    if let (Some(cause), Some(key), Ok(error)) = (
        cause,
        string(scope, "cause"),
        v8::Local::<v8::Object>::try_from(error),
    ) {
        let cause = v8::Local::new(scope, cause);
        error.define_own_property(scope, key.into(), cause, v8::PropertyAttribute::DONT_ENUM);
    }
    scope.throw_exception(error);
}

/// An `Error` of `message`, with the system's name for it as its `code`, an own
/// property that's listed, as Node's system errors have it.
pub fn system_error<'s>(
    scope: &v8::PinScope<'s, '_>,
    message: &str,
    code: Option<&str>,
) -> Option<v8::Local<'s, v8::Value>> {
    let error = v8::Exception::error(scope, string(scope, message)?);
    if let Some(code) = code
        && let Ok(error) = v8::Local::<v8::Object>::try_from(error)
    {
        let (key, code) = (string(scope, "code")?, string(scope, code)?);
        error.create_data_property(scope, key.into(), code.into());
    }
    Some(error)
}

/// Throws `message` as a `RangeError` through `scope`, the realm's own, as
/// [`throw_type_error`] throws a `TypeError`.
pub fn throw_range_error(scope: &v8::PinScope<'_, '_>, message: &str) {
    if let Some(message) = v8::String::new(scope, message) {
        let error = v8::Exception::range_error(scope, message);
        scope.throw_exception(error);
    }
}

/// Throws `message` as an `Error` through `scope`, the realm's own, as
/// [`throw_type_error`] throws a `TypeError`, a `RangeError` as it does.
pub fn throw_error(scope: &v8::PinScope<'_, '_>, message: &str) {
    if let Some(message) = string(scope, message) {
        let error = v8::Exception::error(scope, message);
        scope.throw_exception(error);
    }
}

/// `text` as a JS string, or `None` with a `RangeError` thrown, as the
/// language throws one, when it's longer than V8's longest string, for
/// which V8 throws nothing.
fn string<'s>(scope: &v8::PinScope<'s, '_>, text: &str) -> Option<v8::Local<'s, v8::String>> {
    let string = v8::String::new(scope, text);
    if string.is_none() {
        throw_range_error(scope, "Invalid string length");
    }
    string
}

/// `text` as a property name.
fn name<'s>(scope: &v8::PinScope<'s, '_>, text: &str) -> Option<v8::Local<'s, v8::Name>> {
    v8::String::new(scope, text).map(Into::into)
}

/// A new frozen null-prototype record of `entries`, so a promise
/// settled with it finds no `then` of the realm's.
fn frozen_record<'s>(
    scope: &v8::PinScope<'s, '_>,
    entries: &[(&str, v8::Local<'s, v8::Value>)],
) -> Option<v8::Local<'s, v8::Object>> {
    let mut keys = Vec::with_capacity(entries.len());
    let mut values = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        keys.push(name(scope, key)?);
        values.push(*value);
    }
    let null = v8::null(scope).into();
    let record = v8::Object::with_prototype_and_properties(scope, null, &keys, &values);
    record.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
    Some(record)
}

/// `value` as a number that's a safe integer, `None` for anything else.
fn safe_integer(value: v8::Local<'_, v8::Value>) -> Option<f64> {
    let number = v8::Local::<v8::Number>::try_from(value).ok()?.value();
    // an integer is its own truncation, exactly
    #[expect(clippy::float_cmp, reason = "an integer equals its truncation exactly")]
    let integer = number.trunc() == number;
    (number.is_finite() && integer && number.abs() <= MAX_SAFE_INTEGER).then_some(number)
}

/// Throws `unallocated`, a copy of what the program passed that memory has
/// no room for, as a `RangeError` through `scope`.
fn throw_unallocated(scope: &v8::PinScope<'_, '_>, unallocated: Unallocated) {
    throw_range_error(scope, unallocated.message());
}

/// `bytes` copied into a `Uint8Array` of its own buffer, from the isolate's
/// allocator, none when V8 makes none, with a `RangeError` pending when the
/// buffer can't be allocated.
fn bytes_value<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    bytes: &[u8],
) -> Option<v8::Local<'s, v8::Uint8Array>> {
    let Some(mut buffer) = PendingArrayBuffer::new(scope, bytes.len()) else {
        throw_range_error(scope, UNALLOCATED_BUFFER);
        return None;
    };
    buffer.bytes_mut().copy_from_slice(bytes);
    let length = buffer.len();
    let buffer = buffer.into_array_buffer(scope);
    v8::Uint8Array::new(scope, buffer, 0, length)
}

/// An iterator's result for `chunk`, a null-prototype record, so a promise
/// settled with it finds no `then` of the realm's: `{ done: false, value }`
/// with the chunk a `Uint8Array` of its own buffer, from the isolate's
/// allocator, or `{ done: true, value: undefined }` for none.
fn chunk_result<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    chunk: Option<Vec<u8>>,
) -> Option<v8::Local<'s, v8::Value>> {
    let (done, value): (bool, v8::Local<v8::Value>) = match chunk {
        None => (true, v8::undefined(scope).into()),
        Some(bytes) => (false, bytes_value(scope, &bytes)?.into()),
    };
    let keys = [name(scope, "done")?, name(scope, "value")?];
    let values = [v8::Boolean::new(scope, done).into(), value];
    let null = v8::null(scope).into();
    Some(v8::Object::with_prototype_and_properties(scope, null, &keys, &values).into())
}

/// Why [`read_chunk`] read no bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unread {
    /// The data is refused with a `TypeError` of this message.
    Refused(&'static str),
    /// Its copy's memory can't be had.
    Unallocated(Unallocated),
}

/// What a write refuses its data for, by its module's messages.
struct ChunkMessages {
    /// Data that's neither a string nor a `Uint8Array`.
    not_data: &'static str,
    /// A string with a lone surrogate.
    not_well_formed: &'static str,
    /// A `Uint8Array` of a detached buffer.
    detached: &'static str,
}

/// `data` as the bytes a write sends, copied now, so a later change to the
/// caller's array changes nothing sent: a primitive string as UTF-8, or a
/// `Uint8Array`, a subclass's included, read as it is; or why not: the
/// message of the `TypeError` it's refused with, from `messages`, for a
/// string that isn't well-formed, a view of a detached buffer, and anything
/// else, a boxed string and a proxy of an array among them, which V8 tells
/// by the value's own type, so reading it runs no code of a caller's; or a
/// copy that can't be allocated ([`copied`]). A fixed-length
/// view a resize left out of its buffer's bounds reads as empty: V8's API
/// reports a view's length as zero then and says nothing of its bounds.
fn read_chunk(
    scope: &v8::PinScope<'_, '_>,
    data: v8::Local<'_, v8::Value>,
    messages: &ChunkMessages,
) -> Result<Vec<u8>, Unread> {
    if let Ok(text) = v8::Local::<v8::String>::try_from(data) {
        return well_formed_of(scope, text)
            .map_err(Unread::Unallocated)?
            .map(String::into_bytes)
            .map_err(|_| Unread::Refused(messages.not_well_formed));
    }
    let Ok(view) = v8::Local::<v8::Uint8Array>::try_from(data) else {
        return Err(Unread::Refused(messages.not_data));
    };
    if is_detached(scope, view) {
        return Err(Unread::Refused(messages.detached));
    }
    bytes_of(view).map_err(Unread::Unallocated)
}

/// Whether `view`'s buffer was detached. A view with no buffer yet holds
/// its bytes on V8's heap and can't have been detached, and its buffer
/// isn't asked for, which would make one.
fn is_detached(scope: &v8::PinScope<'_, '_>, view: v8::Local<'_, v8::Uint8Array>) -> bool {
    view.has_buffer()
        && view
            .buffer(scope)
            .is_some_and(|buffer| buffer.was_detached())
}

/// The names of `object`'s own enumerable properties, an index as a string and
/// no symbol, in the order JS lists them. Runs no code of a caller's but a
/// proxy's traps, so a caller refuses a proxy first. `None` when it threw, the
/// exception pending.
fn own_names<'s>(
    scope: &v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Option<v8::Local<'s, v8::Array>> {
    object.get_own_property_names(
        scope,
        v8::GetPropertyNamesArgs {
            mode: v8::KeyCollectionMode::OwnOnly,
            property_filter: v8::PropertyFilter::ONLY_ENUMERABLE | v8::PropertyFilter::SKIP_SYMBOLS,
            index_filter: v8::IndexFilter::IncludeIndices,
            key_conversion: v8::KeyConversionMode::ConvertToString,
        },
    )
}

/// A read that threw, its exception pending.
struct Thrown;

/// The value of `object`'s own data property `key`, `None` when it has
/// none, or an accessor, whose getter isn't run, or is a proxy.
fn own_data<'s>(
    scope: &v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    key: v8::Local<'s, v8::Name>,
) -> Result<Option<v8::Local<'s, v8::Value>>, Thrown> {
    if object.is_proxy() {
        return Ok(None);
    }
    let descriptor = object
        .get_own_property_descriptor(scope, key)
        .ok_or(Thrown)?;
    // a descriptor V8 made is an ordinary object with its fields as its own
    // data properties, so reading the one present reads nothing else
    let Ok(descriptor) = v8::Local::<v8::Object>::try_from(descriptor) else {
        return Ok(None);
    };
    let value_key = name(scope, "value").ok_or(Thrown)?;
    if !descriptor
        .has_own_property(scope, value_key)
        .ok_or(Thrown)?
    {
        return Ok(None);
    }
    descriptor
        .get(scope, value_key.into())
        .map(Some)
        .ok_or(Thrown)
}

/// The namespace of the row, and the holder, whose backing script calls
/// it: the host's, its members native functions and values made the
/// first time the run asks for the holder and held, so every later ask,
/// a rerun of a first import ended early among them, gets the same ones,
/// once the row's grant is checked; the script hands over the realm's
/// `Error`, from `primordials`, when it's a row of an error family's
/// ([`native::namespace`]).
///
/// The bootstrap's scripts are handed it (`bootstrap::functions`), and it
/// serves every row. Its first step is [`require_run`], before it reads its
/// argument, so it throws `not_granted` in a runtime that holds no authority,
/// eval's.
pub fn namespace<'s>(
    scope: &v8::PinScope<'s, '_>,
    [error]: [v8::Local<'s, v8::Value>; 1],
) -> Option<v8::Local<'s, v8::Value>> {
    let state = state_of(scope);
    match require_run(state.as_deref().and_then(|state| state.run.as_ref())) {
        Ok(run) => native::namespace(run, scope, error).map(Into::into),
        Err(refused) => {
            throw_error(scope, &refused.message(NAMESPACE, "host function"));
            None
        }
    }
}

/// The name [`namespace`]'s refusals give it.
const NAMESPACE: &str = "namespace";

native_members! {
    /// `args`, the script's arguments: a frozen array of strings, one for
    /// every importer.
    value args(state, _granted: ArgsGrant; scope) for "@fuzdev/gro/args.ts" {
        let mut elements = Vec::new();
        for arg in &state.data.args {
            elements.push(string(scope, arg)?.into());
        }
        let args = v8::Array::new_with_elements(scope, &elements);
        args.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
        Some(args.into())
    }

    /// `cwd()`, the working directory the run was started in, or, when its
    /// path isn't UTF-8, which a JS string can't hold, an `Error` thrown
    /// saying so.
    fn cwd(state; scope) for "@fuzdev/gro/cwd.ts" {
        let cwd = state.data.cwd.as_deref();
        let Some(cwd) = cwd else {
            throw_error(scope, CWD_NOT_UTF8);
            return None;
        };
        string(scope, cwd).map(Into::into)
    }

    /// `exit(code?)`: ends the run now, by the embedder's step, with
    /// `code`, or, given `undefined`, with the code `set_exit_code` set,
    /// else 0. Any other value throws a `TypeError` and ends nothing.
    fn exit(state, _granted: ExitGrant; scope, code) for "@fuzdev/gro/exit.ts" {
        let code = if code.is_undefined() {
            Some(None)
        } else {
            to_exit_code(code).map(Some)
        };
        match (code, &state.exit) {
            (None, _) => throw_type_error(scope, NOT_A_CODE),
            (Some(code), Some(exit)) => {
                // no child outlives the run, which ends here
                if let Some(spawn) = state.data.spawn.as_deref() {
                    spawn.kill_children();
                }
                exit.exit(code, &state.refusals, state.styled.get())
            }
            (Some(_), None) => throw_error(scope, NO_EXIT_STATE),
        }
        None
    }

    /// `set_exit_code(code)`: sets the code the run exits with when it
    /// ends on its own, or throws a `TypeError` for a value that is no
    /// code.
    fn set_exit_code(state, _granted: ExitGrant; scope, code) for "@fuzdev/gro/exit.ts" {
        match (to_exit_code(code), &state.exit) {
            (None, _) => throw_type_error(scope, NOT_A_CODE),
            (Some(code), Some(exit)) => exit.set_code(code),
            (Some(_), None) => throw_error(scope, NO_EXIT_STATE),
        }
        None
    }

    /// `EnvError`, the env host module's error class, the host's
    /// ([`error_class::exported_class`]), extending the realm's `Error` the
    /// namespace function held.
    value EnvError(state; scope) for "@fuzdev/gro/env_error.ts" class ENV_ERROR(family) {
        error_class::exported_class(state, scope, family)
    }

    /// `is_env_error(error, kind?)`, whether `error` is an `EnvError`, of
    /// `kind` when it's given ([`error_class::guard`]).
    fn is_env_error(state; scope, error, kind) for "@fuzdev/gro/env_error.ts" {
        error_class::guard(scope, &ENV_ERROR, error, kind)
    }

    /// `env`, the root handle, made of the env handles' prototype from the
    /// run's grant ([`env::root`]).
    value env(state, _granted: EnvGrant; scope) for "@fuzdev/gro/env.ts"
        handle ENV_HANDLE(prototype)
    {
        env::root(state, scope, prototype).map(Into::into)
    }

    /// `env.get(name)`, called on `handle` ([`env::get`]).
    fn get(state, _granted: EnvGrant; scope, name) for "@fuzdev/gro/env.ts" on ENV_HANDLE(handle)
        throws ENV_ERROR(errors)
    {
        env::get(state, scope, handle, name, errors)
    }

    /// `env.get_all()`, called on `handle` ([`env::get_all`]).
    fn get_all(state, _granted: EnvGrant; scope) for "@fuzdev/gro/env.ts" on ENV_HANDLE(handle) {
        env::get_all(scope, handle)
    }

    /// `env.narrow(names)`, called on `handle` ([`env::narrow`]).
    fn narrow(state, _granted: EnvGrant; scope, names) for "@fuzdev/gro/env.ts" on ENV_HANDLE(handle)
        throws ENV_ERROR(errors)
    {
        env::narrow(state, scope, handle, names, errors)
    }

    /// `pid`, the process's id, asked of the OS when the run first imports
    /// the module.
    value pid(state; scope) for "@fuzdev/gro/pid.ts" {
        Some(v8::Integer::new_from_unsigned(scope, std::process::id()).into())
    }

    /// `runtime_version`, the runtime's name and version.
    value runtime_version(state; scope) for "@fuzdev/gro/runtime_version.ts" {
        string(scope, &state.data.runtime_version).map(Into::into)
    }

    /// `hash(data)`, the BLAKE3 digest of `data` ([`blake3::hash`]).
    fn hash(state; scope, data) for "@fuzdev/gro/blake3.ts" {
        blake3::hash(scope, data)
    }

    /// `create_hasher()`, a new hasher ([`blake3::hasher`]).
    fn create_hasher(state; scope) for "@fuzdev/gro/blake3.ts" {
        blake3::hasher(state, scope, blake3::Mode::Plain)
    }

    /// `create_keyed_hasher(key)`, a new hasher keyed by `key`
    /// ([`blake3::hasher`]).
    fn create_keyed_hasher(state; scope, key) for "@fuzdev/gro/blake3.ts" {
        blake3::hasher(state, scope, blake3::Mode::Keyed(key))
    }

    /// `create_derive_key_hasher(context)`, a new hasher deriving a key in
    /// `context` ([`blake3::hasher`]).
    fn create_derive_key_hasher(state; scope, context) for "@fuzdev/gro/blake3.ts" {
        blake3::hasher(state, scope, blake3::Mode::DeriveKey(context))
    }

    /// `hasher.update(data)`, called on `hasher` ([`blake3::update`]).
    fn update(state; scope, data) for "@fuzdev/gro/blake3.ts" on BLAKE3_HASHER(hasher) {
        blake3::update(state, scope, hasher, data);
        None
    }

    /// `hasher.finalize()`, called on `hasher` ([`blake3::finalize`]).
    fn finalize(state; scope) for "@fuzdev/gro/blake3.ts" on BLAKE3_HASHER(hasher) {
        blake3::finalize(state, scope, hasher)
    }

    /// `FsError`, the fs host module's error class, the host's
    /// ([`error_class::exported_class`]), extending the realm's `Error` the
    /// namespace function held.
    value FsError(state; scope) for "@fuzdev/gro/fs_error.ts" class FS_ERROR(family) {
        error_class::exported_class(state, scope, family)
    }

    /// `is_fs_error(error, kind?)`, whether `error` is an `FsError`, of
    /// `kind` when it's given ([`error_class::guard`]).
    fn is_fs_error(state; scope, error, kind) for "@fuzdev/gro/fs_error.ts" {
        error_class::guard(scope, &FS_ERROR, error, kind)
    }

    /// `is_own_fs_error(value)`, whether `value` is an `FsError` the host
    /// made, by its brand ([`error_class::is_own`]).
    fn is_own_fs_error(state; scope, value) for "@fuzdev/gro/fs_error.ts" {
        let found = error_class::is_own(scope, &FS_ERROR, value);
        Some(v8::Boolean::new(scope, found).into())
    }

    /// `fs`, the root: the record of its members, the host's, of no handle.
    value fs(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts" handle FS_ROOT(root) {
        Some(root.into())
    }

    /// `fs.project`, an `FsDir` on the project's root, the holder's
    /// ([`fs::dirs::project`]).
    value project(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts" on FS_ROOT
        bound holder handle FS_DIR(prototype)
    {
        fs::dirs::project(state, scope, prototype, holder)
    }

    /// `fs.open_dir(path)`, acting as the holder ([`fs::dirs::open_dir`]).
    async open_dir(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts" on FS_ROOT
        bound holder throws FS_ERROR(errors)
    {
        fs::dirs::open_dir(state, scope, holder, path, errors)
    }

    /// `fs.real_path(path)`, acting as the holder ([`fs::dirs::real_path`]).
    async real_path(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts" on FS_ROOT
        bound holder throws FS_ERROR(errors)
    {
        fs::dirs::real_path(state, scope, holder, path, errors)
    }

    /// `fs.temp_dir(prefix?)`, acting as the holder ([`fs::dirs::temp_dir`]).
    async temp_dir(state, _granted: FsGrant; scope, [prefix]) for "@fuzdev/gro/fs.ts" on FS_ROOT
        bound holder throws FS_ERROR(errors)
    {
        fs::dirs::temp_dir(state, scope, holder, prefix, errors)
    }

    /// `dir.dir(path)`, called on `handle`, an `FsReadDir`
    /// ([`fs::dirs::dir`]).
    fn dir(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts" on FS_READ_DIR(handle)
        throws FS_ERROR(errors)
    {
        fs::dirs::dir(state, scope, &FS_READ_DIR, handle, path, errors)
    }

    /// `dir.stat(path, options?)`, called on `handle` ([`fs::reads::stat`]).
    async stat(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::stat(state, scope, handle, path, options, errors)
    }

    /// `dir.exists(path)`, called on `handle` ([`fs::reads::exists`]).
    async exists(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::exists(state, scope, handle, path, errors)
    }

    /// `dir.read(path)`, called on `handle` ([`fs::reads::read`]).
    async read(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read(state, scope, handle, path, fs::reads::Contents::Bytes, false, errors)
    }

    /// `dir.read_text(path)`, called on `handle` ([`fs::reads::read`]).
    async read_text(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read(state, scope, handle, path, fs::reads::Contents::Text, false, errors)
    }

    /// `dir.read_if_exists(path)`, called on `handle` ([`fs::reads::read`]).
    async read_if_exists(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read(state, scope, handle, path, fs::reads::Contents::Bytes, true, errors)
    }

    /// `dir.read_text_if_exists(path)`, called on `handle` ([`fs::reads::read`]).
    async read_text_if_exists(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read(state, scope, handle, path, fs::reads::Contents::Text, true, errors)
    }

    /// `dir.open_read(path, options?)` ([`fs::files::open_read`]).
    async open_read(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::files::open_read(state, scope, handle, path, options, errors)
    }

    /// `dir.list(path?)`, called on `handle`, which the listing's first
    /// `next()` reads ([`fs::listing::list`]).
    fn list(state, _granted: FsGrant; scope, [path]) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle)
    {
        fs::listing::list(state, scope, handle, path)
    }

    /// A listing's `next()`, called on `listing` ([`fs::listing::listing_next`]).
    async next(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_LISTING(listing) throws FS_ERROR(errors)
    {
        fs::listing::listing_next(state, scope, listing, errors)
    }

    /// A listing's `return(value)`, called on `listing`
    /// ([`fs::listing::listing_return`]).
    async return(state, _granted: FsGrant; scope, value) for "@fuzdev/gro/fs.ts"
        on FS_LISTING(listing)
    {
        fs::listing::listing_return(state, scope, listing, value)
    }

    /// A listing's `throw(error)`, called on `listing`
    /// ([`fs::listing::listing_throw`]).
    async throw(state, _granted: FsGrant; scope, error) for "@fuzdev/gro/fs.ts"
        on FS_LISTING(listing)
    {
        fs::listing::listing_throw(state, scope, listing, error)
    }

    /// A listing's `[Symbol.asyncIterator]()`, which returns its receiver,
    /// whatever it is, as the realm's async iterators' does, reading
    /// nothing of it.
    fn [ASYNC_ITERATOR](state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_LISTING(listing)
    {
        Some(listing)
    }

    /// `dir.read_link(path)`, called on `handle` ([`fs::reads::read_link`]).
    async read_link(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read_link(state, scope, handle, path, errors)
    }

    /// `dir.stat_sync(path, options?)`, called on `handle` ([`fs::reads::stat`]).
    fn stat_sync(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::stat(state, scope, handle, path, options, errors)
    }

    /// `dir.exists_sync(path)`, called on `handle` ([`fs::reads::exists`]).
    fn exists_sync(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::exists(state, scope, handle, path, errors)
    }

    /// `dir.read_text_sync(path)`, called on `handle` ([`fs::reads::read`]).
    fn read_text_sync(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts"
        on FS_READ_DIR(handle) throws FS_ERROR(errors)
    {
        fs::reads::read(state, scope, handle, path, fs::reads::Contents::Text, false, errors)
    }

    /// `dir.dir(path)`, called on `handle`, an `FsDir` ([`fs::dirs::dir`]).
    fn dir(state, _granted: FsGrant; scope, path) for "@fuzdev/gro/fs.ts" on FS_DIR(handle)
        throws FS_ERROR(errors)
    {
        fs::dirs::dir(state, scope, &FS_DIR, handle, path, errors)
    }

    /// `dir.readonly()`, called on `handle` ([`fs::dirs::readonly`]).
    fn readonly(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts" on FS_DIR(handle) {
        fs::dirs::readonly(state, scope, handle)
    }

    /// `dir.write(path, data, options?)` ([`fs::writes::write`]).
    async write(state, _granted: FsGrant; scope, path, data, options) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::write(state, scope, handle, path, data, options, errors)
    }

    /// `dir.open_write(path, options?)` ([`fs::files::open_write`]).
    async open_write(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::files::open_write(state, scope, handle, path, options, errors)
    }

    /// `dir.mkdir(path, options?)` ([`fs::writes::mkdir`]).
    async mkdir(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::mkdir(state, scope, handle, path, options, errors)
    }

    /// `dir.remove(path, options?)` ([`fs::writes::remove`]).
    async remove(state, _granted: FsGrant; scope, path, options) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::remove(state, scope, handle, path, options, errors)
    }

    /// `dir.rename(from, to)` ([`fs::writes::rename`]).
    async rename(state, _granted: FsGrant; scope, from, to) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::rename(state, scope, handle, from, to, errors)
    }

    /// `dir.copy(from, to, options?)` ([`fs::writes::copy`]).
    async copy(state, _granted: FsGrant; scope, from, to, options) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::copy(state, scope, handle, from, to, options, errors)
    }

    /// A temporary directory's `[Symbol.asyncDispose]()`, called on
    /// `handle` ([`fs::dirs::dispose`]).
    async [ASYNC_DISPOSE](state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_TEMP_DIR(handle) throws FS_ERROR(errors)
    {
        fs::dirs::dispose(state, scope, handle, errors)
    }

    /// `dir.set_times(path, times, options?)` ([`fs::writes::set_times`]).
    async set_times(state, _granted: FsGrant; scope, path, times, options)
        for "@fuzdev/gro/fs.ts" on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::set_times(state, scope, handle, path, times, options, errors)
    }

    /// `dir.set_mode(path, mode)` ([`fs::writes::set_mode`]).
    async set_mode(state, _granted: FsGrant; scope, path, mode) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::set_mode(state, scope, handle, path, mode, errors)
    }

    /// `dir.symlink(path, target)` ([`fs::writes::symlink`]).
    async symlink(state, _granted: FsGrant; scope, path, target) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::symlink(state, scope, handle, path, target, errors)
    }

    /// `dir.sync()` ([`fs::writes::sync`]).
    async sync(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_DIR(handle) throws FS_ERROR(errors)
    {
        fs::writes::sync(state, scope, handle, errors)
    }

    /// A read file's `read(buffer)` ([`fs::files::read`]).
    async read(state, _granted: FsGrant; scope, buffer) for "@fuzdev/gro/fs.ts"
        on FS_READ_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::read(state, scope, file, buffer, errors)
    }

    /// A read file's `read_all(options?)` ([`fs::files::read_all`]).
    async read_all(state, _granted: FsGrant; scope, options) for "@fuzdev/gro/fs.ts"
        on FS_READ_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::read_all(state, scope, file, options, errors)
    }

    /// A read file's `stat()` ([`fs::files::stat`]).
    async stat(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_READ_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::stat(state, scope, &FS_READ_FILE, file, errors)
    }

    /// A read file's `close()` ([`fs::files::close`]).
    async close(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_READ_FILE(file)
    {
        fs::files::close(state, scope, &FS_READ_FILE, file)
    }

    /// A read file's `[Symbol.asyncDispose]()`, its `close()`
    /// ([`fs::files::close`]).
    async [ASYNC_DISPOSE](state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_READ_FILE(file)
    {
        fs::files::close(state, scope, &FS_READ_FILE, file)
    }

    /// A written file's `write(data)` ([`fs::files::write`]).
    async write(state, _granted: FsGrant; scope, data) for "@fuzdev/gro/fs.ts"
        on FS_WRITE_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::write(state, scope, file, data, errors)
    }

    /// A written file's `sync()` ([`fs::files::sync`]).
    async sync(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_WRITE_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::sync(state, scope, file, errors)
    }

    /// A written file's `stat()` ([`fs::files::stat`]).
    async stat(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_WRITE_FILE(file) throws FS_ERROR(errors)
    {
        fs::files::stat(state, scope, &FS_WRITE_FILE, file, errors)
    }

    /// A written file's `close()` ([`fs::files::close`]).
    async close(state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_WRITE_FILE(file)
    {
        fs::files::close(state, scope, &FS_WRITE_FILE, file)
    }

    /// A written file's `[Symbol.asyncDispose]()`, its `close()`
    /// ([`fs::files::close`]).
    async [ASYNC_DISPOSE](state, _granted: FsGrant; scope) for "@fuzdev/gro/fs.ts"
        on FS_WRITE_FILE(file)
    {
        fs::files::close(state, scope, &FS_WRITE_FILE, file)
    }
    /// `SpawnError`, the spawn host module's error class, the host's
    /// ([`error_class::exported_class`]), extending the realm's `Error` the
    /// namespace function held.
    value SpawnError(state; scope) for "@fuzdev/gro/spawn_error.ts" class SPAWN_ERROR(family) {
        error_class::exported_class(state, scope, family)
    }

    /// `is_spawn_error(error, kind?)`, whether `error` is a `SpawnError`,
    /// of `kind` when it's given ([`error_class::guard`]).
    fn is_spawn_error(state; scope, error, kind) for "@fuzdev/gro/spawn_error.ts" {
        error_class::guard(scope, &SPAWN_ERROR, error, kind)
    }

    /// `spawn`, the run's root, made of the roots' prototype ([`spawn::root`]).
    value spawn(state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        handle SPAWN(prototype)
    {
        spawn::root(scope, prototype).map(Into::into)
    }

    /// `spawn.program(name, options?)`, called on `handle` ([`spawn::program`]).
    fn program(state, _granted: SpawnGrant; scope, name, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN(handle) throws SPAWN_ERROR(errors)
    {
        spawn::program(state, scope, handle, name, options, spawn::Missing::Throws, errors)
    }

    /// `spawn.find(name, options?)`, called on `handle` ([`spawn::program`]).
    fn find(state, _granted: SpawnGrant; scope, name, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN(handle) throws SPAWN_ERROR(errors)
    {
        spawn::program(state, scope, handle, name, options, spawn::Missing::Null, errors)
    }

    /// `spawn.program_in(dir, name, options?)`, called on `handle`
    /// ([`spawn::program_in`]).
    fn program_in(state, _granted: SpawnGrant; scope, dir, name, options)
        for "@fuzdev/gro/spawn.ts" on SPAWN(handle) throws SPAWN_ERROR(errors), FS_ERROR(fs_errors)
    {
        spawn::program_in(state, scope, spawn::Missing::Throws, handle, dir, name, options, errors, fs_errors)
    }

    /// `spawn.find_in(dir, name, options?)`, called on `handle`
    /// ([`spawn::program_in`]).
    fn find_in(state, _granted: SpawnGrant; scope, dir, name, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN(handle) throws SPAWN_ERROR(errors), FS_ERROR(fs_errors)
    {
        spawn::program_in(state, scope, spawn::Missing::Null, handle, dir, name, options, errors, fs_errors)
    }

    /// `spawn.narrow(names)`, called on `handle` ([`spawn::narrow`]).
    fn narrow(state, _granted: SpawnGrant; scope, names) for "@fuzdev/gro/spawn.ts"
        on SPAWN(handle) throws SPAWN_ERROR(errors)
    {
        spawn::narrow(state, scope, handle, names, errors)
    }

    /// `program.run(args, options?)`, called on `handle`
    /// ([`spawn::launch::call`]).
    later run(state, _granted: SpawnGrant; scope, args, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN_PROGRAM(handle) throws SPAWN_ERROR(errors)
    {
        let capture = spawn::watch::Capture::None;
        spawn::launch::call(state, scope, capture, handle, args, options, errors)
    }

    /// `program.out(args, options?)`, called on `handle`
    /// ([`spawn::launch::call`]).
    later out(state, _granted: SpawnGrant; scope, args, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN_PROGRAM(handle) throws SPAWN_ERROR(errors)
    {
        let capture = spawn::watch::Capture::Text;
        spawn::launch::call(state, scope, capture, handle, args, options, errors)
    }

    /// `program.out_bytes(args, options?)`, called on `handle`
    /// ([`spawn::launch::call`]).
    later out_bytes(state, _granted: SpawnGrant; scope, args, options)
        for "@fuzdev/gro/spawn.ts" on SPAWN_PROGRAM(handle) throws SPAWN_ERROR(errors)
    {
        let capture = spawn::watch::Capture::Bytes;
        spawn::launch::call(state, scope, capture, handle, args, options, errors)
    }

    /// `program.start(args, options?)`, called on `handle`
    /// ([`spawn::start::start`]).
    later start(state, _granted: SpawnGrant; scope, args, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN_PROGRAM(handle) throws SPAWN_ERROR(errors)
    {
        spawn::start::start(state, scope, handle, args, options, errors)
    }

    /// `child.kill(signal?)`, called on `handle` ([`spawn::start::kill`]).
    fn kill(state, _granted: SpawnGrant; scope, [signal]) for "@fuzdev/gro/spawn.ts"
        on SPAWN_CHILD(handle)
    {
        spawn::start::kill(state, scope, handle, signal)
    }

    /// A child's `[Symbol.asyncDispose]()`, called on `handle`
    /// ([`spawn::start::dispose`]).
    later [ASYNC_DISPOSE](state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        on SPAWN_CHILD(handle)
    {
        spawn::start::dispose(state, scope, handle)
    }

    /// `child.net.narrow({hosts})`, called on `handle` ([`net::client::narrow`]).
    fn narrow(state, _granted: SpawnGrant; scope, options) for "@fuzdev/gro/spawn.ts"
        on SPAWN_NET(handle) throws NET_ERROR(errors)
    {
        net::client::narrow(state, scope, &SPAWN_NET, handle, options, errors).map(Into::into)
    }

    /// `child.net.fetch(input, init?)`, by what its handle holds
    /// ([`net::client::fetch`]).
    later fetch(state, _granted: SpawnGrant; scope, input, init) for "@fuzdev/gro/spawn.ts"
        own SPAWN_NET(held) throws NET_ERROR(errors)
    {
        net::client::fetch(state, scope, held, [input, init], errors)
    }

    /// `stdin.write(data)`, called on `handle` ([`spawn::start::write`]).
    later write(state, _granted: SpawnGrant; scope, data) for "@fuzdev/gro/spawn.ts"
        on SPAWN_STDIN(handle)
    {
        spawn::start::write(state, scope, handle, data)
    }

    /// `stdin.close()`, called on `handle` ([`spawn::start::close`]).
    later close(state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        on SPAWN_STDIN(handle)
    {
        spawn::start::close(state, scope, handle)
    }

    /// A child's output stream's `[Symbol.asyncIterator]()`, called on
    /// `stream` ([`spawn::start::iterate`]).
    fn [ASYNC_ITERATOR](state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        on SPAWN_OUTPUT(stream)
    {
        spawn::start::iterate(state, scope, stream)
    }

    /// An output stream's iterator's `next()`, called on `iterator`
    /// ([`spawn::start::next`]).
    later next(state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        on SPAWN_OUTPUT_ITERATOR(iterator)
    {
        spawn::start::next(state, scope, iterator)
    }

    /// An output stream's iterator's `return()`, called on `iterator`
    /// ([`spawn::start::iterator_return`]).
    async return(state, _granted: SpawnGrant; scope) for "@fuzdev/gro/spawn.ts"
        on SPAWN_OUTPUT_ITERATOR(iterator)
    {
        spawn::start::iterator_return(state, scope, iterator)
    }

    /// An output stream's iterator's `throw(error)`, called on `iterator`
    /// ([`spawn::start::iterator_throw`]).
    async throw(state, _granted: SpawnGrant; scope, error) for "@fuzdev/gro/spawn.ts"
        on SPAWN_OUTPUT_ITERATOR(iterator)
    {
        spawn::start::iterator_throw(state, scope, iterator, error)
    }

    /// `net`, its holder's root handle, of every host the run is granted, or of
    /// those of them a package is accepted ([`net::client::root`]).
    value net(state, _granted: NetGrant; scope) for "@fuzdev/gro/net.ts"
        bound holder handle NET(prototype)
    {
        net::client::root(state, scope, prototype, holder).map(Into::into)
    }

    /// `net.narrow({hosts})`, called on `handle` ([`net::client::narrow`]).
    fn narrow(state, _granted: NetGrant; scope, options) for "@fuzdev/gro/net.ts"
        on NET(handle) throws NET_ERROR(errors)
    {
        net::client::narrow(state, scope, &NET, handle, options, errors).map(Into::into)
    }

    /// `net.fetch(input, init?)`, by what its handle holds
    /// ([`net::client::fetch`]).
    later fetch(state, _granted: NetGrant; scope, input, init) for "@fuzdev/gro/net.ts"
        own NET(held) throws NET_ERROR(errors)
    {
        net::client::fetch(state, scope, held, [input, init], errors)
    }

    /// `format_typescript(source, options)` ([`tsv::format`]).
    fn format_typescript(state; scope, source, options) for "@fuzdev/gro/tsv.ts" {
        tsv::format(scope, tsv::Language::TypeScript, source, options)
    }

    /// `format_svelte(source, options)` ([`tsv::format`]).
    fn format_svelte(state; scope, source, options) for "@fuzdev/gro/tsv.ts" {
        tsv::format(scope, tsv::Language::Svelte, source, options)
    }

    /// `format_css(source, options)` ([`tsv::format`]).
    fn format_css(state; scope, source, options) for "@fuzdev/gro/tsv.ts" {
        tsv::format(scope, tsv::Language::Css, source, options)
    }

    /// `parse_imports_typescript(source, options)` ([`tsv::parse_imports`]).
    fn parse_imports_typescript(state; scope, source, options) for "@fuzdev/gro/tsv.ts" {
        tsv::parse_imports(scope, false, source, options)
    }

    /// `parse_imports_svelte(source, options)` ([`tsv::parse_imports`]).
    fn parse_imports_svelte(state; scope, source, options) for "@fuzdev/gro/tsv.ts" {
        tsv::parse_imports(scope, true, source, options)
    }

    /// `create_ignore_stack()`, a new ignore stack ([`tsv::create_ignore_stack`]).
    fn create_ignore_stack(state; scope) for "@fuzdev/gro/tsv.ts" {
        tsv::create_ignore_stack(state, scope)
    }

    /// `stack.push_gitignore(anchor, content)`, called on `stack` ([`tsv::push`]).
    fn push_gitignore(state; scope, anchor, content) for "@fuzdev/gro/tsv.ts"
        on TSV_IGNORE_STACK(stack)
    {
        tsv::push(state, scope, stack, tsv::Layer::Gitignore, anchor, content);
        None
    }

    /// `stack.pop_gitignore()`, called on `stack` ([`tsv::pop`]).
    fn pop_gitignore(state; scope) for "@fuzdev/gro/tsv.ts" on TSV_IGNORE_STACK(stack) {
        tsv::pop(state, scope, stack, tsv::Layers::Gitignore);
        None
    }

    /// `stack.push_formatignore(anchor, content)`, called on `stack` ([`tsv::push`]).
    fn push_formatignore(state; scope, anchor, content) for "@fuzdev/gro/tsv.ts"
        on TSV_IGNORE_STACK(stack)
    {
        tsv::push(state, scope, stack, tsv::Layer::Formatignore, anchor, content);
        None
    }

    /// `stack.push_prettierignore(anchor, content)`, called on `stack` ([`tsv::push`]).
    fn push_prettierignore(state; scope, anchor, content) for "@fuzdev/gro/tsv.ts"
        on TSV_IGNORE_STACK(stack)
    {
        tsv::push(state, scope, stack, tsv::Layer::Prettierignore, anchor, content);
        None
    }

    /// `stack.pop_override()`, called on `stack` ([`tsv::pop`]).
    fn pop_override(state; scope) for "@fuzdev/gro/tsv.ts" on TSV_IGNORE_STACK(stack) {
        tsv::pop(state, scope, stack, tsv::Layers::Override);
        None
    }

    /// `stack.is_ignored(path, is_dir)`, called on `stack` ([`tsv::is_ignored`]).
    fn is_ignored(state; scope, path, is_dir) for "@fuzdev/gro/tsv.ts" on TSV_IGNORE_STACK(stack) {
        tsv::is_ignored(state, scope, stack, path, is_dir)
    }

    /// `StdioError`, the stdio host modules' error class, the host's
    /// ([`error_class::exported_class`]), extending the realm's `Error` the
    /// namespace function held.
    value StdioError(state; scope) for "@fuzdev/gro/stdio_error.ts" class STDIO_ERROR(family) {
        error_class::exported_class(state, scope, family)
    }

    /// `is_stdio_error(error, kind?)`, whether `error` is a `StdioError`,
    /// of `kind` when it's given ([`error_class::guard`]).
    fn is_stdio_error(state; scope, error, kind) for "@fuzdev/gro/stdio_error.ts" {
        error_class::guard(scope, &STDIO_ERROR, error, kind)
    }

    /// `watch`, the root: the record of its one function.
    value watch(state; scope) for "@fuzdev/gro/watch.ts" handle WATCH(root) {
        Some(root.into())
    }

    /// `watch.dir(dir, options?)` ([`fs::watch::dir`]).
    async dir(state; scope, dir, options) for "@fuzdev/gro/watch.ts" on WATCH
        throws FS_ERROR(errors)
    {
        fs::watch::dir(state, scope, dir, options, errors)
    }

    /// A watcher's `close()`, called on `watcher` ([`fs::watch::close`]).
    later close(state; scope) for "@fuzdev/gro/watch.ts" on WATCHER(watcher) {
        fs::watch::close(state, scope, watcher)
    }

    /// A watcher's `[Symbol.asyncIterator]()`, called on `watcher`
    /// ([`fs::watch::iterate`]).
    fn [ASYNC_ITERATOR](state; scope) for "@fuzdev/gro/watch.ts" on WATCHER(watcher) {
        fs::watch::iterate(state, scope, watcher)
    }

    /// A watcher's `[Symbol.asyncDispose]()`, called on `watcher`
    /// ([`fs::watch::close`]).
    later [ASYNC_DISPOSE](state; scope) for "@fuzdev/gro/watch.ts" on WATCHER(watcher) {
        fs::watch::close(state, scope, watcher)
    }

    /// A watcher's iterator's `next()`, called on `iterator` ([`fs::watch::next`]).
    later next(state; scope) for "@fuzdev/gro/watch.ts" on WATCH_ITERATOR(iterator)
        throws FS_ERROR(errors)
    {
        fs::watch::next(state, scope, iterator, errors)
    }

    /// A watcher's iterator's `return()`, called on `iterator`
    /// ([`fs::watch::iterator_return`]).
    later return(state; scope) for "@fuzdev/gro/watch.ts" on WATCH_ITERATOR(iterator) {
        fs::watch::iterator_return(state, scope, iterator)
    }

    /// `stdin`, the handle of the process's standard input ([`stdin::input`]).
    value stdin(state, _granted: StdinGrant; scope) for "@fuzdev/gro/stdin.ts"
        handle STDIN(prototype)
    {
        stdin::input(scope, prototype)
    }

    /// `stdin[Symbol.asyncIterator]()`, called on `handle` ([`stdin::iterate`]).
    fn [ASYNC_ITERATOR](state, _granted: StdinGrant; scope) for "@fuzdev/gro/stdin.ts"
        on STDIN(handle)
    {
        stdin::iterate(state, scope, handle)
    }

    /// Stdin's iterator's `next()`, called on `iterator` ([`stdin::next`]).
    later next(state, _granted: StdinGrant; scope) for "@fuzdev/gro/stdin.ts"
        on STDIN_ITERATOR(iterator) throws STDIO_ERROR(errors)
    {
        stdin::next(state, scope, iterator, errors)
    }

    /// Stdin's iterator's `return()`, called on `iterator`
    /// ([`stdin::iterator_return`]).
    later return(state, _granted: StdinGrant; scope) for "@fuzdev/gro/stdin.ts"
        on STDIN_ITERATOR(iterator)
    {
        stdin::iterator_return(state, scope, iterator)
    }

    /// `stdout`, the handle of the process's standard output
    /// ([`stdio::output`]).
    value stdout(state, _granted: StdoutGrant; scope) for "@fuzdev/gro/stdout.ts"
        handle STDOUT(prototype)
    {
        stdio::output(scope, &STDOUT, prototype, stdio::Stream::Stdout)
    }

    /// `stdout.write(data)`, called on `handle` ([`stdio::write`]).
    async write(state, _granted: StdoutGrant; scope, data) for "@fuzdev/gro/stdout.ts"
        on STDOUT(handle) throws STDIO_ERROR(errors)
    {
        stdio::write(state, scope, stdio::Stream::Stdout, &STDOUT, handle, data, errors)
    }

    /// `stderr`, the handle of the process's standard error
    /// ([`stdio::output`]).
    value stderr(state, _granted: StderrGrant; scope) for "@fuzdev/gro/stderr.ts"
        handle STDERR(prototype)
    {
        stdio::output(scope, &STDERR, prototype, stdio::Stream::Stderr)
    }

    /// `stderr.write(data)`, called on `handle` ([`stdio::write`]).
    async write(state, _granted: StderrGrant; scope, data) for "@fuzdev/gro/stderr.ts"
        on STDERR(handle) throws STDIO_ERROR(errors)
    {
        stdio::write(state, scope, stdio::Stream::Stderr, &STDERR, handle, data, errors)
    }

    /// `NetError`, the net host module's error class, the host's
    /// ([`error_class::exported_class`]), extending the realm's `Error` the
    /// namespace function held.
    value NetError(state; scope) for "@fuzdev/gro/net_error.ts" class NET_ERROR(family) {
        error_class::exported_class(state, scope, family)
    }

    /// `is_net_error(error, kind?)`, whether `error` is a `NetError`, of
    /// `kind` when it's given ([`error_class::guard`]).
    fn is_net_error(state; scope, error, kind) for "@fuzdev/gro/net_error.ts" {
        error_class::guard(scope, &NET_ERROR, error, kind)
    }
}
