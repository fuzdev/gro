//! Handshakes made and failed, and how each end of a connection reads, by both
//! dialers, against servers of the tests' own on loopback.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::thread::JoinHandle;
use std::time::Duration;

use gro_sys::helper::control_pair;
use rustls::SupportedProtocolVersion;
use rustls::pki_types::PrivateKeyDer;
use rustls::sign::{CertifiedKey, Signer, SigningKey, SingleCertAndKey};
use rustls::version::{TLS12, TLS13};
use rustls::{HandshakeKind, ServerConfig, SignatureAlgorithm};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::super::addresses::Reach;
use super::super::client::testing::tls_server::{
    AUTHORITY, Certificate, KEY, Serving, TlsSocket, accept, close_notify, reset_on_close,
};
use super::super::connect::{Connector, Scheme, Server, TIME_LIMITS, TimeLimits};
use super::super::dial::{Connection, Dialer};
use super::super::helper::ReadyHelper;
use super::super::helper::tests::serving;
use super::super::hosts::{Endpoint, Hosts};
use super::super::link::{Link, LinkError, WAIT_LIMIT};
use super::super::testing::{block_on, trusting_ours};
use super::*;

const VERSIONS: [&SupportedProtocolVersion; 2] = [&TLS12, &TLS13];

/// What's said of a certificate from no authority that's trusted.
const UNTRUSTED: &str = "isn't from an authority this machine trusts, or the server left out a \
                         certificate between them";

/// Far past what a server waits for that's coming.
const SOON: Duration = Duration::from_secs(20);

/// Has the next connection to a port, which it gives, be `serve`'s, on a thread
/// of its own.
fn once<R: Send + 'static>(
    serve: impl FnOnce(TcpStream) -> R + Send + 'static,
) -> (u16, JoinHandle<R>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = std::thread::spawn(move || serve(listener.accept().unwrap().0));
    (port, served)
}

fn endpoint(host: &str, port: u16) -> Endpoint {
    Endpoint {
        host: Host::parse(host).unwrap(),
        port,
    }
}

fn connector(tls: Tls, limits: TimeLimits) -> Connector {
    let names = ["a.test", "a.test.", "a-.test", "b.test"]
        .map(|name| (name, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]));
    Connector::listed(
        Hosts::unconfined(),
        tls,
        limits,
        names.into(),
        Duration::ZERO,
    )
}

/// What connecting to `host` by `https:` comes to, in this process.
async fn connect_by(
    connector: &Connector,
    host: &str,
    port: u16,
) -> Result<Server, ConnectFailure> {
    let endpoint = endpoint(host, port);
    let connected = connector
        .connect(&endpoint, Scheme::Https, Reach::Any)
        .await;
    connected.map(|(server, _)| server)
}

async fn connect(host: &str, port: u16) -> Result<Server, ConnectFailure> {
    connect_by(&connector(trusting_ours(), TIME_LIMITS), host, port).await
}

/// Runs `case` with a dialer of each kind, granted loopback.
fn on_each_dialer(case: &impl AsyncFn(&Dialer)) {
    let hosts = ["localhost", "127.0.0.1"];
    let in_process = Connector::new(Hosts::granted(hosts).unwrap(), trusting_ours(), TIME_LIMITS);
    block_on(case(&Dialer::InProcess(in_process)));
    let (ours, theirs) = control_pair().unwrap();
    block_on(async {
        let run = async {
            let link = Link::new(ReadyHelper(ours.into()), WAIT_LIMIT).unwrap();
            case(&Dialer::Helper { link, apart: false }).await;
        };
        let (served, ()) = tokio::join!(serving(theirs, &hosts), run);
        served.unwrap();
    });
}

async fn dial(dialer: &Dialer, port: u16) -> Result<Connection, LinkError> {
    let endpoint = endpoint("localhost", port);
    dialer
        .connect(&endpoint, Scheme::Https, &Hosts::unconfined())
        .await
}

/// All a connection gives, and how it was cut where it was.
async fn read_all(connection: &mut Connection) -> (Vec<u8>, Option<String>) {
    let mut bytes = Vec::new();
    let cut = connection.read_to_end(&mut bytes).await.err();
    (bytes, cut.map(|error| error.to_string()))
}

/// A certificate that isn't good is why there's no connection, told apart as far as
/// it's known to be, in the words of a run's error, and never with a code.
#[test]
fn a_certificate_s_fault_is_the_connection_s() {
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            for (certificate, why) in [
                (Certificate::Expired, "has expired"),
                (Certificate::Early, "isn't valid yet"),
                (Certificate::OtherName, "is for another name"),
                (Certificate::Client, "isn't valid"),
                (Certificate::Stranger, UNTRUSTED),
                (Certificate::Unchained, UNTRUSTED),
                (Certificate::SelfSigned, UNTRUSTED),
            ] {
                let serving = Serving {
                    certificate,
                    version,
                    asks_client: false,
                };
                let config = serving.config();
                let (port, served) = once(move |stream| accept(&config, stream).read(&mut [0]));
                let failed = dial(dialer, port).await.unwrap_err();
                assert_eq!(failed.to_string(), format!("localhost's certificate {why}"));
                assert_eq!(failed.code(), None);
                // told why, and sent nothing of a request
                let heard = served.join().unwrap().unwrap_err();
                assert!(
                    heard.to_string().contains("received fatal alert"),
                    "{heard}"
                );
            }
        }
    });
}

/// A certificate of an authority under a trusted one is good where the server
/// sends that authority's own.
#[test]
fn a_certificate_is_known_through_the_ones_sent_with_it() {
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            let serving = Serving {
                certificate: Certificate::Chained,
                version,
                asks_client: false,
            };
            let config = serving.config();
            let (port, served) = once(move |stream| {
                close_notify_after_read(&mut accept(&config, stream));
            });
            let mut connection = dial(dialer, port).await.unwrap();
            connection.write_all(b"a").await.unwrap();
            assert_eq!(read_all(&mut connection).await, (vec![], None));
            served.join().unwrap();
        }
    });
}

/// A key that signs what it isn't given, as whoever has a server's certificate and
/// not its key can do no better than.
#[derive(Debug)]
struct NoKey(Arc<dyn SigningKey>);

#[derive(Debug)]
struct NoSigner(Box<dyn Signer>);

impl SigningKey for NoKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        let signer = self.0.choose_scheme(offered)?;
        Some(Box::new(NoSigner(signer)))
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        self.0.algorithm()
    }
}

impl Signer for NoSigner {
    fn sign(&self, _message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        self.0.sign(b"another message")
    }

    fn scheme(&self) -> SignatureScheme {
        self.0.scheme()
    }
}

/// A server has to have the key of its certificate, which anyone can have a copy of.
#[test]
fn a_certificate_without_its_key_is_no_server_s() {
    let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
    let provider = rustls_graviola::default_provider();
    let key = provider.key_provider.load_private_key(key).unwrap();
    let certificate = CertificateDer::from_pem_slice(Certificate::Good.pem()).unwrap();
    let certified = CertifiedKey::new(vec![certificate], Arc::new(NoKey(key)));
    let resolver = Arc::new(SingleCertAndKey::from(certified));
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            let serving = Serving {
                version,
                ..Serving::default()
            };
            let mut config = ServerConfig::clone(&serving.config());
            config.cert_resolver = Arc::<SingleCertAndKey>::clone(&resolver);
            let config = Arc::new(config);
            let (port, served) = once(move |stream| accept(&config, stream).read(&mut [0]));
            assert_eq!(
                dial(dialer, port).await.unwrap_err().to_string(),
                "localhost answered the TLS handshake with invalid TLS",
                "{version:?}"
            );
            assert!(served.join().unwrap().is_err());
        }
    });
}

/// A certificate from itself that the machine trusts is refused for being an
/// authority's own, where it is, and never for its issuer.
#[test]
fn a_trusted_authority_s_own_certificate_is_told_apart() {
    for (certificate, file, fault) in [
        (
            Certificate::SelfSigned,
            "self_signed.crt",
            HandshakeFault::Authority,
        ),
        (
            Certificate::SelfClient,
            "self_client.crt",
            HandshakeFault::BadCertificate,
        ),
    ] {
        for version in VERSIONS {
            let serving = Serving {
                certificate,
                version,
                asks_client: false,
            };
            let config = serving.config();
            let (port, _served) = once(move |stream| accept(&config, stream).read(&mut [0]));
            let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tls");
            let tls = Tls::trusting(PathBuf::from(fixtures).join(file));
            let connector = connector(tls, TIME_LIMITS);
            assert_eq!(
                block_on(connect_by(&connector, "localhost", port)).unwrap_err(),
                ConnectFailure::Handshake(fault)
            );
        }
    }
}

/// The server is asked for the name as the grant holds it, and an address by no
/// name, in HTTP/1.1 whatever it would rather speak.
#[test]
fn a_server_is_asked_for_by_its_name() {
    for version in VERSIONS {
        for (host, name) in [
            ("a.test", Some("a.test")),
            ("a.test.", Some("a.test")),
            ("localhost", Some("localhost")),
            ("127.0.0.1", None),
        ] {
            let serving = Serving {
                version,
                ..Serving::default()
            };
            let config = serving.config();
            let (port, served) = once(move |stream| {
                let mut socket = accept(&config, stream);
                socket.write_all(b"answer").unwrap();
                close_notify(&mut socket);
                let conn = &socket.conn;
                (
                    conn.server_name().map(str::to_owned),
                    conn.alpn_protocol().map(<[u8]>::to_vec),
                    conn.protocol_version(),
                )
            });
            block_on(async {
                let Server::Tls(mut stream) = connect(host, port).await.unwrap() else {
                    panic!("{host} is plain");
                };
                let mut read = Vec::new();
                stream.read_to_end(&mut read).await.unwrap();
                assert_eq!(read, b"answer");
            });
            assert_eq!(
                served.join().unwrap(),
                (
                    name.map(str::to_owned),
                    Some(HTTP1.to_vec()),
                    Some(version.version)
                ),
                "{host}"
            );
        }
    }
}

/// Each connection makes a handshake of its own, though the server would take up
/// the last one's.
#[test]
fn no_connection_resumes_another_s() {
    for version in VERSIONS {
        let serving = Serving {
            version,
            ..Serving::default()
        };
        let config = serving.config();
        let connector = connector(trusting_ours(), TIME_LIMITS);
        for _ in 0..2 {
            let config = Arc::clone(&config);
            let (port, served) = once(move |stream| {
                let mut socket = accept(&config, stream);
                close_notify_after_read(&mut socket);
                socket.conn.handshake_kind()
            });
            block_on(async {
                let Server::Tls(mut stream) = connect_by(&connector, "a.test", port).await.unwrap()
                else {
                    panic!("it's plain");
                };
                stream.write_all(b"a").await.unwrap();
                stream.read_to_end(&mut Vec::new()).await.unwrap();
            });
            assert_eq!(served.join().unwrap(), Some(HandshakeKind::Full));
        }
    }
}

/// An address is known by the certificate's addresses, and a name by its names.
#[test]
fn an_address_is_no_name() {
    let config = Serving::default().config();
    let (listener, port) = {
        let listener = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    };
    let served = std::thread::spawn(move || {
        let mut socket = accept(&config, listener.accept().unwrap().0);
        close_notify_after_read(&mut socket);
    });
    block_on(async { drop(connect("[::1]", port).await.unwrap()) });
    served.join().unwrap();

    let config = Serving::default().config();
    let (port, _served) = once(move |stream| accept(&config, stream).read(&mut [0]));
    assert_eq!(
        block_on(connect("b.test", port)).unwrap_err(),
        ConnectFailure::Handshake(HandshakeFault::OtherName)
    );
}

fn close_notify_after_read(socket: &mut TlsSocket) {
    let _ = socket.read(&mut [0]);
    close_notify(socket);
}

/// What a server says that's no handshake, each by its own failure.
#[test]
fn a_handshake_s_fault_is_the_connection_s() {
    // a `ServerHello` of TLS 1.1, with a cipher it had
    let old_hello = [
        &[0x16, 3, 2, 0, 42, 2, 0, 0, 38, 3, 2][..],
        &[7; 32],
        &[0, 0, 0x2f, 0],
    ]
    .concat();
    // the same of TLS 1.2, with a cipher nobody asked for
    let odd_hello = [
        &[0x16, 3, 3, 0, 42, 2, 0, 0, 38, 3, 3][..],
        &[7; 32],
        &[0, 0, 0x2f, 0],
    ]
    .concat();
    let alert = |number| vec![0x15, 3, 3, 0, 2, 2, number];
    on_each_dialer(&async |dialer: &Dialer| {
        for (said, why) in [
            (
                vec![],
                "localhost closed the connection during the TLS handshake",
            ),
            (
                odd_hello[..20].to_vec(),
                "localhost closed the connection during the TLS handshake",
            ),
            (
                alert(70),
                "localhost and gro share no TLS version or cipher",
            ),
            (
                alert(71),
                "localhost and gro share no TLS version or cipher",
            ),
            (
                alert(40),
                "localhost refused the TLS handshake with the alert 40",
            ),
            (
                alert(112),
                "localhost refused the TLS handshake with the alert 112",
            ),
            (
                old_hello.clone(),
                "localhost and gro share no TLS version or cipher",
            ),
            (
                odd_hello.clone(),
                "localhost answered the TLS handshake with invalid TLS",
            ),
            (
                b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec(),
                "localhost answered the TLS handshake with invalid TLS",
            ),
        ] {
            let (port, _served) = once(move |mut stream| {
                // the whole of its hello, or the close would be a reset
                read_record(&mut stream);
                stream.write_all(&said).unwrap();
            });
            let failed = dial(dialer, port).await.unwrap_err();
            assert_eq!((&*failed.to_string(), failed.code()), (why, None));
        }

        // the system's own keeps its name
        let (port, _served) = once(|mut stream| {
            read_record(&mut stream);
            reset_on_close(&stream);
        });
        let failed = dial(dialer, port).await.unwrap_err();
        assert_eq!(
            failed.to_string(),
            format!(
                "failed to connect to localhost:{port} at 127.0.0.1: \
                 Connection reset by peer (os error 104)"
            )
        );
        assert_eq!(failed.code(), Some("ECONNRESET"));
    });
}

/// A record's bytes, read off `stream`.
fn read_record(stream: &mut TcpStream) {
    let mut head = [0; 5];
    stream.read_exact(&mut head).unwrap();
    let length = u16::from_be_bytes([head[3], head[4]]);
    stream.read_exact(&mut vec![0; length.into()]).unwrap();
}

/// The handshake is within the limit connecting has, and a server that never
/// answers is given up on.
#[test]
fn a_handshake_is_within_the_limit() {
    let (port, served) = once(|mut stream| stream.read_to_end(&mut Vec::new()));
    let limits = TimeLimits {
        connect: Duration::from_millis(300),
        ..TIME_LIMITS
    };
    let connector = connector(trusting_ours(), limits);
    assert_eq!(
        block_on(connect_by(&connector, "a.test", port)).unwrap_err(),
        ConnectFailure::ConnectTime
    );
    // it's closed, too
    served.join().unwrap().unwrap();
}

/// How a server's end of its side goes.
#[derive(Debug, Clone, Copy)]
enum End {
    /// It says so.
    Said,
    /// TCP's alone.
    Unsaid,
    /// Unsaid, within a record.
    Within,
    Reset,
    /// A record nobody encrypted.
    Garbage,
}

/// Only a server that says it's through has ended. Whatever else ends the
/// connection is a cut, after every byte that came.
#[test]
fn an_end_nobody_said_is_a_cut() {
    const UNSAID: &str =
        "the connection closed before the server ended it, so what came may be cut short";
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            for (end, cut) in [
                (End::Said, None),
                (End::Unsaid, Some(UNSAID)),
                (End::Within, Some(UNSAID)),
                (End::Reset, Some("Connection reset by peer (os error 104)")),
                (End::Garbage, Some("the server sent invalid TLS")),
            ] {
                let serving = Serving {
                    version,
                    ..Serving::default()
                };
                let config = serving.config();
                let (heard, hears) = std::sync::mpsc::channel();
                let (port, served) = once(move |stream| {
                    let mut socket = accept(&config, stream);
                    socket.read_exact(&mut [0; 3]).unwrap();
                    socket.write_all(b"answer").unwrap();
                    match end {
                        End::Said => close_notify(&mut socket),
                        End::Unsaid => {}
                        End::Within => socket.sock.write_all(&[0x17, 3, 3, 0, 40, 1, 2]).unwrap(),
                        End::Garbage => {
                            let record = [&[0x17, 3, 3, 0, 40][..], &[1; 40]].concat();
                            socket.sock.write_all(&record).unwrap();
                        }
                        // which takes what the client hasn't read with it
                        End::Reset => {
                            hears.recv().unwrap();
                            reset_on_close(&socket.sock);
                        }
                    }
                });
                let mut connection = dial(dialer, port).await.unwrap();
                connection.write_all(b"ask").await.unwrap();
                connection.flush().await.unwrap();
                let mut answer = [0; 6];
                connection.read_exact(&mut answer).await.unwrap();
                // all but a reset has gone by already
                let _ = heard.send(());
                let (rest, read) = read_all(&mut connection).await;
                assert_eq!(
                    (&answer, &*rest, read.as_deref()),
                    (b"answer", &b""[..], cut),
                    "{end:?} {version:?}"
                );
                // and again
                assert_eq!(connection.read(&mut [0]).await.is_err(), cut.is_some());
                served.join().unwrap();
            }
        }
    });
}

/// A server that answers in full, says so, and closes with the rest of the upload
/// unread, which resets the connection, has still said all of its answer.
#[test]
fn an_answer_is_whole_whatever_became_of_the_upload() {
    let upload = vec![0; 16 << 20];
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            let serving = Serving {
                version,
                ..Serving::default()
            };
            let config = serving.config();
            let (port, served) = once(move |stream| {
                // or the close would take back what says it's the end
                stream.set_nodelay(true).unwrap();
                let mut socket = accept(&config, stream);
                socket.read_exact(&mut [0; 3]).unwrap();
                socket.write_all(b"answer").unwrap();
                close_notify(&mut socket);
            });
            let mut connection = dial(dialer, port).await.unwrap();
            connection.write_all(&upload).await.unwrap_err();
            served.join().unwrap();
            assert_eq!(
                read_all(&mut connection).await,
                (b"answer".to_vec(), None),
                "{version:?}"
            );
        }
    });
}

/// A server that wants a certificate says so by an alert, which in TLS 1.3 comes
/// after the client's side of the handshake is done.
#[test]
fn an_alert_after_the_handshake_is_told() {
    on_each_dialer(&async |dialer: &Dialer| {
        let serving = Serving {
            asks_client: true,
            ..Serving::default()
        };
        let config = serving.config();
        let (port, _served) = once(move |stream| {
            let mut socket = accept(&config, stream);
            let _ = socket.read(&mut [0]);
            // open until the client has read why
            let _ = socket.sock.read_to_end(&mut Vec::new());
        });
        let mut connection = dial(dialer, port).await.unwrap();
        let (_, cut) = read_all(&mut connection).await;
        assert_eq!(
            cut.as_deref(),
            Some("the server ended the connection with the TLS alert 116")
        );
    });
}

/// Once the connection has room for no more, what it has taken is sent by a flush
/// alone, and by the end of the client's side before the end itself.
#[test]
fn a_full_connection_sends_all_it_took() {
    let bytes = vec![7; 1 << 16];
    on_each_dialer(&async |dialer: &Dialer| {
        for ends in [false, true] {
            let config = Serving::default().config();
            let (wrote, written) = std::sync::mpsc::channel();
            let (port, served) = once(move |stream| {
                let mut socket = accept(&config, stream);
                socket.read_exact(&mut [0; 1]).unwrap();
                let length: usize = written.recv().unwrap();
                socket.sock.set_read_timeout(Some(SOON)).unwrap();
                socket.read_exact(&mut vec![0; length - 1]).unwrap();
                if ends {
                    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                }
                close_notify(&mut socket);
            });
            let mut connection = dial(dialer, port).await.unwrap();
            let mut length = 0;
            // far past what a write there's room for takes
            let full = Duration::from_millis(300);
            while let Ok(taken) = tokio::time::timeout(full, connection.write(&bytes)).await {
                length += taken.unwrap();
            }
            wrote.send(length).unwrap();
            if ends {
                connection.shutdown().await.unwrap();
            } else {
                connection.flush().await.unwrap();
            }
            assert_eq!(read_all(&mut connection).await, (vec![], None), "{ends}");
            served.join().unwrap();
        }
    });
}

/// More than any buffer holds goes both ways at once, and the end of the client's
/// side is said and leaves the server's to go on.
#[test]
fn both_ways_carry_at_once() {
    const LENGTH: usize = 3 << 20;
    let bytes: Vec<u8> = (0..251).cycle().take(LENGTH).collect();
    let bytes = &bytes;
    on_each_dialer(&async |dialer: &Dialer| {
        for version in VERSIONS {
            let serving = Serving {
                version,
                ..Serving::default()
            };
            let config = serving.config();
            let (port, served) = once(move |stream| {
                let mut socket = accept(&config, stream);
                let mut asked = Vec::new();
                let mut part = [0; 1 << 14];
                loop {
                    match socket.read(&mut part).unwrap() {
                        // the client's end, said
                        0 => break,
                        length => {
                            asked.extend_from_slice(&part[..length]);
                            socket.write_all(&part[..length]).unwrap();
                        }
                    }
                }
                // and TCP's end behind it
                let limit = Some(Duration::from_secs(20));
                socket.sock.set_read_timeout(limit).unwrap();
                assert_eq!(socket.sock.read(&mut [0]).unwrap(), 0);
                socket.write_all(b"after").unwrap();
                close_notify(&mut socket);
                asked
            });
            let connection = dial(dialer, port).await.unwrap();
            let (mut reads, mut writes) = tokio::io::split(connection);
            let mut answer = Vec::new();
            let (read, written) = tokio::join!(reads.read_to_end(&mut answer), async {
                writes.write_all(bytes).await?;
                writes.shutdown().await
            });
            read.unwrap();
            written.unwrap();
            assert!(served.join().unwrap() == *bytes, "{version:?}");
            assert!(answer == [bytes, &b"after"[..]].concat(), "{version:?}");
        }
    });
}

/// A CPU that can't is a failure of the fetch, met before anything of the TLS
/// runs, and `http:` is nothing to it.
#[test]
fn a_cpu_that_can_t_fails_https_alone() {
    let tls = Tls::of(vec![AUTHORITY.into()], || false);
    let connector = connector(tls, TIME_LIMITS);
    let failure = block_on(connect_by(&connector, "a.test", 8443)).unwrap_err();
    assert_eq!(failure, ConnectFailure::NoTlsCpu);
    let (port, _served) = once(drop);
    let endpoint = endpoint("a.test", port);
    block_on(connector.connect(&endpoint, Scheme::Http, Reach::Any)).unwrap();
}

/// A directory of the test's own, removed as it's dropped.
struct Files(PathBuf);

impl Files {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gro_tls_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn with(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What `tls` has for a server, before it's asked anything.
fn made(tls: &Tls) -> Result<(), ConnectFailure> {
    tls.to(&Host::parse("a.test").unwrap()).map(drop)
}

/// The bundle is the first that's there, whatever's good in it is trusted, and one
/// that gives none fails each `https:` until it does.
#[test]
fn a_bundle_is_read_or_says_why() {
    let files = Files::new("bundles");
    let authority = std::fs::read(AUTHORITY).unwrap();
    let absent = files.0.join("absent");
    let cpu = graviola::util::is_cpu_supported;
    let of = |bundles: &[&PathBuf]| made(&Tls::of(bundles.iter().copied().cloned().collect(), cpu));

    let good = files.with("good", &authority);
    assert_eq!(of(&[&absent, &good]), Ok(()));
    let mixed = [
        &b"-----BEGIN CERTIFICATE-----\n!!\n-----END CERTIFICATE-----\n"[..],
        b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
        &*authority,
        b"-----BEGIN CERTIFICATE-----\nAAAA",
    ]
    .concat();
    assert_eq!(of(&[&files.with("mixed", &mixed)]), Ok(()));

    assert_eq!(
        of(&[&absent]),
        Err(ConnectFailure::Authorities(libc::ENOENT))
    );
    // there, and so not passed over, though it can't be opened
    let looped = files.0.join("looped");
    std::os::unix::fs::symlink(&looped, &looped).unwrap();
    assert_eq!(
        of(&[&looped, &good]),
        Err(ConnectFailure::Authorities(libc::ELOOP))
    );
    // there, and so not passed over for the good one after it
    let empty = files.with("empty", b"no certificate");
    assert_eq!(of(&[&empty, &good]), Err(ConnectFailure::NoAuthorities));
    assert_eq!(
        of(&[&files.0, &good]),
        Err(ConnectFailure::Authorities(libc::EISDIR))
    );
    let big = files.with("big", &authority);
    let file = File::options().write(true).open(&big).unwrap();
    file.set_len(BUNDLE_LIMIT + 1).unwrap();
    assert_eq!(of(&[&big]), Err(ConnectFailure::Authorities(libc::EFBIG)));

    let late = Tls::of(vec![absent.clone()], cpu);
    assert_eq!(made(&late), Err(ConnectFailure::Authorities(libc::ENOENT)));
    std::fs::write(&absent, &authority).unwrap();
    assert_eq!(made(&late), Ok(()));
}

/// Opened, a bundle needs its path no more, and one that wasn't there then isn't
/// looked for again.
#[test]
fn a_bundle_opened_is_read_by_its_descriptor() {
    let files = Files::new("opened");
    let authority = std::fs::read(AUTHORITY).unwrap();
    let path = files.with("bundle", &authority);
    let tls = Tls::trusting(path.clone());
    tls.open();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(made(&tls), Ok(()));
    let none = Tls::trusting(path.clone());
    none.open();
    std::fs::write(&path, &authority).unwrap();
    assert_eq!(made(&none), Err(ConnectFailure::Authorities(libc::ENOENT)));
}

/// `http:` opens no bundle, and `https:` reads one once.
#[test]
fn a_bundle_is_read_for_https_alone() {
    let connector = connector(Tls::trusting(AUTHORITY.into()), TIME_LIMITS);
    let state = || connector.tls().state.lock().unwrap();
    let (port, _served) = once(drop);
    let plain = endpoint("a.test", port);
    block_on(connector.connect(&plain, Scheme::Http, Reach::Any)).unwrap();
    assert!(matches!(*state(), State::Unopened));
    let first = connector.tls().config().unwrap();
    assert!(Arc::ptr_eq(&first, &connector.tls().config().unwrap()));
}

/// A host no certificate can name is asked nothing.
#[test]
fn a_host_no_certificate_names_isn_t_connected_to() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(
        block_on(connect("a-.test", port)).unwrap_err(),
        ConnectFailure::Handshake(HandshakeFault::Unnameable)
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}

/// What a certificate says of whose it is is read, and no part of one, or one with
/// any byte changed, ends the reading in a panic.
#[test]
fn whose_a_certificate_is_is_read_off_any_bytes() {
    let der = |certificate: Certificate| {
        CertificateDer::from_pem_slice(certificate.pem())
            .unwrap()
            .to_vec()
    };
    let own = der(Certificate::SelfSigned);
    let read = Constrained::read(&own).unwrap();
    assert!(read.self_issuer.unwrap().ends_with(b"localhost"));
    assert!(read.is_authority);
    let client = der(Certificate::SelfClient);
    let read = Constrained::read(&client).unwrap();
    assert!(read.self_issuer.is_some() && !read.is_authority);
    let good = der(Certificate::Good);
    let read = Constrained::read(&good).unwrap();
    assert!(read.self_issuer.is_none() && !read.is_authority);
    // one under another, the second its file holds
    let chain = CertificateDer::pem_slice_iter(Certificate::Chained.pem());
    let under = chain.last().unwrap().unwrap();
    let read = Constrained::read(&under).unwrap();
    assert!(read.self_issuer.is_none() && read.is_authority);
    for end in 0..own.len() {
        assert_eq!(Constrained::read(&own[..end]), None);
    }
    for at in 0..own.len() {
        for byte in [0, 0x30, 0x7f, 0x80, 0x81, 0x82, 0x83, 0xff] {
            let mut changed = own.clone();
            changed[at] = byte;
            let _ = Constrained::read(&changed);
        }
    }
}

/// An authority's own certificate is refused for being one where another authority
/// made it too.
#[test]
fn an_authority_s_own_under_another_is_told_apart() {
    let read = |pem| CertificateDer::pem_slice_iter(pem).last().unwrap().unwrap();
    let mut authorities = RootCertStore::empty();
    authorities
        .add(CertificateDer::from_pem_file(AUTHORITY).unwrap())
        .unwrap();
    let authorities = Arc::new(authorities);
    let provider = Arc::new(rustls_graviola::default_provider());
    let built = WebPkiServerVerifier::builder_with_provider(Arc::clone(&authorities), provider);
    let verifier = Verifier {
        verifier: built.build().unwrap(),
        authorities,
    };
    let name = DnsName::try_from("localhost").unwrap().into();
    let refused = verifier
        .verify_server_cert(
            &read(Certificate::Chained.pem()),
            &[],
            &name,
            &[],
            UnixTime::now(),
        )
        .unwrap_err();
    assert_eq!(HandshakeFault::of(&refused), HandshakeFault::Authority);
}

/// A certificate is an authority's by its basic constraints, critical or not,
/// whatever extensions and unique names are before them.
#[test]
fn an_authority_is_read_off_its_basic_constraints() {
    fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
        let content = parts.concat();
        [&[tag, u8::try_from(content.len()).unwrap()], &content[..]].concat()
    }
    let extension = |id: u8, critical: &[u8], value: &[u8]| {
        let id = der(0x06, &[&[0x55, 0x1d, id]]);
        der(0x30, &[&id, critical, &der(0x04, &[value])])
    };
    let extensions = |listed: &[&[u8]]| der(0xa3, &[&der(0x30, listed)]);
    let is_true = [1, 1, 0xff];
    let authority = der(0x30, &[&is_true, &[2, 1, 0]]);
    // the subject's key identifier, holding what would be constraints
    let other = extension(0x0e, &[], &authority);
    let critical = extension(0x13, &is_true, &authority);
    for (rest, expected) in [
        (extensions(&[&critical]), Some(true)),
        (extensions(&[&extension(0x13, &[], &authority)]), Some(true)),
        (extensions(&[&other, &critical]), Some(true)),
        (
            [der(0x82, &[b"unique"]), extensions(&[&critical])].concat(),
            Some(true),
        ),
        (
            extensions(&[&extension(0x13, &is_true, &der(0x30, &[]))]),
            Some(false),
        ),
        (extensions(&[&other]), None),
        (extensions(&[]), None),
        (vec![], None),
    ] {
        assert_eq!(is_authority(&rest), expected, "{rest:x?}");
    }
}

/// Every text of a failed handshake names the host asked for, once and as the
/// grant has it, and nothing says more of what the server sent than a number.
#[test]
fn a_fault_says_the_host_asked_for() {
    let said = |failure| {
        super::super::connect::ConnectError {
            endpoint: endpoint("example.com.", 443),
            failure,
        }
        .to_string()
    };
    for (fault, text) in [
        (
            HandshakeFault::Expired,
            "example.com's certificate has expired",
        ),
        (
            HandshakeFault::NotYetValid,
            "example.com's certificate isn't valid yet",
        ),
        (
            HandshakeFault::OtherName,
            "example.com's certificate is for another name",
        ),
        (
            HandshakeFault::Untrusted,
            "example.com's certificate isn't from an authority this machine trusts, or the server left \
             out a certificate between them",
        ),
        (
            HandshakeFault::Authority,
            "example.com's certificate is a certificate authority's own, which gro doesn't take \
             as a server's",
        ),
        (
            HandshakeFault::BadCertificate,
            "example.com's certificate isn't valid",
        ),
        (
            HandshakeFault::NothingShared,
            "example.com and gro share no TLS version or cipher",
        ),
        (
            HandshakeFault::Alert(40),
            "example.com refused the TLS handshake with the alert 40",
        ),
        (
            HandshakeFault::Closed,
            "example.com closed the connection during the TLS handshake",
        ),
        (
            HandshakeFault::Garbage,
            "example.com answered the TLS handshake with invalid TLS",
        ),
        (
            HandshakeFault::Unnameable,
            "no certificate can name example.com",
        ),
        (
            HandshakeFault::Other,
            "the TLS handshake with example.com failed",
        ),
    ] {
        assert_eq!(said(ConnectFailure::Handshake(fault)), text);
    }
    assert_eq!(
        said(ConnectFailure::Authorities(libc::EACCES)),
        "failed to read this machine's certificate authorities: Permission denied (os error 13)"
    );
    assert_eq!(
        said(ConnectFailure::NoAuthorities),
        "this machine's file of certificate authorities has none in it"
    );
    assert_eq!(
        said(ConnectFailure::NoTlsCpu),
        "https: needs a CPU with AVX2, ADX and AES-NI"
    );
    assert_eq!(
        ConnectFailure::Authorities(libc::EACCES).code(),
        Some("EACCES")
    );
}
