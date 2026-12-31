//! Opening the terminal on stdin, stdout, or stderr again, through the
//! mounts the process is in now.
//!
//! A descriptor names the mount it was opened on, so one the process
//! inherited is held by no mount it makes after ([`crate::mounts`]): a
//! terminal's mode and times change by it (`fchmod`, `futimens`), or by its
//! link in `/proc/self/fd`, whatever `/dev/pts` now says.
//! [`reopen_stdio_terminals`] opens the terminal again by the path the
//! descriptor's link names and puts that in its place, so each such change
//! meets the read-only mount (`EROFS`). A device is read and written there
//! as before, so what a program does with its terminal still works.
//!
//! What's put in place is the same device file, by its device and inode
//! numbers, on a read-only mount, and one that names a single terminal: its
//! own device number is its terminal's. A name that stands for whichever
//! terminal is current (`/dev/tty`, `/dev/console`) or makes a new one
//! (`/dev/ptmx`, a pseudo-terminal's master) could lead elsewhere, and is
//! kept. All of it is checked on a handle that opens nothing, and the
//! terminal is opened through that handle, so no other device is opened.
//!
//! A terminal's exclusive flag (`TIOCEXCL`) refuses every later open, and
//! outlives the program that set it. A run's seccomp filter refuses setting
//! it, so what sets it is a program in no box, like one the user's shell
//! ran before. A flag found set is cleared for the one open and set back
//! (`open_past_exclusive`), or that terminal couldn't be opened again.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};

use crate::fds::{stat, status_flags};

/// Opens each of stdin, stdout, and stderr that is a terminal again, through
/// the mounts the process is in now, and puts it in the old one's place.
///
/// For a process whose mounts are read-only where the terminal's device file
/// is, called once they are, before a program inherits the three, and before
/// a seccomp filter that refuses `TIOCEXCL`, or a terminal's exclusive flag
/// is cleared and never set back. Each keeps its access mode and its status
/// flags, but `O_ASYNC`, whose signals go to an owner the old one keeps, and
/// is handed to the programs the process starts, as before. Each is opened
/// by itself, so none shares its status flags with another any more, nor
/// with the process that handed it on: an `O_NONBLOCK` set here no longer
/// reaches that process.
///
/// One set exclusive (`TIOCEXCL`) is opened again too, the flag off for the
/// moment that takes, when another process its mode allows can open it, and
/// then set back. Where another process sets or clears the flag at that
/// moment, it can be kept as it was handed on. A program in a run's box can
/// clear it and not set it.
///
/// One that isn't a terminal is left: a regular file shares its offset with
/// whoever else holds it, and a FIFO its readers. So is a terminal that
/// can't be opened again as the same one on a read-only mount, with nothing
/// reported, like another user's, one of another `devpts`, a
/// pseudo-terminal's master, or one opened as `/dev/tty`. Its mode and times
/// are then as changeable as they were.
pub fn reopen_stdio_terminals() {
    for fd in [
        io::stdin().as_fd(),
        io::stdout().as_fd(),
        io::stderr().as_fd(),
    ] {
        // one that can't be opened again is kept, as the doc says
        let _ = reopen(fd);
    }
}

/// Puts the terminal `old` names, opened again, in its place.
///
/// # Errors
///
/// Returns why it's kept, its descriptor unchanged: `ENOTTY` for one that isn't
/// a terminal, the error of the call that failed, or what the new one isn't.
fn reopen(old: BorrowedFd<'_>) -> io::Result<()> {
    let number = terminal_number(old)?;
    let was = stat(old.as_raw_fd())?;
    if u64::from(number) != was.st_rdev {
        return Err(io::Error::other("its name stands for another terminal"));
    }
    let flags = status_flags(old.as_raw_fd())?;
    let handle = File::options()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(std::fs::read_link(link(old))?)?;
    let found = handle.metadata()?;
    if (found.dev(), found.ino()) != (was.st_dev, was.st_ino) {
        return Err(io::Error::other("its path names another file now"));
    }
    if !on_read_only_mount(handle.as_fd())? {
        return Err(io::Error::other("its mount isn't read-only"));
    }
    // non-blocking, so a line with no carrier isn't waited for
    let mut options = access(flags)?;
    options.custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK);
    let path = link(handle.as_fd());
    let new = open_past_exclusive(old, || options.open(&path))?;
    set_status_flags(new.as_fd(), flags & !libc::O_ASYNC)?;
    // still that terminal, and one that answers
    if terminal_number(new.as_fd())? != number {
        return Err(io::Error::other("it opened as another terminal"));
    }
    replace(old, new.as_fd())
}

/// What `open`, an open of the terminal `old` names, returns, run again with
/// the terminal's exclusive flag cleared when that flag is what refused it
/// (`EBUSY`), and the flag set back whatever the second open returned.
///
/// # Errors
///
/// Returns `open`'s error, `EBUSY` with the flag not set among them, or
/// that of a call that reads or sets the flag.
fn open_past_exclusive<T>(old: BorrowedFd<'_>, open: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let first = open();
    let busy = matches!(&first, Err(error) if error.raw_os_error() == Some(libc::EBUSY));
    if !busy || !is_exclusive(old)? {
        return first;
    }
    set_exclusive(old, false)?;
    let again = open();
    // before either error returns, so a failed open leaves the flag set
    let set_back = set_exclusive(old, true);
    let new = again?;
    set_back?;
    Ok(new)
}

/// Which of stderr, stdout, and stdin is on the terminal this process's session
/// is attached to, the first that is.
#[cfg(feature = "child")]
#[expect(
    unsafe_code,
    reason = "std lends the three only from a handle of its own"
)]
pub fn controlling_stdio() -> Option<BorrowedFd<'static>> {
    [libc::STDERR_FILENO, libc::STDOUT_FILENO, libc::STDIN_FILENO]
        .into_iter()
        // SAFETY: std has each of the three open from before `main`, and nothing
        // closes one but a process that then uses none (`process_list`)
        .map(|fd| unsafe { BorrowedFd::borrow_raw(fd) })
        .find(|fd| foreground(*fd).is_ok())
}

/// The process group in the foreground of the terminal `fd` is on, `None` for one
/// this process's pid namespace has no id for.
///
/// # Errors
///
/// Returns the call's error: `ENOTTY` for what isn't the terminal this process's
/// session is attached to.
#[cfg(feature = "child")]
#[expect(
    unsafe_code,
    reason = "std has no terminal calls, and a libc call is `unsafe`"
)]
pub fn foreground(fd: BorrowedFd<'_>) -> io::Result<Option<u32>> {
    // SAFETY: `tcgetpgrp` takes an integer and touches no memory of the process's,
    // and `fd` is open while it's borrowed
    let group = unsafe { libc::tcgetpgrp(fd.as_raw_fd()) };
    if group < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(u32::try_from(group).ok().filter(|group| *group > 0))
}

/// Puts `group`, one of this process's session's, in the foreground of the terminal
/// `fd` is on, or where it's `None`, this process's own.
///
/// From a group in the background the kernel answers that by stopping the group
/// (`SIGTTOU`), so the signal is held back around the call, which then goes through,
/// and no longer: the process stops by one at any other time as before.
///
/// # Errors
///
/// Returns the call's error.
#[cfg(feature = "child")]
#[expect(
    unsafe_code,
    reason = "std has no terminal calls, and a libc call is `unsafe`"
)]
pub fn give_foreground(fd: BorrowedFd<'_>, group: Option<u32>) -> io::Result<()> {
    let group = group.map(crate::positive_pid).transpose()?;
    let mask = crate::signal::hold_signals(&[libc::SIGTTOU])?;
    // SAFETY: both take integers and touch no memory of the process's, and `fd` is
    // open while it's borrowed
    let set = unsafe { libc::tcsetpgrp(fd.as_raw_fd(), group.unwrap_or_else(|| libc::getpgrp())) };
    let error = io::Error::last_os_error();
    crate::signal::restore_signals(&mask);
    if set == 0 { Ok(()) } else { Err(error) }
}

/// The link of `fd` in `/proc`, which opens what it names on its own mount.
fn link(fd: BorrowedFd<'_>) -> String {
    format!("/proc/self/fd/{}", fd.as_raw_fd())
}

/// The options that open a file with the access mode of `flags`.
///
/// # Errors
///
/// Returns an error for one that is none of reading, writing, and both.
fn access(flags: libc::c_int) -> io::Result<OpenOptions> {
    let (read, write) = match flags & libc::O_ACCMODE {
        libc::O_RDONLY => (true, false),
        libc::O_WRONLY => (false, true),
        libc::O_RDWR => (true, true),
        _ => return Err(io::Error::other("its access mode can't be asked for")),
    };
    let mut options = File::options();
    options.read(read).write(write);
    Ok(options)
}

/// The device number of the terminal `fd` leads to (`TIOCGDEV`), whatever
/// name it was opened by; for a pseudo-terminal's master, the other end's.
///
/// # Errors
///
/// Returns the call's error: `ENOTTY` for what isn't a terminal, and `EIO`
/// for one hung up.
#[expect(
    unsafe_code,
    reason = "std has no terminal calls, and a libc call is `unsafe`"
)]
fn terminal_number(fd: BorrowedFd<'_>) -> io::Result<libc::c_uint> {
    let mut number: libc::c_uint = 0;
    // SAFETY: `TIOCGDEV` writes one unsigned int to the pointer, a live,
    // writable local of that type, and `fd` is open while it's borrowed
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGDEV, &raw mut number) } == 0 {
        Ok(number)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the terminal `fd` names refuses every later open (`TIOCGEXCL`).
#[expect(
    unsafe_code,
    reason = "std has no terminal calls, and a libc call is `unsafe`"
)]
fn is_exclusive(fd: BorrowedFd<'_>) -> io::Result<bool> {
    let mut exclusive: libc::c_int = 0;
    // SAFETY: `TIOCGEXCL` writes one int to the pointer, a live, writable
    // local of that type, and `fd` is open while it's borrowed
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGEXCL, &raw mut exclusive) } == 0 {
        Ok(exclusive != 0)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sets whether the terminal `fd` names refuses every later open
/// (`TIOCEXCL`, `TIOCNXCL`).
#[expect(
    unsafe_code,
    reason = "std has no terminal calls, and a libc call is `unsafe`"
)]
fn set_exclusive(fd: BorrowedFd<'_>, exclusive: bool) -> io::Result<()> {
    let request = if exclusive {
        libc::TIOCEXCL
    } else {
        libc::TIOCNXCL
    };
    // SAFETY: both requests take no argument and read or write none of this
    // process's memory, and `fd` is open while it's borrowed
    if unsafe { libc::ioctl(fd.as_raw_fd(), request) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the mount `fd` was opened on is read-only, or its filesystem is.
#[expect(
    unsafe_code,
    reason = "std has no `fstatvfs`, and a libc call is `unsafe`"
)]
fn on_read_only_mount(fd: BorrowedFd<'_>) -> io::Result<bool> {
    // SAFETY: an all-zero `statvfs` is a valid value, a struct of integers
    let mut mount: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `fstatvfs` writes only the `statvfs` the pointer names, a
    // live, writable local of the type it expects, and `fd` is open while
    // it's borrowed
    if unsafe { libc::fstatvfs(fd.as_raw_fd(), &raw mut mount) } == 0 {
        Ok(mount.f_flag & libc::ST_RDONLY != 0)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sets the status flags of `fd` to those among `flags` that can be set
/// after an open.
#[expect(
    unsafe_code,
    reason = "std sets no status flags, and a libc call is `unsafe`"
)]
fn set_status_flags(fd: BorrowedFd<'_>, flags: libc::c_int) -> io::Result<()> {
    // SAFETY: `F_SETFL` takes an integer and reads or writes none of this
    // process's memory, and `fd` is open while it's borrowed
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Makes the number `old` name what `new` does, passed on to the programs
/// the process starts.
#[expect(
    unsafe_code,
    reason = "std puts no descriptor in another's place, and a libc call is `unsafe`"
)]
fn replace(old: BorrowedFd<'_>, new: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: `dup3` reads or writes none of this process's memory. Both
    // numbers are open while they're borrowed, and the call swaps what `old`
    // names in one step, so its number is never closed or free for another
    // open to take: whoever borrows it still holds an open descriptor, on
    // the same terminal
    if unsafe { libc::dup3(new.as_raw_fd(), old.as_raw_fd(), 0) } >= 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs::File;
    use std::io;
    use std::os::fd::AsFd as _;

    use super::{is_exclusive, open_past_exclusive, set_exclusive};

    /// A terminal set exclusive or not, opened by an open that answers each
    /// of `answers` in turn, none an error: what it returned, whether the
    /// flag was set at each open, and whether it is after.
    fn opened(exclusive: bool, answers: &[Option<i32>]) -> (Option<i32>, Vec<bool>, bool) {
        // a new pseudo-terminal's master, which holds a flag of its own
        let terminal = File::options()
            .read(true)
            .write(true)
            .open("/dev/ptmx")
            .unwrap();
        set_exclusive(terminal.as_fd(), exclusive).unwrap();
        let seen = RefCell::new(Vec::new());
        let result = open_past_exclusive(terminal.as_fd(), || {
            let mut seen = seen.borrow_mut();
            let answer = answers[seen.len()];
            seen.push(is_exclusive(terminal.as_fd()).unwrap());
            answer.map_or(Ok(()), |code| Err(io::Error::from_raw_os_error(code)))
        });
        (
            result.err().and_then(|error| error.raw_os_error()),
            seen.into_inner(),
            is_exclusive(terminal.as_fd()).unwrap(),
        )
    }

    /// The flag is off for the second open alone, and set back whether that
    /// open succeeds or fails; an open refused for another reason, or `EBUSY`
    /// with the flag not set, is run once and leaves the flag as it was.
    #[test]
    fn the_exclusive_flag_is_off_for_one_open_alone() {
        let (busy, denied) = (Some(libc::EBUSY), Some(libc::EACCES));
        for (exclusive, answers, expected) in [
            (true, vec![busy, None], (None, vec![true, false], true)),
            (true, vec![busy, denied], (denied, vec![true, false], true)),
            (true, vec![busy, busy], (busy, vec![true, false], true)),
            (true, vec![denied], (denied, vec![true], true)),
            (true, vec![None], (None, vec![true], true)),
            (false, vec![busy], (busy, vec![false], false)),
        ] {
            assert_eq!(
                opened(exclusive, &answers),
                expected,
                "{exclusive} {answers:?}"
            );
        }
    }
}
