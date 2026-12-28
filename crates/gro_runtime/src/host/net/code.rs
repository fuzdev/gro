//! The `code` a network failure's cause carries, the operating system's own name
//! for its error, as Node has it: `ECONNREFUSED`. A program tells by it a
//! failure worth another try from one that isn't.
//!
//! Only a system error has one. A name is looked up here by the error's number,
//! which is all a run's helper says of it, so no text of the helper's becomes a
//! code, and a number not listed has none.

use std::io;

/// Each error a socket, or a thread made to look a name up on, is refused with.
/// `EIO` isn't one: it stands for an error with no number of its own
/// ([`errno`](super::connect::errno)).
const ERRNOS: &[(i32, &str)] = &[
    (libc::EACCES, "EACCES"),
    (libc::EADDRINUSE, "EADDRINUSE"),
    (libc::EADDRNOTAVAIL, "EADDRNOTAVAIL"),
    (libc::EAFNOSUPPORT, "EAFNOSUPPORT"),
    (libc::EAGAIN, "EAGAIN"),
    (libc::ECONNABORTED, "ECONNABORTED"),
    (libc::ECONNREFUSED, "ECONNREFUSED"),
    (libc::ECONNRESET, "ECONNRESET"),
    (libc::EHOSTDOWN, "EHOSTDOWN"),
    (libc::EHOSTUNREACH, "EHOSTUNREACH"),
    (libc::EINVAL, "EINVAL"),
    (libc::EMFILE, "EMFILE"),
    (libc::ENETDOWN, "ENETDOWN"),
    (libc::ENETRESET, "ENETRESET"),
    (libc::ENETUNREACH, "ENETUNREACH"),
    (libc::ENFILE, "ENFILE"),
    (libc::ENOBUFS, "ENOBUFS"),
    (libc::ENOMEM, "ENOMEM"),
    (libc::ENOPROTOOPT, "ENOPROTOOPT"),
    (libc::EPERM, "EPERM"),
    (libc::EPIPE, "EPIPE"),
    (libc::EPROTO, "EPROTO"),
    (libc::ETIMEDOUT, TIMED_OUT),
];

/// Each of `getaddrinfo`'s own errors that has a code, the first two of a name
/// with no address, which Node tells apart no more than this does.
pub const LOOKUPS: &[(i32, &str)] = &[
    (libc::EAI_NONAME, "ENOTFOUND"),
    (libc::EAI_NODATA, "ENOTFOUND"),
    (libc::EAI_AGAIN, "EAI_AGAIN"),
    (libc::EAI_FAIL, "EAI_FAIL"),
];

/// The code of a time limit's end.
pub const TIMED_OUT: &str = "ETIMEDOUT";

fn named(names: &[(i32, &'static str)], number: i32) -> Option<&'static str> {
    let found = names.iter().find(|(listed, _)| *listed == number);
    found.map(|(_, name)| *name)
}

/// The code of the error numbered `errno`.
pub fn of_errno(errno: i32) -> Option<&'static str> {
    named(ERRNOS, errno)
}

/// The code of a lookup's error: `getaddrinfo`'s own, each a negative number, or
/// the system's.
pub fn of_lookup(number: i32) -> Option<&'static str> {
    named(LOOKUPS, number).or_else(|| of_errno(number))
}

/// The code of `error`, where a system call gave it.
pub fn of_io(error: &io::Error) -> Option<&'static str> {
    error.raw_os_error().and_then(of_errno)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_isn_t_listed_has_no_code() {
        assert_eq!(of_errno(libc::ECONNREFUSED), Some("ECONNREFUSED"));
        assert_eq!(of_lookup(libc::EMFILE), Some("EMFILE"));
        assert_eq!(of_lookup(libc::EAI_NONAME), Some("ENOTFOUND"));
        for number in [0, libc::EIO, libc::EAI_NONAME, i32::MAX, i32::MIN] {
            assert_eq!(of_errno(number), None, "{number}");
        }
        assert_eq!(of_lookup(0), None);
        assert_eq!(of_lookup(i32::MIN), None);
        assert_eq!(of_io(&io::Error::other("ECONNRESET")), None);
    }
}
