//! Raw system calls the safe std API lacks, kept in one crate so every gro
//! crate but this one and `gro_v8`, its twin for the V8 calls `rusty_v8`
//! exposes only as `unsafe`, stays free of `unsafe`: they forbid it, and
//! this one denies it and allows it per function, each `unsafe` block
//! beside the argument for why it's sound.
//!
//! Linux-only: each call is Linux's, and built for another OS the crate
//! fails to compile.
//!
//! - [`close_inherited_fds`] closes every file descriptor above stderr, the
//!   ones a process inherits from its parent, which a kernel box that gates
//!   only new opens doesn't reach.
//! - [`clear_env`] clears the process's environment, so no library the
//!   process runs later reads a variable; [`set_env`] sets one variable and
//!   [`remove_env`] removes one, each while the process has one thread.
//! - [`limit_data`] caps the process's data segment (`RLIMIT_DATA`), its
//!   soft and hard limits alike, so it can't be raised again.
//! - [`set_default_thread_stack`] lowers the stack size of a thread started
//!   without one, which glibc otherwise takes from `RLIMIT_STACK`, never
//!   raising it; `default_thread_stack` reads it.
//! - [`stack_start`] reads the calling thread's stack start as V8 takes it,
//!   the address V8's limit on JS's stack is measured from.
//! - [`thread_count`] reads the process's thread count, which a box or a
//!   process-wide change installed from one thread needs to be 1.
//! - [`settled_thread_count`] reads it until it's 1, a while, so a thread
//!   just joined, still counted, doesn't count.
//! - [`wait_child`] reaps a child process by `wait4`, returning its exit
//!   status with its peak resident set size ([`Reaped`]), which std's `wait`
//!   drops.
//! - [`kill_process_group`] sends `SIGKILL` to a process group by its id,
//!   for a watchdog that doesn't own the child another thread is reaping,
//!   and [`signal_process_group`] any signal.
//! - [`signal`] kills the process groups a process spawned when a signal
//!   ends it, and passes the signal on to its children when a process
//!   sent it.
//! - [`cloexec_inherited_fds`] marks every descriptor above stderr
//!   close-on-exec, so a child is handed none the process inherited.
//! - [`raise_open_files_limit`] raises the soft limit on the process's open
//!   descriptors to its hard one, as Node does as it starts.
//! - [`exit_now`] ends the process by `_exit`, running none of its teardown.
//! - [`write_unbuffered`] writes to a descriptor by one `write`, where std's
//!   `Stdout` buffers what a write leaves and writes it ahead of the next.
//! - [`read_unbuffered`] reads from a descriptor by one `read`, where std's
//!   `Stdin` reads ahead of what it's asked for, and [`wait_readable`] waits for
//!   one to have something to read.
//! - [`may_execute`] asks whether the process may execute a file, by
//!   `access`, as `execve` would judge it.
//! - [`beneath`] makes the filesystem calls confined beneath a directory
//!   descriptor, each path resolved by one `openat2` with `RESOLVE_BENEATH`:
//!   opening, `stat`, listing a directory, and making, removing, and
//!   renaming an entry.
//! - [`namespace`] enters a private user namespace with a network or a
//!   mount namespace or both, one `unshare` and the maps written after it,
//!   its refusals told apart from a failure after it, and brings a network
//!   namespace's loopback interface up.
//! - [`mounts`] makes the mount calls of a process in its own mount
//!   namespace: a directory's tree cloned, a tree set read-only, a clone
//!   mounted back over where it came from.
//! - [`reopen_stdio_terminals`] opens a terminal on stdin, stdout, or
//!   stderr again on the mounts the process is in now, so a read-only one
//!   holds its mode.
//! - [`make_stdio_blocking`] clears `O_NONBLOCK` on the streams a child is
//!   about to inherit, and [`restore_stdio_nonblocking`] sets it back as the
//!   process ends.
//! - [`capabilities`] drops every capability the process holds, or all but
//!   the one a mount takes, and reads the sets back.
//! - [`set_not_dumpable`] marks the process not dumpable, so no other
//!   process of its user reads its memory or its environment through
//!   `/proc`; [`is_dumpable`] reads it.
//! - [`lower_hard_limit`] lowers a resource's hard limit, the soft one with
//!   it where it's higher, never raising either; [`resource_limit`] reads
//!   a resource's limits.
//! - [`private_dir`] makes a directory private to the process beneath a
//!   directory's descriptor, refusing any entry already at its name.
//! - [`file_handle`] reads a directory's file handle, the kernel's identity
//!   for it, which a directory made again at the same path doesn't share.
//! - [`effective_uid`] reads the process's effective user id.
//! - [`lookup_error_text`] gives the C library's words for a failed name lookup's
//!   number.
//!
//! With the `child` feature, which `gro_runtime` enables, so a crate without
//! it builds no tokio, it also has:
//!
//! - `child`, which holds a child process, or the process that made a socket
//!   pair, by its pidfd: opening it, signaling through it, reading how the child
//!   ended with or without reaping it, and waiting for its exit on a tokio
//!   runtime's reactor; and sets `SIGCHLD` back to its default, so the kernel
//!   never reaps a child itself.
//! - `helper`, which makes the control pair a helper process outside a run's
//!   box is spoken to over, passes a descriptor across it, reads and writes a
//!   socket another process shares without waiting whatever its flags, waits on
//!   both with tokio, and moves the helper to a session with no terminal.
//! - `inotify`, which watches directories for changes to their entries, each by
//!   its descriptor, and waits for them with tokio.
//! - `process_list`, which gives a run a process list of its own, a pid namespace
//!   with a `/proc` that shows it, made with its other namespaces: the calling
//!   process stays outside, waits for the run, and ends as it ended.
//!
//! With the `testing` feature, which only tests enable (`gro_cli`'s, from its
//! dev-dependencies), it also has:
//!
//! - `signal::signal_thread`, which sends a signal to one thread by
//!   `tgkill`, the call the box allows and Landlock's signal scope keeps
//!   inside it.
//! - `signal::reserving_on_this_thread`, how many slots of the signal
//!   handler's tables the calling thread holds reserved and not armed, so
//!   a launch's tests check its steps are where they say.
//! - `map_anonymous` and `protect_anonymous`, which map an anonymous page
//!   with a protection, or map one and change it to that protection, and
//!   unmap it, so a box's tests reach its rule on executable mappings.
//! - `attempts`, calls std has no way to make, so a box's tests reach its rules
//!   on them, and one that has a process let them be tried on it.
//!
//! Its own `cargo test -p gro_sys` turns no feature on, so the `signal`
//! test's hand-off case, which needs `testing`, runs only with
//! `--features testing` or where a workspace test unifies the feature in
//! from `gro_cli`'s dev-dependencies.

#[cfg(not(target_os = "linux"))]
compile_error!("gro_sys is Linux-only: its system calls are Linux's");

use std::io;

mod env;
mod fds;
mod limits;
mod lookup;
#[cfg(feature = "testing")]
mod mapping;
mod process;
mod stdio_flags;
mod terminal;
mod thread;

#[cfg(feature = "testing")]
pub mod attempts;
pub mod beneath;
pub mod capabilities;
#[cfg(feature = "child")]
pub mod child;
pub mod file_handle;
#[cfg(feature = "child")]
pub mod helper;
#[cfg(feature = "child")]
pub mod inotify;
pub mod mounts;
pub mod namespace;
pub mod private_dir;
#[cfg(feature = "child")]
pub mod process_list;
pub mod signal;

pub use env::{clear_env, remove_env, set_env};
pub use fds::{
    UnboxedDescriptors, UnboxedStdio, WritableFile, cloexec_inherited_fds, close_inherited_fds,
    socket_is_connected_unix_stream, unboxed_descriptors, unboxed_stdio,
};
pub use limits::{
    Resource, ResourceLimit, limit_data, lower_hard_limit, raise_open_files_limit, resource_limit,
};
pub use lookup::lookup_error_text;
#[cfg(feature = "testing")]
pub use mapping::{map_anonymous, protect_anonymous};
pub(crate) use process::positive_pid;
pub use process::{
    Reaped, is_dumpable, kill_process_group, set_not_dumpable, signal_process_group, wait_child,
};
pub use stdio_flags::{make_stdio_blocking, restore_stdio_nonblocking};
pub use terminal::reopen_stdio_terminals;
pub use thread::{
    THREAD_COUNT_READS, set_default_thread_stack, settled_thread_count, thread_count,
};
#[cfg(target_env = "gnu")]
pub use thread::{default_thread_stack, stack_start};

/// The process's effective user id, by `geteuid`.
#[expect(
    unsafe_code,
    reason = "std has no effective user id, and a libc call is `unsafe`"
)]
pub fn effective_uid() -> u32 {
    // SAFETY: `geteuid` takes nothing, always succeeds, and touches no
    // memory of the process's
    unsafe { libc::geteuid() }
}

/// Whether the process may execute the file at `path`, by `access(2)`.
///
/// It asks with `X_OK`, judged by the process's real user and group, as
/// Node's `accessSync(path, X_OK)` judges it, symlinks followed. A file it
/// may run has an execute bit for it, or, for root, any execute bit at all.
///
/// # Errors
///
/// Returns the call's error but for `EACCES`, which is `false`: `ENOENT`
/// for nothing at the path, `ENOTDIR`, `ELOOP`, and the like, and
/// `EINVAL` for a path holding a NUL byte.
#[expect(unsafe_code, reason = "`access` takes a raw C string")]
pub fn may_execute(path: &std::path::Path) -> io::Result<bool> {
    use std::os::unix::ffi::OsStrExt as _;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call,
    // which only reads it.
    let result = unsafe { libc::access(path.as_ptr(), libc::X_OK) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EACCES) {
        Ok(false)
    } else {
        Err(error)
    }
}

/// Ends the process now with `code`, by `_exit`.
///
/// No `atexit` handler, no C++ static destructor, and no stdio flush runs,
/// so a process whose other threads may be mid-operation (V8's workers, out
/// of memory) exits by its code rather than crashing in teardown. Anything
/// the caller wrote must be flushed first.
#[expect(
    unsafe_code,
    reason = "std has no `_exit`, and a libc call is `unsafe`"
)]
pub fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` takes an integer, reads no memory of the process's,
    // and never returns; skipping the process's teardown is its purpose
    unsafe { libc::_exit(code) }
}

/// Writes as much of `bytes` to `fd` as one `write(2)` takes, returning how
/// many bytes it took, buffering nothing.
///
/// std writes stdout through a line buffer that keeps what a failed or
/// partial write left and writes it ahead of the next write, so bytes a
/// caller was told failed could still land; a write here either took its
/// bytes or reports the call's error, and leaves nothing behind.
///
/// # Errors
///
/// Returns the call's error: `EAGAIN` (`WouldBlock`) on a descriptor
/// something made non-blocking, `EINTR` when a signal interrupted it before
/// it took anything, `EPIPE` when the reader has gone, and the like.
#[expect(
    unsafe_code,
    reason = "std writes a borrowed descriptor only through its buffer or a duplicate"
)]
pub fn write_unbuffered(fd: std::os::fd::BorrowedFd<'_>, bytes: &[u8]) -> io::Result<usize> {
    use std::os::fd::AsRawFd as _;
    // a count past `isize::MAX` is the implementation's to define, and
    // Linux takes less than that in one call anyway
    let length = bytes.len().min(isize::MAX.unsigned_abs());
    // SAFETY: `fd` is open for as long as it's borrowed, and `bytes` is
    // readable for `length` bytes, which `write` only reads
    let written = unsafe { libc::write(fd.as_raw_fd(), bytes.as_ptr().cast(), length) };
    usize::try_from(written).map_err(|_| io::Error::last_os_error())
}

/// Reads what one `read(2)` of `fd` gives into `buffer`, returning how many
/// bytes it put there, 0 at the end.
///
/// std reads stdin through a buffer it fills past what it's asked for, so a
/// child that inherits the descriptor would miss what the buffer took; a read
/// here takes no more than `buffer` holds.
///
/// # Errors
///
/// Returns the call's error: `EAGAIN` (`WouldBlock`) on a descriptor
/// something made non-blocking, `EINTR` when a signal interrupted it before
/// it read anything, and the like.
#[expect(
    unsafe_code,
    reason = "std reads a borrowed descriptor only through its buffer or a duplicate"
)]
pub fn read_unbuffered(fd: std::os::fd::BorrowedFd<'_>, buffer: &mut [u8]) -> io::Result<usize> {
    use std::os::fd::AsRawFd as _;
    // as for a write
    let length = buffer.len().min(isize::MAX.unsigned_abs());
    // SAFETY: `fd` is open for as long as it's borrowed, and `buffer` is
    // writable for `length` bytes, which are all `read` writes
    let read = unsafe { libc::read(fd.as_raw_fd(), buffer.as_mut_ptr().cast(), length) };
    usize::try_from(read).map_err(|_| io::Error::last_os_error())
}

/// Waits on this thread until a read of `fd` wouldn't, for one something made
/// non-blocking: until it has bytes, its end, or an error to give.
///
/// # Errors
///
/// Returns `poll`'s error: `EINTR` when a signal interrupted it, or `ENOMEM`.
#[expect(unsafe_code, reason = "std has no `poll`, and a libc call is `unsafe`")]
pub fn wait_readable(fd: std::os::fd::BorrowedFd<'_>) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
    let mut polled = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `poll` reads and writes the one `pollfd` it's told of, a live,
    // writable local
    if unsafe { libc::poll(&raw mut polled, 1, -1) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `error`, of the same kind, its message prefixed with `what`.
pub(crate) fn context(what: &str, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{what}: {error}"))
}
