//! The verb's twins held to the fixtures Gro's TS writes
//! (`tests/fixtures/verb/`): the grant flags' split here, and the closure
//! of each command line it leaves, read from the carried table; and the
//! fake project the pre-pass's tests plan in (`Project`), shared with the
//! box's start's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gro_runtime::policy::parse::parse_policy;
use gro_runtime::policy::{Policy, PolicyError, PolicyFault};
use gro_runtime::resolver::{InstalledPackage, ProjectPackage, ResolveErrorKind};
use gro_runtime::verb::closure::{
    ClosureBuiltin, ClosureFallback, ClosureGrants, ClosureProgram, CommandClosure, TASK_VERB,
    command_closure,
};
use gro_runtime::verb::table::{AllKeyword, BuiltinGrantsTable, BuiltinProgramGrant, PassEnv};
use serde_json::Value;

use crate::verb::grant_flags::split_grant_flags;
use crate::verb::prepass::ProjectReads;

/// `gro`'s version in these tests, which no installed Gro's is unless
/// a test plants it.
pub const VERSION: &str = "1.2.3";

/// A project's files as a test gives them, which nothing reads from disk.
pub struct Project {
    /// The root's `package.json`.
    pub package: Result<Option<ProjectPackage>, ResolveErrorKind>,
    /// The installed Gro.
    pub installed: Result<Option<InstalledPackage>, ResolveErrorKind>,
    /// The policy file's text, none where there's no file.
    pub policy: Option<String>,
}

impl ProjectReads for Project {
    fn package(&self) -> Result<Option<ProjectPackage>, ResolveErrorKind> {
        self.package.clone()
    }

    fn installed_gro(&self) -> Result<Option<InstalledPackage>, ResolveErrorKind> {
        self.installed.clone()
    }

    fn policy(&self) -> Result<Policy, PolicyError> {
        self.policy
            .as_deref()
            .map_or_else(|| Ok(Policy::default()), parse_test_policy)
    }
}

/// The policy `text` holds, or its refusal, as a run reads one at the root.
pub fn parse_test_policy(text: &str) -> Result<Policy, PolicyError> {
    parse_policy(text.as_bytes()).map_err(|fault: PolicyFault| PolicyError {
        path: PathBuf::from("/p/gro.policy.json"),
        fault,
    })
}

/// Gro installed in the project at `version`.
pub fn gro_at(version: &str) -> InstalledPackage {
    InstalledPackage {
        root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
        version: Some(version.to_owned()),
    }
}

/// The fixture `name` of `tests/fixtures/verb/`.
pub fn read_fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/verb/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// A fixture's array of strings.
pub fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

/// Whether `value`'s fields are exactly `fields`, so a field the twin
/// doesn't read fails its test.
pub fn has_fields(value: &Value, fields: &[&str]) -> bool {
    let keys: BTreeSet<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys == fields.iter().copied().collect()
}

/// Walks every command line an enumerating fixture holds (its genfile's
/// `enumerated_fixture_helpers.ts`): each start of one in each space,
/// followed by each token, its args split by the spaces none of them holds,
/// each held by `hold` to its outcome. Every outcome is reached, and the
/// fixture enumerates something. Returns the starts walked.
pub fn walk_enumerated(
    fixture: &Value,
    mut hold: impl FnMut(&[String], &Value),
) -> Vec<Vec<String>> {
    let outcomes: BTreeMap<char, &Value> = fixture["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|outcome| {
            let mut key = outcome["key"].as_str().unwrap().chars();
            let first = key.next().unwrap();
            assert_eq!(key.next(), None);
            (first, outcome)
        })
        .collect();
    assert!(!outcomes.is_empty());
    let words = |text: &str| {
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let mut reached = BTreeSet::new();
    let mut starts = Vec::new();
    for space in fixture["enumerated"].as_array().unwrap() {
        assert!(has_fields(space, &["tokens", "after"]));
        let tokens = strings(&space["tokens"]);
        for (start, keys) in space["after"].as_object().unwrap() {
            let keys: Vec<char> = keys.as_str().unwrap().chars().collect();
            assert_eq!(keys.len(), tokens.len(), "{start}");
            let start = words(start);
            for (token, key) in tokens.iter().zip(keys) {
                hold(&[start.clone(), words(token)].concat(), outcomes[&key]);
                reached.insert(key);
            }
            starts.push(start);
        }
    }
    assert!(outcomes.keys().eq(&reached));
    starts
}

/// A fixture's program, its role and its grant's fields as the table holds
/// them.
fn program(value: &Value) -> ClosureProgram {
    let field = |name| value.get(name);
    let known = [
        "role", "name", "local", "pass_env", "omit_env", "env", "write",
    ];
    let unknown: Vec<&String> = value
        .as_object()
        .unwrap()
        .keys()
        .filter(|key| !known.contains(&key.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "a program's unknown fields: {unknown:?}"
    );
    ClosureProgram {
        role: value["role"].as_str().unwrap().to_owned(),
        grant: BuiltinProgramGrant {
            name: value["name"].as_str().unwrap().to_owned(),
            local: field("local").is_some_and(|local| local == &Value::Bool(true)),
            pass_env: field("pass_env").map(|pass_env| match pass_env {
                Value::String(all) if all == "all" => PassEnv::All(AllKeyword::All),
                names => PassEnv::Names(strings(names)),
            }),
            omit_env: field("omit_env").map(strings),
            env: field("env").map(|env| {
                env.as_object()
                    .unwrap()
                    .iter()
                    .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
                    .collect::<BTreeMap<_, _>>()
            }),
            write: field("write").map_or_else(Vec::new, |write| {
                serde_json::from_value(write.clone()).unwrap()
            }),
        },
    }
}

/// A fixture's closure, for a command line Node runs.
fn closure(case: &Value) -> CommandClosure {
    let set = |value: &Value| strings(value).into_iter().collect::<BTreeSet<_>>();
    let grants = &case["grants"];
    assert!(has_fields(
        grants,
        &[
            "env",
            "fs",
            "programs",
            "project_modules",
            "stderr",
            "stdout"
        ]
    ));
    assert!(has_fields(&grants["fs"], &["read", "write"]));
    let flag = |name: &str| grants[name].as_bool().unwrap();
    let builtins = case["builtins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|builtin| {
            assert!(has_fields(builtin, &["check", "name"]));
            ClosureBuiltin {
                name: builtin["name"].as_str().unwrap().to_owned(),
                check: builtin["check"].as_bool().unwrap(),
            }
        })
        .collect();
    let grants = ClosureGrants {
        read: set(&grants["fs"]["read"]),
        write: set(&grants["fs"]["write"]),
        env: set(&grants["env"]),
        programs: grants["programs"]
            .as_array()
            .unwrap()
            .iter()
            .map(program)
            .collect(),
        project_modules: flag("project_modules"),
        stdout: flag("stdout"),
        stderr: flag("stderr"),
    };
    let fallback = case["fallback"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fallback| match fallback["kind"].as_str().unwrap() {
            "ungranted" => {
                assert!(has_fields(fallback, &["kind", "builtin"]));
                ClosureFallback::Ungranted {
                    builtin: fallback["builtin"].as_str().unwrap().to_owned(),
                }
            }
            "install" => {
                assert!(has_fields(fallback, &["kind"]));
                ClosureFallback::Install
            }
            "project_task" => {
                assert!(has_fields(fallback, &["kind"]));
                ClosureFallback::ProjectTask
            }
            kind => panic!("an unknown fallback: {kind}"),
        })
        .collect();
    CommandClosure {
        builtins,
        grants,
        fallback,
        check_turned_off: set(&case["check_turned_off"]),
    }
}

/// The closure of `argv` held to what Node does with it, `case`, which holds
/// `labels` beside its outcome.
fn hold_closure(table: &BuiltinGrantsTable, argv: &[String], case: &Value, labels: &[&str]) {
    let fields = |fields: &[&str]| has_fields(case, &[labels, &["outcome"], fields].concat());
    let split = split_grant_flags(argv).unwrap();
    let actual = command_closure(table, &split.cli_args);
    let outcome = case["outcome"].as_str().unwrap();
    if outcome == "runs" {
        assert!(
            fields(&["builtins", "grants", "fallback", "check_turned_off"]),
            "{argv:?}"
        );
        assert_eq!(actual, closure(case), "{argv:?}");
        return;
    }
    // Node runs no builtin, and the closure is the command's as though its
    // args were valid
    let refused = case.get("refused").and_then(Value::as_str);
    match outcome {
        "help" => assert!(fields(&[]), "{argv:?}"),
        "refused" => assert!(fields(&["refused"]), "{argv:?}"),
        outcome => panic!("{argv:?}: an unknown outcome: {outcome}"),
    }
    // Node runs nothing, so no forwarded section writes and nothing is
    // refused for one
    assert!(actual.check_turned_off.is_empty(), "{argv:?}");
    let command = gro_runtime::verb::closure::command_word(&split.cli_args);
    let holds_command = actual
        .builtins
        .iter()
        .any(|builtin| Some(&builtin.name) == command.as_ref());
    match refused {
        None
        | Some("unread_flag_section" | "forwarded_args" | "forwarded_help" | "invalid_args") => {
            assert!(holds_command, "{argv:?}");
        }
        // a flag before a project task's path is refused by the Node gro the
        // task falls back to
        Some("task_args") if command.as_deref() == Some(TASK_VERB) => {
            assert!(actual.builtins.is_empty(), "{argv:?}");
            assert!(
                actual.fallback.is_empty()
                    || actual.fallback == [ClosureFallback::ProjectTask].into(),
                "{argv:?}"
            );
        }
        // the args the CLI refuses here replace the positionals, naming none
        Some("not_a_builtin" | "task_args") => {
            assert!(
                actual.builtins.is_empty() && actual.fallback.is_empty(),
                "{argv:?}"
            );
        }
        Some(refused) => panic!("{argv:?}: an unknown refusal: {refused}"),
    }
}

#[test]
fn the_closure_is_node_s() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let fixture = read_fixture("command_closure.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert!(cases.len() > 1);
    for case in cases {
        hold_closure(&table, &strings(&case["argv"]), case, &["name", "argv"]);
    }
}

/// Every command line the fixture enumerates: each start of one followed by
/// each token, its args split by the spaces none of them holds. Every
/// outcome is reached, and every builtin of the table starts a line.
#[test]
fn the_closure_of_each_enumerated_line_is_node_s() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let fixture = read_fixture("command_closure.json");
    let starts = walk_enumerated(&fixture, |argv, outcome| {
        hold_closure(&table, argv, outcome, &["key", "argv"]);
    });
    let commands: BTreeSet<&String> = starts.iter().filter_map(|start| start.first()).collect();
    for name in table.builtins.keys() {
        assert!(commands.contains(name), "{name}");
    }
}
