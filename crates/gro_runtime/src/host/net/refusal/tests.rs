use std::fmt::Debug;

use url::Url;

use super::super::addresses::reachable;
use super::super::hosts::{
    GrantFault, HostFault, Hosts, InvalidHost, LoopbackGrant, NarrowRefusal,
};
use super::super::redirects::{
    Body, FirstRefusal, Hop, RedirectMode, RedirectRefusal, RequestHead,
};
use super::{NamedBy, NetRefusal};

fn granted(listed: &[&str]) -> Hosts {
    Hosts::granted(listed.iter().copied()).unwrap()
}

/// The first hop of a `GET` of `url`.
fn first(hosts: &Hosts, url: &str) -> Result<Hop, NetRefusal> {
    let head = RequestHead {
        method: "GET".to_owned(),
        url: Url::parse(url).unwrap(),
        header_names: Vec::new(),
        body: Body::None,
        redirect: RedirectMode::Follow,
    };
    Hop::first(hosts.clone(), head).map_err(|refusal| match refusal {
        FirstRefusal::NotGranted(refusal) => refusal,
        FirstRefusal::BadPort => panic!("{url} has a blocked port"),
    })
}

/// The hop `location` asks for of a request to `from`.
fn redirect(hosts: &Hosts, from: &str, location: &str) -> Result<Hop, NetRefusal> {
    let hop = first(hosts, from).unwrap();
    match hop.follow(302, Some(location.as_bytes())) {
        Ok(next) => Ok(next.unwrap()),
        Err(RedirectRefusal::NotGranted(refusal)) => Err(refusal),
        Err(other) => panic!("{location}: {other:?}"),
    }
}

/// The refusal of `hop` at its host's own addresses, or at `looked_up`, what
/// a lookup gives of a host that has none.
fn at(hosts: &Hosts, hop: &Hop, looked_up: Option<&str>) -> NetRefusal {
    let endpoint = hop.endpoint();
    let addresses = endpoint
        .own_addresses()
        .unwrap_or_else(|| vec![looked_up.unwrap().parse().unwrap()]);
    let refused = reachable(addresses, hosts.reach(endpoint).unwrap()).unwrap_err();
    hop.refuse_address(refused)
}

/// Each refusal's target, its cause, and whether it fails a run that catches
/// it.
#[test]
fn each_refusal_says_what_was_refused_and_whether_it_fails_the_run() {
    let a = granted(&["a.test"]);
    let every = granted(&["*"]);
    let own = Hosts::loopback(LoopbackGrant::Whole);
    let named = Hosts::loopback(LoopbackGrant::Named(Some(Box::new(granted(&[
        "localhost",
    ])))));
    let from = "http://a.test/";
    let narrow = |host| match a.narrow([host]) {
        Err(NarrowRefusal::NotGranted(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    let first_at = |hosts: &Hosts, url: &str, looked_up: Option<&str>| {
        at(hosts, &first(hosts, url).unwrap(), looked_up)
    };
    let redirect_at = |location: &str, looked_up: Option<&str>| {
        at(
            &every,
            &redirect(&every, from, location).unwrap(),
            looked_up,
        )
    };
    for (refusal, target, cause, fails_run) in [
        (
            first(&a, "https://b.test./x").unwrap_err(),
            "b.test:443",
            "b.test:443 isn't in this net's hosts",
            true,
        ),
        (
            narrow("b.test"),
            "b.test",
            "b.test isn't in this net's hosts, and narrow only shrinks",
            true,
        ),
        (
            narrow("*"),
            "*",
            "* isn't in this net's hosts, and narrow only shrinks",
            true,
        ),
        (
            narrow("b.test:81"),
            "b.test:81",
            "b.test:81 isn't in this net's hosts, and narrow only shrinks",
            true,
        ),
        (
            first(&a, "ftp://a.test/").unwrap_err(),
            "ftp:",
            "ftp: isn't http or https",
            true,
        ),
        (
            redirect(&a, from, "https://b.test/x").unwrap_err(),
            "b.test:443",
            "a redirect leads to b.test:443, which isn't in this net's hosts",
            false,
        ),
        (
            redirect(&a, from, "http://127.0.0.1/").unwrap_err(),
            "127.0.0.1:80",
            "a redirect leads to 127.0.0.1:80, which isn't in this net's hosts",
            false,
        ),
        (
            redirect(&a, from, "ftp://a.test/").unwrap_err(),
            "ftp:",
            "a redirect leads to ftp:, which isn't http or https",
            false,
        ),
        (
            first(&own, "http://b.test/").unwrap_err(),
            "b.test:80",
            "b.test:80 isn't on the loopback the program listens on",
            true,
        ),
        (
            redirect(&own, "http://localhost/", "http://b.test/x").unwrap_err(),
            "b.test:80",
            "a redirect leads to b.test:80, which isn't on the loopback the program listens on",
            false,
        ),
        (
            first(&named, "http://127.0.0.1:3000/").unwrap_err(),
            "127.0.0.1:3000",
            "this run is in no box, so its programs listen on the machine's loopback",
            true,
        ),
        (
            redirect(&named, "http://localhost/", "http://127.0.0.1:3000/").unwrap_err(),
            "127.0.0.1:3000",
            "this run is in no box, so its programs listen on the machine's loopback",
            false,
        ),
        // what a granted name resolved to is its owner's to say
        (
            first_at(&a, "http://a.test./", Some("10.0.0.5")),
            "a.test:80",
            "a.test resolved to 10.0.0.5, a private address",
            false,
        ),
        (
            first_at(&every, "http://a.test/", Some("::1")),
            "a.test:80",
            "a.test resolved to ::1, a loopback address",
            false,
        ),
        (
            first_at(&every, "http://app.localhost/", Some("127.0.0.1")),
            "app.localhost:80",
            "app.localhost resolved to 127.0.0.1, a loopback address",
            false,
        ),
        (
            first_at(&every, "http://10.0.0.5/", None),
            "10.0.0.5:80",
            "10.0.0.5 is a private address",
            true,
        ),
        (
            first_at(&every, "http://[fd00::1]:81/", None),
            "[fd00::1]:81",
            "fd00::1 is a unique local address",
            true,
        ),
        (
            first_at(&every, "http://localhost/", None),
            "localhost:80",
            "localhost is the machine's loopback",
            true,
        ),
        (
            redirect_at("http://10.0.0.5/", None),
            "10.0.0.5:80",
            "a redirect leads to 10.0.0.5, a private address",
            false,
        ),
        (
            redirect_at("http://[fd00::1]:81/", None),
            "[fd00::1]:81",
            "a redirect leads to fd00::1, a unique local address",
            false,
        ),
        (
            redirect_at("http://localhost/", None),
            "localhost:80",
            "a redirect leads to localhost, which is the machine's loopback",
            false,
        ),
        (
            redirect_at("http://b.test/", Some("10.0.0.5")),
            "b.test:80",
            "a redirect leads to b.test, which resolved to 10.0.0.5, a private address",
            false,
        ),
    ] {
        assert_eq!(refusal.target(), target);
        assert_eq!(refusal.to_string(), cause);
        assert_eq!(refusal.fails_run(), fails_run, "{cause}");
    }
}

/// A server chooses a redirect's scheme, and its length.
#[test]
fn a_redirect_s_scheme_is_cut_at_64_characters_and_the_program_s_isn_t() {
    let hosts = granted(&["*"]);
    for (length, kept) in [(63, 63), (64, 64), (65, 64), (5000, 64)] {
        let url = format!("{}:x", "s".repeat(length));
        let refusal = redirect(&hosts, "http://a.test/", &url).unwrap_err();
        let target = format!("{}:", "s".repeat(kept));
        assert_eq!(refusal.target(), target);
        assert_eq!(
            refusal.to_string(),
            format!("a redirect leads to {target}, which isn't http or https")
        );
        assert!(format!("{refusal:?}").len() < 200);
        assert_eq!(first(&hosts, &url).unwrap_err().target().len(), length + 1);
    }
    assert_eq!(
        NetRefusal::scheme("ftp", NamedBy::Redirect).target(),
        "ftp:"
    );
}

const SECRET: &str = "s3cret";

/// Holds each `Debug` of `value` to lack the secret.
fn assert_no_secret(value: &impl Debug, context: &str) {
    for text in [format!("{value:?}"), format!("{value:#?}")] {
        assert!(!text.contains(SECRET), "{context}: {text}");
    }
}

/// No fault, refusal, target, or cause holds a credential, of URLs made of
/// each scheme, each spelling of credentials, a `*` in them or not, and each
/// host. None is a glob either, the one fault whose item may be printed.
///
/// `user:password@host` as a URL has the scheme `user`, which is printed, so
/// text with no scheme is only tried as a host.
#[test]
fn nothing_printed_holds_a_credential() {
    let users = ["user", "u*er", "%2a", "", "s3cret", "us\u{ff0a}er"];
    let passwords = [
        "s3cret",
        "s3cret*",
        "*s3cret",
        "s3cret:1",
        "s3cret%2a",
        "s3cret:*",
    ];
    let separators = [":", "%3a", "\u{ff1a}"];
    let ats = ["@", "%40", "\u{ff20}"];
    let hosts = [
        "b.test",
        "*.b.test",
        "*",
        "127.0.0.1",
        "[::1]:80",
        "a.test:81",
    ];
    let every = granted(&["*"]);
    let a = granted(&["a.test"]);
    // with no `@`, or a `*` past it
    for text in [
        "user:s3cret*",
        "user:sec*ret",
        "u*er:s3cret",
        "https://user:s3cret@*.x",
        "https://user:secret@*.x",
    ] {
        assert_no_credential_in_fault(&every, text);
    }
    let mut tried = 0;
    for scheme in ["", "//", "http://", "https://", "ftp://", "HTTP://"] {
        for (user, password) in users
            .iter()
            .flat_map(|user| passwords.map(|password| (user, password)))
        {
            for (separator, at) in separators
                .iter()
                .flat_map(|separator| ats.map(|at| (separator, at)))
            {
                for host in hosts {
                    for rest in ["", "/s3cret?s3cret#s3cret"] {
                        let text = format!("{scheme}{user}{separator}{password}{at}{host}{rest}");
                        tried += 1;
                        assert_no_credential_in_fault(&every, &text);
                        if at != "@" || scheme.is_empty() {
                            continue;
                        }
                        check_url(&a, &every, &text);
                    }
                }
            }
        }
    }
    assert!(tried > 10_000, "{tried}");
}

/// Holds `text` to be refused as a host, by `narrow` and as a grant, by a
/// fault that isn't a glob and prints no secret.
fn assert_no_credential_in_fault(every: &Hosts, text: &str) {
    let NarrowRefusal::Invalid(InvalidHost { index: 0, fault }) = every.narrow([text]).unwrap_err()
    else {
        panic!("{text} is a host");
    };
    let refused = Hosts::granted([text]).unwrap_err();
    assert_eq!(refused.fault, GrantFault::Host(fault), "{text}");
    assert_ne!(fault, HostFault::Glob, "{text}");
    assert_no_secret(&fault, text);
    assert_no_secret(&refused, text);
}

/// Holds what `text`, a URL with credentials, is refused as, by a call and by
/// a redirect, to print none of them.
fn check_url(a: &Hosts, every: &Hosts, text: &str) {
    for hosts in [a, every] {
        let mut refusals = Vec::new();
        if let Ok(url) = Url::parse(text) {
            match first(hosts, url.as_str()) {
                Ok(hop) => {
                    assert_no_secret(&hop, text);
                    let address = "10.0.0.5".parse().unwrap();
                    if let Err(refused) = reachable([address], hosts.reach(hop.endpoint()).unwrap())
                    {
                        refusals.push(hop.refuse_address(refused));
                    }
                }
                Err(refusal) => refusals.push(refusal),
            }
        }
        let hop = first(hosts, "http://a.test/").unwrap();
        match hop.follow(302, Some(text.as_bytes())).unwrap_err() {
            RedirectRefusal::NotGranted(refusal) => refusals.push(refusal),
            other => assert_no_secret(&other, text),
        }
        for refusal in refusals {
            assert_no_secret(&refusal, text);
            assert_no_secret(&refusal.target(), text);
            assert_no_secret(&refusal.to_string(), text);
        }
    }
}
