//! One connection, from an endpoint to a TCP stream: the grant checked, the
//! name looked up, each address it came to checked, and the connection made to
//! one of those that passed, never to the name again.
//!
//! It runs where the network is. For a run in its box that's the network
//! helper's process ([`helper`](super::helper)), where the checks are a
//! boundary: a run whose V8 has been taken over can't reach past them. For a run
//! in no box (`-A`) it's the run's own process, which could open a socket itself,
//! so there they're only the rules. So it is for the loopback a run's programs
//! listen on ([`Hosts::loopback`]), which a boxed run's process may reach too.
//!
//! No cap on how many it makes is here. A boxed run's is its helper's.
//!
//! `https:`'s TLS goes over that connection here too ([`tls`](super::tls)), for the
//! host the grant was asked for.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::net::{TcpSocket, TcpStream};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};
use url::Host;

use gro_sys::lookup_error_text;

use super::addresses::{AddressRefusal, Allowed, Reach, reachable};
use super::code::{self, LOOKUPS};
use super::dial::DirectStream;
use super::hosts::{Endpoint, Hosts};
use super::lookup::{Lookups, Unanswered};
use super::tls::{HandshakeFault, Tls, TlsStream};

/// The longest name DNS has, its trailing dot included.
pub const NAME_LIMIT: usize = 254;

/// How long connecting may take.
#[derive(Debug, Clone, Copy)]
pub struct TimeLimits {
    /// The lookup, the connection, and its TLS together, a wait for a thread to
    /// look the name up on included.
    pub connect: Duration,
    /// How long an address has before the next is tried beside it.
    pub next_address: Duration,
}

/// The limits a run has.
pub const TIME_LIMITS: TimeLimits = TimeLimits {
    connect: Duration::from_secs(10),
    // what RFC 8305 recommends
    next_address: Duration::from_millis(250),
};

/// What a connection is to carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    /// HTTP over TLS, the server known by its certificate.
    Https,
}

/// A connection made, plaintext to whoever has it.
#[derive(Debug)]
pub enum Server {
    Plain(DirectStream),
    Tls(Box<TlsStream>),
}

/// Why there's no connection. It has no text of its own, which
/// [`ConnectError`]'s names the endpoint in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectFailure {
    /// The run's hosts don't hold this one on its port.
    NotGranted,
    /// Fetch blocks the port.
    BlockedPort,
    /// The host is held, and not at any address it came to: the first.
    Address(AddressRefusal),
    /// The name is longer than any DNS has, and no resolver was asked for it.
    NameTooLong,
    /// The lookup gave no address.
    NoAddress,
    /// The lookup failed: why, in the C library's words, and the error's number,
    /// `getaddrinfo`'s own or the system's, or 0 for one it gave none of.
    Lookup { why: String, number: i32 },
    /// The limit came during the lookup.
    LookupTime,
    /// No address took a connection: the last to fail, and its error number.
    Connect { address: IpAddr, errno: i32 },
    /// The limit came after the lookup.
    ConnectTime,
    /// The connection was made, and its TLS wasn't.
    Handshake(HandshakeFault),
    /// The system's certificate authorities can't be read: the error's number.
    Authorities(i32),
    /// The file of them has none in it that can be read.
    NoAuthorities,
    /// The CPU lacks instructions the TLS here is made of.
    NoTlsCpu,
    /// Nothing was tried, since a process had no room for the connection, or for
    /// a thread to look its name up on: the error's number.
    Unmade(i32),
}

/// Why there's no connection to `endpoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectError {
    pub endpoint: Endpoint,
    pub failure: ConnectFailure,
}

/// Why a port Fetch blocks isn't connected to, whoever refuses it.
pub const BLOCKED_PORT: &str = "the port is one net.fetch never reaches";

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { endpoint, failure } = self;
        let host = endpoint.granted_host();
        let error = |errno: &i32| io::Error::from_raw_os_error(*errno);
        match failure {
            ConnectFailure::NotGranted => f.write_str("the host isn't one the run was granted"),
            ConnectFailure::BlockedPort => f.write_str(BLOCKED_PORT),
            ConnectFailure::Address(refusal) => write!(f, "{} is {refusal}", refusal.address),
            ConnectFailure::NameTooLong => f.write_str("the name is longer than a DNS name can be"),
            ConnectFailure::NoAddress => write!(f, "{host} has no address"),
            ConnectFailure::Lookup { why, .. } => write!(f, "failed to look up {host}: {why}"),
            ConnectFailure::LookupTime => write!(f, "looking up {host} took too long"),
            ConnectFailure::ConnectTime => write!(f, "connecting to {endpoint} took too long"),
            ConnectFailure::Connect { address, errno } if matches!(host, Host::Domain(_)) => {
                let error = error(errno);
                write!(f, "failed to connect to {endpoint} at {address}: {error}")
            }
            // the endpoint is the address, or none was tried
            ConnectFailure::Connect { errno, .. } | ConnectFailure::Unmade(errno) => {
                write!(f, "failed to connect to {endpoint}: {}", error(errno))
            }
            ConnectFailure::Handshake(fault) => fault.fmt_for(&host, f),
            ConnectFailure::Authorities(errno) => write!(
                f,
                "failed to read this machine's certificate authorities: {}",
                error(errno)
            ),
            ConnectFailure::NoAuthorities => {
                f.write_str("this machine's file of certificate authorities has none in it")
            }
            ConnectFailure::NoTlsCpu => f.write_str("https: needs a CPU with AVX2, ADX and AES-NI"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl ConnectFailure {
    /// Whether nothing listened at a loopback address, which no name but
    /// `localhost` comes to.
    pub const fn is_unheard_on_loopback(&self) -> bool {
        matches!(self, Self::Connect { address, errno: libc::ECONNREFUSED } if address.is_loopback())
    }

    /// The system's name for it, or `None` where it's no error of the system's.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::NotGranted
            | Self::BlockedPort
            | Self::Address(_)
            | Self::NameTooLong
            | Self::NoAddress
            | Self::Handshake(_)
            | Self::NoAuthorities
            | Self::NoTlsCpu => None,
            Self::Lookup { number, .. } => code::of_lookup(*number),
            Self::LookupTime | Self::ConnectTime => Some(code::TIMED_OUT),
            Self::Connect { errno, .. } | Self::Unmade(errno) | Self::Authorities(errno) => {
                code::of_errno(*errno)
            }
        }
    }
}

/// Where names are looked up.
#[derive(Debug)]
enum Names {
    /// The system's way, by `getaddrinfo`.
    System(Lookups),
    /// A test's own list, each answer as long in coming as `delay`, where a name
    /// not in it is never answered.
    #[cfg(test)]
    Listed {
        names: Vec<(&'static str, Vec<IpAddr>)>,
        delay: Duration,
    },
}

impl Names {
    async fn addresses(&self, name: &str) -> Result<Vec<IpAddr>, Unanswered> {
        match self {
            Self::System(lookups) => lookups.addresses(name).await,
            #[cfg(test)]
            Self::Listed { names, delay } => {
                match names.iter().find(|(listed, _)| *listed == name) {
                    Some((_, addresses)) => {
                        tokio::time::sleep(*delay).await;
                        Ok(addresses.clone())
                    }
                    None => std::future::pending().await,
                }
            }
        }
    }
}

/// What makes a run's connections: the hosts it was granted, and where their
/// names are looked up.
///
/// It makes as many at a time as it's asked for, in a boxed run's helper as in
/// the process of a run in no box (`-A`), which nothing else caps. The limits on
/// time are the same for both.
#[derive(Debug)]
pub struct Connector {
    hosts: Hosts,
    names: Names,
    tls: Tls,
    limits: TimeLimits,
}

impl Connector {
    pub fn new(hosts: Hosts, tls: Tls, limits: TimeLimits) -> Self {
        Self {
            hosts,
            names: Names::System(Lookups::new()),
            tls,
            limits,
        }
    }

    /// One that looks names up in `names` alone, each answered after `delay`.
    #[cfg(test)]
    pub const fn listed(
        hosts: Hosts,
        tls: Tls,
        limits: TimeLimits,
        names: Vec<(&'static str, Vec<IpAddr>)>,
        delay: Duration,
    ) -> Self {
        Self {
            hosts,
            names: Names::Listed { names, delay },
            tls,
            limits,
        }
    }

    #[cfg(test)]
    pub const fn tls(&self) -> &Tls {
        &self.tls
    }

    /// Makes a thread to look names up on, where one can be, so that a later
    /// lookup waits for it and doesn't fail for want of one.
    pub fn start_lookup_thread(&self) {
        // without it, each lookup tries again
        match &self.names {
            Names::System(lookups) => drop(lookups.start_thread()),
            #[cfg(test)]
            Names::Listed { .. } => {}
        }
    }

    /// Connects to `endpoint` for `scheme`, giving the address that took the
    /// connection, one that both the hosts it was granted and `within` reach.
    ///
    /// The certificate is asked for once the connection is made, and a server
    /// whose isn't good is the end of it: no other address is tried.
    ///
    /// A lookup that has begun can't be cancelled, so one that's given up on, by
    /// its limit or by dropping this, goes on, on a thread nothing waits for.
    pub async fn connect(
        &self,
        endpoint: &Endpoint,
        scheme: Scheme,
        within: Reach,
    ) -> Result<(Server, SocketAddr), ConnectFailure> {
        let reach = self
            .hosts
            .reach(endpoint)
            .ok_or(ConnectFailure::NotGranted)?;
        if endpoint.has_bad_port() {
            return Err(ConnectFailure::BlockedPort);
        }
        let tls = match scheme {
            Scheme::Http => None,
            Scheme::Https => Some(self.tls.to(&endpoint.granted_host())?),
        };
        let deadline = Instant::now() + self.limits.connect;
        let resolved = match endpoint.own_addresses() {
            Some(mut addresses) => {
                // a program that listens on loopback most often does so over IPv4
                if self.hosts.is_loopback() {
                    addresses.sort_by_key(IpAddr::is_ipv6);
                }
                addresses
            }
            None => timeout_at(deadline, self.look_up(&endpoint.host.to_string()))
                .await
                .unwrap_or(Err(ConnectFailure::LookupTime))?,
        };
        let allowed = reachable(resolved, reach)
            .and_then(|allowed| reachable(allowed.addresses().iter().copied(), within))
            .map_err(ConnectFailure::Address)?;
        timeout_at(deadline, async {
            let (stream, address) = self.connect_first(&allowed, endpoint.port).await?;
            let stream = DirectStream::new(stream);
            let server = match tls {
                None => Server::Plain(stream),
                Some(tls) => Server::Tls(Box::new(tls.handshake(stream, address.ip()).await?)),
            };
            Ok((server, address))
        })
        .await
        .unwrap_or(Err(ConnectFailure::ConnectTime))
    }

    /// The addresses `name` has, of either family, in the order they're to be
    /// tried in.
    async fn look_up(&self, name: &str) -> Result<Vec<IpAddr>, ConnectFailure> {
        if name.len() > NAME_LIMIT {
            return Err(ConnectFailure::NameTooLong);
        }
        self.names
            .addresses(name)
            .await
            .map_err(|error| match error {
                Unanswered::NoThread(error) => ConnectFailure::Unmade(errno(&error)),
                Unanswered::Failed(error) => {
                    let text = error.to_string();
                    let why = text.strip_prefix(STD_LOOKUP).unwrap_or(&text);
                    ConnectFailure::Lookup {
                        why: why.to_owned(),
                        number: error.raw_os_error().unwrap_or_else(|| lookup_number(why)),
                    }
                }
            })
    }

    /// The first of `allowed` to take a connection, each begun in turn: once the
    /// one before it has failed, or beside it once that has had its time.
    async fn connect_first(
        &self,
        allowed: &Allowed,
        port: u16,
    ) -> Result<(TcpStream, SocketAddr), ConnectFailure> {
        let mut last = ConnectFailure::NoAddress;
        let mut addresses = allowed.addresses().iter();
        // dropped with this, and each attempt with it
        let mut attempts = JoinSet::new();
        loop {
            if let Some(address) = addresses.next() {
                attempts.spawn(connect_one(SocketAddr::new(*address, port)));
            }
            let ended = if addresses.as_slice().is_empty() {
                attempts.join_next().await
            } else {
                match timeout(self.limits.next_address, attempts.join_next()).await {
                    Ok(ended) => ended,
                    Err(_) => continue,
                }
            };
            match ended {
                Some(Ok(Ok(connected))) => return Ok(connected),
                Some(Ok(Err(failure))) => last = failure,
                // an attempt neither panics nor is cancelled
                Some(Err(_)) => {}
                None => return Err(last),
            }
        }
    }
}

/// Connects to `address`.
async fn connect_one(address: SocketAddr) -> Result<(TcpStream, SocketAddr), ConnectFailure> {
    let socket = match address {
        SocketAddr::V4(_) => TcpSocket::new_v4(),
        SocketAddr::V6(_) => TcpSocket::new_v6(),
    };
    let stream = socket
        .map_err(|error| ConnectFailure::Unmade(errno(&error)))?
        .connect(address)
        .await
        .map_err(|error| ConnectFailure::Connect {
            address: address.ip(),
            errno: errno(&error),
        })?;
    // each write goes out as it's made; a kernel that refuses sends the same
    // bytes later
    let _ = stream.set_nodelay(true);
    Ok((stream, address))
}

/// `error`'s number, or `EIO` for one of no system call's.
pub fn errno(error: &io::Error) -> i32 {
    error.raw_os_error().unwrap_or(libc::EIO)
}

/// The number of `getaddrinfo`'s own error that's `why` in words, which are all
/// std gives of it, or 0 for one no code is for.
fn lookup_number(why: &str) -> i32 {
    LOOKUPS
        .iter()
        .map(|(number, _)| *number)
        .find(|number| lookup_error_text(*number).to_bytes() == why.as_bytes())
        .unwrap_or(0)
}

/// What std puts before the C library's reason for a lookup that failed.
const STD_LOOKUP: &str = "failed to lookup address information: ";

#[cfg(test)]
mod tests;
