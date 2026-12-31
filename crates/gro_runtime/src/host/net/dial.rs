//! A run's way to a server: through its network helper ([`Link`]) for a run in
//! its box, and by a [`Connector`] in its own process for one in no box (`-A`),
//! where a helper would hold nothing back, and for the loopback a run's own
//! programs listen on, which its helper isn't on.
//!
//! What a connection gives and how it fails is the same for both, but for what
//! only a helper has: [`LinkError::Ended`], and its limit on how many are open,
//! past which the next waits. In no box they're held back by how many
//! descriptors the process may have open, and the one past that fails, with
//! [`ConnectFailure::Unmade`].

use std::io::{self, IoSlice};
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

use super::addresses::reachable;
use super::connect::{ConnectError, ConnectFailure, Connector, Scheme, Server};
use super::hosts::{Endpoint, Hosts};
use super::link::{Link, LinkError, LinkStream};
use super::tls::TlsStream;

/// What makes a run's connections.
#[derive(Debug)]
pub enum Dialer {
    Helper {
        link: Link,
        /// Whether the run's programs listen on a loopback of its own.
        apart: bool,
    },
    InProcess(Connector),
    /// None is made: the run's box refuses every internet socket, its programs'
    /// as its own.
    NoSockets,
}

impl Dialer {
    /// Connects to `endpoint` for `scheme`, as `hosts`, a handle's, reaches it, once
    /// its host and an address it came to are checked where the connection is made.
    ///
    /// A helper checks by the run's grant alone, which can reach further than a handle
    /// narrowed from it, so an address there's no lookup for is checked here first. A
    /// name it looks up is held to public addresses for every handle.
    pub async fn connect(
        &self,
        endpoint: &Endpoint,
        scheme: Scheme,
        hosts: &Hosts,
    ) -> Result<Connection, LinkError> {
        let refused = |failure| {
            LinkError::Connect(ConnectError {
                endpoint: endpoint.clone(),
                failure,
            })
        };
        let reach = hosts
            .reach(endpoint)
            .ok_or_else(|| refused(ConnectFailure::NotGranted))?;
        if let Some(own) = endpoint.own_addresses() {
            reachable(own, reach).map_err(|address| refused(ConnectFailure::Address(address)))?;
        }
        match self {
            Self::Helper { link, apart } => link
                .connect(endpoint, scheme)
                .await
                .map(Connection::Relayed)
                .map_err(|error| if *apart { error.apart() } else { error }),
            Self::InProcess(connector) => match connector.connect(endpoint, scheme, reach).await {
                Ok((Server::Plain(stream), _)) => Ok(Connection::Direct(stream)),
                Ok((Server::Tls(stream), _)) => Ok(Connection::Tls(stream)),
                Err(failure) => Err(refused(failure)),
            },
            Self::NoSockets => Err(LinkError::NoSockets),
        }
    }
}

/// A connection to a server, plaintext here. It reads as ended only where the
/// server ended it.
#[derive(Debug)]
pub enum Connection {
    Relayed(LinkStream),
    Direct(DirectStream),
    Tls(Box<TlsStream>),
}

/// A connection of the process it's made in.
///
/// The kernel tells a connection's reset once, to whichever call meets it first.
/// Where a write does, the read after it is told of an end, so the write's error
/// is kept for the read: a body that ends with its connection would else be cut
/// short and read as whole.
#[derive(Debug)]
pub struct DirectStream {
    stream: TcpStream,
    /// The error's number, once a write has met one that says the connection was
    /// cut.
    cut: Option<i32>,
}

impl DirectStream {
    pub const fn new(stream: TcpStream) -> Self {
        Self { stream, cut: None }
    }

    #[cfg(test)]
    pub const fn socket(&self) -> &TcpStream {
        &self.stream
    }

    /// Notes what a write came to.
    fn written(&mut self, written: io::Result<usize>) -> io::Result<usize> {
        if let Err(error) = &written {
            // a reset that came after the server's own end is `EPIPE`, and took
            // nothing from what the server sent
            let cut = error.raw_os_error().filter(|errno| *errno != libc::EPIPE);
            self.cut = self.cut.or(cut);
        }
        written
    }
}

impl AsyncRead for DirectStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        ready!(Pin::new(&mut self.stream).poll_read(cx, buffer))?;
        let is_end = buffer.filled().len() == before && buffer.remaining() > 0;
        Poll::Ready(match self.cut {
            Some(errno) if is_end => Err(io::Error::from_raw_os_error(errno)),
            _ => Ok(()),
        })
    }
}

impl AsyncWrite for DirectStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.stream).poll_write(cx, bytes));
        Poll::Ready(self.written(written))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.stream).poll_write_vectored(cx, parts));
        Poll::Ready(self.written(written))
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Relayed(stream) => Pin::new(stream).poll_read(cx, buffer),
            Self::Direct(stream) => Pin::new(stream).poll_read(cx, buffer),
            Self::Tls(stream) => Pin::new(stream).poll_read(cx, buffer),
        }
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Relayed(stream) => Pin::new(stream).poll_write(cx, bytes),
            Self::Direct(stream) => Pin::new(stream).poll_write(cx, bytes),
            Self::Tls(stream) => Pin::new(stream).poll_write(cx, bytes),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Relayed(stream) => Pin::new(stream).poll_write_vectored(cx, parts),
            Self::Direct(stream) => Pin::new(stream).poll_write_vectored(cx, parts),
            Self::Tls(stream) => Pin::new(stream).poll_write_vectored(cx, parts),
        }
    }

    fn is_write_vectored(&self) -> bool {
        match self {
            Self::Relayed(stream) => stream.is_write_vectored(),
            Self::Direct(stream) => stream.is_write_vectored(),
            Self::Tls(stream) => stream.is_write_vectored(),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Relayed(stream) => Pin::new(stream).poll_flush(cx),
            Self::Direct(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Relayed(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Direct(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

#[cfg(test)]
mod tests;
