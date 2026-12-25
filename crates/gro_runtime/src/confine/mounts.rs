//! The run's mounts: every file the run doesn't write read-only to it, by a
//! mount namespace of its own, which holds what Landlock doesn't gate.
//!
//! Landlock decides which files a run opens, makes, and removes, but no
//! right of it covers a file's mode, its times, or its attribute flags, so
//! under Landlock alone a run changes those of every file its user owns. A
//! read-only mount refuses each, by path or by descriptor (`EROFS`). So in
//! the run's own mount namespace every mount is first set private, so the
//! host's later mounts and unmounts don't reach the run and an unbindable
//! mount clones like any other; then `/` and every mount beneath it is set
//! read-only, and each path a rule of the box writes gets a writable clone of
//! its own mounts, moved back over it.
//!
//! `layout` decides the mounts, from the box's rules and the plan's list
//! of what a run that writes its root leaves out:
//!
//! - A run that writes the project's top-level entries gets one writable
//!   clone of the root rather than one of each entry, since nothing is
//!   renamed or linked between two mounts. Each top-level entry no rule
//!   writes, but a symlink, which nothing mounts over, is then mounted over
//!   its place in that clone, read-only. Nothing mounts over `/` either, so
//!   the plan refuses such a run there
//!   ([`PlanRefusal::WritesFilesystemRoot`](super::plan::PlanRefusal)).
//! - Every other path a rule writes, the outermost first, gets a writable
//!   clone, but where the mount it's in already writes.
//! - A device needs none: a read-only mount refuses no write to one.
//!
//! `make` makes them, while the process holds `CAP_SYS_ADMIN` in its user
//! namespace and has one thread. Every clone is made and set while it's
//! detached, before `/` is read-only, from the handle the box's rule opened,
//! and each is moved onto a handle opened beneath the clone that holds it,
//! with every symlink refused, held to the same device and inode numbers.
//! So a symlink or another directory swapped in since the rules opened fails
//! the step. Then what still names the mounts underneath is entered again on
//! the clone over it: the working directory, since a path relative to it
//! would stay on the read-only mount, and the private directory's rule,
//! whose handle each program's temporary directory is made through. A handle
//! Landlock's rules name needs nothing, since Landlock knows a file by its
//! inode, the same through every mount of it. A terminal the process
//! inherited on stdin, stdout, or stderr is on the host's mounts, and once
//! the capability is dropped the step opens it again on the run's
//! (`gro_sys::reopen_stdio_terminals`).
//!
//! Kind: a boundary, the kernel's, once the capability is dropped, which
//! the step's end does and reads back (`run::RunPrepared::mount`). Its
//! adversary is everything in the process and every program it starts, an
//! exploit of the engine included; its asset is the mode, the times, and
//! the attribute flags of every file no rule of the box writes. A write, a
//! new entry, or a removal is Landlock's to refuse, and here a second wall
//! refuses it. It's defeated by a kernel bug, and it doesn't reach:
//!
//! - what a descriptor from before the namespace names, on the host's
//!   mounts: what's on stdin, stdout, or stderr, whose mode and times the
//!   run changes, but a terminal it opened again (a directory there is
//!   refused, `ConfineError::StdioDirectory`); a regular file and a FIFO are
//!   left, since opening either again changes what it does, and so is a
//!   terminal that can't be opened again;
//! - gro's own binary by `/proc/self/exe`, on the host's mounts, which only
//!   code that took over gro's own process reaches, a program the run starts
//!   having its own;
//! - where the run writes the project's root: the root directory's own mode
//!   and times, a top-level symlink's own times, and an entry made there
//!   after the plan's facts were read;
//! - a file hard-linked into a directory the run writes, whose mode and
//!   times are the same file's elsewhere;
//! - one program of the run against another's directories: the mounts are
//!   the run's, so a program changes the mode and times of what any rule of
//!   the run writes.
//!
//! Once the namespace is the run's, a mount the kernel doesn't clone, set, or
//! move refuses the run ([`MountError`]), rather than starting it without one.
//!
//! Where the host refuses the namespaces there are no mounts, and
//! [`RunMounts::Host`] says so: every other wall stands, and the modes and
//! times of the user's files are the run's to change.

use std::io;
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, OwnedFd};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use gro_sys::beneath::{self, Links, OpenAs};
use gro_sys::capabilities::CapabilityError;
use gro_sys::mounts::{MountNamespace, Tree};

use super::ConfineError;
use super::plan::RuleSource;
use super::rules::{BoxRules, Rights};

/// Whether a run's files are held by mounts of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMounts {
    /// In a mount namespace of the run's own, read-only but where a rule of
    /// its box writes.
    ReadOnly,
    /// The host's, since the kernel refused the namespaces with nothing
    /// changed: the mode, times, and attribute flags of a file no rule
    /// writes aren't held.
    Host,
}

/// A mount the run makes, over the path it's a clone of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedMount {
    /// The path, absolute, no `.` among its components.
    pub(super) path: PathBuf,
    /// Whether it writes; read-only otherwise.
    pub(super) writes: bool,
    /// The place in the list of the innermost mount that holds it, none
    /// where that's the namespace's own.
    pub(super) within: Option<usize>,
}

/// The mounts of a run at `root` whose box has `rules`, each a rule's path,
/// source, and rights, as the [module doc](self) says, each after the one
/// that holds it. `left_out` is what a run that writes the root's entries
/// leaves out of them (`plan::BoxPlan::left_out`).
pub(super) fn layout<'r>(
    root: &Path,
    left_out: &[PathBuf],
    rules: impl IntoIterator<Item = (&'r Path, RuleSource, Rights)>,
) -> Vec<PlannedMount> {
    let mut writing: Vec<(PathBuf, RuleSource)> = rules
        .into_iter()
        .filter(|(_, source, rights)| rights.writes() && *source != RuleSource::Device)
        .map(|(path, source, _)| (normal(path), source))
        .collect();
    let mut mounts = Vec::new();
    if writing
        .iter()
        .any(|(_, source)| *source == RuleSource::Entry)
    {
        mounts.push(PlannedMount {
            path: normal(root),
            writes: true,
            within: None,
        });
        // one a rule writes whole is written by the root's clone
        for path in left_out {
            if !writing.iter().any(|(written, _)| written == path) {
                mounts.push(PlannedMount {
                    path: normal(path),
                    writes: false,
                    within: Some(0),
                });
            }
        }
    }
    writing.sort_by_key(|(path, _)| path.components().count());
    for (path, _) in writing {
        let within = innermost(&mounts, &path);
        if !within.is_some_and(|at| mounts[at].writes) {
            mounts.push(PlannedMount {
                path,
                writes: true,
                within,
            });
        }
    }
    mounts
}

/// The place in `mounts` of the innermost one on `path` or a directory
/// holding it, the mount a lookup of `path` ends in.
pub(super) fn innermost(mounts: &[PlannedMount], path: &Path) -> Option<usize> {
    mounts
        .iter()
        .enumerate()
        .filter(|(_, mount)| path.starts_with(&mount.path))
        .max_by_key(|(_, mount)| mount.path.components().count())
        .map(|(at, _)| at)
}

/// `path` with no `.` among its components: a rule on its anchor's own
/// directory is named `<anchor>/.`.
fn normal(path: &Path) -> PathBuf {
    path.components().collect()
}

/// Why the run's mounts couldn't be made. The process may hold part of
/// them, and runs nothing.
#[derive(Debug, thiserror::Error)]
pub enum MountError {
    /// The process has another thread, or its count couldn't be read: each
    /// thread holds its own capabilities.
    #[error(transparent)]
    Alone(ConfineError),
    /// What a mount goes over couldn't be opened, or its numbers read.
    #[error("the kernel box can't open {} to mount it for the run", .path.display())]
    Open {
        /// The path.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// What's at a path isn't what was there before the mounts.
    #[error(
        "{} was replaced while the kernel box made the run's mounts, so it isn't what the box \
         opened there: run again",
        .path.display()
    )]
    Changed {
        /// The path.
        path: PathBuf,
    },
    /// The namespace's own mounts couldn't be set private.
    #[error("the kernel box can't set the run's mounts private from / down (mount_setattr)")]
    Private(#[source] io::Error),
    /// The mounts at a path couldn't be cloned.
    #[error("the kernel box can't clone the mounts at {} for the run (open_tree)", .path.display())]
    Clone {
        /// The path.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// A clone couldn't be set read-only.
    #[error("the kernel box can't set its mount of {} read-only (mount_setattr)", .path.display())]
    ReadOnly {
        /// The path it's a clone of.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The namespace's own mounts couldn't be set read-only.
    #[error("the kernel box can't set the run's mounts read-only from / down (mount_setattr)")]
    Root(#[source] io::Error),
    /// The process holds a file open for writing, which keeps its mount
    /// writable: the box refuses it too.
    #[error(transparent)]
    Held(ConfineError),
    /// A clone couldn't be mounted over its path.
    #[error("the kernel box can't mount its clone over {} (move_mount)", .path.display())]
    Move {
        /// The path.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The working directory couldn't be read, or entered again on the
    /// mount now over it.
    #[error("the kernel box can't enter the working directory again on the run's mounts")]
    WorkingDir(#[source] io::Error),
    /// The capability that made the mounts couldn't be dropped.
    #[error("failed to drop the capability that made the run's mounts")]
    Capabilities(#[source] CapabilityError),
}

/// The device and inode numbers of what a handle names.
type Identity = (u64, u64);

/// `handle`'s [`Identity`].
fn identity(handle: BorrowedFd<'_>) -> io::Result<Identity> {
    let metadata = std::fs::File::from(handle.try_clone_to_owned()?).metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

/// The working directory's path and [`Identity`].
fn working_dir() -> io::Result<(PathBuf, Identity)> {
    let metadata = std::fs::metadata(".")?;
    Ok((std::env::current_dir()?, (metadata.dev(), metadata.ino())))
}

/// A clone made and not yet mounted.
struct Cloned {
    /// The clone.
    tree: Tree,
    /// What it's a clone of, as the box's rule or this step opened it.
    of: OwnedFd,
    /// The numbers of what it's a clone of.
    id: Identity,
}

/// Makes `mounts` in `namespace`, the run's own, for the box of `rules` on
/// the project's `root`, held as `project`: the clones, `/` read-only, the
/// clones moved, then the working directory and the private directory's
/// rule entered again, as the [module doc](self) says.
///
/// A left-out entry gone since the plan's facts were read gets no mount.
///
/// # Errors
///
/// Returns the step that failed ([`MountError`]).
pub(super) fn make(
    namespace: &MountNamespace,
    mounts: &[PlannedMount],
    root: &Path,
    project: BorrowedFd<'_>,
    rules: &mut BoxRules,
) -> Result<(), MountError> {
    // read while its path resolves as it did when the run started
    let (cwd, cwd_id) = working_dir().map_err(MountError::WorkingDir)?;
    // before any clone, so an unbindable mount of the host's clones too
    namespace.make_private().map_err(MountError::Private)?;
    let clones = mounts
        .iter()
        .map(|mount| cloned(namespace, mount, root, project, rules))
        .collect::<Result<Vec<_>, _>>()?;
    namespace.make_root_read_only().map_err(|source| {
        // a file open for writing keeps its mount writable, and the box
        // refuses it by name
        match super::run::no_writable_held() {
            Err(held) if source.raw_os_error() == Some(libc::EBUSY) => MountError::Held(held),
            _ => MountError::Root(source),
        }
    })?;
    let mut made: Vec<Option<OwnedFd>> = Vec::with_capacity(mounts.len());
    for (mount, clone) in mounts.iter().zip(clones) {
        let Some(clone) = clone else {
            made.push(None);
            continue;
        };
        let onto = match mount.within {
            None => clone.of,
            Some(at) => again(mounts, &made, at, &mount.path, OpenAs::Path, clone.id)?,
        };
        let mounted = clone
            .tree
            .move_onto(onto.as_fd())
            .map_err(|source| MountError::Move {
                path: mount.path.clone(),
                source,
            })?;
        made.push(Some(mounted));
    }
    if let Some(at) = innermost(mounts, &cwd) {
        let dir = again(mounts, &made, at, &cwd, OpenAs::Directory, cwd_id)?;
        // std enters a directory only by a path, and the handle's link in
        // `/proc` leads to the handle's own directory on its own mount
        std::env::set_current_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))
            .map_err(MountError::WorkingDir)?;
    }
    rules.reopen_private(|path, handle| {
        let path = normal(path);
        let Some(at) = innermost(mounts, &path) else {
            return Err(MountError::Changed { path });
        };
        let id = identity(handle).map_err(|source| MountError::Open {
            path: path.clone(),
            source,
        })?;
        again(mounts, &made, at, &path, OpenAs::Path, id)
    })
}

/// The clone `mount` moves, read-only where it says: of what the box's rule
/// on its path opened, of the project's `root`, held as `project`, or of a
/// left-out entry opened now beneath it with every symlink refused, none for
/// one that's gone.
fn cloned(
    namespace: &MountNamespace,
    mount: &PlannedMount,
    root: &Path,
    project: BorrowedFd<'_>,
    rules: &BoxRules,
) -> Result<Option<Cloned>, MountError> {
    let path = &mount.path;
    let open = |source| MountError::Open {
        path: path.clone(),
        source,
    };
    let rule = rules.rules().iter().find(|rule| {
        let installed = rule.installed();
        mount.writes && installed.rights().writes() && normal(installed.path()) == *path
    });
    let of = if let Some(rule) = rule {
        rule.handle().try_clone_to_owned().map_err(open)?
    } else if path == root {
        project.try_clone_to_owned().map_err(open)?
    } else {
        let beneath = path.strip_prefix(root).unwrap_or(path);
        match beneath::open(project, beneath, OpenAs::Path, Links::Refused) {
            Ok(handle) => handle,
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
            Err(error) => return Err(open(error)),
        }
    };
    let id = identity(of.as_fd()).map_err(open)?;
    let tree = namespace
        .clone_tree(of.as_fd())
        .map_err(|source| MountError::Clone {
            path: path.clone(),
            source,
        })?;
    if !mount.writes {
        tree.set_read_only()
            .map_err(|source| MountError::ReadOnly {
                path: path.clone(),
                source,
            })?;
    }
    Ok(Some(Cloned { tree, of, id }))
}

/// What's at `path` through the mount at `at` of `mounts`, whose root `made`
/// holds, opened as `how` with every symlink refused and held to `id`, the
/// numbers it had underneath.
fn again(
    mounts: &[PlannedMount],
    made: &[Option<OwnedFd>],
    at: usize,
    path: &Path,
    how: OpenAs,
    id: Identity,
) -> Result<OwnedFd, MountError> {
    let changed = || MountError::Changed {
        path: path.to_owned(),
    };
    let holder = made.get(at).and_then(Option::as_ref).ok_or_else(changed)?;
    let beneath = path.strip_prefix(&mounts[at].path).map_err(|_| changed())?;
    let beneath = if beneath.as_os_str().is_empty() {
        Path::new(".")
    } else {
        beneath
    };
    let open = |source| MountError::Open {
        path: path.to_owned(),
        source,
    };
    let opened = beneath::open(holder.as_fd(), beneath, how, Links::Refused).map_err(open)?;
    if identity(opened.as_fd()).map_err(open)? == id {
        Ok(opened)
    } else {
        Err(changed())
    }
}
