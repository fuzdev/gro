//! What a console message to a terminal keeps and what it has escaped.

use super::*;

/// What a terminal is sent for `text`.
fn sent(text: &str) -> String {
    escaped(text.as_bytes())
        .unwrap()
        .map_or_else(|| text.to_owned(), |sent| String::from_utf8(sent).unwrap())
}

/// What passes is written from the message's own bytes, never copied.
#[test]
fn text_breaks_tabs_and_styles_pass_uncopied() {
    for text in [
        "",
        "plain\ttext\n",
        "\x1b[mreset",
        "\x1b[31mred\x1b[39m",
        "\x1b[1;38;5;208mbold\x1b[0m",
        "\x1b[38:2::255:0:0mcolons\x1b[4:3mcurly",
        "\x1b[31m\x1b[1mnested\x1b[22m\x1b[39m",
        "\u{a0}\u{a9}\u{bf} caf\u{e9} \u{65e5}\u{672c}",
        // format characters and separators aren't controls
        "\u{200d}\u{202e}\u{2028}\u{feff}",
    ] {
        assert_eq!(escaped(text.as_bytes()), Ok(None), "{text:?}");
    }
}

/// Every C0 and C1 control and DEL but newline and tab is escaped, in the
/// form Rust's own `escape_unicode` writes, and no other character is.
#[test]
fn exactly_the_other_controls_are_escaped() {
    for c in (0..=0x2ff).filter_map(char::from_u32) {
        let expected = if c.is_control() && !matches!(c, '\n' | '\t') {
            c.escape_unicode().to_string()
        } else {
            c.to_string()
        };
        assert_eq!(sent(&format!("a{c}b")), format!("a{expected}b"), "{c:?}");
    }
}

#[test]
fn a_sequence_that_styles_nothing_is_escaped() {
    for (text, expected) in [
        ("\x1b]52;c;aGk=\x07", "\\u{1b}]52;c;aGk=\\u{7}"),
        ("\x1b]0;title\x1b\\", "\\u{1b}]0;title\\u{1b}\\"),
        ("\x1b[2J\x1b[1;1H", "\\u{1b}[2J\\u{1b}[1;1H"),
        ("\u{9b}31m", "\\u{9b}31m"),
        ("over\rwritten", "over\\u{d}written"),
        // private and intermediate bytes make another sequence of it
        ("\x1b[>4m", "\\u{1b}[>4m"),
        ("\x1b[?25m", "\\u{1b}[?25m"),
        ("\x1b[3 m", "\\u{1b}[3 m"),
    ] {
        assert_eq!(sent(text), expected, "{text:?}");
    }
}

/// A style cut short, by the message's end or by another sequence, has its
/// `ESC` escaped, and one after it is read from its own start.
#[test]
fn a_style_cut_short_is_escaped() {
    for (text, expected) in [
        ("\x1b", "\\u{1b}"),
        ("\x1b[", "\\u{1b}["),
        ("\x1b[31", "\\u{1b}[31"),
        ("\x1b[31;", "\\u{1b}[31;"),
        ("\x1b\x1b[31m", "\\u{1b}\x1b[31m"),
        ("\x1b[3\x1b[31mred", "\\u{1b}[3\x1b[31mred"),
        ("\x1b[\x1b]0;t\x07m", "\\u{1b}[\\u{1b}]0;t\\u{7}m"),
        ("\x1b[3\n1m", "\\u{1b}[3\n1m"),
    ] {
        assert_eq!(sent(text), expected, "{text:?}");
    }
}
