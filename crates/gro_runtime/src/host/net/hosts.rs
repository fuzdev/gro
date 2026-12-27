//! The hosts a net handle reaches, and whether one holds a URL's.
//!
//! A host is granted as `hostname`, for any port, or `hostname:port`, for
//! one, and `url` is its parser, as it's a request's, so a grant spells a
//! name as a URL does: its case, IDNA, percent-encoding, and each form of an
//! IP address all come to one host. One trailing dot is dropped from a
//! name on both sides, so `example.com.` is `example.com`. The hosts are
//! compared as `url` types them, never as text, so a name that only looks
//! like an address isn't one.
//!
//! What's held is the host a URL names. Where that name leads is
//! [`addresses`](super::addresses)'s.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use url::{Host, Url};

/// The hosts a handle reaches.
///
/// It's made as what a run was granted, [`Hosts::every`] or [`Hosts::only`],
/// and from there by [`Hosts::narrow`] alone, so no set holds a host the one
/// it came from doesn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosts {
    held: Held,
    /// Whether the run was granted these hosts by name. A set narrowed from
    /// every host never is, so code that names one there gains nothing by it.
    named: bool,
}

/// What a [`Hosts`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    /// Every host, on every port.
    Every,
    /// These alone: none, when it's empty.
    Only(Arc<BTreeSet<HostGrant>>),
}

impl Hosts {
    /// Every host, on every port.
    pub const fn every() -> Self {
        Self {
            held: Held::Every,
            named: false,
        }
    }

    /// The set of exactly `granted`, as a run is granted hosts by name.
    pub fn only<'a>(granted: impl IntoIterator<Item = &'a str>) -> Result<Self, InvalidHost> {
        let only = granted
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                HostGrant::parse(text).map_err(|fault| InvalidHost { index, fault })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            held: Held::Only(Arc::new(only)),
            named: true,
        })
    }

    /// The set of exactly `requested`, each read and then checked, in order,
    /// so the first at fault is the one refused.
    pub fn narrow<'a>(
        &self,
        requested: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, NarrowRefusal> {
        let mut only = BTreeSet::new();
        for (index, text) in requested.into_iter().enumerate() {
            let grant = HostGrant::parse(text)
                .map_err(|fault| NarrowRefusal::Invalid(InvalidHost { index, fault }))?;
            if !self.holds(&grant.host, grant.port) {
                return Err(NarrowRefusal::NotHeld(grant));
            }
            only.insert(grant);
        }
        Ok(Self {
            held: Held::Only(Arc::new(only)),
            named: self.named,
        })
    }

    /// The endpoint `url` names, when it's http or https and this set holds
    /// its host.
    pub fn check(&self, url: &Url) -> Result<Endpoint, NotGranted> {
        // `url` gives every http and https URL a host and a port
        let ("http" | "https", Some(host), Some(port)) =
            (url.scheme(), url.host(), url.port_or_known_default())
        else {
            return Err(NotGranted::Scheme(url.scheme().to_owned()));
        };
        let endpoint = Endpoint {
            host: host.to_owned(),
            port,
            named: self.named,
        };
        if self.holds(&without_trailing_dot(&host), Some(port)) {
            Ok(endpoint)
        } else {
            Err(NotGranted::Host(endpoint))
        }
    }

    /// Whether `host` is held on `port`, or on every port for `None`.
    fn holds(&self, host: &Host, port: Option<u16>) -> bool {
        match &self.held {
            Held::Every => true,
            Held::Only(grants) => grants
                .iter()
                .any(|grant| grant.host == *host && (grant.port.is_none() || grant.port == port)),
        }
    }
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
    /// `text` as a host, refused first for anything `url` would drop without
    /// a word or read as more than a host.
    fn parse(text: &str) -> Result<Self, HostFault> {
        if text.contains('*') {
            return Err(HostFault::Glob);
        }
        // an empty port, which `url` reads as none
        if text.ends_with(':') || text.contains(ends_or_hides_a_host) {
            return Err(HostFault::NotAHost);
        }
        let http = Url::parse(&format!("http://{text}")).map_err(|_| HostFault::NotAHost)?;
        let https = Url::parse(&format!("https://{text}")).map_err(|_| HostFault::NotAHost)?;
        let host = http
            .host()
            .map(|host| without_trailing_dot(&host))
            .filter(|host| !matches!(host, Host::Domain(name) if name.is_empty()))
            .ok_or(HostFault::NotAHost)?;
        // one that only decoding shows, as `%2a` does
        if matches!(&host, Host::Domain(name) if name.contains('*')) {
            return Err(HostFault::Glob);
        }
        Ok(Self {
            host,
            // `url` drops a scheme's default port, so 80 shows only under
            // https, and 443 only under http
            port: http.port().or_else(|| https.port()),
        })
    }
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
fn without_trailing_dot(host: &Host<&str>) -> Host {
    match *host {
        Host::Domain(name) => Host::Domain(
            name.strip_suffix('.')
                .filter(|rest| !rest.ends_with('.'))
                .unwrap_or(name)
                .to_owned(),
        ),
        Host::Ipv4(address) => Host::Ipv4(address),
        Host::Ipv6(address) => Host::Ipv6(address),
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
    /// Whether the run was granted this host by name, rather than with every
    /// host.
    pub named: bool,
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

impl Endpoint {
    /// Whether Fetch blocks its port, granted or not.
    pub fn has_bad_port(&self) -> bool {
        BAD_PORTS.contains(&self.port)
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let host = match &self.host {
            Host::Domain(name) => Host::Domain(&**name),
            Host::Ipv4(address) => Host::Ipv4(*address),
            Host::Ipv6(address) => Host::Ipv6(*address),
        };
        write!(f, "{}:{}", without_trailing_dot(&host), self.port)
    }
}

/// Why a string isn't a host a handle can be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFault {
    /// It holds a `*`, which a reader could take for a glob, where every
    /// host is exact.
    Glob,
    /// It's no `hostname` or `hostname:port`.
    NotAHost,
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
    NotHeld(HostGrant),
}

/// Why a URL isn't one a set of hosts reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotGranted {
    /// Its scheme, given without its colon, is neither http nor https.
    Scheme(String),
    /// Its host isn't held on its port.
    Host(Endpoint),
}

#[cfg(test)]
mod tests;
