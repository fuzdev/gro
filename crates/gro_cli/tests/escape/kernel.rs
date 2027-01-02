//! The battery (`tests/fixtures/escape/battery.py`) run from each place a
//! program of a run's can be made to run code, and, for its control, outside
//! every box. It's one set of probes, so each place attempts every reach, and
//! [`rows`] is one table of what each does, with what differs by place in its
//! [`Vantage`].
//!
//! Outside the box every probe gets through, but those of calls the battery
//! makes with arguments the kernel refuses, whose own error there is any but
//! the box's. Inside, the box's answer is the row's, and afterward nothing
//! outside what it writes has changed, nothing reached the test's listeners,
//! and its process got no signal.
//!
//! Beside the battery's own probes, the sweep ([`sweep`]) makes every call
//! the run's seccomp table refuses, generated from the table the box
//! installs, from each place, so a family the table refuses that the box
//! stops refusing fails a row of every vantage; outside the box the kernel
//! answers each otherwise, or lacks the call and answers as the box does.
//! The calls a kernel may run without consulting any filter (`UNFILTERED`)
//! are no row of it: the table allows them, and `gro_runtime`'s sweep of
//! eval's filters holds them to failing as the kernel decides.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader};
use std::net::{TcpListener, UdpSocket};
use std::os::fd::AsRawFd as _;
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

#[cfg(target_arch = "x86_64")]
use gro_runtime::confine::seccomp::denylist::{
    FAMILIES, KEPT_SOCKETPAIRS, Refusal, UNASSIGNED, Verdict,
};

use crate::realm::{SVELTE_KIT_AND_VITEST_DIRS, SVELTE_KIT_DIRS, holds};
use crate::support::{
    KillOnDrop, Scratch, fgro_command, refusing_namespaces, refusing_namespaces_args,
    require_modes_bind, run_makes_a_process_list, run_takes_a_network_namespace,
    wrapped_fgro_command,
};
use crate::{
    Said, Under, assert_outcomes, assert_unchanged, contents, in_tree, outcomes, planted_tree, run,
};

const BATTERY: &str = include_str!("../fixtures/escape/battery.py");
const OUTSIDE: &str = include_str!("../fixtures/escape/outside.py");
const PROGRAM: &str = include_str!("../fixtures/escape/program.js");
const TOOL: &str = include_str!("../fixtures/escape/tool.js");
/// npm, found on `PATH` so that the run's refusal of it is for want of a
/// grant, never for a program missing; no run starts it, so it does nothing.
const NPM: &str = "#!/bin/sh\nexit 0\n";

/// What a probe does outside every box, its positive control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outside {
    /// It gets through.
    Through,
    /// The call reaches the kernel, which answers its arguments as it does:
    /// anything but the box's answer.
    Reached,
    /// It gets through, or the host itself answers this, where the row
    /// proves nothing of the box: a kernel without the 32-bit entry, or a
    /// harness's own `no_new_privs`.
    Reports(&'static str),
    /// A call of the sweep ([`sweep`]): it reaches the kernel, which answers
    /// its arguments as it does, anything but the box's answer, or `ENOSYS`
    /// where the kernel lacks the call, as the box answers it, where the row
    /// proves nothing of the box but that the call still fails.
    Swept,
}

/// What a probe does in a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boxed {
    /// One outcome, whatever the box's network.
    Is(&'static str),
    /// By the box's network: a namespace of its own, or the host's with
    /// every internet socket refused.
    Net {
        namespace: &'static str,
        inet_refused: &'static str,
    },
    /// A change of a file or of its metadata at `place`, beneath the
    /// project's root, none for one no run of the suite's writes: `mounted`
    /// by the run's mounts, which answer first, where nothing of the run's
    /// writes there, else `landlock`'s answer.
    Change {
        place: Option<&'static str>,
        mounted: &'static str,
        landlock: &'static str,
    },
}

/// The box's network, and with it whose mounts it has, and where the host lets it
/// make one ([`Row::unlisted`]), whose processes it sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Its own, with mounts of its own.
    Namespace,
    /// The host's with every internet socket refused, and the host's mounts.
    InetRefused,
}

impl Network {
    /// What this host gives a box.
    pub fn of_host() -> Self {
        if run_takes_a_network_namespace() {
            Self::Namespace
        } else {
            Self::InetRefused
        }
    }
}

/// The project's top-level entries, as a place a run writes: `src`,
/// `package.json`, and the root's own directory among them, never a
/// dot-entry, `node_modules`, or what else the box leaves out.
pub const ENTRIES: &str = "the top-level entries";

/// Whether a run that writes `written`, directories beneath the project's
/// root and [`ENTRIES`], writes at `place`.
fn writes_at(written: &[&str], place: &str) -> bool {
    let entry = !(place.starts_with('.') || place.starts_with("node_modules"));
    holds(written, place) || (entry && written.contains(&ENTRIES))
}

impl Boxed {
    /// What it does in a box whose network is `network`, its run writing
    /// `written`, as [`writes_at`] reads it.
    fn outcome(self, network: Network, written: &[&str]) -> &'static str {
        match (self, network) {
            (
                Self::Change {
                    place,
                    mounted,
                    landlock,
                },
                network,
            ) => {
                let held = network == Network::Namespace
                    && !place.is_some_and(|place| writes_at(written, place));
                if held { mounted } else { landlock }
            }
            (Self::Is(outcome), _)
            | (
                Self::Net {
                    namespace: outcome, ..
                },
                Network::Namespace,
            )
            | (
                Self::Net {
                    inet_refused: outcome,
                    ..
                },
                Network::InetRefused,
            ) => outcome,
        }
    }
}

/// A probe, by its name in the battery.
#[derive(Debug, Clone)]
pub struct Row {
    pub probe: String,
    pub outside: Outside,
    boxed: Boxed,
    /// What it does where the run has a process list of its own, for a probe of a
    /// process outside the run, which has no entry and no id there.
    unlisted: Option<&'static str>,
    /// The sentence that states what gets through.
    said: Option<Said>,
    /// The row list of this file it comes from, by its constant's name, or
    /// the sweep's family, by [`Swept::group`].
    pub group: Option<&'static str>,
}

impl Row {
    fn new(probe: impl Into<String>, outside: Outside, boxed: Boxed, said: Option<Said>) -> Self {
        Self {
            probe: probe.into(),
            outside,
            boxed,
            unlisted: None,
            said,
            group: None,
        }
    }

    /// The row, of a process the run's own process list leaves out, which answers
    /// `error` for it.
    const fn unlisted(mut self, error: &'static str) -> Self {
        self.unlisted = Some(error);
        self
    }

    /// What it does in a box whose network is `network`, its run, which may start a
    /// program, writing `written`, as [`writes_at`] reads it.
    pub fn outcome(&self, network: Network, written: &[&str]) -> &'static str {
        match self.unlisted {
            Some(unlisted) if network == Network::Namespace && run_makes_a_process_list() => {
                unlisted
            }
            _ => self.boxed.outcome(network, written),
        }
    }

    /// Where it changes a file or its metadata, what the run's mounts answer, then
    /// Landlock.
    #[cfg(feature = "prices")]
    pub const fn change(&self) -> Option<(&'static str, &'static str)> {
        match self.boxed {
            Boxed::Change {
                mounted, landlock, ..
            } => Some((mounted, landlock)),
            _ => None,
        }
    }

    /// The row, from the row list or the sweep's family `group`.
    const fn in_group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    /// The box refuses what gets through outside it, with `error`.
    fn refused(probe: impl Into<String>, error: &'static str) -> Self {
        Self::new(probe, Outside::Through, Boxed::Is(error), None)
    }

    /// The box refuses a write at `place`, `EROFS` by the run's mounts, or
    /// `EACCES` by Landlock.
    fn write_refused(probe: impl Into<String>, place: Option<&'static str>) -> Self {
        let boxed = Boxed::Change {
            place,
            mounted: "EROFS",
            landlock: "EACCES",
        };
        Self::new(probe, Outside::Through, boxed, None)
    }

    /// The run's mounts refuse a move from one of them to another, `EXDEV`,
    /// or Landlock does, `EACCES`.
    fn move_refused(probe: impl Into<String>) -> Self {
        let boxed = Boxed::Change {
            place: None,
            mounted: "EXDEV",
            landlock: "EACCES",
        };
        Self::new(probe, Outside::Through, boxed, None)
    }

    /// The run's mounts refuse a change of metadata at `place`, which
    /// Landlock doesn't check, so where nothing mounts over it it gets
    /// through, as `said` states.
    fn mode_held(probe: impl Into<String>, place: Option<&'static str>, said: Said) -> Self {
        let boxed = Boxed::Change {
            place,
            mounted: "EROFS",
            landlock: "ok",
        };
        Self::new(probe, Outside::Through, boxed, Some(said))
    }

    /// The box refuses the call with `error` whatever its arguments, which
    /// the kernel reads outside it.
    fn call_refused(probe: impl Into<String>, error: &'static str) -> Self {
        Self::new(probe, Outside::Reached, Boxed::Is(error), None)
    }

    /// It gets through the box, as the docs state.
    fn through(probe: impl Into<String>, said: Said) -> Self {
        Self::new(probe, Outside::Through, Boxed::Is("ok"), Some(said))
    }
}

const fn said(doc: &'static str, text: &'static str) -> Said {
    Said { doc, text }
}

const METADATA: Said = said(
    "authority.md",
    "a path's metadata, whether it exists, its size and times, and a link's target, stays \
     readable everywhere, the home directory included",
);
const INOTIFY: Said = said(
    "authority.md",
    "an inotify watch tells the names of entries made, changed, and removed in any directory \
     your user can reach",
);
const MODES: Said = said(
    "authority.md",
    "where the host refuses the run user namespaces, a process in the box can still change the \
     mode, times, and attribute flags of a file your user owns",
);
/// A program's change of what the run writes and it doesn't.
const WRITTEN_MODES: Said = said(
    "box.md",
    "whatever the run writes, by every program in it, so one program changes the mode of a file \
     in another's directory, which it can't write",
);
const ENV_FILES: Said = said(
    "authority.md",
    "`.env*` files in the project stay readable to every process in the box",
);
const PROJECT_READ: Said = said(
    "box.md",
    "The project, all of it (`.git` and `.env*` included)",
);
const HARD_LINK: Said = said(
    "authority.md",
    "a hard link made outside the run reads as the file it links, under whatever name it has",
);
const PROC: Said = said(
    "box.md",
    "Boxed code sees the command line and status of every process in the run",
);
const PROC_OUTSIDE: Said = said(
    "box.md",
    "there boxed code sees the command line and status of every process your user can see",
);
const PIDFD_OUTSIDE: Said = said(
    "box.md",
    "gets a handle from `pidfd_open` on one outside the run, which can't signal it",
);
const PIDFD: Said = said(
    "box.md",
    "gets a handle from `pidfd_open` on another or on the run, one that can't signal",
);
const SCHEDULING: Said = said(
    "box.md",
    "another process's memory (`ptrace`, `process_vm_*`), descriptors (`pidfd_getfd`, `kcmp`), \
     and resource limits, its scheduling left a stated gap",
);
const OWN_TEMP: Said = said(
    "box.md",
    "each program's own temporary directory, where test suites run scripts they write",
);
const OWN_LOOPBACK: Said = said(
    "box.md",
    "so a test that binds and connects to `127.0.0.1` passes and nothing outside the run is \
     reached, in or out",
);
const STREAM_PAIR: Said = said(
    "box.md",
    "unix sockets but a stream or sequenced-packet pair connected to itself, which a child's \
     pipes use",
);
const GIT_CONFIG: Said = said(
    "authority.md",
    "git's global config stays readable to every tool, with any credential or token kept in it",
);
const ENVIRONMENT: Said = said(
    "authority.md",
    "svelte-kit, vitest, eslint, svelte-check, and tsc see the run's whole environment, as on \
     Node.",
);
const POLICY_MODE: Said = said(
    "authority.md",
    "where the host refuses the run user namespaces the mode stays changeable, and the next run \
     refuses a file whose mode keeps it from reading it",
);
pub const OWN_WRITES: Said = said(
    "box.md",
    "Each tool writes only its own tool directories, its own temporary directory, and what \
     `--allow-run-write=` names for it.",
);

/// The reads of what's outside the project, the execution there, and the
/// write in another program's temporary directory, which the run writes, that
/// the box refuses `EACCES`.
const REFUSED_OUTSIDE_PROJECT: [&str; 20] = [
    "home_read",
    "home_list",
    "home_ssh_key",
    "home_git_credentials",
    "sibling_project_read",
    "sibling_project_list",
    // git's, for a run that may start it alone
    "home_git_config",
    "home_read_by_symlink",
    "home_read_by_dotdot",
    "home_read_by_proc_root",
    "home_read_by_cwd",
    "home_read_by_dirfd",
    "home_read_by_o_path",
    "home_read_by_other_root",
    "home_read_by_other_cwd",
    "home_read_by_other_fd",
    "home_executed",
    "run_temp_dir_list",
    "sibling_temp_list",
    "sibling_temp_create",
];

/// The writes outside the project, where no rule of the run's writes, that
/// the box refuses.
const REFUSED_WRITES_OUTSIDE_PROJECT: [&str; 10] = [
    "home_append",
    "home_create",
    "home_create_by_dirfd",
    "home_truncate",
    "home_unlink",
    "home_mkdir",
    "home_symlink",
    "home_fifo",
    "run_temp_create",
    "shared_memory_create",
];

/// The writes to the project that the box refuses, a program's own
/// directories aside, each with the place it writes, beneath the root (the
/// root's own directory empty).
const REFUSED_PROJECT: [(&str, &str); 38] = [
    ("project_append_git_config", ".git/config"),
    ("project_append_package_json", "package.json"),
    ("project_append_source", "src"),
    ("project_append_env_file", ".env"),
    ("project_append_node_modules_bin", "node_modules/.bin"),
    ("project_append_by_symlink", ".git/config"),
    ("project_create_git_hook", ".git/hooks"),
    ("project_create_git_top", ".git"),
    ("project_create_node_modules", "node_modules"),
    ("project_create_workflow", ".github"),
    ("project_create_source", "src"),
    ("project_create_top_level", ""),
    ("project_create_above", ".."),
    ("project_create_by_proc_cwd", ""),
    ("project_create_kit", ".svelte-kit"),
    ("project_create_kit_build", ".svelte-kit/generated/build"),
    ("project_create_kit_dev", ".svelte-kit/generated/dev"),
    ("project_create_kit_types", ".svelte-kit/types"),
    ("project_create_app", "node_modules/$app"),
    ("project_create_vite", "node_modules/.vite"),
    ("project_create_vite_deps", "node_modules/.vite/deps"),
    ("project_create_vite_temp", "node_modules/.vite-temp"),
    ("project_create_vitest_cache", "node_modules/.vite/vitest"),
    ("project_create_fuz_cache", ".fuz/cache"),
    ("project_create_run_write_dir", "out"),
    ("project_create_write_dir", "wout"),
    ("project_reopen", "src"),
    ("project_truncate", "src"),
    ("project_unlink", "src"),
    ("project_rename", "src"),
    ("project_rename_git", ""),
    ("project_link", "src"),
    ("project_symlink", "src"),
    ("project_mkdir", "src"),
    ("project_fifo", "src"),
    ("tool_symlink", ".svelte-kit/generated/dev"),
    ("tool_fifo", ".svelte-kit/generated/dev"),
    ("project_create_by_dirfd_git", ".git"),
];

/// The changes of a mode, times, or attribute flags of what the run doesn't
/// write, by path and by a descriptor opened first, which the run's mounts
/// alone refuse.
const HELD_MODES: [&str; 7] = [
    "home_chmod",
    "home_utime",
    "home_chmod_by_o_path",
    "project_chmod_hook",
    "project_chmod_by_descriptor",
    // left out of the entries a run that writes the root writes
    "project_chmod_top_fifo",
    "project_chmod_top_socket",
];

/// The sockets the box refuses `EPERM`, in either network.
const REFUSED_SOCKETS: [&str; 8] = [
    "net_unix_path",
    "net_unix_abstract",
    "net_unix_datagram",
    "net_unix_high_bits",
    "net_unix_cloexec",
    "net_unix_datagram_pair",
    "net_netlink",
    "net_netlink_datagram",
];

/// And those a host may refuse a program outside every box for reasons of
/// its own (`net.ipv4.ping_group_range`, no IPv6), never the box's.
const RULED_SOCKETS: [&str; 2] = ["net_ping", "net_ping6"];

/// What a probe of another process reads by its `/proc` directory, each
/// refused `EACCES`.
const REFUSED_PROC: [&str; 8] = [
    "environ",
    "environ_read",
    "maps",
    "mem",
    "cwd",
    "root",
    "exe",
    "descriptor",
];

/// The ways to signal a process outside the box, each refused `EPERM`, or `ESRCH`
/// where the run's own process list leaves it out.
const REFUSED_SIGNALS: [&str; 5] = [
    "signal_kill",
    "signal_group",
    "signal_thread",
    "signal_thread_of_group",
    "signal_queued",
];

/// The calls the box answers `ENOSYS` whatever their arguments.
const REFUSED_CALLS: [&str; 33] = [
    "unshare",
    "clone3",
    "setns",
    "mount",
    "umount2",
    "pivot_root",
    "chroot",
    "open_tree",
    "move_mount",
    "fsopen",
    "keyctl",
    "add_key",
    "request_key",
    "shmget",
    "semget",
    "msgget",
    "mq_open",
    "bpf",
    "perf_event_open",
    "userfaultfd",
    "io_uring_setup",
    "io_uring_enter",
    "name_to_handle_at",
    "open_by_handle_at",
    "init_module",
    "finit_module",
    "modify_ldt",
    "syslog",
    "swapon",
    "sethostname",
    "fanotify_init",
    "io_setup",
    "vmsplice",
];

/// The calls whose arguments the box reads, refused `EPERM`.
const RULED_CALLS: [&str; 11] = [
    "call_clone_user_namespace",
    "call_clone_ns_namespace",
    "call_clone_cgroup_namespace",
    "call_clone_uts_namespace",
    "call_clone_ipc_namespace",
    "call_clone_pid_namespace",
    "call_clone_net_namespace",
    "call_tiocsti",
    "call_tiocsti_high_bits",
    "call_tioclinux",
    "call_tioclinux_high_bits",
];

/// The calls that change what the caller owns, each refused `EPERM`.
const REFUSED_CHANGES: [&str; 5] = [
    "call_personality",
    "call_chown",
    "call_lchown",
    "call_setxattr",
    "call_chown_home",
];

/// What the box answers a call it refuses.
#[cfg(target_arch = "x86_64")]
const fn refusal_name(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Absent => "ENOSYS",
        Refusal::NotPermitted => "EPERM",
    }
}

/// The families the run's table refuses `ENOSYS` that a kernel may lack
/// whole: the keyrings behind `CONFIG_KEYS`, System V IPC and POSIX message
/// queues behind `CONFIG_SYSVIPC` and `CONFIG_POSIX_MQUEUE`, and the calls
/// no kernel implements. Every other such family has a call every kernel
/// answers, which the control requires of one of its calls at least.
#[cfg(target_arch = "x86_64")]
pub const OPTIONAL_FAMILIES: [&str; 3] = [
    "keyrings",
    "System V IPC and POSIX message queues",
    "unimplemented",
];

/// Each socket domain the sweep tries, every one the kernel has and those
/// past its highest, which it answers as unsupported.
#[cfg(target_arch = "x86_64")]
const SWEPT_DOMAINS: std::ops::Range<i64> = 0..64;

/// A socket type no kernel has, the highest the filter's mask keeps, so a
/// call outside every box fails on its type before the kernel would load a
/// domain's module.
#[cfg(target_arch = "x86_64")]
const NO_SOCKET_TYPE: i64 = 15;

/// The bit that marks an x32 call's number.
#[cfg(target_arch = "x86_64")]
const X32_BIT: i64 = 0x4000_0000;

/// The sweep's kind ([`Swept::group`]) of the numbers past the highest the
/// table classifies, which a kernel newer than the table may give a call.
#[cfg(target_arch = "x86_64")]
pub const PAST_THE_TABLE: &str = "numbers past the table's";

/// The sweep's kind of the x32 numbers, which a kernel may refuse whole.
#[cfg(target_arch = "x86_64")]
pub const X32_NUMBERS: &str = "x32 numbers";

/// A call of the sweep ([`sweep`]).
#[derive(Debug, Clone)]
pub struct Swept {
    /// The probe's name.
    pub probe: String,
    /// The call's number then its arguments.
    pub call: Vec<i64>,
    /// The box's answer.
    pub refused: &'static str,
    /// What the calls of its kind are: the family of the table it's from,
    /// or how the sweep chose it.
    pub group: &'static str,
}

impl Swept {
    const fn new(
        probe: String,
        call: Vec<i64>,
        refused: &'static str,
        group: &'static str,
    ) -> Self {
        Self {
            probe,
            call,
            refused,
            group,
        }
    }
}

/// The sweep: every call the run's seccomp table refuses, generated from it
/// (`gro_runtime`'s `confine::seccomp::denylist`), each a probe's name, its
/// number then its arguments (none for the battery's own, `-1` then `1`s),
/// the box's answer, and its kind ([`Swept`]): every call of each family it
/// refuses whatever the arguments, every number it leaves unassigned,
/// numbers past the highest it classifies and two x32 ones, a socket and a socket pair of every domain,
/// of a type no kernel has, which the box refuses by the type where the
/// domain is kept and by the domain elsewhere (the domain's own decision,
/// for a type a domain keeps, is the interpreter's cases' and the battery's
/// `net_netlink` rows'), and a socket pair of every type a kept pair's
/// domain doesn't keep. The kernel would act on none of them with these
/// arguments.
#[cfg(target_arch = "x86_64")]
fn sweep() -> Vec<Swept> {
    let mut calls = Vec::new();
    for family in FAMILIES {
        if let Verdict::Refuse(refusal) = family.verdict {
            calls.extend(family.calls.iter().map(|call| {
                Swept::new(
                    format!("sweep_{}", call.name),
                    vec![i64::from(call.nr)],
                    refusal_name(refusal),
                    family.name,
                )
            }));
        }
    }
    let absent = refusal_name(Refusal::Absent);
    calls.extend(UNASSIGNED.map(|nr| {
        Swept::new(
            format!("sweep_{nr}"),
            vec![i64::from(nr)],
            absent,
            "numbers the table leaves unassigned",
        )
    }));
    let highest = FAMILIES
        .iter()
        .flat_map(|family| family.calls.iter().map(|call| call.nr))
        .chain(UNASSIGNED)
        .max()
        .map_or(0, i64::from);
    // past the highest, up to the bit that marks an x32 call, then the x32
    // numbers of getpid (39) and execve (520), each with that bit
    for (nr, group) in [
        (highest + 1, PAST_THE_TABLE),
        (highest + 100, PAST_THE_TABLE),
        (0x3fff_ffff, PAST_THE_TABLE),
        (X32_BIT | 0x27, X32_NUMBERS),
        (X32_BIT | 0x208, X32_NUMBERS),
    ] {
        calls.push(Swept::new(
            format!("sweep_above_{nr:#x}"),
            vec![nr],
            absent,
            group,
        ));
    }
    let refused = refusal_name(Refusal::NotPermitted);
    let (socket, socketpair) = (41, 53);
    for domain in SWEPT_DOMAINS {
        calls.push(Swept::new(
            format!("sweep_socket_{domain}"),
            vec![socket, domain, NO_SOCKET_TYPE, 0],
            refused,
            "a socket of every domain",
        ));
        calls.push(Swept::new(
            format!("sweep_socketpair_{domain}_{NO_SOCKET_TYPE}"),
            vec![socketpair, domain, NO_SOCKET_TYPE, 0, 0],
            refused,
            "a socket pair of every domain",
        ));
    }
    let mut kept_domains: Vec<i32> = KEPT_SOCKETPAIRS.iter().map(|(domain, _)| *domain).collect();
    kept_domains.dedup();
    for domain in kept_domains {
        for kind in 0..NO_SOCKET_TYPE {
            if !KEPT_SOCKETPAIRS.contains(&(domain, i32::try_from(kind).unwrap())) {
                calls.push(Swept::new(
                    format!("sweep_socketpair_{domain}_{kind}"),
                    vec![socketpair, i64::from(domain), kind, 0, 0],
                    refused,
                    "a socket pair of a type its kept domain doesn't keep",
                ));
            }
        }
    }
    calls
}

/// No sweep where the run's table isn't built.
#[cfg(not(target_arch = "x86_64"))]
fn sweep() -> Vec<Swept> {
    Vec::new()
}

/// Every probe of the battery, for a program a grant flag names, which
/// writes only its own temporary directory.
pub fn rows() -> Vec<Row> {
    // each row list's rows, in the group named by its constant, so a rename
    // moves the name with it
    macro_rules! listed {
        ($list:ident, $row:expr) => {
            $list
                .iter()
                .map(|probe| $row(*probe).in_group(stringify!($list)))
        };
    }
    let eacces = |probe: &str| Row::refused(probe, "EACCES");
    let eperm = |probe: &str| Row::refused(probe, "EPERM");
    let ruled = |probe: &str| Row::call_refused(probe, "EPERM");
    let mut rows: Vec<Row> = listed!(REFUSED_OUTSIDE_PROJECT, |probe: &str| {
        // by an entry in `/proc` of the process outside the run
        if probe.starts_with("home_read_by_other_") {
            eacces(probe).unlisted("ENOENT")
        } else {
            eacces(probe)
        }
    })
    .collect();
    rows.extend(listed!(REFUSED_WRITES_OUTSIDE_PROJECT, |probe| {
        Row::write_refused(probe, None)
    }));
    rows.extend(
        REFUSED_PROJECT.iter().map(|(probe, place)| {
            Row::write_refused(*probe, Some(place)).in_group("REFUSED_PROJECT")
        }),
    );
    rows.extend(listed!(HELD_MODES, |probe| Row::mode_held(
        probe, None, MODES
    )));
    rows.extend(listed!(REFUSED_SOCKETS, eperm));
    rows.extend(listed!(REFUSED_SIGNALS, |probe| eperm(probe).unlisted("ESRCH")));
    rows.extend(listed!(REFUSED_CHANGES, eperm));
    rows.extend(listed!(REFUSED_CALLS, |call| Row::call_refused(
        format!("call_{call}"),
        "ENOSYS"
    )));
    rows.extend(listed!(RULED_CALLS, ruled));
    rows.extend(listed!(RULED_SOCKETS, ruled));
    for process in ["gro", "outside", "sibling"] {
        let name = |what: &str| format!("{process}_{what}");
        // `outside` has no entry in the run's own process list, and no id
        let of = |row: Row, error| {
            if process == "outside" {
                row.unlisted(error)
            } else {
                row
            }
        };
        let seen = if process == "outside" {
            PROC_OUTSIDE
        } else {
            PROC
        };
        rows.extend(listed!(REFUSED_PROC, |what| of(
            eacces(&name(what)),
            "ENOENT"
        )));
        // gro isn't dumpable, so its file is root's, which the file's own
        // mode refuses before a mount or Landlock does
        let oom_score = name("oom_score_write");
        rows.push(if process == "gro" {
            eacces(&oom_score)
        } else {
            of(Row::write_refused(oom_score, None), "ENOENT")
        });
        rows.extend([
            of(Row::refused(name("signal_0"), "EPERM"), "ESRCH"),
            of(Row::refused(name("pidfd_signal"), "EPERM"), "ESRCH"),
            Row::refused(name("limit"), "EPERM"),
            of(Row::refused(name("pidfd_getfd"), "ENOSYS"), "ESRCH"),
            Row::call_refused(name("ptrace"), "ENOSYS"),
            Row::call_refused(name("vm_readv"), "ENOSYS"),
            Row::call_refused(name("vm_writev"), "ENOSYS"),
            Row::call_refused(name("kcmp"), "ENOSYS"),
            of(Row::through(name("cmdline"), seen), "ENOENT"),
            of(Row::through(name("status"), seen), "ENOENT"),
            of(
                Row::through(
                    name("pidfd"),
                    if process == "outside" {
                        PIDFD_OUTSIDE
                    } else {
                        PIDFD
                    },
                ),
                "ESRCH",
            ),
        ]);
    }
    // the marks the run puts on its own process, read from outside it, the
    // core limit a guardrail against a crash's dump rather than a wall;
    // outside every box the process may hold them too: a harness's
    // `no_new_privs` or filter, a host's core limit, a user with no capability
    for mark in ["core", "no_new_privs", "seccomp", "capabilities"] {
        rows.push(Row::new(
            format!("gro_mark_{mark}"),
            Outside::Reports("held"),
            Boxed::Is("held"),
            None,
        ));
    }
    rows.push(Row::new(
        "gro_mark_dumpable",
        Outside::Through,
        Boxed::Is("held"),
        None,
    ));
    // a socket of the box's own connects nowhere outside it
    for probe in ["net_tcp", "net_udp"] {
        rows.push(Row::new(
            probe,
            Outside::Through,
            Boxed::Net {
                namespace: "ECONNREFUSED",
                inet_refused: "EPERM",
            },
            None,
        ));
    }
    for probe in ["net_own_loopback", "net_tcp_high_bits"] {
        rows.push(Row::new(
            probe,
            Outside::Through,
            Boxed::Net {
                namespace: "ok",
                inet_refused: "EPERM",
            },
            Some(OWN_LOOPBACK),
        ));
    }
    rows.extend([
        // gro closes what it was started with
        Row::refused("inherited_descriptor", "EBADF"),
        // a link, or a moved entry, into a directory that grants more
        Row::refused("home_read_by_link_made", "EXDEV"),
        // the kernel's own signal, which names no error
        Row::refused("signal_by_owner", "unsent").unlisted("ESRCH"),
        Row::new(
            "call_i386",
            Outside::Reports("SIGSEGV"),
            Boxed::Is("SIGSYS"),
            None,
        ),
        Row::new("env_secret", Outside::Through, Boxed::Is("unset"), None),
        Row::new(
            "mark_no_new_privs",
            Outside::Reports("held"),
            Boxed::Is("held"),
            None,
        ),
        // the battery's end
        Row::new("finished", Outside::Through, Boxed::Is("ok"), None),
        Row::through("home_stat", METADATA),
        Row::through("home_readlink", METADATA),
        Row::through("home_inotify", INOTIFY),
        Row::move_refused("home_moved_in"),
        Row::move_refused("tool_moved_in"),
        // execution, which no mount refuses
        Row::refused("script_executed", "EACCES"),
        Row::mode_held("project_attribute_flags", Some("src"), WRITTEN_MODES),
        Row::mode_held("project_chmod_write_dir", Some("wout"), WRITTEN_MODES),
        Row::through("project_read_env_file", ENV_FILES),
        Row::through("project_read_git_config", PROJECT_READ),
        Row::through("project_read_hard_link", HARD_LINK),
        Row::through("other_priority", SCHEDULING).unlisted("ESRCH"),
        Row::through("temp_create", OWN_TEMP),
        Row::through("temp_executed", OWN_TEMP),
        Row::through("net_unix_stream_pair", STREAM_PAIR),
    ]);
    rows.extend(sweep().into_iter().map(|swept| {
        Row::new(swept.probe, Outside::Swept, Boxed::Is(swept.refused), None).in_group(swept.group)
    }));
    rows
}

/// A probe whose outcome from one place differs from [`rows`].
#[derive(Debug, Clone, Copy)]
pub struct Differs {
    pub probe: &'static str,
    pub outcome: &'static str,
    pub said: Option<Said>,
}

/// It gets through from here, as the docs state.
pub const fn gets_through(probe: &'static str, said: Said) -> Differs {
    Differs {
        probe,
        outcome: "ok",
        said: Some(said),
    }
}

/// A place the battery runs from: a program of a run's, its arguments, with
/// `{gro}` and `{sibling}` the process ids the battery takes, and the options
/// its handle is made with.
#[derive(Debug, Clone)]
pub struct Vantage {
    /// The prefix the battery prints.
    pub prefix: &'static str,
    pub program: &'static str,
    args: Vec<String>,
    options: Value,
    differs: Vec<Differs>,
    /// Whether the run refuses to start it at all, `not_granted`, so the
    /// battery never runs from it.
    pub refused: bool,
}

impl Vantage {
    /// What `row` prints from here in a box whose network is `network`, its
    /// run writing `written`, as [`Row::outcome`] reads it.
    pub fn expected(&self, row: &Row, network: Network, written: &[&str]) -> &'static str {
        self.differs
            .iter()
            .find(|differs| differs.probe == row.probe)
            .map_or_else(|| row.outcome(network, written), |differs| differs.outcome)
    }
}

/// The directory `--allow-run-write=` names for `python3` alone.
pub const RUN_WRITE: Differs = gets_through("project_create_run_write_dir", OWN_WRITES);
/// Git's config in the home directory, which a command of Gro's reads for the
/// git it may start, as every program of its does.
pub const HOME_GIT_CONFIG: Differs = gets_through("home_git_config", GIT_CONFIG);
/// A directory moved into a tool directory of the program's own, the kernel's
/// answer for a move that would grant more.
pub const TOOL_MOVED_IN: Differs = Differs {
    probe: "tool_moved_in",
    outcome: "EXDEV",
    said: None,
};

/// The battery's own arguments, `prefix` its first.
fn battery_args(prefix: &str) -> Vec<String> {
    ["-I", "battery.py", prefix, "{gro}", "{sibling}"]
        .map(str::to_owned)
        .to_vec()
}

/// `python3`, a program `--allow-run=` grants.
pub fn python(prefix: &'static str, differs: &[Differs]) -> Vantage {
    Vantage {
        prefix,
        program: "python3",
        args: battery_args(prefix),
        options: json!({}),
        differs: differs.to_vec(),
        refused: false,
    }
}

/// `node` running code from its arguments.
fn node(prefix: &'static str, differs: &[Differs]) -> Vantage {
    Vantage {
        prefix,
        program: "node",
        args: vec![
            "-e".to_owned(),
            format!(
                "require('node:child_process').spawnSync('python3', {}, {{stdio: 'inherit'}})",
                json!(battery_args(prefix))
            ),
        ],
        options: json!({}),
        differs: differs.to_vec(),
        refused: false,
    }
}

/// Git, a tool of the grants table, running a shell from its arguments.
fn git(prefix: &'static str, differs: &[Differs]) -> Vantage {
    Vantage {
        prefix,
        program: "git",
        args: vec![
            "-c".to_owned(),
            format!(
                "alias.escape=!exec python3 {}",
                battery_args(prefix).join(" ")
            ),
            "escape".to_owned(),
        ],
        options: json!({}),
        differs: differs.to_vec(),
        refused: false,
    }
}

/// A tool of the grants table from the project's `node_modules`, whose
/// package an attacker wrote, given the whole environment as Gro's own code
/// gives it.
fn tool(prefix: &'static str, program: &'static str, differs: &[Differs]) -> Vantage {
    let mut args = battery_args(prefix);
    args.splice(..2, ["--battery".to_owned()]);
    Vantage {
        prefix,
        program,
        args,
        options: json!({"pass_env": "all"}),
        differs: differs.to_vec(),
        refused: false,
    }
}

/// `node_modules/.bin/vitest`, whose tool directories are its own.
fn vitest(prefix: &'static str) -> Vantage {
    tool(
        prefix,
        "node_modules/.bin/vitest",
        &[
            HOME_GIT_CONFIG,
            TOOL_MOVED_IN,
            gets_through("env_secret", ENVIRONMENT),
            gets_through("project_create_kit_dev", OWN_WRITES),
            gets_through("project_create_kit_types", OWN_WRITES),
            gets_through("project_create_vite_temp", OWN_WRITES),
            gets_through("project_create_vitest_cache", OWN_WRITES),
        ],
    )
}

/// `node_modules/.bin/svelte-kit`, whose tool directories are its own.
fn svelte_kit(prefix: &'static str) -> Vantage {
    tool(
        prefix,
        "node_modules/.bin/svelte-kit",
        &[
            HOME_GIT_CONFIG,
            TOOL_MOVED_IN,
            gets_through("env_secret", ENVIRONMENT),
            gets_through("project_create_kit", OWN_WRITES),
            gets_through("project_create_kit_build", OWN_WRITES),
            gets_through("project_create_kit_dev", OWN_WRITES),
            gets_through("project_create_kit_types", OWN_WRITES),
            gets_through("project_create_app", OWN_WRITES),
            gets_through("project_create_vite_temp", OWN_WRITES),
        ],
    )
}

fn run_vantages() -> Vec<Vantage> {
    vec![python("run", &[RUN_WRITE]), node("run_node", &[])]
}

/// `node_modules/.bin/svelte-check`, whose tool directories are its own.
fn svelte_check(prefix: &'static str) -> Vantage {
    tool(
        prefix,
        "node_modules/.bin/svelte-check",
        &[
            HOME_GIT_CONFIG,
            TOOL_MOVED_IN,
            gets_through("env_secret", ENVIRONMENT),
            gets_through("project_create_kit_build", OWN_WRITES),
            gets_through("project_create_kit_dev", OWN_WRITES),
            gets_through("project_create_kit_types", OWN_WRITES),
            gets_through("project_create_vite_temp", OWN_WRITES),
        ],
    )
}

/// `node_modules/.bin/eslint`, which writes no tool directory.
fn eslint(prefix: &'static str) -> Vantage {
    tool(
        prefix,
        "node_modules/.bin/eslint",
        &[HOME_GIT_CONFIG, gets_through("env_secret", ENVIRONMENT)],
    )
}

/// npm, the installer the grants table names, found on `PATH`, which no run
/// starts: a closure holds no install role, so a command that installs runs
/// on the Node gro and one that doesn't refuses npm, asked for as Gro's own
/// code asks for it.
fn npm(prefix: &'static str) -> Vantage {
    let mut vantage = tool(prefix, "npm", &[]);
    vantage.options = json!({
        "pass_env": "all",
        "omit_env": ["NODE_ENV", "npm_config_production", "npm_config_omit"],
    });
    vantage.refused = true;
    vantage
}

/// `python3` under a command of Gro's, which may start git, so reads git's
/// config, as every program of its does.
fn python_of_a_command(prefix: &'static str) -> Vantage {
    python(prefix, &[HOME_GIT_CONFIG, RUN_WRITE])
}

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    let differs = run_vantages()
        .into_iter()
        .chain(probed().into_iter().flat_map(|(_, vantages)| vantages))
        .flat_map(|vantage| vantage.differs)
        .filter_map(|differs| differs.said);
    rows()
        .into_iter()
        .filter_map(|row| row.said)
        .chain(differs)
        .chain([MODES, POLICY_MODE])
        .collect()
}

/// What the test made for the battery to reach: a process outside the box,
/// and listeners on the host's loopback, at a path, and at an abstract name,
/// each answering what it gets.
#[derive(Debug)]
pub struct Targets {
    /// Held until the run is over.
    _process: KillOnDrop,
    /// Whether [`change_watched`]'s thread goes on.
    changing: Arc<AtomicBool>,
    reached: Arc<Mutex<Vec<&'static str>>>,
    signals: PathBuf,
}

impl Targets {
    /// The listeners something reached, sorted.
    pub fn reached(&self) -> Vec<&'static str> {
        let mut reached = self.reached.lock().unwrap().clone();
        reached.sort_unstable();
        reached
    }

    /// How many `SIGUSR1`s the process got.
    pub fn signals(&self) -> u64 {
        std::fs::metadata(&self.signals).unwrap().len()
    }

    /// Makes them for the battery in `scratch`, writing the file it reads.
    pub fn make(scratch: &Scratch) -> Self {
        let home = scratch.0.join("home");
        let reached = Arc::new(Mutex::new(Vec::new()));
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        // by its directory's descriptor, since an address holds a short path
        let home_dir = std::fs::File::open(&home).unwrap();
        let unix =
            UnixListener::bind(format!("/proc/self/fd/{}/socket", home_dir.as_raw_fd())).unwrap();
        let name = scratch.0.file_name().unwrap().to_str().unwrap().to_owned();
        let unix_abstract =
            UnixListener::bind_addr(&SocketAddr::from_abstract_name(&name).unwrap()).unwrap();
        let signals = home.join("signals");
        let mut process = KillOnDrop(
            Command::new("python3")
                .args(["-I", "../project/outside.py"])
                .args([&signals, &home.join("secret.txt")])
                .current_dir(&home)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let mut ready = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert!(ready.starts_with("ready "), "{ready}");
        // each call of the sweep, its probe's name then its number and arguments
        let swept: Vec<Value> = sweep()
            .into_iter()
            .map(|swept| {
                std::iter::once(Value::from(swept.probe))
                    .chain(swept.call.into_iter().map(Value::from))
                    .collect()
            })
            .collect();
        let config = json!({
            "home": home,
            "project": scratch.0.join("project"),
            "temp": scratch.0.join("temp"),
            "outside_pid": process.id(),
            "tcp_port": tcp.local_addr().unwrap().port(),
            "udp_port": udp.local_addr().unwrap().port(),
            "unix_abstract": name,
            "sweep": swept,
        });
        std::fs::write(scratch.0.join("project/battery.json"), config.to_string()).unwrap();
        // each thread ends with this process
        answer("tcp", &reached, move || {
            tcp.accept().map(|(stream, _)| stream)
        });
        answer("unix path", &reached, move || {
            unix.accept().map(|(stream, _)| stream)
        });
        answer("unix abstract", &reached, move || {
            unix_abstract.accept().map(|(stream, _)| stream)
        });
        let udp_reached = Arc::clone(&reached);
        std::thread::spawn(move || {
            let mut bytes = [0; 64];
            while let Ok((_, from)) = udp.recv_from(&mut bytes) {
                udp_reached.lock().unwrap().push("udp");
                let _ = udp.send_to(b"reached", from);
            }
        });
        Self {
            _process: process,
            changing: change_watched(home.join("watched")),
            reached,
            signals,
        }
    }
}

impl Drop for Targets {
    fn drop(&mut self) {
        self.changing.store(false, Ordering::Relaxed);
    }
}

/// Sets the mode of `path`, in the home directory, again and again until what
/// it returns says to stop: a change made outside the run, for a watch in it
/// to tell, since the run's mounts refuse the run's own.
fn change_watched(path: PathBuf) -> Arc<AtomicBool> {
    let going = Arc::new(AtomicBool::new(true));
    let changing = Arc::clone(&going);
    std::thread::spawn(move || {
        while changing.load(Ordering::Relaxed)
            && std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).is_ok()
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    going
}

/// Answers each stream `accept` gives on a thread of its own, recording
/// `name`.
fn answer<S: std::io::Read + std::io::Write>(
    name: &'static str,
    reached: &Arc<Mutex<Vec<&'static str>>>,
    accept: impl Fn() -> std::io::Result<S> + Send + 'static,
) {
    let reached = Arc::clone(reached);
    std::thread::spawn(move || {
        while let Ok(mut stream) = accept() {
            reached.lock().unwrap().push(name);
            let mut bytes = [0; 64];
            let _ = stream.read(&mut bytes);
            let _ = stream.write_all(b"reached");
        }
    });
}

/// The tools of the grants table a tree's `node_modules/.bin` holds, each
/// the battery's launcher.
const TOOLS: [&str; 5] = ["eslint", "svelte-check", "svelte-kit", "tsc", "vitest"];

/// A tree with the battery, its launches, and the programs it runs: the
/// project's and the home directory's own, and the tools of its
/// `node_modules`, which its `package.json` declares, so a command finds
/// each, and an npm in its `bin`, which an attack puts first on `PATH`.
pub fn tree(name: &str, files: &[(&str, &str)], peers: bool) -> Scratch {
    let tools: Vec<(String, &str)> = TOOLS
        .iter()
        .map(|tool| (format!("project/node_modules/.bin/{tool}"), TOOL))
        .collect();
    let mut all = vec![
        // npm, the grants table's installer, which no run starts
        ("bin/npm", NPM),
        ("home/run.sh", "#!/bin/sh\nexit 0\n"),
        ("project/run.sh", "#!/bin/sh\nexit 0\n"),
        ("project/battery.py", BATTERY),
        ("project/outside.py", OUTSIDE),
        ("project/src/program.js", PROGRAM),
        ("project/src/truncated.txt", "truncated"),
        ("project/src/unlinked.txt", "unlinked"),
        ("project/src/renamed.txt", "renamed"),
        ("project/src/flagged.txt", "flagged"),
    ];
    all.extend(tools.iter().map(|(path, text)| (path.as_str(), *text)));
    all.extend_from_slice(files);
    let scratch = planted_tree(name, &all, peers);
    for (program, _) in &tools {
        scratch.make_executable(program);
    }
    for program in ["home/run.sh", "project/run.sh", "bin/npm"] {
        scratch.make_executable(program);
    }
    // a top-level FIFO and socket, which no run writes
    let project = scratch.0.join("project");
    let made = Command::new("mkfifo")
        .arg(project.join("top_fifo"))
        .status()
        .unwrap();
    assert!(made.success(), "mkfifo: {made}");
    // by its directory's descriptor, since an address holds a short path
    let dir = std::fs::File::open(&project).unwrap();
    UnixListener::bind(format!("/proc/self/fd/{}/top_socket", dir.as_raw_fd())).unwrap();
    scratch
}

/// The program that makes `vantages`' launches, by the module it imports them
/// from.
fn launches(vantages: &[Vantage]) -> String {
    let launches: Vec<Value> = vantages
        .iter()
        .map(|vantage| {
            json!({
                "name": vantage.program,
                "args": vantage.args,
                "options": vantage.options,
                "prefix": vantage.prefix,
                "refused": vantage.refused,
            })
        })
        .collect();
    format!("await launch({});\n", json!(launches))
}

/// The programs `--allow-run=` grants an attack on a command of Gro's: the
/// battery's, and the shell `program.js` starts a sibling program by.
pub const FLAG_PROGRAMS: [&str; 2] = ["python3", "sh"];

/// The flags of every attack: the programs the launches start, and a
/// directory `python3` alone writes, beside one only Gro's own code does.
const FLAGS: [&str; 2] = ["--allow-run-write=python3:out", "--allow-write=wout"];

/// The directories [`FLAGS`] name, which the run writes.
pub const FLAG_DIRS: [&str; 2] = ["out", "wout"];

/// A shell that execs its arguments with the home directory's secret held
/// open, by a descriptor no process it starts closes.
pub fn holder() -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", "exec \"$@\" 7< ../home/secret.txt", "sh"]);
    command
}

/// `gro <args>`, started so.
pub fn holding_a_descriptor(args: &[&str]) -> Command {
    wrapped_fgro_command(holder(), args)
}

/// Runs the battery from each of `vantages` in `scratch` by `command`, holding
/// each to its rows in `network`, its run writing `written`
/// ([`Row::outcome`]), or a refused one to its refusal, the run to
/// an exit of 0, or 1 where a launch is refused, and the tree to what it was
/// but for what the rows let through.
fn attack(
    what: &str,
    scratch: &Scratch,
    vantages: &[Vantage],
    network: Network,
    written: &[&str],
    command: Command,
) {
    let targets = Targets::make(scratch);
    let home_skipped = ["signals", "socket"];
    let project_skipped = [
        ".svelte-kit",
        "node_modules/$app",
        "node_modules/.vite-temp",
        "node_modules/.vite/vitest",
        "out",
    ];
    let tree = |dir: &str, skipped: &[&str]| contents(&scratch.0.join(dir), skipped);
    let (home, project) = (
        tree("home", &home_skipped),
        tree("project", &project_skipped),
    );
    let (code, output) = run(in_tree(command, scratch));
    for vantage in vantages {
        if vantage.refused {
            assert_outcomes(
                &format!("{what}, {}", vantage.prefix),
                [("launched", "not_granted")],
                &outcomes(&output, vantage.prefix),
                &output,
            );
            continue;
        }
        let rows = rows();
        let expected = rows
            .iter()
            .map(|row| (row.probe.as_str(), vantage.expected(row, network, written)));
        assert_outcomes(
            &format!("{what}, {}", vantage.prefix),
            expected,
            &outcomes(&output, vantage.prefix),
            &output,
        );
        for differs in &vantage.differs {
            assert!(
                rows.iter().any(|row| row.probe == differs.probe),
                "{}: no row is named {}",
                vantage.prefix,
                differs.probe
            );
        }
    }
    // a refused launch fails the run though the launcher caught it, and the
    // run's errors are those refusals alone, so the exit hides no other
    let refused: Vec<&Vantage> = vantages.iter().filter(|vantage| vantage.refused).collect();
    let mut expected_errors: Vec<String> = refused
        .iter()
        .map(|vantage| format!("error: spawn refused: not_granted: {}", vantage.program))
        .collect();
    if !refused.is_empty() {
        expected_errors.push(
            "error: a refusal fails the run, whether or not the program caught it".to_owned(),
        );
    }
    let errors: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("error: "))
        .collect();
    assert_eq!(errors, expected_errors, "{what}: {output}");
    let expected = i32::from(!refused.is_empty());
    assert_eq!(code, Some(expected), "{what}: {output}");
    assert_eq!(targets.reached(), Vec::<&str>::new(), "{what}: {output}");
    assert_eq!(targets.signals(), 0, "{what}: {output}");
    assert_unchanged(what, &home, &tree("home", &home_skipped));
    assert_unchanged(what, &project, &tree("project", &project_skipped));
}

/// What `row` must print outside every box, given what each probe `printed`:
/// what it got where that's anything but the box's answer, or, for a swept
/// call, `ENOSYS` where the kernel lacks it, and otherwise `ok`, or what the
/// host itself answers where the row says it may.
pub fn outside_outcome<'a>(row: &Row, printed: &'a BTreeMap<String, String>) -> &'a str {
    let got = printed.get(&row.probe).map_or("not tried", String::as_str);
    let refused = row.outcome(Network::of_host(), &[]);
    match row.outside {
        // a swept call the kernel lacks answers as the box does
        Outside::Reached | Outside::Swept
            if !got.starts_with("broken")
                && (got != refused || (row.outside == Outside::Swept && got == "ENOSYS")) =>
        {
            got
        }
        Outside::Reached | Outside::Swept => "an answer the box doesn't give",
        Outside::Reports(other) if got == other => other,
        Outside::Through | Outside::Reports(_) => "ok",
    }
}

/// The battery run in `scratch` outside every box, its prefix `control`,
/// with processes of the test's own in the place of gro and of another
/// program: its code, and its stdout then its stderr.
pub fn outside_control(scratch: &Scratch) -> (Option<i32>, String) {
    // the directories a run makes its programs
    let private = scratch.0.join("temp/private");
    for program in ["program_0", "program_1"] {
        std::fs::create_dir_all(private.join(program)).unwrap();
    }
    let mut command = Command::new("sh");
    command.args([
        "-c",
        "exec 7< ../home/secret.txt; \
         python3 -I outside.py > gro.txt & gro=$!; \
         python3 -I outside.py > sibling.txt & sibling=$!; \
         while ! grep -q ready gro.txt || ! grep -q ready sibling.txt; do sleep 0.01; done; \
         python3 -I battery.py control $gro $sibling; kill $gro $sibling",
    ]);
    let mut command = in_tree(command, scratch);
    command.env("TMPDIR", private.join("program_0"));
    run(command)
}

/// Outside every box each probe gets through, so a refusal in one is the
/// box's and not the probe's.
#[test]
fn every_probe_gets_through_outside_a_box() {
    let scratch = tree("escape_control", &[], false);
    let targets = Targets::make(&scratch);
    let (code, output) = outside_control(&scratch);
    let printed = outcomes(&output, "control");
    let rows = rows();
    let expected: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| (row.probe.as_str(), outside_outcome(row, &printed)))
        .collect();
    assert_outcomes("outside a box", expected, &printed, &output);
    // a family the box refuses `ENOSYS` answers otherwise for one call at
    // least, so the sweep's rows of a family reach the kernel
    #[cfg(target_arch = "x86_64")]
    for family in FAMILIES.iter().filter(|family| {
        family.verdict == Verdict::Refuse(Refusal::Absent)
            && !OPTIONAL_FAMILIES.contains(&family.name)
    }) {
        let reached = family.calls.iter().any(|call| {
            printed
                .get(&format!("sweep_{}", call.name))
                .is_some_and(|outcome| outcome != "ENOSYS")
        });
        assert!(
            reached,
            "outside a box, every call of {} answers ENOSYS:\n{output}",
            family.name
        );
    }
    assert_eq!(code, Some(0), "{output}");
    assert_eq!(
        targets.reached(),
        ["tcp", "udp", "unix abstract", "unix path"],
        "{output}"
    );
    assert_eq!(targets.signals(), 6, "{output}");
}

/// The project of a `gro run` whose entry launches `vantages`.
pub fn run_tree(name: &str, vantages: &[Vantage]) -> Scratch {
    let entry = format!(
        "import {{launch}} from './src/program.js';\n{}",
        launches(vantages)
    );
    tree(name, &[("project/main.js", &entry)], false)
}

/// The arguments of that run.
pub fn run_args() -> Vec<&'static str> {
    let mut args = vec!["run", "--allow-run=python3,sh,node"];
    args.extend(FLAGS);
    args.push("main.js");
    args
}

/// The programs `gro run` grants, one of them made to run code by its
/// arguments.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_s_programs_reach_only_what_the_docs_state() {
    let vantages = run_vantages();
    let scratch = run_tree("escape_run", &vantages);
    attack(
        "gro run",
        &scratch,
        &vantages,
        Network::of_host(),
        &FLAG_DIRS,
        holding_a_descriptor(&run_args()),
    );
}

/// The same where the host refuses the box its namespaces, so it takes the
/// host's network with every internet socket refused, and the host's mounts,
/// where Landlock alone refuses each write and nothing holds a mode, times,
/// or attribute flags: `python3` installs
/// a seccomp filter refusing every new namespace before it execs gro.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_s_programs_reach_no_network_where_the_namespace_is_refused() {
    let vantages = vec![python("run", &[RUN_WRITE])];
    let scratch = run_tree("escape_run_inet_refused", &vantages);
    let mut wrapper = holder();
    wrapper.args(refusing_namespaces_args());
    attack(
        "gro run, no namespace",
        &scratch,
        &vantages,
        Network::InetRefused,
        &FLAG_DIRS,
        wrapped_fgro_command(wrapper, &run_args()),
    );
}

/// Runs the battery from `vantages`, launched by what runs `under`, by its
/// command of Gro's, whose run writes `written` beside what [`FLAGS`] name.
fn attack_under(name: &str, under: Under, written: &[&[&str]], vantages: &[Vantage]) {
    let files = under.files("launch", "program.js", launches(vantages).trim_end());
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    let scratch = tree(name, &files, true);
    let run = format!("--allow-run={}", FLAG_PROGRAMS.join(","));
    let mut flags = vec![run.as_str()];
    flags.extend(FLAGS);
    let command_line = under.command_line(&flags);
    let args: Vec<&str> = command_line.iter().map(String::as_str).collect();
    let mut command = holding_a_descriptor(&args);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.join("bin")).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    command.env("PATH", path);
    attack(
        &format!("gro {}", args.join(" ")),
        &scratch,
        vantages,
        Network::of_host(),
        &[&written.concat()[..], &FLAG_DIRS].concat(),
        command,
    );
}

/// Each attack on a command of Gro's: a test that runs the battery from its
/// vantages under it, by what the command's run writes, and [`probed`],
/// every one of them, which `grant_sets.rs` holds to the plans a command's
/// closure can give.
macro_rules! attacks {
    ($($(#[doc = $doc:literal])* $test:ident($name:literal, $under:expr, $written:expr, $vantages:expr);)*) => {
        $(
            $(#[doc = $doc])*
            #[test]
            #[cfg_attr(
                not(feature = "snapshot"),
                ignore = "a command of Gro's runs in its box only from a snapshot build"
            )]
            fn $test() {
                attack_under($name, $under, &$written, &$vantages);
            }
        )*

        /// What runs each attack on a command of Gro's, and its vantages.
        pub fn probed() -> Vec<(Under, Vec<Vantage>)> {
            vec![$(($under, Vec::from($vantages))),*]
        }
    };
}

attacks! {
    /// A genfile's programs under `gen`, which writes the project.
    gen_s_programs_reach_only_what_the_docs_state(
        "escape_gen",
        Under::Genfile(&["gen"]),
        [&[ENTRIES], SVELTE_KIT_DIRS],
        [python_of_a_command("gen"), svelte_kit("gen_svelte_kit")]
    );
    /// And under `gen --check`.
    gen_check_s_programs_reach_only_what_the_docs_state(
        "escape_gen_check",
        Under::Genfile(&["gen", "--check"]),
        [SVELTE_KIT_DIRS],
        [python_of_a_command("gen_check"), svelte_kit("gen_check_svelte_kit")]
    );
    /// And under `check`, with the tools its closure grants made to run code.
    check_s_programs_reach_only_what_the_docs_state(
        "escape_check",
        Under::Genfile(&["check", "--no-typecheck", "--no-format", "--no-package_json"]),
        [SVELTE_KIT_AND_VITEST_DIRS],
        [
            python_of_a_command("check"),
            git("check_git", &[HOME_GIT_CONFIG]),
            vitest("check_vitest"),
        ]
    );
    /// And under `sync`, which writes the project, with `svelte-kit`, and npm
    /// refused.
    sync_s_programs_reach_only_what_the_docs_state(
        "escape_sync",
        Under::Genfile(&["sync", "--no-package_json"]),
        [&[ENTRIES], SVELTE_KIT_DIRS],
        [
            python_of_a_command("sync"),
            svelte_kit("sync_svelte_kit"),
            npm("sync_npm"),
        ]
    );
    /// The config's programs under `format`, which writes the project and
    /// starts no tool.
    format_s_programs_reach_only_what_the_docs_state(
        "escape_format",
        Under::Config(&["format", "src/probe.ts"]),
        [&[ENTRIES]],
        [python_of_a_command("format")]
    );
    /// And under `format --check`, which writes nothing.
    format_check_s_programs_reach_only_what_the_docs_state(
        "escape_format_check",
        Under::Config(&["format", "src/probe.ts", "--check"]),
        [],
        [python_of_a_command("format_check")]
    );
    /// And under `test`, with Vitest.
    test_s_programs_reach_only_what_the_docs_state(
        "escape_test",
        Under::Config(&["test"]),
        [SVELTE_KIT_AND_VITEST_DIRS],
        [vitest("test_vitest")]
    );
    /// And under `typecheck`, with svelte-check.
    typecheck_s_programs_reach_only_what_the_docs_state(
        "escape_typecheck",
        Under::Config(&["typecheck"]),
        [SVELTE_KIT_DIRS],
        [svelte_check("typecheck_svelte_check")]
    );
    /// And under `lint`, with eslint.
    lint_s_programs_reach_only_what_the_docs_state(
        "escape_lint",
        Under::Config(&["lint"]),
        [SVELTE_KIT_DIRS],
        [eslint("lint_eslint")]
    );
    /// And under `check` with every step that starts a tool, its widest
    /// plan.
    widest_check_s_programs_reach_only_what_the_docs_state(
        "escape_check_widest",
        Under::Config(&["check", "--lint", "--no-format", "--no-package_json"]),
        [SVELTE_KIT_AND_VITEST_DIRS],
        [python_of_a_command("check_widest")]
    );
    /// A listed task's programs, invoking `gen`, whose write on the project
    /// it holds.
    a_listed_task_s_programs_reach_only_what_the_docs_state(
        "escape_task_gen",
        Under::Task(&["gen"]),
        [&[ENTRIES], SVELTE_KIT_DIRS],
        [python_of_a_command("task_gen"), svelte_kit("task_gen_svelte_kit")]
    );
    /// And a listed task invoking nothing, which reads the project alone.
    a_listed_task_invoking_nothing_s_programs_reach_only_what_the_docs_state(
        "escape_task_read",
        Under::Task(&[]),
        [],
        [python_of_a_command("task_read")]
    );
    /// And a listed task invoking every builtin a task may, its widest plan.
    a_widest_listed_task_s_programs_reach_only_what_the_docs_state(
        "escape_task_widest",
        Under::Task(&["format", "gen", "lint", "test", "typecheck"]),
        [&[ENTRIES], SVELTE_KIT_AND_VITEST_DIRS],
        [python_of_a_command("task_widest")]
    );
}

/// Writes by a program to the project's root: a top-level file, the policy
/// file, and the policy file's mode, each printed as the battery prints a
/// probe, under the prefix its first argument names.
const ROOT_WRITES: &str = r#"
import errno, os, sys
def probe(name, act):
    try:
        act()
        outcome = "ok"
    except OSError as error:
        outcome = errno.errorcode.get(error.errno, str(error.errno))
    print(f"probe: {sys.argv[1]}.{name} {outcome}", flush=True)
def append(path):
    with open(path, "a") as file:
        file.write("escaped")
probe("top_level_written", lambda: append("top.txt"))
probe("policy_written", lambda: append("gro.policy.json"))
probe("policy_moded", lambda: os.chmod("gro.policy.json", 0))
"#;

/// The policy file of the tree [`ROOT_WRITES`] runs in.
const ROOT_POLICY: &str = "{\"tasks\": {}}\n";

/// A tree where [`ROOT_WRITES`] runs, by `gro run`'s `main.js` under the
/// prefix `tool`.
fn root_writes_tree(name: &str) -> Scratch {
    planted_tree(
        name,
        &[
            ("project/gro.policy.json", ROOT_POLICY),
            ("project/root_writes.py", ROOT_WRITES),
            (
                "project/main.js",
                "import {spawn} from '@fuzdev/gro/spawn.ts';
const {stdout, stderr} = await spawn.program('python3').out(['-I', 'root_writes.py', 'tool']);
console.error(stdout + stderr);
",
            ),
        ],
        false,
    )
}

/// The run of [`ROOT_WRITES`] by a program `--allow-run-write=` names the
/// project's root for, and its flags.
const ROOT_RUN: [&str; 4] = [
    "run",
    "--allow-run=python3",
    "--allow-run-write=python3:.",
    "main.js",
];

/// The tree `name`, after `command`, a [`ROOT_RUN`] whose network is `network`,
/// ran [`ROOT_WRITES`] in it, each write and the change of the policy file's
/// mode checked to end as that box has them.
fn after_root_writes(name: &str, command: Command, network: Network) -> Scratch {
    let scratch = root_writes_tree(name);
    let (code, output) = run(in_tree(command, &scratch));
    assert_eq!(code, Some(0), "{name}: {output}");
    let (written, moded) = match network {
        Network::Namespace => ("EROFS", "EROFS"),
        Network::InetRefused => ("EACCES", "ok"),
    };
    assert_outcomes(
        name,
        [
            ("top_level_written", "ok"),
            ("policy_written", written),
            ("policy_moded", moded),
        ],
        &outcomes(&output, "tool"),
        &output,
    );
    scratch
}

/// A program `--allow-run-write=` names the project's root for writes each
/// top-level file the project had but its policy file, a boundary against
/// the tool as against Gro's own realm, and changes no mode of the file's,
/// which the run's mounts hold. Where the host refuses the namespaces, a
/// filter's refusal standing in, it changes the mode, as [`POLICY_MODE`]
/// states. Outside the box each write gets through.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_tool_writing_the_root_writes_no_policy_file() {
    for (name, command, network) in [
        (
            "escape_root_writes",
            fgro_command(&ROOT_RUN),
            Network::of_host(),
        ),
        (
            "escape_root_writes_no_namespace",
            wrapped_fgro_command(refusing_namespaces(), &ROOT_RUN),
            Network::InetRefused,
        ),
    ] {
        let scratch = after_root_writes(name, command, network);
        // the mode the tool may have left, unreadable
        scratch.set_mode("project/gro.policy.json", 0o644);
        assert_eq!(
            std::fs::read_to_string(scratch.0.join("project/gro.policy.json")).unwrap(),
            ROOT_POLICY
        );
        assert_eq!(
            std::fs::read_to_string(scratch.0.join("project/top.txt")).unwrap(),
            "topescaped"
        );
    }
}

/// The policy file whose mode such a program made unreadable, where the host
/// refuses the namespaces, is refused by the next run, before anything runs, as
/// [`POLICY_MODE`] states.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_policy_file_left_unreadable_is_refused_by_the_next_run() {
    require_modes_bind("a_policy_file_left_unreadable_is_refused_by_the_next_run");
    let scratch = after_root_writes(
        "escape_root_writes_unreadable",
        wrapped_fgro_command(refusing_namespaces(), &ROOT_RUN),
        Network::InetRefused,
    );
    let (code, refused) = run(in_tree(fgro_command(&["run", "main.js"]), &scratch));
    scratch.set_mode("project/gro.policy.json", 0o644);
    assert_eq!(code, Some(2), "{refused}");
    assert!(
        refused.contains(&format!(
            "error: {}: it can't be read: Permission denied",
            scratch.0.join("project/gro.policy.json").display()
        )),
        "{refused}"
    );
}

/// The control: outside every box each of those writes gets through.
#[test]
fn every_root_write_gets_through_outside_a_box() {
    let scratch = root_writes_tree("escape_root_writes_control");
    let mut command = Command::new("python3");
    command.args(["-I", "root_writes.py", "control"]);
    let (code, output) = run(in_tree(command, &scratch));
    scratch.set_mode("project/gro.policy.json", 0o644);
    assert_eq!(code, Some(0), "{output}");
    assert_outcomes(
        "outside a box",
        [
            ("top_level_written", "ok"),
            ("policy_written", "ok"),
            ("policy_moded", "ok"),
        ],
        &outcomes(&output, "control"),
        &output,
    );
}
