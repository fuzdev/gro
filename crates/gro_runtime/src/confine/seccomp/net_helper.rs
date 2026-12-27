//! The network helper's allowlist: the calls it makes in its box, looking a
//! name up, connecting, and relaying.
//!
//! The list came from `strace` of the helper over the cases of `gro_cli`'s
//! `net_helper` test, on `x86_64` with glibc, with the calls that stand in for
//! those: another architecture's, the vDSO's fallbacks, an interrupted wait's,
//! and an IPv6 name server's. Any other fails with `ENOSYS`: every one that
//! runs a program, listens, takes a connection, signals a process, or changes a
//! file's mode, owner, or name among them.
//!
//! So does every call that could send a descriptor: `sendmsg`, and `sendmmsg`,
//! which glibc is told to do without (`host/net/helper.rs`). A descriptor is sent
//! only as a message's control data, which no call here takes, so none that code
//! in the helper makes reaches the run.
//!
//! Two that glibc tries come out refused, and it does without: a netlink socket
//! that lists the machine's addresses, and a unix one to a caching daemon.

use std::collections::BTreeMap;

use seccompiler::{BpfProgram, SeccompAction, SeccompFilter, SeccompRule};

use super::super::ConfineError;
use super::{
    KEPT_FCNTLS, KEPT_PRCTLS, SOCKET_TYPE_MASK, each_value, has, int, ioctl_request, is,
    kept_pairs, not_executable, rule, target_arch, threads,
};

/// The calls allowed whatever their arguments.
const ALLOWED: &[libc::c_long] = &[
    // memory and threads
    libc::SYS_brk,
    libc::SYS_madvise,
    libc::SYS_mremap,
    libc::SYS_munmap,
    libc::SYS_futex,
    libc::SYS_rseq,
    libc::SYS_set_robust_list,
    libc::SYS_sched_getaffinity,
    libc::SYS_sched_yield,
    libc::SYS_sigaltstack,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_restart_syscall,
    libc::SYS_gettid,
    libc::SYS_exit,
    libc::SYS_exit_group,
    // time and randomness
    libc::SYS_clock_gettime,
    libc::SYS_gettimeofday,
    libc::SYS_getrandom,
    // reading files, which Landlock gates
    libc::SYS_openat,
    libc::SYS_read,
    libc::SYS_lseek,
    libc::SYS_fstat,
    libc::SYS_newfstatat,
    libc::SYS_close,
    libc::SYS_uname,
    // the event loop
    libc::SYS_epoll_create1,
    libc::SYS_epoll_ctl,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_epoll_wait,
    libc::SYS_epoll_pwait,
    libc::SYS_eventfd2,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_poll,
    libc::SYS_ppoll,
    libc::SYS_write,
    libc::SYS_writev,
    // sockets, but no `bind`, `listen`, or `accept`
    libc::SYS_connect,
    libc::SYS_recvfrom,
    libc::SYS_recvmsg,
    libc::SYS_shutdown,
    libc::SYS_getsockname,
    libc::SYS_getpeername,
];

/// The options `setsockopt` may set, by level and name: what tokio sets on a
/// connection, and glibc on a name server's socket.
///
/// Every other is refused, one that loads a filter's program into the kernel
/// among them, and `TCP_FASTOPEN_CONNECT`.
const SOCKET_OPTIONS_SET: [[libc::c_int; 2]; 3] = [
    [libc::SOL_TCP, libc::TCP_NODELAY],
    [libc::SOL_IP, libc::IP_RECVERR],
    [libc::SOL_IPV6, libc::IPV6_RECVERR],
];

/// The `SOL_SOCKET` options `getsockopt` may read: whether a connection was made,
/// and what a descriptor the run sent is.
const SOCKET_OPTIONS_READ: [libc::c_int; 4] = [
    libc::SO_ERROR,
    libc::SO_DOMAIN,
    libc::SO_TYPE,
    libc::SO_ACCEPTCONN,
];

/// The requests `ioctl` may make: tokio's, and the number of a network interface
/// by its name, which glibc asks for a link-local name server's (`fe80::1%eth0`).
const REQUESTS: [libc::Ioctl; 3] = [libc::FIONBIO, libc::FIONREAD, libc::SIOCGIFINDEX];

/// The filter: [`ALLOWED`], and by their arguments an internet TCP or UDP
/// socket, a unix stream pair, a thread, a send that doesn't connect, a few
/// options and requests, and a mapping that isn't executable.
pub(in crate::confine) fn filter() -> Result<BpfProgram, ConfineError> {
    let mut sockets = Vec::new();
    for domain in [libc::AF_INET, libc::AF_INET6] {
        for (kind, protocol) in [
            (libc::SOCK_STREAM, libc::IPPROTO_TCP),
            (libc::SOCK_DGRAM, libc::IPPROTO_UDP),
        ] {
            // the type's default protocol, or it named
            for protocol in [0, protocol] {
                sockets.push(rule(vec![
                    is(0, int(domain))?,
                    has(1, SOCKET_TYPE_MASK, int(kind))?,
                    is(2, int(protocol))?,
                ])?);
            }
        }
    }
    let options_set = SOCKET_OPTIONS_SET
        .iter()
        .map(|[level, name]| rule(vec![is(1, int(*level))?, is(2, int(*name))?]))
        .collect::<Result<Vec<_>, _>>()?;
    let options_read = SOCKET_OPTIONS_READ
        .iter()
        .map(|name| rule(vec![is(1, int(libc::SOL_SOCKET))?, is(2, int(*name))?]))
        .collect::<Result<Vec<_>, _>>()?;
    // a send with `MSG_FASTOPEN` connects a TCP socket as it goes, apart from
    // `connect`, so it's refused here, whether or not the kernel asks Landlock's
    // rule on connecting of it
    let sends = vec![rule(vec![has(3, int(libc::MSG_FASTOPEN), 0)?])?];
    let rules: BTreeMap<i64, Vec<SeccompRule>> = ALLOWED
        .iter()
        .map(|call| (*call, Vec::new()))
        .chain([
            (libc::SYS_socket, sockets),
            // tokio's, for its own signals
            (libc::SYS_socketpair, kept_pairs()?),
            (libc::SYS_sendto, sends),
            (libc::SYS_setsockopt, options_set),
            (libc::SYS_getsockopt, options_read),
            (libc::SYS_clone, threads()?),
            (libc::SYS_mmap, not_executable()?),
            (libc::SYS_mprotect, not_executable()?),
            (libc::SYS_prctl, each_value(0, &KEPT_PRCTLS.map(int))?),
            (libc::SYS_fcntl, each_value(1, &KEPT_FCNTLS.map(int))?),
            (
                libc::SYS_ioctl,
                each_value(1, &REQUESTS.map(ioctl_request))?,
            ),
        ])
        .collect();
    SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::ENOSYS.unsigned_abs()),
        SeccompAction::Allow,
        target_arch()?,
    )
    .and_then(BpfProgram::try_from)
    .map_err(ConfineError::SeccompFilter)
}
