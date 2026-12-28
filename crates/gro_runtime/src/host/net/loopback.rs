//! Whose loopback the programs a run starts listen on, which decides what each
//! child's `net` reaches ([`client::child_net`](super::client::child_net)).
//!
//! A run in its box starts its programs in the network namespace it's in, whose
//! loopback has no server but the run's own on it, so the run's process may reach
//! all of it. Everywhere else a program listens on the machine's, where any
//! process may, and a grant of `spawn` alone names none of that.
//!
//! It's decided from what the box set up ([`RunNetwork`]), never from what the
//! run asked for, and a run this can't place reaches nothing.
//!
//! Kind: in a box the namespace is the boundary, the kernel's, and this picks
//! what's said where there's none. In no box it's a guardrail, as every grant is
//! there.

use std::sync::Arc;

use super::client::Reached;
use super::connect::{Connector, TIME_LIMITS};
use super::dial::Dialer;
use super::hosts::{Hosts, LoopbackGrant};
use super::tls::Tls;
use crate::Authority;
use crate::confine::Confinement;
use crate::confine::run::RunNetwork;

/// Whose loopback a run's programs listen on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramLoopback {
    /// The run's own, or the machine's in a run granted everything (`-A`).
    Reached,
    /// The machine's, in a run in no box that's granted less than everything: it
    /// reaches what its grant of `net` names there.
    Granted,
    /// None: the box refuses every internet socket.
    Refused,
}

impl ProgramLoopback {
    /// That of a run held as `confinement`, whose authority is `authority`.
    pub const fn of(confinement: &Confinement, authority: &Authority) -> Self {
        match (confinement, authority) {
            (Confinement::Run(confined), _) => Self::in_box(*confined.network()),
            // it starts no program
            (Confinement::Eval(_), _) => Self::Refused,
            (Confinement::Unconfined, Authority::Unconfined) => Self::Reached,
            (Confinement::Unconfined, Authority::Confined { .. }) => Self::Granted,
        }
    }

    /// That of a run whose box holds it in `network`.
    const fn in_box(network: RunNetwork) -> Self {
        match network {
            RunNetwork::Namespace => Self::Reached,
            RunNetwork::InetRefused { .. } | RunNetwork::Host | RunNetwork::Priced => Self::Refused,
        }
    }

    /// What the `net` of each child of such a run reaches, `grant` the hosts the
    /// run was granted, if any.
    pub fn reached(self, grant: Option<&Hosts>) -> Reached {
        let hosts = Hosts::loopback(match self {
            Self::Reached | Self::Refused => LoopbackGrant::Whole,
            Self::Granted => LoopbackGrant::Named(grant.cloned().map(Box::new)),
        });
        let dialer = match self {
            Self::Reached | Self::Granted => {
                // unread: a program's own `net` is http only
                Dialer::InProcess(Connector::new(hosts.clone(), Tls::system(), TIME_LIMITS))
            }
            Self::Refused => Dialer::NoSockets,
        };
        Reached {
            hosts,
            dialer: Arc::new(dialer),
        }
    }
}

#[cfg(test)]
mod tests;
