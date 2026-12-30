//! What a helper process outside a run's box is started and spoken to with.
//!
//! That's a control pair whose messages keep their bounds, a descriptor passed
//! over it, calls on a socket another process shares that never wait whatever its
//! flags, and the call that leaves the helper no terminal.
//!
//! The helper ends with the run by the run's pidfd
//! (`child::Pidfd::of_peer`), not by `PR_SET_PDEATHSIG`: the kernel sends
//! that signal as the dying parent, so a run whose Landlock domain scopes
//! signals can't reach a helper outside it, and nothing says so.
//!
//! [`WatchedFd`] is a descriptor waited on with tokio, for the pair and for the
//! streams passed over it.

use std::io;
use std::mem::size_of;
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::task::{Context, Poll, ready};

use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

/// A connected pair of unix sequenced-packet sockets, close-on-exec: each
/// send is one message, and one longer than the buffer it's read into is cut.
///
/// # Errors
///
/// Returns the call's error.
#[expect(unsafe_code, reason = "std makes no sequenced-packet pair")]
pub fn control_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: `socketpair` writes two descriptors to the array it's given, a
    // live, writable local of two ints
    let made = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    if made != 0 {
        return Err(io::Error::last_os_error());
    }
    let [ours, theirs] = fds;
    // SAFETY: the call returned two new descriptors, open and owned by
    // nothing else
    Ok(unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs)) })
}

/// The bytes of a control message's header and one descriptor: `CMSG_LEN` of
/// an int, whose header is 16 bytes on every 64-bit Linux.
const ONE_DESCRIPTOR: usize = 20;

/// A control buffer for one descriptor, `CMSG_SPACE` of an int, in words so
/// it's aligned for a `cmsghdr`.
type Control = [u64; 3];

// both sizes, against the C library's own
const _: () = {
    #[expect(clippy::cast_possible_truncation, reason = "an int is 4 bytes")]
    let int = size_of::<libc::c_int>() as libc::c_uint;
    // SAFETY: both compute a size from an integer and read no memory
    #[expect(unsafe_code, reason = "libc declares its size macros `unsafe`")]
    let (length, space) = unsafe { (libc::CMSG_LEN(int), libc::CMSG_SPACE(int)) };
    assert!(length as usize == ONE_DESCRIPTOR && space as usize == size_of::<Control>());
};

/// Sends of `bytes` over `socket` what it has room for, giving how many: all of
/// them, as one message, over a control pair. It never waits for room and never
/// raises `SIGPIPE`.
///
/// It's by `sendto`, which passes no descriptor, so a process that may make no
/// other send can hand none on.
///
/// # Errors
///
/// Returns the call's error: `WouldBlock` when the peer's queue is full,
/// `BrokenPipe` when the peer has closed.
#[expect(
    unsafe_code,
    reason = "std sends over no socket by a borrowed descriptor, and only as the socket's flags say"
)]
pub fn send(socket: BorrowedFd<'_>, bytes: &[u8]) -> io::Result<usize> {
    // SAFETY: `send` only reads the bytes, live until it returns
    let sent = unsafe {
        libc::send(
            socket.as_raw_fd(),
            bytes.as_ptr().cast(),
            bytes.len(),
            libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT,
        )
    };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}

/// Receives over `socket` into `bytes`, giving how many, 0 at the peer's end. It
/// never waits. A descriptor that comes with them is closed by the kernel.
///
/// # Errors
///
/// Returns the call's error, `WouldBlock` for nothing to receive.
pub fn receive(socket: BorrowedFd<'_>, bytes: &mut [u8]) -> io::Result<usize> {
    receive_flagged(socket, bytes, 0)
}

/// As [`receive`], of one message of a control pair.
///
/// # Errors
///
/// As [`receive`]'s, and `InvalidData` for a message longer than `bytes`.
pub fn receive_message(socket: BorrowedFd<'_>, bytes: &mut [u8]) -> io::Result<usize> {
    // the message's own length, however much of it there was room for
    let length = receive_flagged(socket, bytes, libc::MSG_TRUNC)?;
    if length > bytes.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(length)
}

/// Reads into `bytes` the start of the message [`receive_message`] would give next,
/// leaving it there, and gives the message's own length, 0 at the peer's end. It
/// never waits.
///
/// # Errors
///
/// As [`receive`]'s.
pub fn peek_message(socket: BorrowedFd<'_>, bytes: &mut [u8]) -> io::Result<usize> {
    receive_flagged(socket, bytes, libc::MSG_PEEK | libc::MSG_TRUNC)
}

#[expect(
    unsafe_code,
    reason = "std receives over no socket by a borrowed descriptor, and only as the socket's \
              flags say"
)]
fn receive_flagged(
    socket: BorrowedFd<'_>,
    bytes: &mut [u8],
    flags: libc::c_int,
) -> io::Result<usize> {
    // SAFETY: `recv` writes at most as many bytes as it's told to the pointer, a
    // live, writable buffer of that length
    let received = unsafe {
        libc::recv(
            socket.as_raw_fd(),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
            flags | libc::MSG_DONTWAIT,
        )
    };
    usize::try_from(received).map_err(|_| io::Error::last_os_error())
}

/// Ends one direction of `socket`, or both, for every process that holds it.
///
/// # Errors
///
/// Returns the call's error, `NotConnected` for one with no peer.
#[expect(
    unsafe_code,
    reason = "std shuts down no socket by a borrowed descriptor, and a libc call is `unsafe`"
)]
pub fn shut_down(socket: BorrowedFd<'_>, how: Shutdown) -> io::Result<()> {
    let how = match how {
        Shutdown::Read => libc::SHUT_RD,
        Shutdown::Write => libc::SHUT_WR,
        Shutdown::Both => libc::SHUT_RDWR,
    };
    // SAFETY: `shutdown` takes two integers and touches no memory
    if unsafe { libc::shutdown(socket.as_raw_fd(), how) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether `fd` is a unix stream connected to its peer, which it can't be
/// disconnected from: every other kind of socket and of file isn't one, a
/// sequenced-packet socket among them.
///
/// Every [`send`] on one returns at once, and every [`receive`] but while another
/// holder of the same end is reading it.
pub fn is_connected_stream(fd: BorrowedFd<'_>) -> bool {
    crate::fds::is_connected_unix(fd.as_raw_fd(), &[libc::SOCK_STREAM])
        .is_ok_and(|is_connected| is_connected)
}

/// Whether `fd` is one end of a [`control_pair`], or another connected
/// sequenced-packet unix socket: a stream isn't one.
pub fn is_control_end(fd: BorrowedFd<'_>) -> bool {
    crate::fds::is_connected_unix(fd.as_raw_fd(), &[libc::SOCK_SEQPACKET])
        .is_ok_and(|is_connected| is_connected)
}

/// Sends `bytes` as one message over `socket`, with `fd`, never waiting for room
/// and never raising `SIGPIPE`.
///
/// # Errors
///
/// As [`send`]'s, and `ETOOMANYREFS` where this process's user has as many
/// descriptors on their way as it may.
#[expect(unsafe_code, reason = "std passes no descriptor over a socket")]
pub fn send_with_fd(socket: BorrowedFd<'_>, bytes: &[u8], fd: BorrowedFd<'_>) -> io::Result<()> {
    let mut control: Control = [0; 3];
    let mut part = libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    };
    // SAFETY: an all-zero `msghdr` is a valid value of a struct of pointers
    // and integers
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &raw mut part;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = size_of::<Control>();
    // SAFETY: the control buffer is live, aligned, and long enough for a header
    // and one int, so `CMSG_FIRSTHDR` gives a header in it, and `CMSG_DATA` the
    // int's place after it, written unaligned
    unsafe {
        let header = libc::CMSG_FIRSTHDR(&raw const message);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = ONE_DESCRIPTOR;
        libc::CMSG_DATA(header)
            .cast::<libc::c_int>()
            .write_unaligned(fd.as_raw_fd());
    }
    // SAFETY: `sendmsg` only reads the message, the bytes, and the control
    // buffer, all live until it returns, though the message names the bytes
    // by a mutable pointer
    let sent = unsafe {
        libc::sendmsg(
            socket.as_raw_fd(),
            &raw const message,
            libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT,
        )
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Receives one message of a control pair, which must bring one descriptor,
/// giving its length, 0 at the peer's end, and the descriptor, close-on-exec
/// from the call that makes it. It never waits.
///
/// The descriptor is `None` at the peer's end, and for a message that brought
/// one, or more, this process has no room for, being at its limit.
///
/// # Errors
///
/// Returns the call's error, `WouldBlock` for no message, or `InvalidData` for a
/// message longer than `bytes`, or with no descriptor or more than one, each
/// closed.
#[expect(unsafe_code, reason = "std receives no descriptor over a socket")]
pub fn receive_with_fd(
    socket: BorrowedFd<'_>,
    bytes: &mut [u8],
) -> io::Result<(usize, Option<OwnedFd>)> {
    let mut control: Control = [0; 3];
    let mut part = libc::iovec {
        iov_base: bytes.as_mut_ptr().cast(),
        iov_len: bytes.len(),
    };
    // SAFETY: as in `send_with_fd`
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_iov = &raw mut part;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    // not the whole buffer, whose padding is room for a second descriptor
    message.msg_controllen = ONE_DESCRIPTOR;
    // SAFETY: `recvmsg` writes to the bytes and the control buffer, each live
    // and at least as long as the message says
    let received = unsafe {
        libc::recvmsg(
            socket.as_raw_fd(),
            &raw mut message,
            libc::MSG_CMSG_CLOEXEC | libc::MSG_DONTWAIT,
        )
    };
    let length = usize::try_from(received).map_err(|_| io::Error::last_os_error())?;
    // SAFETY: the kernel set `msg_controllen` to what it wrote, so a header
    // `CMSG_FIRSTHDR` gives is whole and in the buffer, and an `SCM_RIGHTS`
    // header as long as one descriptor's holds a descriptor the call made,
    // open and owned by nothing else
    let fd = unsafe {
        let header = libc::CMSG_FIRSTHDR(&raw const message);
        (!header.is_null()
            && (*header).cmsg_level == libc::SOL_SOCKET
            && (*header).cmsg_type == libc::SCM_RIGHTS
            && (*header).cmsg_len == ONE_DESCRIPTOR)
            .then(|| {
                OwnedFd::from_raw_fd(
                    libc::CMSG_DATA(header)
                        .cast::<libc::c_int>()
                        .read_unaligned(),
                )
            })
    };
    // after the descriptor has an owner, which closes it
    let has = |flag| message.msg_flags & flag != 0;
    // the kernel leaves out what there was no room for and says so, of a second
    // descriptor in the message or of the only one in the process
    let brought_one = fd.is_some() != has(libc::MSG_CTRUNC);
    if has(libc::MSG_TRUNC) || (length > 0 && !brought_one) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((length, fd))
}

/// A descriptor registered with a tokio runtime's reactor for as long as this
/// owns it.
///
/// Its flags are left as they are, so what's done with it here is to be a call
/// that never waits on its own, as this module's are.
#[derive(Debug)]
pub struct WatchedFd {
    /// Only borrowed from here: tokio's registration is of one descriptor, which
    /// a `&mut` to it could swap for another.
    registered: AsyncFd<OwnedFd>,
}

impl WatchedFd {
    /// Registers `fd` for `interest` on the current tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns the reactor's error, or one outside a runtime.
    ///
    /// # Panics
    ///
    /// Panics inside a tokio runtime built without its I/O driver, as tokio's
    /// registration does.
    #[expect(
        unsafe_code,
        reason = "tokio's registration of a descriptor is `unsafe`, its obligation the caller's"
    )]
    pub fn new(fd: OwnedFd, interest: Interest) -> io::Result<Self> {
        tokio::runtime::Handle::try_current().map_err(io::Error::other)?;
        // SAFETY: an `OwnedFd` is open and names one descriptor for its life,
        // and the `AsyncFd` that owns it is reached by `&` alone, so it's
        // neither replaced nor closed while it's registered
        let registered = unsafe { AsyncFd::register_with_interest(fd, interest) }
            .map_err(|error| error.into_parts().1)?;
        Ok(Self { registered })
    }

    /// Ready once the descriptor is readable, or has an error or a hang-up,
    /// which it's ready for whatever it was registered for. It stays ready.
    ///
    /// Registered for `Interest::PRIORITY` alone, a unix stream is ready at a
    /// hang-up, or at out-of-band data, and at nothing else. Of several tasks that
    /// poll this or [`Self::poll_receive`], the last alone is woken.
    ///
    /// # Errors
    ///
    /// Returns the reactor's error, as its runtime shuts down.
    pub fn poll_ready(&self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.registered
            .poll_read_ready(cx)
            .map_ok(|mut guard| guard.retain_ready())
    }

    /// [`receive`], once there's something to.
    ///
    /// # Errors
    ///
    /// Returns its error but for `WouldBlock`, or the reactor's.
    pub fn poll_receive(&self, cx: &mut Context<'_>, bytes: &mut [u8]) -> Poll<io::Result<usize>> {
        loop {
            let mut guard = ready!(self.registered.poll_read_ready(cx))?;
            if let Ok(received) = guard.try_io(|fd| receive(fd.as_fd(), bytes)) {
                return Poll::Ready(received);
            }
        }
    }

    /// [`send`], once there's room. Of several tasks that poll it, the last alone
    /// is woken.
    ///
    /// # Errors
    ///
    /// Returns its error but for `WouldBlock`, or the reactor's.
    pub fn poll_send(&self, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        loop {
            let mut guard = ready!(self.registered.poll_write_ready(cx))?;
            if let Ok(sent) = guard.try_io(|fd| send(fd.as_fd(), bytes)) {
                return Poll::Ready(sent);
            }
        }
    }

    /// Does `io` with the descriptor, again each time it's ready for `interest`,
    /// until it doesn't fail with `WouldBlock`.
    ///
    /// # Errors
    ///
    /// Returns `io`'s error, or the reactor's.
    pub async fn async_io<R>(
        &self,
        interest: Interest,
        mut io: impl FnMut(BorrowedFd<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.registered
            .async_io(interest, |fd| io(fd.as_fd()))
            .await
    }
}

impl AsFd for WatchedFd {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.registered.as_fd()
    }
}

/// Moves this process to a session of its own, with no terminal.
///
/// No `^C` typed at its parent's terminal reaches it, and it can't open that
/// one as `/dev/tty`.
///
/// # Errors
///
/// Returns the call's error, `EPERM` for a process that leads its group.
#[expect(unsafe_code, reason = "std has no `setsid`")]
pub fn leave_terminal() -> io::Result<()> {
    // SAFETY: `setsid` takes nothing and touches no memory
    if unsafe { libc::setsid() } >= 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};

    use super::*;

    /// Ends `socket`, its copies too: a test beside this one that starts a program
    /// holds one until the program begins, so closing it alone could leave its peer
    /// waiting.
    #[expect(clippy::needless_pass_by_value, reason = "nothing is to use it after")]
    fn end(socket: OwnedFd) {
        shut_down(socket.as_fd(), Shutdown::Both).unwrap();
    }

    /// A message keeps its bounds and brings its descriptor, and the one received
    /// is another for the same socket, close-on-exec.
    #[test]
    fn a_message_brings_its_descriptor() {
        let (left, right) = control_pair().unwrap();
        let (kept, passed) = UnixStream::pair().unwrap();
        let mut bytes = [0; 8];
        send_with_fd(left.as_fd(), b"one", passed.as_fd()).unwrap();
        send_with_fd(left.as_fd(), b"three", passed.as_fd()).unwrap();
        drop(passed);
        let (length, _) = receive_with_fd(right.as_fd(), &mut bytes).unwrap();
        assert_eq!(&bytes[..length], b"one");
        let (length, fd) = receive_with_fd(right.as_fd(), &mut bytes).unwrap();
        assert_eq!(&bytes[..length], b"three");
        let fd = fd.unwrap();
        let flags =
            std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd())).unwrap();
        let flags = flags
            .lines()
            .find_map(|line| line.strip_prefix("flags:"))
            .unwrap();
        let flags = i32::from_str_radix(flags.trim(), 8).unwrap();
        assert_ne!(flags & libc::O_CLOEXEC, 0);
        let mut received = UnixStream::from(fd);
        (&kept).write_all(b"x").unwrap();
        let mut byte = [0];
        received.read_exact(&mut byte).unwrap();
        assert_eq!(&byte, b"x");
        let empty = receive_with_fd(right.as_fd(), &mut bytes).unwrap_err();
        assert_eq!(empty.kind(), ErrorKind::WouldBlock);
        end(left);
        let (length, fd) = receive_with_fd(right.as_fd(), &mut bytes).unwrap();
        assert_eq!((length, fd.is_none()), (0, true));
        let closed = send_with_fd(right.as_fd(), b"x", kept.as_fd()).unwrap_err();
        assert_eq!(closed.kind(), ErrorKind::BrokenPipe);
    }

    /// A message with no descriptor, or with two, is refused, and so is one cut
    /// by the buffer, each descriptor closed.
    #[test]
    fn a_message_with_other_than_one_descriptor_is_refused() {
        let (left, right) = control_pair().unwrap();
        let refused = || {
            let refused = receive_with_fd(right.as_fd(), &mut [0; 3]).unwrap_err();
            assert_eq!(refused.kind(), ErrorKind::InvalidData);
        };
        send(left.as_fd(), b"one").unwrap();
        refused();
        let (kept, passed) = UnixStream::pair().unwrap();
        send_with_fd(left.as_fd(), b"too long", passed.as_fd()).unwrap();
        send_two(left.as_fd(), b"two", [passed.as_fd(); 2]);
        drop(passed);
        refused();
        refused();
        // its other end reads as closed
        assert_eq!((&kept).read(&mut [0]).unwrap(), 0);
    }

    /// Sends `bytes` with two descriptors, which nothing here does.
    #[expect(unsafe_code, reason = "std passes no descriptor over a socket")]
    fn send_two(socket: BorrowedFd<'_>, bytes: &[u8], fds: [BorrowedFd<'_>; 2]) {
        let fds = fds.map(|fd| fd.as_raw_fd());
        let mut control: Control = [0; 3];
        let mut part = libc::iovec {
            iov_base: bytes.as_ptr().cast_mut().cast(),
            iov_len: bytes.len(),
        };
        // SAFETY: as in `send_with_fd`
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = size_of::<Control>();
        // SAFETY: as in `send_with_fd`, the buffer's padding holding a second int
        let sent = unsafe {
            let header = libc::CMSG_FIRSTHDR(&raw const message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = ONE_DESCRIPTOR + size_of::<libc::c_int>();
            libc::CMSG_DATA(header)
                .cast::<[libc::c_int; 2]>()
                .write_unaligned(fds);
            libc::sendmsg(socket.as_raw_fd(), &raw const message, 0)
        };
        assert_eq!(usize::try_from(sent).unwrap(), bytes.len());
    }

    /// A message is received whole or refused, and what a descriptor came with is
    /// received without it.
    #[test]
    fn a_message_is_whole_or_refused() {
        let (left, right) = control_pair().unwrap();
        let (kept, passed) = UnixStream::pair().unwrap();
        let mut bytes = [0; 3];
        send(left.as_fd(), b"long").unwrap();
        send_with_fd(left.as_fd(), b"two", passed.as_fd()).unwrap();
        drop(passed);
        let cut = receive_message(right.as_fd(), &mut bytes).unwrap_err();
        assert_eq!(cut.kind(), ErrorKind::InvalidData);
        assert_eq!(receive_message(right.as_fd(), &mut bytes).unwrap(), 3);
        assert_eq!(&bytes, b"two");
        assert_eq!((&kept).read(&mut [0]).unwrap(), 0);
        end(left);
        assert_eq!(receive_message(right.as_fd(), &mut bytes).unwrap(), 0);
    }

    /// A message looked at is still there, whole, and nothing is waited for.
    #[test]
    fn a_message_looked_at_is_still_to_be_received() {
        let (left, right) = control_pair().unwrap();
        let mut bytes = [0; 3];
        let none = peek_message(right.as_fd(), &mut bytes).unwrap_err();
        assert_eq!(none.kind(), ErrorKind::WouldBlock);
        send(left.as_fd(), b"message").unwrap();
        for _ in 0..2 {
            assert_eq!(peek_message(right.as_fd(), &mut bytes).unwrap(), 7);
            assert_eq!(&bytes, b"mes");
        }
        let mut whole = [0; 7];
        assert_eq!(receive_message(right.as_fd(), &mut whole).unwrap(), 7);
        assert_eq!(&whole, b"message");
        end(left);
        assert_eq!(peek_message(right.as_fd(), &mut bytes).unwrap(), 0);
    }

    #[test]
    fn only_a_sequenced_packet_pair_has_control_ends() {
        let (left, _right) = control_pair().unwrap();
        assert!(is_control_end(left.as_fd()));
        let (stream, _peer) = UnixStream::pair().unwrap();
        let (datagram, _other) = UnixDatagram::pair().unwrap();
        let file = std::fs::File::open("/dev/null").unwrap();
        for other in [stream.as_fd(), datagram.as_fd(), file.as_fd()] {
            assert!(!is_control_end(other), "{other:?}");
        }
    }

    /// No call waits on a stream whose flags say to.
    #[test]
    fn a_blocking_stream_is_never_waited_on() {
        let (left, _right) = UnixStream::pair().unwrap();
        let empty = receive(left.as_fd(), &mut [0]).unwrap_err();
        assert_eq!(empty.kind(), ErrorKind::WouldBlock);
        let full = loop {
            if let Err(error) = send(left.as_fd(), &[0; 4096]) {
                break error;
            }
        };
        assert_eq!(full.kind(), ErrorKind::WouldBlock);
    }

    #[test]
    fn only_a_connected_stream_is_one() {
        let (left, right) = UnixStream::pair().unwrap();
        assert!(is_connected_stream(left.as_fd()));
        // its peer gone, it's still connected to nothing else
        drop(right);
        assert!(is_connected_stream(left.as_fd()));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let name = format!("/tmp/gro_sys_helper_{}", std::process::id());
        let named = UnixListener::bind(&name).unwrap();
        std::fs::remove_file(&name).unwrap();
        let file = std::fs::File::open("/dev/null").unwrap();
        let (pipe, _writes) = io::pipe().unwrap();
        for other in [
            control_pair().unwrap().0,
            tcp.into(),
            listener.into(),
            named.into(),
            UnixDatagram::pair().unwrap().0.into(),
            file.into(),
            pipe.into(),
        ] {
            assert!(!is_connected_stream(other.as_fd()), "{other:?}");
        }
    }
}
