use url::Url;

use super::super::hosts::Hosts;
use super::super::refusal::{NamedBy, NetRefusal};
use super::{Body, FirstRefusal, Hop, MAX_REDIRECTS, RedirectMode, RedirectRefusal, RequestHead};

const A: &str = "http://a.test:8001";
const B: &str = "http://b.test:8002";

/// The credentials a hop to another origin drops, and a header it keeps.
const SECRETS: &[&str] = &["Authorization", "cookie", "PROXY-Authorization", "x-keep"];

/// The headers that describe a body, and one that doesn't.
const BODY_HEADERS: &[&str] = &[
    "Content-Type",
    "content-encoding",
    "Content-Language",
    "content-location",
    "content-length",
    "x-keep",
];

fn head(method: &str, url: &str, header_names: &[&str], body: Body) -> RequestHead {
    RequestHead {
        method: method.to_owned(),
        url: Url::parse(url).unwrap(),
        header_names: header_names.iter().map(|&name| name.to_owned()).collect(),
        body,
        redirect: RedirectMode::Follow,
    }
}

/// The first hop of `head`, every host held.
fn first(head: RequestHead) -> Hop {
    Hop::first(every(), head).unwrap()
}

/// A `GET` of `url`, every host held.
fn get(url: &str) -> Hop {
    first(head("GET", url, &[], Body::None))
}

/// Where `hop` goes for a response of `status` and `location`, every host
/// held.
fn follow(hop: &Hop, status: u16, location: &str) -> Result<Hop, RedirectRefusal> {
    hop.follow(status, Some(location.as_bytes()))
        .map(|next| next.expect("a redirect to follow"))
}

/// The set of `hosts` alone.
fn only(hosts: &[&str]) -> Hosts {
    Hosts::granted(hosts.iter().copied()).unwrap()
}

/// Every host at a public address, as `*` grants.
fn every() -> Hosts {
    only(&["*"])
}

/// The host a refusal says isn't held.
fn host_refused(refusal: &RedirectRefusal) -> String {
    match refusal {
        RedirectRefusal::NotGranted(refusal @ NetRefusal::Host { .. }) => refusal.target(),
        other => panic!("expected a refused host, got {other:?}"),
    }
}

#[test]
fn the_first_request_at_a_refused_host_makes_no_hop() {
    let refusal = Hop::first(
        only(&["example.com"]),
        head("GET", &format!("{A}/x"), &[], Body::None),
    )
    .unwrap_err();
    assert!(
        matches!(refusal, FirstRefusal::NotGranted(refusal @ NetRefusal::Host { .. }) if refusal.target() == "a.test:8001")
    );
    assert_eq!(
        Hop::first(every(), head("GET", "data:,x", &[], Body::None)).unwrap_err(),
        FirstRefusal::NotGranted(NetRefusal::scheme("data", NamedBy::Program))
    );
}

#[test]
fn a_hop_says_what_to_send_and_where() {
    let hop = get("http://EXAMPLE.com./x");
    assert_eq!(hop.head().url.as_str(), "http://example.com./x");
    assert_eq!(hop.endpoint().to_string(), "example.com:80");
    let next = follow(&hop, 302, "https://[::1]:9000/y").unwrap();
    assert_eq!(next.head().url.as_str(), "https://[::1]:9000/y");
    assert_eq!(next.endpoint().to_string(), "[::1]:9000");
}

#[test]
fn a_location_at_a_refused_host_makes_no_hop() {
    let hosts = only(&["a.test:8001"]);
    let hop = Hop::first(hosts, head("GET", A, &[], Body::None)).unwrap();
    let refusal = hop
        .follow(302, Some(format!("{B}/x").as_bytes()))
        .unwrap_err();
    assert_eq!(host_refused(&refusal), "b.test:8002");
}

/// A `*.` holds a redirect to a name under it, and to no other.
#[test]
fn a_location_is_held_by_a_star_before_its_name_as_a_first_request_is() {
    let hosts = only(&["a.test:8001", "*.b.test"]);
    let hop = Hop::first(hosts, head("GET", A, &[], Body::None)).unwrap();
    for host in ["x.b.test", "y.x.b.test"] {
        let next = follow(&hop, 302, &format!("http://{host}/")).unwrap();
        assert_eq!(next.endpoint().to_string(), format!("{host}:80"));
    }
    for host in ["b.test", "evilb.test", "x.a.test"] {
        let refusal = follow(&hop, 302, &format!("http://{host}/")).unwrap_err();
        assert_eq!(host_refused(&refusal), format!("{host}:80"));
    }
}

#[test]
fn a_later_hop_to_a_refused_host_makes_no_hop() {
    let hosts = only(&["a.test:8001"]);
    let hop = Hop::first(hosts, head("GET", A, &[], Body::None)).unwrap();
    let second = hop.follow(302, Some(b"/r")).unwrap().unwrap();
    let refusal = second.follow(302, Some(b"//b.test:8002/x")).unwrap_err();
    assert_eq!(host_refused(&refusal), "b.test:8002");
}

/// A blocked port is refused on every hop, one a handle names included, and
/// its neighbors aren't.
#[test]
fn a_port_fetch_blocks_makes_no_hop() {
    let hosts = every().narrow(["a.test", "b.test:25"]).unwrap();
    for (port, is_bad) in [
        (0, true),
        (1, true),
        (2, false),
        (22, true),
        (24, false),
        (25, true),
        (26, false),
        (80, false),
        (443, false),
        (6000, true),
        (8080, false),
        (10080, true),
        (65535, false),
    ] {
        let url = format!("http://a.test:{port}/");
        let first = Hop::first(hosts.clone(), head("GET", &url, &[], Body::None));
        let next = follow(&get(A), 302, &url);
        if is_bad {
            assert_eq!(first.unwrap_err(), FirstRefusal::BadPort, "{port}");
            assert_eq!(next.unwrap_err(), RedirectRefusal::BadPort, "{port}");
        } else {
            assert_eq!(first.unwrap().endpoint().port, port);
            assert_eq!(next.unwrap().endpoint().port, port);
        }
    }
    let named = head("GET", "https://b.test:25/", &[], Body::None);
    assert_eq!(Hop::first(hosts, named).unwrap_err(), FirstRefusal::BadPort);
}

#[test]
fn a_port_grant_refuses_another_port_on_the_same_hostname() {
    let hosts = only(&["a.test:8001"]);
    let hop = Hop::first(hosts, head("GET", A, &[], Body::None)).unwrap();
    let refusal = hop.follow(302, Some(b"http://a.test:8002/x")).unwrap_err();
    assert_eq!(host_refused(&refusal), "a.test:8002");
}

#[test]
fn a_location_with_another_scheme_is_not_granted() {
    for (location, scheme) in [
        ("data:,x", "data"),
        ("file:///etc/passwd", "file"),
        ("ftp://a.test/", "ftp"),
        ("ws://a.test/", "ws"),
        ("javascript:0", "javascript"),
    ] {
        assert_eq!(
            follow(&get(A), 302, location).unwrap_err(),
            RedirectRefusal::NotGranted(NetRefusal::scheme(scheme, NamedBy::Redirect)),
            "{location}"
        );
    }
}

#[test]
fn credentials_in_a_location_are_refused() {
    for location in [
        "http://user:s3cret@a.test:8001/x",
        "http://user:s3cret@b.test:8002/x",
        "http://user@b.test/x",
        "http://:s3cret@b.test/x",
        "//user:s3cret@b.test/x",
    ] {
        assert_eq!(
            follow(&get(A), 302, location).unwrap_err(),
            RedirectRefusal::Credentials,
            "{location}"
        );
    }
    // an empty username and password are none
    for location in ["http://@b.test/x", "http://:@b.test/x"] {
        assert_eq!(
            follow(&get(A), 302, location).unwrap().head().url.as_str(),
            "http://b.test/x"
        );
    }
}

#[test]
fn an_invalid_location_is_refused() {
    for location in [
        "http://[bad/?token=s3cret",
        "http://",
        "http://a.test:99999/",
        "//exa mple/",
    ] {
        assert_eq!(
            follow(&get(A), 302, location).unwrap_err(),
            RedirectRefusal::InvalidLocation,
            "{location}"
        );
    }
}

/// `manual` and `error` answer every redirect, a `Location` or not, before
/// it's read.
#[test]
fn manual_passes_a_redirect_through_and_error_refuses_it() {
    let hosts = only(&["a.test"]);
    let locations: [Option<&[u8]>; 4] = [
        None,
        Some(b"/x"),
        Some(b"http://b.test/"),
        Some(b"http://[bad"),
    ];
    for location in locations {
        for status in [301, 302, 303, 307, 308] {
            let hop = |redirect| {
                let head = RequestHead {
                    redirect,
                    ..head("POST", A, &[], Body::Stream)
                };
                Hop::first(hosts.clone(), head).unwrap()
            };
            assert!(
                hop(RedirectMode::Manual)
                    .follow(status, location)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                hop(RedirectMode::Error)
                    .follow(status, location)
                    .unwrap_err(),
                RedirectRefusal::Unexpected
            );
        }
        let error = RequestHead {
            redirect: RedirectMode::Error,
            ..head("GET", A, &[], Body::None)
        };
        let error = Hop::first(hosts.clone(), error).unwrap();
        assert!(error.follow(200, location).unwrap().is_none());
    }
}

/// Only the redirect statuses are followed, and only with a `Location`.
#[test]
fn a_response_that_is_no_redirect_is_the_fetch_s_own() {
    let hop = get(A);
    for status in 100..=599 {
        let followed = hop.follow(status, Some(b"/x")).unwrap().is_some();
        assert_eq!(
            followed,
            matches!(status, 301 | 302 | 303 | 307 | 308),
            "{status}"
        );
        assert!(hop.follow(status, None).unwrap().is_none(), "{status}");
    }
}

#[test]
fn credentials_are_stripped_on_a_cross_origin_hop() {
    for (from, to) in [
        // another host, another port, another scheme, and a name's other
        // spelling, which is another origin
        (A, "http://b.test:8001/x"),
        (A, "http://a.test:8002/x"),
        ("http://a.test:8001", "https://a.test:8001/x"),
        (A, "http://a.test.:8001/x"),
    ] {
        let next = follow(&first(head("GET", from, SECRETS, Body::None)), 302, to).unwrap();
        assert_eq!(next.head().header_names, ["x-keep"], "{from} to {to}");
    }
}

/// The origin is the last hop's, so a change of it strips the credentials
/// however many hops kept them.
#[test]
fn credentials_are_stripped_on_a_later_cross_origin_hop() {
    let hop = first(head("GET", A, SECRETS, Body::None));
    let same = follow(&follow(&hop, 302, "/r").unwrap(), 302, "/r").unwrap();
    assert_eq!(same.head().header_names, SECRETS);
    let other = follow(&same, 302, B).unwrap();
    assert_eq!(other.head().header_names, ["x-keep"]);
}

#[test]
fn credentials_stay_on_a_same_origin_hop() {
    for (from, to) in [
        (A, "/final"),
        (A, "http://A.test:8001/final"),
        ("https://a.test", "https://a.test:443/final"),
    ] {
        let next = follow(&first(head("GET", from, SECRETS, Body::None)), 302, to).unwrap();
        assert_eq!(next.head().header_names, SECRETS, "{from} to {to}");
    }
}

#[test]
fn credentials_stay_gone_after_returning_to_the_first_origin() {
    let away = follow(&first(head("GET", A, SECRETS, Body::None)), 302, B).unwrap();
    let back = follow(&away, 302, &format!("{A}/final")).unwrap();
    assert_eq!(back.head().header_names, ["x-keep"]);
}

/// Which methods each status turns into a `GET`, dropping the body and the
/// headers that describe it, and which it sends on whole.
#[test]
fn a_redirect_rewrites_the_method_as_fetch_does() {
    for status in [301, 302, 303, 307, 308] {
        for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "post", "X"] {
            let becomes_get = match status {
                301 | 302 => method == "POST",
                303 => method != "GET" && method != "HEAD",
                _ => false,
            };
            let hop = first(head(method, A, BODY_HEADERS, Body::Replayable));
            let next = follow(&hop, status, "/final").unwrap();
            let next = next.head();
            if becomes_get {
                assert_eq!(next.method, "GET", "{status} {method}");
                assert_eq!(next.body, Body::None, "{status} {method}");
                assert_eq!(next.header_names, ["content-length", "x-keep"]);
            } else {
                assert_eq!(next.method, method, "{status} {method}");
                assert_eq!(next.body, Body::Replayable, "{status} {method}");
                assert_eq!(next.header_names, BODY_HEADERS);
            }
        }
    }
}

#[test]
fn a_body_replays_across_hops() {
    let hop = first(head("PUT", A, &[], Body::Replayable));
    let second = follow(&hop, 307, "/r").unwrap();
    let third = follow(&second, 308, &format!("{B}/final")).unwrap();
    assert_eq!(third.head().method, "PUT");
    assert_eq!(third.head().body, Body::Replayable);
}

/// A stream can't be sent twice, so any redirect but a 303 refuses it, one
/// that would drop the body as it becomes a `GET` included.
#[test]
fn a_stream_body_is_refused_on_any_redirect_but_a_303() {
    for method in ["POST", "PUT"] {
        let hop = first(head(method, A, &[], Body::Stream));
        for status in [301, 302, 307, 308] {
            assert_eq!(
                follow(&hop, status, "/final").unwrap_err(),
                RedirectRefusal::StreamBody { status }
            );
        }
        let next = follow(&hop, 303, "/r").unwrap();
        assert_eq!(next.head().method, "GET");
        assert_eq!(next.head().body, Body::None);
        // with the stream gone, a later 307 has nothing to replay
        assert_eq!(
            follow(&next, 307, "/final").unwrap().head().body,
            Body::None
        );
    }
}

#[test]
fn more_than_20_redirects_is_refused_21_requests_sent() {
    let hosts = only(&["a.test"]);
    let mut hop = Hop::first(hosts, head("GET", A, &[], Body::None)).unwrap();
    let mut sent = 1;
    let refusal = loop {
        match follow(&hop, 302, "/loop") {
            Ok(next) => hop = next,
            Err(refusal) => break refusal,
        }
        sent += 1;
    };
    assert_eq!(refusal, RedirectRefusal::TooMany);
    assert_eq!(sent, 21);
    assert_eq!(MAX_REDIRECTS, 20);
    // a refused host is said before the count, as a response that ends the
    // fetch is still its response
    assert_eq!(
        host_refused(&hop.follow(302, Some(B.as_bytes())).unwrap_err()),
        "b.test:8002"
    );
    assert!(hop.follow(200, None).unwrap().is_none());
}

#[test]
fn redirected_holds_from_the_first_redirect_on() {
    let hop = get(A);
    assert!(!hop.is_redirected());
    let next = follow(&hop, 302, "/x").unwrap();
    assert!(next.is_redirected());
    assert!(follow(&next, 302, "/y").unwrap().is_redirected());
}

/// A redirect leaves https for http for no host, held or its own, and any other
/// change of scheme is followed, credentials dropped as on any change of origin.
#[test]
fn https_redirects_to_http_never() {
    let to = |from, to| follow(&first(head("GET", from, SECRETS, Body::None)), 302, to);
    for http in ["http://a.test/", "http://a.test:443/", "http://b.test/"] {
        assert_eq!(
            to("https://a.test/", http).unwrap_err(),
            RedirectRefusal::Downgrade,
            "{http}"
        );
    }
    let next = to("http://a.test/", "https://a.test/").unwrap();
    assert_eq!(next.head().header_names, ["x-keep"]);
    let same = to("https://a.test/", "//a.test/x").unwrap();
    assert_eq!(same.head().header_names.len(), SECRETS.len());
}

/// The order of the refusals, each `Location` at fault by every rule from
/// its own on.
#[test]
fn the_first_rule_broken_is_the_one_said() {
    let hosts = only(&["a.test", "b.test"]);
    let stream = head("POST", A, &[], Body::Stream);
    let mut last = Hop::first(hosts.clone(), stream.clone()).unwrap();
    last.followed = MAX_REDIRECTS;
    let hop = Hop::first(hosts, stream).unwrap();
    let refusal =
        |hop: &Hop, location: &str| hop.follow(307, Some(location.as_bytes())).unwrap_err();
    assert_eq!(
        host_refused(&refusal(&last, "http://u:p@c.test/")),
        "c.test:80"
    );
    assert_eq!(
        refusal(&last, "http://u:p@b.test/"),
        RedirectRefusal::TooMany
    );
    assert_eq!(
        refusal(&hop, "http://u:p@b.test/"),
        RedirectRefusal::Credentials
    );
    assert_eq!(
        refusal(&hop, "/x"),
        RedirectRefusal::StreamBody { status: 307 }
    );
}

/// A `Location` is resolved against the URL that sent it, its bytes read as
/// UTF-8.
#[test]
fn a_location_is_resolved_against_its_response_s_url() {
    let hop = get("http://a.test:8001/dir/page?q=1");
    let cases: &[(&[u8], &str)] = &[
        (b"next", "http://a.test:8001/dir/next"),
        (b"../up", "http://a.test:8001/up"),
        (b"?q=2", "http://a.test:8001/dir/page?q=2"),
        (b"", "http://a.test:8001/dir/page?q=1"),
        (b"//b.test/x", "http://b.test/x"),
        (b"\\\\b.test\\x", "http://b.test/x"),
        (b" /x\t", "http://a.test:8001/x"),
        ("/caf\u{e9}".as_bytes(), "http://a.test:8001/caf%C3%A9"),
        // bytes that aren't UTF-8
        (b"/caf\xe9", "http://a.test:8001/caf%EF%BF%BD"),
        // several values, joined as `Headers` joins them
        (b"/a, /b", "http://a.test:8001/a,%20/b"),
        (
            "http://b\u{fc}cher.test/".as_bytes(),
            "http://xn--bcher-kva.test/",
        ),
    ];
    for &(location, url) in cases {
        let next = hop.follow(302, Some(location)).unwrap().unwrap();
        assert_eq!(next.head().url.as_str(), url);
    }
}

/// A `Location` with no fragment takes the last URL's, and keeps its own, an
/// empty one included.
#[test]
fn a_fragment_carries_over() {
    let hop = get("http://a.test/#frag");
    let next = follow(&hop, 302, "/x").unwrap();
    assert_eq!(next.head().url.as_str(), "http://a.test/x#frag");
    let next = follow(&next, 302, "http://b.test/y").unwrap();
    assert_eq!(next.head().url.as_str(), "http://b.test/y#frag");
    for (location, url) in [
        ("/z#own", "http://b.test/z#own"),
        ("/z#", "http://b.test/z#"),
    ] {
        let own = follow(&next, 302, location).unwrap();
        assert_eq!(own.head().url.as_str(), url);
    }
}

/// Nothing of a URL but its origin is in a hop or a refusal, however it's
/// printed.
#[test]
fn no_secret_is_printed() {
    let secret = "http://a.test/s3cret?token=s3cret#s3cret";
    let hop = get(secret);
    let next = follow(&hop, 302, "http://b.test/s3cret?s3cret").unwrap();
    let credentials = head("GET", "http://s3cret:s3cret@a.test/s3cret", &[], Body::None);
    let mut printed = vec![
        format!("{hop:?}"),
        format!("{next:#?}"),
        format!("{credentials:?}"),
    ];
    assert!(printed[0].contains("http://a.test"));
    let hop = Hop::first(only(&["a.test"]), hop.head().clone()).unwrap();
    for location in [
        "http://[s3cret/",
        "http://s3cret:s3cret@a.test/s3cret",
        "http://b.test/s3cret?s3cret#s3cret",
        "data:,s3cret",
    ] {
        let refusal = hop.follow(302, Some(location.as_bytes())).unwrap_err();
        printed.push(format!("{refusal:?}"));
    }
    for text in printed {
        assert!(!text.contains("s3cret"), "{text}");
    }
}
