//! Closing, marking close-on-exec, and listing the descriptors above stderr,
//! finding the sockets and the files open for writing among them, and
//! finding what on stdin, stdout, and stderr a box wouldn't hold.

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use crate::context;
use crate::thread::thread_count;

/// The lowest descriptor [`close_inherited_fds`] closes, the one above
/// stderr.
const FIRST_INHERITED: libc::c_uint = 3;

/// Closes every file descriptor above stderr (2) the process holds.
///
/// At the start of `main` those are the ones it inherited: a file, a socket,
/// or a device its parent left open without close-on-exec, which a Landlock
/// or seccomp box, gating only new opens, would let it keep using.
///
/// They close with one `close_range` call; on a kernel without it (before
/// 5.9, `ENOSYS`), or under a seccomp filter the parent installed that
/// refuses it (`EPERM`, what some container runtimes' seccomp profiles
/// return for a call they don't list), with `/proc/self/fd` listed and each
/// listed descriptor closed in turn.
///
/// # Precondition
///
/// No value in the process owns a descriptor above 2. The call closes
/// descriptors by number, so one a `File` or an `OwnedFd` held would close
/// under it, and the next open could reuse its number, which that value
/// would then read, write, or close: a break of std's I/O safety. That holds
/// on the main thread at the start of `main`, before the process opens
/// anything: std's start-up holds no descriptor above 2 (it reopens a closed
/// 0, 1, or 2 onto `/dev/null`, which fills only those numbers), and the one
/// handle std caches, `/dev/urandom`, opens only when the `getrandom` call is
/// refused and something has asked for randomness (a `HashMap`'s keys).
///
/// The function is safe, not `unsafe`, with the precondition documented
/// rather than typed: its callers, the first step of `gro eval` and the
/// first step of the run's box (`gro_runtime::confine::run`'s
/// `RunClosed::close_inherited`), are in crates that forbid `unsafe`. Before closing anything it reads the
/// process's thread count from `/proc/self/status` and refuses unless it's
/// 1, which turns the misuse most likely to matter, a call from a process
/// that has started threads holding handles of their own (a test harness
/// among them), into an error. The check can't see an owner on the calling
/// thread itself: a change that opens a descriptor and keeps it before the
/// call, in `main` or in what runs before it, breaks the precondition
/// silently.
///
/// # Errors
///
/// Returns an error, with nothing closed, when the thread count can't be
/// read or isn't 1, or when `close_range` fails other than by `ENOSYS` or
/// `EPERM`; on the fallback, when `/proc/self/fd` can't be listed or names
/// something other than a descriptor, or when a close fails, other than the
/// listing's own handle, closed already, failing with `EBADF`, and an
/// interrupted close, which Linux has released anyway. Some descriptors may
/// then be closed.
pub fn close_inherited_fds() -> io::Result<()> {
    let threads = thread_count()?;
    if threads != 1 {
        return Err(io::Error::other(format!(
            "the process has {threads} threads, not 1, so a descriptor may belong to another"
        )));
    }
    match close_range_above_stderr() {
        // a kernel before 5.9, or a parent's seccomp filter refusing the call
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) => {
            close_listed()
        }
        result => result.map_err(|error| context("close_range failed", &error)),
    }
}

/// Marks every file descriptor above stderr (2) the process holds
/// close-on-exec, so a program it starts is handed only stdin, stdout, and
/// stderr.
///
/// At the start of `main`, those are the ones it inherited from its
/// parent without close-on-exec, which would pass on to every child; what
/// the process opens itself is close-on-exec already, as std opens
/// everything. Unlike [`close_inherited_fds`], it closes nothing, so it
/// has no precondition: a descriptor a value owns stays open under it, and
/// only an exec drops it.
///
/// It marks them with one `close_range` call (`CLOSE_RANGE_CLOEXEC`); on a
/// kernel without it (before 5.9, `ENOSYS`), without the flag (before 5.11,
/// `EINVAL`), or under a seccomp filter that refuses it (`EPERM`), with
/// `/proc/self/fd` listed and each listed descriptor marked in turn.
///
/// # Errors
///
/// Returns an error when `close_range` fails otherwise; on the fallback,
/// when `/proc/self/fd` can't be listed or names something other than a
/// descriptor, or when marking one fails other than for the listing's own
/// handle, closed by then (`EBADF`), or one another thread closed between.
pub fn cloexec_inherited_fds() -> io::Result<()> {
    match cloexec_range_above_stderr() {
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(libc::ENOSYS | libc::EINVAL | libc::EPERM)
            ) =>
        {
            cloexec_listed()
        }
        result => result.map_err(|error| context("close_range failed", &error)),
    }
}

/// Marks the descriptors from [`FIRST_INHERITED`] up close-on-exec with one
/// `close_range` call.
#[expect(
    unsafe_code,
    reason = "std has no `close_range`, and a raw system call is `unsafe`"
)]
fn cloexec_range_above_stderr() -> io::Result<()> {
    // SAFETY: `close_range` takes three integers and reads or writes none of
    // this process's memory, and with `CLOSE_RANGE_CLOEXEC` it closes
    // nothing, so no value's descriptor changes under it
    let result = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            FIRST_INHERITED,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Lists `/proc/self/fd`, then marks each descriptor listed above stderr
/// close-on-exec: the fallback where the kernel's `close_range` can't. A
/// descriptor closed since the listing (its own handle among them) is
/// passed over.
fn cloexec_listed() -> io::Result<()> {
    for fd in above_stderr(own_fd_names()?)? {
        match set_cloexec(fd) {
            Err(error) if error.raw_os_error() != Some(libc::EBADF) => {
                return Err(context(
                    &format!("failed to mark descriptor {fd} close-on-exec"),
                    &error,
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Sets `FD_CLOEXEC` on the descriptor `fd`, keeping its other flags.
#[expect(
    unsafe_code,
    reason = "`fcntl` on a descriptor by its number is a libc call, which is `unsafe`"
)]
fn set_cloexec(fd: libc::c_int) -> io::Result<()> {
    // SAFETY: `fcntl` with `F_GETFD` takes integers and reads or writes none
    // of this process's memory
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above, `F_SETFD` changes only the descriptor's
    // close-on-exec flag, never what it refers to
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Closes the descriptors from [`FIRST_INHERITED`] up with one `close_range`
/// call.
#[expect(
    unsafe_code,
    reason = "std has no `close_range`, and a raw system call is `unsafe`"
)]
fn close_range_above_stderr() -> io::Result<()> {
    let flags: libc::c_uint = 0;
    // SAFETY: `close_range` takes three integers and reads or writes none of
    // this process's memory, so the call itself can't break memory safety;
    // that nothing owns the descriptors it closes is `close_inherited_fds`'s
    // precondition
    let result = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            FIRST_INHERITED,
            libc::c_uint::MAX,
            flags,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Lists `/proc/self/fd`, then closes each descriptor listed above stderr:
/// the fallback where the kernel has no `close_range` or a filter refuses
/// it. The listing's own handle is among them, closed when the listing ends,
/// so its close fails with `EBADF`; the process has one thread, so nothing
/// else opens or closes a descriptor between the listing and the closes, and
/// one `EBADF` is expected and a second is an error.
fn close_listed() -> io::Result<()> {
    let mut listing_closed = false;
    for fd in above_stderr(own_fd_names()?)? {
        match close(fd) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(libc::EINTR) => {}
            Err(error) if error.raw_os_error() == Some(libc::EBADF) && !listing_closed => {
                listing_closed = true;
            }
            Err(error) => {
                return Err(context(&format!("failed to close descriptor {fd}"), &error));
            }
        }
    }
    Ok(())
}

/// The descriptors a process holds that a box going up would leave past its
/// walls, found by [`unboxed_descriptors`], each list in ascending order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnboxedDescriptors {
    /// Sockets above stderr, which keep the network they were made in.
    pub sockets: Vec<libc::c_int>,
    /// What's on stdin, stdout, or stderr that reaches past the walls.
    pub stdio: UnboxedStdio,
    /// Descriptors that hold other files out of a scan's sight, and act on
    /// them with the credentials they were made with: an `io_uring`
    /// instance, whose registered files need no descriptor of their own.
    pub hiding: Vec<libc::c_int>,
    /// Files above stderr open for writing, which stay writable past a box's
    /// walls: Landlock checks only an open.
    pub writable: Vec<WritableFile>,
}

impl UnboxedDescriptors {
    /// Whether the process holds none.
    pub const fn is_empty(&self) -> bool {
        self.sockets.is_empty()
            && self.stdio.is_empty()
            && self.hiding.is_empty()
            && self.writable.is_empty()
    }
}

/// The descriptors on stdin, stdout, and stderr a box going up would leave
/// past its walls, found by [`unboxed_stdio`] and [`unboxed_descriptors`],
/// each list in ascending order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnboxedStdio {
    /// Sockets that aren't a connected unix stream
    /// ([`socket_is_connected_unix_stream`]): an internet socket, which code
    /// holding it can disconnect and reconnect or listen on, past a box's
    /// network walls; an unconnected or listening unix socket; or a unix
    /// datagram one, which reaches any socket file by its path.
    pub sockets: Vec<libc::c_int>,
    /// Directories, one opened as a path alone (`O_PATH`) among them. Every
    /// path beneath one resolves on the mount it was opened on, which a
    /// mount the process makes after, in a namespace of its own, never
    /// covers.
    pub directories: Vec<libc::c_int>,
}

impl UnboxedStdio {
    /// Whether none of the three reaches past the walls.
    pub const fn is_empty(&self) -> bool {
        self.sockets.is_empty() && self.directories.is_empty()
    }

    /// Adds `fd`, one of the three, when it's one a box's walls would miss.
    ///
    /// # Errors
    ///
    /// Returns `fstat`'s error as it is, `EBADF` for a closed one, or that a
    /// socket couldn't be read.
    fn add(&mut self, fd: libc::c_int) -> io::Result<()> {
        match file_type(fd)? {
            libc::S_IFSOCK if stdio_socket_unboxed(fd)? => self.sockets.push(fd),
            libc::S_IFDIR => self.directories.push(fd),
            _ => {}
        }
        Ok(())
    }
}

/// A descriptor naming a file, open for writing: its link in
/// `/proc/self/fd` a path, its access mode `O_WRONLY` or `O_RDWR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritableFile {
    /// The descriptor.
    pub fd: libc::c_int,
    /// The file's path, as `/proc/self/fd` links it: ` (deleted)` ends the
    /// path of one removed since it was opened.
    pub path: PathBuf,
}

/// The descriptors the process holds that a box going up would leave past
/// its walls ([`UnboxedDescriptors`]).
///
/// It lists `/proc/self/fd` and reads each descriptor named there: its
/// link, for an `io_uring` and for a file; above stderr, for a file, its
/// access mode (`F_GETFL`); its `fstat`, for a socket, and on stdin, stdout,
/// or stderr for a directory; and for a socket on one of those three, its
/// domain, its type, its peer, and whether it listens.
///
/// For a box that must go up holding none: its walls gate only what's made
/// after them. A file on stdio is allowed, as the launcher chose it, and so
/// is a pipe's end and an anonymous inode's (an `eventfd`, an `epoll`, a
/// `pidfd`) above stderr open for writing, since a write to one reaches no
/// file. A connected unix stream on stdio is allowed, since it
/// reaches only its peer, which the launcher chose, as a pipe does, and
/// can't be disconnected. It lists,
/// rather than trying every number up to the open-files limit, which a
/// process raises as far as its hard limit (often half a million or more):
/// a few calls per descriptor held. Read before the box goes up, `/proc` is
/// open to it, and a process marked not dumpable still lists and reads its
/// own descriptors. A descriptor closed between the listing and its reads
/// (the listing's own, by then) is skipped; one opened between is missed,
/// so it's sound only while the caller is the process's one thread.
///
/// # Errors
///
/// Returns an error when `/proc/self/fd` can't be listed or names something
/// other than a descriptor, or a read of a descriptor fails other than for
/// one closed by then.
pub fn unboxed_descriptors() -> io::Result<UnboxedDescriptors> {
    let mut fds = listed(own_fd_names()?)?;
    fds.sort_unstable();
    let mut unboxed = UnboxedDescriptors::default();
    let gone = |error: &io::Error| matches!(error.raw_os_error(), Some(libc::EBADF | libc::ENOENT));
    for fd in fds {
        let link = match std::fs::read_link(format!("/proc/self/fd/{fd}")) {
            Ok(link) if link.as_os_str() == "anon_inode:[io_uring]" => {
                unboxed.hiding.push(fd);
                continue;
            }
            Ok(link) => link,
            Err(error) if gone(&error) => continue,
            Err(error) => {
                return Err(context(
                    &format!("failed to read descriptor {fd}'s link"),
                    &error,
                ));
            }
        };
        if fd > libc::STDERR_FILENO && names_a_file(&link) {
            match status_flags(fd) {
                Ok(flags) if is_writable_file(&link, flags) => {
                    unboxed.writable.push(WritableFile { fd, path: link });
                    continue;
                }
                Ok(_) => {}
                Err(error) if gone(&error) => continue,
                Err(error) => {
                    return Err(context(
                        &format!("failed to read descriptor {fd}'s flags"),
                        &error,
                    ));
                }
            }
        }
        let read = if fd > libc::STDERR_FILENO {
            file_type(fd).map(|kind| {
                if kind == libc::S_IFSOCK {
                    unboxed.sockets.push(fd);
                }
            })
        } else {
            unboxed.stdio.add(fd)
        };
        match read {
            Err(error) if !gone(&error) => {
                return Err(context(&format!("failed to read descriptor {fd}"), &error));
            }
            _ => {}
        }
    }
    Ok(unboxed)
}

/// Whether a descriptor linked as `link` in `/proc/self/fd` and opened
/// with the status flags `flags` (`F_GETFL`) is a file open for writing.
///
/// It names a file when its link is a path: a regular file, a device, a
/// named FIFO, or a memfd (a directory opens for reading only). A pipe, a
/// socket, and an anonymous inode link as a name like `pipe:[7]`, never a
/// path. The link decides, not `fstat`'s file type, which can't tell a pipe
/// from a named FIFO. An `O_PATH` handle reads as `O_RDONLY`.
fn is_writable_file(link: &Path, flags: libc::c_int) -> bool {
    names_a_file(link) && matches!(flags & libc::O_ACCMODE, libc::O_WRONLY | libc::O_RDWR)
}

/// Whether `/proc/self/fd` links a descriptor as `link`, a path.
fn names_a_file(link: &Path) -> bool {
    link.as_os_str().as_bytes().first() == Some(&b'/')
}

/// The status flags of the descriptor `fd`, by `fcntl(F_GETFL)`.
#[expect(
    unsafe_code,
    reason = "std reads no descriptor's status flags by its number, and a libc call is `unsafe`"
)]
pub fn status_flags(fd: libc::c_int) -> io::Result<libc::c_int> {
    // SAFETY: `F_GETFL` takes no argument and reads or writes none of this
    // process's memory; the number needn't be open (it fails with `EBADF`)
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(flags)
    }
}

/// Sets the status flags of the descriptor `fd` to those among `flags` that
/// can be set after an open, by `fcntl(F_SETFL)`.
#[expect(
    unsafe_code,
    reason = "std sets no status flags, and a libc call is `unsafe`"
)]
pub fn set_status_flags(fd: libc::c_int, flags: libc::c_int) -> io::Result<()> {
    // SAFETY: `F_SETFL` takes an integer and reads or writes none of this
    // process's memory; the number needn't be open (it fails with `EBADF`)
    if unsafe { libc::fcntl(fd, libc::F_SETFL, flags) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The descriptors of stdin, stdout, and stderr a box would leave past its
/// walls, as [`UnboxedDescriptors::stdio`] lists them. One that is closed
/// isn't listed.
///
/// For a check made before anything changes, where the descriptors above
/// stderr are still the inherited ones, which the first step closes.
///
/// # Errors
///
/// Returns an error when a descriptor can't be read other than for being
/// closed.
pub fn unboxed_stdio() -> io::Result<UnboxedStdio> {
    let mut unboxed = UnboxedStdio::default();
    for fd in [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        match unboxed.add(fd) {
            Err(error) if error.raw_os_error() != Some(libc::EBADF) => {
                return Err(context(&format!("failed to read descriptor {fd}"), &error));
            }
            _ => {}
        }
    }
    Ok(unboxed)
}

/// Whether the socket `fd`, on stdin, stdout, or stderr, reaches past a
/// box's walls: one [`unboxed_descriptors`] and [`unboxed_stdio`] list.
fn stdio_socket_unboxed(fd: libc::c_int) -> io::Result<bool> {
    socket_is_connected_unix_stream(fd)
        .map(|connected| !connected)
        .map_err(|error| context(&format!("failed to read socket {fd}"), &error))
}

/// Whether the socket `fd` reaches only its peer, whatever code holding it
/// does.
///
/// That's a unix (`SO_DOMAIN` is `AF_UNIX`) stream or sequenced-packet
/// socket, connected (`getpeername` succeeds), and not listening
/// (`SO_ACCEPTCONN` is 0).
///
/// A connected internet stream doesn't, since `connect` with `AF_UNSPEC`
/// disconnects it, and it can then connect elsewhere or `listen`, binding
/// itself to every interface; a connected unix stream can't be
/// disconnected.
///
/// # Errors
///
/// Returns an error when `fd` isn't a socket, or a read of it fails other
/// than with `ENOTCONN`, which answers `false`.
pub fn socket_is_connected_unix_stream(fd: libc::c_int) -> io::Result<bool> {
    is_connected_unix(fd, &[libc::SOCK_STREAM, libc::SOCK_SEQPACKET])
}

/// As [`socket_is_connected_unix_stream`], for a socket of one of the types
/// `kinds`.
#[expect(
    unsafe_code,
    reason = "std reads no socket's type or peer by a descriptor's number, and a libc call is \
              `unsafe`"
)]
pub fn is_connected_unix(fd: libc::c_int, kinds: &[libc::c_int]) -> io::Result<bool> {
    if socket_option(fd, libc::SO_DOMAIN)? != libc::AF_UNIX {
        return Ok(false);
    }
    if !kinds.contains(&socket_option(fd, libc::SO_TYPE)?) {
        return Ok(false);
    }
    if socket_option(fd, libc::SO_ACCEPTCONN)? != 0 {
        return Ok(false);
    }
    // SAFETY: an all-zero `sockaddr_storage` is a valid value, a struct of
    // integers and bytes
    let mut peer: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a `sockaddr_storage` is 128 bytes"
    )]
    let mut len = size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    // SAFETY: `getpeername` writes at most `len` bytes to the address the
    // pointer names, a live, writable `sockaddr_storage` of that size, and
    // the length to `len`, a live local
    let result =
        unsafe { libc::getpeername(fd, (&raw mut peer).cast::<libc::sockaddr>(), &raw mut len) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ENOTCONN) {
        Ok(false)
    } else {
        Err(error)
    }
}

/// The `SOL_SOCKET` option `name` of the socket `fd`, an integer.
#[expect(
    unsafe_code,
    reason = "std reads no socket option by a descriptor's number, and a libc call is `unsafe`"
)]
pub fn socket_option(fd: libc::c_int, name: libc::c_int) -> io::Result<libc::c_int> {
    let mut value: libc::c_int = 0;
    #[expect(clippy::cast_possible_truncation, reason = "an int is 4 bytes")]
    let mut len = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `getsockopt` writes at most `len` bytes to the pointer, a
    // live, writable int of that size, and the length to `len`, a live
    // local
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            name,
            (&raw mut value).cast::<libc::c_void>(),
            &raw mut len,
        )
    };
    if result == 0 {
        Ok(value)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The type of what the descriptor `fd` names, the `S_IFMT` bits of its
/// mode (`S_IFSOCK`, `S_IFDIR`).
fn file_type(fd: libc::c_int) -> io::Result<libc::mode_t> {
    Ok(stat(fd)?.st_mode & libc::S_IFMT)
}

/// What the descriptor `fd` names, by `fstat`, which reads one opened as a
/// path alone too.
#[expect(
    unsafe_code,
    reason = "std has no `fstat` by a descriptor's number, and a libc call is `unsafe`"
)]
pub fn stat(fd: libc::c_int) -> io::Result<libc::stat> {
    // SAFETY: an all-zero `stat` is a valid value, a struct of integers
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fstat` writes only the `stat` the pointer names, a live,
    // writable local of the type it expects, and reads only the number,
    // which needn't be open (it fails with `EBADF`)
    if unsafe { libc::fstat(fd, &raw mut stat) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(stat)
}

/// The names of `/proc/self/fd`'s entries, one for each descriptor the process
/// holds, the listing's own among them, closed by the time this returns.
fn own_fd_names() -> io::Result<Vec<OsString>> {
    std::fs::read_dir("/proc/self/fd")
        .and_then(|listing| {
            listing
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect()
        })
        .map_err(|error| context("failed to list /proc/self/fd", &error))
}

/// The descriptors above stderr among `names`, the names of `/proc/self/fd`'s
/// entries, each a descriptor's number.
///
/// # Errors
///
/// Returns an error of kind [`io::ErrorKind::InvalidData`] when a name isn't
/// a descriptor's number.
fn above_stderr(names: impl IntoIterator<Item = OsString>) -> io::Result<Vec<libc::c_int>> {
    Ok(listed(names)?
        .into_iter()
        .filter(|&fd| fd > libc::STDERR_FILENO)
        .collect())
}

/// The descriptors among `names`, the names of `/proc/self/fd`'s entries,
/// each a descriptor's number.
///
/// # Errors
///
/// Returns an error of kind [`io::ErrorKind::InvalidData`] when a name isn't
/// a descriptor's number.
fn listed(names: impl IntoIterator<Item = OsString>) -> io::Result<Vec<libc::c_int>> {
    let mut fds = Vec::new();
    for name in names {
        // a number a descriptor can be: not negative, and within an int
        let fd = name
            .to_str()
            .and_then(|name| name.parse::<libc::c_uint>().ok())
            .and_then(|fd| libc::c_int::try_from(fd).ok())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("/proc/self/fd lists {}, not a descriptor", name.display()),
                )
            })?;
        fds.push(fd);
    }
    Ok(fds)
}

/// Closes every descriptor the process holds, stdin, stdout, and stderr
/// among them, but those `kept` names.
///
/// By `close_range` over what lies between them, or, where the kernel or a
/// filter refuses that, by `/proc/self/fd` listed, as [`close_inherited_fds`].
///
/// # Precondition
///
/// The process has one thread, and never again reads, writes, closes, or
/// drops a value that owns a descriptor not kept: the call is for a process
/// that from here on only waits, and ends without unwinding or returning to
/// what made such a value.
///
/// # Errors
///
/// Returns the call's error, or the listing's or a close's.
#[cfg(feature = "child")]
#[expect(
    unsafe_code,
    reason = "std has no `close_range`, and a raw system call is `unsafe`"
)]
pub fn close_all_but(kept: &[std::os::fd::BorrowedFd<'_>]) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;

    let mut kept: Vec<libc::c_uint> = kept
        .iter()
        .map(|fd| fd.as_raw_fd().cast_unsigned())
        .collect();
    kept.sort_unstable();
    let mut first: libc::c_uint = 0;
    for end in kept.iter().copied().chain([libc::c_uint::MAX]) {
        let last = if end == libc::c_uint::MAX {
            end
        } else {
            end.wrapping_sub(1)
        };
        if first < end {
            let flags: libc::c_uint = 0;
            // SAFETY: `close_range` takes three integers and reads or writes
            // none of this process's memory; that nothing uses what it
            // closes is this function's precondition
            let result = unsafe { libc::syscall(libc::SYS_close_range, first, last, flags) };
            if result != 0 {
                let error = io::Error::last_os_error();
                if !matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) {
                    return Err(context("close_range failed", &error));
                }
                return close_listed_but(&kept);
            }
        }
        first = end.saturating_add(1);
    }
    Ok(())
}

/// [`close_all_but`] by `/proc/self/fd`, the listing's own handle, closed by
/// then, passed over.
#[cfg(feature = "child")]
fn close_listed_but(kept: &[libc::c_uint]) -> io::Result<()> {
    for fd in listed(own_fd_names()?)? {
        if kept.contains(&fd.cast_unsigned()) {
            continue;
        }
        match close(fd) {
            Err(error) if !matches!(error.raw_os_error(), Some(libc::EINTR | libc::EBADF)) => {
                return Err(context(&format!("failed to close descriptor {fd}"), &error));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Closes the descriptor `fd`.
#[expect(
    unsafe_code,
    reason = "closing a descriptor by its number, which no value owns, is `unsafe`"
)]
fn close(fd: libc::c_int) -> io::Result<()> {
    // SAFETY: `close` takes an integer and reads or writes none of this
    // process's memory, so the call itself can't break memory safety; that
    // nothing owns `fd` is `close_inherited_fds`'s precondition
    if unsafe { libc::close(fd) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    /// A socket above stderr and a socket pair's ends are listed among the
    /// sockets held, and a file isn't; none is on stdio or hides others.
    #[test]
    fn unboxed_descriptors_lists_sockets_and_no_file() {
        use std::os::fd::AsRawFd as _;

        let (left, right) = std::os::unix::net::UnixStream::pair().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let file = std::fs::File::open("/proc/self/status").unwrap();
        let unboxed = super::unboxed_descriptors().unwrap();
        for socket in [left.as_raw_fd(), right.as_raw_fd(), listener.as_raw_fd()] {
            assert!(unboxed.sockets.contains(&socket), "{socket}: {unboxed:?}");
        }
        assert!(!unboxed.sockets.contains(&file.as_raw_fd()), "{unboxed:?}");
    }

    /// A file above stderr open for writing, write-only, read-write, or
    /// appending, is listed with its path; one open for reading, an
    /// `O_PATH` handle, a directory, a pipe's write end, and an `eventfd`
    /// aren't.
    #[test]
    fn unboxed_descriptors_lists_files_open_for_writing() {
        use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
        use std::os::unix::fs::OpenOptionsExt as _;

        let dir = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("gro_sys_writable_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("held");
        let write_only = std::fs::File::create(&path).unwrap();
        let read_write = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let appending = std::fs::File::options().append(true).open(&path).unwrap();
        let read_only = std::fs::File::open(&path).unwrap();
        let handle = std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_PATH)
            .open(&path)
            .unwrap();
        let directory = std::fs::File::open(&dir).unwrap();
        let (_reader, writer) = std::io::pipe().unwrap();
        // SAFETY: `eventfd` takes two integers and returns a new descriptor
        // or -1, which the assertion refuses before it's owned
        #[expect(unsafe_code, reason = "std makes no eventfd")]
        let event = unsafe {
            let fd = libc::eventfd(0, libc::EFD_CLOEXEC);
            assert!(fd >= 0);
            OwnedFd::from_raw_fd(fd)
        };
        let unboxed = super::unboxed_descriptors().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        for file in [&write_only, &read_write, &appending] {
            let listed = super::WritableFile {
                fd: file.as_raw_fd(),
                path: path.clone(),
            };
            assert!(
                unboxed.writable.contains(&listed),
                "{listed:?}: {unboxed:?}"
            );
        }
        for fd in [
            read_only.as_raw_fd(),
            handle.as_raw_fd(),
            directory.as_raw_fd(),
            writer.as_raw_fd(),
            event.as_raw_fd(),
        ] {
            assert!(
                !unboxed.writable.iter().any(|file| file.fd == fd),
                "{fd}: {unboxed:?}"
            );
        }
    }

    /// A descriptor is a file open for writing when its link is a path and
    /// its access mode writes, whatever its other flags; a pipe, a socket,
    /// or an anonymous inode isn't, nor an `O_PATH` handle.
    #[test]
    fn a_file_open_for_writing_is_a_path_whose_access_mode_writes() {
        use std::path::Path;

        for (link, flags, writable) in [
            ("/a", libc::O_WRONLY, true),
            ("/a", libc::O_RDWR, true),
            (
                "/a",
                libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC,
                true,
            ),
            ("/memfd:x (deleted)", libc::O_RDWR, true),
            ("/dev/null", libc::O_WRONLY, true),
            ("/a", libc::O_RDONLY, false),
            ("/a", libc::O_PATH | libc::O_CLOEXEC, false),
            ("/a", libc::O_RDONLY | libc::O_DIRECTORY, false),
            ("pipe:[7]", libc::O_WRONLY, false),
            ("socket:[7]", libc::O_RDWR, false),
            ("anon_inode:[eventfd]", libc::O_RDWR, false),
            ("anon_inode:[pidfd]", libc::O_RDWR, false),
            ("", libc::O_RDWR, false),
        ] {
            assert_eq!(
                super::is_writable_file(Path::new(link), flags),
                writable,
                "{link} {flags:o}"
            );
        }
    }

    /// A directory is one of stdio's to list, opened to read or as a path
    /// alone, and a file, a pipe, and a connected stream aren't; a closed
    /// number is `EBADF`, which [`super::unboxed_stdio`] passes over.
    #[test]
    fn unboxed_stdio_adds_a_directory() {
        use std::os::fd::AsRawFd as _;
        use std::os::unix::fs::OpenOptionsExt as _;

        let read = std::fs::File::open("/").unwrap();
        let path = std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_PATH)
            .open("/")
            .unwrap();
        let file = std::fs::File::open("/proc/self/status").unwrap();
        let (pipe, _writer) = std::io::pipe().unwrap();
        let (stream, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut unboxed = super::UnboxedStdio::default();
        for fd in [
            read.as_raw_fd(),
            path.as_raw_fd(),
            file.as_raw_fd(),
            pipe.as_raw_fd(),
            stream.as_raw_fd(),
            socket.as_raw_fd(),
        ] {
            unboxed.add(fd).unwrap();
        }
        assert_eq!(unboxed.directories, [read.as_raw_fd(), path.as_raw_fd()]);
        assert_eq!(unboxed.sockets, [socket.as_raw_fd()]);
        // a number past any the process holds
        let closed = unboxed.add(libc::c_int::MAX).unwrap_err();
        assert_eq!(closed.raw_os_error(), Some(libc::EBADF));
    }

    /// Only a connected unix stream reaches only its peer: not a listener,
    /// a datagram socket connected or not, an unconnected stream, or a
    /// connected TCP stream, which code holding it disconnects with
    /// `connect(AF_UNSPEC)`, then connects elsewhere or listens, binding
    /// itself to every interface.
    #[test]
    fn only_a_connected_stream_reaches_only_its_peer() {
        use std::os::fd::AsRawFd as _;

        use super::socket_is_connected_unix_stream as only_peer;

        let (left, _right) = std::os::unix::net::UnixStream::pair().unwrap();
        assert!(only_peer(left.as_raw_fd()).unwrap());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        assert!(!only_peer(stream.as_raw_fd()).unwrap());
        assert!(!only_peer(listener.as_raw_fd()).unwrap());
        let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        assert!(!only_peer(udp.as_raw_fd()).unwrap());
        udp.connect(listener.local_addr().unwrap()).unwrap();
        assert!(!only_peer(udp.as_raw_fd()).unwrap());
        let (datagram, _other) = std::os::unix::net::UnixDatagram::pair().unwrap();
        assert!(!only_peer(datagram.as_raw_fd()).unwrap());
        let unbound = std::os::unix::net::UnixDatagram::unbound().unwrap();
        assert!(!only_peer(unbound.as_raw_fd()).unwrap());
        let file = std::fs::File::open("/proc/self/status").unwrap();
        assert!(only_peer(file.as_raw_fd()).is_err());
    }

    /// The listing's names above stderr are the ones closed, in order; 0 to
    /// 2 stay.
    #[test]
    fn the_listed_descriptors_above_stderr_are_closed() {
        let names = ["0", "1", "2", "3", "17", "4"].map(OsString::from);
        assert_eq!(super::above_stderr(names).unwrap(), [3, 17, 4]);
    }

    /// A name that isn't a descriptor's number fails the listing, rather
    /// than be skipped.
    #[test]
    fn a_listed_name_that_is_no_descriptor_fails() {
        for name in ["x", "-1", "", "3 ", "2147483648"] {
            let error = super::above_stderr([OsString::from(name)]).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{name:?}");
        }
    }
}
