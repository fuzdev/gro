//! Changing the process's environment while it has one thread.

use std::ffi::OsString;
use std::io;

#[cfg(doc)]
use crate::close_inherited_fds;
use crate::thread::{settled_thread_count, thread_count};

/// Clears the process's environment but the variables named in `kept`.
///
/// Each kept variable is set again to the value it had, so nothing the
/// process runs after reads any other: not its own code, and not a
/// library's (`getenv` from C, or `std::env` from Rust). It clears by
/// `clearenv`, so every entry goes, malformed ones included (a name with no
/// `=`, or one std can't remove), then sets each kept variable that was
/// set, its value read first.
///
/// # Precondition
///
/// Nothing in the process holds a pointer into the environment, such as a
/// string `getenv` returned: on `clearenv`, musl frees the strings `setenv`
/// made, and a C library that kept one would then read freed memory (glibc
/// never frees them). That holds on the main thread at the start of `main`,
/// before the process has started any library that keeps one: std copies
/// what it reads.
///
/// The function is safe, not `unsafe`, with the precondition documented
/// rather than typed, as [`close_inherited_fds`]'s: its one caller, in
/// `gro eval`, is in a crate that forbids `unsafe`. Changing the
/// environment races with any other thread that reads or writes it, so
/// before changing anything it reads the process's thread count from
/// `/proc/self/status` and refuses unless it's 1; a thread can only start
/// from this one, which is in this call. The check can't see a pointer the
/// calling thread kept from an earlier read.
///
/// # Errors
///
/// Returns an error, with nothing changed, when the thread count can't be
/// read or isn't 1, or when a name in `kept` is empty or holds a `=` or a
/// NUL; when `clearenv` fails, or a kept variable can't be set again, the
/// environment may be left cleared.
#[expect(
    unsafe_code,
    reason = "changing the environment is `unsafe`: another thread may read it"
)]
pub fn clear_env_except(kept: &[&str]) -> io::Result<()> {
    let threads = thread_count()?;
    if threads != 1 {
        return Err(io::Error::other(format!(
            "the process has {threads} threads, not 1, so another may read the environment"
        )));
    }
    if let Some(name) = kept
        .iter()
        .find(|name| name.is_empty() || name.contains(['=', '\0']))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name:?} can't name an environment variable"),
        ));
    }
    // read before the clear, each value a copy; a value from the environment
    // holds no NUL, so setting it again can't panic
    let values: Vec<(&str, OsString)> = kept
        .iter()
        .filter_map(|&name| std::env::var_os(name).map(|value| (name, value)))
        .collect();
    // SAFETY: `clearenv` reads and writes only the environment, which no
    // other thread exists to touch (the count above is 1, and only this
    // thread could start one); that nothing holds a pointer into it is this
    // function's precondition
    if unsafe { libc::clearenv() } != 0 {
        return Err(io::Error::other("clearenv failed"));
    }
    for (name, value) in values {
        // SAFETY: as above, the process's one thread is this call's; the name
        // was checked to hold no `=` or NUL and isn't empty, and the value,
        // from the environment, holds no NUL, so std's checks pass
        unsafe { std::env::set_var(name, value) };
    }
    Ok(())
}

/// Sets the environment variable `name` to `value` in the process's
/// environment, which every library and every program the process starts
/// afterward reads.
///
/// # Precondition
///
/// Nothing in the process holds a pointer into the environment, such as a
/// string `getenv` returned, which a set may leave dangling: a C library
/// may free the string it replaces (musl does; glibc never frees them, but
/// may move the array that holds them). That holds on the main thread
/// before the process has started a library that keeps one: std copies
/// what it reads.
///
/// The function is safe, not `unsafe`, with the precondition documented
/// rather than typed, as [`clear_env_except`]'s: its caller, the run's
/// start, is in a crate that forbids `unsafe`. Changing the environment
/// races with any other thread that reads or writes it, so before changing
/// anything it reads the process's thread count, once a thread just joined
/// has left it ([`settled_thread_count`]), and refuses unless it's 1; a
/// thread can only start from this one, which is in this call. The check
/// can't see a pointer the calling thread kept from an earlier read.
///
/// # Errors
///
/// Returns an error, with nothing changed, when the thread count can't be
/// read or isn't 1, when `name` is empty or holds a `=` or a NUL, or when
/// `value` holds a NUL.
#[expect(
    unsafe_code,
    reason = "changing the environment is `unsafe`: another thread may read it"
)]
pub fn set_env(name: &str, value: &std::ffi::OsStr) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    check_env_name(name)?;
    if value.as_bytes().contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name}'s value holds a NUL, which no environment variable's can"),
        ));
    }
    alone_with_environment()?;
    // SAFETY: the process's one thread is this call's (the settled count
    // above is 1, and only this thread could start another), so no other
    // reads or writes the environment while it changes; the name was
    // checked to be non-empty and to hold no `=` or NUL, and the value no
    // NUL, so std's checks pass; that nothing holds a pointer into the
    // environment is this function's precondition
    unsafe { std::env::set_var(name, value) };
    Ok(())
}

/// Removes the environment variable `name` from the process's environment,
/// if it's set, so no library or program the process starts afterward reads
/// it.
///
/// # Precondition
///
/// As [`set_env`]'s: nothing in the process holds a pointer into the
/// environment.
///
/// # Errors
///
/// Returns an error, with nothing changed, when the thread count can't be
/// read or isn't 1, once settled, or when `name` is empty or holds a `=` or
/// a NUL.
#[expect(
    unsafe_code,
    reason = "changing the environment is `unsafe`: another thread may read it"
)]
pub fn remove_env(name: &str) -> io::Result<()> {
    check_env_name(name)?;
    alone_with_environment()?;
    // SAFETY: as in `set_env`: the process's one thread is this call's, and
    // the name was checked, so std's checks pass; nothing holding a pointer
    // into the environment is the precondition
    unsafe { std::env::remove_var(name) };
    Ok(())
}

/// Refuses an environment variable's `name` that is empty or holds a `=`
/// or a NUL, which no variable's can, before any change.
fn check_env_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name.contains(['=', '\0']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name:?} can't name an environment variable"),
        ));
    }
    Ok(())
}

/// Refuses a change to the environment unless the process has one thread,
/// once a thread just joined has left the count.
fn alone_with_environment() -> io::Result<()> {
    let threads = settled_thread_count()?;
    if threads != 1 {
        return Err(io::Error::other(format!(
            "the process has {threads} threads, not 1, so another may read the environment"
        )));
    }
    Ok(())
}
