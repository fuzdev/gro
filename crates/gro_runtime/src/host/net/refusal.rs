//! What `net` refuses for want of a grant: the target its error names, the
//! cause it gives, and whether it fails a run that catches it.
//!
//! A refusal the program asked for fails the run, caught or not, as every
//! host module's does. One another machine asked for, by a redirect or by
//! what a granted name resolved to, only rejects the fetch, or any server a
//! run fetches from could fail it. So each refusal of a request keeps who
//! named what was refused ([`NamedBy`]).
//!
//! A port Fetch blocks isn't here: no grant allows one.

use std::fmt;

use url::Host;

use super::addresses::AddressRefusal;
use super::hosts::{Endpoint, LOCALHOST, Requested};

/// The most characters of a redirect's scheme that are kept: whoever answers
/// chooses it, and its length.
const MAX_REDIRECT_SCHEME: usize = 64;

/// Who named the URL a request is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedBy {
    /// The program, in its call.
    Program,
    /// The answer to an earlier request, in its `Location`.
    Redirect,
}

/// Why `net` refused a call, `not_granted`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetRefusal {
    /// A URL's scheme is neither http nor https. Made by [`Self::scheme`].
    Scheme(RefusedScheme),
    /// The handle doesn't hold a URL's host on its port.
    Host {
        endpoint: Endpoint,
        named_by: NamedBy,
    },
    /// The handle is a program's own, and a URL's host isn't the loopback the
    /// program listens on.
    OffLoopback {
        endpoint: Endpoint,
        named_by: NamedBy,
    },
    /// The handle is a program's own, in a run in no box whose grant doesn't name
    /// a URL's host, which is the machine's loopback.
    NoBox {
        endpoint: Endpoint,
        named_by: NamedBy,
    },
    /// The handle doesn't hold a host `narrow` was asked for.
    Narrow(Requested),
    /// The handle holds a URL's host, and not at any address it came to.
    Address {
        endpoint: Endpoint,
        refused: AddressRefusal,
        named_by: NamedBy,
        /// Whether the handle asked for that host by name, or is the run's own
        /// ([`Hosts::asks_for`](super::hosts::Hosts::asks_for)).
        is_asked: bool,
    },
}

/// A scheme that's refused, a redirect's cut at [`MAX_REDIRECT_SCHEME`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedScheme {
    /// Without its colon.
    scheme: String,
    named_by: NamedBy,
}

impl NetRefusal {
    /// The refusal of `scheme`, given without its colon.
    pub fn scheme(scheme: &str, named_by: NamedBy) -> Self {
        let kept = match named_by {
            NamedBy::Program => usize::MAX,
            NamedBy::Redirect => MAX_REDIRECT_SCHEME,
        };
        Self::Scheme(RefusedScheme {
            scheme: scheme.chars().take(kept).collect(),
            named_by,
        })
    }

    /// What was refused, the error's `target`: `host:port`, a host `narrow`
    /// was given as a grant spells it, or a scheme with its colon.
    pub fn target(&self) -> String {
        match self {
            Self::Scheme(RefusedScheme { scheme, .. }) => format!("{scheme}:"),
            Self::Host { endpoint, .. }
            | Self::OffLoopback { endpoint, .. }
            | Self::NoBox { endpoint, .. }
            | Self::Address { endpoint, .. } => endpoint.to_string(),
            Self::Narrow(requested) => requested.to_string(),
        }
    }

    /// Whether what was refused is the loopback programs listen on, by a name or an
    /// address of it.
    pub fn is_loopback(&self) -> bool {
        match self {
            Self::Host { endpoint, .. } | Self::Address { endpoint, .. } => endpoint.is_loopback(),
            Self::Narrow(requested) => requested.is_loopback(),
            Self::Scheme(_) | Self::OffLoopback { .. } | Self::NoBox { .. } => false,
        }
    }

    /// Whether it fails the run even when the program catches it: it does
    /// when the program named what was refused, and no other machine had a
    /// say.
    pub fn fails_run(&self) -> bool {
        match self {
            Self::Narrow(_) => true,
            Self::Scheme(RefusedScheme { named_by, .. })
            | Self::Host { named_by, .. }
            | Self::OffLoopback { named_by, .. }
            | Self::NoBox { named_by, .. } => *named_by == NamedBy::Program,
            Self::Address {
                endpoint, named_by, ..
            } => *named_by == NamedBy::Program && endpoint.own_addresses().is_some(),
        }
    }
}

/// Why it was refused, the text of the error's `cause`.
impl fmt::Display for NetRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let target = self.target();
        match self {
            Self::Scheme(RefusedScheme { named_by, .. }) => match named_by {
                NamedBy::Program => write!(f, "{target} isn't http or https"),
                NamedBy::Redirect => {
                    write!(f, "a redirect leads to {target}, which isn't http or https")
                }
            },
            Self::Host { named_by, .. } => match named_by {
                NamedBy::Program => write!(f, "{target} isn't in this net's hosts"),
                NamedBy::Redirect => write!(
                    f,
                    "a redirect leads to {target}, which isn't in this net's hosts"
                ),
            },
            Self::OffLoopback { named_by, .. } => match named_by {
                NamedBy::Program => {
                    write!(f, "{target} isn't on the loopback the program listens on")
                }
                NamedBy::Redirect => write!(
                    f,
                    "a redirect leads to {target}, which isn't on the loopback the program \
                     listens on"
                ),
            },
            Self::NoBox { .. } => f.write_str(
                "this run is in no box, so its programs listen on the machine's loopback",
            ),
            Self::Narrow(_) => write!(
                f,
                "{target} isn't in this net's hosts, and narrow only shrinks"
            ),
            Self::Address {
                endpoint,
                refused,
                named_by,
                ..
            } => {
                let address = refused.address;
                match (endpoint.granted_host(), named_by) {
                    // it was never looked up
                    (Host::Domain(name), NamedBy::Program) if name == LOCALHOST => {
                        write!(f, "{name} is the machine's loopback")
                    }
                    (Host::Domain(name), NamedBy::Redirect) if name == LOCALHOST => write!(
                        f,
                        "a redirect leads to {name}, which is the machine's loopback"
                    ),
                    (Host::Domain(name), NamedBy::Program) => {
                        write!(f, "{name} resolved to {address}, {refused}")
                    }
                    (Host::Domain(name), NamedBy::Redirect) => write!(
                        f,
                        "a redirect leads to {name}, which resolved to {address}, {refused}"
                    ),
                    (_, NamedBy::Program) => write!(f, "{address} is {refused}"),
                    (_, NamedBy::Redirect) => {
                        write!(f, "a redirect leads to {address}, {refused}")
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
