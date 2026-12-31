//! The hosts a net handle reaches, whether one holds a URL's, and for which
//! addresses.
//!
//! A host is granted as `hostname`, for any port, or `hostname:port`, for
//! one, and `url` is its parser, as it's a request's, so a grant spells a
//! name as a URL does: its case, IDNA, percent-encoding, and each form of an
//! IP address all come to one host. One trailing dot is dropped from a
//! name on both sides, so `example.com.` is `example.com`. The hosts are
//! compared as `url` types them, never as text, so a name that only looks
//! like an address isn't one.
//!
//! What a run was granted is a union: every host at a public address, for
//! `*`, and the hosts it named. Naming an address, or `localhost`, is what
//! reaches one that isn't public, so every handle keeps which hosts the run
//! named (`Granted`), and [`Hosts::reach`] says what addresses a host is
//! reached at. `addresses` checks them.

use std::collections::BTreeSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, LazyLock};

use url::{Host, Url};

use super::addresses::Reach;
use super::refusal::{NamedBy, NetRefusal};

/// The hosts a handle reaches.
///
/// It's made as what a run was granted, [`Hosts::granted`] or
/// [`Hosts::unconfined`], and from there by [`Hosts::narrow`] alone, so no
/// set holds a host the one it came from doesn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosts {
    held: Held,
    /// The run's grant, which narrowing hands on as it is: a host is named
    /// by the run or by no one.
    granted: Granted,
}

/// What a [`Hosts`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    /// Every host, on every port.
    Every,
    /// These alone: none, when it's empty.
    Only(Arc<BTreeSet<HostGrant>>),
}

/// What a run was granted, for which addresses its hosts are reached at.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Granted {
    /// Every host at any address, as `-A` grants.
    Any,
    /// Hosts at public addresses, and these, which it named, where naming
    /// one reaches further.
    Named(Arc<BTreeSet<HostGrant>>),
    /// The loopback a run's programs listen on, by the three ways to name it.
    Loopback(LoopbackGrant),
}

/// Which of the loopback a run's programs listen on its own process may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopbackGrant {
    /// All of it.
    Whole,
    /// It's the machine's, so only what the run's own grant names there: `None`
    /// for a run that has none.
    Named(Option<Box<Hosts>>),
}

impl Hosts {
    /// Every host, at any address, as `-A` grants.
    pub const fn unconfined() -> Self {
        Self {
            held: Held::Every,
            granted: Granted::Any,
        }
    }

    /// What a run is granted by `listed`: each a host, or `*` for every host
    /// at a public address. No items grant no host.
    ///
    /// The items can be one URL cut at the commas in its password, so one
    /// that holds an `@` is the fault, whatever those before it are.
    ///
    /// A name holding a `=`, which `url` takes, is refused after every other
    /// fault: the form is kept for what a later grant says of a name, so that no
    /// flag changes its meaning. [`Hosts::narrow`] takes one.
    ///
    /// # Errors
    ///
    /// Returns the first item at fault, but one that holds an `@` before any
    /// other, and a name that holds a `=` after every other.
    pub fn granted<'a>(listed: impl IntoIterator<Item = &'a str>) -> Result<Self, InvalidGrant> {
        let listed: Vec<&str> = listed.into_iter().collect();
        if let Some(index) = listed.iter().position(|text| text.contains('@'))
            && let Err(fault) = HostGrant::parse(listed[index])
        {
            return Err(InvalidGrant {
                index,
                fault: GrantFault::Host(fault),
            });
        }
        let mut is_every = false;
        let mut named = BTreeSet::new();
        let mut first_reserved = None;
        for (index, text) in listed.into_iter().enumerate() {
            if text == "*" {
                is_every = true;
                continue;
            }
            let grant = HostGrant::parse(text).map_err(|fault| InvalidGrant {
                index,
                fault: GrantFault::Host(fault),
            })?;
            if let Some(port) = grant.port.filter(|&port| is_bad_port(port)) {
                return Err(InvalidGrant {
                    index,
                    fault: GrantFault::BlockedPort(port),
                });
            }
            // as `url` decoded it, so `%3d` is one too
            if matches!(&grant.host, Host::Domain(name) if name.contains('=')) {
                first_reserved.get_or_insert(index);
            }
            named.insert(grant);
        }
        if let Some(index) = first_reserved {
            return Err(InvalidGrant {
                index,
                fault: GrantFault::Host(HostFault::NotAHost),
            });
        }
        let named = Arc::new(named);
        Ok(Self {
            held: if is_every {
                Held::Every
            } else {
                Held::Only(Arc::clone(&named))
            },
            granted: Granted::Named(named),
        })
    }

    /// The loopback a run's programs listen on, `localhost`, `127.0.0.1`, and
    /// `[::1]` on every port, as `grant` lets it be reached.
    pub fn loopback(grant: LoopbackGrant) -> Self {
        let named = LOOPBACK.clone().map(|host| HostGrant { host, port: None });
        Self {
            held: Held::Only(Arc::new(named.into())),
            granted: Granted::Loopback(grant),
        }
    }

    /// Whether these are of the loopback a run's programs listen on
    /// ([`Self::loopback`]), narrowed or not.
    pub const fn is_loopback(&self) -> bool {
        matches!(self.granted, Granted::Loopback(_))
    }

    /// The set of exactly `requested`, each read and then checked, in order,
    /// so the first at fault is the one refused.
    ///
    /// # Errors
    ///
    /// Returns that one: no host, or one this set doesn't hold.
    pub fn narrow<'a>(
        &self,
        requested: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, NarrowRefusal> {
        let mut only = BTreeSet::new();
        for (index, text) in requested.into_iter().enumerate() {
            let grant = HostGrant::parse(text)
                .map_err(|fault| NarrowRefusal::Invalid(InvalidHost { index, fault }))?;
            if !self.holds(&grant.host, grant.port) {
                return Err(NarrowRefusal::NotGranted(NetRefusal::Narrow(grant)));
            }
            only.insert(grant);
        }
        Ok(Self {
            held: Held::Only(Arc::new(only)),
            granted: self.granted.clone(),
        })
    }

    /// The endpoint `url` names, when it's http or https and this set holds
    /// its host. `named_by` is who gave the URL.
    ///
    /// # Errors
    ///
    /// Returns what's refused of it otherwise.
    pub fn check(&self, url: &Url, named_by: NamedBy) -> Result<Endpoint, NetRefusal> {
        // `url` gives every http and https URL a host and a port
        let ("http" | "https", Some(host), Some(port)) =
            (url.scheme(), url.host(), url.port_or_known_default())
        else {
            return Err(NetRefusal::scheme(url.scheme(), named_by));
        };
        let endpoint = Endpoint {
            host: host.to_owned(),
            port,
        };
        if self.reach(&endpoint).is_some() {
            return Ok(endpoint);
        }
        let host = endpoint.granted_host();
        Err(match self.granted {
            Granted::Loopback(_) if !LOOPBACK.contains(&host) => {
                NetRefusal::OffLoopback { endpoint, named_by }
            }
            Granted::Loopback(_) if self.holds(&host, Some(endpoint.port)) => {
                NetRefusal::NoBox { endpoint, named_by }
            }
            _ => NetRefusal::Host { endpoint, named_by },
        })
    }

    /// The addresses `endpoint` may be reached at, or `None` when its host
    /// isn't held on its port.
    ///
    /// A port Fetch blocks is held as any other is, so whoever connects asks
    /// [`Endpoint::has_bad_port`] too.
    pub fn reach(&self, endpoint: &Endpoint) -> Option<Reach> {
        let host = endpoint.granted_host();
        let port = Some(endpoint.port);
        if !self.holds(&host, port) {
            return None;
        }
        let named = match &self.granted {
            Granted::Any => return Some(Reach::Any),
            Granted::Named(named) => named,
            Granted::Loopback(LoopbackGrant::Whole) => {
                return Some(match host {
                    Host::Domain(_) => Reach::Loopback,
                    Host::Ipv4(address) => Reach::Address(address.into()),
                    Host::Ipv6(address) => Reach::Address(address.into()),
                });
            }
            // a `*` names no loopback, so what it holds there is `Reach::Public`
            Granted::Loopback(LoopbackGrant::Named(grant)) => {
                return grant
                    .as_ref()?
                    .reach(endpoint)
                    .filter(|reach| *reach != Reach::Public);
            }
        };
        Some(match host {
            _ if !covers(named, &host, port) => Reach::Public,
            Host::Ipv4(address) => Reach::Address(address.into()),
            Host::Ipv6(address) => Reach::Address(address.into()),
            Host::Domain(name) if name == LOCALHOST => Reach::Loopback,
            Host::Domain(_) => Reach::Public,
        })
    }

    /// The ports it holds hosts on, or `None` where it holds one on every
    /// port.
    pub fn ports(&self) -> Option<BTreeSet<u16>> {
        match &self.held {
            Held::Every => None,
            Held::Only(grants) => grants.iter().map(|grant| grant.port).collect(),
        }
    }

    /// Whether `host` is held on `port`, or on every port for `None`.
    fn holds(&self, host: &Host, port: Option<u16>) -> bool {
        match &self.held {
            Held::Every => true,
            Held::Only(grants) => covers(grants, host, port),
        }
    }
}

/// The one name that reaches loopback when a run names it. A name under it,
/// like `app.localhost`, is any other name.
pub const LOCALHOST: &str = "localhost";

/// The hosts that are loopback by themselves, with no lookup.
static LOOPBACK: LazyLock<[Host; 3]> = LazyLock::new(|| {
    [
        Host::Domain(LOCALHOST.to_owned()),
        Host::Ipv4(Ipv4Addr::LOCALHOST),
        Host::Ipv6(Ipv6Addr::LOCALHOST),
    ]
});

/// Whether one of `grants` is `host` on `port`, or on every port for `None`.
fn covers(grants: &BTreeSet<HostGrant>, host: &Host, port: Option<u16>) -> bool {
    grants
        .iter()
        .any(|grant| grant.host == *host && (grant.port.is_none() || grant.port == port))
}

/// A host as it's granted: a hostname on any port, or on one.
///
/// Its `Display` is the host's normalized spelling, with its port when it has
/// one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HostGrant {
    host: Host,
    port: Option<u16>,
}

impl HostGrant {
    /// Whether it's a host that is loopback by itself, with no lookup.
    pub fn is_loopback(&self) -> bool {
        LOOPBACK.contains(&self.host)
    }

    /// `text` as a host.
    ///
    /// A string that isn't one can hold credentials, and a caller may print
    /// one refused as a [`HostFault::Glob`], so a `*` is looked for only in the
    /// host `url` read.
    fn parse(text: &str) -> Result<Self, HostFault> {
        if text.is_empty() {
            return Err(HostFault::Empty);
        }
        if text
            .split_once("://")
            .is_some_and(|(scheme, _)| is_scheme(scheme))
        {
            return Err(HostFault::Scheme);
        }
        if text.contains(ends_or_hides_a_host) {
            return Err(HostFault::MoreThanAHost);
        }
        let (host, port) = split_port(text)?;
        let port = port
            .map(|port| parse_port(port).ok_or(HostFault::Port))
            .transpose()?;
        let parsed = Host::parse(host).map_err(|_| HostFault::NotAHost)?;
        let host = without_trailing_dot(&parsed);
        match &host {
            Host::Domain(name) if name.is_empty() => Err(HostFault::NotAHost),
            // as `url` decoded it, so `%2a` is one too
            Host::Domain(name) if name.contains('*') => Err(HostFault::Glob),
            _ => Ok(Self { host, port }),
        }
    }
}

/// Whether `text` is a URL's scheme, without its colon.
fn is_scheme(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// `text`'s host, and what follows the colon after it, if there's one.
fn split_port(text: &str) -> Result<(&str, Option<&str>), HostFault> {
    if text.starts_with('[') {
        let end = text.find(']').ok_or(HostFault::NotAHost)? + 1;
        let (host, rest) = text.split_at(end);
        return match rest.strip_prefix(':') {
            None if rest.is_empty() => Ok((host, None)),
            None => Err(HostFault::NotAHost),
            port => Ok((host, port)),
        };
    }
    let Some((host, port)) = text.split_once(':') else {
        return Ok((text, None));
    };
    if text.parse::<Ipv6Addr>().is_ok() {
        return Err(HostFault::UnbracketedIpv6);
    }
    if host.is_empty() || port.contains(':') {
        return Err(HostFault::NotAHost);
    }
    Ok((host, Some(port)))
}

/// `text` as a port, as `url` reads one: digits alone, zeros before them or
/// not.
fn parse_port(text: &str) -> Option<u16> {
    // `u16`'s own parser takes a sign
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

impl fmt::Display for HostGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.host)?;
        self.port.map_or(Ok(()), |port| write!(f, ":{port}"))
    }
}

/// Whether `c`, in a URL's authority, ends the host, marks what's before it
/// as credentials, or is stripped: a delimiter, a control character, white space,
/// or U+FEFF, which JS's `\s` matches too.
const fn ends_or_hides_a_host(c: char) -> bool {
    matches!(c, '/' | '\\' | '?' | '#' | '@' | '\u{feff}') || c.is_control() || c.is_whitespace()
}

/// `host` with one trailing dot dropped from a name, since `example.com.`
/// and `example.com` name one host. A name that ends in two is none a
/// resolver takes, and keeps both, or it would come to `example.com.`.
fn without_trailing_dot<S: AsRef<str>>(host: &Host<S>) -> Host {
    match host {
        Host::Domain(name) => {
            let name = name.as_ref();
            Host::Domain(
                name.strip_suffix('.')
                    .filter(|rest| !rest.ends_with('.'))
                    .unwrap_or(name)
                    .to_owned(),
            )
        }
        Host::Ipv4(address) => Host::Ipv4(*address),
        Host::Ipv6(address) => Host::Ipv6(*address),
    }
}

/// Where a request goes: its URL's host, and the port the URL gives or its
/// scheme defaults to.
///
/// Its `Display` is `host:port`, the host as a grant spells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// A name keeps its trailing dot, which tells a resolver it's whole: one
    /// without is looked up under the machine's search domains too.
    pub host: Host,
    pub port: u16,
}

/// The ports Fetch blocks as bad ports: each is another protocol's, whose
/// server could take a request's lines for its own commands.
const BAD_PORTS: &[u16] = &[
    0, 1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101,
    102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427,
    465, 512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990,
    993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667,
    6668, 6669, 6679, 6697, 10080,
];

/// Whether Fetch blocks `port`.
fn is_bad_port(port: u16) -> bool {
    BAD_PORTS.contains(&port)
}

impl Endpoint {
    /// Whether Fetch blocks its port, granted or not.
    pub fn has_bad_port(&self) -> bool {
        is_bad_port(self.port)
    }

    /// Whether its host is loopback by itself, with no lookup.
    pub fn is_loopback(&self) -> bool {
        LOOPBACK.contains(&self.granted_host())
    }

    /// Its host as a grant spells it.
    pub fn granted_host(&self) -> Host {
        without_trailing_dot(&self.host)
    }

    /// The addresses its host has without a lookup, an address's own or
    /// loopback's for `localhost`, or `None` for a name to look up.
    ///
    /// They aren't checked: `addresses::reachable` says
    /// which may be connected to, as it does of a lookup's.
    ///
    /// `localhost` is never looked up: a resolver can ask another machine
    /// for it, as glibc's does for `localhost.`, which `/etc/hosts` doesn't
    /// list.
    pub fn own_addresses(&self) -> Option<Vec<IpAddr>> {
        match self.granted_host() {
            Host::Domain(name) if name == LOCALHOST => {
                Some(vec![Ipv6Addr::LOCALHOST.into(), Ipv4Addr::LOCALHOST.into()])
            }
            Host::Domain(_) => None,
            Host::Ipv4(address) => Some(vec![address.into()]),
            Host::Ipv6(address) => Some(vec![address.into()]),
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.granted_host(), self.port)
    }
}

/// Why a string isn't a host a handle can be given.
///
/// None keeps the string. A [`Self::Glob`]'s alone may be printed: it reads as
/// a host and a port, so it has no part a URL's credentials go in, and
/// [`Hosts::granted`] finds none in a list where any item has an `@`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFault {
    /// It's empty.
    Empty,
    /// It starts with a scheme and `://`.
    Scheme,
    /// It holds what ends a URL's host, marks what's before it as
    /// credentials, or is no part of one: a delimiter, white space, or a
    /// control character.
    MoreThanAHost,
    /// What follows its host's colon isn't a number up to 65535.
    Port,
    /// It's an IPv6 address without its brackets.
    UnbracketedIpv6,
    /// Its host holds a `*`, percent-encoded or not, which a reader could
    /// take for a glob, where every host is exact.
    Glob,
    /// It's no `hostname` or `hostname:port`, for any other reason, or it's a
    /// name holding a `=` that a run was to be granted ([`Hosts::granted`]).
    NotAHost,
}

/// Why an item isn't one a run can be granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantFault {
    Host(HostFault),
    /// It's a host on this port, which Fetch blocks, so it would grant
    /// nothing. [`Hosts::narrow`] takes one.
    BlockedPort(u16),
}

/// The item at `index` can't be granted. Its text isn't kept, as an
/// [`InvalidHost`]'s isn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidGrant {
    pub index: usize,
    pub fault: GrantFault,
}

/// The string at `index` isn't a host. It isn't kept: what isn't a host can
/// be a URL, credentials and all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidHost {
    pub index: usize,
    pub fault: HostFault,
}

/// Why [`Hosts::narrow`] made no set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NarrowRefusal {
    Invalid(InvalidHost),
    /// A host the set doesn't hold.
    NotGranted(NetRefusal),
}

#[cfg(test)]
mod tests;
