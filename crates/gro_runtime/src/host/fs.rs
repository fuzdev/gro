//! The native half of the fs host module: the run's roots, the
//! directories its handles name beneath them, and every check of a call.
//!
//! Its children's docs own their parts: the run's roots, their scopes and
//! nesting, the directory each grant names, and the rule that no `remove`
//! or `rename` moves a root's directory ([`roots`]); the walk of an
//! absolute path from the roots, which `fs.open_dir` and `fs.real_path`
//! take, and the grant a refusal needs ([`walk`]); the members that make a
//! handle ([`dirs`]), read beneath one ([`reads`]), list a directory
//! ([`listing`]), write ([`writes`]), and open a file to hold
//! ([`files`]); the calls each op makes ([`sys`]); and the watch host module,
//! whose one function takes an fs handle ([`watch`]). This module's doc
//! owns what they share: a handle's state and scope, the lookup of a path
//! beneath a handle, the check that the kernel serves `openat2`, how an
//! argument is read and a failure thrown, and how an op's I/O runs.
//!
//! A root holds a descriptor, and so does an open file ([`files`]), its
//! own, which `close` ends, and a watch; no directory handle does. A handle, an
//! `FsReadDir` or an `FsDir` (`handle.rs`), holds plain data under its
//! brand: its root's place in the table, its directory's real path beneath
//! the root, its scope, whether it may read and whether it may write, and
//! its holder, the project or a package, the one whose namespace made it.
//! Its scope is what its holder's view gives the directory `fs.open_dir` or
//! `fs.project` makes it on, and narrows: `dir()` keeps its receiver's, an
//! `FsReadDir`'s dropping the write, and `readonly()` drops the write;
//! nothing widens it, and what an op may do is never read from the run's
//! roots, which a `remove` or a `rename` reads only to refuse a root's
//! directory ([`roots::Held`]). Its holder is kept by every handle made
//! from it, so it acts as that holder wherever it goes, whoever calls it,
//! and an op's refusal is that holder's, its hint read from that holder's
//! view. An op a handle's scope lacks is `not_granted`. Its directory's
//! absolute path is its own `path`. So no directory handle owns a
//! descriptor, none needs closing, and beneath its root one follows its
//! path as the Node module's does: a directory moved away isn't followed,
//! and one moved in is what the handle names. The root itself is held by
//! its descriptor, so its handles stay with it wherever it's moved.
//!
//! An op on a handle opens the handle's directory beneath its root's
//! descriptor, refusing any symlink on the way, since the path it holds is
//! real (`ELOOP` once one is swapped in, as the Node module's `outside_root`
//! for a moved handle), then resolves its target beneath that by
//! `openat2` with `RESOLVE_BENEATH` (`gro_sys::beneath`): two opens and a
//! close, a handle on its root's own directory skipping the first. A
//! path's `..` segments resolve by its text first, as the Node module's
//! do: a climb above the handle is `outside_root` before any call, and an
//! emptied path is the handle's own directory, `.`. What the kernel then
//! refuses as leaving the handle's directory, an absolute symlink or one
//! that climbs out, a magic link among them, is `outside_root` too, naming
//! the path as requested.
//!
//! Every member's first step past its grant's check is the check that the
//! kernel serves `openat2` ([`FsState::ready`]), but `list`'s and its
//! listing's methods', whose one I/O, the first `next()`, checks it, so a
//! kernel below Linux 5.6 fails every op alike, as a plain `Error`, never
//! only the ones that resolve a path of more than one name. A root that
//! couldn't be opened (its path isn't UTF-8, or it's gone) is held as why,
//! and every op through it fails with `io_error` naming that in its
//! `cause`: a value the namespace holds is made without throwing.
//!
//! An argument is read as the value it is, as `env`'s are: a path is a
//! string, never converted, and an options record's fields are its data
//! ([`read_option`]), so a getter or a proxy is a `TypeError` where the
//! Node module would run it. A failure's error is an `FsError` whose `kind` and `path` are what
//! the Node module's would be, its `message` exactly `kind: path`, and its
//! `cause`, when the OS said something, an `Error` whose message is what
//! the OS said, which no case compares.
//!
//! Each op makes its calls inline and returns, for an `async` member, a
//! promise the host already settled. Its I/O ([`sys`]) takes owned
//! arguments, a root's descriptor shared by count, the paths as Rust text,
//! a write's bytes copied, and the roots a `remove` or a `rename` is held
//! to, and borrows nothing of V8's, so it can move to a blocking pool
//! with no change to what it's given. A read's fill of its buffer is the
//! exception: the buffer is V8's, so its collector counts it, and isn't
//! `Send` (`gro_v8::PendingArrayBuffer`): the open, whose `Reading` is
//! `Send`, can move, and the read into the buffer stays on the isolate's
//! thread. An open file's methods ([`files`]) are the other: they read
//! and write through the run's handle on the file, an `Rc`, so they stay
//! on that thread, and its `read` fills a view of V8's in place.

pub(super) mod dirs;
pub(super) mod files;
pub(super) mod listing;
pub(super) mod reads;
mod roots;
mod sys;
mod walk;
pub mod watch;
pub(super) mod writes;

use std::cell::{Cell, Ref, RefCell};
use std::ffi::OsString;
use std::os::fd::{AsFd as _, OwnedFd};
use std::sync::Arc;

use gro_sys::beneath::FileKind;

use super::copied::{TextFault, Unallocated, nul_free_of, text_of};
use super::error_class::DeclaredFamily;
use super::handle::{self, HandleKind};
use super::native::Holder;
use super::{HostData, name, string, throw_error, throw_type_error, throw_unallocated};
use crate::loader::refused::{FsHolder, NOT_GRANTED, NotGranted};
use crate::runtime_state::RunState;
use crate::{Authority, FsNeed};
use roots::{Root, Table, View, holds_a_root};
use walk::{one_root_holds, scope_needed};

/// What a failure throws from a member that declares no error family, which
/// none that can fail so does.
const NO_FAMILY: &str = "this fs member declares no error family to throw its failure as";

/// What a method called on anything but a handle of its kind throws.
const NOT_A_HANDLE: &str = "fs's methods are called on an fs handle of their kind, not another \
                            object";

/// The keys of a handle's state.
const ROOT: &str = "root";
const BENEATH: &str = "beneath";
const READ: &str = "read";
const WRITE: &str = "write";
const HOLDER: &str = "holder";

/// The run's fs state, kept in its state from when it starts, empty: its
/// roots join when the fs namespace is first made.
#[derive(Debug, Default)]
pub struct FsState {
    /// The run's roots, each opened once, by its place in the table, and
    /// each holder's view of them ([`Table`]), made whole when the fs
    /// namespace is first made. The table is only appended to, so a
    /// handle's place stays its root's.
    roots: RefCell<Option<Table>>,
    /// Whether the kernel was found to serve `openat2`. `gro_sys` holds a
    /// failed check for the process, so this holds the other answer for the
    /// run, sparing every op after the first its probe.
    served: Cell<bool>,
    /// The files the run holds open ([`files::OpenFiles`]).
    files: files::OpenFiles,
}

/// What a root or a handle may do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Scope {
    /// Whether it reads.
    read: bool,
    /// Whether it writes.
    write: bool,
}

impl Scope {
    /// Read only.
    const READ: Self = Self {
        read: true,
        write: false,
    };
    /// Written only.
    const WRITE: Self = Self {
        read: false,
        write: true,
    };
    /// Read and written.
    const ALL: Self = Self {
        read: true,
        write: true,
    };

    /// What either does.
    const fn join(self, other: Self) -> Self {
        Self {
            read: self.read || other.read,
            write: self.write || other.write,
        }
    }

    /// Whether it does anything `other` does.
    const fn meets(self, other: Self) -> bool {
        (self.read && other.read) || (self.write && other.write)
    }

    /// What both do.
    const fn meet(self, other: Self) -> Self {
        Self {
            read: self.read && other.read,
            write: self.write && other.write,
        }
    }

    /// It, written by none.
    const fn read_only(self) -> Self {
        Self {
            read: self.read,
            write: false,
        }
    }
}

/// What an op does through a handle, which the handle's scope may lack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// It reads.
    Read,
    /// It writes.
    Write,
}

impl Access {
    /// The scope that does it.
    const fn scope(self) -> Scope {
        match self {
            Self::Read => Scope::READ,
            Self::Write => Scope::WRITE,
        }
    }

    /// The grant of it.
    const fn grant(self) -> FsNeed {
        match self {
            Self::Read => FsNeed::Read,
            Self::Write => FsNeed::Write,
        }
    }

    /// The grant of it in the project's root where that's the entry's own
    /// directory, which a flag naming it grants.
    const fn entry_dir(self) -> FsNeed {
        match self {
            Self::Read => FsNeed::EntryDirRead,
            Self::Write => FsNeed::EntryDirWrite,
        }
    }
}

/// What an op throws when the run's roots are borrowed as it would change
/// them, which no op does while another runs.
const ROOTS_BUSY: &str = "the run's fs roots are in use, so a root can't be added or retired";

impl FsState {
    /// Appends `root` to the run's table, made whole first if it wasn't
    /// ([`FsState::roots`]), and to the project's view and `holder`'s with
    /// `scope`: its place. No op holds the roots while one is appended: a borrow left
    /// is a plain `Error`, never a panic.
    fn append(
        &self,
        data: &HostData,
        authority: &Authority,
        root: Root,
        scope: Scope,
        holder: Holder,
    ) -> Result<usize, Failure> {
        drop(self.roots(data, authority));
        let mut table = self
            .roots
            .try_borrow_mut()
            .map_err(|_| Failure::Plain(ROOTS_BUSY.to_owned()))?;
        table
            .as_mut()
            .map(|table| table.append(root, scope, holder))
            .ok_or_else(|| Failure::Plain(ROOTS_BUSY.to_owned()))
    }

    /// Retires the root at `place` ([`Table::retire`]), its ops failing as
    /// `why` says.
    fn retire(&self, place: usize, why: String) -> Result<(), Failure> {
        let mut table = self
            .roots
            .try_borrow_mut()
            .map_err(|_| Failure::Plain(ROOTS_BUSY.to_owned()))?;
        if let Some(table) = table.as_mut() {
            table.retire(place, why);
        }
        Ok(())
    }

    /// That the kernel serves `openat2`, asked once a run while it does,
    /// else a plain `Error` saying what's missing.
    fn ready(&self) -> Result<(), Failure> {
        if !self.served.get() {
            sys::check().map_err(|error| Failure::Plain(error.to_string()))?;
            self.served.set(true);
        }
        Ok(())
    }
}

/// Why a call failed, before it's thrown.
enum Failure {
    /// A `TypeError` of this message: an argument or receiver that's none.
    Type(String),
    /// A `RangeError`: a copy of what the call passed can't be allocated.
    Unallocated(Unallocated),
    /// An `FsError` of `kind` about `path`, with the OS's account of it as
    /// its `cause` when there is one.
    Fs {
        kind: FsErrorKind,
        path: String,
        cause: Option<String>,
    },
    /// An `io_error` about `path`, what a mount refuses with the OS's
    /// account of it as its `cause`: a change of a read-only one (`EROFS`),
    /// or a move from one to another (`EXDEV`). In a run's box, whose own
    /// mounts are read-only where it doesn't write, a write member throws it
    /// `permission_denied` where the box refused the path ([`finish_write`]).
    Mount {
        /// The path.
        path: String,
        /// The OS's account.
        cause: String,
    },
    /// `not_granted` about `path`, recorded as it's thrown with the kind
    /// of grant that would have allowed it, if one would, and whose handle
    /// or namespace was refused.
    NotGranted {
        /// The path refused.
        path: String,
        /// The kind of grant that would have allowed it.
        need: Option<FsNeed>,
        /// Whose it was.
        holder: Holder,
    },
    /// `outside_root` about `path`, the path as given, `cause` why, which
    /// a root of the run already grants the op: recorded as it's thrown,
    /// so a report can say to open the directory with `fs.open_dir`.
    OutsideGranted {
        /// The path as given.
        path: String,
        /// Why it's outside the handle.
        cause: String,
    },
    /// A plain `Error` of this message: what isn't the call's to fix.
    Plain(String),
    /// What V8 threw, already pending.
    Thrown,
}

impl From<Unallocated> for Failure {
    fn from(unallocated: Unallocated) -> Self {
        Self::Unallocated(unallocated)
    }
}

impl From<FsFault> for Failure {
    fn from(FsFault { kind, path, cause }: FsFault) -> Self {
        Self::Fs {
            kind,
            path,
            cause: Some(cause),
        }
    }
}

impl Failure {
    /// An `FsError` of `kind` about `path`, its cause `error`.
    fn of(kind: FsErrorKind, path: &str, error: &std::io::Error) -> Self {
        Self::Fs {
            kind,
            path: path.to_owned(),
            cause: Some(error.to_string()),
        }
    }

    /// The `FsError` of the OS's `error` about `path`, its kind the
    /// error's ([`kind_of`]).
    fn io(path: &str, error: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        if matches!(
            error.kind(),
            ErrorKind::ReadOnlyFilesystem | ErrorKind::CrossesDevices
        ) {
            return Self::Mount {
                path: path.to_owned(),
                cause: error.to_string(),
            };
        }
        Self::of(kind_of(error), path, error)
    }

    /// `holder`'s `not_granted` about `path`, which no root the call may use
    /// holds by its text, so a grant to read lets the call through.
    fn unreached(path: &str, holder: Holder) -> Self {
        Self::NotGranted {
            path: path.to_owned(),
            need: Some(FsNeed::Read),
            holder,
        }
    }

    /// `holder`'s `not_granted` about `path`, which left a root holding it
    /// by its text through a symlink whose target leaves the root by its
    /// text: the link kept within its root, or its target opened by its own
    /// path, lets the call through, where a grant of the target's directory
    /// needn't.
    fn left_by_link(path: &str, holder: Holder) -> Self {
        Self::NotGranted {
            path: path.to_owned(),
            need: Some(FsNeed::LinkTarget),
            holder,
        }
    }

    /// `outside_root` about `requested`, the path as given, `why` its cause.
    fn outside(requested: &str, why: String) -> Self {
        Self::Fs {
            kind: FsErrorKind::OutsideRoot,
            path: requested.to_owned(),
            cause: Some(why),
        }
    }
}

/// Throws `failure` through `scope`: `errors`, `FsError`'s family as the
/// member declares it, for an `FsError`; a refusal recorded in the run's
/// record first.
fn throw(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    errors: Option<DeclaredFamily>,
    failure: Failure,
) {
    let (kind, path, cause) = match failure {
        Failure::Thrown => return,
        Failure::Type(message) => return throw_type_error(scope, &message),
        Failure::Unallocated(unallocated) => return throw_unallocated(scope, unallocated),
        Failure::Plain(message) => return throw_error(scope, &message),
        Failure::Fs { kind, path, cause } => (kind, path, cause),
        Failure::Mount { path, cause } => (FsErrorKind::IoError, path, Some(cause)),
        Failure::OutsideGranted { path, cause } => {
            state.refusals.record_outside_granted(&path);
            (FsErrorKind::OutsideRoot, path, Some(cause))
        }
        Failure::NotGranted { path, need, holder } => {
            let holder = fs_holder(state, holder, need, &path);
            // recorded as it's thrown, so the run fails whatever the
            // program does with the error
            state
                .refusals
                .record_not_granted(NotGranted::Fs { need, holder }, &path);
            (FsErrorKind::NotGranted, path, None)
        }
    };
    let Some(errors) = errors else {
        return throw_error(scope, NO_FAMILY);
    };
    let Some(target) = string(scope, &path) else {
        return;
    };
    let cause = match cause {
        // a `RangeError` when it's longer than V8's longest string, so the
        // failure is never lost
        Some(cause) => match string(scope, &cause) {
            Some(cause) => Some(v8::Exception::error(scope, cause)),
            None => return,
        },
        None => None,
    };
    state
        .classes
        .throw(scope, errors, kind.as_str(), target, cause);
}

/// Whose refusal of `path`, needing `need`, a refusal of `holder`'s is, as
/// the run's record keeps it: the project's, or a package's by its name in
/// the policy file, with each half of the overlap that lacks what was
/// refused, so a report names what to accept, what to grant, or both: for
/// a read or a write, the package's entry where no directory it names holds
/// `path` by its text for it, and the run's where no entry of the project's
/// view does; for a temporary directory, each that doesn't grant one; and
/// for a symlink leaving an entry, or a handle the package holds already,
/// its entry's hint alone; and neither for a path outside the project's
/// root, which no entry names.
fn fs_holder(state: &RunState, holder: Holder, need: Option<FsNeed>, path: &str) -> FsHolder {
    let Some(index) = holder.package_index() else {
        return FsHolder::Project;
    };
    let Authority::Confined { project, packages } = &state.authority else {
        return FsHolder::Project;
    };
    let Some(package) = packages.get(index) else {
        return FsHolder::Project;
    };
    let accepted = package.accepted.fs.as_ref();
    let (entry, run) = match need {
        Some(need @ (FsNeed::Read | FsNeed::Write)) => {
            let access = if need == FsNeed::Write {
                Access::Write
            } else {
                Access::Read
            };
            let table = run_roots(state);
            let root = table.roots().first().and_then(Root::path);
            // a package's view holds nothing outside the project's root, so
            // neither half lets such a path through
            if !root.is_some_and(|root| roots::at_or_beneath(path, root)) {
                return FsHolder::Package {
                    name: package.name.clone(),
                    entry: None,
                    run: None,
                };
            }
            let in_entry = root.zip(accepted).is_some_and(|(root, accepted)| {
                roots::accepted_scope(root, accepted, path).meets(access.scope())
            });
            let in_run = one_root_holds(table.roots(), table.project(), &[(path, access)]);
            ((!in_entry).then_some(need), (!in_run).then_some(need))
        }
        Some(FsNeed::Temp) => (
            (!accepted.is_some_and(|fs| fs.temp)).then_some(FsNeed::Temp),
            (!project.fs.as_ref().is_some_and(|fs| fs.temp)).then_some(FsNeed::Temp),
        ),
        Some(need @ (FsNeed::LinkTarget | FsNeed::OpenDir)) => (Some(need), None),
        Some(
            FsNeed::EntryDirRead
            | FsNeed::EntryDirWrite
            | FsNeed::TopLevelEntry
            | FsNeed::TopLevelDotEntry,
        )
        | None => (None, None),
    };
    FsHolder::Package {
        name: package.name.clone(),
        entry,
        run,
    }
}

/// `result` as a member returns it, its failure thrown.
fn finish<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    errors: Option<DeclaredFamily>,
    result: Result<v8::Local<'s, v8::Value>, Failure>,
) -> Option<v8::Local<'s, v8::Value>> {
    result
        .map_err(|failure| throw(state, scope, errors, failure))
        .ok()
}

/// How a path an op writes is resolved for the box's cause, as the kernel
/// checks the op, Landlock or the mount the path is in: an op on the entry
/// as its directory's (`remove`, both ends of `rename`, `symlink`, `mkdir`)
/// by the directory holding it; one through the entry (`write`, a copy's
/// destination, `set_mode`, `set_times`) by the entry, a final symlink
/// followed, or by the directory that would hold it where there's none yet;
/// and one on the entry's own times (`set_times` with `follow: false`) by
/// the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolve {
    /// The entry, a final symlink followed, else its parent.
    Whole,
    /// The entry in its parent, a final symlink not followed.
    Entry,
    /// The parent.
    Parent,
}

/// `result` as a write member returns it, as [`finish`] does, what the
/// kernel refused, a `permission_denied` or a mount's refusal
/// ([`Failure::Mount`]), thrown `permission_denied` with the run's box's
/// cause after the OS's own ([`HostData::denied_write_cause`]) when a path in
/// `written`, what the op writes, absolute, with how the kernel checks it, lies
/// beneath none of the box's writable paths once resolved to what the
/// kernel checks ([`resolved_for_cause`]): a write the run's grants allow
/// and its box refuses, which no grant flag's hint would explain. A mount's
/// refusal of paths the box writes stays the `io_error` it is in no box: a
/// disk read-only itself, or a move between two of the run's directories.
fn finish_write<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    errors: Option<DeclaredFamily>,
    result: Result<v8::Local<'s, v8::Value>, Failure>,
    written: &[(String, Resolve)],
) -> Option<v8::Local<'s, v8::Value>> {
    let result = result.map_err(|failure| match failure {
        failure @ (Failure::Fs {
            kind: FsErrorKind::PermissionDenied,
            ..
        }
        | Failure::Mount { .. }) => {
            let walled = state.data.denied_write_cause.as_ref().filter(|walled| {
                written.iter().any(|(target, how)| {
                    let resolved = resolved_for_cause(state, target, *how);
                    !walled
                        .writable
                        .iter()
                        .any(|writable| std::path::Path::new(&resolved).starts_with(writable))
                })
            });
            match (failure, walled) {
                (
                    Failure::Fs {
                        path,
                        cause: Some(cause),
                        ..
                    }
                    | Failure::Mount { path, cause },
                    Some(walled),
                ) => Failure::Fs {
                    kind: FsErrorKind::PermissionDenied,
                    path,
                    cause: Some(format!("{cause}: {}", walled.cause)),
                },
                (Failure::Fs { kind, path, .. }, Some(walled)) => Failure::Fs {
                    kind,
                    path,
                    cause: Some(walled.cause.clone()),
                },
                (failure, _) => failure,
            }
        }
        failure => failure,
    });
    finish(state, scope, errors, result)
}

/// `result` as `set_mode` and `set_times` return it: a mount's refusal given
/// the box's cause as [`finish_write`] gives it, and a `permission_denied`
/// as [`finish`] returns it, since Landlock gates no mode or time, so what
/// refused one is the file's owner or a directory's mode, never the box.
fn finish_attributes<'s>(
    state: &RunState,
    scope: &v8::PinScope<'s, '_>,
    errors: Option<DeclaredFamily>,
    result: Result<v8::Local<'s, v8::Value>, Failure>,
    written: &[(String, Resolve)],
) -> Option<v8::Local<'s, v8::Value>> {
    if matches!(result, Err(Failure::Mount { .. })) {
        finish_write(state, scope, errors, result, written)
    } else {
        finish(state, scope, errors, result)
    }
}

/// What the kernel checks for an op writing `target`, an absolute path,
/// resolved for the box's cause as `fs.real_path` resolves it, within the
/// run's roots and following no symlink that leaves them: the entry where
/// `how` says and it exists, else the directory holding it, resolved where
/// it exists, else as given. It reads nothing outside the roots, so it
/// tells the run nothing `fs.real_path` wouldn't.
fn resolved_for_cause(state: &RunState, target: &str, how: Resolve) -> String {
    let parent = || match target.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((parent, _)) => parent,
        None => target,
    };
    let table = run_roots(state);
    let real = |path: &str| {
        walk::reach(
            table.roots(),
            table.project(),
            Holder::PROJECT,
            path,
            "fs.real_path",
            sys::Opened::Entry,
            Scope::READ,
        )
        .ok()
        .map(|reached| join(reached.root.handle_base(), &reached.beneath))
    };
    let whole = match how {
        Resolve::Whole => real(target),
        Resolve::Entry => {
            let name = target.rsplit('/').next().unwrap_or(target);
            real(parent()).map(|parent| join(&parent, name))
        }
        Resolve::Parent => None,
    };
    whole
        .or_else(|| real(parent()))
        .unwrap_or_else(|| parent().to_owned())
}

/// The run's roots, opened now if they weren't ([`FsState::roots`]).
fn run_roots(state: &RunState) -> Ref<'_, Table> {
    state.fs.roots(&state.data, &state.authority)
}

/// An op on a handle, the run's roots borrowed while it runs: each path
/// it was given resolves beneath the handle's directory ([`Op::path`]),
/// and an op that reads or writes them checks the handle's scope for it
/// ([`Op::check`]) before anything is looked up.
struct Op<'r> {
    /// The run's roots.
    table: Ref<'r, Table>,
    /// The handle.
    handle: Handle,
    /// The handle's directory's absolute path.
    handle_path: String,
    /// Whether the run is in its kernel box, which writes only the
    /// top-level entries the project had as it started, as the embedder's
    /// cause for a write the box refuses says
    /// ([`HostData::denied_write_cause`]): a refusal's hint reads it.
    boxed: bool,
}

/// A path an op was given, resolved beneath its handle.
struct End {
    /// The path as requested.
    requested: String,
    /// It, resolved by its text beneath the handle.
    lexical: Lexical,
    /// The absolute path it names, which its errors name.
    target: String,
}

impl<'r> Op<'r> {
    /// The op called on `receiver`, a handle of `kind` or a kind extending
    /// it, once the kernel is found to serve `openat2` ([`FsState::ready`]).
    fn new(
        state: &'r RunState,
        scope: &v8::PinScope<'_, '_>,
        kind: &HandleKind,
        receiver: v8::Local<'_, v8::Value>,
    ) -> Result<Self, Failure> {
        state.fs.ready()?;
        let handle = read_handle(scope, kind, receiver)?;
        let table = run_roots(state);
        let root = table
            .roots()
            .get(handle.root)
            .ok_or_else(|| Failure::Plain("an fs handle names no root of the run".to_owned()))?;
        let handle_path = join(root.handle_base(), &handle.beneath);
        let boxed = state.data.denied_write_cause.is_some();
        Ok(Self {
            table,
            handle,
            handle_path,
            boxed,
        })
    }

    /// `path` checked as a path ([`path_text`]), then resolved beneath the
    /// handle for an op that does `access` there ([`Op::resolve`]).
    fn path(
        &self,
        scope: &v8::PinScope<'_, '_>,
        path: v8::Local<'_, v8::Value>,
        access: Access,
    ) -> Result<End, Failure> {
        self.resolve(path_text(scope, path)?, access)
    }

    /// `from` and `to` each checked as a path and resolved beneath the
    /// handle, in that order, for an op that does `from_access` at `from`
    /// and writes `to` ([`Op::resolve_granted`]): an `outside_root` of either is
    /// recorded only when one root grants both ends, so one handle
    /// `fs.open_dir` makes could make the call.
    fn paths(
        &self,
        scope: &v8::PinScope<'_, '_>,
        from: v8::Local<'_, v8::Value>,
        from_access: Access,
        to: v8::Local<'_, v8::Value>,
    ) -> Result<(End, End), Failure> {
        let one_handle = |_: &str| {
            let (Ok(from), Ok(to)) = (path_text(scope, from), path_text(scope, to)) else {
                return false;
            };
            self.grants_outside(&[(&from, from_access), (&to, Access::Write)])
        };
        let source = self.resolve_granted(path_text(scope, from)?, one_handle)?;
        let destination = self.resolve_granted(path_text(scope, to)?, one_handle)?;
        Ok((source, destination))
    }

    /// `requested` resolved beneath the handle for an op that does `access`
    /// there ([`Op::resolve_granted`]), an `outside_root` recorded when a
    /// root already grants `access` to its path.
    fn resolve(&self, requested: String, access: Access) -> Result<End, Failure> {
        self.resolve_granted(requested, |path| self.grants_outside(&[(path, access)]))
    }

    /// `requested` resolved by its text beneath the handle
    /// ([`to_lexical`]), `outside_root` for a climb above it or an absolute
    /// path; one `granted` says a root already grants the call is recorded
    /// as it's thrown, so a report can say to open that directory
    /// ([`Failure::OutsideGranted`]).
    fn resolve_granted(
        &self,
        requested: String,
        granted: impl FnOnce(&str) -> bool,
    ) -> Result<End, Failure> {
        let lexical = to_lexical(&requested, &self.handle_path).map_err(|fault| {
            if fault.is_outside() && granted(&fault.path) {
                Failure::OutsideGranted {
                    path: fault.path,
                    cause: fault.cause,
                }
            } else {
                fault.into()
            }
        })?;
        let target = lexical.path_beneath(&self.handle_path);
        Ok(End {
            requested,
            lexical,
            target,
        })
    }

    /// That the handle's scope allows `access` to `ends`, as
    /// [`Op::check_creating`] checks it for an op that makes no entry.
    fn check(&self, access: Access, ends: &[&End], ruled: bool) -> Result<(), Failure> {
        self.check_creating(access, ends, ruled, None)
    }

    /// That the handle's scope allows `access` to `ends`, the paths the op
    /// does it to, in the order it was given them, `written` the one whose
    /// entry it writes or makes, if any: else `not_granted`
    /// naming the first, or the handle's own directory for none, before
    /// anything is looked up, recorded as it's thrown with what would let
    /// it through ([`scope_needed`]), a grant in the project's root where
    /// that's the entry's own directory as its own kind
    /// ([`FsNeed::EntryDirRead`], [`FsNeed::EntryDirWrite`]), and, in the
    /// run's box, the project's making an entry under a new name at its
    /// root's top level as its own ([`FsNeed::TopLevelEntry`]), and
    /// writing a top-level dot-name, made or there but a directory
    /// ([`FsNeed::TopLevelDotEntry`]), the one case
    /// looked up, after the refusal is decided and only for its hint; but
    /// with nothing that would, when `ruled`, an op the rule for a root's
    /// directory refuses, and one of `ends` is or holds a root's directory
    /// by its text, which no grant lets through.
    fn check_creating(
        &self,
        access: Access,
        ends: &[&End],
        ruled: bool,
        written: Option<&End>,
    ) -> Result<(), Failure> {
        if self.handle.scope.meets(access.scope()) {
            return Ok(());
        }
        let targets: Vec<&str> = ends.iter().map(|end| end.target.as_str()).collect();
        let roots = self.table.roots();
        let need = if ruled && targets.iter().any(|path| holds_a_root(roots, path)) {
            None
        } else {
            let need = scope_needed(roots, self.view(), &targets, access);
            let project = self.handle.holder == Holder::PROJECT && need == access.grant();
            // the unbounded root grants only as a flag naming it joins to
            // it, the project's; in the run's box, an entry made under a new
            // name at the top level of a bounded one, and a top-level
            // dot-name but a directory there, stay read-only whatever the
            // flags grant
            Some(if project && self.table.in_unbounded_root(&targets) {
                access.entry_dir()
            } else if project
                && self.boxed
                && let Some(top_level) =
                    written.and_then(|written| self.top_level_need(&written.target))
            {
                top_level
            } else {
                need
            })
        };
        Err(Failure::NotGranted {
            path: ends
                .first()
                .map_or_else(|| self.handle_path.clone(), |end| end.target.clone()),
            need,
            holder: self.handle.holder,
        })
    }

    /// The need of making `target`, an absolute path, where it lies beneath
    /// the project's root, the table's first, by its text, and the box
    /// wouldn't let it through whatever the flags grant:
    /// [`FsNeed::TopLevelDotEntry`] where `target` is a top-level name
    /// beginning with `.`, nothing there now or anything but a directory,
    /// since the box writes no top-level dot-entry but a directory a flag
    /// names; else [`FsNeed::TopLevelEntry`] where its first name is one the
    /// root's directory doesn't hold now. A review signal's input, read only
    /// for a refusal's hint, so a root that isn't open, or a name the kernel
    /// can't stat, reads as neither.
    fn top_level_need(&self, target: &str) -> Option<FsNeed> {
        let root = self.table.roots().first()?;
        let (Some(base), Ok(fd)) = (root.path(), root.fd.as_ref()) else {
            return None;
        };
        let rest = target.strip_prefix(base)?.strip_prefix('/')?;
        let (name, beneath) = rest
            .split_once('/')
            .map_or((rest, false), |(name, _)| (name, true));
        if name.is_empty() || name == "." || name == ".." {
            return None;
        }
        let found = sys::entry_kind(fd.as_fd(), name).ok()?;
        let dot = name.starts_with('.') && !beneath;
        match found {
            None | Some(FileKind::File | FileKind::Symlink | FileKind::Other) if dot => {
                Some(FsNeed::TopLevelDotEntry)
            }
            None => Some(FsNeed::TopLevelEntry),
            Some(FileKind::File | FileKind::Symlink | FileKind::Other | FileKind::Directory) => {
                None
            }
        }
    }

    /// The view of the handle's holder, which a refusal's hint reads.
    fn view(&self) -> &View {
        self.table.view(self.handle.holder)
    }

    /// Whether one entry of the view of the handle's holder already grants
    /// each of `ends`, a path an op was given, one of them refused as
    /// `outside_root` by its text,
    /// and what the op does there, each read against the handle's path as
    /// `fs.open_dir` reads one, `..` lexically: a review signal's input,
    /// read only to say so.
    fn grants_outside(&self, ends: &[(&str, Access)]) -> bool {
        let absolute: Vec<(String, Access)> = ends
            .iter()
            .map(|(path, access)| (to_absolute_lexical(path, &self.handle_path), *access))
            .collect();
        let ends: Vec<(&str, Access)> = absolute
            .iter()
            .map(|(path, access)| (path.as_str(), *access))
            .collect();
        one_root_holds(self.table.roots(), self.view(), &ends)
    }

    /// The handle's root.
    fn root(&self) -> &Root {
        &self.table.roots()[self.handle.root]
    }

    /// What the op's call on `end` takes, owned: the root's descriptor, the
    /// handle's directory's real path beneath it, and the path beneath the
    /// handle the kernel resolves; or `io_error` about `end` when the root
    /// isn't open.
    fn call(&self, end: &End) -> Result<(Arc<OwnedFd>, String, String), Failure> {
        Ok((
            root_fd(self.root(), &end.target)?,
            self.handle.beneath.clone(),
            end.lexical.rel(),
        ))
    }

    /// What the op's failure at `end`, `error`, throws ([`op_failure`]).
    fn failure(&self, end: &End, error: sys::OpError) -> Failure {
        op_failure(error, &end.requested, &self.handle_path, &end.target)
    }

    /// What the failure at `end` of an op from `from` to `to`, `error`,
    /// throws: [`Op::failure`]'s, but where it's the kind the OS said, its
    /// cause names both ends before the OS's account, `from -> to: …`, as
    /// the Node module's cause names them; a path leaving the handle,
    /// `outside_root`, keeps its own cause, as the Node module's does.
    fn failure_between(&self, end: &End, error: sys::OpError, from: &End, to: &End) -> Failure {
        match self.failure(end, error) {
            Failure::Fs {
                kind,
                path,
                cause: Some(cause),
            } if kind != FsErrorKind::OutsideRoot => Failure::Fs {
                kind,
                path,
                cause: Some(format!("{} -> {}: {cause}", from.target, to.target)),
            },
            Failure::Mount { path, cause } => Failure::Mount {
                path,
                cause: format!("{} -> {}: {cause}", from.target, to.target),
            },
            failure => failure,
        }
    }
}

/// A handle, as an op reads the one it's handed.
struct Handle {
    /// Its root's place in the table.
    root: usize,
    /// Its directory's real path beneath the root, `""` for the root's own.
    beneath: String,
    /// What it may do.
    scope: Scope,
    /// Whom it acts as, whoever holds it: the holder whose namespace made
    /// it, or the handle it was made from.
    holder: Holder,
}

/// The handle `receiver` is, of `kind` or a kind extending it, or a
/// `TypeError` when it's none.
fn read_handle<'s>(
    scope: &v8::PinScope<'s, '_>,
    kind: &HandleKind,
    receiver: v8::Local<'s, v8::Value>,
) -> Result<Handle, Failure> {
    let not_a_handle = || Failure::Type(NOT_A_HANDLE.to_owned());
    let (_, held) = handle::read(scope, kind, receiver).ok_or_else(not_a_handle)?;
    // the host's own record, which no JS holds
    let held = v8::Local::<v8::Object>::try_from(held).map_err(|_| not_a_handle())?;
    let field = |key: &str| {
        name(scope, key)
            .and_then(|key| held.get(scope, key.into()))
            .ok_or(Failure::Thrown)
    };
    let root = v8::Local::<v8::Integer>::try_from(field(ROOT)?).map_err(|_| not_a_handle())?;
    let beneath = v8::Local::<v8::String>::try_from(field(BENEATH)?).map_err(|_| not_a_handle())?;
    let beneath = text_of(scope, beneath)?;
    let access = Scope {
        read: field(READ)?.is_true(),
        write: field(WRITE)?.is_true(),
    };
    let holder = v8::Local::<v8::Uint32>::try_from(field(HOLDER)?).map_err(|_| not_a_handle())?;
    Ok(Handle {
        root: usize::try_from(root.value()).map_err(|_| not_a_handle())?,
        beneath,
        scope: access,
        holder: Holder::of_number(holder.value()),
    })
}

/// Why [`open_handle_dir`] opened nothing.
#[derive(Debug)]
pub(in crate::host) enum HandleDirFault {
    /// The value is no fs handle of the kind asked for, or none of this
    /// run's.
    NotAHandle,
    /// The path it names can't be allocated.
    Unallocated(Unallocated),
    /// The handle's directory, at this path, couldn't be opened, as this
    /// says.
    Unopened(String, String),
}

impl From<Failure> for HandleDirFault {
    /// What [`read_handle`]'s failure is to another host module.
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unallocated(unallocated) => Self::Unallocated(unallocated),
            _ => Self::NotAHandle,
        }
    }
}

/// The directory `value`, an fs handle of `kind` or a kind extending it,
/// names, opened beneath its root as an op on it opens it, refusing any
/// symlink on the way, with its absolute path: for another host module
/// that acts in a handle's directory, as spawn runs a child in one. What
/// the handle may do isn't asked: a handle that names a directory lets its
/// holder name it.
pub(in crate::host) fn open_handle_dir(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    kind: &HandleKind,
    value: v8::Local<'_, v8::Value>,
) -> Result<(OwnedFd, String), HandleDirFault> {
    let handle = read_handle(scope, kind, value)?;
    let table = run_roots(state);
    let root = table
        .roots()
        .get(handle.root)
        .ok_or(HandleDirFault::NotAHandle)?;
    let path = join(root.handle_base(), &handle.beneath);
    let unopened = |why: String| HandleDirFault::Unopened(path.clone(), why);
    let fd = root.fd.as_ref().map_err(|why| unopened(why.clone()))?;
    let opened =
        sys::open_handle_dir(fd, &handle.beneath).map_err(|error| unopened(error.to_string()))?;
    Ok((opened, path))
}

/// The absolute real path of the directory `value`, an fs handle of
/// `kind` or a kind extending it, names, read from its state as an op on
/// it reads it: its root's real path and its directory's beneath that,
/// for another host module that matches a handle's directory against its
/// own grant, as spawn finds the exec root holding one. Nothing is opened
/// or looked up, and what the handle may do isn't asked.
pub(in crate::host) fn handle_dir_path(
    state: &RunState,
    scope: &v8::PinScope<'_, '_>,
    kind: &HandleKind,
    value: v8::Local<'_, v8::Value>,
) -> Result<String, HandleDirFault> {
    let handle = read_handle(scope, kind, value)?;
    let table = run_roots(state);
    let root = table
        .roots()
        .get(handle.root)
        .ok_or(HandleDirFault::NotAHandle)?;
    Ok(join(root.handle_base(), &handle.beneath))
}

/// Makes a handle of `kind` of `prototype` on the directory `beneath` the
/// root at `index`, whose path is `root_path`, doing what `access` says, as
/// `holder`.
#[expect(
    clippy::too_many_arguments,
    reason = "each is one field of the handle's state, read at one call"
)]
fn make_dir<'s>(
    scope: &v8::PinScope<'s, '_>,
    kind: &'static HandleKind,
    prototype: v8::Local<'s, v8::Object>,
    index: usize,
    root_path: &str,
    beneath: &str,
    access: Scope,
    holder: Holder,
) -> Option<v8::Local<'s, v8::Object>> {
    let index = u32::try_from(index).ok()?;
    let keys = [
        name(scope, ROOT)?,
        name(scope, BENEATH)?,
        name(scope, READ)?,
        name(scope, WRITE)?,
        name(scope, HOLDER)?,
    ];
    let values = [
        v8::Integer::new_from_unsigned(scope, index).into(),
        string(scope, beneath)?.into(),
        v8::Boolean::new(scope, access.read).into(),
        v8::Boolean::new(scope, access.write).into(),
        v8::Integer::new_from_unsigned(scope, holder.number()).into(),
    ];
    let null = v8::null(scope).into();
    let held = v8::Object::with_prototype_and_properties(scope, null, &keys, &values);
    held.set_integrity_level(scope, v8::IntegrityLevel::Frozen)?;
    let path = string(scope, &join(root_path, beneath))?;
    handle::make(scope, kind, prototype, held.into(), &[path.into()])
}

/// `root`'s descriptor, or `io_error` about `path` naming why it isn't
/// open.
fn root_fd(root: &Root, path: &str) -> Result<Arc<OwnedFd>, Failure> {
    root.fd.clone().map_err(|why| Failure::Fs {
        kind: FsErrorKind::IoError,
        path: path.to_owned(),
        cause: Some(why),
    })
}

/// `beneath` joined to the directory `dir`, an absolute path, as text.
fn join(dir: &str, beneath: &str) -> String {
    match (dir, beneath) {
        (_, "") => dir.to_owned(),
        ("/", _) => format!("/{beneath}"),
        _ => format!("{dir}/{beneath}"),
    }
}

/// `found`, the path beneath the root at `root_path` of an entry opened
/// beneath it, as the kernel names it ([`gro_sys::beneath::path_beneath`]),
/// as text, or why it's none: the kernel's path is outside the root's,
/// which only the entry or the root moved since it opened makes, a path no
/// root holds and so the reason doesn't name; or it isn't UTF-8.
fn beneath_of(root_path: &str, found: Option<OsString>) -> Result<String, NoBeneath> {
    let beneath = found.ok_or_else(|| NoBeneath::Left(root_path.to_owned()))?;
    beneath
        .into_string()
        .map_err(|beneath| NoBeneath::NotUtf8(join(root_path, &beneath.to_string_lossy())))
}

/// Why [`beneath_of`] gives no path.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum NoBeneath {
    /// The kernel's path is outside the root's, at this path.
    #[error("it left the root {0} while it was opened, or the root moved")]
    Left(String),
    /// The kernel's path, this lossily, isn't UTF-8.
    #[error("the real path {0} isn't UTF-8")]
    NotUtf8(String),
}

/// An `FsError` that is the cause of another host module's error: what an
/// op of a handle's throws for the same failure, worded and sorted by the
/// same rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::host) struct FsFault {
    /// Its kind.
    kind: FsErrorKind,
    /// The path it's about: as requested for `outside_root`, else the
    /// absolute one.
    path: String,
    /// Its cause's message.
    cause: String,
}

impl FsFault {
    /// `outside_root` about `requested`, `cause` why.
    fn outside(requested: &str, cause: String) -> Self {
        Self {
            kind: FsErrorKind::OutsideRoot,
            path: requested.to_owned(),
            cause,
        }
    }

    /// `io_error` about `path`, `cause` why.
    pub(in crate::host) fn io(path: &str, cause: String) -> Self {
        Self {
            kind: FsErrorKind::IoError,
            path: path.to_owned(),
            cause,
        }
    }

    /// The OS's `error` about `path`, its kind the error's ([`kind_of`]).
    pub(in crate::host) fn os(path: &str, error: &std::io::Error) -> Self {
        Self {
            kind: kind_of(error),
            path: path.to_owned(),
            cause: error.to_string(),
        }
    }

    /// The OS's `error` as `requested` was opened beneath the handle at
    /// `handle_path`: `outside_root` when it left the handle, else about
    /// `target`, the absolute path.
    pub(in crate::host) fn opening(
        error: &std::io::Error,
        requested: &str,
        handle_path: &str,
        target: &str,
    ) -> Self {
        if sys::is_escape(error) {
            Self::outside(requested, left_handle(requested, handle_path, error))
        } else {
            Self::os(target, error)
        }
    }

    /// The OS's `error` as the directory of the handle at `handle_path` was
    /// opened to reach `requested`: `outside_root` when a symlink is on its
    /// path now, else about `target`, the absolute path.
    pub(in crate::host) fn reaching_handle(
        error: &std::io::Error,
        requested: &str,
        handle_path: &str,
        target: &str,
    ) -> Self {
        if is_handle_moved(error) {
            Self::outside(requested, moved_handle(handle_path, error))
        } else {
            Self::os(target, error)
        }
    }

    /// Whether it's `outside_root`.
    pub(in crate::host) fn is_outside(&self) -> bool {
        self.kind == FsErrorKind::OutsideRoot
    }

    /// Whether nothing is at the path, or the path goes through a file.
    pub(in crate::host) const fn is_missing(&self) -> bool {
        matches!(
            self.kind,
            FsErrorKind::NotFound | FsErrorKind::NotADirectory
        )
    }

    /// The `FsError`, of `errors`, the family the member declares. `None`
    /// when making it threw, the exception pending.
    pub(in crate::host) fn error<'s>(
        &self,
        state: &RunState,
        scope: &v8::PinScope<'s, '_>,
        errors: DeclaredFamily,
    ) -> Option<v8::Local<'s, v8::Value>> {
        let path = string(scope, &self.path)?;
        let cause = v8::Exception::error(scope, string(scope, &self.cause)?);
        state
            .classes
            .error(scope, errors, self.kind.as_str(), path, Some(cause))
    }
}

/// `value` as a path, as the Node module checks one: a string, no NUL
/// byte, well-formed Unicode, else a `TypeError`; or a `RangeError` when it
/// can't be allocated.
fn path_text(
    scope: &v8::PinScope<'_, '_>,
    value: v8::Local<'_, v8::Value>,
) -> Result<String, Failure> {
    let Ok(text) = v8::Local::<v8::String>::try_from(value) else {
        return Err(Failure::Type("fs paths are strings".to_owned()));
    };
    nul_free_of(scope, text).map_err(|fault| match fault {
        TextFault::Nul => Failure::Type("fs paths hold no NUL byte".to_owned()),
        TextFault::IllFormed => Failure::Type("fs paths are well-formed Unicode".to_owned()),
        TextFault::Unallocated(unallocated) => unallocated.into(),
    })
}

/// The value of `options`' `key`, as the Node module reads `options?.[key]`:
/// none for no options, a primitive, or a key on none of its prototype
/// chain's objects, else the value of the first own property of that key
/// on the chain; a proxy or an accessor on the way is a `TypeError`, since
/// an op runs no code of a caller's.
fn read_option<'s>(
    scope: &v8::PinScope<'s, '_>,
    options: v8::Local<'s, v8::Value>,
    key: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, Failure> {
    let Ok(mut object) = v8::Local::<v8::Object>::try_from(options) else {
        return Ok(None);
    };
    let plain = || {
        Failure::Type(format!(
            "fs options are plain data, read without running code: {key}"
        ))
    };
    loop {
        if let Some(value) = own_value(scope, object, key, plain)? {
            return Ok(Some(value));
        }
        match object
            .get_prototype(scope)
            .and_then(|prototype| v8::Local::<v8::Object>::try_from(prototype).ok())
        {
            Some(prototype) => object = prototype,
            None => return Ok(None),
        }
    }
}

/// The value of `object`'s own property `key`, none when it has none, and
/// `plain`'s failure for a proxy or an accessor.
fn own_value<'s>(
    scope: &v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    key: &str,
    plain: impl Fn() -> Failure,
) -> Result<Option<v8::Local<'s, v8::Value>>, Failure> {
    if object.is_proxy() {
        return Err(plain());
    }
    let name_key = name(scope, key).ok_or(Failure::Thrown)?;
    let descriptor = object
        .get_own_property_descriptor(scope, name_key)
        .ok_or(Failure::Thrown)?;
    let Ok(descriptor) = v8::Local::<v8::Object>::try_from(descriptor) else {
        return Ok(None);
    };
    // a descriptor V8 made is an ordinary object of its fields
    let value_key = name(scope, "value").ok_or(Failure::Thrown)?;
    if !descriptor
        .has_own_property(scope, value_key)
        .ok_or(Failure::Thrown)?
    {
        return Err(plain());
    }
    descriptor
        .get(scope, value_key.into())
        .map(Some)
        .ok_or(Failure::Thrown)
}

/// Whether `options`' `key` is truthy, as the Node module reads a flag
/// ([`read_option`]).
fn read_flag(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
    key: &str,
) -> Result<bool, Failure> {
    Ok(read_option(scope, options, key)?.is_some_and(|value| value.boolean_value(scope)))
}

/// `value` when it's a number holding an integer from `0` to `max`, never
/// converted, so a `Number` object or a string is none.
fn integer_in(value: v8::Local<'_, v8::Value>, max: u32) -> Option<u32> {
    let number = v8::Local::<v8::Number>::try_from(value).ok()?.value();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an integer from 0 to a u32, checked"
    )]
    let integer = number as u32;
    (number.fract() == 0.0 && (0.0..=f64::from(max)).contains(&number)).then_some(integer)
}

/// `options`' `key` as an integer from `0` to `max` ([`integer_in`]), none
/// when it's missing or `undefined`, else `invalid`'s `TypeError`
/// ([`read_option`]).
fn read_integer(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
    key: &str,
    max: u32,
    invalid: impl FnOnce() -> String,
) -> Result<Option<u32>, Failure> {
    let Some(value) = read_option(scope, options, key)?.filter(|value| !value.is_undefined())
    else {
        return Ok(None);
    };
    integer_in(value, max)
        .map(Some)
        .ok_or_else(|| Failure::Type(invalid()))
}

/// Whether `options` say to follow a final symlink, as the Node module
/// reads `options?.follow ?? default` ([`read_option`]).
fn read_follow(
    scope: &v8::PinScope<'_, '_>,
    options: v8::Local<'_, v8::Value>,
    default: bool,
) -> Result<bool, Failure> {
    Ok(read_option(scope, options, "follow")?
        .filter(|follow| !follow.is_null_or_undefined())
        .map_or(default, |follow| follow.boolean_value(scope)))
}

/// Whether an op's `error` is nothing at its path, the handle's directory
/// or the target.
fn is_missing(error: &sys::OpError) -> bool {
    matches!(error, sys::OpError::Handle(error) | sys::OpError::Target(error)
        if error.kind() == std::io::ErrorKind::NotFound)
}

/// A path requested beneath a handle, its `..` resolved by its text.
struct Lexical {
    /// The names beneath the handle, none of them `.` or `..`.
    segments: Vec<String>,
    /// Whether the request ended in `/`, `/.`, or `/..`, so the entry must
    /// be a directory, as the kernel reads a trailing `/`.
    dir: bool,
}

impl Lexical {
    /// The path the kernel resolves beneath the handle's directory: the
    /// names joined, `.` for none, and a trailing `/` for a directory.
    fn rel(&self) -> String {
        let mut rel = if self.segments.is_empty() {
            ".".to_owned()
        } else {
            self.segments.join("/")
        };
        if self.dir {
            rel.push('/');
        }
        rel
    }

    /// The absolute path it names beneath `dir`, the handle's, which an
    /// error names.
    fn path_beneath(&self, dir: &str) -> String {
        join(dir, &self.segments.join("/"))
    }
}

/// `requested`, a path that leaves the handle at `handle_path`, as the
/// absolute path it names: itself when absolute, else joined to the
/// handle's path, each `..` resolved by its text, never above `/`.
fn to_absolute_lexical(requested: &str, handle_path: &str) -> String {
    let base = if requested.starts_with('/') {
        ""
    } else {
        handle_path
    };
    let mut segments: Vec<&str> = Vec::new();
    for part in base.split('/').chain(requested.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            name => segments.push(name),
        }
    }
    format!("/{}", segments.join("/"))
}

/// `requested` resolved by its text beneath the handle at `handle_path`
/// ([`to_lexical`]), for another host module that resolves one by a handle's
/// rules: its names joined, empty for the handle's own directory, and the
/// absolute path it names.
pub(in crate::host) fn resolve_beneath(
    requested: &str,
    handle_path: &str,
) -> Result<(String, String), FsFault> {
    let lexical = to_lexical(requested, handle_path)?;
    let rel = lexical.segments.join("/");
    let target = join(handle_path, &rel);
    Ok((rel, target))
}

/// `requested` resolved by its text beneath the handle at `handle_path`, as
/// the Node module's `to_lexical_path` resolves it: an absolute path, or one
/// whose `..` climbs above the handle, is `outside_root`.
fn to_lexical(requested: &str, handle_path: &str) -> Result<Lexical, FsFault> {
    if requested.starts_with('/') {
        return Err(FsFault::outside(
            requested,
            format!("absolute path {requested}"),
        ));
    }
    let parts: Vec<&str> = requested.split('/').collect();
    let mut segments: Vec<String> = Vec::new();
    for part in &parts {
        match *part {
            "" | "." => {}
            ".." => {
                if segments.pop().is_none() {
                    return Err(FsFault::outside(
                        requested,
                        format!("{requested} climbs above {handle_path}"),
                    ));
                }
            }
            name => segments.push(name.to_owned()),
        }
    }
    let dir = !segments.is_empty() && matches!(parts.last(), Some(&("" | "." | "..")));
    Ok(Lexical { segments, dir })
}

/// What a failed op beneath a handle at `handle_path` throws: leaving the
/// handle's directory, or its directory now reached through a symlink, is
/// `outside_root` about `requested`; anything else is the kind the OS
/// said, about `target`, the absolute path.
fn op_failure(error: sys::OpError, requested: &str, handle_path: &str, target: &str) -> Failure {
    match error {
        sys::OpError::Handle(error) if is_handle_moved(&error) => {
            Failure::outside(requested, moved_handle(handle_path, &error))
        }
        sys::OpError::Target(error) if sys::is_escape(&error) => {
            Failure::outside(requested, left_handle(requested, handle_path, &error))
        }
        sys::OpError::Handle(error) | sys::OpError::Target(error) => Failure::io(target, &error),
        sys::OpError::Refused(roots::HoldsARoot) => holds_a_root_failure(target),
    }
}

/// Whether `error`, from opening a handle's own directory, is a symlink on
/// its path now, which none was as the handle was made.
fn is_handle_moved(error: &std::io::Error) -> bool {
    sys::is_escape(error) || sys::is_symlink_refused(error)
}

/// Why a handle's path is `outside_root` when a symlink is on the way to the
/// handle's own directory now.
fn moved_handle(handle_path: &str, error: &std::io::Error) -> String {
    format!("{handle_path} is reached through a symlink now: {error}")
}

/// Why `requested` is `outside_root` when it left the handle as it resolved.
fn left_handle(requested: &str, handle_path: &str, error: &std::io::Error) -> String {
    format!("{requested} resolves outside {handle_path}: {error}")
}

/// `io_error` about `target`, which the rule for a root's directory
/// refused to remove or move ([`roots::Held`]): it is or holds a root's
/// directory.
fn holds_a_root_failure(target: &str) -> Failure {
    Failure::Fs {
        kind: FsErrorKind::IoError,
        path: target.to_owned(),
        cause: Some(format!("{target} is or holds a root of the run")),
    }
}

/// `io_error` about `from`, which the rule for a root's directory refused
/// to rename to `to` ([`roots::Held`]): the run's grants allow more there
/// than where it is.
fn gains_scope_failure(from: &str, to: &str) -> Failure {
    Failure::Fs {
        kind: FsErrorKind::IoError,
        path: from.to_owned(),
        cause: Some(format!(
            "{from} -> {to} would move it where the run's grants allow more than where it is"
        )),
    }
}

/// Declares [`FsErrorKind`] from one list of its variants, each with the
/// name an `FsError` carries, so `FsErrorKind::ALL` can't miss one.
macro_rules! fs_error_kinds {
    ($($(#[doc = $doc:literal])* $variant:ident => $name:expr,)*) => {
        /// The `kind` of an `FsError`, the closed set `fs_error.ts`'s
        /// `FsErrorKind` declares.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum FsErrorKind {
            $($(#[doc = $doc])* $variant,)*
        }

        impl FsErrorKind {
            /// Every kind, in the order declared.
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$variant),*];

            /// The name an `FsError` carries as its `kind`, as the Node
            /// module names it.
            const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

fs_error_kinds! {
    /// Nothing at the path.
    NotFound => "not_found",
    /// An entry already at the path.
    AlreadyExists => "already_exists",
    /// The OS refused the access.
    PermissionDenied => "permission_denied",
    /// A directory was needed and the entry is none.
    NotADirectory => "not_a_directory",
    /// The entry is a directory where one isn't allowed.
    IsADirectory => "is_a_directory",
    /// A directory to remove or replace holds entries.
    NotEmpty => "not_empty",
    /// A path that would leave its handle.
    OutsideRoot => "outside_root",
    /// A reach outside what the run granted.
    NotGranted => NOT_GRANTED,
    /// The filesystem has no space left (`ENOSPC`).
    NoSpace => "no_space",
    /// Every failure without a kind of its own.
    IoError => "io_error",
}

/// The name of an entry's kind, as the Node module's `FileKind` names it.
const fn file_kind_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::File => "file",
        FileKind::Directory => "directory",
        FileKind::Symlink => "symlink",
        FileKind::Other => "other",
    }
}

/// The `FsError` kind of `error`, as the Node module maps an OS code.
fn kind_of(error: &std::io::Error) -> FsErrorKind {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => FsErrorKind::NotFound,
        ErrorKind::AlreadyExists => FsErrorKind::AlreadyExists,
        ErrorKind::PermissionDenied => FsErrorKind::PermissionDenied,
        ErrorKind::NotADirectory => FsErrorKind::NotADirectory,
        ErrorKind::IsADirectory => FsErrorKind::IsADirectory,
        ErrorKind::DirectoryNotEmpty => FsErrorKind::NotEmpty,
        ErrorKind::StorageFull => FsErrorKind::NoSpace,
        _ => FsErrorKind::IoError,
    }
}

#[cfg(test)]
mod tests;
