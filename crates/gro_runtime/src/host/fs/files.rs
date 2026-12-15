//! Open files: `open_read` on an `FsReadDir` gives an `FsReadFile`, and
//! `open_write` on an `FsDir` an `FsWriteFile`, each a handle holding one
//! open descriptor of a regular file, the only handles of the module that
//! hold one.
//!
//! An open is judged as the whole-file op it stands for: `open_read` as a
//! read of its path, `open_write` as a write that may make it, each
//! checked against its handle's scope before anything is looked up and
//! refused `not_granted` beyond it, and resolved beneath the handle as
//! `read` and `write` resolve theirs, a final symlink followed beneath
//! unless `follow: false` refuses it. What it opens is a regular file, or
//! refused as those ops refuse anything else. After the open, the file's
//! methods decide from the handle alone: its descriptor reads or writes the
//! file it opened, wherever its names go, and no grant is judged again.
//!
//! A file's descriptor is held in a [`NativeTable`] of the run's
//! ([`OpenFiles`]), which its handle's state names. `close()` and
//! `[Symbol.asyncDispose]()` close it, and a later `close()` does nothing;
//! a handle collected while open has it closed then, a backstop, never a
//! way to rely on. Every method but `close` on a closed file is `io_error`
//! about its path.
//!
//! Reads and writes are sequential, from where the descriptor is: `read`
//! fills what it can of a caller's buffer in one read of the kernel's, `0`
//! at the end, and `read_all` reads the rest, held within `max_bytes`;
//! `write` writes all of its bytes, at the end of a file opened to append.
//! Each makes its call inline, as every op of the module does.

use std::cell::OnceCell;
use std::fs::File;
use std::io::Write as _;
use std::rc::Rc;

use deno_core::{OpState, v8};
use gro_sys::beneath::{Create, Links, OpenAs, READ_LIMIT, Reading};
use gro_v8::{Unfillable, read_into_view};

use super::reads::{file_info, read_bytes, to_bytes};
use super::writes::{FILE_MODE, create_mode, data_bytes};
use super::{
    Access, Failure, FsErrorKind, Op, Resolve, finish, finish_write, kind_of, read_follow,
    read_option, run_state, sys,
};
use crate::host::error_class::DeclaredFamily;
use crate::host::handle::{
    self, FS_DIR, FS_READ_DIR, FS_READ_FILE, FS_WRITE_FILE, HandleKind, NativeTable,
};
use crate::host::native;

/// What a file's method called on anything but a file of its kind throws.
const NOT_A_FILE: &str = "a file's methods are called on a file of their kind, which \
                          `open_read` or `open_write` returned, not another object";

/// What `open_write`'s `create` is when it's none of what it may be.
const NOT_A_CREATE: &str = "fs open_write's create is a boolean or 'new'";

/// What `read_all`'s `max_bytes` is when it's no whole number in range.
const NOT_A_MAX: &str = "fs read_all's max_bytes is an integer from 0 to 2 ** 31 - 1";

/// What `read` is given when it's no `Uint8Array`.
const NOT_A_BUFFER: &str = "fs read takes a Uint8Array to read into";

/// The run's open files, by the number each handle's state holds: the
/// table joins when the run opens its first.
#[derive(Default)]
pub struct OpenFiles(OnceCell<Rc<NativeTable<OpenFile>>>);

impl std::fmt::Debug for OpenFiles {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("OpenFiles")
    }
}

/// An open file, as its handle names it.
pub struct OpenFile {
    /// Its descriptor, none once closed; counted, so a method holds it
    /// with no borrow of the table while it calls into V8, and a close
    /// meanwhile closes it once that method lets go.
    file: Option<Rc<File>>,
    /// The absolute path it was opened by, which its errors name.
    path: String,
}

/// `open_read(path, options?)` called on `receiver`: the regular file at
/// `path`, opened to read, as an `FsReadFile`; a final symlink followed
/// beneath the handle unless `options.follow` is `false`, which refuses it.
pub fn open_read<'s>(
    state: &OpState,
    scope: &mut v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let op = Op::new(state, scope, &FS_READ_DIR, receiver)?;
        let end = op.path(scope, path, Access::Read)?;
        let links = links_of(read_follow(scope, options)?);
        op.check(Access::Read, &[&end], false)?;
        let (fd, dir, rel) = op.call(&end)?;
        let file = sys::open_file(fd, dir, rel, OpenAs::Read, links)
            .map_err(|error| op.failure(&end, error))?;
        let target = end.target;
        drop(op);
        make(state, scope, &FS_READ_FILE, file, target)
    })();
    finish(state, scope, Some(errors), result)
}

/// `open_write(path, options?)` called on `receiver`: the regular file at
/// `path`, opened to write, as an `FsWriteFile`. `options.create` is
/// `true` (or missing) to make it when missing, `false` to open only one
/// there, or `'new'` to make it only, `already_exists` for any entry there;
/// one made gets `options.mode` ([`create_mode`]). It's emptied as it
/// opens, unless `options.append`, which lands each write at its end. A
/// final symlink is followed beneath the handle unless `options.follow` is
/// `false`, which refuses it, as `'new'` never follows one.
pub fn open_write<'s>(
    state: &OpState,
    scope: &mut v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        written.push((end.target.clone(), Resolve::Whole));
        let create = read_create(scope, options)?;
        let append = super::read_flag(scope, options, "append")?;
        let mode = create_mode(scope, options, FILE_MODE, "open_write")?;
        let links = links_of(read_follow(scope, options)?);
        let created = (create != Create::Never).then_some(&end);
        op.check_creating(Access::Write, &[&end], false, created)?;
        let (fd, dir, rel) = op.call(&end)?;
        let how = OpenAs::Write {
            create,
            append,
            mode,
        };
        let file =
            sys::open_file(fd, dir, rel, how, links).map_err(|error| op.failure(&end, error))?;
        let target = end.target;
        drop(op);
        make(state, scope, &FS_WRITE_FILE, file, target)
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// How an open treats the symlinks on its path, by its `follow`: a final
/// one followed beneath the handle, or refused.
const fn links_of(follow: bool) -> Links {
    if follow {
        Links::Beneath
    } else {
        Links::NotFinal
    }
}

/// `options.create` as an open makes its file: `true`, missing, or
/// `undefined` to make it when missing, `false` never, `'new'` only; else
/// a `TypeError`, never converted.
fn read_create(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
) -> Result<Create, Failure> {
    let Some(create) =
        read_option(scope, options, "create")?.filter(|create| !create.is_undefined())
    else {
        return Ok(Create::IfMissing);
    };
    if create.is_true() {
        return Ok(Create::IfMissing);
    }
    if create.is_false() {
        return Ok(Create::Never);
    }
    if create.is_string() && create.to_rust_string_lossy(scope) == "new" {
        return Ok(Create::New);
    }
    Err(Failure::Type(NOT_A_CREATE.to_owned()))
}

/// A handle of `kind` of the prototype the run made for it, holding `path`
/// as its own `path`, whose state names `file` in the run's table.
fn make<'s>(
    state: &OpState,
    scope: &mut v8::PinScope<'s, '_>,
    kind: &'static HandleKind,
    file: File,
    path: String,
) -> Result<v8::Local<'s, v8::Value>, Failure> {
    let files = Rc::clone(run_state(state)?.files.0.get_or_init(Rc::default));
    let prototype = native::prototype(state, scope, kind).ok_or_else(|| {
        Failure::Plain(format!("the fs namespace made no {} prototype", kind.brand))
    })?;
    let own = super::string(scope, &path).ok_or(Failure::Thrown)?;
    let value = OpenFile {
        file: Some(Rc::new(file)),
        path,
    };
    files
        .make(scope, kind, prototype, value, &[own.into()])
        .map(Into::into)
        .ok_or(Failure::Thrown)
}

/// The open file `receiver` is, of `kind`: its descriptor and its path; a
/// `TypeError` when it's no such file, and `io_error` about its path once
/// it's closed.
fn held_file(
    state: &OpState,
    scope: &v8::PinScope<'_, '_>,
    kind: &HandleKind,
    receiver: v8::Local<'_, v8::Value>,
) -> Result<(Rc<File>, String), Failure> {
    let id = handle::read_number(scope, kind, receiver)
        .ok_or_else(|| Failure::Type(NOT_A_FILE.to_owned()))?;
    let held = run_state(state)?
        .files
        .0
        .get()
        .and_then(|files| files.with(id, |open| (open.file.clone(), open.path.clone())));
    match held {
        Some((Some(file), path)) => Ok((file, path)),
        Some((None, path)) => Err(Failure::Fs {
            kind: FsErrorKind::IoError,
            path: path.clone(),
            cause: Some(format!("{path} is closed")),
        }),
        None => Err(Failure::Plain(NOT_A_FILE.to_owned())),
    }
}

/// An `FsError` of the kind `error` is, about `path`, its cause the OS's.
fn failure_of(path: &str, error: &std::io::Error) -> Failure {
    Failure::of(kind_of(error), path, error)
}

/// `file.read(buffer)` called on `receiver`: reads into `buffer`, a
/// `Uint8Array`, from where the file is, by one read of the kernel's, and
/// resolves with how many bytes it read, `0` at the file's end or for an
/// empty buffer. A view of a detached, shared, or resizable buffer is a
/// `TypeError`, as anything but a `Uint8Array` is, the receiver checked
/// first.
pub fn read<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    buffer: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let (file, path) = held_file(state, scope, &FS_READ_FILE, receiver)?;
        let view = v8::Local::<v8::Uint8Array>::try_from(buffer)
            .map_err(|_| Failure::Type(NOT_A_BUFFER.to_owned()))?;
        let read = read_into_view(scope, view, &file)
            .map_err(|unfillable| Failure::Type(unfillable_text(unfillable).to_owned()))?
            .map_err(|error| failure_of(&path, &error))?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "at most a buffer's length, below 2 ** 53"
        )]
        let read = read as f64;
        Ok(v8::Number::new(scope, read).into())
    })();
    finish(state, scope, Some(errors), result)
}

/// What `read` throws for a buffer it can't fill.
const fn unfillable_text(unfillable: Unfillable) -> &'static str {
    match unfillable {
        Unfillable::Detached => "fs can't read into a view of a detached buffer",
        Unfillable::Shared => "fs can't read into a view of a SharedArrayBuffer",
        Unfillable::Resizable => "fs can't read into a view of a resizable buffer",
    }
}

/// `file.read_all(options?)` called on `receiver`: the rest of the file,
/// from where it is to its end, as a `Uint8Array` of a buffer of its own,
/// read within `options.max_bytes`, an integer from `0` to `2 ** 31 - 1`,
/// that by default: a file that reports more past where it is is
/// `io_error` before a byte is read, and so is one that grows past it as
/// it's read.
pub fn read_all<'s>(
    state: &OpState,
    scope: &mut v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let (file, path) = held_file(state, scope, &FS_READ_FILE, receiver)?;
        let limit = read_max_bytes(scope, options)?;
        let failed = |error: std::io::Error| failure_of(&path, &error);
        let duplicate = file.try_clone().map_err(failed)?;
        let reading = Reading::from_here(duplicate, limit).map_err(failed)?;
        let bytes = read_bytes(scope, reading).map_err(failed)?;
        to_bytes(scope, bytes)
    })();
    finish(state, scope, Some(errors), result)
}

/// `options.max_bytes` as the most `read_all` reads: [`READ_LIMIT`] when
/// it's missing or `undefined`, else an integer from `0` to it, anything
/// else a `TypeError`, never converted.
fn read_max_bytes(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
) -> Result<u64, Failure> {
    let Some(max) = read_option(scope, options, "max_bytes")?.filter(|max| !max.is_undefined())
    else {
        return Ok(READ_LIMIT);
    };
    #[expect(clippy::cast_precision_loss, reason = "2 ** 31 - 1 is exact")]
    let limit = READ_LIMIT as f64;
    v8::Local::<v8::Number>::try_from(max)
        .ok()
        .map(|number| number.value())
        .filter(|max| max.fract() == 0.0 && (0.0..=limit).contains(max))
        .map(|max| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "an integer from 0 to 2 ** 31 - 1, checked"
            )]
            let max = max as u64;
            max
        })
        .ok_or_else(|| Failure::Type(NOT_A_MAX.to_owned()))
}

/// `file.stat()` called on `receiver`, a file of `kind`: what the open
/// file is now, read from its descriptor, as `stat` reports an entry, so
/// it's the file opened, wherever its names have gone.
pub fn stat<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    kind: &HandleKind,
    receiver: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let (file, path) = held_file(state, scope, kind, receiver)?;
        let info = sys::stat_file(&file).map_err(|error| failure_of(&path, &error))?;
        file_info(scope, &info).ok_or(Failure::Thrown)
    })();
    finish(state, scope, Some(errors), result)
}

/// `file.write(data)` called on `receiver`: writes all of `data`, a string
/// as UTF-8 or a `Uint8Array`'s bytes ([`data_bytes`]), where the file is,
/// or at its end when opened to append. A write the disk has no room for
/// is `no_space`, and a write that fails partway may leave part written.
pub fn write<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    data: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let (file, path) = held_file(state, scope, &FS_WRITE_FILE, receiver)?;
        let bytes = data_bytes(scope, data)?;
        (&*file)
            .write_all(&bytes)
            .map_err(|error| failure_of(&path, &error))?;
        Ok(v8::undefined(scope).into())
    })();
    finish(state, scope, Some(errors), result)
}

/// `file.sync()` called on `receiver`: flushes what was written to the
/// file, and its metadata, to storage (`fsync`), so it outlasts a crash.
pub fn sync<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let (file, path) = held_file(state, scope, &FS_WRITE_FILE, receiver)?;
        file.sync_all().map_err(|error| failure_of(&path, &error))?;
        Ok(v8::undefined(scope).into())
    })();
    finish(state, scope, Some(errors), result)
}

/// `file.close()` and `file[Symbol.asyncDispose]()` called on `receiver`,
/// a file of `kind`: closes its descriptor, once no method still holds it;
/// a file closed already is left as it is. A `TypeError` when the receiver
/// is no such file.
pub fn close<'s>(
    state: &OpState,
    scope: &v8::PinScope<'s, '_>,
    kind: &HandleKind,
    receiver: v8::Local<'s, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let id = handle::read_number(scope, kind, receiver)
            .ok_or_else(|| Failure::Type(NOT_A_FILE.to_owned()))?;
        let closed = run_state(state)?
            .files
            .0
            .get()
            .and_then(|files| files.with(id, |open| open.file.take()));
        // dropped once the table's borrow ended
        drop(closed);
        Ok(v8::undefined(scope).into())
    })();
    finish(state, scope, None, result)
}
