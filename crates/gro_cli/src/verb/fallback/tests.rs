use std::path::PathBuf;

use gro_runtime::resolver::InstalledPackage;
use gro_runtime::verb::closure::command_closure;
use gro_runtime::verb::table::BuiltinGrantsTable;

use std::ffi::{OsStr, OsString};
use std::path::Path;

use serde_json::Value;

use super::{
    BUILTIN_ROWS, BuiltinRow, DecidedBy, FallbackPolicy, FallbackReason, Policy, UnlistedTask,
    fallback_reasons, loader_args,
};
use crate::verb::tests::{has_fields, read_fixture, strings};

/// The Node args are `spawn_with_loader_args`'s, case by case.
#[test]
fn the_loader_args_are_node_s() {
    let fixture = read_fixture("loader_args.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert!(cases.len() > 1);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        assert!(
            has_fields(
                case,
                &[
                    "name",
                    "loader_path",
                    "invoke_path",
                    "argv",
                    "node_env",
                    "args"
                ]
            ),
            "{name}"
        );
        let node_env = case["node_env"].as_str().map(OsStr::new);
        let args = loader_args(
            Path::new(case["loader_path"].as_str().unwrap()),
            Path::new(case["invoke_path"].as_str().unwrap()),
            &strings(&case["argv"]),
            node_env,
        );
        let expected: Vec<OsString> = strings(&case["args"])
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(args, expected, "{name}");
        assert!(matches!(case["node_env"], Value::String(_) | Value::Null));
    }
}

/// `GRO_FALLBACK` takes `all` and `command`, and unset is `command`, the
/// strict mode, which is the default.
#[test]
fn the_fallback_policy_is_read_from_its_value() {
    assert_eq!(FallbackPolicy::read(None), Ok(FallbackPolicy::Command));
    assert_eq!(FallbackPolicy::default(), FallbackPolicy::Command);
    assert_eq!(
        FallbackPolicy::read(Some(OsStr::new("all"))),
        Ok(FallbackPolicy::All)
    );
    assert_eq!(
        FallbackPolicy::read(Some(OsStr::new("command"))),
        Ok(FallbackPolicy::Command)
    );
    let invalid = {
        use std::os::unix::ffi::OsStrExt as _;
        OsStr::from_bytes(b"comm\xffand")
    };
    assert_eq!(
        FallbackPolicy::read(Some(invalid)).unwrap_err().to_string(),
        "GRO_FALLBACK is \"comm\u{fffd}and\", and it takes all or command"
    );
}

/// The note names the installed version escaped, as the project wrote
/// it, and leaves out an empty one; in Gro's own checkout, it names the
/// checkout's own build.
#[test]
fn the_note_escapes_the_installed_version() {
    use gro_runtime::BINARY_NAME;
    use gro_runtime::resolver::InstalledPackage;

    use super::fallback_note;
    use crate::verb::prepass::{FallbackGro, VerbFallback};

    let note_on = |gro| {
        fallback_note(&VerbFallback {
            command: Some("dev".to_owned()),
            reasons: vec![FallbackReason::Install],
            gro,
        })
    };
    let note = |version: &str| {
        note_on(FallbackGro::Installed(InstalledPackage {
            root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
            version: Some(version.to_owned()),
        }))
    };
    assert_eq!(
        note_on(FallbackGro::Checkout(PathBuf::from("/p"))),
        format!(
            "note: {BINARY_NAME} dev runs on the Node gro in ./dist, this checkout's own \
             build, which confines nothing, because installing packages runs npm, which \
             reaches the network"
        )
    );
    let hostile = note("1.0.0\u{1b}[2J\r");
    assert!(
        hostile.contains("@fuzdev/gro 1.0.0\\u{1b}[2J\\u{d}, which confines nothing"),
        "{hostile}"
    );
    let empty = note("");
    assert!(
        empty.contains("node_modules/@fuzdev/gro, which confines nothing"),
        "{empty}"
    );
}

#[test]
fn every_builtin_has_its_row() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let names: Vec<&str> = BUILTIN_ROWS.iter().map(|&(name, _)| name).collect();
    assert!(names.is_sorted(), "the rows are sorted by name: {names:?}");
    assert_eq!(
        names,
        table
            .builtins
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    for &(name, row) in BUILTIN_ROWS {
        let declares_grants = table.builtins[name].is_some();
        match row {
            // a reason exactly where the table holds none
            BuiltinRow::Ungranted(why) => {
                assert!(!declares_grants && !why.is_empty(), "{name}");
            }
            BuiltinRow::Closure | BuiltinRow::Policy(_) => assert!(declares_grants, "{name}"),
        }
    }
}

/// The builtins a listed task may invoke are those that declare grants,
/// invoke no other builtin, and run on gro by their closure, so a
/// listed task's closure is theirs and runs on gro whatever it is.
#[test]
fn a_listed_task_invokes_the_builtins_that_invoke_none_and_run_on_gro() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let listable: Vec<&str> = BUILTIN_ROWS
        .iter()
        .filter(|&&(name, row)| {
            row == BuiltinRow::Closure
                && table.builtins[name]
                    .as_ref()
                    .is_some_and(|grants| grants.invokes.is_empty())
        })
        .map(|&(name, _)| name)
        .collect();
    assert_eq!(listable, gro_runtime::policy::LISTABLE);
}

/// Gro installed in the project at `version`, or with none.
fn gro(version: Option<&str>) -> InstalledPackage {
    InstalledPackage {
        root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
        version: version.map(str::to_owned),
    }
}

fn reasons(cli_args: &[&str], installed: Option<&InstalledPackage>) -> Vec<FallbackReason> {
    let table = BuiltinGrantsTable::carried().unwrap();
    let cli_args: Vec<String> = cli_args.iter().map(|&arg| arg.to_owned()).collect();
    fallback_reasons(&command_closure(&table, &cli_args), installed, "1.2.3")
}

#[test]
fn a_command_runs_on_node_for_its_closure_s_verdicts_and_the_policies() {
    assert_eq!(reasons(&["check"], None), []);
    assert_eq!(reasons(&["check"], Some(&gro(Some("1.2.3")))), []);
    assert_eq!(
        reasons(&["clean"], None),
        [FallbackReason::Policy(Policy::Clean)]
    );
    assert_eq!(
        reasons(&["sync", "--install"], None),
        [FallbackReason::Install]
    );
    assert_eq!(
        reasons(&["check", "--install", "--build"], None),
        [
            FallbackReason::Ungranted {
                builtin: "build".to_owned(),
                why: Some("it runs Vite's build with the project's plugins and adapter"),
            },
            FallbackReason::Install,
        ]
    );
    // a project task's is the pre-pass's, which reads the policy file
    assert_eq!(reasons(&["task", "src/a.task.ts"], None), []);
    // every reason is decided by the command line, and no strict mode refuses one
    for reason in reasons(&["release", "--install"], None)
        .into_iter()
        .chain(reasons(&["clean"], None))
        .chain([
            FallbackReason::ProjectTask(UnlistedTask::of("a.task.ts".to_owned())),
            FallbackReason::ProjectTask(UnlistedTask::of("node_modules/p/a.task.js".to_owned())),
            FallbackReason::ProjectTask(UnlistedTask::of("../a.task.ts".to_owned())),
        ])
    {
        assert_eq!(reason.decided_by(), DecidedBy::Command, "{reason}");
        assert!(!reason.is_refused_when_strict());
    }
}

#[test]
fn another_installed_gro_runs_decided_by_the_project_s_files() {
    let mismatch = |installed: Option<&str>| FallbackReason::VersionMismatch {
        installed: installed.map(str::to_owned),
        binary: "1.2.3".to_owned(),
    };
    for installed in [Some("1.2.2"), Some("1.2.3-next.1"), Some("v1.2.3"), None] {
        let reasons = reasons(&["check"], Some(&gro(installed)));
        assert_eq!(reasons, [mismatch(installed)]);
        assert_eq!(reasons[0].decided_by(), DecidedBy::ProjectFiles);
        assert!(reasons[0].is_refused_when_strict());
    }
    // first, beside the command's own
    assert_eq!(
        reasons(&["clean"], Some(&gro(Some("0.1.0")))),
        [
            mismatch(Some("0.1.0")),
            FallbackReason::Policy(Policy::Clean)
        ]
    );
}

#[test]
fn a_reason_prints_what_decided_it() {
    let mismatch = |installed: Option<&str>| {
        FallbackReason::VersionMismatch {
            installed: installed.map(str::to_owned),
            binary: "1.2.3".to_owned(),
        }
        .to_string()
    };
    assert_eq!(
        mismatch(Some("0.9.0\u{1b}[2J")),
        "the project installed @fuzdev/gro 0.9.0\\u{1b}[2J, and this is 1.2.3, so the \
         project's own runs"
    );
    assert_eq!(
        mismatch(None),
        "the project installed @fuzdev/gro with no version, and this is 1.2.3, so the \
         project's own runs"
    );
    // an empty version is none
    assert_eq!(mismatch(Some("")), mismatch(None));
    assert_eq!(
        reasons(&["dev"], None)[0].to_string(),
        "`dev` declares no grants: it serves and watches the project with Vite and its plugins"
    );
}

/// An unlisted task's reason says why the policy file doesn't list it,
/// with the hint to list it where it could, its path escaped.
#[test]
fn an_unlisted_task_s_reason_says_whether_the_policy_could_list_it() {
    let reason =
        |path: &str| FallbackReason::ProjectTask(UnlistedTask::of(path.to_owned())).to_string();
    assert_eq!(
        reason("src/routes/post.task.ts"),
        "gro.policy.json's tasks don't list src/routes/post.task.ts; gro runs a task listed \
         there, in the kernel box"
    );
    assert_eq!(
        reason("node_modules/@fuzdev/fuz_blog/dist/src/init.task.js"),
        "node_modules/@fuzdev/fuz_blog/dist/src/init.task.js is a package's task, which \
         gro.policy.json can't list"
    );
    for (path, shown) in [
        ("../a.task.ts", "../a.task.ts"),
        ("src/*.task.ts", "src/*.task.ts"),
        ("src/a\u{1b}[2J.task.ts", "src/a\\u{1b}[2J.task.ts"),
    ] {
        assert_eq!(
            reason(path),
            format!("gro.policy.json's tasks don't list {shown}"),
            "{path}"
        );
    }
    assert_eq!(
        UnlistedTask::of("src/a.task.ts".to_owned()),
        UnlistedTask::Listable("src/a.task.ts".to_owned())
    );
}
