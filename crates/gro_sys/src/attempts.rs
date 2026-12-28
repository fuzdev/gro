//! Calls std has no way to make, for tests of a box that refuses them, from
//! inside it, and [`allow_any_tracer`], for the process they're tried on.

use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd};

/// The call's error, for one that returned a negative number.
fn checked(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}

/// Sends `bytes` over `socket` by `sendmmsg`, as one message of a batch, with
/// `fd`.
///
/// # Errors
///
/// Returns the call's error.
#[expect(unsafe_code, reason = "std sends no batch of messages")]
pub fn send_batch_with_fd(
    socket: BorrowedFd<'_>,
    bytes: &[u8],
    fd: BorrowedFd<'_>,
) -> io::Result<()> {
    // `CMSG_SPACE` of an int, in words so it's aligned for a `cmsghdr`
    let mut control = [0_u64; 3];
    let mut part = libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    };
    // SAFETY: an all-zero `mmsghdr` is a valid value of a struct of pointers and
    // integers
    let mut message: libc::mmsghdr = unsafe { std::mem::zeroed() };
    message.msg_hdr.msg_iov = &raw mut part;
    message.msg_hdr.msg_iovlen = 1;
    message.msg_hdr.msg_control = control.as_mut_ptr().cast();
    message.msg_hdr.msg_controllen = size_of_val(&control);
    // SAFETY: the control buffer is live, aligned, and long enough for a header
    // and one int, which `CMSG_DATA` gives the place of, written unaligned; the
    // call reads the message, the bytes, and that buffer, and writes the length
    // it sent to the message, each live until it returns
    let sent = unsafe {
        let header = libc::CMSG_FIRSTHDR(&raw const message.msg_hdr);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        // a header's 16 bytes and an int's 4
        (*header).cmsg_len = 20;
        libc::CMSG_DATA(header)
            .cast::<libc::c_int>()
            .write_unaligned(fd.as_raw_fd());
        libc::sendmmsg(socket.as_raw_fd(), &raw mut message, 1, 0)
    };
    checked(sent).map(drop)
}

/// Starts a copy of this process by `fork`, which exits at once, and reaps it
/// where a box lets it: a wait refused is no error, or it would read as the copy
/// refused.
///
/// # Errors
///
/// Returns `fork`'s error.
#[expect(unsafe_code, reason = "std starts no copy of a process")]
pub fn fork_and_exit() -> io::Result<()> {
    // SAFETY: the copy makes no call but `_exit`, which any thread's copy may
    let pid = checked(unsafe { libc::fork() })?;
    if pid == 0 {
        crate::exit_now(0);
    }
    // SAFETY: a null status asks for none, so no memory is written
    unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    Ok(())
}

/// Has `fd` signal the process `pid` when it's ready, by `fcntl`'s `F_SETOWN`.
///
/// # Errors
///
/// Returns the call's error.
#[expect(unsafe_code, reason = "std has no `fcntl`")]
pub fn set_owner(fd: BorrowedFd<'_>, pid: libc::pid_t) -> io::Result<()> {
    // SAFETY: the command takes an integer and touches no memory
    checked(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETOWN, pid) }).map(drop)
}

/// Marks `fd` close-on-exec by `ioctl`'s `FIOCLEX`.
///
/// # Errors
///
/// Returns the call's error.
#[expect(unsafe_code, reason = "std has no `ioctl`")]
pub fn close_on_exec(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: the request takes no argument and touches no memory
    checked(unsafe { libc::ioctl(fd.as_raw_fd(), libc::FIOCLEX) }).map(drop)
}

/// Has Yama refuse no process that traces this one or opens its memory, by
/// `prctl`'s `PR_SET_PTRACER`.
///
/// Under a `kernel.yama.ptrace_scope` of 1, Ubuntu's default, it refuses all but
/// this process's ancestors and a holder of `CAP_SYS_PTRACE`, so a child's try
/// would fail with no box. This holds until the process ends or sets another, and
/// for none it starts. It lifts no scope above 1, and none of the kernel's other
/// checks.
///
/// # Errors
///
/// Returns the call's error, `EINVAL` under a kernel with no Yama.
#[expect(unsafe_code, reason = "std has no `prctl`")]
pub fn allow_any_tracer() -> io::Result<()> {
    let zero: libc::c_ulong = 0;
    // SAFETY: the option takes integers and touches no memory
    checked(unsafe {
        libc::prctl(
            libc::PR_SET_PTRACER,
            libc::PR_SET_PTRACER_ANY,
            zero,
            zero,
            zero,
        )
    })
    .map(drop)
}
