//! TLS servers on loopback, of the crates the runtime's own TLS is of, and their
//! certificates, which `tests/fixtures/tls/make.sh` makes.

use std::net::TcpStream;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{
    RootCertStore, ServerConfig, ServerConnection, StreamOwned, SupportedProtocolVersion,
};
use tokio::net::TcpSocket;

/// The bundle of the one authority these servers' certificates are to come from,
/// which no system has.
pub const AUTHORITY: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tls/authority.crt"
);

/// A server's certificate, each for `localhost`, `a.test`, and loopback's
/// addresses, but [`Self::OtherName`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certificate {
    Good,
    Expired,
    /// One whose first day is yet to come.
    Early,
    OtherName,
    /// One a server may not use.
    Client,
    /// One of an authority that isn't [`AUTHORITY`].
    Stranger,
    /// One of an authority under [`AUTHORITY`], and that one's after it.
    Chained,
    /// [`Self::Chained`]'s own alone, as a server sends it that was given half of
    /// what it needs.
    Unchained,
    /// One that's an authority's too, as `openssl req -x509` makes it.
    SelfSigned,
    /// One from itself that's no authority's, and that a server may not use.
    SelfClient,
}

impl Certificate {
    pub const fn pem(self) -> &'static [u8] {
        match self {
            Self::Good => include_bytes!("../../../../../tests/fixtures/tls/server.crt"),
            Self::Expired => include_bytes!("../../../../../tests/fixtures/tls/expired.crt"),
            Self::Early => include_bytes!("../../../../../tests/fixtures/tls/early.crt"),
            Self::OtherName => include_bytes!("../../../../../tests/fixtures/tls/other_name.crt"),
            Self::Client => include_bytes!("../../../../../tests/fixtures/tls/client.crt"),
            Self::Stranger => include_bytes!("../../../../../tests/fixtures/tls/stranger.crt"),
            Self::Chained => include_bytes!("../../../../../tests/fixtures/tls/chained.crt"),
            Self::Unchained => include_bytes!("../../../../../tests/fixtures/tls/unchained.crt"),
            Self::SelfSigned => include_bytes!("../../../../../tests/fixtures/tls/self_signed.crt"),
            Self::SelfClient => include_bytes!("../../../../../tests/fixtures/tls/self_client.crt"),
        }
    }
}

/// The key of every [`Certificate`].
pub const KEY: &[u8] = include_bytes!("../../../../../tests/fixtures/tls/server.key");

/// A server's end of a connection.
pub type TlsSocket = StreamOwned<ServerConnection, TcpStream>;

/// What a server is made of.
#[derive(Debug, Clone, Copy)]
pub struct Serving {
    pub certificate: Certificate,
    pub version: &'static SupportedProtocolVersion,
    /// Whether it takes no client without a certificate.
    pub asks_client: bool,
}

impl Default for Serving {
    fn default() -> Self {
        Self {
            certificate: Certificate::Good,
            version: &rustls::version::TLS13,
            asks_client: false,
        }
    }
}

impl Serving {
    /// Its config, for any number of connections.
    ///
    /// # Panics
    ///
    /// Panics if a fixture isn't what it should be.
    #[expect(clippy::unwrap_used, reason = "only a test calls it")]
    pub fn config(self) -> Arc<ServerConfig> {
        let provider = Arc::new(rustls_graviola::default_provider());
        let config = ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[self.version])
            .unwrap();
        let config = if self.asks_client {
            let mut authorities = RootCertStore::empty();
            let authority = CertificateDer::from_pem_file(AUTHORITY).unwrap();
            authorities.add(authority).unwrap();
            config.with_client_cert_verifier(
                WebPkiClientVerifier::builder_with_provider(authorities.into(), provider)
                    .build()
                    .unwrap(),
            )
        } else {
            config.with_no_client_auth()
        };
        let chain = CertificateDer::pem_slice_iter(self.certificate.pem())
            .map(Result::unwrap)
            .collect();
        let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
        let mut config = config.with_single_cert(chain, key).unwrap();
        // the first is what a client would get that asked for it
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Arc::new(config)
    }
}

/// The server's end of `stream`, whose handshake its first read or write makes.
///
/// # Panics
///
/// Panics if `config` can't serve.
#[expect(clippy::unwrap_used, reason = "only a test calls it")]
pub fn accept(config: &Arc<ServerConfig>, stream: TcpStream) -> TlsSocket {
    StreamOwned::new(ServerConnection::new(Arc::clone(config)).unwrap(), stream)
}

/// Says the end of `socket`'s side, as TLS has it.
pub fn close_notify(socket: &mut TlsSocket) {
    socket.conn.send_close_notify();
    // a client may have left
    while socket.conn.wants_write() && socket.conn.write_tls(&mut socket.sock).is_ok() {}
}

/// Has `stream`'s close be a reset, whatever it leaves unread.
///
/// # Panics
///
/// Panics if the socket can't be told so.
#[expect(clippy::unwrap_used, reason = "only a test calls it")]
pub fn reset_on_close(stream: &TcpStream) {
    let same = TcpSocket::from_std_stream(stream.try_clone().unwrap());
    same.set_zero_linger().unwrap();
}
