//! The command lines of Gro's that gro answers natively, running no JS:
//! a bare `gro`, which lists Gro's builtins, and `gro -v`, which prints
//! Gro's version ([`NativeAnswer`]). Each prints the bytes Gro's CLI prints
//! on gro (`invoke_cli`'s branch for no task, `log_builtin_tasks`), colored
//! or plain as the CLI decides, by both output streams' color
//! ([`crate::color::colors`]): its logger's label and `fuz_util`'s `st`
//! styles when colored, nothing when not. The builtins and their summaries
//! are the grants table's (`gro_runtime::verb::table`), which the genfile
//! writes from the TS summaries. Every other spelling of either, like
//! `-vx`, `--v`, or `-v` with another argument, runs Gro's CLI as any
//! command does, and so do both under a `PUBLIC_LOG_LEVEL` that's set and
//! not empty, which Gro's CLI applies and checks.
//!
//! The verb's differential (`tests/verb_differential.rs`) holds both to what
//! the Node gro prints.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt::Write as _;

use gro_runtime::BINARY_NAME;

/// Gro's logger's label: `gro`, the logger's own name for the CLI, not the
/// binary's, so the label stays as Gro's CLI prints it whatever
/// [`BINARY_NAME`] is.
const LABEL: &str = "[gro]";

/// [`LABEL`] colored, as the logger colors it: gray brackets around a
/// magenta name.
const LABEL_COLORED: &str = "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m";

/// The SGR codes `fuz_util`'s `style_text_ansi` writes for the styles the
/// answers use, each closed by the default foreground.
const CYAN: &str = "\x1b[36m";
const GRAY: &str = "\x1b[90m";
const CLOSE: &str = "\x1b[39m";

/// How the answers style their text: by `fuz_util`'s `style_text_ansi`
/// when colored, unstyled when not, as Gro's CLI configures `st`.
#[derive(Clone, Copy)]
struct Style {
    colors: bool,
}

impl Style {
    const fn label(self) -> &'static str {
        if self.colors { LABEL_COLORED } else { LABEL }
    }

    /// `text` in `open`'s color, or as it is when uncolored.
    fn color(self, open: &str, text: &str) -> String {
        if self.colors {
            format!("{open}{text}{CLOSE}")
        } else {
            text.to_owned()
        }
    }
}

/// What gro prints in Gro's CLI's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAnswer {
    /// `gro` alone: the builtins with their summaries, and the usage.
    Listing,
    /// `gro -v`: Gro's version.
    Version,
}

impl NativeAnswer {
    /// The answer for `cli_args`, the args after the binary's own path as
    /// written: none, or `-v` alone. Any other command line, grant flags
    /// included, has none, and so does either under `log_level`,
    /// `PUBLIC_LOG_LEVEL`, set and non-empty, which Gro's CLI parses, and
    /// under which it may print nothing or refuse the value.
    pub fn of(cli_args: &[String], log_level: Option<&OsStr>) -> Option<Self> {
        if log_level.is_some_and(|level| !level.is_empty()) {
            return None;
        }
        match cli_args {
            [] => Some(Self::Listing),
            [only] if only == "-v" => Some(Self::Version),
            _ => None,
        }
    }

    /// Its text, the line printed without its last newline: the listing of
    /// `summaries`, each builtin's by name in their order, or `version`,
    /// Gro's, `[no version]` when it's empty, styled as Gro's CLI styles it
    /// when `colors`.
    pub fn text(self, summaries: &BTreeMap<String, String>, version: &str, colors: bool) -> String {
        let style = Style { colors };
        match self {
            Self::Version => {
                let version = if version.is_empty() {
                    "[no version]"
                } else {
                    version
                };
                format!(
                    "{} {}{}",
                    style.label(),
                    style.color(GRAY, "v"),
                    style.color(CYAN, version)
                )
            }
            Self::Listing => listing(summaries, style),
        }
    }
}

/// The builtins' listing: how many, then each name padded to the longest
/// beside its summary, then how to run a builtin, view its help, and run
/// and list project tasks.
fn listing(summaries: &BTreeMap<String, String>, style: Style) -> String {
    let width = summaries
        .keys()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
    let mut text = format!("{} \n\n{} builtin tasks:\n", style.label(), summaries.len());
    for (name, summary) in summaries {
        // writing to a `String` never fails
        let _ = write!(
            text,
            "\n{}  {summary}",
            style.color(CYAN, &format!("{name:<width$}"))
        );
    }
    // each heading, the padding after it, and what follows the binary's name
    let usage = [
        ("Run a builtin:", "        ", "[name]"),
        ("View its help:", "        ", "[name] --help"),
        ("Run a project task:", "   ", "task [path/to/file.task.ts]"),
        ("List project tasks:", "   ", "task [dir], defaults to src/"),
    ];
    text.push('\n');
    for (heading, padding, rest) in usage {
        let _ = write!(
            text,
            "\n{}{padding}{BINARY_NAME} {rest}",
            style.color(GRAY, heading)
        );
    }
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use gro_runtime::verb::table::BuiltinGrantsTable;

    use super::*;

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|&arg| arg.to_owned()).collect()
    }

    /// Only `gro` alone and `gro -v` alone are answered natively; every
    /// other spelling Gro's CLI reads as the listing or the version runs
    /// it.
    #[test]
    fn only_the_bare_listing_and_v_alone_are_answered() {
        assert_eq!(NativeAnswer::of(&[], None), Some(NativeAnswer::Listing));
        assert_eq!(
            NativeAnswer::of(&args(&["-v"]), None),
            Some(NativeAnswer::Version)
        );
        for cli_args in [
            &["-vx"][..],
            &["--v"],
            &["-v", "--foo"],
            &["--foo", "-v"],
            &["--foo"],
            &["--"],
            &["-v", "--"],
            &["-V"],
            &["--allow-read=."],
            &["--allow-read=.", "-v"],
            &["-v", "--allow-read=."],
            &["check"],
            &[""],
        ] {
            assert_eq!(
                NativeAnswer::of(&args(cli_args), None),
                None,
                "{cli_args:?}"
            );
        }
    }

    /// A `PUBLIC_LOG_LEVEL` that's set leaves both to Gro's CLI, which
    /// applies it or refuses it; an empty one, which it reads as unset,
    /// doesn't.
    #[test]
    fn a_log_level_that_is_set_leaves_both_to_gro_s_cli() {
        for level in ["info", "error", "bogus", " "] {
            let level = Some(OsStr::new(level));
            assert_eq!(NativeAnswer::of(&[], level), None, "{level:?}");
            assert_eq!(NativeAnswer::of(&args(&["-v"]), level), None, "{level:?}");
        }
        let empty = Some(OsStr::new(""));
        assert_eq!(NativeAnswer::of(&[], empty), Some(NativeAnswer::Listing));
        assert_eq!(
            NativeAnswer::of(&args(&["-v"]), empty),
            Some(NativeAnswer::Version)
        );
    }

    /// `-v` prints the logger's label and the version, plain, or colored
    /// as Gro's CLI colors them: the label gray and magenta, the `v` gray,
    /// and the version cyan.
    #[test]
    fn the_version_line_is_gro_s_cli_s() {
        assert_eq!(
            NativeAnswer::Version.text(&BTreeMap::new(), "1.2.3", false),
            "[gro] v1.2.3"
        );
        assert_eq!(
            NativeAnswer::Version.text(&BTreeMap::new(), "", false),
            "[gro] v[no version]"
        );
        assert_eq!(
            NativeAnswer::Version.text(&BTreeMap::new(), "1.2.3", true),
            "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m \x1b[90mv\x1b[39m\x1b[36m1.2.3\x1b[39m"
        );
    }

    /// The listing counts the builtins, pads each name to the longest, and
    /// ends with the usage, naming the binary.
    #[test]
    fn the_listing_is_gro_s_cli_s() {
        let summaries: BTreeMap<String, String> = [("ab", "first"), ("a", "second")]
            .into_iter()
            .map(|(name, summary)| (name.to_owned(), summary.to_owned()))
            .collect();
        assert_eq!(
            NativeAnswer::Listing.text(&summaries, "1.2.3", false),
            format!(
                "[gro] \n\n2 builtin tasks:\n\
                 \na   second\
                 \nab  first\
                 \n\nRun a builtin:        {BINARY_NAME} [name]\
                 \nView its help:        {BINARY_NAME} [name] --help\
                 \nRun a project task:   {BINARY_NAME} task [path/to/file.task.ts]\
                 \nList project tasks:   {BINARY_NAME} task [dir], defaults to src/\n"
            )
        );
    }

    /// Colored, the listing styles what Gro's CLI styles: the label, each
    /// name with its padding cyan, and each usage heading gray.
    #[test]
    fn the_colored_listing_is_gro_s_cli_s() {
        let summaries: BTreeMap<String, String> = [("ab", "first"), ("a", "second")]
            .into_iter()
            .map(|(name, summary)| (name.to_owned(), summary.to_owned()))
            .collect();
        assert_eq!(
            NativeAnswer::Listing.text(&summaries, "1.2.3", true),
            format!(
                "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m \n\n2 builtin tasks:\n\
                 \n\x1b[36ma \x1b[39m  second\
                 \n\x1b[36mab\x1b[39m  first\
                 \n\n\x1b[90mRun a builtin:\x1b[39m        {BINARY_NAME} [name]\
                 \n\x1b[90mView its help:\x1b[39m        {BINARY_NAME} [name] --help\
                 \n\x1b[90mRun a project task:\x1b[39m   {BINARY_NAME} task [path/to/file.task.ts]\
                 \n\x1b[90mList project tasks:\x1b[39m   {BINARY_NAME} task [dir], defaults to src/\n"
            )
        );
    }

    /// The carried table's listing names every builtin the table holds, in
    /// its order, each beside its summary.
    #[test]
    fn the_carried_listing_names_every_builtin() {
        let table = BuiltinGrantsTable::carried().unwrap();
        let text = NativeAnswer::Listing.text(&table.summaries, "1.2.3", false);
        assert!(
            text.contains(&format!("\n\n{} builtin tasks:\n", table.builtins.len())),
            "{text}"
        );
        assert!(
            text.contains("\ncheck      check that everything is ready to commit\n"),
            "{text}"
        );
        let names: Vec<&str> = text
            .lines()
            .skip(4)
            .take(table.builtins.len())
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        let expected: Vec<&str> = table.builtins.keys().map(String::as_str).collect();
        assert_eq!(names, expected, "{text}");
    }
}
