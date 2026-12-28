//! Each policy, on every kind of hop. What a fetch sends on loopback is the
//! runtime's tests' (`runtime/tests/net_fetch.rs`), against servers.

use super::*;

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

/// What a request for `to` says of `referrer` by `policy`.
fn sent(referrer: &str, policy: &str, to: &str) -> Option<String> {
    let mut referrer = Referrer::new(referrer, policy);
    referrer.cut_for(&url(to)).map(str::to_owned)
}

fn policies(values: &[&str]) -> Vec<Field> {
    let field = |value: &&str| Field {
        name: "Referrer-Policy".into(),
        value: value.as_bytes().into(),
    };
    values.iter().map(field).collect()
}

/// To the referrer's own origin, to another over https, and to another in the
/// clear: whole, its origin, or none.
#[test]
fn each_policy_sends_what_it_says() {
    let whole = Some("https://a.test/p?q");
    let origin = Some("https://a.test/");
    for (policy, expected) in [
        ("", [whole, origin, None]),
        ("no-referrer", [None, None, None]),
        ("no-referrer-when-downgrade", [whole, whole, None]),
        ("same-origin", [whole, None, None]),
        ("origin", [origin, origin, origin]),
        ("strict-origin", [origin, origin, None]),
        ("origin-when-cross-origin", [whole, origin, origin]),
        ("strict-origin-when-cross-origin", [whole, origin, None]),
        ("unsafe-url", [whole, whole, whole]),
    ] {
        for (to, expected) in ["https://a.test/", "https://b.test/", "http://a.test/"]
            .into_iter()
            .zip(expected)
        {
            assert_eq!(
                sent("https://me:secret@a.test/p?q#secret", policy, to).as_deref(),
                expected,
                "{policy} to {to}"
            );
        }
    }
}

/// A server on the machine is as good as an encrypted one, and a name that only
/// looks like one isn't.
#[test]
fn a_server_on_the_machine_is_no_downgrade() {
    for (to, is_sent) in [
        ("http://127.9.9.9/", true),
        ("http://[::1]/", true),
        ("http://localhost/", true),
        ("http://a.localhost./", true),
        ("http://notlocalhost/", false),
        ("http://localhost.test/", false),
        ("http://192.168.0.1/", false),
        ("http://[::2]/", false),
    ] {
        let got = sent("https://a.test/p", "strict-origin", to);
        assert_eq!(got.is_some(), is_sent, "{to}");
    }
    let from_the_machine = sent("http://localhost/p", "", "http://a.test/");
    assert_eq!(from_the_machine, None);
    let in_the_clear = sent("http://b.test/p", "", "http://a.test/");
    assert_eq!(in_the_clear.as_deref(), Some("http://b.test/"));
}

#[test]
fn what_names_no_place_is_never_sent() {
    for referrer in [
        "",
        "about:client",
        "about:blank",
        "data:,secret",
        "blob:http://a.test/secret",
        "mailto:secret@a.test",
        "/relative",
    ] {
        for policy in ["", "origin", "unsafe-url"] {
            assert_eq!(
                sent(referrer, policy, "https://a.test/"),
                None,
                "{referrer}"
            );
        }
    }
    let file = sent("file:///home/me", "", "https://a.test/");
    assert_eq!(file.as_deref(), Some("file:///"));
}

#[test]
fn a_long_one_is_its_origin() {
    for (length, is_whole) in [(MAX_LENGTH, true), (MAX_LENGTH + 1, false)] {
        let mut referrer = "https://a.test/".to_owned();
        referrer.extend(std::iter::repeat_n('x', length - referrer.len()));
        let got = sent(&referrer, "unsafe-url", "http://b.test/").unwrap();
        let expected = if is_whole {
            &referrer
        } else {
            "https://a.test/"
        };
        assert_eq!(got, expected);
    }
}

/// What one hop isn't told no later one is, whatever its policy.
#[test]
fn what_s_cut_stays_cut() {
    let (a, b) = (url("https://a.test/"), url("https://b.test/"));
    let mut referrer = Referrer::new("https://a.test/p", "");
    assert_eq!(referrer.cut_for(&a), Some("https://a.test/p"));
    assert_eq!(referrer.cut_for(&b), Some("https://a.test/"));
    referrer.redirected(&policies(&["unsafe-url"]));
    assert_eq!(referrer.cut_for(&a), Some("https://a.test/"));
    referrer.redirected(&policies(&["no-referrer"]));
    assert_eq!(referrer.cut_for(&a), None);
    referrer.redirected(&policies(&["unsafe-url"]));
    assert_eq!(referrer.cut_for(&a), None);
}

/// The last a redirect names that's one, of every field, and else the policy
/// it had.
#[test]
fn a_redirect_s_policy_is_the_last_it_names() {
    let (whole, origin) = (Some("https://a.test/p"), Some("https://a.test/"));
    for (named, expected) in [
        (&[][..], origin),
        (&["unsafe-url"], whole),
        (&["no-referrer, unsafe-url"], whole),
        (&["no-referrer", "\tunsafe-url "], whole),
        (&["unsafe-url", "no-referrer"], None),
        (&["unsafe-url, later, "], whole),
        (&["", "UNSAFE-URL", "\u{e9}"], origin),
    ] {
        let mut referrer = Referrer::new("https://a.test/p", "");
        referrer.redirected(&policies(named));
        assert_eq!(
            referrer.cut_for(&url("https://b.test/")),
            expected,
            "{named:?}"
        );
    }
}

#[test]
fn a_referrer_s_debug_holds_no_secret() {
    let shown = format!("{:?}", Referrer::new("https://a.test/secret?secret", ""));
    assert!(
        shown.contains("https://a.test") && !shown.contains("secret"),
        "{shown}"
    );
}
