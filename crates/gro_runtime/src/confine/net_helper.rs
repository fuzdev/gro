//! The network helper's box: what looking a name up and connecting take, and
//! nothing else. The helper is `host/net/helper.rs`'s.
//!
//! Kind: a boundary, the kernel's. The adversary is code that has taken the
//! helper over: a server it reads from, or a run speaking over the control
//! pair. The assets are the user's files and processes, and the machine.
//!
//! What the box holds, once [`confine_helper`] returns:
//!
//! - It reads the files a name's lookup reads (`LOOKUP_FILES`, and the
//!   resolver's config), and no other, `/proc` included. It writes, makes,
//!   and removes nothing, and runs nothing. No library loads: glibc's lookup
//!   by files and by DNS is built into it, and a lookup module that isn't
//!   counts as unavailable, which every one that asks a daemon would be anyway,
//!   since the box makes no unix socket but a pair.
//!   One more it has open already: the system's certificate authorities, which
//!   anyone may read.
//! - It signals no process, and no process of its user's reads its memory.
//! - It binds and listens on nothing, and makes no socket but TCP and UDP. A UDP
//!   one takes packets from anyone once it has sent one.
//! - It sends no descriptor. A socket is judged by the box of whoever uses it, so
//!   one handed to a run taken over with the helper would be a socket of the
//!   host's network under the run's box, which has no rule on ports for a run in
//!   a network of its own.
//!
//! What it leaves, since Landlock knows a port and not an address:
//!
//! - TCP to any address, the machine's own and its network's among them, on the
//!   ports the grant names and on DNS's, or on every port where a host is
//!   granted on every one.
//! - UDP to any address and port, which looking a name up takes.
//! - Relaying all of that for a run taken over with it, by the streams the run
//!   sent it.
//! - Whether a path exists, with its size, its owner, and its times, which
//!   Landlock doesn't gate.
//!
//! So the grant's hosts and addresses are held by the helper's own check, which
//! holds against the run, and not against code in the helper.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use super::landlock::{TcpWall, landlock};
use super::plan::RuleSource;
use super::rules::{BoxRules, Need, RealRights, RuleError};
use super::seccomp::net_helper::filter;
use super::{ConfineError, alone};

/// Why the helper's box didn't go up.
#[derive(Debug, thiserror::Error)]
pub enum HelperBoxError {
    /// A file the lookup reads couldn't be opened for its rule.
    #[error(transparent)]
    Rule(#[from] RuleError),
    #[error(transparent)]
    Confine(#[from] ConfineError),
    /// The capabilities couldn't be dropped.
    #[error("failed to drop the process's capabilities")]
    Capabilities(#[source] gro_sys::capabilities::CapabilityError),
    /// The process couldn't be marked not dumpable, or its `core` limit
    /// lowered.
    #[error("failed to keep the process's memory private")]
    Memory(#[source] io::Error),
}

/// The files glibc's lookup reads but for the resolver's config, each absent
/// where there's none.
const LOOKUP_FILES: [&str; 4] = [
    "/etc/nsswitch.conf",
    "/etc/hosts",
    "/etc/host.conf",
    "/etc/gai.conf",
];

/// The resolver's config.
const RESOLV_CONF: &str = "/etc/resolv.conf";

/// The port DNS answers on, over TCP where an answer is too long for UDP.
const DNS_PORT: u16 = 53;

/// Confines the process, from its one thread, to the helper's box, connecting
/// TCP to `ports` and to DNS's, or to every port for `None`.
///
/// # Errors
///
/// Returns what kept the box from going up whole. The process may then hold part
/// of it, and must connect to nothing.
pub fn confine_helper(ports: Option<BTreeSet<u16>>) -> Result<(), HelperBoxError> {
    alone()?;
    gro_sys::capabilities::drop_capabilities().map_err(HelperBoxError::Capabilities)?;
    gro_sys::set_not_dumpable().map_err(HelperBoxError::Memory)?;
    gro_sys::lower_hard_limit(gro_sys::Resource::Core, 0).map_err(HelperBoxError::Memory)?;
    let mut rules = BoxRules::new();
    let paths = LOOKUP_FILES
        .iter()
        // one that's absent, or leads nowhere, has no rule
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .chain(std::fs::canonicalize(RESOLV_CONF).ok().map(resolver_config));
    for path in paths {
        rules.real(&path, RealRights::Read, Need::Optional, RuleSource::System)?;
    }
    let ports: Option<Vec<u16>> = ports.map(|ports| ports.into_iter().chain([DNS_PORT]).collect());
    // assembled first, so one that can't be fails before any wall goes up
    let filter = filter()?;
    let tcp = ports
        .as_deref()
        .map_or(TcpWall::BindRefused, TcpWall::ConnectsTo);
    landlock(&rules, tcp)?;
    seccompiler::apply_filter(&filter).map_err(ConfineError::Seccomp)?;
    Ok(())
}

/// What the box reads for the resolver's config, whose real path is `file`:
/// the directory holding it where that's a network manager's own, beneath
/// `/run`, else the file alone.
///
/// A manager puts a new file in the old one's place as the machine's network
/// changes, which a rule on the old file doesn't reach. Anywhere else its
/// directory holds more than the config: `/etc`, or a home directory it's
/// linked into. A config replaced there fails every lookup after, until the run is
/// started again.
fn resolver_config(file: PathBuf) -> PathBuf {
    match file.parent() {
        Some(dir) if dir.starts_with("/run") && dir != Path::new("/run") => dir.to_owned(),
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resolver_s_directory_is_read_only_beneath_run() {
        for (file, reads) in [
            (
                "/run/systemd/resolve/stub-resolv.conf",
                "/run/systemd/resolve",
            ),
            ("/run/NetworkManager/resolv.conf", "/run/NetworkManager"),
            ("/run/resolv.conf", "/run/resolv.conf"),
            ("/etc/resolv.conf", "/etc/resolv.conf"),
            ("/home/user/resolv.conf", "/home/user/resolv.conf"),
            ("/running/dns/resolv.conf", "/running/dns/resolv.conf"),
        ] {
            assert_eq!(resolver_config(file.into()), Path::new(reads), "{file}");
        }
    }
}
