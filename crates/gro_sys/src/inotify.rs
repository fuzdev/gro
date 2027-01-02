//! An inotify queue: watches on directories, each added through a descriptor
//! the caller opened, and the changes the kernel reports in them, waited for on
//! a tokio runtime's reactor.
//!
//! A watch is added through the descriptor's `/proc/self/fd` link, since the
//! kernel has no call that takes one, so nothing is resolved again between the
//! open and the watch. The link is magic and has to be followed: with
//! `IN_DONT_FOLLOW` the kernel finds the link and no directory (`ENOTDIR`).
//!
//! The kernel reports a directory's own removal ([`Event::SelfGone`]) only once
//! nothing holds it, so a caller that keeps its descriptor, or any process
//! working in it, holds that back. Its parent's watch ([`Inotify::add_parent`])
//! tells at once.

use std::ffi::{CString, OsString};
use std::io;
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStringExt as _;

use tokio::io::Interest;

use crate::helper::WatchedFd;

/// What a directory's watch reports.
const ENTRIES: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_MODIFY
    | libc::IN_ATTRIB
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

/// What a parent's watch reports: an entry removed, moved out, or moved in, over
/// an empty directory among them.
const HELD: u32 = libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO;

/// The bytes of an event before its name: `struct inotify_event`'s four 32-bit
/// fields, the watch, the mask, the cookie, and the name's length.
const HEAD: usize = 16;

/// A watch's number, which its queue gives no other for as long as it lives.
pub type WatchId = i32;

/// What happened to an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// It was made or moved in.
    Added,
    /// Its contents or metadata changed.
    Updated,
    /// It was removed or moved out.
    Removed,
}

/// An event the kernel reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The queue was full, so events were lost.
    Overflow,
    /// The watch is gone: with its directory, told before the directory holding it
    /// tells of the removal; with its filesystem, after [`Event::Unmounted`]; or
    /// removed.
    Ended(WatchId),
    /// The filesystem of the watch's directory was unmounted.
    Unmounted(WatchId),
    /// The watch's own directory was removed or moved.
    SelfGone(WatchId),
    /// An entry of the watch's directory changed.
    Entry {
        /// The watch.
        watch: WatchId,
        /// What happened.
        change: Change,
        /// Whether it was moved: in, and so over one of its name if there was one, or
        /// out, where an exchange's other entry has its name by now.
        moved: bool,
        /// The entry's name, the kernel's bytes.
        name: OsString,
        /// Whether it's a directory; a symlink isn't.
        is_directory: bool,
    },
}

/// A queue of the kernel's, registered with a tokio runtime's reactor.
#[derive(Debug)]
pub struct Inotify(WatchedFd);

impl Inotify {
    /// An empty queue, on the current tokio runtime, closed on exec.
    ///
    /// # Errors
    ///
    /// Returns the call's error, `EMFILE` past the user's limit of queues
    /// (`fs.inotify.max_user_instances`) or the process's of descriptors, or the
    /// reactor's, or one outside a runtime.
    ///
    /// # Panics
    ///
    /// As [`WatchedFd::new`] does.
    #[expect(
        unsafe_code,
        reason = "std has no inotify, and a libc call is `unsafe`"
    )]
    pub fn new() -> io::Result<Self> {
        // SAFETY: the call takes flags and touches no memory of the process's
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call just returned `fd`, which nothing else owns
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        WatchedFd::new(fd, Interest::READABLE).map(Self)
    }

    /// Watches the directory `dir` is open on. One watched already gives the
    /// number it has.
    ///
    /// # Errors
    ///
    /// Returns the call's error: `EACCES` for a directory the user can't read,
    /// `ENOSPC` past the user's limit of watches (`fs.inotify.max_user_watches`).
    pub fn add(&self, dir: BorrowedFd<'_>) -> io::Result<WatchId> {
        self.add_at(dir, "", ENTRIES | libc::IN_EXCL_UNLINK)
    }

    /// Watches the directory holding the one `dir` is open on for its entries
    /// being removed, moved out, or moved in, and nothing else of them.
    ///
    /// # Errors
    ///
    /// As [`Inotify::add`]'s.
    pub fn add_parent(&self, dir: BorrowedFd<'_>) -> io::Result<WatchId> {
        self.add_at(dir, "/..", HELD)
    }

    #[expect(
        unsafe_code,
        reason = "std has no inotify, and a libc call is `unsafe`"
    )]
    fn add_at(&self, dir: BorrowedFd<'_>, beneath: &str, mask: u32) -> io::Result<WatchId> {
        let link = CString::new(format!("/proc/self/fd/{}{beneath}", dir.as_raw_fd()))?;
        // SAFETY: `link` is a NUL-terminated string that outlives the call, which
        // only reads it
        let watch = unsafe {
            libc::inotify_add_watch(
                self.0.as_fd().as_raw_fd(),
                link.as_ptr(),
                mask | libc::IN_ONLYDIR,
            )
        };
        if watch < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(watch)
    }

    /// Ends `watch`. One already gone is left so.
    #[expect(
        unsafe_code,
        reason = "std has no inotify, and a libc call is `unsafe`"
    )]
    pub fn remove(&self, watch: WatchId) {
        // SAFETY: the call takes two numbers and touches no memory of the
        // process's
        unsafe { libc::inotify_rm_watch(self.0.as_fd().as_raw_fd(), watch) };
    }

    /// The next events, as many as one read into `buffer` gives, waited for.
    /// Dropped before it's done, it has taken none.
    ///
    /// # Errors
    ///
    /// Returns the read's error, `EINVAL` when `buffer` can't hold the next event,
    /// or the reactor's.
    pub async fn read(&self, buffer: &mut [u8]) -> io::Result<Vec<Event>> {
        let length = self
            .0
            .async_io(Interest::READABLE, |fd| {
                loop {
                    match crate::read_unbuffered(fd, buffer) {
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        read => return read,
                    }
                }
            })
            .await?;
        Ok(parse(buffer.get(..length).unwrap_or_default()))
    }

    /// The events told by now and not read, none of them waited for.
    ///
    /// # Errors
    ///
    /// Returns the read's error.
    #[expect(
        unsafe_code,
        reason = "std can't ask how much there is to read, and a libc call is `unsafe`"
    )]
    pub fn waiting(&self) -> io::Result<Vec<Event>> {
        let fd = self.0.as_fd();
        let mut length: libc::c_int = 0;
        // SAFETY: `FIONREAD` writes one `c_int`, and `length` is one
        if unsafe { libc::ioctl(fd.as_raw_fd(), libc::FIONREAD, &raw mut length) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // whole events, which is what a read gives
        let mut buffer = vec![0; usize::try_from(length).unwrap_or(0)];
        if buffer.is_empty() {
            return Ok(Vec::new());
        }
        loop {
            match crate::read_unbuffered(fd, &mut buffer) {
                Ok(length) => return Ok(parse(buffer.get(..length).unwrap_or_default())),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// The events in `bytes`, whole ones, as the kernel writes them.
fn parse(mut bytes: &[u8]) -> Vec<Event> {
    let mut events = Vec::new();
    while let Some((head, rest)) = bytes.split_first_chunk::<HEAD>() {
        let field = |at: usize| {
            let mut field = [0; 4];
            field.copy_from_slice(&head[at..at + 4]);
            u32::from_ne_bytes(field)
        };
        let (watch, mask, length) = (field(0).cast_signed(), field(4), field(12));
        let Some((name, next)) = usize::try_from(length)
            .ok()
            .and_then(|length| rest.split_at_checked(length))
        else {
            break;
        };
        bytes = next;
        // padded with NULs, which no name holds
        let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
        events.extend(event(watch, mask, name));
    }
    events
}

/// The event of `mask` at `watch`, or none for one that tells nothing.
fn event(watch: WatchId, mask: u32, name: &[u8]) -> Option<Event> {
    let has = |bits: u32| mask & bits != 0;
    if has(libc::IN_Q_OVERFLOW) {
        return Some(Event::Overflow);
    }
    if has(libc::IN_UNMOUNT) {
        return Some(Event::Unmounted(watch));
    }
    if has(libc::IN_IGNORED) {
        return Some(Event::Ended(watch));
    }
    if has(libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) {
        return Some(Event::SelfGone(watch));
    }
    let change = if has(libc::IN_CREATE | libc::IN_MOVED_TO) {
        Change::Added
    } else if has(libc::IN_DELETE | libc::IN_MOVED_FROM) {
        Change::Removed
    } else {
        Change::Updated
    };
    // a change of the directory itself names no entry
    (!name.is_empty()).then(|| Event::Entry {
        watch,
        change,
        moved: has(libc::IN_MOVED_TO | libc::IN_MOVED_FROM),
        name: OsString::from_vec(name.to_vec()),
        is_directory: has(libc::IN_ISDIR),
    })
}

#[cfg(test)]
mod tests;
