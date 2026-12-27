//! The ops of an `FsDir` that change the tree: `write`, `mkdir`, `remove`,
//! `rename`, `copy`, `set_times`, `set_mode`, and `symlink`, each a write;
//! and `sync`, which flushes the handle's directory to storage, and so
//! takes only the handle's read ([`sync`]). Each checks its paths as the
//! Node module checks them, then its other arguments, read as data
//! ([`read_option`]), then that the handle may do it: `copy`, which reads
//! its `from`, is refused `not_granted` naming `from` when the handle
//! doesn't read, before the write is judged, as the op would read it first;
//! and an op the handle may not write is refused naming the first path it
//! writes; each recorded as it's thrown with what would let it through
//! ([`Op::check`]).
//!
//! `write` takes a string, written as UTF-8 with each lone surrogate a
//! U+FFFD, as Node writes one, or a `Uint8Array`, a `TypeError` otherwise,
//! and for a view of a detached buffer, before its target is opened, as the
//! Node module's, where Node's own `writeFile` empties the file and writes
//! nothing; the bytes are copied out of V8's heap before the call, which
//! owns them, so a write's bytes are in memory twice while it runs. It
//! opens its target beneath the handle without waiting, a final symlink
//! refused unless `follow`, which follows it beneath, and refuses anything
//! but a regular file by the opened descriptor before a byte is written ([`sys::write`]): a directory
//! is `is_a_directory`, and a FIFO or a device `io_error`, where the Node
//! module's write would wait on a FIFO or write to a device. The file is
//! emptied as it opens, before the write, so a write that fails can leave
//! it empty or short, as Node's `writeFile` can. With `atomic` it neither
//! follows a final symlink, refusing one, nor empties the file: a fresh
//! file beside it is renamed over it ([`sys::write_atomic`]).
//!
//! `copy` opens both ends the same way, a final symlink at `from` followed
//! beneath and one at `to` only with `follow`, and copies a regular file only, a FIFO or a device refused
//! `io_error` where Node's would wait or read one; with `recursive`, a tree
//! is copied entry by entry, each beneath its own directory's descriptor,
//! no symlink followed, and a symlink copied as the link ([`sys::copy`]).
//! What it makes gets its source's permission bits less the setuid,
//! setgid, and sticky bits, as `write`'s mode does. `set_mode` and
//! `set_times` act on the entry a final symlink leads to beneath the
//! handle, opened as a path, never a path the kernel resolves again, and
//! `set_times` with `follow: false` on the link itself; `symlink` stores
//! its target as given and never resolves it.
//!
//! The handle's own directory can't be removed or renamed, either end of a
//! rename, an `io_error` as the Node module's; and nor can any root's
//! directory, or an entry that holds one ([`Held`]): `remove` and `rename`
//! refuse it `io_error`, before anything is removed or moved, whatever the
//! run grants, so a refused one needs no grant. A rename that would move
//! an entry where the deepest entry of the handle's holder's view holding
//! it grants what the source's doesn't, a write-only root's file into a
//! root the run reads, is refused too. A copy takes neither half of the rule. It never
//! removes or replaces a directory, so a root's stays where it is, and
//! what it writes into one is a write the handle's scope judges. And it's
//! a read and a write through one handle, which must do both: where the
//! deepest root holding `from` lends it its scope, that root grants the
//! handle's whole scope, read and write, so no destination grants more, and
//! a handle that only writes, the one the rule holds a rename to, is
//! refused the copy's read. A recursive `remove` empties a directory entry
//! by entry, each beneath its own directory's descriptor, no symlink
//! followed ([`gro_sys::beneath::Last::remove_tree`]), and names no entry
//! inside it in its error, as `copy` names none.
//!
//! `set_mode` on a root's own directory, or on a symlink leading to one
//! beneath the handle, changes that directory's bits and nothing of the
//! table: the root's descriptor stays the directory, and the rule, which
//! keeps a directory where it is, has nothing to refuse; a handle reaches
//! a root's directory only beneath a root holding it, whose write the
//! handle's is and the inner root's scope joins. A mode that takes the
//! process's own access away fails later ops beneath it
//! `permission_denied`, as on Node.

use std::time::Duration;

use gro_sys::beneath::{Create, Links};

use super::roots::{Held, MoveRefusal, RenameEnd};
use super::{
    Access, End, Failure, FsErrorKind, Op, Resolve, finish, finish_attributes, finish_write,
    gains_scope_failure, holds_a_root_failure, integer_in, is_missing, read_flag, read_follow,
    read_integer, read_option, sys,
};
use crate::host::copied::{TextFault, bytes_of, nul_free_of, utf8_of};
use crate::host::error_class::DeclaredFamily;
use crate::host::handle::FS_DIR;
use crate::host::is_detached;
use crate::host::string;
use crate::runtime_state::RunState;

/// The permission bits a file `write` or `open_write` makes gets when its
/// options name none, less the process's umask, as Node's `writeFile`
/// makes one.
pub(super) const FILE_MODE: u32 = 0o666;

impl End {
    /// Whether it's the handle's own directory.
    const fn is_own(&self) -> bool {
        self.lexical.segments.is_empty()
    }

    /// `io_error` about it, the handle's own directory, which an op can't
    /// do what `verb` says to, as the Node module refuses it.
    fn own_refused(&self, verb: &str) -> Failure {
        Failure::Fs {
            kind: FsErrorKind::IoError,
            path: self.target.clone(),
            cause: Some(format!(
                "the handle's own directory can't be {verb}: {}",
                self.target
            )),
        }
    }
}

impl Op<'_> {
    /// The roots beneath the handle's directory, which a rename or a remove
    /// checks its ends against, or none when none is.
    fn held(&self) -> Option<Held> {
        Held::of(&self.table, self.view(), &self.handle_path)
    }
}

/// `write(path, data, options?)` called on `receiver`: writes `data`, a
/// string or a `Uint8Array`, to the file at `path`, replacing what it held,
/// or made with `options.mode` masked to `0o777`, `0o666` by default;
/// with `create_new`, only made, `'created'`, or `'exists'` when an entry
/// was already there; with `atomic`, which `create_new` refuses as a
/// `TypeError`, replaced whole by a fresh file renamed over it
/// ([`sys::write_atomic`]). A final symlink is refused unless
/// `options.follow`, which neither `create_new` nor `atomic` heeds.
pub fn write<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    data: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        let data = write_data(scope, data)?;
        let create_new = read_flag(scope, options, "create_new")?;
        let atomic = read_flag(scope, options, "atomic")?;
        // an atomic write makes its fresh file in the entry's directory,
        // which the kernel checks, where a write opens the entry
        let how = if atomic {
            Resolve::Parent
        } else {
            Resolve::Whole
        };
        written.push((end.target.clone(), how));
        if create_new && atomic {
            return Err(Failure::Type(
                "fs write takes create_new or atomic, not both".to_owned(),
            ));
        }
        let given = given_mode(scope, options, "write")?;
        let follow = read_follow(scope, options, false)?;
        op.check_creating(Access::Write, &[&end], false, Some(&end))?;
        let bytes = data.copied(scope, &end.target)?;
        let (fd, dir, rel) = op.call(&end)?;
        if atomic {
            sys::write_atomic(fd, dir, rel, bytes, given)
                .map_err(|error| op.failure(&end, error))?;
            return Ok(v8::undefined(scope).into());
        }
        let mode = given.unwrap_or(FILE_MODE);
        let create = if create_new {
            Create::New
        } else {
            Create::IfMissing
        };
        // `O_EXCL` follows no symlink either way
        let links = if follow || create_new {
            Links::Beneath
        } else {
            Links::NotFinal
        };
        let written = sys::write(fd, dir, rel, bytes, create, mode, links);
        let answer = match written {
            Ok(()) if create_new => "created",
            Ok(()) => return Ok(v8::undefined(scope).into()),
            Err(sys::OpError::Target(error))
                if create_new && error.raw_os_error() == Some(libc::EEXIST) =>
            {
                "exists"
            }
            Err(error) => return Err(op.failure(&end, error)),
        };
        string(scope, answer).map(Into::into).ok_or(Failure::Thrown)
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// What a write writes, checked, not yet copied: reading the options
/// between runs none of the program's code ([`read_option`]), so a view the
/// check passed is as it was when it's copied.
#[derive(Clone, Copy)]
pub(super) enum WriteData<'s> {
    /// A string, written as UTF-8.
    Text(v8::Local<'s, v8::String>),
    /// A `Uint8Array`, of no detached buffer.
    Bytes(v8::Local<'s, v8::Uint8Array>),
}

impl WriteData<'_> {
    /// The bytes to write to `path`, copied, so the write owns them: a
    /// string's UTF-8, each lone surrogate a U+FFFD, or the view's.
    ///
    /// A copy that can't be allocated fails as the Node module's does: a
    /// string's as `io_error` about `path`, Node's own message its cause,
    /// and a view's as a `RangeError`. A write copies before it opens its
    /// file, as Node does, so the file is as it was.
    pub(super) fn copied(
        self,
        scope: &v8::PinScope<'_, '_>,
        path: &str,
    ) -> Result<Vec<u8>, Failure> {
        match self {
            Self::Text(text) => utf8_of(scope, text).map_err(|unallocated| Failure::Fs {
                kind: FsErrorKind::IoError,
                path: path.to_owned(),
                cause: Some(unallocated.message().to_owned()),
            }),
            Self::Bytes(view) => Ok(bytes_of(view)?),
        }
    }
}

/// `data` as what `write` writes, a string or a `Uint8Array`; a `TypeError`
/// for a view of a detached buffer, before anything is opened or truncated,
/// and for anything else, read without running any of its code.
pub(super) fn write_data<'s>(
    scope: &v8::PinScope<'s, '_>,
    data: v8::Local<'s, v8::Value>,
) -> Result<WriteData<'s>, Failure> {
    if let Ok(text) = v8::Local::<v8::String>::try_from(data) {
        return Ok(WriteData::Text(text));
    }
    if let Ok(view) = v8::Local::<v8::Uint8Array>::try_from(data) {
        if is_detached(scope, view) {
            return Err(Failure::Type(
                "fs can't write a view of a detached buffer".to_owned(),
            ));
        }
        return Ok(WriteData::Bytes(view));
    }
    Err(Failure::Type(
        "fs write data is a string or a Uint8Array".to_owned(),
    ))
}

/// The permission bits `options.mode` gives what `op`, `write`,
/// `open_write`, or `mkdir`, makes, as the Node module's `to_create_mode` checks them:
/// `default` when it's missing or `undefined`, else an integer from `0`
/// to `0o7777`, masked to `0o777`, so neither asks for a setuid, setgid,
/// or sticky bit; anything else a `TypeError`, a `Number` object among
/// them, never converted, so no code of a caller's runs.
pub(super) fn create_mode(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
    default: u32,
    op: &str,
) -> Result<u32, Failure> {
    Ok(given_mode(scope, options, op)?.unwrap_or(default))
}

/// `options.mode` as [`create_mode`] reads it, `None` where it's missing or
/// `undefined`, for an op that tells a mode given from its default.
fn given_mode(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
    op: &str,
) -> Result<Option<u32>, Failure> {
    let mode = read_integer(scope, options, "mode", 0o7777, || {
        format!("fs {op} modes are integers from 0 to 0o7777")
    })?;
    Ok(mode.map(|mode| mode & 0o777))
}

/// `mkdir(path, options?)` called on `receiver`: makes the directory at
/// `path`, and with `recursive` each directory missing on the way, each
/// with `options.mode` ([`create_mode`]), a directory already there
/// keeping its own. An
/// entry already there is judged as Node judges it ([`sys::mkdir`]): a
/// final symlink is followed beneath the handle, and a failure to resolve
/// it, but for nothing there, is the call's (`io_error` for a loop,
/// `not_a_directory` through a file); a directory passes with `recursive`
/// or `exists_ok`; a dangling symlink with `recursive` is `not_found`, a
/// file named with a trailing `/` with `exists_ok` `not_a_directory`;
/// anything else is `already_exists`. The handle's own directory is one
/// that's there.
pub fn mkdir<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        written.push((end.target.clone(), Resolve::Parent));
        let recursive = read_flag(scope, options, "recursive")?;
        let exists_ok = read_flag(scope, options, "exists_ok")?;
        let mode = create_mode(scope, options, sys::DIR_MODE, "mkdir")?;
        op.check_creating(Access::Write, &[&end], false, Some(&end))?;
        let (fd, dir, rel) = op.call(&end)?;
        sys::mkdir(fd, dir, rel, recursive, exists_ok, mode)
            .map_err(|error| op.failure(&end, error))?;
        Ok(v8::undefined(scope).into())
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// `remove(path, options?)` called on `receiver`: removes the entry at
/// `path`, a final symlink, never its target, and a directory only when
/// it's empty, or with `recursive`, with everything in it; with
/// `missing_ok`, nothing there is no failure. The handle's own directory,
/// a root's, and one holding a root's are refused `io_error`.
pub fn remove<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        written.push((end.target.clone(), Resolve::Parent));
        let recursive = read_flag(scope, options, "recursive")?;
        let missing_ok = read_flag(scope, options, "missing_ok")?;
        if end.is_own() {
            return Err(end.own_refused("removed"));
        }
        op.check(Access::Write, &[&end], true)?;
        let (fd, dir, rel) = op.call(&end)?;
        let removed = sys::remove(
            fd,
            op.root().handle_base().to_owned(),
            dir,
            op.handle_path.clone(),
            rel,
            recursive,
            op.held(),
        );
        match removed {
            Ok(()) => {}
            Err(error) if missing_ok && is_missing(&error) => {}
            Err(error) => return Err(op.failure(&end, error)),
        }
        Ok(v8::undefined(scope).into())
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// `rename(from, to)` called on `receiver`: moves the entry at `from` to
/// `to`, replacing what's there as the kernel does, a symlink moved, never
/// its target. The handle's own directory at either end, a root's
/// directory or one holding a root's at either end, and a move into a
/// root that grants what the source's doesn't are refused `io_error`; a
/// failure is named as the Node module names it ([`sys::rename`]), its
/// cause naming both ends (`Op::failure_between`), and the kernel's
/// refusal to move between two directories (`EXDEV`) is `io_error`.
pub fn rename<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    from: v8::Local<'s, v8::Value>,
    to: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let (source, destination) = op.paths(scope, from, Access::Write, to)?;
        written.extend([
            (destination.target.clone(), Resolve::Parent),
            (source.target.clone(), Resolve::Parent),
        ]);
        if source.is_own() {
            return Err(source.own_refused("renamed"));
        }
        if destination.is_own() {
            return Err(destination.own_refused("replaced"));
        }
        op.check_creating(
            Access::Write,
            &[&source, &destination],
            true,
            Some(&destination),
        )?;
        let (fd, dir, source_rel) = op.call(&source)?;
        let renamed = sys::rename(
            fd,
            op.root().handle_base().to_owned(),
            dir,
            op.handle_path.clone(),
            source_rel,
            destination.lexical.rel(),
            op.held(),
        );
        let at = |end: RenameEnd| match end {
            RenameEnd::From => &source,
            RenameEnd::To => &destination,
        };
        renamed.map_err(|error| match error {
            sys::RenameError::Handle(error) => {
                op.failure_between(&source, sys::OpError::Handle(error), &source, &destination)
            }
            sys::RenameError::At { end, error } => {
                op.failure_between(at(end), sys::OpError::Target(error), &source, &destination)
            }
            sys::RenameError::Refused(MoveRefusal::HoldsARoot(end)) => {
                holds_a_root_failure(&at(end).target)
            }
            sys::RenameError::Refused(MoveRefusal::GainsScope) => {
                gains_scope_failure(&source.target, &destination.target)
            }
        })?;
        Ok(v8::undefined(scope).into())
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// The latest time `set_times` takes, in milliseconds since the epoch, the
/// latest a `Date` holds, as the Node module's `MAX_TIME_MS`.
const MAX_TIME_MS: f64 = 8.64e15;

/// `set_times(path, times, options?)` called on `receiver`: sets the
/// entry's modification time to `times.mtime_ms` and its access time to
/// `times.atime_ms`, `mtime_ms` when it's missing or `undefined`, each
/// read as data ([`read_option`]) and checked as the Node module checks
/// them ([`time_of`]); of the entry a final symlink leads to beneath the
/// handle, or, with `follow: false`, of the entry the path names, a symlink
/// itself, but for a path naming a directory (a trailing `/`) or the
/// handle's own, which no symlink is.
pub fn set_times<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    times: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        let mtime = time_of(read_option(scope, times, "mtime_ms")?, "mtime_ms")?;
        let atime =
            match read_option(scope, times, "atime_ms")?.filter(|atime| !atime.is_undefined()) {
                Some(atime) => time_of(Some(atime), "atime_ms")?,
                None => mtime,
            };
        // a trailing `/` follows a final symlink, as in the kernel
        let follow = read_follow(scope, options, true)? || end.lexical.dir || end.is_own();
        let how = if follow {
            Resolve::Whole
        } else {
            Resolve::Entry
        };
        written.push((end.target.clone(), how));
        op.check(Access::Write, &[&end], false)?;
        let (fd, dir, rel) = op.call(&end)?;
        sys::set_times(fd, dir, rel, follow, atime, mtime)
            .map_err(|error| op.failure(&end, error))?;
        Ok(v8::undefined(scope).into())
    })();
    finish_attributes(state, scope, Some(errors), result, &written)
}

/// `value`, the time `name` of `set_times`' times, as the time since the
/// epoch it names, to the nearest nanosecond: a number from `0` to
/// [`MAX_TIME_MS`], else a `TypeError`, a `Number` object among them,
/// never converted, as the Node module's `to_time_ms` checks it.
fn time_of(value: Option<v8::Local<'_, v8::Value>>, name: &str) -> Result<Duration, Failure> {
    let ms = value
        .and_then(|value| v8::Local::<v8::Number>::try_from(value).ok())
        .map(|number| number.value())
        .filter(|ms| (0.0..=MAX_TIME_MS).contains(ms))
        .ok_or_else(|| {
            Failure::Type(format!(
                "fs times are finite numbers of ms from 0 to {MAX_TIME_MS}: {name}"
            ))
        })?;
    Ok(to_duration(ms))
}

/// `ms`, a number of milliseconds from `0` to [`MAX_TIME_MS`], as a time
/// since the epoch, its fraction of a millisecond rounded to the nearest
/// nanosecond: the whole seconds split off first, so an integer is exact.
fn to_duration(ms: f64) -> Duration {
    let mut seconds = (ms / 1000.0).trunc();
    // exact either way: the seconds' milliseconds are a whole number of them
    let mut rest = seconds.mul_add(-1000.0, ms);
    if rest < 0.0 {
        seconds -= 1.0;
        rest += 1000.0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole numbers from 0 to the most seconds and nanoseconds a time from 0 to MAX_TIME_MS holds, checked"
    )]
    let (seconds, nanos) = (seconds as u64, (rest * 1_000_000.0).round() as u64);
    Duration::from_secs(seconds) + Duration::from_nanos(nanos)
}

/// `set_mode(path, mode)` called on `receiver`: sets the permission bits
/// of the entry a final symlink leads to beneath the handle to `mode`, an
/// integer from `0` to `0o777`, so no setuid, setgid, or sticky bit, as the
/// Node module's `to_permission_mode` checks it, else a `TypeError`, never
/// converted.
pub fn set_mode<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    mode: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        written.push((end.target.clone(), Resolve::Whole));
        let mode = integer_in(mode, 0o777)
            .ok_or_else(|| Failure::Type("fs modes are integers from 0 to 0o777".to_owned()))?;
        op.check(Access::Write, &[&end], false)?;
        let (fd, dir, rel) = op.call(&end)?;
        sys::set_mode(fd, dir, rel, mode).map_err(|error| op.failure(&end, error))?;
        Ok(v8::undefined(scope).into())
    })();
    finish_attributes(state, scope, Some(errors), result, &written)
}

/// `sync()` called on `receiver`: flushes the handle's own directory to its
/// storage (`fsync`), so the entries made, renamed, or removed in it outlast
/// a crash ([`sys::sync_dir`]). It changes no entry, and the kernel syncs a
/// directory only through a read open of it, which the box allows only
/// where the handle's root reads, so it takes the handle's read, never its
/// write: a handle that doesn't read is refused it `not_granted`, naming
/// its own directory.
pub fn sync<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.resolve(".".to_owned(), Access::Read)?;
        op.check(Access::Read, &[&end], false)?;
        let (fd, dir, rel) = op.call(&end)?;
        sys::sync_dir(fd, dir, rel).map_err(|error| op.failure(&end, error))?;
        Ok(v8::undefined(scope).into())
    })();
    // no box's cause: the handle reads its directory, so its root does,
    // and the box lets that root's directories be read
    finish(state, scope, Some(errors), result)
}

/// `symlink(path, target)` called on `receiver`: makes a symlink at `path`
/// pointing at `target`, which is data, stored as it is and never
/// resolved, checked as the Node module checks it ([`link_target`]);
/// `'created'`, or `'exists'` when any entry was already there, a dangling
/// symlink and the handle's own directory among them, left as they are; a
/// handle whose directory is gone or replaced fails as its other ops do. A
/// path naming a directory, by a trailing `/`, `/.`, or `/..`, is a
/// `TypeError`, as the kernel would follow it, never make it.
pub fn symlink<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    path: v8::Local<'s, v8::Value>,
    target: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let end = op.path(scope, path, Access::Write)?;
        written.push((end.target.clone(), Resolve::Parent));
        let target = link_target(scope, target)?;
        if end.lexical.dir {
            return Err(Failure::Type(format!(
                "fs.symlink takes a path with no trailing `/`: {}",
                end.requested
            )));
        }
        op.check_creating(Access::Write, &[&end], false, Some(&end))?;
        let (fd, dir, rel) = op.call(&end)?;
        let answer = match sys::symlink(fd, dir, rel, target) {
            Ok(()) => "created",
            Err(sys::OpError::Target(error)) if error.raw_os_error() == Some(libc::EEXIST) => {
                "exists"
            }
            Err(error) => return Err(op.failure(&end, error)),
        };
        string(scope, answer).map(Into::into).ok_or(Failure::Thrown)
    })();
    finish_write(state, scope, Some(errors), result, &written)
}

/// `value` as a symlink's target, as the Node module's `assert_link_target`
/// checks one: a string, not empty, with no NUL byte, and well-formed
/// Unicode, so it stores the target it spells, else a `TypeError`; or a
/// `RangeError` when it can't be allocated.
fn link_target(
    scope: &v8::PinScope<'_, '_>,
    value: v8::Local<'_, v8::Value>,
) -> Result<String, Failure> {
    let Ok(text) = v8::Local::<v8::String>::try_from(value) else {
        return Err(Failure::Type("fs symlink targets are strings".to_owned()));
    };
    let target = nul_free_of(scope, text).map_err(|fault| match fault {
        TextFault::Nul => Failure::Type("fs symlink targets hold no NUL byte".to_owned()),
        TextFault::IllFormed => {
            Failure::Type("fs symlink targets are well-formed Unicode".to_owned())
        }
        TextFault::Unallocated(unallocated) => unallocated.into(),
    })?;
    if target.is_empty() {
        return Err(Failure::Type("fs symlink targets are not empty".to_owned()));
    }
    Ok(target)
}

/// `copy(from, to, options?)` called on `receiver`: copies the entry at
/// `from` to `to`, a final symlink at `from` followed beneath the handle
/// and one at `to` refused unless `options.follow`: a regular file over
/// what's at `to`, the same file left as it is; or, with `recursive`, a
/// directory and everything in it, its symlinks copied as links
/// ([`sys::copy`]). It reads `from`, so it's refused `not_granted`
/// naming `from` when the handle doesn't read, before the write is judged.
/// A failure names `from` or `to`, never an entry inside, as the Node
/// module names it, its cause naming both (`Op::failure_between`).
pub fn copy<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    receiver: v8::Local<'s, v8::Value>,
    from: v8::Local<'s, v8::Value>,
    to: v8::Local<'s, v8::Value>,
    options: v8::Local<'s, v8::Value>,
    errors: DeclaredFamily,
) -> Option<v8::Local<'s, v8::Value>> {
    let mut written: Vec<(String, Resolve)> = Vec::new();
    let result = (|| {
        let op = Op::new(state, scope, &FS_DIR, receiver)?;
        let (source, destination) = op.paths(scope, from, Access::Read, to)?;
        written.push((destination.target.clone(), Resolve::Whole));
        let recursive = read_flag(scope, options, "recursive")?;
        let follow = read_follow(scope, options, false)?;
        op.check(Access::Read, &[&source], false)?;
        op.check_creating(Access::Write, &[&destination], false, Some(&destination))?;
        let (fd, dir, source_rel) = op.call(&source)?;
        let copied = sys::copy(
            fd,
            op.root().handle_base().to_owned(),
            dir,
            source_rel,
            destination.lexical.rel(),
            recursive,
            follow,
        );
        copied.map_err(|error| match error {
            sys::CopyError::Handle(error) => {
                op.failure_between(&source, sys::OpError::Handle(error), &source, &destination)
            }
            sys::CopyError::At { end, error } => {
                let at = match end {
                    RenameEnd::From => &source,
                    RenameEnd::To => &destination,
                };
                op.failure_between(at, sys::OpError::Target(error), &source, &destination)
            }
        })?;
        Ok(v8::undefined(scope).into())
    })();
    finish_write(state, scope, Some(errors), result, &written)
}
