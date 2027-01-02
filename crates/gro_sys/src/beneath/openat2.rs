//! The `openat2` call every path `beneath` resolves by: its retry of a raced
//! walk, the error it returns where the kernel doesn't serve it, and the
//! probe that says so before a first use.

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{ESCAPE_RETRIES, RACE_RETRIES};

/// `openat2(dir, path, flags | O_CLOEXEC, mode, resolve)`, made again as
/// [`retry_races`] says; an `ENOSYS` becomes an error saying what's missing.
#[expect(
    unsafe_code,
    reason = "std has no `openat2`, and a raw system call and adopting a descriptor are `unsafe`"
)]
pub(super) fn openat2(
    dir: BorrowedFd<'_>,
    path: &CStr,
    flags: libc::c_int,
    mode: u32,
    resolve: u64,
) -> io::Result<OwnedFd> {
    // SAFETY: an all-zero `open_how` is a valid value of the struct of
    // integers, and any field a later `libc` adds stays zero, which the
    // kernel reads as unset
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = u64::from((flags | libc::O_CLOEXEC).cast_unsigned());
    how.mode = u64::from(mode);
    how.resolve = resolve;
    retry_races(|| {
        // SAFETY: `openat2` reads only the path, a live NUL-terminated
        // string, and `how`, a live local whose size is passed with it, and
        // takes the directory's descriptor, borrowed for the call; it writes
        // none of this process's memory
        let result = unsafe {
            libc::syscall(
                libc::SYS_openat2,
                dir.as_raw_fd(),
                path.as_ptr(),
                &raw const how,
                size_of::<libc::open_how>(),
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::c_int::try_from(result)
            .map_err(|_| io::Error::other("openat2 returned a descriptor past an int"))?;
        // SAFETY: the kernel just returned `fd`, a new descriptor that
        // nothing else in the process holds, so the `OwnedFd` is its one
        // owner
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    })
    .map_err(|error| to_openat2_error(error, check_openat2))
}

/// Makes `call` again while it fails with `EINTR`, at most [`RACE_RETRIES`]
/// times more while it fails with `EAGAIN`, and at most [`ESCAPE_RETRIES`]
/// times more while it fails with `EXDEV`, each counted apart, then returns
/// what it last returned.
///
/// The kernel's own `EXDEV` comes before the call makes, empties, or opens
/// anything, so making it again repeats nothing. A filesystem served by another
/// process (FUSE) can answer one after it did, and the next call then answers
/// for what that left: an `EEXIST`, an open, or the same refusal.
pub(super) fn retry_races<T>(mut call: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let (mut races, mut escapes) = (0, 0);
    loop {
        match call() {
            Err(error) if error.raw_os_error() == Some(libc::EINTR) => {}
            Err(error) if error.raw_os_error() == Some(libc::EAGAIN) && races < RACE_RETRIES => {
                races += 1;
            }
            Err(error) if error.raw_os_error() == Some(libc::EXDEV) && escapes < ESCAPE_RETRIES => {
                escapes += 1;
            }
            result => return result,
        }
    }
}

/// Checks that the kernel serves `openat2` to this process, the call every
/// path `beneath` resolves by.
///
/// A caller makes it at its first use, so the Linux 5.6 floor is met there
/// rather than at the first call that needs `openat2` (a call on a single
/// name doesn't).
///
/// It makes one `openat2` the kernel refuses as malformed (`EINVAL`) before
/// reading any argument, so it opens and touches nothing; a seccomp filter
/// refusing `openat2` answers first, with a code of its own. Once it finds
/// `openat2` unserved, it says so again without a call, since a filter can
/// be added to a process but never removed.
///
/// # Errors
///
/// Returns an error of kind [`io::ErrorKind::Unsupported`], with no OS
/// code, when `openat2` isn't served.
pub fn check_openat2() -> io::Result<()> {
    check_once(&UNSERVED, probe_openat2)
}

/// Set once [`check_openat2`] finds `openat2` unserved, which stays so.
static UNSERVED: AtomicBool = AtomicBool::new(false);

/// [`check_openat2`] over its record, `unserved`, and its call, `probe`:
/// the probe is made until it once fails, and never after.
pub(super) fn check_once(
    unserved: &AtomicBool,
    probe: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if unserved.load(Ordering::Relaxed) {
        return Err(unavailable(&"an earlier check found it unserved"));
    }
    probe().map_err(|error| {
        unserved.store(true, Ordering::Relaxed);
        unavailable(&error)
    })
}

/// `openat2`'s error as [`open`](super::open) returns it: an `ENOSYS`, or an `EPERM`
/// when [`check_openat2`] finds `openat2` unserved (a seccomp filter
/// refusing it with `EPERM`), says what's missing and keeps no OS code, so
/// no caller reads it as any other unsupported call or as a refused
/// permission; any other is as the kernel gave it.
pub(super) fn to_openat2_error(
    error: io::Error,
    check: impl FnOnce() -> io::Result<()>,
) -> io::Error {
    match error.raw_os_error() {
        Some(libc::ENOSYS) => unavailable(&error),
        Some(libc::EPERM) if check().is_err() => unavailable(&error),
        _ => error,
    }
}

/// The error saying `openat2` is missing, `cause` the call's error or why
/// no call was made.
fn unavailable(cause: &dyn std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "openat2 is unavailable, which takes Linux 5.6 or later and no seccomp filter \
             refusing it, and no path opens without it: {cause}"
        ),
    )
}

/// One `openat2` with a size below any `open_how`'s: `Ok` when the kernel
/// answers it, with `EINVAL`, else the answer.
#[expect(
    unsafe_code,
    reason = "std has no `openat2`, and a raw system call is `unsafe`"
)]
pub(super) fn probe_openat2() -> io::Result<()> {
    // SAFETY: with a size of 0 the kernel returns `EINVAL` before reading
    // the path or `how`, both null, and opens nothing; a filter's answer
    // reads nothing either
    let result = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            std::ptr::null::<libc::c_char>(),
            std::ptr::null::<libc::open_how>(),
            0usize,
        )
    };
    to_probe_answer(result, io::Error::last_os_error())
}

/// What a probe's `result` and the error it left say: `Ok` for the kernel's
/// `EINVAL`, else the answer as an error.
pub(super) fn to_probe_answer(result: libc::c_long, error: io::Error) -> io::Result<()> {
    if result != -1 {
        Err(io::Error::other(format!(
            "openat2 answered {result} to a call the kernel refuses"
        )))
    } else if error.raw_os_error() == Some(libc::EINVAL) {
        Ok(())
    } else {
        Err(error)
    }
}
