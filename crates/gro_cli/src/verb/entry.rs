//! The entry gro generates for one run of a command: the module a
//! verb's run starts from, held in memory and never written to disk.
//!
//! It imports the host modules every verb run grants (`fs`, `env`, `spawn`,
//! `stdout`, `stderr`, `args`, and `exit` for `set_exit_code`), the
//! grant-free `cwd`, and Gro's `binary_main`, and makes one call, handing it
//! those, an `import_url` written here so a project module's `import()`
//! runs from the entry, whose origin is the project's, and the run's
//! [`BinaryMainPlan`], the values gro read or decided natively, as one JSON
//! value. It awaits the call at its top level, so a rejection of
//! `binary_main` fails the run.
//!
//! JSON is JavaScript: `serde_json` escapes `"`, `\`, and every control
//! character below U+0020, and U+2028 and U+2029 are allowed raw in a
//! string literal (ES2019), so no value can end its literal; and every
//! key is a field name of its own, none a map's, so no key is `__proto__`,
//! which a JS object literal, unlike `JSON.parse`, reads as the prototype.
//! The entry is an owned string, handed to V8 as UTF-8 and copied, unlike
//! the embedded modules, so a character outside ASCII is written as it is.
//!
//! `tests/fixtures/verb/main_entry.ts` holds its text for a fixed plan,
//! the binary's name written `{binary}` and a `format-ignore` line above
//! the plan, which `cargo xtask check-js`'s format check would otherwise
//! rewrite, and `cargo xtask check-js` typechecks it against Gro's types
//! (`js/tsconfig.json`), so a change to `BinaryMainDeps` or
//! `BinaryMainPlan` fails there until the plan follows.

use std::path::Path;

use serde::Serialize;

use super::prepass::ListedTask;

/// What gro hands `binary_main` as its `plan`, the twin of
/// `BinaryMainPlan` in `src/lib/binary_main.ts`, each field serialized
/// under its own name, a `None` as `null`.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct BinaryMainPlan<'a> {
    /// `HOME`, as gro read it.
    pub home: Option<&'a str>,
    /// `PUBLIC_LOG_LEVEL`, as gro read it, unparsed, which Gro's CLI parses.
    pub log_level: Option<&'a str>,
    /// gro's version.
    pub version: &'a str,
    /// The binary's name ([`gro_runtime::BINARY_NAME`]).
    pub cli_name: &'a str,
    /// The command line, its grant flags split off, as a message names it
    /// ([`super::prepass::command_line`]).
    pub command_line: String,
    /// The grant flags split off the command line, as written, in order
    /// ([`super::prepass::CommandStart::grant_flags`]): enforced natively
    /// before any module runs, so Gro's TS only names them, putting them
    /// back right after the command word in a refusal's hint, as the Node
    /// gro's does with those it split off itself.
    pub grant_flags: &'a [String],
    /// The command that runs it on the project's Node gro
    /// ([`super::prepass::NodeGro::command`]), none when the project has
    /// none.
    pub node_command: Option<String>,
    /// Where the run's box gives Vitest its module cache
    /// (`BoxPlan::vitest_module_cache`), none when it gives none or the
    /// path isn't UTF-8 ([`Self::with_vitest_module_cache`]), which leaves
    /// the cache off.
    pub vitest_module_cache: Option<&'a str>,
    /// Whether gro diffs the policy file before the entry runs
    /// ([`super::prepass::PolicyStep::Diff`]), so `gro check` says when no
    /// diff ran.
    pub diffs_policy: bool,
    /// The project task the policy file lists that the command runs.
    pub listed_task: Option<&'a ListedTask>,
}

impl<'a> BinaryMainPlan<'a> {
    /// The plan with `path` as its Vitest module cache, none when it's none
    /// or isn't UTF-8.
    #[must_use]
    pub fn with_vitest_module_cache(self, path: Option<&'a Path>) -> Self {
        Self {
            vitest_module_cache: path.and_then(Path::to_str),
            ..self
        }
    }
}

/// The entry's text, handing `binary_main` `plan`.
pub fn main_entry(plan: &BinaryMainPlan<'_>) -> String {
    #[expect(clippy::expect_used, reason = "the plan's fields always serialize")]
    let plan = serde_json::to_string(plan).expect("binary_main's plan serializes");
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
\tplan: {plan}
}});
"
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    use gro_runtime::BINARY_NAME;
    use serde_json::{Value, json};

    use super::{BinaryMainPlan, main_entry};
    use crate::verb::prepass::ListedTask;

    /// A plan with every value unset or empty.
    const EMPTY: BinaryMainPlan<'static> = BinaryMainPlan {
        home: None,
        log_level: None,
        version: "1.2.3",
        cli_name: BINARY_NAME,
        command_line: String::new(),
        grant_flags: &[],
        node_command: None,
        vitest_module_cache: None,
        diffs_policy: false,
        listed_task: None,
    };

    /// The plan the entry hands `binary_main`, parsed back.
    fn plan_of(entry: &str) -> Value {
        let (_, plan) = entry.split_once("\n\tplan: ").unwrap();
        let plan = plan.strip_suffix("\n});\n").unwrap();
        assert!(!plan.contains('\n'), "one line: {plan}");
        serde_json::from_str(plan).unwrap()
    }

    #[test]
    fn the_entry_is_the_fixture_check_js_typechecks() {
        let path = format!(
            "{}/tests/fixtures/verb/main_entry.ts",
            env!("CARGO_MANIFEST_DIR")
        );
        let fixture = std::fs::read_to_string(&path).unwrap();
        // the fixture's line that keeps the format check off the plan, which the entry has no need of
        let fixture = fixture
            .replacen("\t// format-ignore\n\tplan: ", "\tplan: ", 1)
            .replace("{binary}", BINARY_NAME);
        let listed_task = ListedTask {
            entry: "src/routes/post.task.ts".to_owned(),
            invokes: vec!["gen".to_owned(), "format".to_owned()],
        };
        let grant_flags = ["--allow-read=src".to_owned(), "-A".to_owned()];
        let entry = main_entry(&BinaryMainPlan {
            home: Some("/home/fixture"),
            log_level: Some("warn"),
            version: "0.0.0-fixture",
            cli_name: BINARY_NAME,
            command_line: format!("{BINARY_NAME} gen"),
            grant_flags: &grant_flags,
            node_command: Some("node_modules/.bin/gro gen src/lib/x.gen.ts".to_owned()),
            vitest_module_cache: Some(
                "/home/fixture/p/node_modules/.vite/vitest/boxed-module-cache",
            ),
            diffs_policy: false,
            listed_task: Some(&listed_task),
        });
        assert_eq!(entry, fixture, "{path} differs from the entry:\n{entry}");
    }

    /// An unset value is `null`, which `binary_main` reads as unset, and a
    /// set one is written as it was read, the empty string included.
    #[test]
    fn an_unset_value_is_null() {
        assert_eq!(
            plan_of(&main_entry(&EMPTY)),
            json!({
                "home": null,
                "log_level": null,
                "version": "1.2.3",
                "cli_name": BINARY_NAME,
                "command_line": "",
                "grant_flags": [],
                "node_command": null,
                "vitest_module_cache": null,
                "diffs_policy": false,
                "listed_task": null,
            })
        );
        let set = main_entry(&BinaryMainPlan {
            home: Some(""),
            log_level: Some("error"),
            diffs_policy: true,
            ..EMPTY
        });
        let plan = plan_of(&set);
        assert_eq!(plan["home"], json!(""));
        assert_eq!(plan["log_level"], json!("error"));
        assert_eq!(plan["diffs_policy"], json!(true));
    }

    /// No module cache, or one whose path isn't UTF-8, is `null`, which
    /// leaves the cache off, never a path Vitest would read differently.
    #[test]
    fn no_module_cache_is_null() {
        let not_utf8 = Path::new(OsStr::from_bytes(b"/p/\xff/boxed-module-cache"));
        for cache in [None, Some(not_utf8)] {
            let entry = main_entry(&EMPTY.with_vitest_module_cache(cache));
            assert_eq!(
                plan_of(&entry)["vitest_module_cache"],
                Value::Null,
                "{entry}"
            );
        }
        let entry =
            main_entry(&EMPTY.with_vitest_module_cache(Some(Path::new("/p/boxed-module-cache"))));
        assert_eq!(
            plan_of(&entry)["vitest_module_cache"],
            json!("/p/boxed-module-cache")
        );
    }

    /// Each value read from the environment or the command line comes back
    /// as it was, whatever it holds, the plan on its own line: a quote, a
    /// backslash, a line terminator, a control character, and text outside
    /// ASCII, U+2028 and U+2029 raw, as a JS string literal may hold them.
    #[test]
    fn every_value_comes_back_as_it_was() {
        let text = "it's \"a\" \\ b\n\r\u{2028}\u{2029}\u{e9}\u{1f600}\u{7f}\0\u{1b}";
        let listed_task = ListedTask {
            entry: text.to_owned(),
            invokes: vec![text.to_owned(), String::new()],
        };
        let grant_flags = [text.to_owned(), String::new()];
        let entry = main_entry(&BinaryMainPlan {
            home: Some(text),
            log_level: Some(text),
            version: text,
            cli_name: text,
            command_line: text.to_owned(),
            grant_flags: &grant_flags,
            node_command: Some(text.to_owned()),
            vitest_module_cache: Some(text),
            diffs_policy: false,
            listed_task: Some(&listed_task),
        });
        let plan = plan_of(&entry);
        for key in [
            "home",
            "log_level",
            "version",
            "cli_name",
            "command_line",
            "node_command",
            "vitest_module_cache",
        ] {
            assert_eq!(plan[key], json!(text), "{key}: {entry}");
        }
        assert_eq!(
            plan["listed_task"],
            json!({"entry": text, "invokes": [text, ""]})
        );
        assert_eq!(plan["grant_flags"], json!([text, ""]));
        assert!(entry.contains("\u{2028}\u{2029}\u{e9}"), "{entry}");
        assert_eq!(entry.lines().count(), main_entry(&EMPTY).lines().count());
    }
}
