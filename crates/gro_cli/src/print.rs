//! Writes to stdout and stderr that never panic: std's `println!` and
//! `eprintln!` panic when their stream fails (a closed pipe, a full disk),
//! and give up part way on a full one something made non-blocking, which
//! these wait for ([`write_stdio`]), however long it stays full, as a write
//! to a blocking one does;
//! and the text the binary's messages share: escapes and quoting.

use std::borrow::Cow;
use std::fmt::Display;
use std::io::IsTerminal as _;
use std::sync::atomic::{AtomicBool, Ordering};

use gro_runtime::{STYLE_RESET, StdioStream, write_stdio};

use crate::cli::ALLOW_NET;

/// Linux's `EBADF`, what a write to a descriptor open only for reading fails
/// with.
const EBADF: i32 = 9;

/// Writes `line` and a newline to stdout.
///
/// A stdout open only for reading takes nothing and is no failure, as std's
/// own is none.
///
/// # Errors
///
/// Returns the write's failure, which the caller reports and exits by.
pub fn stdout_line(line: impl Display) -> std::io::Result<()> {
    match write_stdio(StdioStream::Stdout, format!("{line}\n").as_bytes()) {
        Err(error) if error.raw_os_error() == Some(EBADF) => Ok(()),
        written => written,
    }
}

/// Whether the next [`stderr_line`] starts with [`STYLE_RESET`].
static RESETS_STYLES: AtomicBool = AtomicBool::new(false);

/// Has the next [`stderr_line`] reset the terminal's styles first, where
/// stderr is one, so a style a run's console left on, like concealed text,
/// hides nothing printed as the run ends. With no line after it, nothing is
/// reset.
pub fn reset_styles_before_next_line() {
    RESETS_STYLES.store(std::io::stderr().is_terminal(), Ordering::Relaxed);
}

/// Writes `line` and a newline to stderr, after the reset
/// [`reset_styles_before_next_line`] asked for, ignoring a failure, which has
/// nowhere left to be reported.
pub fn stderr_line(line: impl Display) {
    let reset = if RESETS_STYLES.swap(false, Ordering::Relaxed) {
        STYLE_RESET
    } else {
        ""
    };
    let text = format!("{reset}{line}\n");
    drop(write_stdio(StdioStream::Stderr, text.as_bytes()));
}

/// `text` with each character [`is_escaped`] names written as its `\u{…}`
/// escape, so text a program chose, like a specifier, prints as one line
/// that can't move the cursor or erase what's shown.
pub fn escape_controls(text: &str) -> Cow<'_, str> {
    if !text.chars().any(is_escaped) {
        return Cow::Borrowed(text);
    }
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if is_escaped(c) {
            escaped.extend(c.escape_unicode());
        } else {
            escaped.push(c);
        }
    }
    Cow::Owned(escaped)
}

/// `argument`, a command-line argument a usage error names, as it's safe
/// to print: up to its first `=`, what follows marked cut with `…`, since
/// it can be a value (`--allow-env=TOKEN=…`), escaped
/// ([`escape_controls`]). One whose name starts with `--allow-net` is cut
/// where the name ends, `=` or not (`--allow-net:https://…`), since what
/// follows can be a URL with a credential in it.
pub fn echo_argument(argument: &str) -> String {
    elided_net_flag(argument).unwrap_or_else(|| match argument.split_once('=') {
        Some((head, _)) => format!("{}=…", escape_controls(head)),
        None => escape_controls(argument).into_owned(),
    })
}

/// `argument` for a printed command line: quoted for a shell
/// ([`shell_quote`]), but one whose name starts with `--allow-net` cut as
/// [`echo_argument`] cuts it, which leaves nothing to quote.
pub fn quote_argument(argument: &str) -> String {
    elided_net_flag(argument).unwrap_or_else(|| shell_quote(argument))
}

/// `argument` with what's after its name as `…`, when the name starts with
/// `--allow-net`, a misspelling like `--allow-nets` among them, and
/// anything follows it: an `=`, which is kept, or another character no
/// flag's name holds. The twin of `to_elided`
/// (`src/lib/internal/grant_flag_echo.ts`), held to it by
/// `tests/fixtures/verb/grant_flags.json`.
fn elided_net_flag(argument: &str) -> Option<String> {
    let rest = argument.strip_prefix(ALLOW_NET)?;
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))?;
    let (name, value) = argument.split_at(ALLOW_NET.len() + end);
    let equals = if value.starts_with('=') { "=" } else { "" };
    Some(format!("{name}{equals}…"))
}

/// `argument` as a POSIX shell and fish both read it back as one word, for a
/// command a message tells someone to run: as it is when it's not empty,
/// doesn't start with `=` or `%` (fish expands a bare `%self` to its PID),
/// and holds only letters, digits, and
/// `_ . / , : @ % + - =`, else in single quotes, each `'` in it written
/// `'\''` and each `\` written `'\\'`, outside the quotes, since fish
/// reads `\'` and `\\` inside them as escapes; then escaped
/// ([`escape_controls`]). An argument holding a character
/// [`escape_controls`] escapes prints that escape, which a shell reads back
/// as its literal text, not the character, so the character never reaches
/// the terminal.
pub fn shell_quote(argument: &str) -> String {
    let plain = !argument.is_empty()
        && !argument.starts_with(['=', '%'])
        && argument
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./,:@%+-=".contains(&byte));
    let quoted = if plain {
        argument.to_owned()
    } else {
        let mut quoted = String::from("'");
        for c in argument.chars() {
            match c {
                '\'' => quoted.push_str("'\\''"),
                '\\' => quoted.push_str("'\\\\'"),
                c => quoted.push(c),
            }
        }
        quoted.push('\'');
        quoted
    };
    escape_controls(&quoted).into_owned()
}

/// Whether [`escape_controls`] escapes `c`: a C0 or C1 control or DEL
/// (Unicode's `Cc`), the line or the paragraph separator (`Zl`, `Zp`), or a
/// format character (`Cf`: the soft hyphen, the zero-width characters, the
/// byte order mark, every `Bidi_Control` character, the tags, and the
/// rest).
///
/// The `Cf` ranges are Unicode 17.0's (`DerivedGeneralCategory.txt`, the
/// same since 15.0), kept by hand, since `std` doesn't know a character's
/// category: a format character a later version adds prints as it is until
/// it's listed here.
pub const fn is_escaped(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'
                | '\u{2029}'
                | '\u{ad}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{890}'..='\u{891}'
                | '\u{8e2}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{110bd}'
                | '\u{110cd}'
                | '\u{13430}'..='\u{1343f}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0001}'
                | '\u{e0020}'..='\u{e007f}'
        )
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{echo_argument, escape_controls, is_escaped, quote_argument, shell_quote};
    use crate::verb::tests::{has_fields, read_fixture};

    /// An argument a shell reads back whole prints as it is; any other is
    /// single-quoted, a `'` in it closed, escaped, and reopened, and a
    /// control character escaped: the rows of the one case list the TS twin
    /// (`src/lib/internal/shell_quote.ts`) is tested on too, so both runtimes
    /// print an argument one way.
    #[test]
    fn an_argument_is_quoted_as_a_shell_reads_it_back() {
        let cases: Vec<(String, String)> =
            serde_json::from_str(include_str!("../../../src/test/fixtures/shell_quote.json"))
                .unwrap();
        assert!(!cases.is_empty());
        for (argument, quoted) in &cases {
            assert_eq!(shell_quote(argument), *quoted, "{argument:?}");
        }
    }

    /// An argument a usage error names prints up to its first `=`, escaped,
    /// and whole, escaped, when it holds none.
    #[test]
    fn an_echoed_argument_stops_at_its_first_equals_sign() {
        assert_eq!(echo_argument("--x"), "--x");
        assert_eq!(echo_argument("--allow_env=TOKEN=hunter2"), "--allow_env=…");
        assert_eq!(echo_argument("-A=\u{1b}[2J"), "-A=…");
        assert_eq!(echo_argument("=v"), "=…");
        assert_eq!(echo_argument("-\u{1b}[2J\u{202e}"), "-\\u{1b}[2J\\u{202e}");
        assert_eq!(echo_argument("--\u{1b}x=\u{1b}secret"), "--\\u{1b}x=…");
        // only `--allow-net` is cut with no `=`
        assert_eq!(echo_argument("--allow-read:a"), "--allow-read:a");
        assert_eq!(echo_argument("--allow-ne:a"), "--allow-ne:a");
    }

    /// A flag whose name starts with `--allow-net` prints as Gro's
    /// `echo_grant_flag` and `quote_grant_flag` print it, alone and in a
    /// command line.
    #[test]
    fn a_net_flag_prints_as_gro_prints_it() {
        let fixture = read_fixture("grant_flags.json");
        let cases = fixture["net_echoes"].as_array().unwrap();
        assert!(cases.len() > 1);
        for case in cases {
            assert!(has_fields(case, &["flag", "echoed", "quoted"]), "{case}");
            let flag = case["flag"].as_str().unwrap();
            assert_eq!(echo_argument(flag), case["echoed"], "{flag:?}");
            assert_eq!(quote_argument(flag), case["quoted"], "{flag:?}");
        }
    }

    /// Controls, bidirectional formatting characters among the format
    /// characters, and the line and paragraph separators are escaped, and
    /// text with none is borrowed as it is.
    #[test]
    fn controls_and_bidi_formatting_are_escaped() {
        assert!(matches!(
            escape_controls("cannot import 'x\u{e9}'"),
            Cow::Borrowed(_)
        ));
        assert_eq!(
            escape_controls(
                "a\x1b[2K\r\n\t\u{7f}\u{9b}\u{61c}\u{200e}\u{200f}\u{202a}\u{202e}\u{2066}\u{2069}\u{e9}"
            ),
            "a\\u{1b}[2K\\u{d}\\u{a}\\u{9}\\u{7f}\\u{9b}\\u{61c}\\u{200e}\\u{200f}\\u{202a}\\u{202e}\\u{2066}\\u{2069}\u{e9}"
        );
    }

    /// Each end of each range of format characters (`Cf`) is escaped, and
    /// the characters beside it, which aren't format characters, aren't, so
    /// a range dropped or cut short fails, as one grown past its end does;
    /// and a separator is escaped where the space beside it isn't.
    #[test]
    fn every_format_character_and_separator_is_escaped() {
        // each range's ends, as Unicode lists them
        const FORMAT: [(u32, u32); 21] = [
            (0xad, 0xad),
            (0x600, 0x605),
            (0x61c, 0x61c),
            (0x6dd, 0x6dd),
            (0x70f, 0x70f),
            (0x890, 0x891),
            (0x8e2, 0x8e2),
            (0x180e, 0x180e),
            (0x200b, 0x200f),
            (0x202a, 0x202e),
            (0x2060, 0x2064),
            (0x2066, 0x206f),
            (0xfeff, 0xfeff),
            (0xfff9, 0xfffb),
            (0x110bd, 0x110bd),
            (0x110cd, 0x110cd),
            (0x13430, 0x1343f),
            (0x1bca0, 0x1bca3),
            (0x1d173, 0x1d17a),
            (0xe0001, 0xe0001),
            (0xe0020, 0xe007f),
        ];
        let char_of = |code: u32| char::from_u32(code).unwrap();
        let in_format = |code: u32| {
            FORMAT
                .iter()
                .any(|&(start, end)| (start..=end).contains(&code))
        };
        for (start, end) in FORMAT {
            for code in [start, end] {
                assert!(is_escaped(char_of(code)), "U+{code:04X}");
            }
            for code in [start - 1, end + 1] {
                // U+2029 sits before U+202A, and is a separator
                if !in_format(code) && code != 0x2029 {
                    assert!(!is_escaped(char_of(code)), "U+{code:04X}");
                }
            }
        }
        for c in ['\u{2028}', '\u{2029}'] {
            assert!(is_escaped(c), "{c:?}");
        }
        for c in ['\u{2027}', '\u{202f}', '\u{3000}', ' '] {
            assert!(!is_escaped(c), "{c:?}");
        }
        assert_eq!(
            escape_controls("a\u{2028}b\u{2029}c\u{200b}d\u{ad}e\u{feff}f\u{e0041}"),
            "a\\u{2028}b\\u{2029}c\\u{200b}d\\u{ad}e\\u{feff}f\\u{e0041}"
        );
    }
}
