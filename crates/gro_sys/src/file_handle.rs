//! A directory's file handle, the kernel's identity for it on its
//! filesystem, read by `name_to_handle_at`.
//!
//! The handle is the filesystem's own encoding of the file: on ext4, its
//! inode number and the inode's generation, which changes when the inode
//! is freed and made again, so a directory removed and made again at one
//! path has a new handle even where it gets the inode number back. It
//! holds across a reboot and a rename, and names no path, so a directory
//! moved keeps it. Read with flags `0`, the handle `open_by_handle_at`
//! would take; where the filesystem has no such handle (`EOPNOTSUPP`), with
//! `AT_HANDLE_FID`, a handle that only identifies the file, which Linux
//! 6.5 and later make for every filesystem that can. Where neither can be
//! read, the error says so ([`FileHandleError::Unsupported`]).
//!
//! It is read through a descriptor (`AT_EMPTY_PATH`), so it is the handle
//! of the directory the caller opened, not of whatever a path names later.

use std::fmt;
use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd};

/// The most bytes a handle holds, the kernel's `MAX_HANDLE_SZ`.
const MAX_HANDLE_BYTES: usize = 128;

/// A file's handle: its filesystem's type for it, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHandle {
    /// The handle's type, the filesystem's (`1` for ext4's inode and
    /// generation).
    pub kind: i32,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

impl fmt::Display for FileHandle {
    /// `<type>:<hex>`: the type in decimal, then the bytes in lowercase hex.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.kind)?;
        for byte in &self.bytes {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// Why a file's handle can't be read.
#[derive(Debug, thiserror::Error)]
pub enum FileHandleError {
    /// Its filesystem makes no handle, with flags `0` or `AT_HANDLE_FID`.
    #[error("its filesystem makes no file handle (name_to_handle_at: {0})")]
    Unsupported(io::Error),
    /// The call failed otherwise.
    #[error("name_to_handle_at failed: {0}")]
    Failed(io::Error),
}

/// The kernel's `struct file_handle` with room for the largest handle.
#[repr(C)]
struct HandleBuffer {
    /// `handle_bytes`: the room in `f_handle` on the way in, the handle's
    /// length on the way out.
    handle_bytes: libc::c_uint,
    /// `handle_type`.
    handle_type: libc::c_int,
    /// `f_handle`.
    f_handle: [u8; MAX_HANDLE_BYTES],
}

/// The handle of the file `fd` is open on, as the [module doc](self) says:
/// with flags `0`, else with `AT_HANDLE_FID`.
///
/// # Errors
///
/// Returns [`FileHandleError::Unsupported`] where the filesystem makes
/// neither, and [`FileHandleError::Failed`] for any other failure.
pub fn file_handle(fd: BorrowedFd<'_>) -> Result<FileHandle, FileHandleError> {
    match handle_with(fd, 0) {
        Err(error) if unsupported(&error) => {
            handle_with(fd, libc::AT_HANDLE_FID).map_err(|error| {
                if unsupported(&error) {
                    FileHandleError::Unsupported(error)
                } else {
                    FileHandleError::Failed(error)
                }
            })
        }
        Err(error) => Err(FileHandleError::Failed(error)),
        Ok(handle) => Ok(handle),
    }
}

/// Whether `error` says the filesystem makes no handle of the kind asked
/// for: `EOPNOTSUPP`, or `EINVAL` for a flag the kernel doesn't know
/// (`AT_HANDLE_FID` before 6.5).
fn unsupported(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::EOPNOTSUPP | libc::EINVAL))
}

/// The handle of the file `fd` is open on, read with `flags`.
#[expect(
    unsafe_code,
    reason = "std has no name_to_handle_at, and a libc call is `unsafe`"
)]
fn handle_with(fd: BorrowedFd<'_>, flags: libc::c_int) -> io::Result<FileHandle> {
    let mut buffer = HandleBuffer {
        handle_bytes: libc::c_uint::try_from(MAX_HANDLE_BYTES).unwrap_or(0),
        handle_type: 0,
        f_handle: [0; MAX_HANDLE_BYTES],
    };
    let mut mount_id: libc::c_int = 0;
    // SAFETY: `fd` is a live descriptor the borrow holds open; the path is
    // an empty C string, read only, with `AT_EMPTY_PATH` naming `fd`'s own
    // file; `buffer` is a `struct file_handle` laid out as the kernel's
    // (`repr(C)`: two 4-byte integers, then the bytes), its `handle_bytes`
    // the room after them, which the kernel writes no further than; and
    // `mount_id` is a live `c_int` the kernel writes once
    let called = unsafe {
        libc::name_to_handle_at(
            fd.as_raw_fd(),
            c"".as_ptr(),
            (&raw mut buffer).cast::<libc::file_handle>(),
            &raw mut mount_id,
            flags | libc::AT_EMPTY_PATH,
        )
    };
    if called != 0 {
        return Err(io::Error::last_os_error());
    }
    let length = usize::try_from(buffer.handle_bytes)
        .unwrap_or(usize::MAX)
        .min(MAX_HANDLE_BYTES);
    Ok(FileHandle {
        kind: buffer.handle_type,
        bytes: buffer.f_handle[..length].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd as _;
    use std::path::{Path, PathBuf};

    use super::*;

    /// The handle of the directory at `path`.
    fn handle_of(path: &Path) -> FileHandle {
        let dir = std::fs::File::open(path).unwrap();
        file_handle(dir.as_fd()).unwrap()
    }

    /// A fresh directory for one test, under the target's temporary
    /// directory.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gro_sys-file_handle-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn a_directory_keeps_its_handle_and_a_new_one_at_its_path_gets_another() {
        let dir = scratch("remade");
        let project = dir.join("project");
        std::fs::create_dir(&project).unwrap();
        let first = handle_of(&project);
        assert_eq!(handle_of(&project), first);
        assert!(!first.bytes.is_empty());
        std::fs::remove_dir(&project).unwrap();
        std::fs::create_dir(&project).unwrap();
        assert_ne!(handle_of(&project), first);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_moved_directory_keeps_its_handle() {
        let dir = scratch("moved");
        let project = dir.join("project");
        std::fs::create_dir(&project).unwrap();
        let first = handle_of(&project);
        let moved = dir.join("moved");
        std::fs::rename(&project, &moved).unwrap();
        assert_eq!(handle_of(&moved), first);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_handle_prints_its_type_then_its_bytes_in_hex() {
        let handle = FileHandle {
            kind: 1,
            bytes: vec![0x0a, 0xff, 0x00],
        };
        assert_eq!(handle.to_string(), "1:0aff00");
    }
}
