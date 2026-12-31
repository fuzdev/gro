use gro_sys::namespace::Refusal;
use url::Url;

use super::super::connect::Scheme;
use super::super::refusal::{NamedBy, NetRefusal};
use super::*;
use crate::confine::{BoxRoots, EvalConfined, Jit};

/// A box reaches the loopback its programs listen on only where it took a
/// network namespace of its own, whatever else it holds.
#[test]
fn only_a_network_of_the_run_s_own_is_reached_from_a_box() {
    for (network, loopback) in [
        (RunNetwork::Namespace, ProgramLoopback::Reached),
        (
            RunNetwork::InetRefused {
                cause: Refusal::Disabled,
                errno: None,
            },
            ProgramLoopback::Refused,
        ),
        (RunNetwork::Host, ProgramLoopback::Refused),
        // its box is built as the first's is, in the machine's network
        (RunNetwork::Priced, ProgramLoopback::Refused),
    ] {
        assert_eq!(ProgramLoopback::in_box(network), loopback, "{network:?}");
    }
}

/// Eval's box starts no program, so it has no loopback to reach, whatever the run
/// is granted.
#[test]
fn eval_reaches_no_loopback() {
    let confined = EvalConfined::for_test(BoxRoots::new(Vec::new()), Jit::Off);
    let confinement = Confinement::Eval(confined);
    for authority in [Authority::Unconfined, Authority::default()] {
        assert_eq!(
            ProgramLoopback::of(&confinement, &authority),
            ProgramLoopback::Refused
        );
    }
}

/// In no box, everything granted is what reaches the machine's loopback, and a
/// grant of anything less isn't.
#[test]
fn in_no_box_only_a_run_granted_everything_reaches_the_machine_s() {
    let of = |authority| ProgramLoopback::of(&Confinement::Unconfined, authority);
    assert_eq!(of(&Authority::Unconfined), ProgramLoopback::Reached);
    assert_eq!(of(&Authority::default()), ProgramLoopback::Granted);
}

/// What a request to `url` gets of the hosts a run in no box reaches by `grant`:
/// `None` where it may go.
fn refused(grant: Option<&[&str]>, url: &str) -> Option<NetRefusal> {
    let grant = grant.map(|hosts| Hosts::granted(hosts.iter().copied()).unwrap());
    let Reached { hosts, dialer } = ProgramLoopback::Granted.reached(grant.as_ref());
    assert!(matches!(*dialer, Dialer::InProcess(_)));
    let url = Url::parse(url).unwrap();
    hosts.check(&url, NamedBy::Program).err()
}

/// In no box and granted less than everything, a host of the machine's loopback
/// is reached only where the run's grant of `net` names it on that port, and `*`
/// names none.
#[test]
fn a_grant_reaches_the_machine_s_loopback_only_by_name() {
    for (grant, url) in [
        (&["localhost"][..], "http://localhost:3000/"),
        (&["localhost:3000"], "http://localhost:3000/"),
        (&["127.0.0.1"], "http://127.0.0.1:3000/"),
        (&["[::1]", "*"], "http://[::1]:3000/"),
    ] {
        assert_eq!(refused(Some(grant), url), None, "{grant:?} {url}");
    }
    for (grant, url) in [
        (None, "http://localhost:3000/"),
        (None, "http://127.0.0.1:3000/"),
        (None, "http://[::1]:3000/"),
        (Some(&["*"][..]), "http://localhost:3000/"),
        (Some(&["*"]), "http://127.0.0.1:3000/"),
        (Some(&["localhost:3001"]), "http://localhost:3000/"),
        (Some(&["localhost"]), "http://127.0.0.1:3000/"),
        (Some(&["a.test"]), "http://localhost:3000/"),
    ] {
        let refusal = refused(grant, url).unwrap();
        assert!(matches!(refusal, NetRefusal::NoBox { .. }), "{refusal:?}");
    }
    // its grant of another host is no part of a child's
    let refusal = refused(Some(&["a.test"]), "http://a.test/").unwrap();
    assert!(
        matches!(refusal, NetRefusal::OffLoopback { .. }),
        "{refusal:?}"
    );
}

/// Where the box refuses every socket, none is asked for.
#[test]
fn a_box_with_no_sockets_has_nothing_that_connects() {
    let Reached { hosts, dialer } = ProgramLoopback::Refused.reached(None);
    assert!(matches!(*dialer, Dialer::NoSockets));
    let url = Url::parse("http://localhost:3000/").unwrap();
    let endpoint = hosts.check(&url, NamedBy::Program).unwrap();
    let error = super::super::testing::block_on(dialer.connect(&endpoint, Scheme::Http, &hosts))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the box refuses every internet socket here, so no program the run starts can listen"
    );
    assert_eq!(error.code(), None);
}
