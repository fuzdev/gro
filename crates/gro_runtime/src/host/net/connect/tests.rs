//! Connections made and refused, names looked up in a list and every listener on
//! loopback. The system's lookup is `gro_cli`'s `net_helper` test's.

use std::net::{Ipv4Addr, TcpListener};

use url::Host;

use super::super::hosts::LoopbackGrant;
use super::super::testing::{block_on, full_listener, trusting_ours};
use super::*;

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Loopback too, where nothing listens.
const CLOSED: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

/// A list of names, each with its addresses.
type Listed<'a> = &'a [(&'static str, &'a [IpAddr])];

/// A listener, and its port.
fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind((LOOPBACK, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn granted(hosts: &[&str]) -> Hosts {
    Hosts::granted(hosts.iter().copied()).unwrap()
}

/// What connecting to `host` gives.
fn connect(
    hosts: Hosts,
    limits: TimeLimits,
    names: Listed<'_>,
    host: &str,
    port: u16,
) -> Result<SocketAddr, ConnectFailure> {
    let names = names
        .iter()
        .map(|(name, addresses)| (*name, addresses.to_vec()))
        .collect();
    let connector = Connector::listed(hosts, trusting_ours(), limits, names, Duration::ZERO);
    let endpoint = Endpoint {
        host: Host::parse(host).unwrap(),
        port,
    };
    block_on(async {
        let (stream, address) = connector
            .connect(&endpoint, Scheme::Http, Reach::Any)
            .await?;
        let Server::Plain(stream) = stream else {
            panic!("{stream:?}");
        };
        let stream = stream.socket();
        assert_eq!(stream.peer_addr().unwrap(), address);
        assert!(stream.nodelay().unwrap());
        Ok(address)
    })
}

/// A listener on loopback is reached by the hosts that may, and hears nothing
/// from one that may not.
#[test]
fn a_connection_is_made_to_a_checked_address_alone() {
    let (listener, port) = listener();
    let names: Listed<'_> = &[("a.test", &[LOOPBACK])];
    let connect = |hosts, host| connect(hosts, TIME_LIMITS, names, host, port);
    let reached = Ok(SocketAddr::new(LOOPBACK, port));
    assert_eq!(connect(granted(&["localhost"]), "localhost"), reached);
    assert_eq!(connect(granted(&["127.0.0.1"]), "127.0.0.1"), reached);
    assert_eq!(connect(Hosts::unconfined(), "a.test"), reached);
    for _ in 0..3 {
        listener.accept().unwrap();
    }

    let refused = Err(ConnectFailure::Address(AddressRefusal::of(LOOPBACK)));
    assert_eq!(connect(granted(&["a.test"]), "a.test"), refused);
    assert_eq!(connect(granted(&["*"]), "a.test"), refused);
    assert_eq!(connect(granted(&["*.test"]), "a.test"), refused);
    // not held, so not looked up: this list never answers for `b.test`
    let not_granted = Err(ConnectFailure::NotGranted);
    assert_eq!(connect(granted(&["a.test"]), "b.test"), not_granted);
    assert_eq!(connect(granted(&["a.test"]), "127.0.0.1"), not_granted);
    assert_eq!(connect(granted(&["*.a.test"]), "a.test"), not_granted);
    assert_eq!(connect(granted(&["*.localhost"]), "localhost"), not_granted);
    let other_port = format!("localhost:{}", port ^ 1);
    assert_eq!(connect(granted(&[&other_port]), "localhost"), not_granted);
    let heard = listener.accept().unwrap_err();
    assert_eq!(heard.kind(), io::ErrorKind::WouldBlock);
}

/// A name's addresses are held to what's asked for within the grant, since one
/// everything is granted to (`-A`) can be asked for less, and never past the grant.
#[test]
fn a_connection_is_made_within_what_is_asked_for() {
    let (listener, port) = listener();
    let connect = |hosts: Hosts, addresses: &[IpAddr], within| {
        let names = vec![("a.test", addresses.to_vec())];
        let connector =
            Connector::listed(hosts, trusting_ours(), TIME_LIMITS, names, Duration::ZERO);
        let host = Host::parse("a.test").unwrap();
        let connecting = async {
            connector
                .connect(&Endpoint { host, port }, Scheme::Http, within)
                .await
        };
        block_on(connecting).map(|(_, address)| address.ip())
    };
    let refused = Err(ConnectFailure::Address(AddressRefusal::of(LOOPBACK)));
    let all = Hosts::unconfined;
    assert_eq!(connect(all(), &[LOOPBACK], Reach::Public), refused);
    assert_eq!(connect(granted(&["*"]), &[LOOPBACK], Reach::Any), refused);
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(connect(all(), &[LOOPBACK], Reach::Any), Ok(LOOPBACK));
}

/// `localhost` is loopback whatever a resolver would say of it, with its
/// trailing dot too, so no other machine answers for it.
#[test]
fn localhost_is_never_looked_up() {
    let (_listener, port) = listener();
    let elsewhere: &[IpAddr] = &[CLOSED];
    let names: Listed<'_> = &[("localhost", elsewhere), ("localhost.", elsewhere)];
    for host in ["localhost", "localhost."] {
        assert_eq!(
            connect(granted(&["localhost"]), TIME_LIMITS, names, host, port),
            Ok(SocketAddr::new(LOOPBACK, port)),
            "{host}"
        );
        // and so refused under a bare `*`
        assert!(
            matches!(
                connect(granted(&["*"]), TIME_LIMITS, names, host, port),
                Err(ConnectFailure::Address(_))
            ),
            "{host}"
        );
    }
}

/// A port Fetch blocks is refused though its host is held on it, and before
/// the name is looked up.
#[test]
fn a_blocked_port_is_refused() {
    for (hosts, host) in [
        (granted(&["127.0.0.1"]), "127.0.0.1"),
        (granted(&["*"]), "a.test"),
        (Hosts::unconfined(), "a.test"),
    ] {
        assert_eq!(
            connect(hosts, TIME_LIMITS, &[], host, 25),
            Err(ConnectFailure::BlockedPort),
            "{host}"
        );
    }
}

/// The addresses of a name are tried in turn, and the last one's error is the
/// name's.
#[test]
fn each_address_is_tried() {
    let (_listener, port) = listener();
    let connect = |addresses| {
        let names: Listed<'_> = &[("a.test", addresses)];
        connect(Hosts::unconfined(), TIME_LIMITS, names, "a.test", port)
    };
    let reached = SocketAddr::new(LOOPBACK, port);
    assert_eq!(connect(&[CLOSED, LOOPBACK]), Ok(reached));
    assert_eq!(
        connect(&[CLOSED]),
        Err(ConnectFailure::Connect {
            address: CLOSED,
            errno: libc::ECONNREFUSED
        })
    );
}

/// A lookup that answers with no address has failed, and a name no DNS has is
/// never asked about.
#[test]
fn a_name_with_no_address_is_refused() {
    let connect = |names, host: &str| connect(granted(&["*"]), TIME_LIMITS, names, host, 80);
    assert_eq!(
        connect(&[("a.test", &[])], "a.test"),
        Err(ConnectFailure::NoAddress)
    );
    assert_eq!(
        connect(&[], &"a.".repeat(NAME_LIMIT)),
        Err(ConnectFailure::NameTooLong)
    );
}

/// What a name whose addresses are `addresses`, given once `delay` has gone by,
/// comes to on a port of a listener that takes no connection on [`LOOPBACK`], with
/// how long it took.
async fn stalled(
    limits: TimeLimits,
    delay: Duration,
    addresses: &[IpAddr],
    port: u16,
) -> (Result<SocketAddr, ConnectFailure>, Duration) {
    let names = vec![("a.test", addresses.to_vec())];
    let connector = Connector::listed(Hosts::unconfined(), trusting_ours(), limits, names, delay);
    let host = Host::parse("a.test").unwrap();
    let began = Instant::now();
    let connected = connector
        .connect(&Endpoint { host, port }, Scheme::Http, Reach::Any)
        .await;
    (connected.map(|(_, address)| address), began.elapsed())
}

/// The lookup and the connection have one limit between them, and what failed is
/// told by where it came.
#[test]
fn one_limit_holds_both_steps() {
    let connect = Duration::from_secs(2);
    let limits = TimeLimits {
        connect,
        ..TIME_LIMITS
    };
    block_on(async {
        let (_listener, _held, port) = full_listener().await;
        let addresses = [LOOPBACK; 2];
        let (failed, _) = stalled(limits, connect * 100, &addresses, port).await;
        assert_eq!(failed, Err(ConnectFailure::LookupTime));
        // most of it gone by the time there's an address
        let (failed, took) = stalled(limits, connect * 3 / 4, &addresses, port).await;
        assert_eq!(failed, Err(ConnectFailure::ConnectTime));
        assert!(took >= connect && took < connect * 3 / 2, "{took:?}");
    });
}

/// Addresses that never answer don't hold up one that does, each begun once the
/// one before it has had its time, or has failed.
#[test]
fn an_address_is_tried_beside_those_before_it() {
    block_on(async {
        let (_listener, _held, port) = full_listener().await;
        let answers = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 3));
        let _answering = TcpListener::bind((answers, port)).unwrap();
        let reached = Ok(SocketAddr::new(answers, port));
        let addresses = [LOOPBACK, LOOPBACK, LOOPBACK, answers];
        let (connected, took) = stalled(TIME_LIMITS, Duration::ZERO, &addresses, port).await;
        assert_eq!(connected, reached);
        assert!(took >= TIME_LIMITS.next_address * 3, "{took:?}");
        // one that fails is followed at once, though the first still tries
        let patient = TimeLimits {
            next_address: TIME_LIMITS.connect / 2,
            ..TIME_LIMITS
        };
        let addresses = [CLOSED, CLOSED, CLOSED, answers];
        let (connected, took) = stalled(patient, Duration::ZERO, &addresses, port).await;
        assert_eq!(connected, reached);
        assert!(took < patient.next_address, "{took:?}");
        // the first goes on being tried, with none after it
        let (failed, _) = stalled(
            TimeLimits {
                connect: TIME_LIMITS.next_address * 4,
                ..TIME_LIMITS
            },
            Duration::ZERO,
            &[LOOPBACK, CLOSED],
            port,
        )
        .await;
        assert_eq!(failed, Err(ConnectFailure::ConnectTime));
    });
}

/// Each failure as it's printed, the host named as a grant spells it, and an
/// address that is the host said once.
#[test]
fn a_failure_names_the_host() {
    let refused = |address| ConnectFailure::Connect {
        address,
        errno: libc::ECONNREFUSED,
    };
    let public = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let private = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
    for (host, failure, text) in [
        (
            "example.com",
            ConnectFailure::NotGranted,
            "the host isn't one the run was granted",
        ),
        (
            "example.com",
            ConnectFailure::BlockedPort,
            "the port is one net.fetch never reaches",
        ),
        (
            "example.com",
            ConnectFailure::Address(AddressRefusal::of(private)),
            "10.0.0.5 is a private address",
        ),
        (
            "example.com",
            ConnectFailure::NameTooLong,
            "the name is longer than a DNS name can be",
        ),
        (
            "Example.com.",
            ConnectFailure::NoAddress,
            "example.com has no address",
        ),
        (
            "example.com",
            ConnectFailure::Lookup {
                why: "Name or service not known".to_owned(),
                number: libc::EAI_NONAME,
            },
            "failed to look up example.com: Name or service not known",
        ),
        (
            "example.com",
            ConnectFailure::LookupTime,
            "looking up example.com took too long",
        ),
        (
            "example.com",
            ConnectFailure::ConnectTime,
            "connecting to example.com:443 took too long",
        ),
        (
            "example.com",
            refused(public),
            "failed to connect to example.com:443 at 192.0.2.1: Connection refused (os error 111)",
        ),
        (
            "192.0.2.1",
            refused(public),
            "failed to connect to 192.0.2.1:443: Connection refused (os error 111)",
        ),
        (
            "[2001:db8::1]",
            refused("2001:db8::1".parse().unwrap()),
            "failed to connect to [2001:db8::1]:443: Connection refused (os error 111)",
        ),
        (
            "example.com",
            ConnectFailure::Unmade(libc::EMFILE),
            "failed to connect to example.com:443: Too many open files (os error 24)",
        ),
    ] {
        let endpoint = Endpoint {
            host: Host::parse(host).unwrap(),
            port: 443,
        };
        assert_eq!(ConnectError { endpoint, failure }.to_string(), text);
    }
}

/// The C library's reason is a lookup's whole failure, with none of std's words.
#[test]
fn a_lookup_s_failure_is_the_resolver_s() {
    let failed = block_on(async {
        let connector = Connector::new(Hosts::unconfined(), trusting_ours(), TIME_LIMITS);
        // longer than a query can carry, so no name server is asked
        let label = "a".repeat(64);
        connector.look_up(&label).await.unwrap_err()
    });
    let ConnectFailure::Lookup { why, number } = &failed else {
        panic!("{failed:?}");
    };
    assert!(!why.is_empty() && !why.contains("lookup"), "{why}");
    assert_eq!(lookup_error_text(*number).to_str().unwrap(), why);
    assert_eq!(failed.code(), Some("ENOTFOUND"));
}

/// Each failure's code is the system's name for it, and what's none of the
/// system's has none.
#[test]
fn only_a_system_error_has_a_code() {
    let lookup = |number| ConnectFailure::Lookup {
        why: "ECONNREFUSED".to_owned(),
        number,
    };
    let refused = |errno| ConnectFailure::Connect {
        address: Ipv4Addr::LOCALHOST.into(),
        errno,
    };
    for (failure, code) in [
        (ConnectFailure::NotGranted, None),
        (ConnectFailure::BlockedPort, None),
        (ConnectFailure::NameTooLong, None),
        (ConnectFailure::NoAddress, None),
        (lookup(libc::EAI_NONAME), Some("ENOTFOUND")),
        (lookup(libc::EAI_NODATA), Some("ENOTFOUND")),
        (lookup(libc::EAI_AGAIN), Some("EAI_AGAIN")),
        (lookup(libc::EMFILE), Some("EMFILE")),
        (lookup(0), None),
        (ConnectFailure::LookupTime, Some("ETIMEDOUT")),
        (ConnectFailure::ConnectTime, Some("ETIMEDOUT")),
        (refused(libc::ECONNREFUSED), Some("ECONNREFUSED")),
        (refused(libc::EHOSTUNREACH), Some("EHOSTUNREACH")),
        (refused(libc::EIO), None),
        (refused(-1), None),
        (ConnectFailure::Unmade(libc::EMFILE), Some("EMFILE")),
    ] {
        assert_eq!(failure.code(), code, "{failure:?}");
    }
}

/// `localhost` is tried over IPv4 first for the loopback a run's programs listen
/// on, and over IPv6 first for any other.
#[test]
fn a_program_s_localhost_is_tried_over_ipv4_first() {
    let v6 = IpAddr::V6(std::net::Ipv6Addr::LOCALHOST);
    // a port free on both
    let (v4_socket, _v6_listener, port) = (0..100)
        .find_map(|_| {
            let v4_socket = TcpSocket::new_v4().unwrap();
            v4_socket.bind(SocketAddr::new(LOOPBACK, 0)).unwrap();
            let port = v4_socket.local_addr().unwrap().port();
            let v6_listener = TcpListener::bind((v6, port)).ok()?;
            Some((v4_socket, v6_listener, port))
        })
        .unwrap();
    let own = Hosts::loopback(LoopbackGrant::Whole);
    let connect = |hosts| connect(hosts, TIME_LIMITS, &[], "localhost", port);
    // refused over IPv4, where nothing listens yet. Closing a listener wouldn't do:
    // a program another test starts holds a copy of it until its `execve`, and the
    // port answers until then
    assert_eq!(connect(own.clone()), Ok(SocketAddr::new(v6, port)));
    let _v4_listener = block_on(async { v4_socket.listen(8) }).unwrap();
    assert_eq!(connect(own), Ok(SocketAddr::new(LOOPBACK, port)));
    assert_eq!(
        connect(granted(&["localhost"])),
        Ok(SocketAddr::new(v6, port))
    );
}
