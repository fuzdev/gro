//! Listing a directory by `getdents64`: the call, and reading the records
//! it writes.

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd};
use std::os::unix::ffi::OsStringExt as _;

use super::{DirEntry, FileKind};

/// `getdents64(fd, buffer)`: the bytes of records the kernel wrote, 0 at the
/// directory's end.
#[expect(
    unsafe_code,
    reason = "std reads a directory only by its path, and a raw system call is `unsafe`"
)]
pub(super) fn getdents64(fd: BorrowedFd<'_>, buffer: &mut [u8]) -> io::Result<usize> {
    // SAFETY: `getdents64` writes at most `buffer.len()` bytes into the
    // buffer, a live mutable slice, and takes the descriptor, borrowed for
    // the call
    let result = unsafe {
        libc::syscall(
            libc::SYS_getdents64,
            fd.as_raw_fd(),
            buffer.as_mut_ptr(),
            buffer.len(),
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    usize::try_from(result).map_err(|_| io::Error::other("getdents64 returned past a usize"))
}

/// Where a `linux_dirent64` record's fields lie: `d_ino` (8 bytes), `d_off`
/// (8), `d_reclen` (2), `d_type` (1), then the NUL-terminated name.
const DIRENT_RECLEN: usize = 16;
const DIRENT_TYPE: usize = 18;
const DIRENT_NAME: usize = 19;

/// Appends each entry of `records`, `getdents64`'s bytes, whose name starts
/// with `prefix`, to `entries`, but `.` and `..`.
///
/// # Errors
///
/// Returns an error of kind [`io::ErrorKind::InvalidData`] for a record
/// whose length runs past the bytes, or one with `prefix` whose name has no NUL.
pub(super) fn parse_dirents(
    records: &[u8],
    prefix: &[u8],
    entries: &mut Vec<DirEntry>,
) -> io::Result<()> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "getdents64 wrote a record that doesn't parse",
        )
    };
    let mut rest = records;
    while !rest.is_empty() {
        let reclen = rest
            .get(DIRENT_RECLEN..DIRENT_RECLEN + 2)
            .map(|bytes| usize::from(u16::from_ne_bytes([bytes[0], bytes[1]])))
            .ok_or_else(invalid)?;
        let record = rest
            .get(..reclen)
            .filter(|record| record.len() > DIRENT_NAME)
            .ok_or_else(invalid)?;
        rest = &rest[reclen..];
        let name = &record[DIRENT_NAME..];
        if !name.starts_with(prefix) {
            continue;
        }
        let name = &name[..name
            .iter()
            .position(|&byte| byte == 0)
            .ok_or_else(invalid)?];
        if name != b"." && name != b".." {
            entries.push(DirEntry {
                name: OsString::from_vec(name.to_vec()),
                kind: match record[DIRENT_TYPE] {
                    libc::DT_REG => Some(FileKind::File),
                    libc::DT_DIR => Some(FileKind::Directory),
                    libc::DT_LNK => Some(FileKind::Symlink),
                    libc::DT_UNKNOWN => None,
                    _ => Some(FileKind::Other),
                },
            });
        }
    }
    Ok(())
}
