//! Resource limits: the data segment, hard limits, and open files.

use std::io;

use crate::context;

/// Caps the process's data segment, `RLIMIT_DATA`, at `bytes`, and returns
/// the cap set.
///
/// A limit already lower, soft or hard, stands, and the cap is set soft and
/// hard alike, so nothing in the process can raise it again (raising a hard
/// limit takes `CAP_SYS_RESOURCE`).
///
/// Since Linux 4.7 the limit counts the process's private writable
/// mappings: what `malloc` and anonymous `mmap` take, thread stacks
/// included, but not a reservation made without write access until it's
/// made writable, nor a file's mapped code. A mapping, or a growth of one,
/// that would pass it fails with `ENOMEM`, so `malloc` returns null.
///
/// It touches no memory of the process's and holds no lock, so it's safe on
/// any thread; it governs every thread, the ones started after included.
///
/// # Errors
///
/// Returns the error of `getrlimit` or `setrlimit`, the limit unchanged.
#[expect(
    unsafe_code,
    reason = "std has no `getrlimit` or `setrlimit`, and a libc call is `unsafe`"
)]
pub fn limit_data(bytes: u64) -> io::Result<u64> {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` writes only to the pointer, to a live local of the
    // type it expects
    if unsafe { libc::getrlimit(libc::RLIMIT_DATA, &raw mut current) } != 0 {
        return Err(context(
            "getrlimit(RLIMIT_DATA) failed",
            &io::Error::last_os_error(),
        ));
    }
    // a limit the parent set lower stands, the soft one included (it's never
    // above the hard one); `RLIM_INFINITY` is the largest value, so it never
    // wins
    let cap = bytes.min(current.rlim_cur);
    let limit = libc::rlimit {
        rlim_cur: cap,
        rlim_max: cap,
    };
    // SAFETY: `setrlimit` reads only the pointer, to a live local of the
    // type it expects, and changes no memory of the process's
    if unsafe { libc::setrlimit(libc::RLIMIT_DATA, &raw const limit) } != 0 {
        return Err(context(
            "setrlimit(RLIMIT_DATA) failed",
            &io::Error::last_os_error(),
        ));
    }
    Ok(cap)
}

/// A resource whose use the kernel limits per process (`RLIMIT_*`): the
/// ones the process reads or lowers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    /// The largest core dump written, in bytes (`RLIMIT_CORE`).
    Core,
    /// The data segment, in bytes (`RLIMIT_DATA`), which [`limit_data`]
    /// caps.
    Data,
}

/// The type `getrlimit` and `setrlimit` take a resource as, by C library.
#[cfg(target_env = "gnu")]
type RawResource = libc::__rlimit_resource_t;
/// The type `getrlimit` and `setrlimit` take a resource as, by C library.
#[cfg(not(target_env = "gnu"))]
type RawResource = libc::c_int;

impl Resource {
    /// The kernel's number for it.
    const fn raw(self) -> RawResource {
        match self {
            Self::Core => libc::RLIMIT_CORE,
            Self::Data => libc::RLIMIT_DATA,
        }
    }
}

/// A resource's soft and hard limits, `u64::MAX` for unlimited
/// (`RLIM_INFINITY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimit {
    /// The limit the kernel holds the process to, which the process may
    /// raise as far as the hard one.
    pub soft: u64,
    /// The ceiling of the soft limit, which only a process holding
    /// `CAP_SYS_RESOURCE` in the initial user namespace may raise.
    pub hard: u64,
}

/// Lowers the process's hard limit on `resource` to `hard`, and the soft
/// limit with it where it's higher, and returns the limits set.
///
/// It never raises either: a hard limit already lower stands, as does a
/// soft one. Once lowered, nothing in the process can raise the hard limit
/// again without `CAP_SYS_RESOURCE` in the initial user namespace (holding
/// every capability in a user namespace of its own doesn't do), and every
/// process it starts after inherits it. It sets the process's own limits (`setrlimit`), never
/// another's.
///
/// It touches no memory of the process's and holds no lock, so it's safe on
/// any thread; it governs every thread.
///
/// # Errors
///
/// Returns the error of `getrlimit` or `setrlimit`, the limits unchanged.
#[expect(
    unsafe_code,
    reason = "std has no `setrlimit`, and a libc call is `unsafe`"
)]
pub fn lower_hard_limit(resource: Resource, hard: u64) -> io::Result<ResourceLimit> {
    let current = resource_limit(resource)?;
    let hard = hard.min(current.hard);
    let lowered = ResourceLimit {
        soft: current.soft.min(hard),
        hard,
    };
    if lowered == current {
        return Ok(current);
    }
    let limit = libc::rlimit {
        rlim_cur: lowered.soft,
        rlim_max: lowered.hard,
    };
    // SAFETY: `setrlimit` reads only the pointer, to a live local of the
    // type it expects, and changes no memory of the process's
    if unsafe { libc::setrlimit(resource.raw(), &raw const limit) } != 0 {
        return Err(context(
            &format!("setrlimit({resource:?}) failed"),
            &io::Error::last_os_error(),
        ));
    }
    Ok(lowered)
}

/// The process's soft and hard limits on `resource`, from `getrlimit`.
///
/// # Errors
///
/// Returns the call's error.
#[expect(
    unsafe_code,
    reason = "std has no `getrlimit`, and a libc call is `unsafe`"
)]
pub fn resource_limit(resource: Resource) -> io::Result<ResourceLimit> {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` writes only to the pointer, to a live local of the
    // type it expects
    if unsafe { libc::getrlimit(resource.raw(), &raw mut current) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ResourceLimit {
        soft: current.rlim_cur,
        hard: current.rlim_max,
    })
}

/// Raises the soft limit on the process's open descriptors,
/// `RLIMIT_NOFILE`, to its hard limit, and returns the soft limit then; a
/// soft limit already at the hard one is left as it is.
///
/// Node raises it so as it starts, so a program that holds many children,
/// each with its pipes, or many files open, isn't refused at a soft limit
/// a shell set low (often 1024). A child started after inherits the raised
/// limit, as Node's does. Raising a soft limit to the hard one takes no
/// privilege, and Linux's hard limit is never unlimited for this resource.
///
/// It touches no memory of the process's and holds no lock, so it's safe on
/// any thread.
///
/// # Errors
///
/// Returns the error of `getrlimit` or `setrlimit`, the limit unchanged.
#[expect(
    unsafe_code,
    reason = "std has no `getrlimit` or `setrlimit`, and a libc call is `unsafe`"
)]
pub fn raise_open_files_limit() -> io::Result<u64> {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` writes only to the pointer, to a live local of the
    // type it expects
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut current) } != 0 {
        return Err(context(
            "getrlimit(RLIMIT_NOFILE) failed",
            &io::Error::last_os_error(),
        ));
    }
    if current.rlim_cur >= current.rlim_max {
        return Ok(current.rlim_cur);
    }
    let raised = libc::rlimit {
        rlim_cur: current.rlim_max,
        rlim_max: current.rlim_max,
    };
    // SAFETY: `setrlimit` reads only the pointer, to a live local of the
    // type it expects, and changes no memory of the process's
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const raised) } != 0 {
        return Err(context(
            "setrlimit(RLIMIT_NOFILE) failed",
            &io::Error::last_os_error(),
        ));
    }
    Ok(raised.rlim_cur)
}
