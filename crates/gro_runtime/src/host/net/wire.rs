//! The messages of the control pair between a run and its network helper, each
//! one packet.
//!
//! A connection has a slot, one of [`CONNECTION_LIMIT`], from the run's request
//! to the helper's last word on it. A request brings one descriptor, an end of a
//! unix stream pair the run made, whose other end is the run's connection. The
//! helper answers once: refused, which is its last word, or connected, from where
//! it relays the connection over that stream. It then says how the server's side
//! ended, before the stream does, and that it has closed, its last word.
//!
//! A run that gives up on a connection closes its end of the stream, whether or
//! not the helper has answered, and the helper's last word is that it has closed.
//!
//! No message to the run brings a descriptor, and the helper's box holds no call
//! that could send one.
//!
//! The server's end has to be said here, since a unix stream's close looks the
//! same whether the server finished or was cut off: a stream that ends with
//! nothing said was cut.
//!
//! What the run sends is hostile. A request is a slot, a kind, a port, and a
//! host, nothing in it is allocated by a length it declares, and bytes that
//! aren't one are no request, for which the helper ends. A host needn't be
//! spelled as `url` would: the bytes checked against the grant are the bytes
//! looked up, and every address is checked after.
//!
//! What the helper sends is read as strictly, since a server it reads from
//! could have taken it over.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use url::Host;

use super::addresses::AddressRefusal;
use super::connect::{ConnectFailure, NAME_LIMIT};
use super::hosts::Endpoint;

/// The most connections a run has through its helper at a time, those being made
/// among them.
pub const CONNECTION_LIMIT: usize = 256;

/// The longest message either way.
pub const MESSAGE_LIMIT: usize = 512;

/// The longest text a message carries, the rest cut.
const TEXT_LIMIT: usize = MESSAGE_LIMIT - 8;

/// One connection's place, below [`CONNECTION_LIMIT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot(u8);

// a byte names every slot and nothing else
const _: () = assert!(CONNECTION_LIMIT == 1 << u8::BITS);

impl Slot {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..=u8::MAX).map(Self)
    }

    pub fn index(self) -> usize {
        self.0.into()
    }
}

/// What a request asks for: a connection's plaintext, `http:`'s.
///
/// TLS is a kind of its own, whose certificate the helper checks against the
/// request's host.
const PLAIN: u8 = 0;

/// The kinds of host in a message.
const NAME: u8 = 0;
const V4: u8 = 4;
const V6: u8 = 6;

/// A connection asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub slot: Slot,
    pub endpoint: Endpoint,
}

impl Request {
    /// Its bytes, or `None` for a name longer than [`NAME_LIMIT`], which has no
    /// request.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut bytes = vec![self.slot.0, PLAIN];
        bytes.extend(self.endpoint.port.to_le_bytes());
        match &self.endpoint.host {
            Host::Domain(name) if name.len() > NAME_LIMIT => return None,
            Host::Domain(name) => {
                bytes.push(NAME);
                bytes.extend(name.bytes());
            }
            Host::Ipv4(address) => push_address(&mut bytes, IpAddr::V4(*address)),
            Host::Ipv6(address) => push_address(&mut bytes, IpAddr::V6(*address)),
        }
        Some(bytes)
    }

    /// The request `bytes` are, if they're one.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let [slot, PLAIN, port @ ..] = bytes else {
            return None;
        };
        let (port, host) = port.split_first_chunk()?;
        let host = match host {
            // printable ASCII, as `url` gives every name
            [NAME, name @ ..]
                if (1..=NAME_LIMIT).contains(&name.len())
                    && name.iter().all(u8::is_ascii_graphic) =>
            {
                Host::Domain(String::from_utf8(name.to_vec()).ok()?)
            }
            [NAME, ..] => return None,
            address => match take_address(address)? {
                (IpAddr::V4(address), []) => Host::Ipv4(address),
                (IpAddr::V6(address), []) => Host::Ipv6(address),
                _ => return None,
            },
        };
        Some(Self {
            slot: Slot(*slot),
            endpoint: Endpoint {
                host,
                port: u16::from_le_bytes(*port),
            },
        })
    }
}

/// How the server's side of a connection ended: as it should, or by the error
/// of this number.
pub type ServerEnd = Result<(), i32>;

/// What the helper says of one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// There's none, and why: its last word.
    Refused(ConnectFailure),
    /// It's made, to this address.
    Connected(SocketAddr),
    /// The server's side ended, before the stream does.
    ServerEnded(ServerEnd),
    /// It has closed, or the run gave up on it before it was made: its last word.
    Closed,
}

/// The tags of a [`Reply`], in a message's second byte.
mod tag {
    pub const CONNECTED: u8 = 0;
    pub const SERVER_ENDED: u8 = 1;
    pub const SERVER_CUT: u8 = 2;
    pub const CLOSED: u8 = 3;
    pub const NOT_GRANTED: u8 = 4;
    pub const BLOCKED_PORT: u8 = 5;
    pub const ADDRESS: u8 = 6;
    pub const LOOKUP: u8 = 7;
    pub const CONNECT: u8 = 8;
    pub const LOOKUP_TIME: u8 = 9;
    pub const CONNECT_TIME: u8 = 10;
    pub const NAME_TOO_LONG: u8 = 11;
    pub const NO_ADDRESS: u8 = 12;
    pub const UNMADE: u8 = 13;
}

impl Reply {
    /// The bytes of this, said of `slot`'s connection.
    pub fn encode(&self, slot: Slot) -> Vec<u8> {
        let mut bytes = vec![slot.0];
        match self {
            Self::Connected(address) => {
                bytes.push(tag::CONNECTED);
                push_socket_address(&mut bytes, *address);
            }
            Self::ServerEnded(Ok(())) => bytes.push(tag::SERVER_ENDED),
            Self::ServerEnded(Err(errno)) => {
                bytes.push(tag::SERVER_CUT);
                bytes.extend(errno.to_le_bytes());
            }
            Self::Closed => bytes.push(tag::CLOSED),
            Self::Refused(failure) => match failure {
                ConnectFailure::NotGranted => bytes.push(tag::NOT_GRANTED),
                ConnectFailure::BlockedPort => bytes.push(tag::BLOCKED_PORT),
                ConnectFailure::Address(refused) => {
                    bytes.push(tag::ADDRESS);
                    push_address(&mut bytes, refused.address);
                }
                ConnectFailure::Lookup { why, number } => {
                    bytes.push(tag::LOOKUP);
                    bytes.extend(number.to_le_bytes());
                    bytes.extend(cut(why).bytes());
                }
                ConnectFailure::Connect { address, errno } => {
                    bytes.push(tag::CONNECT);
                    bytes.extend(errno.to_le_bytes());
                    push_address(&mut bytes, *address);
                }
                ConnectFailure::Unmade(errno) => {
                    bytes.push(tag::UNMADE);
                    bytes.extend(errno.to_le_bytes());
                }
                ConnectFailure::NameTooLong => bytes.push(tag::NAME_TOO_LONG),
                ConnectFailure::NoAddress => bytes.push(tag::NO_ADDRESS),
                ConnectFailure::LookupTime => bytes.push(tag::LOOKUP_TIME),
                ConnectFailure::ConnectTime => bytes.push(tag::CONNECT_TIME),
            },
        }
        bytes
    }

    /// The reply `bytes` are, and whose, if they're one.
    pub fn decode(bytes: &[u8]) -> Option<(Slot, Self)> {
        let [slot, tag, rest @ ..] = bytes else {
            return None;
        };
        let (reply, rest) = match *tag {
            tag::CONNECTED => {
                let (address, rest) = take_socket_address(rest)?;
                (Self::Connected(address), rest)
            }
            tag::SERVER_ENDED => (Self::ServerEnded(Ok(())), rest),
            tag::SERVER_CUT => {
                let (errno, rest) = rest.split_first_chunk()?;
                (Self::ServerEnded(Err(i32::from_le_bytes(*errno))), rest)
            }
            tag::CLOSED => (Self::Closed, rest),
            tag => {
                let (failure, rest) = take_failure(tag, rest)?;
                (Self::Refused(failure), rest)
            }
        };
        rest.is_empty().then_some((Slot(*slot), reply))
    }
}

/// The failure of the tag `tag`, and what follows it in `bytes`.
fn take_failure(tag: u8, bytes: &[u8]) -> Option<(ConnectFailure, &[u8])> {
    Some(match tag {
        tag::NOT_GRANTED => (ConnectFailure::NotGranted, bytes),
        tag::BLOCKED_PORT => (ConnectFailure::BlockedPort, bytes),
        tag::ADDRESS => {
            let (address, rest) = take_address(bytes)?;
            (ConnectFailure::Address(AddressRefusal::of(address)), rest)
        }
        tag::LOOKUP => {
            let (number, why) = bytes.split_first_chunk()?;
            let why = String::from_utf8(why.to_vec()).ok()?;
            let number = i32::from_le_bytes(*number);
            (ConnectFailure::Lookup { why, number }, &[])
        }
        tag::CONNECT => {
            let (errno, rest) = bytes.split_first_chunk()?;
            let (address, rest) = take_address(rest)?;
            let errno = i32::from_le_bytes(*errno);
            (ConnectFailure::Connect { address, errno }, rest)
        }
        tag::UNMADE => {
            let (errno, rest) = bytes.split_first_chunk()?;
            (ConnectFailure::Unmade(i32::from_le_bytes(*errno)), rest)
        }
        tag::NAME_TOO_LONG => (ConnectFailure::NameTooLong, bytes),
        tag::NO_ADDRESS => (ConnectFailure::NoAddress, bytes),
        tag::LOOKUP_TIME => (ConnectFailure::LookupTime, bytes),
        tag::CONNECT_TIME => (ConnectFailure::ConnectTime, bytes),
        _ => return None,
    })
}

/// The helper's first message: that its box is up, or why it isn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started(pub Result<(), String>);

impl Started {
    pub fn encode(&self) -> Vec<u8> {
        match &self.0 {
            Ok(()) => vec![0],
            Err(why) => std::iter::once(1).chain(cut(why).bytes()).collect(),
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0] => Some(Self(Ok(()))),
            [1, why @ ..] => Some(Self(Err(String::from_utf8(why.to_vec()).ok()?))),
            _ => None,
        }
    }
}

/// `text`, cut at a character's start to fit in a message.
fn cut(text: &str) -> &str {
    &text[..text.floor_char_boundary(TEXT_LIMIT)]
}

fn push_address(bytes: &mut Vec<u8>, address: IpAddr) {
    match address {
        IpAddr::V4(address) => {
            bytes.push(V4);
            bytes.extend(address.octets());
        }
        IpAddr::V6(address) => {
            bytes.push(V6);
            bytes.extend(address.octets());
        }
    }
}

/// The address `bytes` start with, and what follows it.
fn take_address(bytes: &[u8]) -> Option<(IpAddr, &[u8])> {
    match bytes {
        [V4, rest @ ..] => {
            let (octets, rest) = rest.split_first_chunk::<4>()?;
            Some((Ipv4Addr::from(*octets).into(), rest))
        }
        [V6, rest @ ..] => {
            let (octets, rest) = rest.split_first_chunk::<16>()?;
            Some((Ipv6Addr::from(*octets).into(), rest))
        }
        _ => None,
    }
}

fn push_socket_address(bytes: &mut Vec<u8>, address: SocketAddr) {
    push_address(bytes, address.ip());
    bytes.extend(address.port().to_le_bytes());
}

/// The address and port `bytes` start with, and what follows them.
fn take_socket_address(bytes: &[u8]) -> Option<(SocketAddr, &[u8])> {
    let (address, rest) = take_address(bytes)?;
    let (port, rest) = rest.split_first_chunk()?;
    Some((SocketAddr::new(address, u16::from_le_bytes(*port)), rest))
}

#[cfg(test)]
mod tests;
