use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::{AddressRefusal, Reach, SpecialRange as R, V4, V6, check_address, reachable};

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// The range `address` is refused by when a name resolved to it.
fn range(address: IpAddr) -> Option<R> {
    check_address(address, Reach::Public)
        .err()
        .and_then(|refusal| refusal.range)
}

/// `address` moved by `by`, or `None` past either end of its family.
fn step(address: IpAddr, by: i32) -> Option<IpAddr> {
    match address {
        IpAddr::V4(address) => address
            .to_bits()
            .checked_add_signed(by)
            .map(|bits| Ipv4Addr::from_bits(bits).into()),
        IpAddr::V6(address) => address
            .to_bits()
            .checked_add_signed(by.into())
            .map(|bits| Ipv6Addr::from_bits(bits).into()),
    }
}

/// A range as the registries give it: its first address, its last, and its
/// use, then the use of the address before the first and of the one after the
/// last, `None` for a globally routable one or past the end of the family.
type Range = (&'static str, &'static str, R, Option<R>, Option<R>);

const RANGES: &[Range] = &[
    ("0.0.0.0", "0.255.255.255", R::ThisNetwork, None, None),
    ("10.0.0.0", "10.255.255.255", R::Private, None, None),
    ("100.64.0.0", "100.127.255.255", R::Shared, None, None),
    ("127.0.0.0", "127.255.255.255", R::Loopback, None, None),
    ("169.254.0.0", "169.254.255.255", R::LinkLocal, None, None),
    ("172.16.0.0", "172.31.255.255", R::Private, None, None),
    ("192.0.0.0", "192.0.0.255", R::Protocol, None, None),
    ("192.0.2.0", "192.0.2.255", R::Documentation, None, None),
    ("192.88.99.0", "192.88.99.255", R::SixToFour, None, None),
    ("192.168.0.0", "192.168.255.255", R::Private, None, None),
    ("198.18.0.0", "198.19.255.255", R::Benchmarking, None, None),
    (
        "198.51.100.0",
        "198.51.100.255",
        R::Documentation,
        None,
        None,
    ),
    ("203.0.113.0", "203.0.113.255", R::Documentation, None, None),
    (
        "224.0.0.0",
        "239.255.255.255",
        R::Multicast,
        None,
        Some(R::Reserved),
    ),
    (
        "240.0.0.0",
        "255.255.255.254",
        R::Reserved,
        Some(R::Multicast),
        Some(R::Broadcast),
    ),
    (
        "255.255.255.255",
        "255.255.255.255",
        R::Broadcast,
        Some(R::Reserved),
        None,
    ),
    ("::", "::", R::ThisNetwork, None, Some(R::Loopback)),
    (
        "::1",
        "::1",
        R::Loopback,
        Some(R::ThisNetwork),
        Some(R::Compatible),
    ),
    (
        "::2",
        "::ffff:ffff",
        R::Compatible,
        Some(R::Loopback),
        Some(R::Reserved),
    ),
    (
        "::ffff:0:0",
        "::ffff:ffff:ffff",
        R::Mapped,
        Some(R::Reserved),
        Some(R::Reserved),
    ),
    (
        "64:ff9b:1::",
        "64:ff9b:1:ffff:ffff:ffff:ffff:ffff",
        R::Nat64,
        Some(R::Reserved),
        Some(R::Reserved),
    ),
    (
        "100::",
        "100::ffff:ffff:ffff:ffff",
        R::Discard,
        Some(R::Reserved),
        Some(R::Reserved),
    ),
    (
        "2001::",
        "2001:0:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Teredo,
        None,
        Some(R::Protocol),
    ),
    (
        "2001:2::",
        "2001:2:0:ffff:ffff:ffff:ffff:ffff",
        R::Benchmarking,
        Some(R::Protocol),
        Some(R::Protocol),
    ),
    (
        "2001:3::",
        "2001:1ff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Protocol,
        Some(R::Protocol),
        None,
    ),
    (
        "2001:db8::",
        "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Documentation,
        None,
        None,
    ),
    (
        "2002::",
        "2002:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::SixToFour,
        None,
        None,
    ),
    (
        "3fff::",
        "3fff:fff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Documentation,
        None,
        None,
    ),
    (
        "4000::",
        "5eff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Reserved,
        None,
        Some(R::SegmentRouting),
    ),
    (
        "5f00::",
        "5f00:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::SegmentRouting,
        Some(R::Reserved),
        Some(R::Reserved),
    ),
    (
        "fc00::",
        "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::UniqueLocal,
        Some(R::Reserved),
        Some(R::Reserved),
    ),
    (
        "fe80::",
        "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::LinkLocal,
        Some(R::Reserved),
        Some(R::SiteLocal),
    ),
    (
        "fec0::",
        "feff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::SiteLocal,
        Some(R::LinkLocal),
        Some(R::Multicast),
    ),
    (
        "ff00::",
        "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        R::Multicast,
        Some(R::SiteLocal),
        None,
    ),
];

#[test]
fn each_range_is_refused_at_both_its_edges_and_not_past_them() {
    for &(first, last, kind, before, after) in RANGES {
        let (first, last) = (ip(first), ip(last));
        assert_eq!(range(first), Some(kind), "{first}");
        assert_eq!(range(last), Some(kind), "{last}");
        assert_eq!(step(first, -1).and_then(range), before, "before {first}");
        assert_eq!(step(last, 1).and_then(range), after, "after {last}");
    }
}

/// `2000::/3` alone is IPv6's global unicast.
#[test]
fn global_unicast_is_reached_and_nothing_beside_it() {
    assert_eq!(range(ip("2000::")), None);
    assert_eq!(range(ip("3fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff")), None);
    assert_eq!(
        range(ip("1fff:ffff:ffff:ffff:ffff:ffff:ffff:ffff")),
        Some(R::Reserved)
    );
    assert_eq!(range(ip("4000::")), Some(R::Reserved));
    for public in [
        "1.1.1.1",
        "93.184.215.14",
        "172.15.255.255",
        "223.255.255.255",
        "2606:4700:4700::1111",
        "2a00:1450:4001:830::200e",
    ] {
        assert_eq!(range(ip(public)), None, "{public}");
    }
}

/// A row of the table that no test's range names is one no edge is checked
/// for: every row is one of [`RANGES`]'s by its first address and its use, or
/// one of the wider ones around them.
#[test]
fn every_row_of_the_table_is_one_of_the_ranges() {
    let v4 = V4
        .iter()
        .map(|&(first, prefix, kind)| (first.into(), prefix, kind));
    let v6 = V6
        .iter()
        .map(|&(first, prefix, kind)| (first.into(), prefix, kind));
    let rows: Vec<(IpAddr, u32, Option<R>)> = v4.chain(v6).collect();
    for &(first, prefix, kind) in &rows {
        let named = RANGES
            .iter()
            .any(|&(start, _, range, ..)| ip(start) == first && Some(range) == kind);
        // the wider rows whose first address a narrower one takes
        let covered = matches!(
            (first.to_string().as_str(), prefix),
            ("0.0.0.0", 0) | ("2000::", 3) | ("::", 96) | ("2001::", 23)
        );
        assert!(named || covered, "{first}/{prefix}");
        let same = rows
            .iter()
            .filter(|row| (row.0, row.1) == (first, prefix))
            .count();
        assert_eq!(same, 1, "{first}/{prefix} is one row");
    }
}

/// The NAT64 form is what a resolver gives for an IPv4-only name on an
/// IPv6-only network, so it's reached where what it embeds is.
#[test]
fn a_nat64_address_is_judged_by_what_it_embeds() {
    assert_eq!(range(ip("64:ff9b::1.1.1.1")), None);
    assert_eq!(range(ip("64:ff9b::9.255.255.255")), None);
    for refused in [
        "64:ff9b::",
        "64:ff9b::10.0.0.0",
        "64:ff9b::127.0.0.1",
        "64:ff9b::169.254.169.254",
        "64:ff9b::192.168.1.1",
        "64:ff9b::255.255.255.255",
    ] {
        assert_eq!(range(ip(refused)), Some(R::Nat64), "{refused}");
    }
    // one past each edge of the prefix
    assert_eq!(
        range(ip("64:ff9a:ffff:ffff:ffff:ffff:ffff:ffff")),
        Some(R::Reserved)
    );
    assert_eq!(range(ip("64:ff9b::1:101:101")), Some(R::Reserved));
}

/// Every other form that embeds an IPv4 address is refused, a public one
/// embedded or not.
#[test]
fn the_other_forms_that_embed_an_ipv4_address_are_refused_whole() {
    for (address, kind) in [
        ("::ffff:127.0.0.1", R::Mapped),
        ("::ffff:1.1.1.1", R::Mapped),
        ("::127.0.0.1", R::Compatible),
        ("::1.1.1.1", R::Compatible),
        ("64:ff9b:1::127.0.0.1", R::Nat64),
        ("64:ff9b:1::1.1.1.1", R::Nat64),
        ("2002:7f00:1::1", R::SixToFour),
        ("2002:101:101::1", R::SixToFour),
        ("2001:0:101:101::80ff:fffe", R::Teredo),
        // SIIT's, which has no range of its own
        ("::ffff:0:127.0.0.1", R::Reserved),
    ] {
        assert_eq!(range(ip(address)), Some(kind), "{address}");
    }
}

/// A named address is reached, whatever its range, and brings no other: not
/// its neighbor, and not itself as another form spells it.
#[test]
fn a_named_address_reaches_itself_alone() {
    for named in ["127.0.0.1", "10.0.0.1", "169.254.169.254", "::1", "fd00::1"] {
        let named = ip(named);
        let reach = Reach::Address(named);
        assert_eq!(check_address(named, reach), Ok(()));
        let next = step(named, 1).unwrap();
        assert!(check_address(next, reach).is_err(), "{next} for {named}");
    }
    for other in [
        "::ffff:127.0.0.1",
        "::127.0.0.1",
        "::1",
        "64:ff9b::127.0.0.1",
    ] {
        assert!(
            check_address(ip(other), Reach::Address(ip("127.0.0.1"))).is_err(),
            "{other}"
        );
    }
}

#[test]
fn loopback_reaches_loopback_alone() {
    for loopback in ["127.0.0.0", "127.0.0.1", "127.255.255.255", "::1"] {
        assert_eq!(check_address(ip(loopback), Reach::Loopback), Ok(()));
    }
    for other in [
        "0.0.0.0",
        "10.0.0.1",
        "169.254.169.254",
        "::",
        "::2",
        "::ffff:127.0.0.1",
        "64:ff9b::127.0.0.1",
        "fd00::1",
    ] {
        assert!(
            check_address(ip(other), Reach::Loopback).is_err(),
            "{other}"
        );
    }
}

/// A name for one address, or for loopback, is no way to another, a public
/// one included.
#[test]
fn a_public_address_is_reached_for_itself_or_as_public() {
    let public = ip("1.1.1.1");
    for reach in [Reach::Public, Reach::Address(public), Reach::Any] {
        assert_eq!(check_address(public, reach), Ok(()), "{reach:?}");
    }
    for reach in [Reach::Loopback, Reach::Address(ip("1.1.1.2"))] {
        let refusal = check_address(public, reach).unwrap_err();
        assert_eq!(refusal.range, None, "{reach:?}");
        assert_eq!(refusal.to_string(), "a public address");
    }
}

#[test]
fn any_address_is_reached_under_any() {
    for &(first, last, ..) in RANGES {
        for address in [first, last] {
            assert_eq!(check_address(ip(address), Reach::Any), Ok(()));
        }
    }
}

/// The refused among a name's addresses are skipped, and the name is refused,
/// by the first, only when all are.
#[test]
fn a_name_is_refused_only_when_every_address_is() {
    let all = |addresses: &[&str], reach| {
        reachable(addresses.iter().map(|address| ip(address)), reach)
            .map(|allowed| allowed.addresses().to_vec())
            .map_err(|refusal| refusal.address)
    };
    for (addresses, reach, expected) in [
        (
            &["10.0.0.5", "1.1.1.1"][..],
            Reach::Public,
            Ok(vec![ip("1.1.1.1")]),
        ),
        (
            &["2606:4700:4700::1111", "::1", "1.1.1.1"],
            Reach::Public,
            Ok(vec![ip("2606:4700:4700::1111"), ip("1.1.1.1")]),
        ),
        (
            &["10.0.0.5", "127.0.0.1"],
            Reach::Public,
            Err(ip("10.0.0.5")),
        ),
        (
            &["127.0.0.1", "10.0.0.5"],
            Reach::Public,
            Err(ip("127.0.0.1")),
        ),
        (
            &["10.0.0.5", "::1", "127.0.0.1"],
            Reach::Loopback,
            Ok(vec![ip("::1"), ip("127.0.0.1")]),
        ),
        // no answer is no refusal
        (&[], Reach::Public, Ok(vec![])),
    ] {
        assert_eq!(all(addresses, reach), expected, "{addresses:?} {reach:?}");
    }
}

#[test]
fn each_range_has_its_phrase() {
    for (address, phrase) in [
        ("0.0.0.0", "a \"this network\" address"),
        ("127.0.0.1", "a loopback address"),
        ("10.0.0.5", "a private address"),
        ("100.64.0.1", "a carrier network's shared address"),
        ("169.254.169.254", "a link-local address"),
        ("fd00::1", "a unique local address"),
        ("fec0::1", "a site-local address"),
        ("192.0.0.1", "an address set aside for protocols"),
        ("192.0.2.1", "a documentation address"),
        ("198.18.0.1", "a benchmarking address"),
        ("100::1", "a discard-only address"),
        ("5f00::1", "a segment routing address"),
        ("224.0.0.1", "a multicast address"),
        ("255.255.255.255", "the broadcast address"),
        ("240.0.0.1", "a reserved address"),
        ("::ffff:1.1.1.1", "an IPv4-mapped address"),
        ("::1.1.1.1", "an IPv4-compatible address"),
        ("64:ff9b::10.0.0.5", "a NAT64 address"),
        ("2002::1", "a 6to4 address"),
        ("2001::1", "a Teredo address"),
    ] {
        let refusal = check_address(ip(address), Reach::Public).unwrap_err();
        assert_eq!(refusal.to_string(), phrase, "{address}");
    }
}

#[test]
fn a_refusal_names_the_address_and_its_range() {
    assert_eq!(
        check_address(ip("169.254.169.254"), Reach::Public),
        Err(AddressRefusal {
            address: ip("169.254.169.254"),
            range: Some(R::LinkLocal)
        })
    );
}

/// The standard library's own ranges, a second reading of the same RFCs,
/// refuse nothing the table reaches.
#[test]
fn nothing_the_standard_library_sets_aside_is_reached() {
    // an odd stride, so every bit of an address moves
    let mut bits: u32 = 0;
    loop {
        let v4 = Ipv4Addr::from_bits(bits);
        let set_aside = v4.is_unspecified()
            || v4.is_loopback()
            || v4.is_private()
            || v4.is_link_local()
            || v4.is_multicast()
            || v4.is_broadcast()
            || v4.is_documentation();
        assert!(!set_aside || range(v4.into()).is_some(), "{v4}");
        // the same bits at the top of an IPv6 address, where its ranges differ
        let v6 = Ipv6Addr::from_bits(u128::from(bits) << 96);
        let set_aside = v6.is_multicast() || v6.is_unique_local() || v6.is_unicast_link_local();
        assert!(!set_aside || range(v6.into()).is_some(), "{v6}");
        let Some(next) = bits.checked_add(65_521) else {
            break;
        };
        bits = next;
    }
}
