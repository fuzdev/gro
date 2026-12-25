//! The mount calls a process makes in a mount namespace of its own.
//!
//! They're made before its box goes up: cloning an entry's tree of mounts,
//! setting a tree read-only, and mounting a clone back over where it came
//! from.
//!
//! A process that entered a mount namespace ([`crate::namespace`]) sees a
//! copy of every mount, which it may change while it holds `CAP_SYS_ADMIN`
//! in its user namespace, without changing what any other process sees.
//! [`MountNamespace::make_root_read_only`] sets every mount of the copy
//! read-only and private, so a change to a regular file or a directory
//! there fails with `EROFS`: its contents, its entries, its mode, its
//! times, its attribute flags, whoever in the process makes it and by
//! whatever call, by path or by descriptor. A [`Tree`], a detached clone of
//! one entry's mounts ([`MountNamespace::clone_tree`]), keeps its own
//! setting, so moved back over the entry it was cloned from
//! ([`Tree::move_onto`]) it writes as that entry did.
//!
//! A read-only mount doesn't stop a write to a device, a FIFO, or a unix
//! socket reached by its path, which changes no file: `/dev/null` is
//! written as before, and those are the caller's box's to refuse.
//!
//! Every call names what it acts on by a descriptor, never a path, but
//! the root's `/`, so nothing a path names later changes what was mounted.
//! The descriptor is one opened in this namespace: the kernel refuses one
//! from before it was entered (`EINVAL`).
//!
//! What the mounts hold, and what they don't. They're the kernel's, a
//! boundary against everything in the process and every program it starts,
//! held once the process holds no capability ([`crate::capabilities`]):
//! with `CAP_SYS_ADMIN` in this namespace a mount is set writable again.
//! Refusing a nested user namespace, and a filter or Landlock refusing the
//! mount calls, are defense in depth, since the kernel locks the read-only
//! setting of a mount copied into a namespace nested in this one. They
//! reach only what's opened through this namespace's mounts: a descriptor
//! opened before the namespace was entered names the mounts it was opened
//! in, which nothing here set read-only, so a directory held from before
//! reaches every file beneath it as it did.

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};

/// The process's own mount namespace, entered by
/// [`crate::namespace::enter_user_net_mount_namespace`] or
/// [`crate::namespace::enter_user_mount_namespace`]; holding one is the
/// proof it was.
#[derive(Debug)]
#[must_use = "the namespace's mounts are the host's copied, writable until they're set read-only"]
pub struct MountNamespace {
    /// Made only by [`MountNamespace::entered`], so a value is the proof.
    _entered: (),
}

/// A detached clone of an entry's tree of mounts, made by
/// [`MountNamespace::clone_tree`]: mounted nowhere until
/// [`Tree::move_onto`], and gone with its descriptor.
#[derive(Debug)]
#[must_use = "a clone is mounted nowhere until it's moved onto an entry"]
pub struct Tree {
    /// The clone's root, opened as a path.
    root: OwnedFd,
}

/// Why [`MountNamespace::clone_tree`] failed, nothing mounted.
#[derive(Debug, thiserror::Error)]
pub enum CloneError {
    /// `open_tree` failed: `EPERM` without `CAP_SYS_ADMIN` in the
    /// namespace's user namespace, `EINVAL` for a descriptor opened before
    /// the namespace was entered, `ENOSYS` where the kernel or a filter
    /// doesn't serve the call.
    #[error("failed to clone the tree of mounts")]
    Clone(#[source] io::Error),
    /// The clone couldn't be made private.
    #[error("failed to make the cloned mounts private")]
    Private(#[source] io::Error),
}

impl MountNamespace {
    /// The proof a mount namespace was entered, for the entering call alone.
    pub(crate) const fn entered() -> Self {
        Self { _entered: () }
    }

    /// Refuses the process, and every program it starts, any user namespace
    /// nested in its own, as
    /// [`crate::namespace::UserNetNamespace::refuse_nested_user_namespaces`]
    /// does. Call it before the capabilities are dropped and before
    /// [`MountNamespace::make_root_read_only`], which sets `/proc/sys`
    /// read-only with the rest.
    ///
    /// # Errors
    ///
    /// Returns the write's error: `EACCES` once the capabilities are
    /// dropped, `EROFS` once the root is read-only.
    pub fn refuse_nested_user_namespaces(&self) -> io::Result<()> {
        crate::namespace::refuse_nested_user_namespaces()
    }

    /// Clones the tree of mounts at the entry `at` names, a directory or a
    /// file, every mount beneath it with it, detached and private: no mount
    /// or unmount made in another namespace reaches it, and it writes where
    /// what it was cloned from did, whatever is later set on the mounts it
    /// copies.
    ///
    /// # Errors
    ///
    /// Returns the call that failed ([`CloneError`]).
    pub fn clone_tree(&self, at: BorrowedFd<'_>) -> Result<Tree, CloneError> {
        let tree = Tree {
            root: open_tree(at).map_err(CloneError::Clone)?,
        };
        set_attributes(
            tree.root.as_raw_fd(),
            c"",
            libc::AT_EMPTY_PATH | libc::AT_RECURSIVE,
            0,
            libc::MS_PRIVATE,
        )
        .map_err(CloneError::Private)?;
        Ok(tree)
    }

    /// Sets every mount of the namespace read-only and private, from `/`
    /// down. A [`Tree`] cloned before keeps its own setting.
    ///
    /// # Errors
    ///
    /// Returns `mount_setattr`'s error, nothing changed: `EPERM` without the
    /// capability, `EBUSY` while a file opened for writing through one of
    /// the namespace's mounts is still open, and `EINVAL` where `/` isn't a
    /// mount's root, as after a `chroot` made in the namespace.
    pub fn make_root_read_only(&self) -> io::Result<()> {
        // the path is absolute, so `AT_FDCWD` is never read
        set_attributes(
            libc::AT_FDCWD,
            c"/",
            libc::AT_RECURSIVE,
            libc::MOUNT_ATTR_RDONLY,
            libc::MS_PRIVATE,
        )
    }
}

impl Tree {
    /// Sets every mount of the clone read-only.
    ///
    /// # Errors
    ///
    /// Returns `mount_setattr`'s error.
    pub fn set_read_only(&self) -> io::Result<()> {
        set_attributes(
            self.root.as_raw_fd(),
            c"",
            libc::AT_EMPTY_PATH | libc::AT_RECURSIVE,
            libc::MOUNT_ATTR_RDONLY,
            0,
        )
    }

    /// Mounts the clone over the entry `onto` names, which it then covers,
    /// and returns the clone's root, a path descriptor on the mount now
    /// there. A path through that entry, resolved after, reaches the clone.
    /// What was opened or entered before still names what's beneath it:
    /// a descriptor, `onto` among them, and the process's working directory
    /// when it lies there, which the caller enters again.
    ///
    /// # Errors
    ///
    /// Returns `move_mount`'s error, the clone still detached, and dropped
    /// with it: `EINVAL` for a descriptor opened before the namespace was
    /// entered, or a file's clone moved onto a directory or a directory's
    /// onto a file.
    pub fn move_onto(self, onto: BorrowedFd<'_>) -> io::Result<OwnedFd> {
        move_mount(self.root.as_fd(), onto)?;
        Ok(self.root)
    }
}

impl AsFd for Tree {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.root.as_fd()
    }
}

/// `open_tree(at, "", OPEN_TREE_CLONE | OPEN_TREE_CLOEXEC | AT_EMPTY_PATH |
/// AT_RECURSIVE)`: a detached clone of the mounts at and beneath `at`.
#[expect(
    unsafe_code,
    reason = "std has no `open_tree`, and a raw system call and adopting a descriptor are `unsafe`"
)]
fn open_tree(at: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    let flags = libc::OPEN_TREE_CLONE
        | libc::OPEN_TREE_CLOEXEC
        | (libc::AT_EMPTY_PATH | libc::AT_RECURSIVE).cast_unsigned();
    // SAFETY: `open_tree` reads only the path, a live NUL-terminated
    // string, and takes the descriptor borrowed for the call; it writes none
    // of this process's memory
    let result = unsafe { libc::syscall(libc::SYS_open_tree, at.as_raw_fd(), c"".as_ptr(), flags) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = libc::c_int::try_from(result)
        .map_err(|_| io::Error::other("open_tree returned a descriptor past an int"))?;
    // SAFETY: the kernel just returned `fd`, a new descriptor that nothing
    // else in the process holds, so the `OwnedFd` is its one owner
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// `mount_setattr(dir, path, flags, {attr_set: set, propagation})`, `dir` a
/// descriptor the caller holds for the call, or `AT_FDCWD` with an absolute
/// path.
#[expect(
    unsafe_code,
    reason = "std has no `mount_setattr`, and a raw system call is `unsafe`"
)]
fn set_attributes(
    dir: libc::c_int,
    path: &CStr,
    flags: libc::c_int,
    set: u64,
    propagation: libc::c_ulong,
) -> io::Result<()> {
    // SAFETY: an all-zero `mount_attr` is a valid value of the struct of
    // integers, and any field a later `libc` adds stays zero, which the
    // kernel reads as unset
    let mut attr: libc::mount_attr = unsafe { std::mem::zeroed() };
    attr.attr_set = set;
    attr.propagation = propagation;
    // SAFETY: `mount_setattr` reads only the path, a live NUL-terminated
    // string, and `attr`, a live local whose size is passed with it, and
    // takes a descriptor its caller holds for the call, or `AT_FDCWD`,
    // which names none; it writes none of this process's memory
    let result = unsafe {
        libc::syscall(
            libc::SYS_mount_setattr,
            dir,
            path.as_ptr(),
            flags.cast_unsigned(),
            &raw const attr,
            size_of::<libc::mount_attr>(),
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `move_mount(tree, "", onto, "", MOVE_MOUNT_F_EMPTY_PATH |
/// MOVE_MOUNT_T_EMPTY_PATH)`.
#[expect(
    unsafe_code,
    reason = "std has no `move_mount`, and a raw system call is `unsafe`"
)]
fn move_mount(tree: BorrowedFd<'_>, onto: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: `move_mount` reads only the two paths, each a live
    // NUL-terminated string, and takes the descriptors borrowed for the
    // call; it writes none of this process's memory
    let result = unsafe {
        libc::syscall(
            libc::SYS_move_mount,
            tree.as_raw_fd(),
            c"".as_ptr(),
            onto.as_raw_fd(),
            c"".as_ptr(),
            libc::MOVE_MOUNT_F_EMPTY_PATH | libc::MOVE_MOUNT_T_EMPTY_PATH,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
