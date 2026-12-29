//! TLS over a connection: what a run's `https:` takes ([`Tls`]), and the stream
//! it gives ([`TlsStream`]). It runs where the connection is made, a boxed run's
//! helper or the process of a run in no box.
//!
//! The server is known by its certificate, which has to name the host the grant
//! was asked for and come from an authority of the system's bundle. No program
//! turns that off, adds an authority, or picks a version or a cipher, and nothing
//! a request can say does. No variable is read for it either: `SSL_CERT_FILE`
//! and `NODE_EXTRA_CA_CERTS` name nothing here.
//!
//! Kind: a boundary between the network and the run, where the run is as it was
//! written. The adversary is whoever is between this machine and the server, the
//! asset what the two say. A run that has been taken over isn't held by it: it
//! can ask its helper for a plain connection to the same host and port, and speak
//! TLS of its own over that, or none.
//!
//! Its texts name the host asked for and never what a certificate says, since
//! any server writes its own.

use std::fmt;
use std::fs::File;
use std::io::{self, IoSlice, Read, Seek as _, Write};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{Resumption, WebPkiServerVerifier};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, DnsName, ServerName, UnixTime};
use rustls::{
    AlertDescription, CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct,
    OtherError, PeerIncompatible, RootCertStore, SignatureScheme,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use url::Host;

use super::connect::{ConnectFailure, errno};
use super::dial::DirectStream;
use crate::BINARY_NAME;

/// Where a system keeps its bundle of certificate authorities, one PEM file, the
/// first that's there taken: Debian's, Fedora's and its older one, openSUSE's, and
/// Alpine's.
const BUNDLES: [&str; 5] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
];

/// The largest bundle read, many times any system's.
const BUNDLE_LIMIT: u64 = 16 * 1024 * 1024;

/// The one protocol asked for over TLS.
const HTTP1: &[u8] = b"http/1.1";

/// Why a server's TLS handshake came to nothing, but for an error of the
/// connection's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeFault {
    Expired,
    NotYetValid,
    OtherName,
    /// The certificate is from no authority of the bundle's, or from itself, or
    /// the server left out one between it and theirs.
    Untrusted,
    /// The certificate is an authority's own, and isn't known to be from none of
    /// the bundle's.
    Authority,
    /// The certificate is no good for another reason.
    BadCertificate,
    /// The two have no version of TLS in common, or no cipher.
    NothingShared,
    /// The server refused, by this alert's number.
    Alert(u8),
    /// The connection closed first.
    Closed,
    /// What came isn't TLS, or breaks its rules.
    Garbage,
    /// No certificate can name the host, so none was asked for.
    Unnameable,
    /// Anything else.
    Other,
}

impl HandshakeFault {
    /// Says it of `host`.
    pub fn fmt_for(self, host: &Host, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expired => write!(f, "{host}'s certificate has expired"),
            Self::NotYetValid => write!(f, "{host}'s certificate isn't valid yet"),
            Self::OtherName => write!(f, "{host}'s certificate is for another name"),
            Self::Untrusted => write!(
                f,
                "{host}'s certificate isn't from an authority this machine trusts, or the server \
                 left out a certificate between them"
            ),
            Self::Authority => write!(
                f,
                "{host}'s certificate is a certificate authority's own, which {BINARY_NAME} \
                 doesn't take as a server's"
            ),
            Self::BadCertificate => write!(f, "{host}'s certificate isn't valid"),
            Self::NothingShared => {
                write!(f, "{host} and {BINARY_NAME} share no TLS version or cipher")
            }
            Self::Alert(number) => {
                write!(
                    f,
                    "{host} refused the TLS handshake with the alert {number}"
                )
            }
            Self::Closed => write!(f, "{host} closed the connection during the TLS handshake"),
            Self::Garbage => write!(f, "{host} answered the TLS handshake with invalid TLS"),
            Self::Unnameable => write!(f, "no certificate can name {host}"),
            Self::Other => write!(f, "the TLS handshake with {host} failed"),
        }
    }

    fn of(error: &rustls::Error) -> Self {
        use rustls::Error;
        match error {
            Error::InvalidCertificate(error) => match error {
                CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                    Self::Expired
                }
                CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
                    Self::NotYetValid
                }
                CertificateError::NotValidForName
                | CertificateError::NotValidForNameContext { .. } => Self::OtherName,
                CertificateError::UnknownIssuer => Self::Untrusted,
                CertificateError::Other(error) if error.0.is::<AuthoritysOwn>() => Self::Authority,
                _ => Self::BadCertificate,
            },
            Error::PeerIncompatible(
                PeerIncompatible::NoCipherSuitesInCommon
                | PeerIncompatible::ServerDoesNotSupportTls12Or13
                | PeerIncompatible::ServerTlsVersionIsDisabledByOurConfig,
            )
            | Error::AlertReceived(
                AlertDescription::ProtocolVersion | AlertDescription::InsufficientSecurity,
            ) => Self::NothingShared,
            Error::AlertReceived(alert) => Self::Alert((*alert).into()),
            error if is_garbage(error) => Self::Garbage,
            _ => Self::Other,
        }
    }
}

/// How TLS cut a connection it was up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StreamFault {
    /// The connection closed with no word from the server that it was through,
    /// which anyone on the way can bring about.
    #[error("the connection closed before the server ended it, so what came may be cut short")]
    Unclosed,
    /// The server gave up on it, by this alert's number.
    #[error("the server ended the connection with the TLS alert {0}")]
    Alert(u8),
    /// What came isn't TLS, or was changed on the way.
    #[error("the server sent invalid TLS")]
    Garbage,
}

impl StreamFault {
    fn of(error: &rustls::Error) -> Self {
        match error {
            rustls::Error::AlertReceived(alert) => Self::Alert((*alert).into()),
            _ => Self::Garbage,
        }
    }
}

impl From<StreamFault> for io::Error {
    fn from(fault: StreamFault) -> Self {
        Self::other(fault)
    }
}

/// Whether `error` is for bytes no server that speaks TLS sends.
const fn is_garbage(error: &rustls::Error) -> bool {
    use rustls::Error;
    matches!(
        error,
        Error::InappropriateMessage { .. }
            | Error::InappropriateHandshakeMessage { .. }
            | Error::InvalidMessage(_)
            | Error::DecryptError
            | Error::PeerMisbehaved(_)
            | Error::PeerSentOversizedRecord
    )
}

/// What the `https:` connections of a run are made with: the system's
/// certificate authorities, read at the first of them.
#[derive(Debug)]
pub struct Tls {
    bundles: Vec<PathBuf>,
    has_cpu: fn() -> bool,
    state: Mutex<State>,
}

#[derive(Debug)]
enum State {
    Unopened,
    /// The bundle, or the error's number where none could be opened.
    Opened(Result<File, i32>),
    Read(Arc<ClientConfig>),
}

impl Tls {
    /// The system's.
    pub fn system() -> Self {
        Self::of(
            BUNDLES.map(PathBuf::from).into(),
            graviola::util::is_cpu_supported,
        )
    }

    /// One that trusts the authorities of the first of `bundles` that's there, on
    /// a CPU that's fit where `has_cpu` says so.
    const fn of(bundles: Vec<PathBuf>, has_cpu: fn() -> bool) -> Self {
        Self {
            bundles,
            has_cpu,
            state: Mutex::new(State::Unopened),
        }
    }

    /// One that trusts the authorities in `bundle`.
    #[cfg(any(test, feature = "testing"))]
    pub fn trusting(bundle: PathBuf) -> Self {
        Self::of(vec![bundle], graviola::util::is_cpu_supported)
    }

    /// Opens the bundle and reads nothing of it, for a process that can't open
    /// one later. What it came to is said by whoever needs it.
    pub fn open(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        *state = State::Opened(open_first(&self.bundles));
    }

    /// What a handshake is made with. Asked again after a failure, it tries again.
    fn config(&self) -> Result<Arc<ClientConfig>, ConnectFailure> {
        // asked before anything of graviola's runs, which ends the process
        // without it
        if !(self.has_cpu)() {
            return Err(ConnectFailure::NoTlsCpu);
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let config = match &mut *state {
            State::Read(config) => return Ok(Arc::clone(config)),
            State::Unopened => open_first(&self.bundles).and_then(|mut file| read(&mut file)),
            State::Opened(Ok(file)) => read(file),
            State::Opened(Err(errno)) => Err(*errno),
        };
        let config = configure(&config.map_err(ConnectFailure::Authorities)?)?;
        *state = State::Read(Arc::clone(&config));
        Ok(config)
    }

    /// What a connection to `host` is to be made with, found before one is, so
    /// that a run that can have none asks nothing of the network.
    pub fn to(&self, host: &Host) -> Result<TlsTo, ConnectFailure> {
        let config = self.config()?;
        let name = match host {
            Host::Domain(name) => DnsName::try_from(name.as_str())
                .map(|name| ServerName::DnsName(name.to_owned()))
                .map_err(|_| ConnectFailure::Handshake(HandshakeFault::Unnameable))?,
            Host::Ipv4(address) => std::net::IpAddr::V4(*address).into(),
            Host::Ipv6(address) => std::net::IpAddr::V6(*address).into(),
        };
        Ok(TlsTo { config, name })
    }
}

/// The first of `bundles` that's there, or the error's number.
fn open_first(bundles: &[PathBuf]) -> Result<File, i32> {
    for bundle in bundles {
        match File::open(bundle) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            opened => return opened.map_err(|error| errno(&error)),
        }
    }
    Err(libc::ENOENT)
}

/// The whole of `bundle`, or the error's number.
fn read(bundle: &mut File) -> Result<Vec<u8>, i32> {
    let mut bytes = Vec::new();
    bundle
        .rewind()
        .and_then(|()| bundle.take(BUNDLE_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|error| errno(&error))?;
    if bytes.len() as u64 > BUNDLE_LIMIT {
        return Err(libc::EFBIG);
    }
    Ok(bytes)
}

/// What handshakes are made with where `bundle`'s authorities are trusted.
///
/// A certificate in it that can't be read is passed over, as systems' bundles
/// have had old ones that can't, and nothing it signed is trusted.
fn configure(bundle: &[u8]) -> Result<Arc<ClientConfig>, ConnectFailure> {
    let mut authorities = RootCertStore::empty();
    authorities.add_parsable_certificates(CertificateDer::pem_slice_iter(bundle).flatten());
    let authorities = Arc::new(authorities);
    let provider = Arc::new(rustls_graviola::default_provider());
    let verifier = WebPkiServerVerifier::builder_with_provider(
        Arc::clone(&authorities),
        Arc::clone(&provider),
    )
    .build()
    // the one way it fails with no revocation list
    .map_err(|_| ConnectFailure::NoAuthorities)?;
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| ConnectFailure::Handshake(HandshakeFault::Other))?
        // checked by rustls's own, whose refusals alone are read closer
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Verifier {
            verifier,
            authorities,
        }))
        .with_no_client_auth();
    config.alpn_protocols = vec![HTTP1.to_vec()];
    // a session resumed would tie one connection of a run to another
    config.resumption = Resumption::disabled();
    Ok(Arc::new(config))
}

/// rustls's check of a certificate, which refuses all it refuses, and says
/// which of them come from no authority that's trusted, and which are one's own.
///
/// A server's own certificate made as an authority's, as `openssl req -x509`
/// makes one, is refused for that before its issuer is looked for, by an error
/// whose type rustls doesn't name.
#[derive(Debug)]
struct Verifier {
    verifier: Arc<WebPkiServerVerifier>,
    authorities: Arc<RootCertStore>,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.verifier
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
            .map_err(|error| {
                if HandshakeFault::of(&error) != HandshakeFault::BadCertificate {
                    return error;
                }
                let Some(own) = Constrained::read(end_entity) else {
                    return error;
                };
                let is_unknown = own.self_issuer.is_some_and(|issuer| {
                    let mut trusted = self.authorities.roots.iter();
                    !trusted.any(|authority| authority.subject.as_ref() == issuer)
                });
                if is_unknown {
                    CertificateError::UnknownIssuer.into()
                } else if own.is_authority {
                    CertificateError::Other(OtherError(Arc::new(AuthoritysOwn))).into()
                } else {
                    error
                }
            })
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verifier
            .verify_tls12_signature(message, cert, dss)
            .map_err(keyless)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verifier
            .verify_tls13_signature(message, cert, dss)
            .map_err(keyless)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.verifier.supported_verify_schemes()
    }
}

/// `error` of a server's signature on the handshake, where the wrong one, which a
/// server without its certificate's key makes, is no fault of the certificate's.
fn keyless(error: rustls::Error) -> rustls::Error {
    if error == CertificateError::BadSignature.into() {
        rustls::Error::DecryptError
    } else {
        error
    }
}

/// A server's certificate is an authority's own.
#[derive(Debug, thiserror::Error)]
#[error("the certificate is an authority's own")]
struct AuthoritysOwn;

/// What a certificate says of whose it is.
#[derive(Debug, PartialEq, Eq)]
struct Constrained<'a> {
    /// The issuer it names, where that's its own subject.
    self_issuer: Option<&'a [u8]>,
    /// Whether it's to be an authority's.
    is_authority: bool,
}

impl<'a> Constrained<'a> {
    /// `None` where `certificate` can't be read.
    fn read(certificate: &'a [u8]) -> Option<Self> {
        const SEQUENCE: u8 = 0x30;
        const VERSION: u8 = 0xa0;
        // RFC 5280 §4.1
        let (_, certificate, _) = der_value(certificate)?;
        let (_, mut rest, _) = der_value(certificate)?;
        if rest.first() == Some(&VERSION) {
            rest = der_value(rest)?.2;
        }
        let (_, _serial, rest) = der_value(rest)?;
        let (_, _signature, rest) = der_value(rest)?;
        let (tag, issuer, rest) = der_value(rest)?;
        let (_, _validity, rest) = der_value(rest)?;
        let (_, subject, rest) = der_value(rest)?;
        let (_, _key, rest) = der_value(rest)?;
        Some(Self {
            self_issuer: (tag == SEQUENCE && issuer == subject).then_some(issuer),
            is_authority: is_authority(rest).unwrap_or(false),
        })
    }
}

/// Whether a certificate is an authority's by its basic constraints, `rest` what
/// follows its key. `None` where it has none that can be read.
fn is_authority(mut rest: &[u8]) -> Option<bool> {
    const EXTENSIONS: u8 = 0xa3;
    const BOOLEAN: u8 = 0x01;
    // RFC 5280 §4.2.1.9
    const BASIC_CONSTRAINTS: [u8; 3] = [0x55, 0x1d, 0x13];
    const TRUE: [u8; 3] = [BOOLEAN, 1, 0xff];
    let extensions = loop {
        let (tag, content, after) = der_value(rest)?;
        if tag == EXTENSIONS {
            break content;
        }
        rest = after;
    };
    let (_, mut extensions, _) = der_value(extensions)?;
    loop {
        let (_, extension, after) = der_value(extensions)?;
        let (_, id, value) = der_value(extension)?;
        if id == BASIC_CONSTRAINTS {
            let (tag, _, after) = der_value(value)?;
            let value = if tag == BOOLEAN { after } else { value };
            let (_, value, _) = der_value(value)?;
            let (_, constraints, _) = der_value(value)?;
            return Some(constraints.starts_with(&TRUE));
        }
        extensions = after;
    }
}

/// The tag and content of the DER value `bytes` start with, and what follows it.
fn der_value(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let [tag, length, rest @ ..] = bytes else {
        return None;
    };
    let (length, rest) = match *length {
        short @ 0..=0x7f => (usize::from(short), rest),
        0x81 => (usize::from(*rest.first()?), &rest[1..]),
        0x82 => {
            let (length, rest) = rest.split_first_chunk()?;
            (u16::from_be_bytes(*length).into(), rest)
        }
        // longer than a certificate's own message is
        _ => return None,
    };
    let (value, rest) = rest.split_at_checked(length)?;
    Some((*tag, value, rest))
}

/// What one connection's TLS is made with.
#[derive(Debug)]
pub struct TlsTo {
    config: Arc<ClientConfig>,
    /// The name its certificate is to have.
    name: ServerName<'static>,
}

impl TlsTo {
    /// Makes the handshake over `stream`, connected to `address`.
    pub async fn handshake(
        self,
        stream: DirectStream,
        address: std::net::IpAddr,
    ) -> Result<TlsStream, ConnectFailure> {
        let failed = |error: &rustls::Error| ConnectFailure::Handshake(HandshakeFault::of(error));
        let session =
            ClientConnection::new(self.config, self.name).map_err(|error| failed(&error))?;
        let mut stream = TlsStream {
            stream,
            session,
            fault: None,
        };
        std::future::poll_fn(|cx| stream.poll_handshake(cx))
            .await
            .map_err(|stopped| match stopped {
                Stopped::Connection(error) => ConnectFailure::Connect {
                    address,
                    errno: errno(&error),
                },
                Stopped::Closed => ConnectFailure::Handshake(HandshakeFault::Closed),
                Stopped::Tls(error) => failed(&error),
            })?;
        Ok(stream)
    }
}

/// What stopped TLS from reading on.
enum Stopped {
    Connection(io::Error),
    Closed,
    Tls(rustls::Error),
}

/// A connection over TLS, plaintext here.
///
/// It reads as ended only where the server said it was through. One that closed
/// and didn't say so was cut, for all this can tell, and is an error
/// ([`StreamFault`]) after every byte that came.
///
/// One task is to read and write it, since either may take the other's turn.
#[derive(Debug)]
pub struct TlsStream {
    stream: DirectStream,
    session: ClientConnection,
    /// What ended it, for each read after.
    fault: Option<StreamFault>,
}

impl TlsStream {
    fn poll_handshake(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Stopped>> {
        loop {
            // one that fails leaves what the server said of it to be read
            let sent = self.poll_send(cx);
            if !self.session.is_handshaking() {
                return sent.map(|_| Ok(()));
            }
            ready!(self.poll_receive(cx))?;
        }
    }

    /// Sends what's encrypted, ready once it all is.
    fn poll_send(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.session.wants_write() {
            let mut socket = Socket {
                stream: &mut self.stream,
                cx,
            };
            match self.session.write_tls(&mut socket) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
                Err(error) => return Poll::Ready(Err(error)),
                Ok(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                Ok(_) => {}
            }
        }
        Poll::Ready(Ok(()))
    }

    /// Reads some of what the server sent and decrypts what's whole of it.
    ///
    /// Called with nothing decrypted still unread, so what's held is a record or
    /// a handshake message at the most.
    fn poll_receive(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Stopped>> {
        let mut socket = Socket {
            stream: &mut self.stream,
            cx,
        };
        match self.session.read_tls(&mut socket) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
            Err(error) => return Poll::Ready(Err(Stopped::Connection(error))),
            Ok(0) => return Poll::Ready(Err(Stopped::Closed)),
            Ok(_) => {}
        }
        if let Err(error) = self.session.process_new_packets() {
            // the alert that says why, as far as it goes
            let _ = self.poll_send(cx);
            return Poll::Ready(Err(Stopped::Tls(error)));
        }
        Poll::Ready(Ok(()))
    }
}

/// The connection as rustls takes one, a call that would wait `WouldBlock`, its
/// task to be woken.
struct Socket<'a, 'b> {
    stream: &'a mut DirectStream,
    cx: &'a mut Context<'b>,
}

fn or_would_block<T>(polled: Poll<io::Result<T>>) -> io::Result<T> {
    match polled {
        Poll::Ready(done) => done,
        Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
    }
}

impl Read for Socket<'_, '_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut buffer = ReadBuf::new(buffer);
        or_would_block(Pin::new(&mut *self.stream).poll_read(self.cx, &mut buffer))?;
        Ok(buffer.filled().len())
    }
}

impl Write for Socket<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        or_would_block(Pin::new(&mut *self.stream).poll_write(self.cx, bytes))
    }

    fn write_vectored(&mut self, parts: &[IoSlice<'_>]) -> io::Result<usize> {
        or_would_block(Pin::new(&mut *self.stream).poll_write_vectored(self.cx, parts))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl AsyncRead for TlsStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if buffer.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            // what came before a fault is given before it
            let read = this.session.reader().read(buffer.initialize_unfilled());
            // an error is that there's nothing yet, or that there was a fault
            if let Ok(length) = read {
                buffer.advance(length);
                return Poll::Ready(Ok(()));
            }
            if let Some(fault) = this.fault {
                return Poll::Ready(Err(fault.into()));
            }
            match ready!(this.poll_receive(cx)) {
                Ok(()) => {}
                Err(Stopped::Connection(error)) => return Poll::Ready(Err(error)),
                Err(Stopped::Closed) => this.fault = Some(StreamFault::Unclosed),
                Err(Stopped::Tls(error)) => this.fault = Some(StreamFault::of(&error)),
            }
            // what TLS itself has to say back, a new key's; a write that fails says
            // so to whoever writes
            let _ = this.poll_send(cx);
        }
    }
}

impl AsyncWrite for TlsStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.poll_write_vectored(cx, &[IoSlice::new(bytes)])
    }

    /// Takes as much as rustls has room for, and sends what the connection takes
    /// of it, the rest with the next call.
    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let is_empty = parts.iter().all(|part| part.is_empty());
        loop {
            let length = this.session.writer().write_vectored(parts)?;
            let sent = this.poll_send(cx)?;
            if length > 0 || is_empty {
                return Poll::Ready(Ok(length));
            }
            // it had no room
            ready!(sent);
        }
    }

    fn is_write_vectored(&self) -> bool {
        true
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().poll_send(cx)
    }

    /// Tells the server there's no more, by TLS and then by TCP.
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        // once, however often it's called
        this.session.send_close_notify();
        ready!(this.poll_send(cx))?;
        Pin::new(&mut this.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests;
