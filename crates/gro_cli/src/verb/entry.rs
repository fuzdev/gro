//! The entry gro generates for one run of a command: the module a
//! verb's run starts from, held in memory and never written to disk.
//!
//! It imports the host modules every verb run grants (`fs`, `env`, `spawn`,
//! `stdout`, `stderr`, `args`, and `exit` for `set_exit_code`), the
//! grant-free `cwd`, and Gro's `binary_main`, and makes one call, handing it
//! those, an `import_url` written here so a project module's `import()`
//! runs from the entry, whose origin is the project's, and the values
//! that follow. `HOME` and `PUBLIC_LOG_LEVEL`, as gro read them natively,
//! are each a string literal, or `undefined` when it's unset, the level
//! as it was set, which Gro's CLI parses. Gro's version, the binary's name, and the
//! command line as a refusal names it are each a string literal. The
//! command line's command on the project's Node gro, and where the run's
//! box gives Vitest its module cache, from the run's plan, are each a
//! string literal or `null`, whether gro diffs the policy file before the
//! entry runs, from the run's plan, is `true` or `false`, and the project
//! task the policy file lists, when the command runs one, is an object
//! literal of its entry's key and the builtins it lists, or `null`. The
//! command line and its command are spelled here as gro's own messages
//! spell them. It awaits the call at its top level, so a rejection of
//! `binary_main` fails the run.
//!
//! `tests/fixtures/verb/main_entry.ts` holds its text for a fixed `HOME`,
//! log level, version, command line, Node gro, module cache, and policy step, the
//! binary's name written `{binary}`, which `cargo xtask check-js` typechecks
//! against Gro's types (`js/tsconfig.json`), so a change to
//! `BinaryMainDeps` fails there until the text follows.

use std::fmt::Write as _;
use std::path::Path;

use gro_runtime::BINARY_NAME;

use super::prepass::{ListedTask, NodeGro, PolicyStep, command_line, command_of};

/// The variables gro read natively that the entry names, each as it was
/// read, `None` when it's unset.
#[derive(Debug, Clone, Copy, Default)]
pub struct EntryVars<'a> {
    /// `HOME`.
    pub home: Option<&'a str>,
    /// `PUBLIC_LOG_LEVEL`, unparsed, which Gro's CLI parses.
    pub log_level: Option<&'a str>,
}

/// The entry's text: `vars`, each `undefined` when it's unset,
/// `version`, gro's, the binary's name
/// ([`BINARY_NAME`]), the command line `cli_args`, its grant flags split
/// off, as a message names it ([`command_line`]), the command that runs it
/// on `node_gro` ([`NodeGro::command`]), `null` when the project has none,
/// and `vitest_module_cache`, where the run's box gives Vitest its module
/// cache (`BoxPlan::vitest_module_cache`), `null` when it gives none or the
/// path isn't UTF-8, which leaves the cache off, each written as a string
/// literal ([`js_string`]), `policy_step`, whether gro diffs the policy file
/// before the entry runs, `true` for [`PolicyStep::Diff`], so `gro check`
/// says when no diff ran, and `listed_task`, the project task the policy
/// file lists that the command runs, `null` for none. The two spellings are
/// gro's own, quoted and escaped ([`crate::print::shell_quote`]), so Gro's
/// code prints them as it's handed them and spells nothing itself.
pub fn main_entry(
    vars: EntryVars<'_>,
    version: &str,
    vitest_module_cache: Option<&Path>,
    node_gro: NodeGro,
    cli_args: &[String],
    policy_step: PolicyStep,
    listed_task: Option<&ListedTask>,
) -> String {
    let home = vars.home.map_or_else(|| "undefined".to_owned(), js_string);
    let log_level = vars
        .log_level
        .map_or_else(|| "undefined".to_owned(), js_string);
    let command_line = js_string(&command_line(command_of(cli_args).as_deref()));
    let node_command = node_gro
        .command(cli_args)
        .map_or_else(|| "null".to_owned(), |command| js_string(&command));
    let vitest_module_cache = vitest_module_cache
        .and_then(Path::to_str)
        .map_or_else(|| "null".to_owned(), js_string);
    let diffs_policy = match policy_step {
        PolicyStep::Diff => "true",
        PolicyStep::Skip => "false",
    };
    let listed_task = listed_task.map_or_else(
        || "null".to_owned(),
        |task| {
            let invokes: Vec<String> = task.invokes.iter().map(|name| js_string(name)).collect();
            format!(
                "{{ entry: {}, invokes: [{}] }}",
                js_string(&task.entry),
                invokes.join(", ")
            )
        },
    );
    format!(
        "import {{ fs }} from '@fuzdev/gro/fs.ts';
import {{ env }} from '@fuzdev/gro/env.ts';
import {{ spawn }} from '@fuzdev/gro/spawn.ts';
import {{ stdout }} from '@fuzdev/gro/stdout.ts';
import {{ stderr }} from '@fuzdev/gro/stderr.ts';
import {{ args }} from '@fuzdev/gro/args.ts';
import {{ cwd }} from '@fuzdev/gro/cwd.ts';
import {{ set_exit_code }} from '@fuzdev/gro/exit.ts';
import {{ binary_main }} from '@fuzdev/gro/binary_main.ts';

await binary_main({{
\targs,
\tfs,
\tenv,
\tspawn,
\tstdout,
\tstderr,
\tcwd,
\tset_exit_code,
\timport_url: (url) => import(url),
\thome: {home},
\tlog_level: {log_level},
\tversion: {version},
\tcli_name: {cli_name},
\tcommand_line: {command_line},
\tnode_command: {node_command},
\tvitest_module_cache: {vitest_module_cache},
\tdiffs_policy: {diffs_policy},
\tlisted_task: {listed_task}
}});
",
        version = js_string(version),
        cli_name = js_string(BINARY_NAME),
    )
}

/// `text` as a single-quoted JS string literal of ASCII alone: `\` and `'`
/// escaped, and every other character outside printable ASCII written as
/// `\u` and the four hex digits of each of its UTF-16 code units, so no
/// value read from the environment can end the literal or the line.
pub fn js_string(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('\'');
    for c in text.chars() {
        match c {
            '\\' => literal.push_str("\\\\"),
            '\'' => literal.push_str("\\'"),
            ' '..='~' => literal.push(c),
            _ => {
                let mut units = [0_u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    // writing to a `String` never fails
                    let _ = write!(literal, "\\u{unit:04x}");
                }
            }
        }
    }
    literal.push('\'');
    literal
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    use super::{BINARY_NAME, EntryVars, js_string, main_entry};
    use crate::verb::prepass::{ListedTask, NodeGro, PolicyStep};

    /// The fixture's `HOME`, log level, version, and module cache, which no machine's
    /// are, and its command line.
    const FIXTURE_HOME: &str = "/home/fixture";
    const FIXTURE_LOG_LEVEL: &str = "warn";
    const FIXTURE_VERSION: &str = "0.0.0-fixture";
    const FIXTURE_CACHE: &str = "/home/fixture/p/node_modules/.vite/vitest/boxed-module-cache";
    const FIXTURE_ARGS: [&str; 2] = ["gen", "src/lib/x.gen.ts"];

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|&arg| arg.to_owned()).collect()
    }

    #[test]
    fn the_entry_is_the_fixture_check_js_typechecks() {
        let path = format!(
            "{}/tests/fixtures/verb/main_entry.ts",
            env!("CARGO_MANIFEST_DIR")
        );
        let fixture = std::fs::read_to_string(&path)
            .unwrap()
            .replace("{binary}", BINARY_NAME);
        let entry = main_entry(
            EntryVars {
                home: Some(FIXTURE_HOME),
                log_level: Some(FIXTURE_LOG_LEVEL),
            },
            FIXTURE_VERSION,
            Some(Path::new(FIXTURE_CACHE)),
            NodeGro::Installed,
            &args(&FIXTURE_ARGS),
            PolicyStep::Skip,
            Some(&ListedTask {
                entry: "src/routes/post.task.ts".to_owned(),
                invokes: vec!["gen".to_owned(), "format".to_owned()],
            }),
        );
        assert_eq!(entry, fixture, "{path} differs from the entry:\n{entry}");
    }

    #[test]
    fn an_unset_home_is_undefined() {
        let entry = main_entry(
            EntryVars::default(),
            "1.2.3",
            None,
            NodeGro::Installed,
            &[],
            PolicyStep::Skip,
            None,
        );
        assert!(entry.contains("\thome: undefined,\n"), "{entry}");
        assert!(entry.contains("\tlog_level: undefined,\n"), "{entry}");
        assert!(entry.contains("\tversion: '1.2.3',\n"), "{entry}");
        assert!(
            entry.contains(&format!("\tcli_name: '{BINARY_NAME}',\n")),
            "{entry}"
        );
    }

    /// The log level is written as it was set, for Gro's CLI to parse, a
    /// value that's none escaped into one string literal.
    #[test]
    fn the_log_level_is_written_as_it_was_set() {
        for (level, literal) in [("error", "'error'"), ("", "''"), ("x'\n", "'x\\'\\u000a'")] {
            let entry = main_entry(
                EntryVars {
                    home: None,
                    log_level: Some(level),
                },
                "1.2.3",
                None,
                NodeGro::Installed,
                &[],
                PolicyStep::Skip,
                None,
            );
            assert!(
                entry.contains(&format!("\tlog_level: {literal},\n")),
                "{level:?}: {entry}"
            );
        }
    }

    /// No module cache, or one whose path isn't UTF-8, is `null`, which
    /// leaves the cache off, never a path Vitest would read differently.
    #[test]
    fn no_module_cache_is_null() {
        let not_utf8 = Path::new(OsStr::from_bytes(b"/p/\xff/boxed-module-cache"));
        for cache in [None, Some(not_utf8)] {
            let entry = main_entry(
                EntryVars::default(),
                "1.2.3",
                cache,
                NodeGro::Installed,
                &[],
                PolicyStep::Skip,
                None,
            );
            assert!(entry.contains("\tvitest_module_cache: null,\n"), "{entry}");
        }
    }

    /// The module cache's path is one literal on one line, however the
    /// project's path is spelled.
    #[test]
    fn the_module_cache_is_one_string_literal() {
        let cache = Path::new("/p/it's\n/boxed-module-cache");
        let entry = main_entry(
            EntryVars::default(),
            "1.2.3",
            Some(cache),
            NodeGro::Installed,
            &[],
            PolicyStep::Skip,
            None,
        );
        assert!(
            entry.contains("\tvitest_module_cache: '/p/it\\'s\\u000a/boxed-module-cache',\n"),
            "{entry}"
        );
    }

    /// The command a refusal names is the command line on the project's
    /// Node gro, `null` where the project has none.
    #[test]
    fn the_node_command_is_the_command_line_on_the_node_gro_or_null() {
        for (node_gro, literal) in [
            (
                NodeGro::Installed,
                "'node_modules/.bin/gro gen src/lib/x.gen.ts'",
            ),
            (NodeGro::Checkout, "'./dist/gro.js gen src/lib/x.gen.ts'"),
            (NodeGro::Absent, "null"),
        ] {
            let entry = main_entry(
                EntryVars::default(),
                "1.2.3",
                None,
                node_gro,
                &args(&FIXTURE_ARGS),
                PolicyStep::Skip,
                None,
            );
            assert!(
                entry.contains(&format!("\tcommand_line: '{BINARY_NAME} gen',\n")),
                "{entry}"
            );
            assert!(
                entry.contains(&format!("\tnode_command: {literal},\n")),
                "{entry}"
            );
        }
    }

    /// The command line is spelled as gro's own messages spell it:
    /// an arg that isn't plain single-quoted, its `'` written `'\''`, and a
    /// control character, in the command word or an arg, escaped, so none
    /// reaches the terminal; the listing is the binary's name alone.
    #[test]
    fn the_command_line_is_quoted_and_escaped_as_the_binary_spells_it() {
        let entry = main_entry(
            EntryVars::default(),
            "1.2.3",
            None,
            NodeGro::Installed,
            &args(&["g\u{7}en", "it's a\u{1b}b"]),
            PolicyStep::Skip,
            None,
        );
        let command_line = format!(r"'{BINARY_NAME} g\\u{{7}}en'");
        assert!(
            entry.contains(&format!("\tcommand_line: {command_line},\n")),
            "{entry}"
        );
        let node_command = r"'node_modules/.bin/gro \'g\\u{7}en\' \'it\'\\\'\'s a\\u{1b}b\''";
        assert!(
            entry.contains(&format!("\tnode_command: {node_command},\n")),
            "{entry}"
        );
        let listing = main_entry(
            EntryVars::default(),
            "1.2.3",
            None,
            NodeGro::Checkout,
            &[],
            PolicyStep::Skip,
            None,
        );
        assert!(
            listing.contains(&format!("\tcommand_line: '{BINARY_NAME}',\n")),
            "{listing}"
        );
        assert!(
            listing.contains("\tnode_command: './dist/gro.js',\n"),
            "{listing}"
        );
    }

    /// The listed task is `null` for none, and else its entry's key and the
    /// builtins it lists, each a string literal, on one line.
    #[test]
    fn the_listed_task_is_its_entry_or_null() {
        let entry = main_entry(
            EntryVars::default(),
            "1.2.3",
            None,
            NodeGro::Installed,
            &[],
            PolicyStep::Skip,
            None,
        );
        assert!(entry.contains("\tlisted_task: null\n});"), "{entry}");
        let listed = |invokes: &[&str]| {
            main_entry(
                EntryVars::default(),
                "1.2.3",
                None,
                NodeGro::Installed,
                &[],
                PolicyStep::Skip,
                Some(&ListedTask {
                    entry: "src/it's\n.task.ts".to_owned(),
                    invokes: invokes.iter().map(|&name| name.to_owned()).collect(),
                }),
            )
        };
        assert!(
            listed(&[]).contains(
                "\tlisted_task: { entry: 'src/it\\'s\\u000a.task.ts', invokes: [] }\n});"
            ),
            "{}",
            listed(&[])
        );
        assert!(
            listed(&["gen", "test"]).contains(
                "\tlisted_task: { entry: 'src/it\\'s\\u000a.task.ts', invokes: ['gen', 'test'] }\n});"
            ),
            "{}",
            listed(&["gen", "test"])
        );
    }

    /// Whether gro diffed the policy file is the run's plan's policy step,
    /// so `gro check` says when no diff ran rather than claim one.
    #[test]
    fn diffs_policy_is_the_policy_step() {
        for (policy_step, literal) in [(PolicyStep::Diff, "true"), (PolicyStep::Skip, "false")] {
            let entry = main_entry(
                EntryVars::default(),
                "1.2.3",
                None,
                NodeGro::Installed,
                &[],
                policy_step,
                None,
            );
            assert!(
                entry.contains(&format!("\tdiffs_policy: {literal},\n")),
                "{entry}"
            );
        }
    }

    /// A value read from the environment stays one literal on one line,
    /// whatever it holds.
    #[test]
    fn a_string_literal_escapes_what_could_end_it() {
        assert_eq!(js_string("a/b"), "'a/b'");
        assert_eq!(js_string("it's"), "'it\\'s'");
        assert_eq!(js_string("a\\'"), "'a\\\\\\''");
        assert_eq!(js_string("a\nb\r\u{2028}"), "'a\\u000ab\\u000d\\u2028'");
        assert_eq!(js_string("\u{e9}\u{1f600}"), "'\\u00e9\\ud83d\\ude00'");
        assert_eq!(js_string("\u{7f}\0"), "'\\u007f\\u0000'");
    }
}
