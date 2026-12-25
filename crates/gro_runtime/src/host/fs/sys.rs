//! The calls each op makes, over owned arguments: a root's descriptor,
//! shared by count, the paths as Rust text, a write's bytes copied out of
//! V8's heap, and the roots a rename or a remove checks its ends against
//! ([`Held`]), so none borrows V8's heap and any can move to another
//! thread. A read's open does too, and the [`Reading`] it returns can move;
//! the read into the buffer V8 allocated, which isn't `Send`, is made on
//! the isolate's thread. An open file's descriptor is the run's, shared by
//! an `Rc`, so the methods of [`super::files`] call on it there.

#![expect(
    clippy::needless_pass_by_value,
    reason = "each op owns what it's given, so it can move to another thread as it is"
)]

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use gro_sys::beneath::Reading;
use gro_sys::beneath::{self, Create, FileKind, FinalLink, Last, Links, OpenAs};

use super::roots::{Held, HoldsARoot, MoveRefusal, RenameEnd};

/// What `stat` reported of an entry.
pub struct Info {
    /// What it is.
    pub kind: FileKind,
    /// Its size in bytes.
    pub size: f64,
    /// Its modification time in milliseconds since the epoch, as Node's
    /// `mtimeMs`.
    pub mtime_ms: f64,
    /// Its permission bits, without the file type's.
    pub mode: u32,
    /// Its count of hard links, as Node's `nlink`.
    pub nlink: f64,
}

/// An entry of a listed directory.
pub struct Listed {
    /// Its name, the kernel's bytes.
    pub name: OsString,
    /// What it is, a symlink never followed.
    pub kind: FileKind,
}

/// An op's failure: opening the handle's directory beneath its root,
/// resolving the target beneath that or acting on it, or the rule for a
/// root's directory refusing it.
pub enum OpError {
    /// The handle's directory's open failed.
    Handle(io::Error),
    /// The target's resolution, or the call on it, failed.
    Target(io::Error),
    /// The target is a root's directory or holds one ([`Held`]).
    Refused(HoldsARoot),
}

/// A rename's failure, by the end it's of.
pub enum RenameError {
    /// The handle's directory's open failed.
    Handle(io::Error),
    /// An end's parent's open, its real path's read, or the rename failed,
    /// of `end`, as the Node module names it.
    At { end: RenameEnd, error: io::Error },
    /// The rule for a root's directory refused it ([`Held::movable`]).
    Refused(MoveRefusal),
}

/// A copy's failure: opening the handle's directory, or a call, named at
/// the end the Node module names for it ([`copy`]).
pub enum CopyError {
    /// The handle's directory's open failed.
    Handle(io::Error),
    /// A call failed, named at `end`.
    At { end: RenameEnd, error: io::Error },
}

/// Where a copy's failed call was, which decides the end its failure names
/// ([`copy`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyCall {
    /// The source's open or read.
    Source,
    /// The way to the destination: its names resolved, its final symlink
    /// followed where the Node module follows it, before anything is made.
    Way,
    /// The destination's open, made, or written, its way resolved.
    Destination,
}

/// A copy's failed call, by where it was.
type Failed = (CopyCall, io::Error);

/// What [`open_in_root`] opens a path as.
#[derive(Clone, Copy)]
pub enum Opened {
    /// A directory, anything else failing with `ENOTDIR`.
    Directory,
    /// An entry of any kind.
    Entry,
}

/// That the kernel serves `openat2`.
pub fn check() -> io::Result<()> {
    beneath::check_openat2()
}

/// A root's descriptor, opened by its real path.
pub fn open_root(dir: &Path) -> io::Result<OwnedFd> {
    beneath::open_root(dir)
}

/// Whether `error` is a path leaving the directory it resolved
/// beneath.
pub fn is_escape(error: &io::Error) -> bool {
    beneath::is_escape(error)
}

/// Whether `error` is a symlink refused on a path resolved with
/// none allowed.
pub fn is_symlink_refused(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::ELOOP)
}

/// The metadata of the directory at `rel` beneath `root`, a
/// symlink anywhere on the way refused.
pub fn dir_metadata(root: &OwnedFd, rel: &Path) -> io::Result<std::fs::Metadata> {
    let fd = beneath::open(root.as_fd(), rel, OpenAs::Directory, Links::Refused)?;
    std::fs::File::from(fd).metadata()
}

/// The directory an op on a handle acts in: its root's, or the handle's
/// directory opened beneath it.
struct HandleDir<'r> {
    /// The root's descriptor.
    root: BorrowedFd<'r>,
    /// The handle's directory, none for the root's own.
    opened: Option<OwnedFd>,
}

impl<'r> HandleDir<'r> {
    /// The handle's directory at `beneath` the root `root`, opened, or
    /// the root's own for none: its path is real, so a symlink on it,
    /// one swapped in since, is refused.
    fn open(root: &'r OwnedFd, beneath: &str) -> io::Result<Self> {
        let root = root.as_fd();
        let opened = if beneath.is_empty() {
            None
        } else {
            Some(beneath::open(
                root,
                Path::new(beneath),
                OpenAs::Directory,
                Links::Refused,
            )?)
        };
        Ok(Self { root, opened })
    }

    /// Its descriptor, borrowed.
    fn fd(&self) -> BorrowedFd<'_> {
        self.opened.as_ref().map_or(self.root, AsFd::as_fd)
    }
}

/// The handle's directory at `beneath` the root `root`, opened as
/// [`HandleDir`] opens it, as a descriptor of its own: the root's own
/// duplicated for none.
pub fn open_handle_dir(root: &OwnedFd, beneath: &str) -> io::Result<OwnedFd> {
    match HandleDir::open(root, beneath)?.opened {
        Some(opened) => Ok(opened),
        None => root.try_clone(),
    }
}

/// The entry at `rel` beneath the handle's directory, at `beneath`
/// the root, its final symlink followed when `follow` says.
pub fn stat(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    follow: bool,
) -> Result<Info, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let final_link = if follow {
        FinalLink::Follow
    } else {
        FinalLink::Keep
    };
    let stat = beneath::stat(dir, Path::new(&rel), final_link).map_err(OpError::Target)?;
    Ok(info_of(&stat))
}

/// What the open `file` is now, read from its descriptor
/// ([`beneath::stat_file`]).
pub fn stat_file(file: &std::fs::File) -> io::Result<Info> {
    beneath::stat_file(file).map(|stat| info_of(&stat))
}

/// `stat` as `stat` reports it.
fn info_of(stat: &beneath::Stat) -> Info {
    #[expect(
        clippy::cast_precision_loss,
        reason = "Node's `size` and `nlink` are the same doubles"
    )]
    let (size, nlink) = (stat.size as f64, stat.nlink as f64);
    Info {
        kind: stat.kind,
        size,
        mtime_ms: stat.mtime_ms(),
        mode: stat.mode,
        nlink,
    }
}

/// The regular file at `rel` beneath the handle's directory, at
/// `beneath` the root, opened to read to its end; anything else,
/// and a file that reports more than the most a read takes, is
/// refused before a byte is read.
pub fn open_read(root: Arc<OwnedFd>, beneath: String, rel: String) -> Result<Reading, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    beneath::open_read(dir, Path::new(&rel)).map_err(OpError::Target)
}

/// The target of the symlink at `rel` beneath the handle's
/// directory, at `beneath` the root, as stored; a final symlink
/// followed when `follow` says, which leaves no symlink to read.
pub fn read_link(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    follow: bool,
) -> Result<OsString, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let final_link = if follow {
        FinalLink::Follow
    } else {
        FinalLink::Keep
    };
    beneath::read_link(dir, Path::new(&rel), final_link).map_err(OpError::Target)
}

/// The entries of the directory at `rel` beneath the handle's
/// directory, at `beneath` the root, a final symlink followed, in
/// the kernel's order: each one's kind as the directory records it,
/// or, where it records none, as its own metadata says, a symlink
/// not followed. The directory's descriptor is closed before this
/// returns, whatever it returns.
pub fn list(root: Arc<OwnedFd>, beneath: String, rel: String) -> Result<Vec<Listed>, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let entries = beneath::read_dir(dir, Path::new(&rel)).map_err(OpError::Target)?;
    let mut listed = Vec::with_capacity(entries.len());
    for entry in entries {
        let kind = if let Some(kind) = entry.kind {
            kind
        } else {
            let named = Path::new(&rel).join(&entry.name);
            beneath::stat(dir, &named, FinalLink::Keep)
                .map_err(OpError::Target)?
                .kind
        };
        listed.push(Listed {
            name: entry.name,
            kind,
        });
    }
    Ok(listed)
}

/// The real path beneath the root, whose real path is
/// `root_path`, of the directory at `rel` beneath the handle's
/// directory, at `beneath` the root; none when the kernel's path
/// isn't beneath the root's ([`beneath::path_beneath`]).
pub fn open_dir(
    root: Arc<OwnedFd>,
    root_path: String,
    beneath: String,
    rel: String,
) -> Result<Option<OsString>, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let opened = beneath::open(dir, Path::new(&rel), OpenAs::Directory, Links::Beneath)
        .map_err(OpError::Target)?;
    beneath::path_beneath(root.as_fd(), Path::new(&root_path), opened.as_fd())
        .map_err(OpError::Target)
}

/// The permission bits a directory is made with when its maker names
/// none, less the process's umask, as Node's `mkdir` makes one.
pub(super) const DIR_MODE: u32 = 0o777;

/// Writes `bytes` to the regular file at `rel` beneath the handle's
/// directory, at `beneath` the root, a final symlink as `links` says:
/// replacing what it held, or made with `mode` (less the
/// process's umask) when missing; with [`Create::New`], only made, any
/// entry there failing with `EEXIST`. Anything but a regular file is
/// refused before a byte is written ([`OpenAs::Write`]), though a
/// file's contents are emptied as it opens, before the write, as
/// Node's `writeFile` empties them.
pub fn write(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    bytes: Vec<u8>,
    create: Create,
    mode: u32,
    links: Links,
) -> Result<(), OpError> {
    use std::io::Write as _;

    let how = OpenAs::Write {
        create,
        append: false,
        mode,
    };
    open_file(root, beneath, rel, how, links)?
        .write_all(&bytes)
        .map_err(OpError::Target)
}

/// Replaces the file at `rel` beneath the handle's directory, at
/// `beneath` the root, with one holding `bytes`, whole or not at all: a
/// fresh file beside it, under a name of its own and a random tail, made
/// exclusively with no symlink followed, is written, flushed to storage,
/// and renamed over it, then the directory is flushed, so a reader, and the
/// file after a crash, holds the old contents or the new, never part of
/// either. The new file has `mode` (less the process's umask) where it's
/// given, else the bits of the file it replaces (`& 0o777`), set as they
/// are, else [`super::writes::FILE_MODE`] less the umask.
///
/// The entry at `rel`, its final symlink kept, is a regular file or nothing:
/// a symlink is refused, never followed nor replaced, a directory is
/// `EISDIR`, as is a name a `/` follows, and a FIFO, a socket, or a device
/// is refused, each before anything is
/// made, with an error of no OS code but the directory's. What's renamed
/// over is the entry the name holds at the rename, so a hard link's other
/// names keep the old contents. A step that fails removes the fresh file,
/// best effort, and is the failure. The directory is opened for its flush
/// before anything is made, so only the flush's own I/O error can follow
/// the rename, a failure with the file already replaced. The new file is
/// the process's, its owner and group, and none of the old file's ACLs or
/// extended attributes.
pub fn write_atomic(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    bytes: Vec<u8>,
    mode: Option<u32>,
) -> Result<(), OpError> {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    if rel.ends_with('/') || rel == "." {
        // a name a `/` follows, or the handle's own, is a directory's, as
        // the kernel's open of one to write answers
        return Err(OpError::Target(io::Error::from_raw_os_error(libc::EISDIR)));
    }
    let target = Last::open(handle.fd(), Path::new(&rel)).map_err(OpError::Target)?;
    let kept = match target.stat() {
        Ok(stat) => match stat.kind {
            FileKind::File => Some(stat.mode & 0o777),
            FileKind::Directory => {
                return Err(OpError::Target(io::Error::from_raw_os_error(libc::EISDIR)));
            }
            FileKind::Symlink => return Err(OpError::Target(io::Error::other(ATOMIC_SYMLINK))),
            FileKind::Other => return Err(OpError::Target(io::Error::other(ATOMIC_NOT_REGULAR))),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(OpError::Target(error)),
    };
    let parent = target.parent().unwrap_or_else(|| handle.fd());
    // opened before anything is made, so a directory that can't be read
    // fails before the replace, never after it
    let flushed = beneath::open_dir_to_sync(parent, Path::new(".")).map_err(OpError::Target)?;
    // the last component of `rel`, UTF-8 as `rel` is, which `target` names
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    // made with the bits it ends with, or narrower by the umask, so it's
    // never wider than those, even for a moment
    let made_mode = mode.or(kept).unwrap_or(super::writes::FILE_MODE);
    let (beside, file) = make_beside(parent, name, made_mode).map_err(OpError::Target)?;
    let temp = Last::open(parent, Path::new(&beside)).map_err(OpError::Target)?;
    let written = (|| {
        let mut file = file;
        if let (None, Some(kept)) = (mode, kept) {
            file.set_permissions(std::fs::Permissions::from_mode(kept))?;
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        temp.rename_to(&target)
    })();
    if let Err(error) = written {
        // best effort: the write's error is the one reported
        let _ = temp.remove_file();
        return Err(OpError::Target(error));
    }
    flushed.sync_all().map_err(OpError::Target)
}

/// The cause of an atomic write refused for a final symlink.
const ATOMIC_SYMLINK: &str =
    "a symlink, which an atomic write neither follows nor replaces: write its target's path";

/// The cause of an atomic write refused for a FIFO, a socket, or a device.
const ATOMIC_NOT_REGULAR: &str =
    "not a regular file (a FIFO, a socket, or a device), which an atomic write doesn't replace";

/// How long the part of a fresh file's name taken from the name it's
/// beside may be, in bytes, so the whole stays under Linux's `NAME_MAX`.
const BESIDE_NAME_MAX: usize = 200;

/// A fresh file in `dir` beside the entry `name`, made exclusively with
/// `mode` (less the process's umask) and no symlink followed, and its name:
/// `.`, `name` cut to at most [`BESIDE_NAME_MAX`] bytes at a character's
/// end, `.`, six letters from the OS's random source, then `.tmp`, another
/// six tried while a name is taken, as [`make_temp`] tries them.
fn make_beside(
    dir: BorrowedFd<'_>,
    name: &str,
    mode: u32,
) -> io::Result<(OsString, std::fs::File)> {
    use std::os::unix::ffi::OsStringExt as _;

    let end = (0..=name.len().min(BESIDE_NAME_MAX))
        .rev()
        .find(|end| name.is_char_boundary(*end))
        .unwrap_or(0);
    let stem = &name.as_bytes()[..end];
    for _ in 0..TEMP_TRIES {
        let mut beside = Vec::with_capacity(stem.len() + 12);
        beside.push(b'.');
        beside.extend_from_slice(stem);
        beside.push(b'.');
        beside.extend_from_slice(&random_letters()?);
        beside.extend_from_slice(b".tmp");
        let beside = OsString::from_vec(beside);
        let how = OpenAs::Write {
            create: Create::New,
            append: false,
            mode,
        };
        match beneath::open(dir, Path::new(&beside), how, Links::Refused) {
            Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {}
            opened => return Ok((beside, std::fs::File::from(opened?))),
        }
    }
    Err(io::Error::from_raw_os_error(libc::EEXIST))
}

/// Makes the directory at `rel` beneath the handle's directory, at
/// `beneath` the root, `rel` as the lexical path spells it (`.` for the
/// handle's own, which is there, and a trailing `/` kept): with
/// `recursive`, each directory missing on the way too, each made with
/// `mode` less the process's umask, as Node's `mkdir` makes them. An entry already
/// there is judged as through the Node module: a final symlink is
/// followed beneath the handle, as the Node module's confinement follows
/// it, so a `stat` of the entry that fails for anything but nothing there
/// is the failure (one that leaves the handle as leaving it, a loop, a
/// target through a file); with `recursive`, as Node's recursive `mkdir`
/// judges it, a directory passes, and a `stat` that finds nothing is the
/// failure too (`ENOENT` for a dangling symlink); with `exists_ok`, as
/// the Node module's check judges it, a `stat` of the path as given, its
/// trailing `/` kept, passes on a directory, and is the failure when it
/// fails for anything but nothing there (`ENOTDIR` for a file named with
/// a `/`); anything else fails with `EEXIST`.
pub fn mkdir(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    recursive: bool,
    exists_ok: bool,
    mode: u32,
) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let name = rel.trim_end_matches('/');
    let made = if name == "." {
        Err(io::Error::from_raw_os_error(libc::EEXIST))
    } else if recursive {
        mkdir_all(dir, name, mode)
    } else {
        Last::open(dir, Path::new(name)).and_then(|last| last.mkdir(mode))
    };
    let error = match made {
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => error,
        made => return made.map_err(OpError::Target),
    };
    match beneath::stat(dir, Path::new(name), FinalLink::Follow) {
        Err(found) if recursive || found.kind() != io::ErrorKind::NotFound => {
            return Err(OpError::Target(found));
        }
        Ok(stat) if recursive && stat.kind == FileKind::Directory => return Ok(()),
        _ => {}
    }
    if exists_ok {
        match beneath::stat(dir, Path::new(&rel), FinalLink::Follow) {
            Ok(stat) if stat.kind == FileKind::Directory => return Ok(()),
            Err(found) if found.kind() != io::ErrorKind::NotFound => {
                return Err(OpError::Target(found));
            }
            _ => {}
        }
    }
    Err(OpError::Target(error))
}

/// What `dir` holds by the name `name`, its final symlink kept, as the
/// kernel reports it now: the entry's kind, or `None` for nothing there; a
/// review signal's input, so any other error is the caller's to read as
/// not knowing.
pub(super) fn entry_kind(dir: BorrowedFd<'_>, name: &str) -> io::Result<Option<FileKind>> {
    match beneath::stat(dir, Path::new(name), FinalLink::Keep) {
        Ok(stat) => Ok(Some(stat.kind)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Makes the directory at `rel`, names joined by `/`, beneath `dir`,
/// and each directory missing on the way, each with `mode` less the
/// process's umask, as Node's recursive
/// `mkdir` does: the whole path first, then, while a parent is
/// missing, the path a name shorter, until one is made or found,
/// then each after it. A directory found on the way, a final symlink
/// followed beneath, is passed; anything else there is `ENOTDIR`,
/// and at the end, `EEXIST`.
fn mkdir_all(dir: BorrowedFd<'_>, rel: &str, mode: u32) -> io::Result<()> {
    let names: Vec<&str> = rel.split('/').collect();
    let make = |count: usize| {
        let path = names[..count].join("/");
        Last::open(dir, Path::new(&path)).and_then(|last| last.mkdir(mode))
    };
    // what's there at a prefix the path runs through
    let through = |count: usize, error: io::Error| {
        let path = names[..count].join("/");
        match beneath::stat(dir, Path::new(&path), FinalLink::Follow) {
            Ok(stat) if stat.kind == FileKind::Directory => Ok(()),
            Err(found) if beneath::is_escape(&found) => Err(found),
            _ if count == names.len() => Err(error),
            _ => Err(io::Error::from_raw_os_error(libc::ENOTDIR)),
        }
    };
    let mut made = names.len();
    loop {
        match make(made) {
            Ok(()) => break,
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) && made > 1 => {
                made -= 1;
            }
            Err(error) if error.raw_os_error() == Some(libc::EEXIST) && made < names.len() => {
                through(made, error)?;
                break;
            }
            Err(error) => return Err(error),
        }
    }
    for count in made + 1..=names.len() {
        match make(count) {
            Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {
                through(count, error)?;
            }
            made => made?,
        }
    }
    Ok(())
}

/// Sets the permission bits of the entry at `rel` beneath the handle's
/// directory, at `beneath` the root, a final symlink followed beneath, to
/// `mode` ([`beneath::set_mode`]).
pub fn set_mode(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    mode: u32,
) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    beneath::set_mode(handle.fd(), Path::new(&rel), mode).map_err(OpError::Target)
}

/// The regular file at `rel` beneath the handle's directory, at `beneath`
/// the root, opened as `how` and `links` say ([`beneath::open`]), to hold:
/// anything but a regular file is refused before it's returned, and a final
/// symlink `links` doesn't follow with [`UNFOLLOWED_SYMLINK`].
pub fn open_file(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    how: OpenAs,
    links: Links,
) -> Result<std::fs::File, OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    beneath::open(handle.fd(), Path::new(&rel), how, links)
        .map(std::fs::File::from)
        .map_err(|error| {
            // a loop earlier on the path fails the same way, so the entry is read
            let unfollowed = links == Links::NotFinal
                && is_symlink_refused(&error)
                && Last::open(handle.fd(), Path::new(&rel))
                    .and_then(|last| last.stat())
                    .is_ok_and(|stat| stat.kind == FileKind::Symlink);
            OpError::Target(if unfollowed {
                io::Error::other(UNFOLLOWED_SYMLINK)
            } else {
                error
            })
        })
}

/// The cause of an open refused for a final symlink it doesn't follow, as
/// the Node module words it.
const UNFOLLOWED_SYMLINK: &str = "a symlink, followed only with `follow: true`";

/// Flushes the directory at `rel` beneath the handle's directory, at
/// `beneath` the root, to its storage ([`beneath::sync_dir`]).
pub fn sync_dir(root: Arc<OwnedFd>, beneath: String, rel: String) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    beneath::sync_dir(handle.fd(), Path::new(&rel)).map_err(OpError::Target)
}

/// Sets the access and modification times of the entry at `rel` beneath
/// the handle's directory, at `beneath` the root, `atime` and `mtime`
/// since the epoch: of the entry a final symlink leads to beneath when
/// `follow` says, else of the entry the path names, a symlink itself
/// ([`beneath::set_times`]).
pub fn set_times(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    follow: bool,
    atime: std::time::Duration,
    mtime: std::time::Duration,
) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let final_link = if follow {
        FinalLink::Follow
    } else {
        FinalLink::Keep
    };
    beneath::set_times(handle.fd(), Path::new(&rel), final_link, atime, mtime)
        .map_err(OpError::Target)
}

/// Makes a symlink at `rel` beneath the handle's directory, at `beneath`
/// the root, pointing at `target`, stored as it is and never resolved; the
/// last component is never followed, so any entry there fails with
/// `EEXIST` ([`Last::symlink`]), the handle's own directory (`.`) among
/// them once it has opened.
pub fn symlink(
    root: Arc<OwnedFd>,
    beneath: String,
    rel: String,
    target: String,
) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    if rel == "." {
        return Err(OpError::Target(io::Error::from_raw_os_error(libc::EEXIST)));
    }
    Last::open(handle.fd(), Path::new(&rel))
        .and_then(|last| last.symlink(target.as_ref()))
        .map_err(OpError::Target)
}

/// The real path of `last`'s entry, as text: its parent's real path,
/// the handle's directory's, `handle_path`, for one in it, else read
/// beneath the root at `root_path` ([`beneath::path_beneath`]), joined
/// with its name, slashes after it dropped.
fn real_end(
    root: &OwnedFd,
    root_path: &str,
    handle_path: &str,
    last: &Last<'_>,
) -> io::Result<String> {
    let parent = match last.parent() {
        None => handle_path.to_owned(),
        Some(parent) => {
            let found = beneath::path_beneath(root.as_fd(), Path::new(root_path), parent)?;
            let beneath = super::beneath_of(root_path, found).map_err(io::Error::other)?;
            super::join(root_path, &beneath)
        }
    };
    let name = last.name().to_string_lossy();
    Ok(super::join(&parent, name.trim_end_matches('/')))
}

/// Removes the entry at `rel` beneath the handle's directory, at
/// `beneath` the root, whose real path is `root_path`, the handle's
/// directory's `handle_path`: a final symlink removed, never its
/// target; a directory when it's empty, or with `recursive`, with
/// everything in it ([`Last::remove_tree`]). When `held` names roots
/// beneath the handle's directory, the entry's real path is read
/// through the directory the remove acts in, and one that is or
/// holds a root's directory is refused, before anything is removed.
pub fn remove(
    root: Arc<OwnedFd>,
    root_path: String,
    beneath: String,
    handle_path: String,
    rel: String,
    recursive: bool,
    held: Option<Held>,
) -> Result<(), OpError> {
    let handle = HandleDir::open(&root, &beneath).map_err(OpError::Handle)?;
    let dir = handle.fd();
    let last = Last::open(dir, Path::new(&rel)).map_err(OpError::Target)?;
    if let Some(held) = held {
        let real = real_end(&root, &root_path, &handle_path, &last).map_err(OpError::Target)?;
        held.removable(&real).map_err(OpError::Refused)?;
    }
    let removed = if recursive {
        last.remove_tree()
    } else {
        match last.remove_file() {
            // Linux's `unlink` refuses a directory with `EISDIR`
            Err(error) if error.raw_os_error() == Some(libc::EISDIR) => last.remove_dir(),
            removed => removed,
        }
    };
    removed.map_err(|error| OpError::Target(missing_first(&last, error)))
}

/// `error`, removing or renaming `last`'s entry, or the entry's absence where
/// a read-only mount refused the call: the kernel checks the mount before it
/// looks the entry up, so the refusal alone doesn't say whether it's there.
fn missing_first(last: &Last<'_>, error: io::Error) -> io::Error {
    if error.kind() != io::ErrorKind::ReadOnlyFilesystem {
        return error;
    }
    match last.stat() {
        Err(missing) if missing.kind() == io::ErrorKind::NotFound => missing,
        _ => error,
    }
}

/// Renames the entry at `from` beneath the handle's directory, at
/// `beneath` the root, whose real path is `root_path`, the handle's
/// directory's `handle_path`, to `to` beneath it, replacing what's
/// there as the kernel does; a symlink is moved, never its target.
/// When `held` names roots beneath the handle's directory, each
/// end's real path is read through the directory the rename acts in,
/// and [`Held::movable`] decides, before the rename.
///
/// A failure names an end as the Node module's does: a missing
/// entry or a non-directory on the way, which could be either end's,
/// the destination when the source is there (`lstat`, a slash after
/// it kept), else the source, but a source in a directory the run
/// can't search is that refusal ([`source_refused`]); any other failure
/// of the destination's parent's open, or of reading its real path, the
/// destination, and any other, the source.
pub fn rename(
    root: Arc<OwnedFd>,
    root_path: String,
    beneath: String,
    handle_path: String,
    from: String,
    to: String,
    held: Option<Held>,
) -> Result<(), RenameError> {
    let handle = HandleDir::open(&root, &beneath).map_err(RenameError::Handle)?;
    let dir = handle.fd();
    let at = |end: RenameEnd| move |error: io::Error| RenameError::At { end, error };
    let source = Last::open(dir, Path::new(&from)).map_err(at(RenameEnd::From))?;
    // which end a missing entry or a non-directory is of
    let named = |error: io::Error| {
        let either = matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR));
        let end = if either && source.stat().is_ok() {
            RenameEnd::To
        } else {
            RenameEnd::From
        };
        RenameError::At { end, error }
    };
    // a missing parent, or one that's no directory, could be either
    // end's, as the Node module confines the destination's no further;
    // anything else is the destination's
    let destination = Last::open(dir, Path::new(&to)).map_err(|error| {
        if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR)) {
            source_refused(dir, &source, Path::new(&to), &error).map_or_else(
                || named(error),
                |refused| RenameError::At {
                    end: RenameEnd::From,
                    error: refused,
                },
            )
        } else {
            RenameError::At {
                end: RenameEnd::To,
                error,
            }
        }
    })?;
    if let Some(held) = held {
        let from =
            real_end(&root, &root_path, &handle_path, &source).map_err(at(RenameEnd::From))?;
        let to =
            real_end(&root, &root_path, &handle_path, &destination).map_err(at(RenameEnd::To))?;
        held.movable(&from, &to).map_err(RenameError::Refused)?;
    }
    source
        .rename_to(&destination)
        .map_err(|error| named(missing_first(&source, error)))
}

/// The refusal of a rename's `source`, in a directory the run can't
/// search, where the destination `to` beneath `dir` failed its parent's
/// open with `failed`, a missing entry or a non-directory: the kernel's
/// rename walks the source's directory first, and the Node module, which
/// confines the destination before the rename, reaches it unless that
/// confinement refuses first, as it does a non-directory on the way to the
/// destination's directory, or a symlink to one, but not that directory
/// missing, nor a file there named with no symlink on the way.
fn source_refused(
    dir: BorrowedFd<'_>,
    source: &Last<'_>,
    to: &Path,
    failed: &io::Error,
) -> Option<io::Error> {
    let refused = source
        .stat()
        .err()
        .filter(|error| error.raw_os_error() == Some(libc::EACCES))?;
    let reached = failed.raw_os_error() == Some(libc::ENOENT) || {
        let text = to.as_os_str().to_string_lossy();
        let parent = text
            .trim_end_matches('/')
            .rsplit_once('/')
            .map_or(".", |(parent, _)| parent);
        beneath::open(dir, Path::new(parent), OpenAs::Path, Links::Refused).is_ok()
    };
    reached.then_some(refused)
}

/// Copies the entry at `from` beneath the handle's directory, at `beneath`
/// the root, whose real path is `root_path`, to `to` beneath it, a final
/// symlink at `from` followed beneath and one at `to` followed only when
/// `follow`, else refused with [`UNFOLLOWED_SYMLINK`], naming the
/// destination: a regular file over what's at `to`,
/// the same file left as it is ([`copy_file`]); or, with `recursive`, a
/// directory and everything in it, its symlinks copied as links
/// ([`copy_tree`]).
///
/// A failure is named as the Node module names it: a path leaving the
/// handle at the end whose open left it; a missing entry or a
/// non-directory on the way, which could be either end's, the destination
/// when the source is there (`lstat`, a slash after it kept), else the
/// source; any other failure on the way to the destination, its final
/// symlink followed where [`way_failure`] says, a loop, a name too long,
/// or a directory it can't search, but not the builtin's own descriptors
/// running out, the destination; and any other, the source, a copy refused
/// among them.
pub fn copy(
    root: Arc<OwnedFd>,
    root_path: String,
    beneath: String,
    from: String,
    to: String,
    recursive: bool,
    follow: bool,
) -> Result<(), CopyError> {
    let handle = HandleDir::open(&root, &beneath).map_err(CopyError::Handle)?;
    let dir = handle.fd();
    let (from, to) = (Path::new(&from), Path::new(&to));
    let copied = if recursive {
        copy_tree(&root, &root_path, dir, from, to, follow)
    } else {
        // nothing is made before the destination's open, so the way read
        // after its failure is the way it took; a `/` after `to` leaves its
        // final symlink to the open, as the Node module's confinement does
        let end = if is_slashed(to) {
            WayEnd::Parent
        } else if follow {
            WayEnd::Followed
        } else {
            WayEnd::Kept
        };
        copy_file(dir, from, dir, to, final_links(follow)).map_err(|(call, error)| {
            if call == CopyCall::Destination && way_failure(dir, to, end).is_some() {
                (CopyCall::Way, error)
            } else {
                (call, error)
            }
        })
    };
    copied.map_err(|(call, error)| {
        let either = matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR));
        let names_to = if beneath::is_escape(&error) {
            call != CopyCall::Source
        } else if either {
            beneath::stat(dir, from, FinalLink::Keep).is_ok()
        } else {
            // the builtin's own descriptors running out is no failure of the
            // way, which the Node module walks holding none
            call == CopyCall::Way
                && !matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE))
        };
        let end = if names_to {
            RenameEnd::To
        } else {
            RenameEnd::From
        };
        CopyError::At { end, error }
    })
}

/// Whether `to` ends in `/`, naming a directory, as a lexical path holds
/// a trailing `/`, `/.`, or `/..`.
fn is_slashed(to: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt as _;

    to.as_os_str().as_bytes().ends_with(b"/")
}

/// How far [`way_failure`] reads the way to a copy's destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WayEnd {
    /// To the entry, its final symlink followed.
    Followed,
    /// To the entry, a final symlink there kept, never followed.
    Kept,
    /// To its parent alone.
    Parent,
}

/// What fails on the way to `to` beneath `dir`, as the Node module's
/// confinement of a copy's destination meets it before anything is made:
/// its names resolved as far as `end` says. Nothing there is no failure,
/// since a copy makes it.
fn way_failure(dir: BorrowedFd<'_>, to: &Path, end: WayEnd) -> Option<io::Error> {
    let (way, links) = match end {
        WayEnd::Followed => (to, Links::Beneath),
        WayEnd::Kept => (to, Links::NotFinal),
        WayEnd::Parent => (
            to.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
            Links::Beneath,
        ),
    };
    match beneath::open(dir, way, OpenAs::Path, links) {
        Err(error) if error.raw_os_error() != Some(libc::ENOENT) => Some(error),
        _ => None,
    }
}

/// How a copy's destination is opened: its final symlink followed beneath
/// when `follow`, else refused.
const fn final_links(follow: bool) -> Links {
    if follow {
        Links::Beneath
    } else {
        Links::NotFinal
    }
}

/// A copy refused for the final symlink at its destination, which it
/// wasn't asked to follow, a failure of the way there.
fn unfollowed() -> Failed {
    (CopyCall::Way, io::Error::other(UNFOLLOWED_SYMLINK))
}

/// The failure of a call at the source.
const fn at_source(error: io::Error) -> Failed {
    (CopyCall::Source, error)
}

/// The failure of a call at the destination, its way resolved.
const fn at_destination(error: io::Error) -> Failed {
    (CopyCall::Destination, error)
}

/// A copy refused for `why`, a failure with no OS code, which no grant
/// lets through.
fn refused(why: &str) -> Failed {
    at_source(io::Error::other(why.to_owned()))
}

/// The permission bits a copy gives its destination: its source's, less
/// the setuid, setgid, and sticky bits, as no write makes them.
fn copied_mode(metadata: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    metadata.mode() & 0o777
}

/// Makes the directory at `path` beneath `dir` for a copy to fill, with
/// `mode`, the bits it ends with, and all of its owner's, which adding its
/// entries takes, less the process's umask. So a copy that's running or
/// failed leaves it no bit for anyone but its owner that `mode` lacks.
fn make_copied_dir(dir: BorrowedFd<'_>, path: &Path, mode: u32) -> Result<(), Failed> {
    Last::open(dir, path)
        .and_then(|last| last.mkdir(mode | 0o700))
        .map_err(at_destination)
}

/// Copies the regular file at `from` beneath `from_dir` to `to` beneath
/// `to_dir`, a final symlink at `from` followed beneath and one at `to` as
/// `links` says, refused as [`unfollowed`]: the destination opened
/// without emptying it, made with the source's permission bits when
/// missing; nothing done when it's the source itself; else emptied, given
/// the source's permission bits, and written. Anything but a regular file
/// at either end is refused before a byte is written
/// ([`OpenAs::Overwrite`]): a directory with `EISDIR`.
fn copy_file(
    from_dir: BorrowedFd<'_>,
    from: &Path,
    to_dir: BorrowedFd<'_>,
    to: &Path,
    links: Links,
) -> Result<(), Failed> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    let source = beneath::open(from_dir, from, OpenAs::Read, Links::Beneath).map_err(at_source)?;
    let source = std::fs::File::from(source);
    let metadata = source.metadata().map_err(at_source)?;
    let mode = copied_mode(&metadata);
    let destination =
        beneath::open(to_dir, to, OpenAs::Overwrite { mode }, links).map_err(|error| {
            // a loop earlier on the path fails the same way, so the entry is read
            let refused = links == Links::NotFinal
                && is_symlink_refused(&error)
                && Last::open(to_dir, to)
                    .and_then(|last| last.stat())
                    .is_ok_and(|stat| stat.kind == FileKind::Symlink);
            if refused {
                unfollowed()
            } else {
                at_destination(error)
            }
        })?;
    let destination = std::fs::File::from(destination);
    let found = destination.metadata().map_err(at_destination)?;
    if (found.dev(), found.ino()) == (metadata.dev(), metadata.ino()) {
        return Ok(());
    }
    // the bits it has and the source lacks go before it's emptied, so one
    // whose bits the process can't set keeps its contents, and those the
    // source adds come after, so they never open what it held
    destination
        .set_permissions(std::fs::Permissions::from_mode(found.mode() & mode))
        .map_err(at_destination)?;
    destination.set_len(0).map_err(at_destination)?;
    write_copy(source, mode, destination)
}

/// Writes `source`'s bytes to `destination`, which is empty, given `mode`
/// first.
fn write_copy(
    mut source: std::fs::File,
    mode: u32,
    mut destination: std::fs::File,
) -> Result<(), Failed> {
    use std::os::unix::fs::PermissionsExt as _;

    destination
        .set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(at_destination)?;
    io::copy(&mut source, &mut destination)
        .map(|_| ())
        .map_err(at_destination)
}

/// Copies what's at `from` beneath `dir` to `to` beneath it, as Node's
/// `cp` does with `recursive` and `verbatimSymlinks`, but for a final
/// symlink at `to`, followed only when `follow` or before a `/`, else
/// refused as [`unfollowed`]; one at `from` is followed beneath, a dangling
/// one copied as the link, over a symlink at `to`: missing parents of
/// `to` made first, as a directory's are made; a file as [`copy_file`]
/// copies one, but over a directory, refused; a directory into `to`,
/// made, or merged into the directory there, but over anything else, onto
/// itself, or into itself by the real paths, refused ([`copy_entries`]);
/// a source of any other kind refused. The root, whose real path is
/// `root_path`, is the one `dir` lies beneath.
fn copy_tree(
    root: &OwnedFd,
    root_path: &str,
    dir: BorrowedFd<'_>,
    from: &Path,
    to: &Path,
    follow: bool,
) -> Result<(), Failed> {
    use std::os::unix::fs::MetadataExt as _;

    let source = match beneath::open(dir, from, OpenAs::Path, Links::Beneath) {
        Ok(source) => std::fs::File::from(source),
        Err(error) if error.raw_os_error() == Some(libc::ENOENT) => {
            // a dangling final symlink, which `cp` copies as the link
            return match beneath::stat(dir, from, FinalLink::Keep) {
                Ok(stat) if stat.kind == FileKind::Symlink => {
                    // the link is copied, never followed, so only a `/`
                    // after `to` follows its final symlink on the way
                    let end = if is_slashed(to) {
                        WayEnd::Followed
                    } else {
                        WayEnd::Parent
                    };
                    if let Some(error) = way_failure(dir, to, end) {
                        return Err((CopyCall::Way, error));
                    }
                    make_parents(dir, to)?;
                    let target =
                        beneath::read_link(dir, from, FinalLink::Keep).map_err(at_source)?;
                    copy_link(dir, to.as_os_str(), &target)
                }
                _ => Err(at_source(error)),
            };
        }
        Err(error) => return Err(at_source(error)),
    };
    let metadata = source.metadata().map_err(at_source)?;
    // a path-only open that doesn't follow a final symlink opens the link
    let links = final_links(follow || is_slashed(to));
    let destination = match beneath::open(dir, to, OpenAs::Path, links) {
        Ok(destination) => Some(std::fs::File::from(destination)),
        Err(error) if error.raw_os_error() == Some(libc::ENOENT) => None,
        // the first call to reach `to`, so its failure is the way's
        Err(error) => return Err((CopyCall::Way, error)),
    };
    let found = destination
        .as_ref()
        .map(std::fs::File::metadata)
        .transpose()
        .map_err(at_destination)?;
    if found.as_ref().is_some_and(std::fs::Metadata::is_symlink) {
        return Err(unfollowed());
    }
    if let Some(found) = &found
        && (found.dev(), found.ino()) == (metadata.dev(), metadata.ino())
    {
        return Err(refused("a copy's source and destination are one entry"));
    }
    if metadata.is_file() {
        if found.as_ref().is_some_and(std::fs::Metadata::is_dir) {
            return Err(refused("a copy can't replace a directory with a file"));
        }
        make_parents(dir, to)?;
        return copy_file(dir, from, dir, to, links);
    }
    if !metadata.is_dir() {
        return Err(refused("a copy copies a file, a directory, or a symlink"));
    }
    if found.as_ref().is_some_and(|found| !found.is_dir()) {
        return Err(refused("a copy can't replace a file with a directory"));
    }
    let source_real = real_of(root, root_path, source.as_fd()).map_err(at_source)?;
    let destination_real = destination
        .as_ref()
        .map_or_else(
            || planned_real(root, root_path, dir, to),
            |destination| real_of(root, root_path, destination.as_fd()),
        )
        .map_err(at_destination)?;
    if source_real == "/"
        || destination_real == source_real
        || destination_real
            .strip_prefix(&source_real)
            .is_some_and(|rest| rest.starts_with('/'))
    {
        return Err(refused(INTO_ITSELF));
    }
    let made = destination.is_none().then(|| copied_mode(&metadata));
    if let Some(mode) = made {
        make_parents(dir, to)?;
        make_copied_dir(dir, to, mode)?;
    }
    let source = beneath::open(dir, from, OpenAs::Directory, Links::Beneath).map_err(at_source)?;
    let destination = beneath::open(dir, to, OpenAs::Directory, links).map_err(at_destination)?;
    copy_entries(source.into(), destination.into(), made)
}

/// Why a tree copied into itself is refused.
const INTO_ITSELF: &str = "a copy can't copy a directory into itself";

/// What tells one entry from another, its device and inode.
type EntryId = (u64, u64);

fn entry_id(metadata: &std::fs::Metadata) -> EntryId {
    use std::os::unix::fs::MetadataExt as _;
    (metadata.dev(), metadata.ino())
}

/// A directory [`copy_entries`] is copying: its source's and its
/// destination's descriptors, the entries it has left, and the permission
/// bits its destination gets once they're copied, when the copy made it.
struct Copying {
    source: std::fs::File,
    destination: std::fs::File,
    left: Vec<beneath::DirEntry>,
    mode: Option<u32>,
}

/// Copies every entry of the directory `source` into `destination`, by an
/// explicit stack, never recursion, each entry acted on by its name in its
/// own directory's descriptor, no symlink followed (`RESOLVE_NO_SYMLINKS`),
/// as Node's `cp` judges each: a file over nothing, a file, or a symlink,
/// which is removed once the source is open; a directory made, given its
/// source's bits once it's copied, or merged into one there; a directory
/// refused before it's touched when it's one being filled, or would fill one
/// being copied, as a mount can make it without the paths telling; a symlink
/// copied as the link, its target as stored, over nothing or over a symlink,
/// and `EEXIST` over a file; any entry over a directory, or a directory over
/// anything else, refused, as is an entry of any other kind.
/// A failure names no entry inside, as each end's error is its own.
fn copy_entries(
    source: std::fs::File,
    destination: std::fs::File,
    mode: Option<u32>,
) -> Result<(), Failed> {
    // what each level of the stack is copying, then filling
    let mut entered = vec![(
        entry_id(&source.metadata().map_err(at_source)?),
        entry_id(&destination.metadata().map_err(at_destination)?),
    )];
    let left = beneath::read_dir(source.as_fd(), Path::new(".")).map_err(at_source)?;
    let mut stack = vec![Copying {
        source,
        destination,
        left,
        mode,
    }];
    while let Some(level) = stack.last_mut() {
        let Some(entry) = level.left.pop() else {
            entered.pop();
            if let Some(done) = stack.pop()
                && let Some(mode) = done.mode
            {
                beneath::set_mode(done.destination.as_fd(), Path::new("."), mode)
                    .map_err(at_destination)?;
            }
            continue;
        };
        let (from, to) = (level.source.as_fd(), level.destination.as_fd());
        let name = Path::new(&entry.name);
        let kind = match entry.kind {
            Some(kind) => kind,
            None => {
                beneath::stat(from, name, FinalLink::Keep)
                    .map_err(at_source)?
                    .kind
            }
        };
        let there = match beneath::stat(to, name, FinalLink::Keep) {
            Ok(stat) => Some(stat.kind),
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => None,
            Err(error) => return Err(at_destination(error)),
        };
        if there == Some(FileKind::Directory) && kind != FileKind::Directory {
            return Err(refused("a copy can't replace a directory"));
        }
        let next = match kind {
            FileKind::File => {
                let source =
                    beneath::open(from, name, OpenAs::Read, Links::Refused).map_err(at_source)?;
                let source = std::fs::File::from(source);
                let mode = copied_mode(&source.metadata().map_err(at_source)?);
                if there.is_some() {
                    Last::open(to, name)
                        .and_then(|last| last.remove_file())
                        .map_err(at_destination)?;
                }
                let how = OpenAs::Write {
                    create: Create::New,
                    append: false,
                    mode,
                };
                let made = beneath::open(to, name, how, Links::Refused).map_err(at_destination)?;
                write_copy(source, mode, std::fs::File::from(made))?;
                None
            }
            FileKind::Symlink => {
                let target = beneath::read_link(from, name, FinalLink::Keep).map_err(at_source)?;
                copy_link(to, name.as_os_str(), &target)?;
                None
            }
            FileKind::Directory => {
                if there.is_some_and(|there| there != FileKind::Directory) {
                    return Err(refused("a copy can't replace a file with a directory"));
                }
                let source = beneath::open(from, name, OpenAs::Directory, Links::Refused)
                    .map_err(at_source)?;
                let source = std::fs::File::from(source);
                let found = source.metadata().map_err(at_source)?;
                let copied = entry_id(&found);
                if entered.iter().any(|(_, filled)| *filled == copied) {
                    return Err(refused(INTO_ITSELF));
                }
                let mode = there.is_none().then(|| copied_mode(&found));
                if let Some(mode) = mode {
                    make_copied_dir(to, name, mode)?;
                }
                let destination = beneath::open(to, name, OpenAs::Directory, Links::Refused)
                    .map_err(at_destination)?;
                let destination = std::fs::File::from(destination);
                let filled = entry_id(&destination.metadata().map_err(at_destination)?);
                entered.push((copied, filled));
                if entered.iter().any(|(copied, _)| *copied == filled) {
                    return Err(refused(INTO_ITSELF));
                }
                let left = beneath::read_dir(source.as_fd(), Path::new(".")).map_err(at_source)?;
                Some(Copying {
                    source,
                    destination,
                    left,
                    mode,
                })
            }
            FileKind::Other => {
                return Err(refused("a copy copies a file, a directory, or a symlink"));
            }
        };
        stack.extend(next);
    }
    Ok(())
}

/// Makes a symlink of `target`, as stored, at `name` beneath `dir`: over
/// nothing, or over a symlink, which is removed first; a directory there is
/// refused, a `stat` of the name that fails for anything but nothing there
/// is the failure (`ENOTDIR` for a file named with a trailing `/`), and
/// anything else fails with `EEXIST`.
fn copy_link(dir: BorrowedFd<'_>, name: &OsStr, target: &OsStr) -> Result<(), Failed> {
    let last = Last::open(dir, Path::new(name)).map_err(at_destination)?;
    match last.stat() {
        Ok(stat) if stat.kind == FileKind::Symlink => last.remove_file().map_err(at_destination)?,
        Ok(stat) if stat.kind == FileKind::Directory => {
            return Err(refused("a copy can't replace a directory"));
        }
        Err(error) if error.raw_os_error() != Some(libc::ENOENT) => {
            return Err(at_destination(error));
        }
        _ => {}
    }
    last.symlink(target).map_err(at_destination)
}

/// Makes each missing directory on the way to `to` beneath `dir`, as the
/// Node module's recursive copy makes a destination's parents: a parent
/// there passes when it's a directory, a final symlink followed beneath,
/// and is `ENOTDIR` when it's anything else.
fn make_parents(dir: BorrowedFd<'_>, to: &Path) -> Result<(), Failed> {
    let text = to.to_string_lossy();
    let Some((parent, _)) = text.trim_end_matches('/').rsplit_once('/') else {
        return Ok(());
    };
    if parent.is_empty() {
        return Ok(());
    }
    match mkdir_all(dir, parent, DIR_MODE) {
        // the whole parent there, which `mkdir_all` leaves to its caller
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {
            match beneath::stat(dir, Path::new(parent), FinalLink::Follow) {
                Ok(stat) if stat.kind == FileKind::Directory => Ok(()),
                Ok(_) => Err(io::Error::from_raw_os_error(libc::ENOTDIR)),
                Err(found) => Err(found),
            }
        }
        made => made,
    }
    .map_err(at_destination)
}

/// The real path, as text, of what `fd` holds open beneath the root `root`,
/// whose real path is `root_path`.
fn real_of(root: &OwnedFd, root_path: &str, fd: BorrowedFd<'_>) -> io::Result<String> {
    let found = beneath::path_beneath(root.as_fd(), Path::new(root_path), fd)?;
    let beneath = super::beneath_of(root_path, found).map_err(io::Error::other)?;
    Ok(super::join(root_path, &beneath))
}

/// The real path `to` beneath `dir`, where nothing is, would have: the
/// real path of its nearest directory there, joined with the names after
/// it, as text.
fn planned_real(
    root: &OwnedFd,
    root_path: &str,
    dir: BorrowedFd<'_>,
    to: &Path,
) -> io::Result<String> {
    let text = to.to_string_lossy();
    let names: Vec<&str> = text
        .split('/')
        .filter(|name| !name.is_empty() && *name != ".")
        .collect();
    for at in (0..names.len()).rev() {
        let parent = if at == 0 {
            ".".to_owned()
        } else {
            names[..at].join("/")
        };
        match beneath::open(dir, Path::new(&parent), OpenAs::Directory, Links::Beneath) {
            Ok(fd) => {
                let real = real_of(root, root_path, fd.as_fd())?;
                return Ok(super::join(&real, &names[at..].join("/")));
            }
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR)) => {}
            Err(error) => return Err(error),
        }
    }
    real_of(root, root_path, dir)
}

/// How many names [`make_temp`] and [`make_beside`] try before each gives
/// up, each taken.
const TEMP_TRIES: u32 = 100;

/// The letters a temporary directory's name, and an atomic write's fresh
/// file's, takes six of ([`random_letters`]), as `mkdtemp`'s.
const TEMP_LETTERS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Six of [`TEMP_LETTERS`], each by a byte from the OS's random source
/// (`getrandom`).
fn random_letters() -> io::Result<[u8; 6]> {
    let mut random = [0u8; 6];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(random.map(|byte| TEMP_LETTERS[usize::from(byte) % TEMP_LETTERS.len()]))
}

/// A directory [`make_temp`] made.
pub struct MadeTemp {
    /// Its real path.
    pub path: String,
    /// Its descriptor, a path only.
    pub fd: OwnedFd,
    /// The directory it was made in, by its descriptor.
    pub parent: Arc<OwnedFd>,
    /// Its name there.
    pub name: String,
}

/// Makes a fresh directory in `temp`, the OS's temporary directory by the
/// absolute real path the embedder read as the run started (where it
/// couldn't be resolved then, its path with `.` and `..` resolved by their
/// text), as `mkdtemp`
/// makes one: named `prefix` then six letters from the OS's random source
/// (`getrandom`), mode `0o700` less the process's umask, another six tried
/// while a name is taken. `temp` is opened by that path with no symlink on
/// it ([`beneath::open_root`]), so one made on the way since, at the last
/// name or before it, by a run that writes there, is refused, never
/// followed; the directory is made by its name in that descriptor, then
/// opened beneath it, no symlink allowed, so no path is resolved again past
/// the first. A directory made that doesn't then open is removed, best
/// effort, so a failure leaves none behind.
pub fn make_temp(temp: PathBuf, prefix: String) -> io::Result<MadeTemp> {
    let parent = Arc::new(beneath::open_root(&temp).map_err(|error| {
        if error.raw_os_error() == Some(libc::ELOOP) {
            io::Error::other(TEMP_LINKED)
        } else {
            error
        }
    })?);
    let temp = temp
        .into_os_string()
        .into_string()
        .map_err(|temp| io::Error::other(format!("{} isn't UTF-8", temp.display())))?;
    for _ in 0..TEMP_TRIES {
        let mut name = prefix.clone();
        name.extend(random_letters()?.map(char::from));
        match Last::open(parent.as_fd(), Path::new(&name)).and_then(|last| last.mkdir(TEMP_MODE)) {
            Err(error) if error.raw_os_error() == Some(libc::EEXIST) => continue,
            made => made?,
        }
        let fd = beneath::open(
            parent.as_fd(),
            Path::new(&name),
            OpenAs::Directory,
            Links::Refused,
        )
        .inspect_err(|_| {
            // best effort: the open's error is the one reported
            let _ = Last::open(parent.as_fd(), Path::new(&name)).and_then(|last| last.remove_dir());
        })?;
        return Ok(MadeTemp {
            path: super::join(&temp, &name),
            fd,
            parent,
            name,
        });
    }
    Err(io::Error::from_raw_os_error(libc::EEXIST))
}

/// Why [`make_temp`] refuses a temporary directory with a symlink on its
/// path.
const TEMP_LINKED: &str = "a symlink is on the temporary directory's path, which is held to \
                           its real path as the run started";

/// The permission bits a temporary directory is made with, less the
/// process's umask, as `mkdtemp`'s.
const TEMP_MODE: u32 = 0o700;

/// Removes the temporary directory whose descriptor is `root`, made in
/// `parent` by the name `name`: everything in it first, each entry by its
/// name beneath `root`'s own descriptor, no symlink followed
/// ([`Last::remove_tree`]), then the directory itself, by its name in
/// `parent`, which fails rather than remove another directory with
/// entries swapped in at the name. Nothing there is no failure, as a
/// forced `rm` finds nothing.
pub fn remove_temp(root: Arc<OwnedFd>, parent: Arc<OwnedFd>, name: String) -> io::Result<()> {
    let gone = |error: &io::Error| error.raw_os_error() == Some(libc::ENOENT);
    match beneath::read_dir(root.as_fd(), Path::new(".")) {
        Ok(entries) => {
            for entry in entries {
                match Last::open(root.as_fd(), Path::new(&entry.name))
                    .and_then(|last| last.remove_tree())
                {
                    Err(error) if !gone(&error) => return Err(error),
                    _ => {}
                }
            }
        }
        Err(error) if !gone(&error) => return Err(error),
        Err(_) => {}
    }
    match Last::open(parent.as_fd(), Path::new(&name)).and_then(|last| last.remove_dir()) {
        Err(error) if !gone(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Why [`open_in_root`] opened nothing.
pub enum InRootError {
    /// The base's open beneath the root failed.
    Base(io::Error),
    /// The open beneath the base, or the read of its real path, failed.
    Target(io::Error),
}

/// The real path beneath `root`, whose real path is `root_path`,
/// of what `rel` names beneath `base`, a directory beneath the root,
/// `""` for its own, opened as a handle's directory is, refusing any
/// symlink on the way ([`HandleDir`]); `rel` opened as `opened` says:
/// as the kernel resolves a path, from `root`, when `whole` says the
/// root is `/` (whose base is its own), else beneath the base; none
/// when the kernel's path isn't beneath the root's
/// ([`beneath::path_beneath`]).
pub fn open_in_root(
    root: Arc<OwnedFd>,
    root_path: String,
    base: String,
    rel: String,
    opened: Opened,
    whole: bool,
) -> Result<Option<OsString>, InRootError> {
    let how = match opened {
        Opened::Directory => OpenAs::Directory,
        Opened::Entry => OpenAs::Path,
    };
    let links = if whole { Links::InRoot } else { Links::Beneath };
    let dir = HandleDir::open(&root, &base).map_err(InRootError::Base)?;
    let fd = beneath::open(dir.fd(), Path::new(&rel), how, links).map_err(InRootError::Target)?;
    beneath::path_beneath(root.as_fd(), Path::new(&root_path), fd.as_fd())
        .map_err(InRootError::Target)
}

#[cfg(test)]
mod tests;
