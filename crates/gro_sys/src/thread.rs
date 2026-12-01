//! The default thread stack, the stack start, and the thread count.

use std::io;

use crate::context;
#[cfg(doc)]
use crate::limit_data;

/// Lowers the stack size of a thread started without a size of its own to
/// `bytes`, never raising it.
///
/// It reads the default ([`default_thread_stack`]) and keeps it when it's no
/// larger, else sets `bytes` by `pthread_setattr_default_np`.
///
/// Such a thread is one a C or C++ library starts with a default attribute,
/// V8's platform workers among them, any time after the call.
///
/// glibc sizes such a thread's stack by the `RLIMIT_STACK` the process
/// started with, so a parent's large stack limit, a few hundred MiB, would
/// make each one that large, every byte of it counted by [`limit_data`]'s
/// cap. Under an unlimited `RLIMIT_STACK`, glibc takes a smaller default of
/// its own instead, which stands. A thread std starts sets its own size, and
/// keeps it.
///
/// The calls take glibc's lock on its default attribute and touch no other
/// memory of the process's, so they're safe on any thread; a thread starting
/// while they run gets the old size or the new one, and a default another
/// thread sets between the read and the write is replaced.
///
/// Elsewhere than glibc it does nothing: musl sizes such a thread by a
/// fixed default of its own, never by `RLIMIT_STACK`.
///
/// # Errors
///
/// Returns the error of `pthread_getattr_default_np`,
/// `pthread_attr_getstacksize`, `pthread_attr_init`,
/// `pthread_attr_setstacksize` (a size below `PTHREAD_STACK_MIN`), or
/// `pthread_setattr_default_np`, the default unchanged.
#[cfg(target_env = "gnu")]
#[expect(
    unsafe_code,
    reason = "std has no default thread attribute, and a libc call is `unsafe`"
)]
pub fn set_default_thread_stack(bytes: usize) -> io::Result<()> {
    let current = default_thread_stack()
        .map_err(|error| context("failed to read the default thread stack", &error))?;
    if current <= bytes {
        return Ok(());
    }
    let mut attr = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
    // SAFETY: `pthread_attr_init` initializes the attribute the pointer
    // names, a live local of the type it expects
    let code = unsafe { libc::pthread_attr_init(attr.as_mut_ptr()) };
    if code != 0 {
        return Err(context(
            "pthread_attr_init failed",
            &io::Error::from_raw_os_error(code),
        ));
    }
    // SAFETY: the attribute was initialized above and isn't destroyed until
    // below; the call writes only its stack size
    let code = unsafe { libc::pthread_attr_setstacksize(attr.as_mut_ptr(), bytes) };
    let set = if code == 0 {
        // SAFETY: the attribute is initialized, with no stack address or CPU
        // set, which the call would refuse; glibc copies it under its own
        // lock, keeping no pointer to it
        let code = unsafe { pthread_setattr_default_np(attr.as_ptr()) };
        if code == 0 {
            Ok(())
        } else {
            Err(context(
                "pthread_setattr_default_np failed",
                &io::Error::from_raw_os_error(code),
            ))
        }
    } else {
        Err(context(
            "pthread_attr_setstacksize failed",
            &io::Error::from_raw_os_error(code),
        ))
    };
    // SAFETY: the attribute was initialized above and is destroyed once;
    // glibc kept no pointer to it
    unsafe { libc::pthread_attr_destroy(attr.as_mut_ptr()) };
    set
}

/// Elsewhere than glibc, nothing to lower: musl sizes a thread started
/// without a size by a fixed default, never by `RLIMIT_STACK`.
///
/// # Errors
///
/// Never: the signature is glibc's, which can fail.
#[cfg(not(target_env = "gnu"))]
pub const fn set_default_thread_stack(_bytes: usize) -> io::Result<()> {
    Ok(())
}

/// The stack size, in bytes, of a thread started without one, from
/// `pthread_getattr_default_np`.
///
/// # Errors
///
/// Returns the error of a call.
#[cfg(target_env = "gnu")]
#[expect(
    unsafe_code,
    reason = "std has no default thread attribute, and a libc call is `unsafe`"
)]
pub fn default_thread_stack() -> io::Result<usize> {
    let mut attr = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
    // SAFETY: `pthread_getattr_default_np` initializes the attribute the
    // pointer names, a live local of the type it expects, to a copy of the
    // default
    let code = unsafe { pthread_getattr_default_np(attr.as_mut_ptr()) };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code));
    }
    let mut bytes: libc::size_t = 0;
    // SAFETY: the attribute was initialized above; the call writes only to
    // `bytes`, a live local of the type it expects
    let code = unsafe { libc::pthread_attr_getstacksize(attr.as_ptr(), &raw mut bytes) };
    // SAFETY: the attribute was initialized above and is destroyed once
    unsafe { libc::pthread_attr_destroy(attr.as_mut_ptr()) };
    if code == 0 {
        Ok(bytes)
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}

// glibc's, since 2.18; the `libc` crate doesn't declare them
#[cfg(target_env = "gnu")]
#[expect(
    unsafe_code,
    reason = "the `libc` crate lacks these two, so they're declared here, as glibc's headers do"
)]
unsafe extern "C" {
    fn pthread_setattr_default_np(attr: *const libc::pthread_attr_t) -> libc::c_int;
    fn pthread_getattr_default_np(attr: *mut libc::pthread_attr_t) -> libc::c_int;
}

/// The calling thread's stack start, its highest address, as V8 takes it
/// (`base::Stack::GetStackStart` on glibc).
///
/// That's the top of the stack `pthread_getattr_np` reports, or glibc's
/// `__libc_stack_end` when that lies inside it, as it does on the main
/// thread, or when the call fails, as it can on the main thread. V8 holds JS
/// to a limit below this address, so a caller on the same thread finds how
/// much of the limit's stack is left from it.
///
/// Every call asks again: it reads the thread's attributes, a system call
/// among them, so a caller that needs it more than once keeps it.
#[cfg(target_env = "gnu")]
#[expect(
    unsafe_code,
    reason = "std has no thread attributes, and a libc call and a C static are `unsafe`"
)]
pub fn stack_start() -> usize {
    // SAFETY: glibc's dynamic loader sets `__libc_stack_end` before any code
    // of the process runs and never writes it again, so the read races
    // nothing; only the address it holds is used, never what's there
    let libc_stack_end = unsafe { __libc_stack_end }.addr();
    let mut attr = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
    // SAFETY: `pthread_getattr_np` initializes the attribute the pointer
    // names, a live local of the type it expects, from the thread
    // `pthread_self` names, the calling one, alive for the call
    let code = unsafe { libc::pthread_getattr_np(libc::pthread_self(), attr.as_mut_ptr()) };
    if code != 0 {
        // the attribute is uninitialized, so there's nothing to destroy
        return libc_stack_end;
    }
    let mut base: *mut libc::c_void = std::ptr::null_mut();
    let mut size: libc::size_t = 0;
    // SAFETY: the attribute was initialized above; the call writes only to
    // `base` and `size`, live locals of the types it expects
    let code = unsafe { libc::pthread_attr_getstack(attr.as_ptr(), &raw mut base, &raw mut size) };
    // SAFETY: the attribute was initialized above and is destroyed once
    unsafe { libc::pthread_attr_destroy(attr.as_mut_ptr()) };
    if code != 0 {
        // V8 aborts here, on a stack glibc reported without its bounds
        return libc_stack_end;
    }
    let base = base.addr();
    let start = base + size;
    if (base..=start).contains(&libc_stack_end) {
        libc_stack_end
    } else {
        start
    }
}

// glibc's dynamic loader's; the `libc` crate doesn't declare it
#[cfg(target_env = "gnu")]
#[expect(
    unsafe_code,
    reason = "the `libc` crate lacks it, so it's declared here, as glibc's own code does"
)]
unsafe extern "C" {
    static __libc_stack_end: *mut libc::c_void;
}

/// The process's thread count, its `Threads:` line in `/proc/self/status`,
/// read once.
///
/// A thread whose join has returned can stay counted for a moment longer,
/// while the kernel finishes its exit, so a caller that needs the count to
/// reach 1 after a join reads it again ([`settled_thread_count`]).
///
/// # Errors
///
/// Returns an error when the file can't be read or has no thread count.
pub fn thread_count() -> io::Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status").map_err(|error| {
        context(
            "failed to read the thread count from /proc/self/status",
            &error,
        )
    })?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("Threads:"))
        .and_then(|count| count.trim().parse().ok())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "/proc/self/status has no thread count",
            )
        })
}

/// How many times [`settled_thread_count`] reads the thread count before
/// it returns one above 1.
///
/// A thread whose join has returned can stay counted for a moment longer,
/// while the kernel finishes its exit (the joiner wakes when the thread's
/// id is cleared, before the thread is removed from its group).
pub const THREAD_COUNT_READS: usize = 1000;

/// The process's thread count once it has settled: read until it's 1,
/// yielding between reads, at most [`THREAD_COUNT_READS`] times, then the
/// last count read.
///
/// For a caller that needs the process to have one thread, its own, just
/// after joining another: the joined thread, still counted for a moment,
/// isn't another. A count above 1 it returns is most likely a thread
/// that's running.
///
/// # Errors
///
/// As [`thread_count`]'s.
pub fn settled_thread_count() -> io::Result<u64> {
    settle(thread_count)
}

/// [`settled_thread_count`] over `read`, the thread count's reader.
fn settle(mut read: impl FnMut() -> io::Result<u64>) -> io::Result<u64> {
    let mut count = read()?;
    for _ in 1..THREAD_COUNT_READS {
        if count == 1 {
            break;
        }
        std::thread::yield_now();
        count = read()?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    /// A count above 1 is read again until it's 1, or until
    /// `THREAD_COUNT_READS` reads have all been above it; a read's error
    /// is returned.
    #[test]
    fn a_thread_still_counted_is_read_past() {
        use super::{THREAD_COUNT_READS, settle};

        let mut counts = [2, 2, 1, 3].into_iter();
        let mut reads = 0;
        let settled = settle(|| {
            reads += 1;
            Ok(counts.next().unwrap())
        });
        assert_eq!((settled.unwrap(), reads), (1, 3));
        let mut reads = 0;
        let settled = settle(|| {
            reads += 1;
            Ok(2)
        });
        assert_eq!((settled.unwrap(), reads), (2, THREAD_COUNT_READS));
        let mut counts = [2, 0].into_iter();
        let failed = settle(|| {
            counts
                .next()
                .filter(|&count| count > 0)
                .ok_or_else(|| std::io::Error::other("unread"))
        });
        assert!(failed.is_err());
    }

    /// A thread's stack start lies above every frame of the thread and no
    /// further above the first than the thread's stack holds, and a second
    /// read finds the same address.
    #[cfg(target_env = "gnu")]
    #[test]
    fn the_stack_start_is_the_top_of_the_thread_s_stack() {
        const SIZE: usize = 1 << 20;
        let (start, again, here) = std::thread::Builder::new()
            .stack_size(SIZE)
            .spawn(|| {
                let marker = 0u8;
                let here = std::ptr::from_ref(&marker).addr();
                (super::stack_start(), super::stack_start(), here)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(start, again);
        assert!(here < start, "{here:#x} {start:#x}");
        assert!(start - here < SIZE, "{here:#x} {start:#x}");
    }
}
