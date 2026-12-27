use url::{Host, Url};

use super::{HostFault, HostGrant, Hosts, InvalidHost, NarrowRefusal, NotGranted};

/// The set of `hosts`, as a run is granted them.
fn only(hosts: &[&str]) -> Hosts {
    Hosts::only(hosts.iter().copied()).unwrap()
}

/// `text` as a grant prints, or why it isn't a host.
fn spelled(text: &str) -> Result<String, HostFault> {
    HostGrant::parse(text).map(|grant| grant.to_string())
}

/// Whether `hosts` holds `url`'s host.
fn holds(hosts: &Hosts, url: &str) -> bool {
    hosts.check(&Url::parse(url).unwrap()).is_ok()
}

/// What `hosts` refuses `url` as, the text a refusal's target is.
fn refused(hosts: &Hosts, url: &str) -> String {
    match hosts.check(&Url::parse(url).unwrap()).unwrap_err() {
        NotGranted::Scheme(scheme) => format!("{scheme}:"),
        NotGranted::Host(endpoint) => endpoint.to_string(),
    }
}

/// Whether `narrow` refuses `child` as a host `parent` doesn't hold.
fn is_not_held(parent: &Hosts, child: &str) -> bool {
    matches!(parent.narrow([child]), Err(NarrowRefusal::NotHeld(_)))
}

#[test]
fn narrow_shrinks_and_never_widens() {
    let any_port = only(&["localhost"]);
    let one_port = any_port.narrow(["localhost:3000"]).unwrap();
    assert_eq!(any_port.narrow(["localhost"]).unwrap(), any_port);
    assert_eq!(one_port.narrow(["localhost:3000"]).unwrap(), one_port);
    assert!(is_not_held(&one_port, "localhost"));
    assert!(is_not_held(&one_port, "localhost:3001"));
    assert!(is_not_held(&any_port, "example.com"));
    assert!(is_not_held(&only(&[]), "localhost"));
}

/// A host is named by the run's grant alone, never by narrowing every host
/// to it, however often.
#[test]
fn naming_a_host_of_every_one_is_no_grant_of_it_by_name() {
    let url = Url::parse("http://127.0.0.1:81/").unwrap();
    let every = Hosts::every();
    let of_every = every.narrow(["127.0.0.1"]).unwrap();
    let named = only(&["127.1", "a.test"]);
    for (hosts, is_named) in [
        (&every, false),
        (&of_every, false),
        (&of_every.narrow(["127.0.0.1:81"]).unwrap(), false),
        (&named, true),
        (&named.narrow(["127.0.0.1:81"]).unwrap(), true),
    ] {
        assert_eq!(hosts.check(&url).unwrap().named, is_named, "{hosts:?}");
    }
}

/// An empty list is a set of no hosts, never the set of every one, and stays
/// empty.
#[test]
fn an_empty_list_reaches_nothing() {
    let none = only(&[]);
    assert_ne!(none, Hosts::every());
    assert!(!holds(&none, "http://127.0.0.1:1/"));
    assert_eq!(none.narrow([]).unwrap(), none);
}

/// Each host is read and checked before the next, so the first at fault is
/// the one named, whichever its fault.
#[test]
fn narrow_refuses_the_first_host_at_fault() {
    let parent = only(&["a.test", "b.test"]);
    assert_eq!(
        parent.narrow(["a.test", "*", "c.test"]),
        Err(NarrowRefusal::Invalid(InvalidHost {
            index: 1,
            fault: HostFault::Glob
        }))
    );
    assert_eq!(
        Hosts::only(["a.test", ".", "*"]),
        Err(InvalidHost {
            index: 1,
            fault: HostFault::NotAHost
        })
    );
    assert_eq!(
        parent.narrow(["b.test", "c.test:81", "*"]),
        Err(NarrowRefusal::NotHeld(
            HostGrant::parse("c.test:81").unwrap()
        ))
    );
}

#[test]
fn a_star_is_a_glob_wherever_it_is() {
    for host in [
        "*",
        "*.example.com",
        "exa*mple.com",
        "http://*/",
        // one that only percent-decoding or IDNA's mapping shows
        "%2a.example.com",
        "\u{ff0a}.example.com",
    ] {
        assert_eq!(spelled(host), Err(HostFault::Glob), "{host}");
    }
}

#[test]
fn anything_but_a_host_is_refused() {
    for host in [
        "",
        ".",
        ":80",
        "http://example.com",
        "example.com/path",
        "example.com?q",
        "example.com#f",
        "user@example.com",
        "user:secret@example.com",
        "exa\tmple.com",
        "example.com\n",
        "example.com\u{1}",
        "example.com\u{85}",
        "exa mple.com",
        " example.com",
        "example.com\u{a0}",
        "example.com\u{2028}",
        "\u{feff}example.com",
        "exam\\ple.com",
        "example.com:",
        "example.com:port",
        "example.com:-1",
        "example.com:65536",
        "example.com:70000",
        "example.com:80:80",
        "::1",
        "[::1",
        "[::1%25lo]",
        "[127.0.0.1]",
        "256.0.0.1",
        "1.2.3.4.5",
        "0x100000000",
        // a delimiter that only percent-decoding or IDNA's mapping shows
        "example.com%2fpath",
        "user%40example.com",
        "example.com%00",
        "example.com%3a80",
        "example.com\u{ff0f}path",
        "user\u{ff20}example.com",
        // punycode of nothing
        "xn--",
        "xn--a.example",
    ] {
        assert_eq!(spelled(host), Err(HostFault::NotAHost), "{host:?}");
    }
}

/// Every spelling of a host is the host it reaches, so none passes as
/// another's.
#[test]
fn a_host_is_what_its_spelling_reaches() {
    for (spelling, host) in [
        ("example.com", "example.com"),
        ("EXAMPLE.com", "example.com"),
        ("example.com.", "example.com"),
        ("ex%61mple.com", "example.com"),
        ("\u{ff45}xample\u{3002}com", "example.com"),
        ("exam\u{ad}ple.com", "example.com"),
        ("b\u{fc}cher.example", "xn--bcher-kva.example"),
        ("B\u{dc}CHER.example", "xn--bcher-kva.example"),
        ("XN--bcher-kva.example", "xn--bcher-kva.example"),
        ("EXAMPLE.com.:8080", "example.com:8080"),
        // loopback, however it's spelled
        ("127.0.0.1", "127.0.0.1"),
        ("127.0.0.1.", "127.0.0.1"),
        ("127.1", "127.0.0.1"),
        ("127.0.1", "127.0.0.1"),
        ("0x7f.1", "127.0.0.1"),
        ("0x7f.0.0.1", "127.0.0.1"),
        ("0177.0.0.01", "127.0.0.1"),
        ("2130706433", "127.0.0.1"),
        ("0x7f000001", "127.0.0.1"),
        ("017700000001", "127.0.0.1"),
        ("%31%32%37.1", "127.0.0.1"),
        (
            "\u{ff11}\u{ff12}\u{ff17}.\u{ff10}.\u{ff10}.\u{ff11}",
            "127.0.0.1",
        ),
        ("127\u{3002}1", "127.0.0.1"),
        // an IPv6 address stays the one it is, a mapped one included
        ("[::1]", "[::1]"),
        ("[0:0:0:0:0:0:0:1]", "[::1]"),
        ("[::ffff:127.0.0.1]", "[::ffff:7f00:1]"),
        ("[::FFFF:7F00:1]", "[::ffff:7f00:1]"),
        ("[::1]:9000", "[::1]:9000"),
        // a port is a number
        ("example.com:080", "example.com:80"),
        ("example.com:00443", "example.com:443"),
        ("example.com:80", "example.com:80"),
        ("example.com:443", "example.com:443"),
        ("example.com:0", "example.com:0"),
        ("example.com:65535", "example.com:65535"),
    ] {
        assert_eq!(spelled(spelling), Ok(host.to_owned()), "{spelling:?}");
    }
}

#[test]
fn spellings_of_one_name_are_one_grant() {
    for group in [
        &[
            "example.com",
            "EXAMPLE.com",
            "example.com.",
            "ex%61mple.com",
        ][..],
        &["127.0.0.1", "127.1", "0x7f.0.0.1"],
        &["[::1]", "[0:0:0:0:0:0:0:1]"],
        &["example.com:8080", "EXAMPLE.com.:8080"],
    ] {
        for parent in group {
            for child in group {
                assert_eq!(
                    only(&[*parent]).narrow([*child]).unwrap(),
                    only(&[*parent]),
                    "{parent} covers {child}"
                );
            }
        }
    }
    assert!(is_not_held(&only(&["localhost"]), "127.0.0.1"));
    assert!(is_not_held(&only(&["127.0.0.1"]), "[::ffff:127.0.0.1]"));
}

/// One trailing dot is a name's own spelling, and two aren't, on the grant's
/// side and on the URL's. A number with two is a name, not an address.
#[test]
fn only_one_trailing_dot_is_dropped() {
    let one = only(&["example.com"]);
    assert!(is_not_held(&one, "example.com.."));
    assert!(holds(&one, "http://example.com./"));
    assert_eq!(refused(&one, "http://example.com../"), "example.com..:80");
    assert_eq!(refused(&one, "http://other.com./"), "other.com:80");
    let two = only(&["example.com.."]);
    assert!(holds(&two, "http://example.com../"));
    assert!(!holds(&two, "http://example.com./"));
    assert!(!holds(&only(&["127.0.0.1"]), "http://127.0.0.1../"));
    assert!(!holds(&only(&["127.0.0.1.."]), "http://127.0.0.1/"));
}

/// A name is resolved as its URL spells it, and printed as it's granted.
#[test]
fn an_endpoint_keeps_the_trailing_dot_it_prints_without() {
    for (url, host, printed) in [
        ("http://example.com/", "example.com", "example.com:80"),
        ("http://example.com./", "example.com.", "example.com:80"),
        ("http://example.com../", "example.com..", "example.com..:80"),
    ] {
        let endpoint = Hosts::every().check(&Url::parse(url).unwrap()).unwrap();
        assert_eq!(endpoint.host, Host::Domain(host.to_owned()), "{url}");
        assert_eq!(endpoint.to_string(), printed, "{url}");
    }
}

/// A grant printed is the grant, so one shown or handed on as text is the
/// one held.
#[test]
fn a_grant_reads_back_as_itself() {
    for host in [
        "example.com.",
        "example.com..",
        "EXAMPLE.com.:80",
        "b\u{fc}cher.example",
        "0x7f.1:443",
        "[0::1]:9000",
        "[::ffff:127.0.0.1]",
    ] {
        let grant = HostGrant::parse(host).unwrap();
        assert_eq!(HostGrant::parse(&grant.to_string()), Ok(grant), "{host}");
    }
}

#[test]
fn a_host_grant_matches_its_normalized_spellings_any_port() {
    let hosts = only(&["EXAMPLE.com"]);
    for url in [
        "http://example.com/a",
        "https://example.com.:8443/b",
        "http://EXAMPLE.COM/c",
        "http://ex%61mple.com:1/",
    ] {
        assert!(holds(&hosts, url), "{url}");
    }
    for url in [
        "http://www.example.com/",
        "http://example.com.evil.test/",
        "http://example.co/",
        "http://evil.test/example.com",
        "http://example.com@evil.test/",
        "http://evil.test?example.com",
        "http://evil.test#example.com",
    ] {
        assert!(!holds(&hosts, url), "{url}");
    }
}

#[test]
fn a_port_grant_matches_that_port_a_default_spelled_or_not() {
    let https = only(&["example.com:443"]);
    assert!(holds(&https, "https://example.com/a"));
    assert!(holds(&https, "https://example.com:443/b"));
    assert!(holds(&https, "http://example.com:443/b"));
    assert_eq!(refused(&https, "http://example.com/c"), "example.com:80");
    assert_eq!(
        refused(&https, "https://example.com:8443/d"),
        "example.com:8443"
    );
    let http = only(&["example.com:080"]);
    assert!(holds(&http, "http://example.com/e"));
    assert!(holds(&http, "https://example.com:80/e"));
    assert_eq!(refused(&http, "https://example.com/f"), "example.com:443");
    assert_eq!(refused(&http, "http://example.com:81/"), "example.com:81");
    assert!(is_not_held(&http, "example.com:443"));
}

#[test]
fn a_granted_ip_and_ipv6_literal_match() {
    let hosts = only(&["10.0.0.1", "[::1]:9000"]);
    assert!(holds(&hosts, "http://10.0.0.1:1234/a"));
    assert!(holds(&hosts, "http://0xa.1/a"));
    assert!(holds(&hosts, "http://[::1]:9000/b"));
    assert!(holds(&hosts, "http://[0::1]:9000/b"));
    assert_eq!(refused(&hosts, "http://[::1]:9001/c"), "[::1]:9001");
}

#[test]
fn only_http_and_https_on_every_set() {
    for hosts in [Hosts::every(), only(&["example.com", "x"])] {
        for (url, scheme) in [
            ("data:,x", "data:"),
            ("blob:http://x/y", "blob:"),
            ("file:///etc/passwd", "file:"),
            ("ftp://example.com/", "ftp:"),
            ("ws://example.com/", "ws:"),
            ("gro://example.com/", "gro:"),
        ] {
            assert_eq!(refused(&hosts, url), scheme, "{url}");
        }
    }
    assert!(holds(&Hosts::every(), "https://anything.example/"));
    assert!(holds(&Hosts::every(), "http://anything.example:1/"));
}

/// A refusal names the host and the port, or the scheme, and nothing else of
/// the URL, however it's printed.
#[test]
fn a_refusal_holds_no_secret() {
    let hosts = only(&["localhost"]);
    let url = "http://user:s3cret@example.com:8080/s3cret?token=s3cret#s3cret";
    assert_eq!(refused(&hosts, url), "example.com:8080");
    for url in [url, "data:,s3cret", "file:///s3cret"] {
        let refusal = hosts.check(&Url::parse(url).unwrap()).unwrap_err();
        assert!(!format!("{refusal:?}").contains("s3cret"), "{url}");
    }
    let refusal = hosts.narrow(["user:s3cret@example.com"]).unwrap_err();
    assert!(!format!("{refusal:?}").contains("s3cret"));
}
