use super::*;

const HEAD: RequestHead<'_> = RequestHead {
    method: "GET",
    target: "/",
    host: "a.test",
    fields: &[],
};

fn field(name: &str, value: &[u8]) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
    }
}

/// The head as text, a byte to a character.
fn encode(head: &RequestHead<'_>, length: BodyLength) -> Result<String, RequestFault> {
    let bytes = encode_head(head, length)?;
    Ok(bytes.into_iter().map(char::from).collect())
}

#[test]
fn a_head_is_written_in_order() {
    let fields = [
        field("X-b", b"1, \"2\"\t3"),
        field("accept", b""),
        field("x-B", b"caf\xe9"),
    ];
    let head = RequestHead {
        method: "PoST",
        target: "/a%20b?c=/?&d|",
        host: "[::1]:8080",
        fields: &fields,
    };
    let expected = |length: &str| {
        Ok(format!(
            "PoST /a%20b?c=/?&d| HTTP/1.1\r\nHost: [::1]:8080\r\nX-b: 1, \"2\"\t3\r\naccept: \r\n\
             x-B: caf\u{e9}\r\n{length}Connection: close\r\n\r\n"
        ))
    };
    assert_eq!(encode(&head, BodyLength::None), expected(""));
    assert_eq!(
        encode(&head, BodyLength::Known(0)),
        expected("Content-Length: 0\r\n")
    );
    assert_eq!(
        encode(&head, BodyLength::Known(12)),
        expected("Content-Length: 12\r\n")
    );
    assert_eq!(
        encode(&head, BodyLength::Chunked),
        expected("Transfer-Encoding: chunked\r\n")
    );
}

#[test]
fn a_method_that_means_a_body_says_when_there_is_none() {
    for (method, says) in [
        ("POST", true),
        ("PUT", true),
        ("PATCH", true),
        ("GET", false),
        ("HEAD", false),
        ("DELETE", false),
        ("OPTIONS", false),
        ("post", false),
    ] {
        let text = encode(&RequestHead { method, ..HEAD }, BodyLength::None).unwrap();
        assert_eq!(text.contains("\r\nContent-Length: 0\r\n"), says, "{method}");
    }
}

#[test]
fn a_method_is_a_token_and_not_connect() {
    for method in [
        "", "G ET", "GET ", "GET\r\n", "GET\n", "GET\0", "G/T", "G\u{e9}T",
    ] {
        let head = RequestHead { method, ..HEAD };
        assert_eq!(
            encode(&head, BodyLength::None),
            Err(RequestFault::Method),
            "{method:?}"
        );
    }
    for method in ["CONNECT", "connect"] {
        let head = RequestHead { method, ..HEAD };
        assert_eq!(encode(&head, BodyLength::None), Err(RequestFault::Connect));
    }
}

#[test]
fn a_target_is_a_path_in_printable_ascii() {
    for target in [
        "",
        "a",
        "*",
        "http://a.test/",
        "?a",
        "/ ",
        "/a b",
        "/a\r\nB: c",
        "/\n",
        "/\r",
        "/\0",
        "/\t",
        "/#a",
        "/a#",
        "/\u{e9}",
        "/\x7f",
        " /",
    ] {
        let head = RequestHead { target, ..HEAD };
        assert_eq!(
            encode(&head, BodyLength::None),
            Err(RequestFault::Target),
            "{target:?}"
        );
    }
    for target in ["/", "//a", "/!~", "/?", "/a?b?c/d@e:f\\"] {
        assert!(encode(&RequestHead { target, ..HEAD }, BodyLength::None).is_ok());
    }
}

#[test]
fn a_host_is_a_host_in_printable_ascii() {
    for host in [
        "",
        "a b",
        "a\r\nB: c",
        "a\n",
        "a\r",
        "a\0",
        "a\t",
        "a/b",
        "u@a",
        "a?b",
        "a#b",
        "a\\b",
        "\u{e9}.test",
        "a\x7f",
    ] {
        let head = RequestHead { host, ..HEAD };
        assert_eq!(
            encode(&head, BodyLength::None),
            Err(RequestFault::Host),
            "{host:?}"
        );
    }
    for host in [
        "a",
        "a.test.",
        "a.test:80",
        "[::1]",
        "127.0.0.1:1",
        "a_b%2a!",
    ] {
        assert!(encode(&RequestHead { host, ..HEAD }, BodyLength::None).is_ok());
    }
}

/// What a head whose second field is `name: value` comes to.
fn with_field(name: &str, value: &[u8]) -> Result<String, RequestFault> {
    let fields = [field("a", b"b"), field(name, value)];
    encode(
        &RequestHead {
            fields: &fields,
            ..HEAD
        },
        BodyLength::Known(3),
    )
}

#[test]
fn a_fields_name_is_a_token_that_is_not_the_codecs_own() {
    for name in [
        "", "a b", "a:", "a ", " a", "a\r\nb", "a\n", "a\r", "a\0", "\u{e9}", "a(", "a\x7f",
    ] {
        assert_eq!(
            with_field(name, b"c"),
            Err(RequestFault::Name(1)),
            "{name:?}"
        );
    }
    for name in [
        "Host",
        "host",
        "Content-Length",
        "content-LENGTH",
        "Transfer-Encoding",
        "transfer-encoding",
        "Connection",
        "CONNECTION",
    ] {
        assert_eq!(
            with_field(name, b"3"),
            Err(RequestFault::OwnField(1)),
            "{name}"
        );
    }
    for name in ["Hosts", "X-Host", "Content-Type", "Keep-Alive", "Expect"] {
        assert!(with_field(name, b"3").is_ok(), "{name}");
    }
}

#[test]
fn a_fields_value_can_not_end_its_line() {
    let refused: [&[u8]; 12] = [
        b"a\r\nB: c",
        b"a\n",
        b"\na",
        b"a\r",
        b"a\rb",
        b"a\0b",
        b"\0",
        b"a\x1bb",
        b"a\x7f",
        b" a",
        b"a\t",
        b" ",
    ];
    for value in refused {
        assert_eq!(
            with_field("b", value),
            Err(RequestFault::Value(1)),
            "{value:?}"
        );
    }
    let accepted: [&[u8]; 4] = [b"", b"a", b"a \t b", b"\x80\xff"];
    for value in accepted {
        assert!(with_field("b", value).is_ok(), "{value:?}");
    }
}

#[test]
fn a_debug_holds_no_target_and_no_value() {
    let fields = [field("a", b"secret")];
    let head = RequestHead {
        target: "/secret",
        fields: &fields,
        ..HEAD
    };
    assert_eq!(format!("{head:?}"), r#"RequestHead { method: "GET", .. }"#);
}
