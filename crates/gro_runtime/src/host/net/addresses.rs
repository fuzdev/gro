//! Whether an address a name resolved to is one a request may connect to.
//!
//! A granted name is its owner's to point anywhere, at the machine's own
//! loopback, its network's router, or a cloud's metadata service, so a name
//! alone reaches only what's globally routable, and anything else is
//! reached for a [`Reach`] that says so. The check is of the address about
//! to be connected to, never of the name, which can resolve otherwise the
//! next time it's asked.
//!
//! [`V4`] and [`V6`] are the ranges, from the IANA registries of
//! special-purpose addresses and of the IPv6 address space, and the longest
//! prefix that holds an address decides. An address no row holds is refused,
//! which is IPv6 outside `2000::/3`, the one block allocated for global
//! unicast, so a block out there given a use later stays refused until it
//! has a row.
//!
//! An IPv6 address that embeds an IPv4 one can reach it, through the
//! kernel, a tunnel, or a translator. Only NAT64's well-known prefix is
//! judged by what it embeds, since a resolver on an IPv6-only network gives
//! every IPv4-only name such an address. The rest are refused whole, since a
//! name can give an IPv4 address itself.
//!
//! What the table can't know: a public address that is the machine's own or
//! its network's, one a cloud serves its metadata from, and an IPv4 address
//! embedded under a network's own NAT64 prefix or in an ISATAP interface
//! identifier. No registry has a range for these.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The addresses a request may connect to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The globally routable ones.
    Public,
    /// This one alone, whatever its range, and no other spelling of it: an
    /// IPv4 address's mapped form is another address.
    Address(IpAddr),
    /// Loopback alone: `127.0.0.0/8` and `::1`.
    Loopback,
    /// Any.
    Any,
}

/// An address refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressRefusal {
    pub address: IpAddr,
    /// The range it's in, or `None` for a public one, which [`Reach::Loopback`]
    /// and [`Reach::Address`] refuse.
    pub range: Option<SpecialRange>,
}

/// The addresses of a host that may be connected to, which only [`reachable`]
/// makes, so a connection that takes these is to a checked one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowed(Vec<IpAddr>);

impl Allowed {
    /// The addresses, in the order they came, none for a host that has none.
    pub fn addresses(&self) -> &[IpAddr] {
        &self.0
    }
}

impl AddressRefusal {
    /// The refusal of `address`.
    pub fn of(address: IpAddr) -> Self {
        Self {
            address,
            range: special_range(address),
        }
    }
}

/// What kind of address it is, as `a private address`.
impl fmt::Display for AddressRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.range.map_or("a public address", SpecialRange::phrase))
    }
}

/// The use an address that isn't globally routable is set aside for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialRange {
    /// This host on this network. Linux connects `0.0.0.0` and `::` to
    /// loopback.
    ThisNetwork,
    Loopback,
    /// A site's own network: RFC 1918's three blocks.
    Private,
    /// A carrier's network, between its NAT and its customers (CGNAT).
    Shared,
    /// One link, where a cloud serves its metadata, at `169.254.169.254`.
    LinkLocal,
    /// An IPv6 site's own network (ULA).
    UniqueLocal,
    /// An IPv6 site's own network, as it was before [`Self::UniqueLocal`].
    SiteLocal,
    /// The IETF's protocol assignments.
    Protocol,
    Documentation,
    Benchmarking,
    /// Packets to it are dropped.
    Discard,
    /// Segment routing's identifiers.
    SegmentRouting,
    Multicast,
    Broadcast,
    /// Set aside for no use yet, or for none that has a range of its own.
    Reserved,
    /// An IPv4 address as an IPv6 socket spells it, which the kernel connects
    /// over IPv4.
    Mapped,
    /// An IPv4 address in an IPv6 one's last 32 bits, a deprecated form.
    Compatible,
    /// A NAT64 translator's: under the well-known prefix, one that embeds an
    /// IPv4 address refused itself.
    Nat64,
    /// A 6to4 tunnel's, or the relays' to one.
    SixToFour,
    /// A Teredo tunnel's.
    Teredo,
}

impl SpecialRange {
    /// What an address in it is, as a refusal says it.
    pub const fn phrase(self) -> &'static str {
        match self {
            Self::ThisNetwork => "a \"this network\" address",
            Self::Loopback => "a loopback address",
            Self::Private => "a private address",
            Self::Shared => "a carrier network's shared address",
            Self::LinkLocal => "a link-local address",
            Self::UniqueLocal => "a unique local address",
            Self::SiteLocal => "a site-local address",
            Self::Protocol => "an address set aside for protocols",
            Self::Documentation => "a documentation address",
            Self::Benchmarking => "a benchmarking address",
            Self::Discard => "a discard-only address",
            Self::SegmentRouting => "a segment routing address",
            Self::Multicast => "a multicast address",
            Self::Broadcast => "the broadcast address",
            Self::Reserved => "a reserved address",
            Self::Mapped => "an IPv4-mapped address",
            Self::Compatible => "an IPv4-compatible address",
            Self::Nat64 => "a NAT64 address",
            Self::SixToFour => "a 6to4 address",
            Self::Teredo => "a Teredo address",
        }
    }
}

/// Those of `resolved`, in their order, that `reach` allows, for a request
/// to try. It's refused only when every one is, by the first, and a name
/// that resolved to none has none.
pub fn reachable(
    resolved: impl IntoIterator<Item = IpAddr>,
    reach: Reach,
) -> Result<Allowed, AddressRefusal> {
    let mut allowed = Vec::new();
    let mut first_refused = None;
    for address in resolved {
        match check_address(address, reach) {
            Ok(()) => allowed.push(address),
            Err(refusal) => {
                first_refused.get_or_insert(refusal);
            }
        }
    }
    match first_refused {
        Some(refusal) if allowed.is_empty() => Err(refusal),
        _ => Ok(Allowed(allowed)),
    }
}

/// Whether `address` may be connected to, for `reach`.
pub fn check_address(address: IpAddr, reach: Reach) -> Result<(), AddressRefusal> {
    let refusal = AddressRefusal::of(address);
    let is_reached = match reach {
        Reach::Public => refusal.range.is_none(),
        Reach::Address(named) => named == address,
        Reach::Loopback => refusal.range == Some(SpecialRange::Loopback),
        Reach::Any => true,
    };
    if is_reached { Ok(()) } else { Err(refusal) }
}

/// The IPv4 ranges: each one's first address, its prefix's length, and what
/// it's set aside for, `None` where it's globally routable.
const V4: &[(Ipv4Addr, u32, Option<SpecialRange>)] = &[
    (Ipv4Addr::UNSPECIFIED, 0, None),
    // RFC 791 section 3.2, RFC 1122 section 3.2.1.3
    (Ipv4Addr::UNSPECIFIED, 8, Some(SpecialRange::ThisNetwork)),
    // RFC 1918
    (Ipv4Addr::new(10, 0, 0, 0), 8, Some(SpecialRange::Private)),
    // RFC 6598
    (Ipv4Addr::new(100, 64, 0, 0), 10, Some(SpecialRange::Shared)),
    // RFC 1122 section 3.2.1.3
    (Ipv4Addr::new(127, 0, 0, 0), 8, Some(SpecialRange::Loopback)),
    // RFC 3927
    (
        Ipv4Addr::new(169, 254, 0, 0),
        16,
        Some(SpecialRange::LinkLocal),
    ),
    // RFC 1918
    (
        Ipv4Addr::new(172, 16, 0, 0),
        12,
        Some(SpecialRange::Private),
    ),
    // RFC 6890 section 2.1; whole, though the registry has two anycast
    // addresses of it reachable, a router's port control and a TURN relay,
    // since they lead to the nearest one, on the network the machine is on
    (
        Ipv4Addr::new(192, 0, 0, 0),
        24,
        Some(SpecialRange::Protocol),
    ),
    // RFC 5737
    (
        Ipv4Addr::new(192, 0, 2, 0),
        24,
        Some(SpecialRange::Documentation),
    ),
    // RFC 7526, which deprecates RFC 3068's relays
    (
        Ipv4Addr::new(192, 88, 99, 0),
        24,
        Some(SpecialRange::SixToFour),
    ),
    // RFC 1918
    (
        Ipv4Addr::new(192, 168, 0, 0),
        16,
        Some(SpecialRange::Private),
    ),
    // RFC 2544
    (
        Ipv4Addr::new(198, 18, 0, 0),
        15,
        Some(SpecialRange::Benchmarking),
    ),
    // RFC 5737
    (
        Ipv4Addr::new(198, 51, 100, 0),
        24,
        Some(SpecialRange::Documentation),
    ),
    // RFC 5737
    (
        Ipv4Addr::new(203, 0, 113, 0),
        24,
        Some(SpecialRange::Documentation),
    ),
    // RFC 5771
    (
        Ipv4Addr::new(224, 0, 0, 0),
        4,
        Some(SpecialRange::Multicast),
    ),
    // RFC 1112 section 4
    (Ipv4Addr::new(240, 0, 0, 0), 4, Some(SpecialRange::Reserved)),
    // RFC 919 section 7, RFC 8190
    (Ipv4Addr::BROADCAST, 32, Some(SpecialRange::Broadcast)),
];

/// The IPv6 ranges, as [`V4`] gives them, but for NAT64's well-known prefix,
/// which [`nat64_embedded`] reads.
const V6: &[(Ipv6Addr, u32, Option<SpecialRange>)] = &[
    // RFC 4291 section 2.4, RFC 3587
    (v6([0x2000, 0, 0, 0]), 3, None),
    // RFC 4291 section 2.5.5.1
    (v6([0, 0, 0, 0]), 96, Some(SpecialRange::Compatible)),
    // RFC 4291 section 2.5.2
    (Ipv6Addr::UNSPECIFIED, 128, Some(SpecialRange::ThisNetwork)),
    // RFC 4291 section 2.5.3
    (Ipv6Addr::LOCALHOST, 128, Some(SpecialRange::Loopback)),
    // RFC 4291 section 2.5.5.2
    (
        Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0, 0),
        96,
        Some(SpecialRange::Mapped),
    ),
    // RFC 8215; whole, since a network chooses where in it the IPv4
    // address goes
    (v6([0x64, 0xff9b, 1, 0]), 48, Some(SpecialRange::Nat64)),
    // RFC 6666
    (v6([0x100, 0, 0, 0]), 64, Some(SpecialRange::Discard)),
    // RFC 2928; whole, though the registry has blocks of it reachable:
    // anycast to the nearest port control, TURN, or multicast relay,
    // reverse DNS's sink, and identifiers that aren't locations
    (v6([0x2001, 0, 0, 0]), 23, Some(SpecialRange::Protocol)),
    // RFC 4380
    (v6([0x2001, 0, 0, 0]), 32, Some(SpecialRange::Teredo)),
    // RFC 5180
    (v6([0x2001, 2, 0, 0]), 48, Some(SpecialRange::Benchmarking)),
    // RFC 3849
    (
        v6([0x2001, 0xdb8, 0, 0]),
        32,
        Some(SpecialRange::Documentation),
    ),
    // RFC 3056
    (v6([0x2002, 0, 0, 0]), 16, Some(SpecialRange::SixToFour)),
    // RFC 9637
    (v6([0x3fff, 0, 0, 0]), 20, Some(SpecialRange::Documentation)),
    // RFC 9602
    (
        v6([0x5f00, 0, 0, 0]),
        16,
        Some(SpecialRange::SegmentRouting),
    ),
    // RFC 4193
    (v6([0xfc00, 0, 0, 0]), 7, Some(SpecialRange::UniqueLocal)),
    // RFC 4291 section 2.5.6
    (v6([0xfe80, 0, 0, 0]), 10, Some(SpecialRange::LinkLocal)),
    // RFC 3879, which deprecates it
    (v6([0xfec0, 0, 0, 0]), 10, Some(SpecialRange::SiteLocal)),
    // RFC 4291 section 2.7
    (v6([0xff00, 0, 0, 0]), 8, Some(SpecialRange::Multicast)),
];

/// The address of `network`'s four segments and an interface of zero.
const fn v6(network: [u16; 4]) -> Ipv6Addr {
    let [a, b, c, d] = network;
    Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0)
}

/// The range that sets `address` aside, or `None` when it's globally
/// routable.
fn special_range(address: IpAddr) -> Option<SpecialRange> {
    match address {
        IpAddr::V4(address) => special_range_v4(address),
        IpAddr::V6(address) => {
            if let Some(embedded) = nat64_embedded(address) {
                return special_range_v4(embedded).map(|_| SpecialRange::Nat64);
            }
            longest_match(V6.iter().map(|&(first, prefix, range)| {
                let differs = address.to_bits() ^ first.to_bits();
                // the shift is `None` for a prefix of no bits, which holds all
                let holds = differs.checked_shr(Ipv6Addr::BITS - prefix).unwrap_or(0) == 0;
                (holds, prefix, range)
            }))
        }
    }
}

/// [`special_range`], of an IPv4 address.
fn special_range_v4(address: Ipv4Addr) -> Option<SpecialRange> {
    longest_match(V4.iter().map(|&(first, prefix, range)| {
        let differs = address.to_bits() ^ first.to_bits();
        let holds = differs.checked_shr(Ipv4Addr::BITS - prefix).unwrap_or(0) == 0;
        (holds, prefix, range)
    }))
}

/// The range of the row with the longest prefix of those that hold an
/// address, each row given as whether it does, its prefix's length, and its
/// range. An address no row holds is reserved, as the registry has the rest
/// of IPv6.
fn longest_match(
    rows: impl Iterator<Item = (bool, u32, Option<SpecialRange>)>,
) -> Option<SpecialRange> {
    rows.filter(|&(holds, ..)| holds)
        .max_by_key(|&(_, prefix, _)| prefix)
        .map_or(Some(SpecialRange::Reserved), |(.., range)| range)
}

/// The IPv4 address `address` embeds under NAT64's well-known prefix,
/// `64:ff9b::/96` (RFC 6052 section 2.1), if it's under it.
const fn nat64_embedded(address: Ipv6Addr) -> Option<Ipv4Addr> {
    let [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0, a, b, c, d] = address.octets() else {
        return None;
    };
    Some(Ipv4Addr::new(a, b, c, d))
}

#[cfg(test)]
mod tests;
