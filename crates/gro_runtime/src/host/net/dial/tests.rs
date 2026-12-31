//! Connections of the run's own process: how each end of one reads, and what
//! one that can't be made says.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream as StdTcpStream};
use std::time::Duration;

use gro_sys::helper::control_pair;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpSocket;
use url::Host;

use super::super::addresses::AddressRefusal;
use super::super::connect::TIME_LIMITS;
use super::super::helper::ReadyHelper;
use super::super::helper::tests::serving;
use super::super::hosts::Hosts;
use super::super::link::WAIT_LIMIT;
use super::super::testing::{block_on, trusting_ours};
use super::*;

fn in_process(hosts: Hosts) -> Dialer {
    Dialer::InProcess(Connector::new(hosts, trusting_ours(), TIME_LIMITS))
}

/// A connection of a run in no box to a server of the test's, and the server's
/// end.
async fn connected() -> (Connection, StdTcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let endpoint = Endpoint {
        host: Host::Ipv4(Ipv4Addr::LOCALHOST),
        port: listener.local_addr().unwrap().port(),
    };
    let dialer = in_process(Hosts::unconfined());
    let connection = dialer
        .connect(&endpoint, Scheme::Http, &Hosts::unconfined())
        .await
        .unwrap();
    (connection, listener.accept().unwrap().0)
}

/// Has the server's close be a reset.
fn reset(server: StdTcpStream) {
    // what it leaves unread makes it one
    server.peek(&mut [0]).unwrap();
    drop(server);
}

/// Writes until it fails, in parts as an exchange does or whole, giving the
/// error's number.
async fn write_until_cut(connection: &mut Connection, in_parts: bool) -> i32 {
    loop {
        let written = if in_parts {
            let parts = [IoSlice::new(&[0; 32]), IoSlice::new(&[0; 32])];
            connection.write_vectored(&parts).await.map(drop)
        } else {
            connection.write_all(&[0; 64]).await
        };
        if let Err(error) = written {
            return error.raw_os_error().unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A reset is an error to the reader though a write met it first, as every byte
/// before it is still read.
#[test]
fn a_reset_never_reads_as_an_end() {
    block_on(async {
        let mut part = [0; 4];
        for in_parts in [false, true] {
            let (mut connection, mut server) = connected().await;
            connection.write_all(b"ask").await.unwrap();
            server.write_all(b"part").unwrap();
            connection.read_exact(&mut part).await.unwrap();
            reset(server);
            assert_eq!(
                write_until_cut(&mut connection, in_parts).await,
                libc::ECONNRESET
            );
            let read = connection.read(&mut part).await;
            assert_eq!(read.unwrap_err().raw_os_error(), Some(libc::ECONNRESET));
        }

        // by the read itself, with no write before it
        let (mut connection, server) = connected().await;
        connection.write_all(b"ask").await.unwrap();
        reset(server);
        let read = connection.read(&mut part).await;
        assert_eq!(read.unwrap_err().raw_os_error(), Some(libc::ECONNRESET));
    });
}

/// A server that ends its side and then takes no more has still said all of it.
#[test]
fn an_end_before_a_reset_is_an_end() {
    block_on(async {
        let (mut connection, mut server) = connected().await;
        connection.write_all(b"ask").await.unwrap();
        server.write_all(b"whole").unwrap();
        server.shutdown(Shutdown::Write).unwrap();
        // the end is here before the reset is
        tokio::time::sleep(Duration::from_millis(50)).await;
        reset(server);
        assert_eq!(write_until_cut(&mut connection, true).await, libc::EPIPE);
        let mut read = Vec::new();
        connection.read_to_end(&mut read).await.unwrap();
        assert_eq!(read, b"whole");
    });
}

/// Bytes go both ways, and dropping the connection ends it for the server.
#[test]
fn a_connection_carries_both_ways() {
    block_on(async {
        let (mut connection, mut server) = connected().await;
        assert!(connection.is_write_vectored());
        connection.write_all(b"ask").await.unwrap();
        connection.flush().await.unwrap();
        let mut asked = [0; 3];
        server.read_exact(&mut asked).unwrap();
        server.write_all(b"answer").unwrap();
        let mut answer = [0; 6];
        connection.read_exact(&mut answer).await.unwrap();
        assert_eq!((&asked, &answer), (b"ask", b"answer"));
        drop(connection);
        assert_eq!(server.read(&mut asked).unwrap(), 0);
    });
}

/// What a handle was narrowed out of isn't reached by either dialer, which knows the
/// run's grant alone, and nothing hears of it.
#[test]
fn either_dialer_holds_a_handle_to_its_own_reach() {
    const GRANTED: [&str; 3] = ["*", "localhost", "127.0.0.1"];
    let run = Hosts::granted(GRANTED).unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let case = async |dialer: Dialer| {
        for host in GRANTED.into_iter().skip(1) {
            let endpoint = Endpoint {
                host: Host::parse(host).unwrap(),
                port,
            };
            for (asked, is_reached) in [
                (&["*"][..], false),
                (&["*", host], true),
                (&[host], true),
                (&["a.test"], false),
            ] {
                let hosts = run.narrow(asked.iter().copied()).unwrap();
                let connected = dialer.connect(&endpoint, Scheme::Http, &hosts).await;
                assert_eq!(connected.is_ok(), is_reached, "{host} by {asked:?}");
                assert_eq!(listener.accept().is_ok(), is_reached, "{host} by {asked:?}");
            }
            let star = run.narrow(["*"]).unwrap();
            let refused = dialer.connect(&endpoint, Scheme::Http, &star).await;
            let Err(LinkError::Connect(ConnectError { failure, .. })) = refused else {
                panic!("{refused:?}");
            };
            let refusal = AddressRefusal::of(endpoint.own_addresses().unwrap()[0]);
            assert_eq!(failure, ConnectFailure::Address(refusal), "{host}");
        }
    };
    block_on(case(in_process(run.clone())));
    let (ours, theirs) = control_pair().unwrap();
    block_on(async {
        let run = async {
            let link = Link::new(ReadyHelper(ours.into()), WAIT_LIMIT).unwrap();
            case(Dialer::Helper { link, apart: false }).await;
        };
        let (served, ()) = tokio::join!(serving(theirs, &GRANTED), run);
        served.unwrap();
    });
}

/// One that isn't made says the same whichever makes it, and one that is goes
/// both ways.
#[test]
fn either_dialer_says_the_same() {
    const GRANTED: [&str; 1] = ["127.0.0.1"];
    let endpoint = |host, port| Endpoint {
        host: Host::Ipv4(host),
        port,
    };
    let answers = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = answers.local_addr().unwrap().port();
    // bound and never listening, so nothing else comes to answer on its port
    let closed = TcpSocket::new_v4().unwrap();
    closed.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    let closed_port = closed.local_addr().unwrap().port();
    let said = async |dialer: Dialer| {
        let other = endpoint(Ipv4Addr::new(192, 0, 2, 1), port);
        let refused = dialer
            .connect(&other, Scheme::Http, &Hosts::unconfined())
            .await
            .unwrap_err();
        let failed = endpoint(Ipv4Addr::LOCALHOST, closed_port);
        let failed = dialer
            .connect(&failed, Scheme::Http, &Hosts::unconfined())
            .await
            .unwrap_err();
        let made = endpoint(Ipv4Addr::LOCALHOST, port);
        let mut made = dialer
            .connect(&made, Scheme::Http, &Hosts::unconfined())
            .await
            .unwrap();
        let (mut server, _) = answers.accept().unwrap();
        server.write_all(b"answer").unwrap();
        drop(server);
        let mut read = Vec::new();
        made.read_to_end(&mut read).await.unwrap();
        assert_eq!(read, b"answer");
        [refused, failed].map(|error| (error.to_string(), error.code()))
    };
    let expected = [
        ("the host isn't one the run was granted".to_owned(), None),
        (
            format!(
                "failed to connect to 127.0.0.1:{closed_port}: Connection refused (os error 111)"
            ),
            Some("ECONNREFUSED"),
        ),
    ];
    let hosts = Hosts::granted(GRANTED).unwrap();
    assert_eq!(block_on(said(in_process(hosts))), expected);

    let (ours, theirs) = control_pair().unwrap();
    block_on(async {
        let run = async {
            let link = Link::new(ReadyHelper(ours.into()), WAIT_LIMIT).unwrap();
            assert_eq!(said(Dialer::Helper { link, apart: false }).await, expected);
        };
        let (served, ()) = tokio::join!(serving(theirs, &GRANTED), run);
        served.unwrap();
    });
}
