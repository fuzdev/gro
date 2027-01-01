use url::{Host, Url};

use super::super::addresses::{Reach, reachable};
use super::super::refusal::{NamedBy, NetRefusal};
use super::{
    BAD_PORTS, GrantFault, HostFault, HostGrant, HostList, Hosts, InvalidGrant, InvalidHost,
    LoopbackGrant, NarrowRefusal, Requested,
};

/// The set of `hosts`, as a run is granted them.
fn only(hosts: &[&str]) -> Hosts {
    Hosts::granted(hosts.iter().copied()).unwrap()
}

/// Every host at a public address, as `*` grants.
fn every() -> Hosts {
    only(&["*"])
}

/// What `hosts` makes of `url`, given by the program.
fn check(hosts: &Hosts, url: &str) -> Result<super::Endpoint, NetRefusal> {
    hosts.check(&Url::parse(url).unwrap(), NamedBy::Program)
}

/// The addresses `hosts` reaches `url`'s host at, one it holds.
fn reach(hosts: &Hosts, url: &str) -> Reach {
    hosts.reach(&check(hosts, url).unwrap()).unwrap()
}

/// `text` as a grant prints, or why it isn't a host.
fn spelled(text: &str) -> Result<String, HostFault> {
    HostGrant::parse(text).map(|grant| grant.to_string())
}

/// Whether `hosts` holds `url`'s host.
fn holds(hosts: &Hosts, url: &str) -> bool {
    check(hosts, url).is_ok()
}

/// What `hosts` refuses `url` as, the text a refusal's target is.
fn refused(hosts: &Hosts, url: &str) -> String {
    check(hosts, url).unwrap_err().target()
}

/// Whether `narrow` refuses `child` as a host `parent` doesn't hold.
fn is_not_held(parent: &Hosts, child: &str) -> bool {
    matches!(
        parent.narrow([child]),
        Err(NarrowRefusal::NotGranted(NetRefusal::Narrow(_)))
    )
}

#[test]
fn narrow_shrinks_and_never_widens() {
    let any_port = only(&["localhost"]);
    let one_port = any_port.narrow(["localhost:3000"]).unwrap();
    let same = any_port.narrow(["localhost"]).unwrap();
    assert_eq!(same.narrow(["localhost"]).unwrap(), same);
    assert_eq!(same.narrow(["localhost:3000"]).unwrap(), one_port);
    assert_eq!(one_port.narrow(["localhost:3000"]).unwrap(), one_port);
    assert!(is_not_held(&one_port, "localhost"));
    assert!(is_not_held(&one_port, "localhost:3001"));
    assert!(is_not_held(&any_port, "example.com"));
    assert!(is_not_held(&only(&[]), "localhost"));
}

/// A host is named by the run's grant alone, never by narrowing every host
/// to it, however often, and stays named however it's narrowed.
#[test]
fn narrowing_to_a_host_never_names_it() {
    let url = "http://127.0.0.1:81/";
    let loopback = Reach::Address("127.0.0.1".parse().unwrap());
    let of_every = every().narrow(["127.0.0.1"]).unwrap();
    let named = only(&["127.1", "a.test"]);
    let union = only(&["*", "127.0.0.1"]);
    for (hosts, reached) in [
        (&every(), Reach::Public),
        (&of_every, Reach::Public),
        (&of_every.narrow(["127.0.0.1:81"]).unwrap(), Reach::Public),
        (&named, loopback),
        (&named.narrow(["127.0.0.1:81"]).unwrap(), loopback),
        (&union, loopback),
        (&union.narrow(["127.0.0.1"]).unwrap(), loopback),
        (&Hosts::unconfined(), Reach::Any),
        (
            &Hosts::unconfined().narrow(["127.0.0.1"]).unwrap(),
            Reach::Any,
        ),
    ] {
        assert_eq!(reach(hosts, url), reached, "{hosts:?}");
    }
}

/// A host named on one port is named there alone, though `*` holds it on
/// every one, and a narrower handle has the same names.
#[test]
fn a_host_is_named_on_its_port_alone() {
    let union = only(&["*", "10.0.0.5:80", "localhost:3000"]);
    let address = Reach::Address("10.0.0.5".parse().unwrap());
    for hosts in [
        &union,
        &union.narrow(["10.0.0.5", "localhost"]).unwrap(),
        &union
            .narrow([
                "10.0.0.5:80",
                "10.0.0.5:81",
                "localhost:3000",
                "localhost:80",
            ])
            .unwrap(),
    ] {
        assert_eq!(reach(hosts, "http://10.0.0.5/"), address);
        assert_eq!(reach(hosts, "https://10.0.0.5:80/"), address);
        assert_eq!(reach(hosts, "http://10.0.0.5:81/"), Reach::Public);
        assert_eq!(reach(hosts, "http://localhost:3000/"), Reach::Loopback);
        assert_eq!(reach(hosts, "http://localhost/"), Reach::Public);
    }
    // what a handle doesn't hold is reached nowhere, named or not
    let narrower = union.narrow(["b.test"]).unwrap();
    let named = check(&union, "http://10.0.0.5/").unwrap();
    assert_eq!(narrower.reach(&named), None);
}

/// Only `localhost` itself is the name that reaches loopback.
#[test]
fn localhost_is_one_name() {
    let names = [
        "localhost",
        "app.localhost",
        "localhost.test",
        "localhost..",
    ];
    let hosts = only(&names);
    for (url, reached) in [
        ("http://localhost/", Reach::Loopback),
        ("http://LOCALHOST.:81/", Reach::Loopback),
        ("http://app.localhost/", Reach::Public),
        ("http://localhost.test/", Reach::Public),
        ("http://localhost../", Reach::Public),
    ] {
        assert_eq!(reach(&hosts, url), reached, "{url}");
    }
}

/// An address and `localhost` are never looked up, and what they are is
/// checked all the same: a bare `*` reaches none of these.
#[test]
fn only_a_name_is_looked_up() {
    for (host, own) in [
        ("localhost", Some(&["::1", "127.0.0.1"][..])),
        ("LOCALHOST.", Some(&["::1", "127.0.0.1"])),
        ("127.1", Some(&["127.0.0.1"])),
        ("[::1]", Some(&["::1"])),
        ("[::ffff:127.0.0.1]", Some(&["::ffff:127.0.0.1"])),
        ("app.localhost", None),
        ("localhost..", None),
        ("a.test", None),
    ] {
        let endpoint = check(&every(), &format!("http://{host}/")).unwrap();
        let own = own.map(|own| own.iter().map(|address| address.parse().unwrap()).collect());
        assert_eq!(endpoint.own_addresses(), own, "{host}");
        if let Some(own) = own {
            assert!(reachable(own, Reach::Public).is_err(), "{host}");
        }
    }
}

/// What a request comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// It's sent.
    Ok,
    /// Its host isn't held.
    H,
    /// Its address is refused.
    A,
}

/// Each grant by where a request goes.
#[test]
fn a_grant_reaches_what_it_says() {
    use Cell::{A, H, Ok as O};
    // each column's URL host, and what it resolves to
    let columns = [
        ("a.test", "93.184.215.14"),
        ("a.test", "10.0.0.5"),
        ("a.test", "127.0.0.1"),
        ("localhost", "127.0.0.1"),
        ("127.0.0.1", "127.0.0.1"),
        ("[::1]", "::1"),
        ("10.0.0.5", "10.0.0.5"),
        ("93.184.215.14", "93.184.215.14"),
    ];
    let rows: &[(Hosts, u16, [Cell; 8])] = &[
        (only(&["a.test"]), 80, [O, A, A, H, H, H, H, H]),
        (only(&["a.test:8080"]), 8080, [O, A, A, H, H, H, H, H]),
        (only(&["a.test:8080"]), 8081, [H, H, H, H, H, H, H, H]),
        (only(&["localhost"]), 80, [H, H, H, O, H, H, H, H]),
        (only(&["127.0.0.1"]), 80, [H, H, H, H, O, H, H, H]),
        (only(&["[::1]"]), 80, [H, H, H, H, H, O, H, H]),
        (only(&["10.0.0.5"]), 80, [H, H, H, H, H, H, O, H]),
        (every(), 80, [O, A, A, A, A, A, A, O]),
        (only(&["*", "localhost"]), 80, [O, A, A, O, A, A, A, O]),
        (only(&["localhost", "*"]), 80, [O, A, A, O, A, A, A, O]),
        (only(&["*", "10.0.0.5:80"]), 80, [O, A, A, A, A, A, O, O]),
        (only(&["*", "10.0.0.5:80"]), 81, [O, A, A, A, A, A, A, O]),
        (
            every().narrow(["10.0.0.5"]).unwrap(),
            80,
            [H, H, H, H, H, H, A, H],
        ),
        (Hosts::unconfined(), 80, [O; 8]),
        (only(&[]), 80, [H; 8]),
    ];
    for (hosts, port, cells) in rows {
        for ((host, resolved), cell) in columns.iter().zip(cells) {
            let url = format!("http://{host}:{port}/");
            let came_to = check(hosts, &url).map_or(H, |endpoint| {
                let reach = hosts.reach(&endpoint).unwrap();
                reachable([resolved.parse().unwrap()], reach).map_or(A, |_| O)
            });
            assert_eq!(came_to, *cell, "{url} at {resolved} by {hosts:?}");
        }
    }
}

/// An empty list is a set of no hosts, never the set of every one, and stays
/// empty.
#[test]
fn an_empty_list_reaches_nothing() {
    let none = only(&[]);
    assert_ne!(none, every());
    assert!(!holds(&none, "http://127.0.0.1:1/"));
    let narrower = every().narrow([]).unwrap();
    assert!(!holds(&narrower, "http://a.test/"));
    assert_eq!(narrower.narrow([]).unwrap(), narrower);
    assert!(is_not_held(&narrower, "*"));
}

/// Each host is read and checked before the next, so the first at fault is
/// the one named, whichever its fault.
#[test]
fn narrow_refuses_the_first_host_at_fault() {
    let parent = only(&["a.test", "b.test"]);
    assert_eq!(
        parent.narrow(["a.test", "*x", "c.test"]),
        Err(NarrowRefusal::Invalid(InvalidHost {
            index: 1,
            fault: HostFault::Glob
        }))
    );
    assert_eq!(
        Hosts::granted(["*", ".", "*test"]),
        Err(InvalidGrant {
            index: 1,
            fault: GrantFault::Host(HostFault::NotAHost)
        })
    );
    assert_eq!(
        parent.narrow(["b.test", "c.test:81", "*x"]),
        Err(NarrowRefusal::NotGranted(NetRefusal::Narrow(
            Requested::parse("c.test:81").unwrap()
        )))
    );
    assert_eq!(
        parent.narrow(["b.test", "*", "c.test"]),
        Err(NarrowRefusal::NotGranted(NetRefusal::Narrow(
            Requested::Every
        )))
    );
}

#[test]
fn a_star_but_one_before_a_name_is_a_glob() {
    for host in [
        "*",
        "exa*mple.com",
        "a*b",
        "*github.com",
        "a*.example.com",
        "a.*.com",
        "*.*.com",
        "*.a*.com",
        "*:443",
        "10.0.0.*",
        // before no name
        "*.",
        "*..",
        "*...",
        "*.:80",
        "*..example.com",
        "*.%2eexample.com",
        "*.\u{3002}example.com",
        // one that only percent-decoding or IDNA's mapping shows
        "%2a.example.com",
        "*.%2a.example.com",
        "\u{ff0a}.example.com",
        // the dot too
        "*%2eexample.com",
        "*\u{3002}example.com",
    ] {
        assert_eq!(spelled(host), Err(HostFault::Glob), "{host}");
    }
}

/// Each fault a string has, the first of them where it has several.
#[test]
fn anything_but_a_host_is_refused_as_what_it_is() {
    use HostFault::{Empty, MoreThanAHost, NotAHost, Port, Scheme, UnbracketedIpv6};
    let cases: &[(HostFault, &[&str])] = &[
        (Empty, &[""]),
        (
            Scheme,
            &[
                "http://example.com",
                "HTTPS://example.com:8080/x",
                "https://user:secret@example.com",
                "https://user:secret@*.x",
                "http://*/",
                "http://",
                "x-y+z.1://h",
            ],
        ),
        (
            MoreThanAHost,
            &[
                "example.com/path",
                "example.com?q",
                "example.com#f",
                "user@example.com",
                "user:secret@example.com",
                "user:secret@*.example.com",
                "*/path",
                "exa\tmple.com",
                "example.com\n",
                "example.com\u{1}",
                "example.com\u{85}",
                "exa mple.com",
                " example.com",
                " ",
                "example.com\u{a0}",
                "example.com\u{2028}",
                "\u{feff}example.com",
                "exam\\ple.com",
                "exa mple.com:port",
                // no scheme before it
                "://example.com",
                "*://example.com",
                "example.com/?to=http://a.test",
            ],
        ),
        (
            Port,
            &[
                "example.com:",
                "example.com:port",
                "example.com:-1",
                "example.com:+1",
                "example.com:65536",
                "example.com:70000",
                "example.com:\u{ff18}0",
                "[::1]:",
                "[::1]:x",
                "user:secret",
                // before a `*` on either side of the colon
                "*:port",
                "user:sec*ret",
                "example.com:*",
            ],
        ),
        (
            UnbracketedIpv6,
            &["::1", "::", "::1:3000", "FD00::1", "::ffff:127.0.0.1"],
        ),
        (
            NotAHost,
            &[
                ".",
                ":80",
                ":",
                "example.com:80:80",
                "user:se*cret:1",
                "::1%lo",
                "::*",
                // a `*` in or before what would be an address
                "*.0.0.1",
                "*.4",
                "*.1.2.3.4",
                "*.1.2.3.4:80",
                "*.0x7f.1",
                "*.%31.2.3.4",
                "*.[::1]",
                "*.[::1]:80",
                "*.::1",
                "[::*]:80",
                "[::1",
                "[::1]x",
                "[::1%25lo]",
                "[127.0.0.1]",
                "256.0.0.1",
                "1.2.3.4.5",
                "0x100000000",
                // a delimiter that only percent-decoding or IDNA's mapping
                // shows, a `*` beside it or not
                "example.com%2fpath",
                "user%40example.com",
                "user%3ase*cret%40example.com",
                "user\u{ff1a}se*cret\u{ff20}example.com",
                "example.com%00",
                "example.com%3a80",
                "example.com\u{ff0f}path",
                "user\u{ff20}example.com",
                // punycode of nothing
                "xn--",
                "xn--a.example",
            ],
        ),
    ];
    for (fault, hosts) in cases {
        for host in *hosts {
            assert_eq!(spelled(host), Err(*fault), "{host:?}");
        }
    }
}

/// A port Fetch blocks is a grant of nothing, so a run can't be granted one,
/// where `narrow` takes it as any other.
#[test]
fn a_blocked_port_is_a_fault_of_a_grant_alone() {
    for &port in BAD_PORTS {
        let host = format!("a.test:{port}");
        assert_eq!(
            Hosts::granted(["*", &host]),
            Err(InvalidGrant {
                index: 1,
                fault: GrantFault::BlockedPort(port)
            })
        );
        for parent in [every(), only(&["a.test"])] {
            assert!(parent.narrow([&*host]).is_ok(), "{host}");
        }
    }
    // a host is one before its port is looked at
    assert_eq!(
        Hosts::granted(["a.*.test:25"]).unwrap_err().fault,
        GrantFault::Host(HostFault::Glob)
    );
    assert_eq!(
        Hosts::granted(["*.test:25"]).unwrap_err().fault,
        GrantFault::BlockedPort(25)
    );
}

/// A name holding a `=` is one no run can be granted, however the `=` is spelled,
/// where `narrow` takes it as any other name.
#[test]
fn a_name_with_an_equals_sign_is_a_fault_of_a_grant_alone() {
    for name in [
        "nas.lan=private",
        "nas%3dlan",
        "nas\u{ff1d}lan",
        "=",
        "a=b:80",
        "*.nas=lan",
        "*.nas%3dlan:80",
    ] {
        for (listed, index) in [
            (vec![name], 0),
            (vec!["a.test", name], 1),
            (vec!["*", name, "a.test", "=b"], 1),
        ] {
            assert_eq!(
                Hosts::granted(listed),
                Err(InvalidGrant {
                    index,
                    fault: GrantFault::Host(HostFault::NotAHost)
                }),
                "{name}"
            );
        }
        assert!(every().narrow([name]).is_ok(), "{name}");
    }
}

/// A fault an item has beside its `=`, or that a later item has, is the one
/// refused.
#[test]
fn an_equals_sign_is_the_last_fault_looked_for() {
    use HostFault::{Glob, MoreThanAHost, NotAHost, Port, Scheme};
    for (listed, index, fault) in [
        (&["nas.lan=192.168.1.20"][..], 0, NotAHost),
        (&["nas.lan=[fd00::20]"], 0, NotAHost),
        (&["nas.lan:8443=192.168.1.20"], 0, Port),
        (&["*=x"], 0, Glob),
        (&["a.test?key=secret"], 0, MoreThanAHost),
        // URLs cut at a comma in a password and in a query
        (&["user:a=b", "c=d@a.test"], 1, MoreThanAHost),
        (&["https://a.test/?key=1", "2=3"], 0, Scheme),
        (&["a=b", "user:secret"], 1, Port),
    ] {
        assert_eq!(
            Hosts::granted(listed.iter().copied()),
            Err(InvalidGrant {
                index,
                fault: GrantFault::Host(fault)
            }),
            "{listed:?}"
        );
    }
    assert_eq!(
        Hosts::granted(["a=b:25"]).unwrap_err().fault,
        GrantFault::BlockedPort(25)
    );
}

/// Only a literal `*`, alone, is every host.
#[test]
fn a_star_alone_is_every_host() {
    assert_eq!(only(&["*", "*"]), every());
    assert_eq!(only(&["a.test", "*"]), only(&["*", "a.test"]));
    for star in ["%2a", "\u{ff0a}", "*.", "*:80"] {
        assert_eq!(
            Hosts::granted([star]).unwrap_err().fault,
            GrantFault::Host(HostFault::Glob),
            "{star}"
        );
        assert_eq!(
            every().narrow([star]),
            Err(NarrowRefusal::Invalid(InvalidHost {
                index: 0,
                fault: HostFault::Glob
            })),
            "{star}"
        );
    }
    for star in [" *", "* ", "*\n", "\u{feff}*"] {
        assert_eq!(
            Hosts::granted([star]).unwrap_err().fault,
            GrantFault::Host(HostFault::MoreThanAHost),
            "{star:?}"
        );
    }
}

/// `*` is held by a set of every host alone, and only one narrowed to it is another.
#[test]
fn a_star_is_narrowed_to_from_every_host_alone() {
    for parent in [
        every(),
        only(&["a.test", "*"]),
        Hosts::unconfined(),
        every().narrow(["*"]).unwrap(),
        Hosts::unconfined().narrow(["a.test", "*"]).unwrap(),
    ] {
        let child = parent.narrow(["*"]).unwrap();
        assert!(holds(&child, "https://b.test:8443/"), "{parent:?}");
        assert_eq!(child.ports(), None);
        assert_eq!(child.narrow(["*"]).unwrap(), child);
        assert!(!is_not_held(&child, "*.example.com"));
        assert_eq!(
            child.narrow(["a.test:80"]).unwrap().ports(),
            Some([80].into())
        );
    }
    for parent in [
        only(&[]),
        only(&["a.test", "*.test"]),
        every().narrow(["a.test"]).unwrap(),
        Hosts::unconfined().narrow(["*.com"]).unwrap(),
        Hosts::loopback(LoopbackGrant::Whole),
        Hosts::loopback(LoopbackGrant::Named(Some(Box::new(every())))),
    ] {
        assert!(is_not_held(&parent, "*"), "{parent:?}");
    }
}

/// What a run named is reached further than `*` reaches only by a handle that
/// was narrowed to it by name each time, and on the ports that both name.
#[test]
fn a_star_carries_over_nothing_the_run_named() {
    let address = |text: &str| Reach::Address(text.parse().unwrap());
    let run = only(&["*", "localhost:3000", "10.0.0.5:80", "10.0.0.6", "*.b.test"]);
    let narrowed = |hosts: &[&[&str]]| {
        hosts.iter().fold(run.clone(), |parent, hosts| {
            parent.narrow(hosts.iter().copied()).unwrap()
        })
    };
    let loopback = "http://localhost:3000/";
    for (hosts, url, reached) in [
        (&[&["*"][..]][..], loopback, Reach::Public),
        (&[&["*"]], "http://10.0.0.6/", Reach::Public),
        (&[&["*"]], "http://a.b.test/", Reach::Public),
        (&[&["*", "localhost:3000"]], loopback, Reach::Loopback),
        (&[&["localhost:3000", "*"]], loopback, Reach::Loopback),
        (&[&["*", "localhost"]], loopback, Reach::Loopback),
        (&[&["*", "localhost"]], "http://localhost/", Reach::Public),
        (&[&["*", "localhost:80"]], loopback, Reach::Public),
        (
            &[&["*", "localhost:3000"]],
            "http://10.0.0.6/",
            Reach::Public,
        ),
        (
            &[&["*", "10.0.0.5"]],
            "http://10.0.0.5/",
            address("10.0.0.5"),
        ),
        (&[&["*", "10.0.0.5"]], "http://10.0.0.5:81/", Reach::Public),
        (
            &[&["*", "10.0.0.6:81"]],
            "http://10.0.0.6:81/",
            address("10.0.0.6"),
        ),
        (&[&["*", "10.0.0.6:81"]], "http://10.0.0.6/", Reach::Public),
        // the run held it by its `*` alone
        (&[&["*", "10.0.0.7"]], "http://10.0.0.7/", Reach::Public),
        // each narrowing after goes on from there
        (&[&["*"], &["*", "localhost:3000"]], loopback, Reach::Public),
        (&[&["*"], &["localhost:3000"]], loopback, Reach::Public),
        (&[&["*", "localhost"], &["*"]], loopback, Reach::Public),
        (
            &[&["*", "localhost"], &["localhost:3000"]],
            loopback,
            Reach::Loopback,
        ),
        (
            &[&["*", "10.0.0.6"], &["*", "10.0.0.6:81"]],
            "http://10.0.0.6:81/",
            address("10.0.0.6"),
        ),
        (
            &[&["*", "10.0.0.6:81"], &["*", "10.0.0.6"]],
            "http://10.0.0.6/",
            Reach::Public,
        ),
        (
            &[&["*", "10.0.0.6:81"], &["10.0.0.6"]],
            "http://10.0.0.6:81/",
            address("10.0.0.6"),
        ),
    ] {
        assert_eq!(reach(&narrowed(hosts), url), reached, "{hosts:?} {url}");
    }
}

/// Everything (`-A`) narrowed to `*` reaches public addresses, but for what's
/// named beside it, which is reached at any address, as one narrowed to that alone
/// is.
#[test]
fn everything_narrowed_to_a_star_reaches_public_addresses() {
    let all = Hosts::unconfined();
    let star = all.narrow(["*"]).unwrap();
    for url in ["http://a.test/", "http://10.0.0.5/", "http://localhost/"] {
        assert_eq!(reach(&star, url), Reach::Public, "{url}");
    }
    let union = all.narrow(["*", "10.0.0.5", "*.lan:80"]).unwrap();
    for (url, reached) in [
        ("http://10.0.0.5:81/", Reach::Any),
        ("http://nas.lan/", Reach::Any),
        ("http://nas.lan:81/", Reach::Public),
        ("http://10.0.0.6/", Reach::Public),
        ("http://a.test/", Reach::Public),
    ] {
        assert_eq!(reach(&union, url), reached, "{url}");
    }
    // what two narrowings name is what both do
    for (first, second, url) in [
        ("*.lan", "b.lan", "http://c.lan/"),
        ("b.lan", "*.lan", "http://c.lan/"),
        ("b.lan:81", "b.lan:82", "http://b.lan:81/"),
        ("b.lan:81", "b.lan:82", "http://b.lan:82/"),
    ] {
        let twice = all.narrow(["*", first]).unwrap();
        let twice = twice.narrow(["*", second]).unwrap();
        assert_eq!(reach(&twice, url), Reach::Public, "{first} {second} {url}");
    }
    let widened = star.narrow(["*", "10.0.0.5"]).unwrap();
    assert_eq!(reach(&widened, "http://10.0.0.5/"), Reach::Public);
    let named = union.narrow(["nas.lan", "b.lan:80", "*.a.lan"]).unwrap();
    for (url, reached) in [
        ("http://nas.lan/", Reach::Any),
        ("http://nas.lan:81/", Reach::Public),
        ("http://b.lan/", Reach::Any),
        ("http://x.a.lan/", Reach::Any),
        ("http://x.a.lan:81/", Reach::Public),
    ] {
        assert_eq!(reach(&named, url), reached, "{url}");
    }
}

/// Naming a host in the run's grant is what a handle lacks only where it asked
/// for the host by name.
#[test]
fn a_handle_asks_for_what_it_was_narrowed_to_by_name() {
    let run = every();
    let local = check(&run, "http://localhost:3000/").unwrap();
    for (hosts, is_asked) in [
        (run.clone(), true),
        (run.narrow(["*"]).unwrap(), false),
        (run.narrow(["*", "localhost"]).unwrap(), true),
        (run.narrow(["localhost:3000"]).unwrap(), true),
        (run.narrow(["*", "localhost:80"]).unwrap(), false),
        (
            run.narrow(["*"]).unwrap().narrow(["localhost"]).unwrap(),
            false,
        ),
    ] {
        assert_eq!(hosts.asks_for(&local), is_asked, "{hosts:?}");
    }
}

/// What a package accepted `entry` reaches in a run granted `run` is what each reaches
/// alone, both ways round: held where both hold the host and its port, and at an
/// address that isn't public only where both name it.
#[test]
fn an_overlap_reaches_what_both_reach() {
    const PUBLIC: Option<Reach> = Some(Reach::Public);
    const LOOPBACK: Option<Reach> = Some(Reach::Loopback);
    let address = Some(Reach::Address("10.0.0.5".parse().unwrap()));
    let cases = [
        (&["a.test"][..], &["a.test"][..], "http://a.test/", PUBLIC),
        (&["a.test"], &["b.test"], "http://a.test/", None),
        (&["a.test"], &["b.test"], "http://b.test/", None),
        (&["*"], &["a.test"], "http://a.test/", PUBLIC),
        (&["*"], &["a.test"], "http://b.test/", None),
        (&["*"], &["*"], "http://a.test/", PUBLIC),
        // a wildcard against a name, itself, one under it, and one apart
        (&["*.a.test"], &["b.a.test"], "http://b.a.test/", PUBLIC),
        (&["*.a.test"], &["b.a.test"], "http://c.a.test/", None),
        (&["*.a.test"], &["a.test"], "http://a.test/", None),
        (&["*.a.test"], &["*.a.test"], "http://c.a.test/", PUBLIC),
        (&["*.a.test"], &["*.b.a.test"], "http://c.b.a.test/", PUBLIC),
        (&["*.a.test"], &["*.b.a.test"], "http://c.a.test/", None),
        (&["*.a.test"], &["*.b.test"], "http://c.a.test/", None),
        (&["*"], &["*.a.test"], "http://b.a.test/", PUBLIC),
        (&["*"], &["*.a.test"], "http://a.test/", None),
        // a port
        (&["a.test:80"], &["a.test"], "http://a.test/", PUBLIC),
        (&["a.test:80"], &["a.test"], "http://a.test:81/", None),
        (&["a.test:80"], &["a.test:81"], "http://a.test/", None),
        (&["a.test:80"], &["a.test:81"], "http://a.test:81/", None),
        (&["*"], &["a.test:81"], "http://a.test:81/", PUBLIC),
        (&["*"], &["a.test:81"], "http://a.test/", None),
        // the machine's own, and its network's
        (&["*"], &["localhost"], "http://localhost/", PUBLIC),
        (
            &["localhost"],
            &["localhost"],
            "http://localhost/",
            LOOPBACK,
        ),
        (&["localhost"], &["a.test"], "http://localhost/", None),
        (&["*", "localhost"], &["*"], "http://localhost/", PUBLIC),
        (
            &["*", "localhost"],
            &["*", "localhost"],
            "http://localhost/",
            LOOPBACK,
        ),
        (
            &["*", "localhost:80"],
            &["*", "localhost"],
            "http://localhost/",
            LOOPBACK,
        ),
        (
            &["*", "localhost:80"],
            &["*", "localhost"],
            "http://localhost:81/",
            PUBLIC,
        ),
        (
            &["*", "localhost:80"],
            &["*", "localhost:81"],
            "http://localhost/",
            PUBLIC,
        ),
        (&["*"], &["10.0.0.5"], "http://10.0.0.5/", PUBLIC),
        (&["10.0.0.5"], &["10.0.0.5"], "http://10.0.0.5/", address),
        (&["10.0.0.5"], &["a.test"], "http://10.0.0.5/", None),
        (
            &["*", "10.0.0.5"],
            &["*", "10.0.0.5"],
            "http://10.0.0.5/",
            address,
        ),
    ];
    for (one, other, url, reached) in cases {
        for (run, entry) in [(one, other), (other, one)] {
            let entry = HostList::parse(entry.iter().copied()).unwrap();
            let hosts = only(run).overlap(&entry);
            let held = check(&hosts, url).ok();
            let got = held.map(|endpoint| hosts.reach(&endpoint).unwrap());
            assert_eq!(got, reached, "{run:?} {entry} {url}");
        }
    }
}

/// A handle narrowed from a package's names no host its entry doesn't, and whether it
/// asked for one is its own narrowings' alone.
#[test]
fn a_narrowed_overlap_names_no_more_than_the_entry() {
    let entry = HostList::parse(["*", "localhost:80"]).unwrap();
    let hosts = only(&["*", "localhost", "10.0.0.5"]).overlap(&entry);
    let narrowed = hosts.narrow(["*", "localhost", "10.0.0.5"]).unwrap();
    for (url, reached) in [
        ("http://localhost/", Reach::Loopback),
        ("http://localhost:81/", Reach::Public),
        ("http://10.0.0.5/", Reach::Public),
        ("http://a.test/", Reach::Public),
    ] {
        assert_eq!(reach(&narrowed, url), reached, "{url}");
        let endpoint = check(&narrowed, url).unwrap();
        assert_eq!(
            narrowed.asks_for(&endpoint),
            url != "http://a.test/",
            "{url}"
        );
    }
    let star = hosts.narrow(["*"]).unwrap();
    assert_eq!(reach(&star, "http://localhost/"), Reach::Public);
}

/// A list prints each host once, as it's read, `*` first.
#[test]
fn a_list_prints_what_it_holds() {
    for (list, printed) in [
        (&["a.test"][..], "a.test"),
        (&["*"], "*"),
        (
            &["b.test:80", "A.test", "*", "*.c.test", "a.test"],
            "*, a.test, b.test:80, *.c.test",
        ),
        (&["127.1", "[::1]:3000"], "127.0.0.1, [::1]:3000"),
        (&["a.test", "a.test:80"], "a.test, a.test:80"),
    ] {
        let list = HostList::parse(list.iter().copied()).unwrap();
        assert_eq!(list.to_string(), printed);
    }
}

/// A password with a comma cuts a URL into items, and one of them can read as
/// a glob, the one fault whose item may be printed, or as a host on a blocked
/// port, whose fault keeps the port.
#[test]
fn a_url_cut_at_a_comma_keeps_none_of_its_password() {
    for (url, index, fault) in [
        ("user*:1234,5@a.test", 1, HostFault::MoreThanAHost),
        ("user:12,sec*ret,x@a.test", 2, HostFault::MoreThanAHost),
        ("user:25,5@a.test", 1, HostFault::MoreThanAHost),
        ("b.test,*,*x,https://user:1@a.test", 3, HostFault::Scheme),
        ("*.x,sec*ret,*.y@a.test", 2, HostFault::MoreThanAHost),
    ] {
        assert_eq!(
            Hosts::granted(url.split(',')),
            Err(InvalidGrant {
                index,
                fault: GrantFault::Host(fault)
            }),
            "{url}"
        );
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
        // every name under one
        ("*.example.com", "*.example.com"),
        ("*.EXAMPLE.com.:080", "*.example.com:80"),
        ("*.ex%61mple\u{3002}com", "*.example.com"),
        ("*.B\u{dc}CHER.example", "*.xn--bcher-kva.example"),
        ("*.\u{5d0}.test", "*.xn--4db.test"),
        ("*.com", "*.com"),
        ("*.localhost", "*.localhost"),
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
                    only(&[*parent]).narrow([*parent]).unwrap(),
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
        let endpoint = check(&every(), url).unwrap();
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
        "*.example.com",
        "*.example.com..:80",
        "*.B\u{fc}cher.example.",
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

/// `*.` and a name is every name under that one, at any depth, and neither
/// the name nor one that only ends as it does.
#[test]
fn a_star_before_a_name_is_every_name_under_it() {
    let hosts = only(&["*.EXAMPLE.com."]);
    for url in [
        "http://api.example.com/",
        "https://b.a.example.com:8443/",
        "http://API.Example.COM./",
        "http://xn--bcher-kva.example.com/",
        "http://b\u{fc}cher.example.com/",
        // a name `url` takes, which is under it as any other is
        "http://*.example.com/",
        "http://a..example.com/",
    ] {
        assert!(holds(&hosts, url), "{url}");
    }
    for (url, target) in [
        ("http://example.com/", "example.com:80"),
        ("http://example.com./", "example.com:80"),
        ("http://evilexample.com/", "evilexample.com:80"),
        ("http://.example.com/", ".example.com:80"),
        ("http://api.example.com../", "api.example.com..:80"),
        (
            "http://api.example.com.evil.test/",
            "api.example.com.evil.test:80",
        ),
        ("http://api.example.co/", "api.example.co:80"),
        ("http://com/", "com:80"),
        ("http://127.0.0.1/", "127.0.0.1:80"),
    ] {
        assert_eq!(refused(&hosts, url), target);
    }
    let one_port = only(&["*.example.com:443"]);
    assert!(holds(&one_port, "https://api.example.com/"));
    assert!(holds(&one_port, "http://api.example.com:443/"));
    assert_eq!(
        refused(&one_port, "http://api.example.com/"),
        "api.example.com:80"
    );
    // by IDNA on both sides
    let idna = only(&["*.b\u{fc}cher.example"]);
    assert!(holds(&idna, "http://a.xn--bcher-kva.example/"));
    assert!(holds(&idna, "http://a.B\u{dc}CHER.example/"));
}

/// A `*.` is narrowed to what it holds alone, and no name holds one.
#[test]
fn a_star_before_a_name_narrows_to_what_is_under_it() {
    for (parent, held, not_held) in [
        (
            &["*.example.com"][..],
            &[
                "*.example.com",
                "*.example.com:80",
                "*.api.example.com",
                "*.b.api.example.com:80",
                "api.example.com",
                "b.api.example.com:80",
            ][..],
            &[
                "example.com",
                "evilexample.com",
                "*.evilexample.com",
                "*.com",
                "127.0.0.1",
            ][..],
        ),
        (
            &["*.example.com:80"],
            &[
                "*.example.com:80",
                "*.api.example.com:80",
                "api.example.com:80",
            ],
            &["*.example.com", "*.example.com:81", "api.example.com"],
        ),
        (
            &["example.com", "api.example.com"],
            &["api.example.com"],
            &["*.example.com", "*.api.example.com", "*.example.com:80"],
        ),
        (&["*"], &["*.example.com", "*.com", "*.localhost"], &[]),
        // the whole of it is held on neither port's grant
        (
            &["*.example.com:80", "*.example.com:81"],
            &["*.example.com:81"],
            &["*.example.com", "*.example.com:82"],
        ),
    ] {
        let parent = only(parent);
        for child in held {
            let narrower = parent.narrow([*child]).unwrap();
            assert_eq!(narrower.narrow([*child]).unwrap(), narrower, "{child}");
        }
        for child in not_held {
            assert!(is_not_held(&parent, child), "{parent:?} {child}");
        }
    }
    assert!(Hosts::unconfined().narrow(["*.example.com"]).is_ok());
    let loopback = Hosts::loopback(LoopbackGrant::Whole);
    assert!(is_not_held(&loopback, "*.localhost"));
}

/// A `*.` names no address and not `localhost`, so what it holds is reached at
/// public addresses alone, a handle narrowed from it or to it included.
#[test]
fn a_star_before_a_name_reaches_public_addresses_alone() {
    let hosts = only(&["*.localhost", "*.example.com"]);
    for (hosts, url) in [
        (&hosts, "http://app.localhost/"),
        (&hosts, "http://api.example.com/"),
        (
            &hosts.narrow(["app.localhost"]).unwrap(),
            "http://app.localhost/",
        ),
        (
            &every().narrow(["*.localhost"]).unwrap(),
            "http://app.localhost/",
        ),
    ] {
        assert_eq!(reach(hosts, url), Reach::Public, "{url}");
    }
    for url in ["http://localhost/", "http://127.0.0.1/", "http://[::1]/"] {
        assert!(!holds(&hosts, url), "{url}");
    }
    let named = only(&["*.localhost", "localhost:3000"]);
    assert_eq!(reach(&named, "http://localhost:3000/"), Reach::Loopback);
    assert!(!holds(&named, "http://localhost/"));
}

/// Whether a refusal is of loopback, for which a hint may name a child's `net`:
/// a name under `localhost` isn't, and neither is every one.
#[test]
fn a_star_before_localhost_is_no_loopback() {
    for (host, is_loopback) in [
        ("localhost", true),
        ("LOCALHOST.:80", true),
        ("127.1", true),
        ("[::1]:80", true),
        ("*.localhost", false),
        ("*.localhost:80", false),
        ("app.localhost", false),
    ] {
        let grant = HostGrant::parse(host).unwrap();
        assert_eq!(grant.is_loopback(), is_loopback, "{host}");
    }
}

/// The helper's box opens the ports of what's held, every one where a `*.` has
/// none of its own.
#[test]
fn a_star_before_a_name_opens_its_port_or_every_one() {
    assert_eq!(only(&["a.test:80", "*.example.com"]).ports(), None);
    assert_eq!(
        only(&["a.test:80", "*.example.com:443"]).ports(),
        Some([80, 443].into())
    );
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
    for hosts in [every(), Hosts::unconfined(), only(&["example.com", "x"])] {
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
    assert!(holds(&every(), "https://anything.example/"));
    assert!(holds(&every(), "http://anything.example:1/"));
}

/// A refusal names the host and the port, or the scheme, and nothing else of
/// the URL, however it's printed.
#[test]
fn a_refusal_holds_no_secret() {
    let hosts = only(&["localhost"]);
    let url = "http://user:s3cret@example.com:8080/s3cret?token=s3cret#s3cret";
    assert_eq!(refused(&hosts, url), "example.com:8080");
    for url in [url, "data:,s3cret", "file:///s3cret"] {
        let refusal = check(&hosts, url).unwrap_err();
        assert!(!format!("{refusal:?}").contains("s3cret"), "{url}");
    }
    let refusal = hosts.narrow(["user:s3cret@example.com"]).unwrap_err();
    assert!(!format!("{refusal:?}").contains("s3cret"));
}

/// The loopback a run's programs listen on is three hosts on every port, each at
/// its own address alone, and narrowing it never gives another.
#[test]
fn a_program_s_loopback_is_its_three_names() {
    let loopback = Hosts::loopback(LoopbackGrant::Whole);
    for (url, reached) in [
        ("http://localhost:3000/", Reach::Loopback),
        ("http://LOCALHOST./", Reach::Loopback),
        (
            "http://127.1:3000/",
            Reach::Address("127.0.0.1".parse().unwrap()),
        ),
        ("https://[::1]/", Reach::Address("::1".parse().unwrap())),
    ] {
        assert_eq!(reach(&loopback, url), reached, "{url}");
    }
    for url in [
        "http://a.test/",
        "http://app.localhost/",
        "http://localhost../",
        "http://127.0.0.2/",
        "http://0.0.0.0/",
        "http://[::]/",
        "http://[::ffff:127.0.0.1]/",
        "http://10.0.0.5/",
        "http://169.254.169.254/",
    ] {
        let refusal = check(&loopback, url).unwrap_err();
        assert!(
            matches!(refusal, NetRefusal::OffLoopback { .. }),
            "{refusal:?}"
        );
        let host = Url::parse(url).unwrap().host().unwrap().to_string();
        assert!(is_not_held(&loopback, &host), "{host}");
    }
    let one = loopback.narrow(["localhost:3000"]).unwrap();
    assert!(one.is_loopback());
    assert!(holds(&one, "http://localhost:3000/"));
    for url in ["http://localhost:3001/", "http://127.0.0.1:3000/"] {
        let refusal = check(&one, url).unwrap_err();
        assert!(matches!(refusal, NetRefusal::Host { .. }), "{refusal:?}");
    }
    assert!(is_not_held(&one, "localhost"));
    let refusal = check(&one, "http://a.test/").unwrap_err();
    assert!(
        matches!(refusal, NetRefusal::OffLoopback { .. }),
        "{refusal:?}"
    );
}
