//! The command lines of Gro's that gro answers natively, running no JS:
//! a bare `gro`, which lists Gro's builtins, and `gro -v`, which prints
//! Gro's version ([`NativeAnswer`]). Each prints the bytes Gro's CLI prints
//! on gro (`invoke_cli`'s branch for no task, `log_builtin_tasks`), its
//! logger's label colored whatever the stream or `NO_COLOR`, as that
//! logger, with no `process` to read on gro, colors it, and the rest
//! plain, as `fuz_util`'s `st` is on gro, where nothing configures it. The
//! builtins and their summaries are the grants table's
//! (`gro_runtime::verb::table`), which the genfile writes from the TS
//! summaries. Every other spelling of either, like `-vx`, `--v`, or `-v`
//! with another argument, runs Gro's CLI as any command does.
//!
//! The verb's differential (`tests/verb_differential.rs`) holds both to what
//! the Node gro prints, its colors aside.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use gro_runtime::BINARY_NAME;

/// Gro's logger's label as it prints on gro: gray brackets around a
/// magenta `gro`, the logger's own name for the CLI, not the binary's,
/// so the label stays as Gro's CLI prints it whatever [`BINARY_NAME`] is.
const LABEL: &str = "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m";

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
    /// included, has none.
    pub fn of(cli_args: &[String]) -> Option<Self> {
        match cli_args {
            [] => Some(Self::Listing),
            [only] if only == "-v" => Some(Self::Version),
            _ => None,
        }
    }

    /// Its text, the line printed without its last newline: the listing of
    /// `summaries`, each builtin's by name in their order, or `version`,
    /// Gro's, `[no version]` when it's empty.
    pub fn text(self, summaries: &BTreeMap<String, String>, version: &str) -> String {
        match self {
            Self::Version => {
                let version = if version.is_empty() {
                    "[no version]"
                } else {
                    version
                };
                format!("{LABEL} v{version}")
            }
            Self::Listing => listing(summaries),
        }
    }
}

/// The builtins' listing: how many, then each name padded to the longest
/// beside its summary, then how to run a builtin, view its help, and run
/// and list project tasks.
fn listing(summaries: &BTreeMap<String, String>) -> String {
    let width = summaries
        .keys()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
    let mut text = format!("{LABEL} \n\n{} builtin tasks:\n", summaries.len());
    for (name, summary) in summaries {
        // writing to a `String` never fails
        let _ = write!(text, "\n{name:<width$}  {summary}");
    }
    let _ = write!(
        text,
        "\n\nRun a builtin:        {BINARY_NAME} [name]\
         \nView its help:        {BINARY_NAME} [name] --help\
         \nRun a project task:   {BINARY_NAME} task [path/to/file.task.ts]\
         \nList project tasks:   {BINARY_NAME} task [dir], defaults to src/\n"
    );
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
        assert_eq!(NativeAnswer::of(&[]), Some(NativeAnswer::Listing));
        assert_eq!(
            NativeAnswer::of(&args(&["-v"])),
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
            assert_eq!(NativeAnswer::of(&args(cli_args)), None, "{cli_args:?}");
        }
    }

    /// `-v` prints the logger's colored label and the version, the `v`
    /// and the version plain.
    #[test]
    fn the_version_line_is_gro_s_cli_s() {
        assert_eq!(
            NativeAnswer::Version.text(&BTreeMap::new(), "1.2.3"),
            "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m v1.2.3"
        );
        assert_eq!(
            NativeAnswer::Version.text(&BTreeMap::new(), ""),
            "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m v[no version]"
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
            NativeAnswer::Listing.text(&summaries, "1.2.3"),
            format!(
                "\x1b[90m[\x1b[39m\x1b[35mgro\x1b[39m\x1b[90m]\x1b[39m \n\n2 builtin tasks:\n\
                 \na   second\
                 \nab  first\
                 \n\nRun a builtin:        {BINARY_NAME} [name]\
                 \nView its help:        {BINARY_NAME} [name] --help\
                 \nRun a project task:   {BINARY_NAME} task [path/to/file.task.ts]\
                 \nList project tasks:   {BINARY_NAME} task [dir], defaults to src/\n"
            )
        );
    }

    /// The carried table's listing names every builtin the table holds, in
    /// its order, each beside its summary.
    #[test]
    fn the_carried_listing_names_every_builtin() {
        let table = BuiltinGrantsTable::carried().unwrap();
        let text = NativeAnswer::Listing.text(&table.summaries, "1.2.3");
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
