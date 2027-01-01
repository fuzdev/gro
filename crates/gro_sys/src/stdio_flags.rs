//! Making stdin, stdout, and stderr blocking for a child that inherits them,
//! and non-blocking again as the process ends.
//!
//! `O_NONBLOCK` is a flag of the open file, which every process holding it
//! shares, so a child inherits it, and most programs take the `EAGAIN` it
//! answers for an error: `cat` of an empty pipe ends with `Resource
//! temporarily unavailable`. [`make_stdio_blocking`] clears it on the streams
//! a child is about to inherit, and [`restore_stdio_nonblocking`] sets it back
//! on those that had it, for whoever set it. Between the two it's clear for
//! every holder.
//!
//! What's set back is what was set before the first child that inherits a
//! stream, never what a later call finds: a child can set the flag itself, and
//! one that's killed leaves it set.
//!
//! A launch and the signal handler run on different threads, and the launch's
//! slot of the handler's tables orders them: the flags are cleared with the
//! slot reserved, the handler sets them back once no slot is, and none is
//! reserved after it began ([`crate::signal::guard_children_on_signal`]). It
//! waits a second at most, so a launch that stalls that long between the two,
//! then clears them in the moment before the process is gone, leaves them
//! blocking.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::fds::{set_status_flags, status_flags};

/// The three streams.
const STDIO: [libc::c_int; 3] = [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO];

/// The bit of [`NONBLOCKING`] that says the three were read.
const READ: u8 = 1 << 7;

/// Which of the three were non-blocking before a child inherited any, each the
/// bit of its number, beside [`READ`]; 0 until then. Lock-free, so a signal
/// handler reads it.
static NONBLOCKING: AtomicU8 = AtomicU8::new(0);

/// Clears `O_NONBLOCK` on each of stdin, stdout, and stderr that `inherited`
/// says a child about to start inherits, where it's set.
///
/// The first call for a child that inherits one notes which of the three had
/// it, for [`restore_stdio_nonblocking`]. Call it on the thread that holds the
/// child's slot reserved and not armed, or a signal that ends the process can
/// set the flags back before they're cleared. A stream whose flags can't be
/// read or set is left as it is: the child may still work with it.
pub fn make_stdio_blocking(inherited: [bool; 3]) {
    if !inherited.contains(&true) {
        return;
    }
    if NONBLOCKING.load(Ordering::SeqCst) == 0 {
        let was = STDIO
            .into_iter()
            .filter(|&fd| is_nonblocking(fd))
            .fold(READ, |was, fd| was | (1 << fd));
        // a racing call that noted first did so before it cleared any, so its
        // note stands
        let _ = NONBLOCKING.compare_exchange(0, was, Ordering::SeqCst, Ordering::SeqCst);
    }
    for (fd, inherited) in STDIO.into_iter().zip(inherited) {
        if inherited {
            set_nonblocking(fd, false);
        }
    }
}

/// Sets `O_NONBLOCK` back on each of stdin, stdout, and stderr that had it
/// when [`make_stdio_blocking`] first looked, as the process ends, or does
/// nothing where no child inherited one.
///
/// It's async-signal-safe, its one call `fcntl`.
pub fn restore_stdio_nonblocking() {
    let was = NONBLOCKING.load(Ordering::SeqCst);
    for fd in STDIO {
        if was & (1 << fd) != 0 {
            set_nonblocking(fd, true);
        }
    }
}

/// Whether `fd` is non-blocking; `false` where its flags can't be read.
fn is_nonblocking(fd: libc::c_int) -> bool {
    status_flags(fd).is_ok_and(|flags| flags & libc::O_NONBLOCK != 0)
}

/// Sets or clears `O_NONBLOCK` on `fd`, its other flags kept, where it isn't
/// so already; one that fails is left.
fn set_nonblocking(fd: libc::c_int, nonblocking: bool) {
    let Ok(flags) = status_flags(fd) else {
        return;
    };
    let wanted = if nonblocking {
        flags | libc::O_NONBLOCK
    } else {
        flags & !libc::O_NONBLOCK
    };
    if wanted != flags {
        let _ = set_status_flags(fd, wanted);
    }
}
