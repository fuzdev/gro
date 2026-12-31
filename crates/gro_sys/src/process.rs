//! Reaping a child, signaling a process group, and the dumpable mark.

use std::io;

#[cfg(doc)]
use crate::namespace;

/// A child reaped by [`wait_child`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaped {
    /// How it exited.
    pub status: std::process::ExitStatus,
    /// Its peak resident set size in KiB, the kernel's `ru_maxrss`: the
    /// largest of its own and that of each descendant it reaped.
    ///
    /// Not the child's own peak alone: `exec` folds the peak of the memory
    /// the child ran in before it into `ru_maxrss`. Spawned sharing its
    /// parent's memory (`vfork`, or `posix_spawn`, std's path), that is the
    /// parent's own peak, so a child whose peak is below its parent's reads
    /// the parent's; forked, it is the copy's, which starts at the size of
    /// what was copied.
    pub max_rss_kib: u64,
}

/// Waits for `child` to exit and reaps it by `wait4`, returning its exit
/// status and peak resident set size ([`Reaped`]), retrying an interrupted
/// wait. It takes the child by value, so nothing reaps it twice.
///
/// # Errors
///
/// Returns the call's error, such as `ECHILD` when the child was reaped
/// already some other way.
#[expect(
    unsafe_code,
    reason = "std's `wait` drops the resource usage, and a raw system call is `unsafe`"
)]
pub fn wait_child(child: std::process::Child) -> io::Result<Reaped> {
    use std::os::unix::process::ExitStatusExt as _;

    let pid = libc::pid_t::try_from(child.id())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a pid past pid_t"))?;
    // its handles close here, as std's `wait` closes stdin first
    drop(child);
    let mut status: libc::c_int = 0;
    // SAFETY: an all-zero `rusage` is a valid value of the plain-integer
    // struct
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `wait4` writes only to the two pointers, each to a live
        // local of the type it expects, and reaps only `pid`, a child of this
        // process that `child`, now consumed, named
        let result = unsafe { libc::wait4(pid, &raw mut status, 0, &raw mut usage) };
        if result == pid {
            break;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(Reaped {
        status: std::process::ExitStatus::from_raw(status),
        max_rss_kib: u64::try_from(usage.ru_maxrss).unwrap_or(0),
    })
}

/// Sends `SIGKILL` to every process of the group `pgid`, by `kill` with the
/// id negated ([`signal_process_group`]).
///
/// That is a child spawned as the leader of its own group
/// (`CommandExt::process_group(0)`) and what it spawned, which, holding the
/// leader's pipes, would otherwise keep a reader of them waiting. For a
/// watchdog that ends a child another thread is reaping with [`wait_child`],
/// which owns the child, so std's `Child::kill` can't reach it.
///
/// # Errors
///
/// As [`signal_process_group`]'s.
pub fn kill_process_group(pgid: u32) -> io::Result<()> {
    signal_process_group(pgid, libc::SIGKILL)
}

/// Sends `signal` to every process of the group `pgid`, by `kill` with the
/// id negated.
///
/// The id names the group only while its leader isn't reaped: a caller
/// signals only a group it knows isn't reaped yet, as far as it can know,
/// since the id is free for reuse once it is. A leader held by its pidfd
/// and read without reaping (`child::Pidfd::ended`) is known.
///
/// # Errors
///
/// Returns the call's error: `ESRCH` when no process is in the group,
/// `EPERM` when none may be signaled, or `EINVAL` for an invalid signal, or
/// an id past `pid_t` or not above 1.
pub fn signal_process_group(pgid: u32, signal: libc::c_int) -> io::Result<()> {
    // group 1 would be `kill(-1)`, every process the caller may signal
    if pgid <= 1 {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    send(-positive_pid(pgid)?, signal)
}

/// Whether the group `pgid` has no process, one ended and not reaped counting as
/// one. An id another group has taken since is that group's.
#[cfg(feature = "child")]
pub fn process_group_is_gone(pgid: u32) -> bool {
    signal_process_group(pgid, 0).is_err_and(|error| error.raw_os_error() == Some(libc::ESRCH))
}

/// `id` as a `pid_t` above 0, or `EINVAL`.
pub fn positive_pid(id: u32) -> io::Result<libc::pid_t> {
    libc::pid_t::try_from(id)
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| io::Error::from_raw_os_error(libc::EINVAL))
}

/// `kill(target, signal)`, for a `target` that is a process (above 0) or a
/// group (below -1), never 0 or -1, which name the caller's group or every
/// process.
#[expect(
    unsafe_code,
    reason = "std kills only a child it owns, and a libc call is `unsafe`"
)]
fn send(target: libc::pid_t, signal: libc::c_int) -> io::Result<()> {
    debug_assert!(!matches!(target, 0 | -1), "{target}");
    // SAFETY: `kill` takes two integers and reads or writes none of this
    // process's memory; the callers pass one process or one group, never 0
    // or -1
    let result = unsafe { libc::kill(target, signal) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Marks the process not dumpable (`PR_SET_DUMPABLE` 0).
///
/// Then no process of its user may attach to it or read its memory, its
/// environment, its mappings, or its descriptors through `/proc/<pid>/`,
/// a program it starts inside its box among them, unless it holds
/// `CAP_SYS_PTRACE` over it; and no core is dumped of it. A debugger or
/// `perf` attaching from outside is refused the same way; one that starts
/// the process, attached or counting before the mark, keeps going.
///
/// The mark is the whole process's, every thread's. An `exec` clears it,
/// and a change of the process's ids or a gain of capabilities sets it to
/// `fs.suid_dumpable` (0 by default, not dumpable). Entering a user
/// namespace the process owns isn't a gain, and leaves the mark as it was.
///
/// # Order
///
/// Mark the process after [`namespace::enter_user_net_namespace`], never
/// before: the mark makes the process's own `/proc/self` files root's, so
/// the namespace's maps can't be written and the process is stranded in
/// it ([`namespace::NamespaceError::Stranded`]). Once marked, the process
/// can't read its own `/proc/self/environ`, `auxv`, or `mem` either; its
/// `status`, `stat`, `maps`, and `fd` it still reads.
///
/// # Errors
///
/// Returns the call's error, which a valid argument never gets.
#[expect(unsafe_code, reason = "`prctl` is a libc call, which is `unsafe`")]
pub fn set_not_dumpable() -> io::Result<()> {
    let zero: libc::c_ulong = 0;
    // SAFETY: `PR_SET_DUMPABLE` takes integers and touches no memory of the
    // process's
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, zero, zero, zero, zero) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the process is dumpable (`PR_GET_DUMPABLE`): `false` once
/// [`set_not_dumpable`] marked it.
///
/// # Errors
///
/// Returns the call's error, which a valid argument never gets.
#[expect(unsafe_code, reason = "`prctl` is a libc call, which is `unsafe`")]
pub fn is_dumpable() -> io::Result<bool> {
    let zero: libc::c_ulong = 0;
    // SAFETY: `PR_GET_DUMPABLE` takes integers, touches no memory of the
    // process's, and returns the mark
    let mark = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, zero, zero, zero, zero) };
    if mark < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(mark != 0)
    }
}

#[cfg(test)]
mod tests {
    /// A reaped child's status is its exit's, and its peak is counted.
    #[test]
    fn wait_child_reaps_with_the_status_and_the_peak() {
        let child = std::process::Command::new("sh")
            .args(["-c", "exit 3"])
            .spawn()
            .unwrap();
        let reaped = super::wait_child(child).unwrap();
        assert_eq!(reaped.status.code(), Some(3));
        assert!(reaped.max_rss_kib > 0, "{reaped:?}");
    }

    /// An id past `pid_t`, or one that would name the caller's group or
    /// every process, is refused. That it guards nothing is the signal
    /// tables' test's, the one test of this binary that reserves a slot.
    #[test]
    fn a_group_id_not_above_1_is_refused() {
        for pid in [0, 1, u32::MAX] {
            let error = super::kill_process_group(pid).unwrap_err();
            assert_eq!(error.raw_os_error(), Some(libc::EINVAL), "{pid}");
        }
    }

    /// A killed group takes the leader's children with it.
    #[test]
    fn kill_process_group_kills_the_leader_and_its_children() {
        use std::io::Read as _;
        use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};

        let mut leader = std::process::Command::new("sh")
            .args(["-c", "sleep 60 & echo started; wait"])
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut stdout = leader.stdout.take().unwrap();
        let mut started = [0; 8];
        stdout.read_exact(&mut started).unwrap();
        super::kill_process_group(leader.id()).unwrap();
        // the pipe closes only when `sleep`, which holds it too, is gone
        let mut rest = Vec::new();
        stdout.read_to_end(&mut rest).unwrap();
        assert_eq!(leader.wait().unwrap().signal(), Some(libc::SIGKILL));
    }
}
