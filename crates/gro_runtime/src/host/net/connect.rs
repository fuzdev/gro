//! One connection, from an endpoint to a TCP stream: the grant checked, the
//! name looked up, each address it came to checked, and the connection made to
//! one of those that passed, never to the name again.
//!
//! It runs where the network is. For a run in its box that's the network
//! helper's process ([`helper`](super::helper)), where the checks are a
//! boundary: a run whose V8 has been taken over can't reach past them. For a run
//! in no box (`-A`) it's the run's own process, which could open a socket itself,
//! so there they're only the rules.
//!
//! No cap on how many it makes is here. A boxed run's is its helper's.
//!
//! TLS goes over the stream this gives, in the same process.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs as _};
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};
use url::Host;

use super::addresses::{AddressRefusal, Allowed, reachable};
use super::hosts::{Endpoint, Hosts};

/// The longest name DNS has, its trailing dot included.
pub const NAME_LIMIT: usize = 254;

/// How long connecting may take.
#[derive(Debug, Clone, Copy)]
pub struct TimeLimits {
    /// The lookup and the connection together, a wait for a thread to look the
    /// name up on included.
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
    /// The lookup failed: why, in the C library's words.
    Lookup(String),
    /// The limit came during the lookup.
    LookupTime,
    /// No address took a connection: the last to fail, and its error number.
    Connect { address: IpAddr, errno: i32 },
    /// The limit came after the lookup.
    ConnectTime,
    /// Nothing was tried, since a process had no room for the connection: the
    /// error's number.
    Unmade(i32),
}

/// Why there's no connection to `endpoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectError {
    pub endpoint: Endpoint,
    pub failure: ConnectFailure,
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { endpoint, failure } = self;
        let host = endpoint.granted_host();
        let error = |errno: &i32| io::Error::from_raw_os_error(*errno);
        match failure {
            ConnectFailure::NotGranted => f.write_str("the host isn't one the run was granted"),
            ConnectFailure::BlockedPort => f.write_str("the port is one net.fetch never reaches"),
            ConnectFailure::Address(refusal) => write!(f, "{} is {refusal}", refusal.address),
            ConnectFailure::NameTooLong => f.write_str("the name is longer than a DNS name can be"),
            ConnectFailure::NoAddress => write!(f, "{host} has no address"),
            ConnectFailure::Lookup(why) => write!(f, "failed to look up {host}: {why}"),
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
        }
    }
}

impl std::error::Error for ConnectError {}

/// Where names are looked up.
#[derive(Debug)]
enum Names {
    /// The system's way, by `getaddrinfo`.
    System,
    /// A test's own list, each answer as long in coming as `delay`, where a name
    /// not in it is never answered.
    #[cfg(test)]
    Listed {
        names: Vec<(&'static str, Vec<IpAddr>)>,
        delay: Duration,
    },
}

impl Names {
    async fn addresses(&self, name: &str) -> io::Result<Vec<IpAddr>> {
        match self {
            Self::System => {
                let name = name.to_owned();
                // std asks for both families (`AF_UNSPEC`), so an IPv4 address
                // never comes back mapped, which the rules refuse. It asks for no
                // port, which goes with the address after it's checked
                // dropped with this, which takes one no thread has begun off the
                // queue
                let mut lookup = JoinSet::new();
                lookup.spawn_blocking(move || {
                    let found = (name.as_str(), 0).to_socket_addrs()?;
                    Ok(found.map(|address| address.ip()).collect())
                });
                lookup.join_next().await.unwrap_or(Ok(Ok(Vec::new())))?
            }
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
    limits: TimeLimits,
}

impl Connector {
    pub const fn new(hosts: Hosts, limits: TimeLimits) -> Self {
        Self {
            hosts,
            names: Names::System,
            limits,
        }
    }

    /// One that looks names up in `names` alone, each answered after `delay`.
    #[cfg(test)]
    pub const fn listed(
        hosts: Hosts,
        limits: TimeLimits,
        names: Vec<(&'static str, Vec<IpAddr>)>,
        delay: Duration,
    ) -> Self {
        Self {
            hosts,
            names: Names::Listed { names, delay },
            limits,
        }
    }

    /// Connects to `endpoint`, giving the address that took the connection.
    ///
    /// A lookup that has begun can't be cancelled, so one that's given up on, by
    /// its limit or by dropping this, goes on, on a thread of the runtime's
    /// blocking pool. Dropping the runtime waits for it, which
    /// `shutdown_background` doesn't.
    pub async fn connect(
        &self,
        endpoint: &Endpoint,
    ) -> Result<(TcpStream, SocketAddr), ConnectFailure> {
        let reach = self
            .hosts
            .reach(endpoint)
            .ok_or(ConnectFailure::NotGranted)?;
        if endpoint.has_bad_port() {
            return Err(ConnectFailure::BlockedPort);
        }
        let deadline = Instant::now() + self.limits.connect;
        let resolved = match endpoint.own_addresses() {
            Some(addresses) => addresses,
            None => timeout_at(deadline, self.look_up(&endpoint.host.to_string()))
                .await
                .unwrap_or(Err(ConnectFailure::LookupTime))?,
        };
        let allowed = reachable(resolved, reach).map_err(ConnectFailure::Address)?;
        timeout_at(deadline, self.connect_first(&allowed, endpoint.port))
            .await
            .unwrap_or(Err(ConnectFailure::ConnectTime))
    }

    /// The addresses `name` has, of either family, in the order they're to be
    /// tried in.
    async fn look_up(&self, name: &str) -> Result<Vec<IpAddr>, ConnectFailure> {
        if name.len() > NAME_LIMIT {
            return Err(ConnectFailure::NameTooLong);
        }
        self.names.addresses(name).await.map_err(|error| {
            let error = error.to_string();
            let why = error.strip_prefix(STD_LOOKUP).unwrap_or(&error);
            ConnectFailure::Lookup(why.to_owned())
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
    let stream = TcpStream::connect(address)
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

/// What std puts before the C library's reason for a lookup that failed.
const STD_LOOKUP: &str = "failed to lookup address information: ";

#[cfg(test)]
mod tests;
