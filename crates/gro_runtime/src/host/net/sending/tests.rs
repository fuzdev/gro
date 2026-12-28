//! The fields each request is sent with. What a fetch does with a server's
//! answers is the runtime's tests' (`runtime/tests/net_fetch.rs`), against
//! servers.

use super::*;

/// `list`'s fields as a request has them, each `name: value`.
fn sent(list: &[(&str, &str)], names: &[&str], cache: Cache) -> Vec<String> {
    sent_from(list, names, cache, None)
}

/// The same, of a request that says it comes from `referrer`.
fn sent_from(
    list: &[(&str, &str)],
    names: &[&str],
    cache: Cache,
    referrer: Option<&str>,
) -> Vec<String> {
    let list = list
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.as_bytes().to_vec()));
    let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    hop_fields(&combined(list), &names, cache, referrer)
        .iter()
        .map(|field| format!("{}: {}", field.name, String::from_utf8_lossy(&field.value)))
        .collect()
}

#[test]
fn a_name_is_sent_once_as_first_written() {
    assert_eq!(
        sent(
            &[
                ("X-A", "1"),
                ("COOKIE", "a=1"),
                ("x-a", ""),
                ("cookie", "b=2"),
                ("Accept", "x")
            ],
            &["x-a", "cookie", "accept"],
            Cache::Default
        ),
        [
            "X-A: 1,",
            "COOKIE: a=1; b=2",
            "Accept: x",
            "accept-encoding: gzip, deflate, br"
        ]
    );
}

/// A blank at a value's end is what joining left, and nothing else is cut: what
/// no value may hold is left for the request to be refused for.
#[test]
fn only_blanks_are_cut_from_a_value_s_end() {
    let list = [("x-a", "1\u{c}"), ("x-b", "1 \t"), ("x-c", "")];
    assert_eq!(
        sent(&list, &["x-a", "x-b", "x-c"], Cache::Default),
        [
            "x-a: 1\u{c}",
            "x-b: 1",
            "x-c: ",
            "accept: */*",
            "accept-encoding: gzip, deflate, br"
        ]
    );
}

/// A referrer is sent beside a `Referer` the program gave, in its field.
#[test]
fn a_referrer_joins_a_given_referer() {
    let from = Some("http://a.test/");
    for (list, expected) in [
        (
            &[][..],
            [
                "referer: http://a.test/",
                "accept: */*",
                "accept-encoding: gzip, deflate, br",
            ],
        ),
        (
            &[("Referer", "mine")],
            [
                "Referer: mine, http://a.test/",
                "accept: */*",
                "accept-encoding: gzip, deflate, br",
            ],
        ),
    ] {
        assert_eq!(
            sent_from(list, &["referer"], Cache::Default, from),
            expected
        );
    }
}

/// What framing `list` leaves of a request with `body`: the length its stream is
/// said to have, or why it fails, and the names left.
fn framed(list: &[(&str, &str)], body: Framed) -> (Result<Option<usize>, String>, Vec<String>) {
    let list = list
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.as_bytes().to_vec()));
    let mut fields = combined(list);
    let framed = take_framing(&mut fields, body).map_err(|failure| {
        assert_eq!(failure.code, None);
        failure.why
    });
    let names = fields.iter().map(|field| field.name.to_string());
    (framed, names.collect())
}

/// None of the fields that frame a message or say how its connection goes is a
/// program's, however it's spelled, so none makes one request two: each fails the
/// fetch, or is written anew.
#[test]
fn a_program_s_framing_is_never_sent() {
    for (given, name) in [
        ("Expect", "expect"),
        ("KEEP-ALIVE", "keep-alive"),
        ("Transfer-Encoding", "transfer-encoding"),
        ("upgrade", "upgrade"),
    ] {
        let why = format!("the '{name}' header can't be set: net.fetch manages the connection");
        assert_eq!(
            framed(&[("x-a", "1"), (given, "")], Framed::Nothing).0,
            Err(why)
        );
    }
    let list = [("Connection", "x-a"), ("HOST", "b"), ("x-a", "1")];
    assert_eq!(
        framed(&list, Framed::Nothing),
        (Ok(None), vec!["x-a".to_owned()])
    );
}

/// A `content-length` is the body's, or the fetch fails, and it's a stream's own
/// word for its length.
#[test]
fn a_program_s_length_is_the_body_s() {
    let bytes = |text: &str| Framed::Bytes(text.len());
    let mismatch = || Err(LENGTH_MISMATCH.to_owned());
    for (value, body, expected) in [
        ("3", bytes("abc"), Ok(None)),
        ("03", bytes("abc"), Ok(None)),
        ("0", bytes(""), Ok(None)),
        ("2", bytes("abc"), mismatch()),
        ("4", bytes("abc"), mismatch()),
        ("3", bytes(""), mismatch()),
        ("3", Framed::Nothing, Ok(None)),
        ("x", Framed::Nothing, mismatch()),
        ("3", Framed::Stream, Ok(Some(3))),
        ("x", Framed::Stream, mismatch()),
        ("", bytes(""), mismatch()),
        ("+3", bytes("abc"), mismatch()),
        ("3abc", bytes("abc"), mismatch()),
        ("99999999999999999999999", bytes("abc"), mismatch()),
    ] {
        let (framed, names) = framed(&[("Content-Length", value)], body);
        assert_eq!(framed, expected, "{value} for {body:?}");
        assert!(names.is_empty());
    }
    let twice = [("content-length", "3"), ("Content-Length", "3")];
    assert_eq!(framed(&twice, bytes("abc")).0, mismatch());
}

/// A program's own codings are asked for as it gives them, none or empty ones too,
/// and none is for a range.
#[test]
fn a_program_s_own_codings_are_asked_for() {
    for (given, expected) in [
        (
            &[("Accept-Encoding", "br")][..],
            &["Accept-Encoding: br", "accept: */*"][..],
        ),
        (
            &[("accept-encoding", "")],
            &["accept-encoding: ", "accept: */*"],
        ),
        (
            &[("Range", "bytes=0-1")],
            &[
                "Range: bytes=0-1",
                "accept-encoding: identity",
                "accept: */*",
            ],
        ),
        (
            &[("range", "bytes=0-1"), ("Accept-Encoding", "br")],
            &[
                "range: bytes=0-1",
                "Accept-Encoding: br, identity",
                "accept: */*",
            ],
        ),
    ] {
        assert_eq!(
            sent(given, &["range", "accept-encoding"], Cache::Default),
            expected
        );
    }
    assert_eq!(
        sent(&[("Range", "bytes=0-1")], &[], Cache::Default),
        ["accept: */*", "accept-encoding: gzip, deflate, br"]
    );
}

/// A name the hop no longer has isn't sent, and doesn't count as the program's
/// own.
#[test]
fn a_dropped_name_is_sent_as_if_never_given() {
    let list = [
        ("Cache-Control", "mine"),
        ("If-Match", "x"),
        ("Authorization", "secret"),
    ];
    assert_eq!(
        sent(&list, &[], Cache::PassedBy),
        [
            "accept: */*",
            "accept-encoding: gzip, deflate, br",
            "pragma: no-cache",
            "cache-control: no-cache"
        ]
    );
    assert_eq!(
        sent(&list, &[], Cache::Default),
        ["accept: */*", "accept-encoding: gzip, deflate, br"]
    );
    assert_eq!(
        sent(&list, &["if-match"], Cache::Forced),
        [
            "If-Match: x",
            "accept: */*",
            "accept-encoding: gzip, deflate, br"
        ]
    );
    assert_eq!(
        sent(&list, &["cache-control", "if-match"], Cache::Revalidated),
        [
            "Cache-Control: mine",
            "If-Match: x",
            "accept: */*",
            "accept-encoding: gzip, deflate, br"
        ]
    );
}
