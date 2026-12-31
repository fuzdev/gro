use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::{MAX_ENTRIES, Refused, parse};

/// The entries of `body`, by the boundary `B`, each as it would print: a name
/// and a text, or a name, a filename, a type, and a file's bytes.
fn read(body: &[u8]) -> Result<String, Refused> {
    read_by(body, "B")
}

fn read_by(body: &[u8], boundary: &str) -> Result<String, Refused> {
    let mut printed = String::new();
    for entry in parse(body, boundary)? {
        let value = String::from_utf8_lossy(&body[entry.value]);
        let name = entry.name.decode(body);
        write!(printed, "[{:?} ", String::from_utf8_lossy(&name)).unwrap();
        if let Some(file) = entry.file {
            let filename = file.name.decode(body);
            let content_type = file
                .content_type
                .map(|at| String::from_utf8_lossy(&body[at]).into_owned());
            write!(
                printed,
                "{:?} {content_type:?} ",
                String::from_utf8_lossy(&filename)
            )
            .unwrap();
        }
        write!(printed, "{value:?}]").unwrap();
    }
    Ok(printed)
}

/// A body of one part with the headers `head` and the value `1`.
fn part(head: &str) -> String {
    format!("--B\r\n{head}\r\n\r\n1\r\n--B--\r\n")
}

/// A body of one part whose `Content-Disposition` ends in `parameters`.
fn disposition(parameters: &str) -> String {
    part(&format!("Content-Disposition: form-data{parameters}"))
}

const NAMED: &str = "Content-Disposition: form-data; name=\"a\"";
const ONE: &str = r#"["a" "1"]"#;

#[track_caller]
fn reads(body: &str, expected: &str) {
    assert_eq!(read(body.as_bytes()).as_deref(), Ok(expected), "{body:?}");
}

#[track_caller]
fn refuses(body: &str, expected: Refused) {
    assert_eq!(read(body.as_bytes()), Err(expected), "{body:?}");
}

/// What's around the parts, and where a delimiter can be.
#[test]
fn a_boundary_is_on_a_line_of_its_own_or_the_body_is_refused() {
    let one = part(NAMED);
    reads(&one, ONE);
    reads(&format!("hello\r\n{one}"), ONE);
    reads(&format!("\r\n{one}"), ONE);
    reads(&format!("{one}junk"), ONE);
    reads(one.trim_end(), ONE);
    reads("--B--\r\n", "");
    reads("--B--", "");
    reads(&format!("--B\r\n{NAMED}\r\n\r\n\r\n--B--"), r#"["a" ""]"#);
    reads(
        &format!("--B\r\n{NAMED}\r\n\r\n1\r\n\r\n--B--"),
        r#"["a" "1\r\n"]"#,
    );
    // the boundary's text with no dashes before it is a value's
    reads(
        &one.replace('1', "1B2\r\nB\r\n-B"),
        r#"["a" "1B2\r\nB\r\n-B"]"#,
    );

    refuses("", Refused::BoundaryNotFound);
    refuses("a=1", Refused::BoundaryNotFound);
    refuses(&format!("xx{one}"), Refused::BoundaryNotAlone);
    refuses(&format!("\n{one}"), Refused::BoundaryNotAlone);
    refuses(&format!("--Bx\r\n{one}"), Refused::BoundaryNotAlone);
    refuses(&one.replace("\r\n", "\n"), Refused::BoundaryNotAlone);
    refuses(&one.replacen("B\r\n", "B\n", 1), Refused::BoundaryNotAlone);
    refuses(
        &one.replacen("B\r\n", "B \r\n", 1),
        Refused::BoundaryNotAlone,
    );
    refuses(&one.replace("--B--", "--B-- "), Refused::BoundaryNotAlone);
    refuses(
        &one.replace("--B--", "--B--junk"),
        Refused::BoundaryNotAlone,
    );
    refuses(&one.replace("--B--", "--B-"), Refused::BoundaryNotAlone);
    refuses(&one.replace("1\r\n", "1\n"), Refused::BoundaryNotAlone);
    refuses(&one.replace("1\r\n", "1\r"), Refused::BoundaryNotAlone);
    refuses(&one.replace("1\r\n", ""), Refused::BoundaryNotAlone);
    refuses(&one.replace('1', "1--B2"), Refused::BoundaryNotAlone);
    refuses(
        &one.replace('1', "1\r\n--Bx\r\n2"),
        Refused::BoundaryNotAlone,
    );
    refuses(&one.replace("\"a\"", "\"--B\""), Refused::BoundaryNotAlone);
    refuses(&format!("{one}{one}"), Refused::BoundaryAfterEnd);
    refuses(&format!("{one}x--B"), Refused::BoundaryAfterEnd);
    refuses(&format!("--B\r\n{NAMED}\r\n\r\n1\r\n"), Refused::Unfinished);
    refuses(
        &format!("--B\r\n{NAMED}\r\n\r\n1\r\n--B"),
        Refused::Unfinished,
    );
    refuses("--B\r\n", Refused::Unfinished);
    refuses(&format!("--B\r\n{NAMED}"), Refused::Unfinished);
}

/// A part's header lines, but for what its `Content-Disposition` gives.
#[test]
fn a_part_s_headers_have_one_reading_or_the_body_is_refused() {
    let named = |line: &str| part(&format!("{NAMED}\r\n{line}"));
    reads(
        &part(&NAMED.to_ascii_uppercase().replace("\"A\"", "\"a\"")),
        ONE,
    );
    reads(&part(&NAMED.replace(": ", ":")), ONE);
    reads(&part(&NAMED.replace(": ", ": \t ")), ONE);
    reads(&part(&format!("{NAMED} \t")), ONE);
    reads(&named("X-Other: \"\u{e9}\u{1}"), ONE);
    reads(&named("X-Other:"), ONE);
    // a text's type changes nothing of it
    reads(&named("Content-Type: text/plain; charset=utf-16"), ONE);
    for same in ["7bit", "8BIT", "binary"] {
        reads(&named(&format!("Content-Transfer-Encoding: {same}")), ONE);
    }

    refuses("--B\r\n\r\n1\r\n--B--", Refused::NoDisposition);
    refuses(&part("Content-Type: a/b"), Refused::NoDisposition);
    refuses(&named(NAMED), Refused::TwoDispositions);
    refuses(
        &named("Content-Type: a/b\r\ncontent-type: a/b"),
        Refused::TwoTypes,
    );
    refuses(
        &named("Content-Type:\r\nContent-Type: a/b"),
        Refused::TwoTypes,
    );
    for changed in ["base64", "quoted-printable", "", "binary, base64"] {
        refuses(
            &named(&format!("Content-Transfer-Encoding: {changed}")),
            Refused::TransferEncoding,
        );
    }
    refuses(
        &named("CONTENT-transfer-encoding: base64"),
        Refused::TransferEncoding,
    );
    refuses(&named("junk"), Refused::NotAHeader);
    refuses(&named(": a"), Refused::NotAHeader);
    refuses(&named("X Y: a"), Refused::NotAHeader);
    refuses(&part(&NAMED.replace(':', " :")), Refused::NotAHeader);
    refuses(&part(&format!(" {NAMED}")), Refused::NotAHeader);
    refuses(&part(&NAMED.replace("; ", ";\r\n ")), Refused::NotAHeader);
    for character in ["\r", "\n", "\0"] {
        refuses(
            &named(&format!("X-Other: a{character}b")),
            Refused::HeaderCharacter,
        );
        refuses(
            &disposition(&format!("; name=\"a{character}\"")),
            Refused::HeaderCharacter,
        );
    }
}

/// What a `Content-Disposition` gives.
#[test]
fn a_disposition_gives_one_name_and_one_filename_or_the_body_is_refused() {
    let file = |name: &str| format!(r#"["a" "{name}" None "1"]"#);
    reads(&disposition("; name=\"\""), r#"["" "1"]"#);
    reads(&disposition(";name=a;"), ONE);
    reads(
        &disposition("; NAME=\"a\"; other=\"name=b\"; x=1; x=2"),
        ONE,
    );
    reads(&disposition("; name='a'"), r#"["'a'" "1"]"#);
    // every character a value with no quotes can have
    let token = "!#$%&'*+-.^_`|~09azAZ";
    reads(
        &disposition(&format!("; name={token}")),
        &format!(r#"["{token}" "1"]"#),
    );
    reads(&disposition("; name=\"a;b=c\""), r#"["a;b=c" "1"]"#);
    reads(
        &disposition("; name=\"a; filename=f\""),
        r#"["a; filename=f" "1"]"#,
    );
    reads(&disposition("; name=\"a\"; filename=\"\""), &file(""));
    reads(&disposition("; filename=f; name=a"), &file("f"));
    reads(&disposition("; name=a; FileName=f"), &file("f"));
    reads(&disposition("; name=a; FileName*=utf-8''f"), &file("f"));
    reads(
        &disposition("; name=\"a\"; filename=\"../../etc/x\""),
        &file("../../etc/x"),
    );
    reads(
        &part(&format!(
            "{NAMED}; filename=f\r\nContent-Type: \t Té/X; a=b "
        )),
        r#"["a" "f" Some("Té/X; a=b") "1"]"#,
    );
    // what HTML escapes, and nothing else, and only in quotes
    reads(
        &disposition("; name=\"%22%0D%0A%0d%0a%25%41%2\"; filename=\"%\""),
        r#"["\"\r\n\r\n%25%41%2" "%" None "1"]"#,
    );
    reads(&disposition("; name=a%22"), r#"["a%22" "1"]"#);
    // a filter in front that takes `\"` for an escaped quote reads one name
    reads(
        &disposition("; name=\"a\\\"; filename=\"f\""),
        r#"["a\\" "f" None "1"]"#,
    );

    for (given, name) in [
        ("UTF-8''%e2%82%AC", "\u{20ac}"),
        ("utf-8'en'a%2Fb%22%41", "a/b\\\"A"),
        ("utf-8''", ""),
        ("utf-8''%ff", "\u{fffd}"),
    ] {
        let extended = format!("; name=\"a\"; filename*={given}");
        reads(&disposition(&extended), &file(name));
        reads(
            &disposition(&format!("{extended}; filename=f")),
            &file(name),
        );
        reads(
            &disposition(&format!("; filename=f{extended}")),
            &file(name),
        );
    }

    let refused = Refused::BadDisposition;
    for parameters in [
        "; name=\"a",
        "; name=\"a\"x",
        "; name=\"a\" ; filename=f",
        "; name=\"a\\\"b\"",
        "; name = \"a\"",
        "; name=",
        "; name",
        "; =a",
        ";; name=a",
        " name=a",
        "; name=a/b",
        "; name=a(b",
        "; name=a[b]",
        "; name=a@b",
        "; name=\u{e9}",
        "; name*=utf-8''a",
        "; name=a; NAME*=utf-8''b",
        "; name=a; name*0=b",
        "; name=a; filename*0=b",
        "; name=a; filename*0*=utf-8''b",
        "; name=a; filename*=b",
        "; name=a; filename*=utf-8'b",
        "; name=a; filename*=\"utf-8''b\"",
        "; name=a; filename*=iso-8859-1''%e9",
        "; name=a; filename*=utf-8''%z4",
        "; name=a; filename*=utf-8''%4z",
        "; name=a; filename*=utf-8''%4",
        "; name=a; filename*=utf-8''b'c",
        "; name=a; filename*=utf-8''b*c",
    ] {
        refuses(&disposition(parameters), refused);
    }
    refuses(&part(&NAMED.replace("form-data", "attachment")), refused);
    refuses(&part(&NAMED.replace("form-data; ", "")), refused);
    refuses(&part("Content-Disposition:"), refused);
    refuses(&disposition(""), Refused::NoName);
    refuses(&disposition("; filename=\"f\""), Refused::NoName);
    refuses(&disposition("; name=a; Name=a"), Refused::TwoNames);
    refuses(
        &disposition("; name=a; filename=f; filename=f"),
        Refused::TwoFilenames,
    );
    refuses(
        &disposition("; name=a; filename*=utf-8''f; filename*=utf-8''f"),
        Refused::TwoFilenames,
    );
}

/// The boundary the `Content-Type` gives.
#[test]
fn a_boundary_is_any_ascii() {
    for boundary in ["-", "--", "a b", "a,b ", "a\"\\", "x".repeat(200).as_str()] {
        let body = part(NAMED).replace("--B", &format!("--{boundary}"));
        assert_eq!(
            read_by(body.as_bytes(), boundary).as_deref(),
            Ok(ONE),
            "{boundary:?}"
        );
    }
    assert_eq!(read_by(b"--\r\n----", ""), Err(Refused::NoBoundary));
    let latin = "\u{e9}";
    let body = part(NAMED).replace('B', latin);
    assert_eq!(
        read_by(body.as_bytes(), latin),
        Err(Refused::BoundaryNotAscii)
    );
}

/// How many entries `body` has.
fn count(body: &str) -> Result<usize, Refused> {
    parse(body.as_bytes(), "B").map(|entries| entries.len())
}

/// What a `body` that was misread holds now: the first part that isn't what it was
/// made of, `one` for each of the most entries and then `end`, and what it's read
/// as. One that's whole and reads right was misread for a reason outside it, or
/// for a change to it that's gone.
fn misread(body: &str, one: &str, end: &str) -> String {
    let parts = std::iter::repeat_n(one, MAX_ENTRIES).chain([end]);
    let changed = parts.enumerate().find_map(|(index, part)| {
        let at = index * one.len();
        let rest = body.as_bytes().get(at..).unwrap_or_default();
        let found = &rest[..rest.len().min(one.len())];
        (found != part.as_bytes()).then(|| format!("\"{}\" at {at}", found.escape_ascii()))
    });
    let changed = changed.unwrap_or_else(|| "nothing".to_owned());
    format!(
        "changed in the body: {changed}; read again: {:?}",
        count(body)
    )
}

/// The limit is on entries, and one more is refused before the rest is read.
#[test]
fn a_form_has_a_most_of_entries() {
    let one = "--B\r\nContent-Disposition: form-data; name=\"\"\r\n\r\n\r\n";
    let [last, one_more] = ["--B--", "--B\r\nno header"];
    let mut body = one.repeat(MAX_ENTRIES);
    body.push_str(last);
    assert_eq!(
        count(&body),
        Ok(MAX_ENTRIES),
        "{}",
        misread(&body, one, last)
    );
    body.truncate(body.len() - last.len());
    body.push_str(one_more);
    assert_eq!(
        count(&body),
        Err(Refused::TooManyEntries),
        "{}",
        misread(&body, one, one_more)
    );
    let limit = MAX_ENTRIES.to_string();
    assert!(Refused::TooManyEntries.reason().contains(&limit));
}

/// A body cut anywhere, or with any one byte changed, dropped, or put twice, is
/// read or refused, never a panic, and one cut before its end is refused.
#[test]
fn a_damaged_body_is_read_or_refused() {
    let whole = format!(
        "pre\r\n--B\r\n{NAMED}\r\n\r\n1\r\n--B\r\n{NAMED}; filename=\"f%22\"; \
         filename*=utf-8''%41\r\nContent-Type: a/b\r\n\r\n-\r\n--\r\n--B--"
    )
    .into_bytes();
    assert!(read(&whole).is_ok());
    for at in 0..whole.len() {
        assert!(read(&whole[..at]).is_err(), "cut at {at}");
        let (before, after) = whole.split_at(at);
        let _ = read(&[before, &after[1..]].concat());
        let _ = read(&[before, &after[..1], after].concat());
        for byte in 0..=u8::MAX {
            let _ = read(&[before, &[byte], &after[1..]].concat());
        }
    }
}

/// Bodies made to have the search start over as often as it can take a time that
/// grows with their length alone, where one that went back to where it started
/// would take the boundary's length times that, many minutes for these.
#[test]
fn no_body_takes_more_than_its_length() {
    const LENGTH: usize = 8 << 20;
    let dashes = "-".repeat(1 << 20);
    let ended = format!("{dashes}x");
    let started = Instant::now();
    for (boundary, filled) in [
        (ended.as_str(), "-".to_owned()),
        (dashes.as_str(), format!("{dashes}-x")),
        (ended.as_str(), format!("{dashes}y")),
        (dashes.as_str(), "--x".to_owned()),
        ("B", "--x".to_owned()),
    ] {
        let mut body = filled.repeat(LENGTH / filled.len());
        body.insert_str(0, &format!("\r\n--{boundary}\r\n{NAMED}\r\n\r\nx"));
        let _ = parse(body.as_bytes(), boundary);
    }
    // each line of a head, and each parameter of a line, is read once
    let _ = read(part(&"X: y\r\n".repeat(LENGTH / 6)).as_bytes());
    let _ = read(disposition(&"; x=y".repeat(LENGTH / 5)).as_bytes());
    let _ = read(disposition(&format!("; name=\"{}\"", "%".repeat(LENGTH))).as_bytes());
    assert!(started.elapsed() < Duration::from_mins(2));
}
