//! Each message there and back, and bytes that are none.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use url::Url;

use super::super::addresses::AddressRefusal;
use super::super::connect::ConnectFailure;
use super::super::hosts::Endpoint;
use super::*;

/// Every host `url` gives, the odd ones among them, is asked for as it is.
#[test]
fn a_request_comes_back_as_it_was_sent() {
    let labels = "a.".repeat(NAME_LIMIT / 2);
    let longest = format!("http://{labels}/");
    for url in [
        "http://example.com/",
        "http://localhost.:3000/",
        "http://../",
        "http://a..b/",
        "http://-_!$&'()*+,;=~.test:65535/",
        "http://bücher.example/",
        "http://127.0.0.1:0/",
        "http://[::ffff:10.0.0.5]:443/",
        &longest,
    ] {
        let parsed = Url::parse(url).unwrap();
        let request = Request {
            slot: Slot(255),
            scheme: if url == longest {
                Scheme::Https
            } else {
                Scheme::Http
            },
            endpoint: Endpoint {
                host: parsed.host().unwrap().to_owned(),
                port: parsed.port_or_known_default().unwrap(),
            },
        };
        let bytes = request.encode().unwrap();
        assert_eq!(Request::decode(&bytes), Some(request), "{url}");
    }
    let too_long = Request {
        slot: Slot(0),
        scheme: Scheme::Http,
        endpoint: Endpoint {
            host: Host::Domain("a".repeat(NAME_LIMIT + 1)),
            port: 80,
        },
    };
    assert_eq!(too_long.encode(), None);
}

/// Every host comes back as it was spelled, and what doesn't start as a grant, a
/// request among it, is none.
#[test]
fn a_grant_comes_back_as_it_was_sent() {
    for hosts in [
        &["example.com"][..],
        &["*", "localhost:3000", "[::1]:80", "bücher.example"],
    ] {
        let hosts: Vec<String> = hosts.iter().map(|host| (*host).to_owned()).collect();
        let bytes = Grant::encode(&hosts);
        assert_eq!(Grant::decode(&bytes), Some(Grant(hosts)));
    }
    for bytes in [
        &b""[..],
        b"gro net-helper",
        b"gro net-helpers\0a.test",
        b"gro net-helper\0\xff",
        &[0, 0, 80, 0, NAME, b'a'],
    ] {
        assert_eq!(Grant::decode(bytes), None, "{bytes:?}");
    }
}

#[test]
fn bytes_that_are_no_request_are_refused() {
    let name = |name: &[u8]| [&[0, 0, 80, 0, NAME], name].concat();
    for bytes in [
        vec![],
        vec![0],
        // a scheme there's none of
        vec![0, 2, 80, 0, NAME, b'a'],
        // cut in the port, before the host, in an address, and past one
        vec![0, 0, 80],
        vec![0, 0, 80, 0],
        vec![0, 0, 80, 0, V4, 127, 0, 0],
        vec![0, 0, 80, 0, V4, 127, 0, 0, 1, 0],
        [&[0, 0, 80, 0, V6][..], &[0; 15]].concat(),
        [&[0, 0, 80, 0, V6][..], &[0; 17]].concat(),
        // a host of no kind
        vec![0, 0, 80, 0, 1, b'a'],
        name(b""),
        name(b"a b"),
        name(b"a\0b"),
        name("bücher".as_bytes()),
        name(&[b'a'; NAME_LIMIT + 1]),
    ] {
        assert_eq!(Request::decode(&bytes), None, "{bytes:?}");
    }
}

fn replies() -> Vec<Reply> {
    let v4 = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
    let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    [
        ConnectFailure::NotGranted,
        ConnectFailure::BlockedPort,
        ConnectFailure::Address(AddressRefusal::of(v4)),
        ConnectFailure::Address(AddressRefusal::of(v6)),
        ConnectFailure::Lookup {
            why: "nö".to_owned(),
            number: libc::EAI_NONAME,
        },
        ConnectFailure::Lookup {
            why: String::new(),
            number: 0,
        },
        ConnectFailure::Connect {
            address: v6,
            errno: libc::ECONNREFUSED,
        },
        ConnectFailure::Unmade(libc::EMFILE),
        ConnectFailure::NameTooLong,
        ConnectFailure::NoAddress,
        ConnectFailure::LookupTime,
        ConnectFailure::ConnectTime,
        ConnectFailure::Authorities(libc::EACCES),
        ConnectFailure::NoAuthorities,
        ConnectFailure::NoTlsCpu,
        ConnectFailure::Handshake(HandshakeFault::Expired),
        ConnectFailure::Handshake(HandshakeFault::NotYetValid),
        ConnectFailure::Handshake(HandshakeFault::OtherName),
        ConnectFailure::Handshake(HandshakeFault::Untrusted),
        ConnectFailure::Handshake(HandshakeFault::Authority),
        ConnectFailure::Handshake(HandshakeFault::BadCertificate),
        ConnectFailure::Handshake(HandshakeFault::NothingShared),
        ConnectFailure::Handshake(HandshakeFault::Alert(40)),
        ConnectFailure::Handshake(HandshakeFault::Closed),
        ConnectFailure::Handshake(HandshakeFault::Garbage),
        ConnectFailure::Handshake(HandshakeFault::Unnameable),
        ConnectFailure::Handshake(HandshakeFault::Other),
    ]
    .map(Reply::Refused)
    .into_iter()
    .chain([
        Reply::Connected(SocketAddr::new(v4, 80)),
        Reply::ServerEnded(Ok(())),
        Reply::ServerEnded(Err(Cut::System(libc::ECONNRESET))),
        Reply::ServerEnded(Err(StreamFault::Unclosed.into())),
        Reply::ServerEnded(Err(StreamFault::Alert(116).into())),
        Reply::ServerEnded(Err(StreamFault::Garbage.into())),
        Reply::Closed,
    ])
    .collect()
}

#[test]
fn a_reply_comes_back_as_it_was_sent() {
    for reply in replies() {
        let bytes = reply.encode(Slot(7));
        assert_eq!(Reply::decode(&bytes), Some((Slot(7), reply)));
    }
}

/// No reply but a lookup's text is still one with a byte more, or a byte less.
#[test]
fn bytes_that_are_no_reply_are_refused() {
    for reply in replies() {
        if matches!(reply, Reply::Refused(ConnectFailure::Lookup { .. })) {
            continue;
        }
        let bytes = reply.encode(Slot(7));
        assert_eq!(Reply::decode(&bytes[..bytes.len() - 1]), None, "{reply:?}");
        assert_eq!(
            Reply::decode(&[&bytes[..], &[0]].concat()),
            None,
            "{reply:?}"
        );
    }
    for bytes in [
        &[][..],
        &[0],
        &[0, 32],
        &[0, 255],
        &[0, tag::LOOKUP, 0, 0, 0],
        &[0, tag::LOOKUP, 0, 0, 0, 0, 0xff],
    ] {
        assert_eq!(Reply::decode(bytes), None, "{bytes:?}");
    }
}

/// What cut a connection is the same error on the run's side as where it was met.
#[test]
fn a_cut_comes_back_as_it_was() {
    for cut in [
        Cut::System(libc::ECONNRESET),
        StreamFault::Unclosed.into(),
        StreamFault::Alert(0).into(),
        StreamFault::Garbage.into(),
    ] {
        assert_eq!(Cut::from(&io::Error::from(cut)), cut);
    }
    // an error of no system call's and not TLS's
    let other = io::Error::other("other");
    assert_eq!(Cut::from(&other), Cut::System(libc::EIO));
}

/// A text too long for a message is cut at a character's start.
#[test]
fn a_long_text_is_cut_to_fit() {
    // an odd byte first, so the limit falls inside a character
    let text = format!("a{}", "é".repeat(MESSAGE_LIMIT));
    let bytes = Reply::Refused(ConnectFailure::Lookup {
        why: text.clone(),
        number: 0,
    })
    .encode(Slot(0));
    assert!(bytes.len() <= MESSAGE_LIMIT);
    let Some((_, Reply::Refused(ConnectFailure::Lookup { why: cut, .. }))) = Reply::decode(&bytes)
    else {
        panic!("{bytes:?}");
    };
    assert!(cut.len() > 1 && text.starts_with(&cut));
    let started = Started(Err(text)).encode();
    assert!(started.len() <= MESSAGE_LIMIT);
    assert_eq!(Started::decode(&started), Some(Started(Err(cut))));
}

#[test]
fn a_first_message_is_whole_or_none() {
    assert_eq!(
        Started::decode(&Started(Ok(())).encode()),
        Some(Started(Ok(())))
    );
    for bytes in [&[][..], &[0, 0], &[2], &[1, 0xff]] {
        assert_eq!(Started::decode(bytes), None, "{bytes:?}");
    }
}
