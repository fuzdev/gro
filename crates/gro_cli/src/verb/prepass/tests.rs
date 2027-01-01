use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use gro_runtime::confine::tool_dirs::ToolDir;
use gro_runtime::resolver::{ProjectPackage, ResolveErrorKind};
use gro_runtime::verb::table::BuiltinGrantsTable;
use gro_runtime::{BINARY_NAME, EnvPattern, PassEnvGrant, ProgramGrant};

use super::{
    CommandStart, FallbackGro, ListedTask, NodeGro, PolicyStep, TableFault, VerbError,
    VerbFallback, VerbInputs, VerbPlan, binary_command_with, plan,
};
use crate::cli::run_flags::GrantListError;
use crate::cli::{FlagDirs, NamedGrant, RunGrant};
use crate::start::RunStart;
use crate::verb::fallback::{FallbackReason, UnlistedTask};
use crate::verb::grant_flags::GrantFlagsError;
use crate::verb::tests::{Project, VERSION, gro_at, parse_test_policy};

/// The project root the tests read, which nothing reads from disk.
const ROOT: &str = "/p";

/// The reason an unlisted task at `path` falls back.
fn unlisted(path: &str) -> FallbackReason {
    FallbackReason::ProjectTask(UnlistedTask::of(path.to_owned()))
}

/// A project's `package.json`, a type marker or not.
fn package(type_marker: bool) -> ProjectPackage {
    ProjectPackage {
        path: PathBuf::from("/p/package.json"),
        declared: BTreeSet::new(),
        type_marker,
        gro_checkout: false,
    }
}

/// A project with its own `package.json`, and Gro installed at `version`,
/// or none.
fn project(gro: Option<&str>) -> Project {
    Project {
        package: Ok(Some(package(false))),
        installed: Ok(gro.map(gro_at)),
        policy: None,
    }
}

/// What the process gave, beside the command line.
#[derive(Default, Clone, Copy)]
struct Env<'a> {
    fallback: Option<&'a str>,
    node_env: Option<&'a str>,
}

fn plan_with(
    cli_args: &[&str],
    env: Env<'_>,
    table: &BuiltinGrantsTable,
    project: &Project,
) -> Result<VerbPlan, VerbError> {
    let cli_args: Vec<String> = cli_args.iter().map(|&arg| arg.to_owned()).collect();
    let inputs = VerbInputs {
        cli_args: &cli_args,
        fallback: env.fallback.map(OsStr::new),
        node_env: env.node_env.map(OsStr::new),
        home: Some(OsStr::new("/home/u")),
        log_level: None,
        binary_version: VERSION,
        root: Path::new(ROOT),
    };
    plan(&inputs, table, project)
}

/// The plan of `cli_args` on the carried table, in a project that installs
/// gro's own Gro.
fn planned(cli_args: &[&str]) -> Result<VerbPlan, VerbError> {
    let table = BuiltinGrantsTable::carried().unwrap();
    plan_with(cli_args, Env::default(), &table, &project(Some(VERSION)))
}

fn run(cli_args: &[&str]) -> RunStart<CommandStart> {
    match planned(cli_args) {
        Ok(VerbPlan::Run(run)) => *run,
        other => panic!("{cli_args:?} runs on gro: {other:?}"),
    }
}

fn fallback(cli_args: &[&str]) -> VerbFallback {
    match planned(cli_args) {
        Ok(VerbPlan::Fallback(fallback)) => fallback,
        other => panic!("{cli_args:?} falls back: {other:?}"),
    }
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

fn dirs(read: &[&str], write: &[&str]) -> FlagDirs {
    FlagDirs {
        read: set(read),
        write: set(write),
        run_in: BTreeSet::new(),
        run_write: BTreeMap::new(),
    }
}

fn named(env: &[&str], run: &[&str]) -> RunGrant {
    RunGrant::Named(NamedGrant {
        env: set(env),
        temp: false,
        run: set(run),
        run_env: BTreeSet::new(),
        net: BTreeSet::new(),
    })
}

/// The table's policy of a `local` tool that passes the whole environment.
fn whole(env: &[(&str, &str)]) -> ProgramGrant {
    ProgramGrant::Table {
        pass_env: PassEnvGrant::All {
            omit_env: BTreeSet::new(),
        },
        env: env
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
    }
}

/// git's policy in `check`, with what the flags forward.
fn git(forwards: &[EnvPattern]) -> ProgramGrant {
    let mut patterns = BTreeSet::from([
        EnvPattern::Prefix("GIT_".to_owned()),
        EnvPattern::Exact("XDG_CONFIG_HOME".to_owned()),
        EnvPattern::Exact("SUDO_UID".to_owned()),
    ]);
    patterns.extend(forwards.iter().cloned());
    ProgramGrant::Table {
        pass_env: PassEnvGrant::Names(patterns.into_iter().collect()),
        env: BTreeMap::new(),
    }
}

/// A command's grants are its closure's: the listing reads the project,
/// `format --check` and `gen --check` without their writes, `gen` with
/// them, and `check` its whole closure's programs under the names Gro's TS
/// asks for them by, each by the table's policy, with no write.
#[test]
fn a_command_runs_with_its_closure_s_grants() {
    let listing = run(&[]);
    assert_eq!(listing.grant, named(&[], &[]));
    assert_eq!(listing.dirs, dirs(&["."], &[]));
    assert!(listing.front.programs.is_empty());
    assert_eq!(listing.cli_args, Vec::<String>::new());

    let format = run(&["format", "--check"]);
    assert_eq!(format.dirs, dirs(&["."], &[]));
    assert_eq!(format.grant, named(&[], &[]));
    assert_eq!(run(&["format"]).dirs, dirs(&["."], &["."]));

    let gen_check = run(&["gen", "--check"]);
    assert_eq!(gen_check.dirs, dirs(&["."], &[]));
    assert_eq!(
        gen_check.front.programs,
        BTreeMap::from([("node_modules/.bin/svelte-kit".to_owned(), whole(&[]))])
    );
    assert_eq!(run(&["gen"]).dirs, dirs(&["."], &["."]));

    let check = run(&["check"]);
    assert_eq!(check.dirs, dirs(&["."], &[]));
    // linting is opt-in, so a plain `check` holds no eslint
    let tools = [
        "node_modules/.bin/svelte-check",
        "node_modules/.bin/svelte-kit",
        "node_modules/.bin/tsc",
        "node_modules/.bin/vitest",
    ];
    let mut expected: BTreeMap<String, ProgramGrant> = tools
        .iter()
        .map(|&tool| (tool.to_owned(), whole(&[])))
        .collect();
    expected.insert(
        "node_modules/.bin/svelte-check".to_owned(),
        whole(&[("FORCE_COLOR", "1")]),
    );
    expected.insert("git".to_owned(), git(&[]));
    assert_eq!(check.front.programs, expected);
    let mut run_names = tools.to_vec();
    run_names.push("git");
    assert_eq!(check.grant, named(&["CI", "HOME"], &run_names));
    // each program writes the tool directories its table entry names, and
    // one that writes none is no tool of the box's
    let written = |run: &RunStart<CommandStart>| -> Vec<(String, String, Vec<&'static str>)> {
        run.front
            .tools
            .iter()
            .map(|(program, tool)| {
                let dirs = tool.tool_dirs.iter().map(ToolDir::path).collect();
                (program.clone(), tool.name.clone(), dirs)
            })
            .collect()
    };
    let kit = (
        "node_modules/.bin/svelte-kit".to_owned(),
        "svelte-kit".to_owned(),
        vec![
            ".svelte-kit",
            "node_modules/$app",
            "node_modules/.vite-temp",
        ],
    );
    let svelte_check = (
        "node_modules/.bin/svelte-check".to_owned(),
        "svelte-check".to_owned(),
        vec![
            ".svelte-kit/generated/build",
            ".svelte-kit/generated/dev",
            ".svelte-kit/types",
            "node_modules/.vite-temp",
        ],
    );
    let vitest = (
        "node_modules/.bin/vitest".to_owned(),
        "vitest".to_owned(),
        vec![
            ".svelte-kit/generated/dev",
            ".svelte-kit/types",
            "node_modules/.vite-temp",
            "node_modules/.vite/vitest",
        ],
    );
    assert_eq!(
        written(&check),
        [svelte_check.clone(), kit.clone(), vitest.clone()]
    );
    assert_eq!(written(&run(&["test"])), [kit.clone(), vitest]);
    assert_eq!(written(&run(&["typecheck"])), [svelte_check, kit.clone()]);
    assert_eq!(written(&run(&["lint"])), [kit]);
    assert_eq!(written(&run(&["format"])), []);
}

/// The flags join the closure's grants, a flag's program the table also
/// grants taking the table's policy, its forwards joining a list and adding
/// nothing to the whole environment; the run's args are the command line
/// without them; and `-A` runs unconfined.
#[test]
fn the_flags_join_the_closure_s_grants() {
    let check = run(&[
        "check",
        "--allow-env=X",
        "--allow-read=r",
        "--allow-write=w",
        "--allow-run=git,node_modules/.bin/vitest,cargo",
        "--allow-run-env=FOO,BAR_*",
        "--allow-temp",
        "--allow-net=a.test:81,localhost",
        "--no-lint",
    ]);
    assert_eq!(check.cli_args, ["check", "--no-lint"]);
    assert_eq!(check.dirs, dirs(&[".", "r"], &["w"]));
    let RunGrant::Named(NamedGrant {
        env,
        temp,
        run: run_names,
        run_env,
        net,
    }) = &check.grant
    else {
        panic!("confined");
    };
    assert_eq!(*env, set(&["CI", "HOME", "X"]));
    assert!(*temp);
    assert_eq!(*net, set(&["a.test:81", "localhost"]));
    assert!(
        run_names.contains("cargo")
            && run_names.contains("git")
            && run_names.contains("node_modules/.bin/tsc")
    );
    assert_eq!(
        *run_env,
        BTreeSet::from([
            EnvPattern::Exact("FOO".to_owned()),
            EnvPattern::Prefix("BAR_".to_owned())
        ])
    );
    assert_eq!(
        check.front.programs["git"],
        git(&[
            EnvPattern::Exact("FOO".to_owned()),
            EnvPattern::Prefix("BAR_".to_owned())
        ])
    );
    assert_eq!(check.front.programs["node_modules/.bin/vitest"], whole(&[]));
    // a program only a flag grants takes the flag's grant, as `gro run`'s
    assert!(!check.front.programs.contains_key("cargo"));
    // a listed program the flags don't name gets none of their forwards
    let other = run(&["check", "--allow-run=cargo", "--allow-run-env=FOO"]);
    assert_eq!(other.front.programs["git"], git(&[]));
    assert!(!other.front.programs.contains_key("cargo"));
    // a flag spelled otherwise than the table's name is a program of its own
    let test = run(&["test", "--allow-run=./node_modules/.bin/vitest"]);
    assert!(
        !test
            .front
            .programs
            .contains_key("./node_modules/.bin/vitest")
    );
    assert_eq!(test.front.programs["node_modules/.bin/vitest"], whole(&[]));

    assert_eq!(run(&["check", "-A"]).grant, RunGrant::All);
}

/// A flag's list is checked as `gro run` checks it, only when the command
/// runs on gro: a fallback hands the command line to the Node gro.
#[test]
fn a_flag_s_list_is_checked_for_a_run_alone() {
    assert!(matches!(
        planned(&["check", "--allow-read=,"]),
        Err(VerbError::GrantFlags(GrantFlagsError::List(
            GrantListError::Dir(..)
        )))
    ));
    assert_eq!(
        fallback(&["dev", "--allow-read=,"]).command.as_deref(),
        Some("dev")
    );
    // the flags' spelling is refused before anything else is read
    assert!(matches!(
        planned(&["dev", "--allow-temp=x"]),
        Err(VerbError::GrantFlags(GrantFlagsError::TakesNoValue { .. }))
    ));
}

/// A forwarded section turning off the check a `check` invoke runs with is
/// refused before anything runs, naming the command on the Node gro, its
/// grant flags split off; one the Node gro runs anyway falls back, and a
/// command's own section decides its own check.
#[test]
fn a_forwarded_section_turning_a_check_off_is_refused() {
    let refused = planned(&[
        "check",
        "--allow-env=X",
        "--",
        "gro",
        "gen",
        "--no-check",
        "--",
        "gro",
        "format",
        "--no-check",
    ])
    .unwrap_err();
    assert_eq!(refused.exit_code(), 2);
    assert_eq!(
        refused.to_string(),
        format!(
            "{BINARY_NAME} check runs format and gen in check mode, writing no source, and the \
             forwarded `-- gro format` and `-- gro gen` turn that check off, a write it never \
             grants: run {BINARY_NAME} format and {BINARY_NAME} gen for the writes, or \
             node_modules/.bin/gro check -- gro gen --no-check -- gro format --no-check on the \
             project's Node gro, unconfined"
        )
    );
    let one = planned(&["check", "--", "gro", "gen", "--no-check"]).unwrap_err();
    assert_eq!(
        one.to_string(),
        format!(
            "{BINARY_NAME} check runs gen in check mode, writing no source, and the forwarded `-- \
             gro gen` turns that check off, a write it never grants: run {BINARY_NAME} gen for \
             the writes, or node_modules/.bin/gro check -- gro gen --no-check on the project's \
             Node gro, unconfined"
        )
    );
    assert_eq!(
        fallback(&["check", "--build", "--", "gro", "gen", "--no-check"]).command,
        Some("check".to_owned())
    );
    assert!(
        run(&["gen", "--check", "--", "gro", "gen", "--no-check"])
            .front
            .writes_root
    );
    assert!(
        !run(&["check", "--", "gro", "gen", "--check"])
            .front
            .writes_root
    );
}

/// A command whose closure or policy leaves it to Node falls back, each
/// reason decided by the command line, and `task` with no task's path lists
/// on Node.
#[test]
fn a_command_falls_back_for_its_closure_and_its_policies() {
    let reasons = |cli_args: &[&str]| fallback(cli_args).reasons;
    assert_eq!(
        reasons(&["check", "--build"]),
        [FallbackReason::Ungranted {
            builtin: "build".to_owned(),
            why: Some("it runs Vite's build with the project's plugins and adapter"),
        }]
    );
    assert_eq!(reasons(&["sync", "--install"]), [FallbackReason::Install]);
    assert_eq!(
        reasons(&["task", "src/a.task.ts"]),
        [unlisted("src/a.task.ts")]
    );
    assert_eq!(reasons(&["task"]), [FallbackReason::TaskListing]);
    // the command word is the closure's, past a flag before it
    assert_eq!(reasons(&["--x=1", "task"]), [FallbackReason::TaskListing]);
    assert_eq!(fallback(&["--x=1", "dev"]).command.as_deref(), Some("dev"));
    assert_eq!(
        fallback(&["--x", "--y=1", "task", "a.task.ts"]).reasons,
        [unlisted("a.task.ts")]
    );
    assert_eq!(reasons(&["task", "--help"]), [FallbackReason::TaskListing]);
    let dev = fallback(&["dev"]);
    assert_eq!(dev.command.as_deref(), Some("dev"));
    assert_eq!(dev.gro, FallbackGro::Installed(gro_at(VERSION)));
    assert_eq!(
        FallbackReason::TaskListing.to_string(),
        "`task` lists the project's tasks by importing each, and their grants are in no table"
    );
}

/// A command line asking a builtin for its help alone, `--help` among its
/// direct args, that falls back only for reasons that don't change what
/// printing the help runs, a builtin with no grants, `clean`'s policy, or
/// an install, runs on gro under the CLI's row alone: it reads the
/// project, writes nothing, and starts no program, whatever the builtin's
/// own grants (`clean`'s write on the root). Every other shape keeps its
/// path: another installed Gro, `task`, a forwarded section, a `help`
/// turned off or given a value, and a builtin that runs on gro, with
/// its own closure.
#[test]
fn a_builtin_s_help_runs_under_the_cli_s_row() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let cli_row = |run: &RunStart<CommandStart>| {
        assert_eq!(run.grant, named(&[], &[]), "{:?}", run.cli_args);
        assert_eq!(run.dirs, dirs(&["."], &[]), "{:?}", run.cli_args);
        assert!(
            run.front.programs.is_empty() && run.front.tools.is_empty() && !run.front.writes_root
        );
    };
    for builtin in [
        "build",
        "changeset",
        "clean",
        "commit",
        "deploy",
        "dev",
        "publish",
        "reinstall",
        "release",
        "upgrade",
    ] {
        assert!(
            !fallback(&[builtin]).reasons.is_empty(),
            "{builtin} falls back"
        );
        let help = run(&[builtin, "--help"]);
        cli_row(&help);
        assert_eq!(help.cli_args, [builtin, "--help"]);
    }
    // `clean`'s own closure writes the root, which its help doesn't get
    let clean = gro_runtime::verb::closure::command_closure(&table, &["clean".to_owned()]);
    assert!(clean.grants.write.contains("."));
    // the help after other direct args, a later `--help` winning, and grant flags joining
    cli_row(&run(&["--x=1", "dev", "--nope", "--help"]));
    cli_row(&run(&["build", "--no-help", "--help"]));
    cli_row(&run(&["check", "--build", "--help"]));
    // an install acts only when the builtin runs, which its help doesn't
    for cli_args in [
        &["sync", "--install", "--help"][..],
        &["check", "--install", "--help"],
        &["check", "--install", "--build", "--help"],
    ] {
        assert!(
            fallback(&cli_args[..cli_args.len() - 1])
                .reasons
                .contains(&FallbackReason::Install),
            "{cli_args:?}"
        );
        cli_row(&run(cli_args));
    }
    let flagged = run(&["build", "--allow-read=/srv", "--help"]);
    assert_eq!(flagged.dirs, dirs(&[".", "/srv"], &[]));
    assert_eq!(flagged.front.grant_flags, ["--allow-read=/srv"]);
    // a fallback execs the line as written, its grant flags in place
    assert_eq!(
        flagged.front.written,
        ["build", "--allow-read=/srv", "--help"]
    );
    // in Gro's own checkout, which installs no Node gro
    let in_checkout = match plan_with(
        &["build", "--help"],
        Env::default(),
        &table,
        &checkout(None),
    ) {
        Ok(VerbPlan::Run(run)) => *run,
        other => panic!("help runs in the checkout: {other:?}"),
    };
    cli_row(&in_checkout);
    // every other shape keeps its path
    for cli_args in [
        &["build", "--help", "--no-help"][..],
        &["build", "--help=1"],
        &["build", "--help", "--"],
        &["build", "--help", "--", "gro", "build"],
        &["build", "--", "gro", "build", "--help"],
        &["sync", "--install", "--help", "--"],
        &["sync", "--install", "--help=1"],
        &["task", "--help"],
        &["task", "src/a.task.ts", "--help"],
    ] {
        fallback(cli_args);
    }
    let older = project(Some("1.2.2"));
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    let Ok(VerbPlan::Fallback(mismatch)) = plan_with(&["build", "--help"], all, &table, &older)
    else {
        panic!("another version falls back for help too");
    };
    assert_eq!(mismatch.reasons.len(), 2);
    assert!(matches!(
        plan_with(&["build", "--help"], Env::default(), &table, &project(None)),
        Ok(VerbPlan::Run(_))
    ));
    // a builtin that runs on gro keeps its own closure for its help
    assert_eq!(run(&["format", "--help"]).dirs, dirs(&["."], &["."]));
    assert!(!run(&["check", "--help"]).front.programs.is_empty());
}

/// Another installed Gro falls back under `GRO_FALLBACK=all`, decided by
/// the project's files, which the strict mode refuses, unset or
/// `GRO_FALLBACK=command`, and only those; a command with no Gro installed
/// to fall back to is refused.
#[test]
fn the_fallback_policy_refuses_what_the_project_s_files_decide() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let older = project(Some("1.2.2"));
    let unset = Env::default();
    let command = Env {
        fallback: Some("command"),
        ..Env::default()
    };
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    let Ok(VerbPlan::Fallback(mismatch)) = plan_with(&["check"], all, &table, &older) else {
        panic!("another version falls back");
    };
    assert_eq!(
        mismatch.reasons,
        [FallbackReason::VersionMismatch {
            installed: Some("1.2.2".to_owned()),
            binary: VERSION.to_owned(),
        }]
    );
    let refused = plan_with(&["check"], unset, &table, &older).unwrap_err();
    assert!(matches!(refused, VerbError::Strict { .. }), "{refused}");
    assert_eq!(refused.exit_code(), 2);
    assert_eq!(
        refused.to_string(),
        format!(
            "{BINARY_NAME} refuses running the project's Node gro, which its files pick, unless \
             GRO_FALLBACK=all: the project installed @fuzdev/gro 1.2.2, and this is 1.2.3, so the \
             project's own runs. Install @fuzdev/gro@1.2.3 to run this one, or run \
             node_modules/.bin/gro check for the project's, unconfined"
        )
    );
    let explicit = plan_with(&["check"], command, &table, &older).unwrap_err();
    assert_eq!(explicit.to_string(), refused.to_string());
    // the whole command line, its grant flags split off, each argument as a
    // shell reads it back, so a check never names a writing command
    let quoted = plan_with(
        &[
            "format",
            "--allow-read=.",
            "--check",
            "--",
            "a b",
            "it's",
            "",
            "x\u{1b}[2J",
        ],
        unset,
        &table,
        &older,
    )
    .unwrap_err();
    assert!(
        quoted.to_string().ends_with(
            "or run node_modules/.bin/gro format --check -- 'a b' 'it'\\''s' '' \
             'x\\u{1b}[2J' for the project's, unconfined"
        ),
        "{quoted}"
    );
    // a list typed after a space would print whole there, so its flag is refused first
    for cli_args in [
        &["typecheck", "--watch", "--allow-net", "https://u:pw@x/"][..],
        &[
            "task",
            "src/x.task.ts",
            "--allow-net",
            "https://u:pw@x/",
            "--",
            "a",
        ],
        &["run", "--x", "--allow-net", "https://u:pw@x/", "x.ts"],
        &["--x", "3", "run", "--allow-net", "https://u:pw@x/"],
    ] {
        let refused = plan_with(cli_args, unset, &table, &older).unwrap_err();
        assert!(matches!(refused, VerbError::GrantFlags(_)), "{refused}");
        assert_eq!(refused.exit_code(), 2);
        assert_eq!(
            refused.to_string(),
            "--allow-net takes a list after `=`, like --allow-net=example.com: --allow-net",
            "{cli_args:?}"
        );
    }
    // but not one forwarded, or a script's own
    for cli_args in [
        &["check", "--", "--allow-net", "a"][..],
        &["run", "x.ts", "--allow-net", "a"],
        &["--x=1", "run", "--y", "x.ts", "--allow-net", "a"],
        &["run", "--", "x.ts", "--allow-net", "a"],
    ] {
        let refused = plan_with(cli_args, unset, &table, &older).unwrap_err();
        assert!(matches!(refused, VerbError::Strict { .. }), "{refused}");
        assert!(
            refused
                .to_string()
                .contains("--allow-net a for the project's"),
            "{refused}"
        );
    }
    // and a fallback the policy takes names no command line, so the Node gro reads the flag
    assert!(matches!(
        plan_with(
            &["typecheck", "--watch", "--allow-net", "a"],
            all,
            &table,
            &older
        ),
        Ok(VerbPlan::Fallback(_))
    ));
    // a reason the project's files decide beside the command's is refused too
    for env in [unset, command] {
        assert!(matches!(
            plan_with(&["dev"], env, &table, &older),
            Err(VerbError::Strict { .. })
        ));
    }
    // the command's own reasons, and a run on gro, pass
    let current = project(Some(VERSION));
    for env in [unset, command, all] {
        assert!(matches!(
            plan_with(&["dev"], env, &table, &current),
            Ok(VerbPlan::Fallback(_))
        ));
        assert!(matches!(
            plan_with(&["check"], env, &table, &current),
            Ok(VerbPlan::Run(_))
        ));
    }
    // no Gro installed: gro runs what it can, and refuses a fallback
    let none = project(None);
    assert!(matches!(
        plan_with(&["check"], unset, &table, &none),
        Ok(VerbPlan::Run(_))
    ));
    let no_gro = plan_with(&["dev"], unset, &table, &none).unwrap_err();
    assert_eq!(
        no_gro.to_string(),
        format!(
            "{BINARY_NAME} dev runs on the Node gro, because `dev` declares no grants: it serves \
             and watches the project with Vite and its plugins, and this project installs none: \
             npm i -D @fuzdev/gro"
        )
    );
    assert_eq!(no_gro.exit_code(), 2);
}

/// `GRO_FALLBACK` is read first: any value but `all` and `command`, the
/// empty one included, is refused before the flags or the project.
#[test]
fn an_unknown_fallback_policy_is_refused_first() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let no_project = Project {
        package: Ok(None),
        installed: Ok(None),
        policy: None,
    };
    for value in ["", "none", "Command", "all ", "\u{1b}[2J"] {
        let env = Env {
            fallback: Some(value),
            ..Env::default()
        };
        let error = plan_with(&["check", "--allow-temp=x"], env, &table, &no_project).unwrap_err();
        assert!(matches!(error, VerbError::FallbackPolicy(_)), "{value:?}");
        assert_eq!(error.exit_code(), 2);
    }
    let env = Env {
        fallback: Some("\u{1b}[2J"),
        ..Env::default()
    };
    assert_eq!(
        plan_with(&[], env, &table, &no_project)
            .unwrap_err()
            .to_string(),
        "GRO_FALLBACK is \"\\u{1b}[2J\", and it takes all or command"
    );
}

/// The working directory is the project's root, and must hold a
/// `package.json` that isn't a type marker.
#[test]
fn the_root_holds_a_project_s_package_json() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let read = |package| {
        plan_with(
            &["check"],
            Env::default(),
            &table,
            &Project {
                package,
                installed: Ok(None),
                policy: None,
            },
        )
    };
    let none = read(Ok(None)).unwrap_err();
    assert!(matches!(none, VerbError::NoPackageJson { .. }));
    assert_eq!(
        none.to_string(),
        format!(
            "{BINARY_NAME} check runs the project at the working directory, and /p holds no \
             package.json"
        )
    );
    let no_project = Project {
        package: Ok(None),
        installed: Ok(None),
        policy: None,
    };
    let message = |cli_args: &[&str]| {
        plan_with(cli_args, Env::default(), &table, &no_project)
            .unwrap_err()
            .to_string()
    };
    // with no command word, a pointer to gro's own help
    assert_eq!(
        message(&[]),
        format!(
            "{BINARY_NAME} runs the project at the working directory, and /p holds no \
             package.json; {BINARY_NAME} --help lists its own commands"
        )
    );
    assert_eq!(
        message(&["--x=1", "check"]),
        format!(
            "{BINARY_NAME} check runs the project at the working directory, and /p holds no \
             package.json"
        )
    );
    assert!(message(&["src/a.task.ts"]).ends_with("own commands"));
    let marker = read(Ok(Some(package(true)))).unwrap_err();
    assert!(matches!(marker, VerbError::TypeMarker { .. }));
    assert_eq!(marker.exit_code(), 2);
    let unreadable = read(Err(ResolveErrorKind::InvalidPackageName)).unwrap_err();
    assert!(matches!(unreadable, VerbError::Project { .. }));
    assert!(matches!(
        read(Ok(Some(package(false)))),
        Ok(VerbPlan::Run(_))
    ));
}

/// The `development` condition is matched unless `NODE_ENV` is
/// `production`, and the run holds gro's version and `HOME` the
/// entry names.
#[test]
fn the_run_s_condition_and_entry() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let current = project(Some(VERSION));
    let development = |node_env| {
        let env = Env {
            node_env,
            ..Env::default()
        };
        match plan_with(&["check"], env, &table, &current) {
            Ok(VerbPlan::Run(run)) => run.development,
            other => panic!("{other:?}"),
        }
    };
    assert!(development(None));
    assert!(development(Some("development")));
    assert!(development(Some("Production")));
    assert!(!development(Some("production")));
    let run = run(&["check"]);
    assert_eq!(run.front.home.as_deref(), Some("/home/u"));
    assert_eq!(run.front.version, "1.2.3");
}

/// A table the TS would refuse, or that grants one program two ways in a
/// closure, is refused: Gro's drift, not the command line's.
#[test]
fn a_table_that_grants_a_program_two_ways_is_refused() {
    let table = |programs_a: &str, programs_b: &str| {
        BuiltinGrantsTable::parse(&format!(
            r#"{{"description": "", "cli": {{}}, "builtins": {{
                "a": {{"programs": {programs_a}, "invokes": {{"b": {{}}}}}},
                "b": {{"programs": {programs_b}}}
            }}, "args": {{"a": null, "b": null}}, "summaries": {{"a": "", "b": ""}}}}"#
        ))
        .unwrap()
    };
    let refused =
        |table: &BuiltinGrantsTable| match plan_with(&["a"], Env::default(), table, &project(None))
        {
            Err(VerbError::Table { program, fault }) => (program, fault),
            other => panic!("{other:?}"),
        };
    let two = table(
        r#"{"git_cli": {"name": "git", "pass_env": ["GIT_*"]}}"#,
        r#"{"git_cli": {"name": "git", "pass_env": "all"}}"#,
    );
    assert_eq!(refused(&two), ("git".to_owned(), TableFault::TwoPolicies));
    // or with two sets of tool directories
    let two_writes = table(
        r#"{"x_cli": {"name": "x", "local": true, "write": [".svelte-kit"]}}"#,
        r#"{"x_cli": {"name": "x", "local": true, "write": [".svelte-kit/types"]}}"#,
    );
    assert_eq!(
        refused(&two_writes),
        ("node_modules/.bin/x".to_owned(), TableFault::TwoPolicies)
    );
    // two roles naming one program alike are one grant
    let alike = table(
        r#"{"a_cli": {"name": "x", "local": true, "pass_env": "all"}}"#,
        r#"{"b_cli": {"name": "x", "local": true, "pass_env": "all"}}"#,
    );
    let Ok(VerbPlan::Run(run)) = plan_with(&["a"], Env::default(), &alike, &project(None)) else {
        panic!("alike grants run");
    };
    assert_eq!(
        run.front.programs,
        BTreeMap::from([("node_modules/.bin/x".to_owned(), whole(&[]))])
    );
    let omit = table(
        r#"{"x_cli": {"name": "x", "pass_env": ["A"], "omit_env": ["B"]}}"#,
        "{}",
    );
    assert_eq!(refused(&omit), ("x".to_owned(), TableFault::OmitBesideList));
    let pattern = table(r#"{"x_cli": {"name": "x", "pass_env": ["*"]}}"#, "{}");
    assert_eq!(
        refused(&pattern),
        ("x".to_owned(), TableFault::Pattern("*".to_owned()))
    );
    let error = plan_with(&["a"], Env::default(), &two, &project(None)).unwrap_err();
    assert_eq!(error.exit_code(), 1);
    // an `'all'` with an omit_env passes it whole but those names, and a
    // grant with no pass_env forwards what the flags forward when they name
    // it too
    let omitting = table(
        r#"{"z_cli": {"name": "z", "pass_env": "all", "omit_env": ["NODE_ENV"]}, "y_cli": {"name": "y"}}"#,
        "{}",
    );
    let cli_args = ["a", "--allow-run=y,z", "--allow-run-env=Z"];
    let Ok(VerbPlan::Run(run)) = plan_with(&cli_args, Env::default(), &omitting, &project(None))
    else {
        panic!("runs");
    };
    assert_eq!(
        run.front.programs["z"],
        ProgramGrant::Table {
            pass_env: PassEnvGrant::All {
                omit_env: set(&["NODE_ENV"]),
            },
            env: BTreeMap::new(),
        }
    );
    assert_eq!(
        run.front.programs["y"],
        ProgramGrant::Table {
            pass_env: PassEnvGrant::Names(vec![EnvPattern::Exact("Z".to_owned())]),
            env: BTreeMap::new(),
        }
    );
    let cli_args = ["a", "--allow-run=other", "--allow-run-env=Z"];
    let Ok(VerbPlan::Run(run)) = plan_with(&cli_args, Env::default(), &omitting, &project(None))
    else {
        panic!("runs");
    };
    assert_eq!(
        run.front.programs["y"],
        ProgramGrant::Table {
            pass_env: PassEnvGrant::Names(Vec::new()),
            env: BTreeMap::new(),
        }
    );
}

/// `--allow-run-write=` names a program the run grants: a tool of the
/// command's closure as it's called or by its name in the run, a program
/// the closure grants by its bare name, or one `--allow-run=` grants; each
/// resolved to the name the run grants it as, and checked for a run alone.
#[test]
fn a_run_write_flag_names_a_program_the_run_grants() {
    let resolved = |cli_args: &[&str]| run(cli_args).run_writes;
    let map = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|&(named, key)| (named.to_owned(), key.to_owned()))
            .collect()
    };
    assert_eq!(resolved(&["test"]), BTreeMap::new());
    assert_eq!(
        resolved(&["test", "--allow-run-write=vitest:src", "--", "-u"]),
        map(&[("vitest", "node_modules/.bin/vitest")])
    );
    assert_eq!(
        resolved(&[
            "check",
            "--allow-run-write=node_modules/.bin/vitest:src",
            "--allow-run-write=git:.git",
            "--allow-run-write=svelte-kit:out",
        ]),
        map(&[
            ("git", "git"),
            ("node_modules/.bin/vitest", "node_modules/.bin/vitest"),
            ("svelte-kit", "node_modules/.bin/svelte-kit"),
        ])
    );
    // one granted by a flag, and the same program under both, by its name
    assert_eq!(
        resolved(&[
            "test",
            "--allow-run=cargo",
            "--allow-run-write=cargo:target"
        ]),
        map(&[("cargo", "cargo")])
    );
    assert_eq!(
        resolved(&["check", "--allow-run=git", "--allow-run-write=git:.git"]),
        map(&[("git", "git")])
    );
    // the directories stay as written, the realm granted none of them
    let test = run(&["test", "--allow-run-write=vitest:src,out"]);
    assert_eq!(
        test.flag_dirs.run_write,
        BTreeMap::from([("vitest".to_owned(), set(&["out", "src"]))])
    );
    assert!(test.dirs.write.is_empty());
    assert_eq!(test.dirs.read, set(&["."]));
}

/// A program the command may start by no name, and a plain name both the
/// project's own tool and an `--allow-run=` grant have, are refused for a
/// run, exit 2, before anything runs, naming what the command may start.
#[test]
fn a_run_write_flag_naming_no_one_program_is_refused() {
    let refused = |cli_args: &[&str]| {
        let error = planned(cli_args).unwrap_err();
        assert_eq!(error.exit_code(), 2, "{error}");
        error.to_string()
    };
    let bin = BINARY_NAME;
    assert_eq!(
        refused(&["test", "--allow-run-write=vitests:src"]),
        format!(
            "--allow-run-write=… names vitests, and {bin} test may start no program by that name: \
             it may start svelte-kit and vitest"
        )
    );
    // the closure as the command line leaves it: no vitest without its step
    assert_eq!(
        refused(&["check", "--allow-run-write=vitest:src", "--no-test"]),
        format!(
            "--allow-run-write=… names vitest, and {bin} check may start no program by that name: \
             it may start git, svelte-check, svelte-kit, and tsc"
        )
    );
    assert_eq!(
        refused(&["format", "--allow-run-write=x\u{1b}:src"]),
        format!("--allow-run-write=… names x\\u{{1b}}, and {bin} format may start no program")
    );
    assert_eq!(
        refused(&["format", "--allow-run=git", "--allow-run-write=x:src"]),
        format!(
            "--allow-run-write=… names x, and {bin} format may start no program by that name: it \
             may start git"
        )
    );
    // a name and a key the closure doesn't hold as written
    assert!(refused(&["test", "--allow-run-write=.bin/vitest:src"]).contains("names .bin/vitest"));
    assert_eq!(
        refused(&["test", "--allow-run=vitest", "--allow-run-write=vitest:src"]),
        "--allow-run-write=… could name the project's own vitest or the vitest --allow-run= \
         grants: write node_modules/.bin/vitest for the project's own; the other takes no \
         directory while both are granted"
    );
    // the key names the project's own beside the flag's grant
    assert_eq!(
        run(&[
            "test",
            "--allow-run=vitest",
            "--allow-run-write=node_modules/.bin/vitest:src"
        ])
        .run_writes,
        BTreeMap::from([(
            "node_modules/.bin/vitest".to_owned(),
            "node_modules/.bin/vitest".to_owned()
        )])
    );
    // a fallback passes the flag as written, unread
    assert!(matches!(
        planned(&["dev", "--allow-run-write=nothing:src"]),
        Ok(VerbPlan::Fallback(_))
    ));
}

/// `--allow-run-env=` on a command whose flags grant no program is refused
/// once the closure is known, exit 2, as `gro run`'s split refuses it, a
/// program the closure alone grants included, which the flag forwards
/// nothing to; a program `--allow-run=` or `--allow-run-in=` grants lets it
/// through, and a fallback passes it as written.
#[test]
fn a_run_env_flag_with_no_program_granted_is_refused() {
    let bin = BINARY_NAME;
    for command in ["gen", "format", "check"] {
        let error = planned(&[command, "--allow-run-env=X"]).unwrap_err();
        assert!(
            matches!(&error, VerbError::RunEnvNoProgram { command: Some(word) } if word == command),
            "{error}"
        );
        assert_eq!(error.exit_code(), 2, "{error}");
        assert_eq!(
            error.to_string(),
            format!(
                "--allow-run-env passes variables to the programs --allow-run or --allow-run-in \
                 grants, and `{bin} {command}` was given neither"
            )
        );
    }
    assert!(planned(&["gen", "--allow-run-env=X", "--allow-run=git"]).is_ok());
    assert!(planned(&["gen", "--allow-run-env=X", "--allow-run-in=d"]).is_ok());
    assert!(planned(&["gen", "--allow-env=X"]).is_ok());
    assert!(planned(&["check", "--allow-run-env=X", "--allow-run=git"]).is_ok());
    assert!(matches!(
        planned(&["dev", "--allow-run-env=X"]),
        Ok(VerbPlan::Fallback(_))
    ));
}

/// A command line with flags added names the whole command on gro,
/// the added flags after its own grant flags and before its args, each
/// other argument quoted as a shell reads it back; with no command word
/// there's none.
#[test]
fn a_command_with_flags_added_puts_them_after_its_grant_flags() {
    let run = run(&["test", "--allow-env=A", "a b", "--", "x"]);
    assert_eq!(run.front.grant_flags, ["--allow-env=A"]);
    let added = ["'--allow-run-write=vitest:/t'".to_owned()];
    assert_eq!(
        binary_command_with(&run.cli_args, &run.front.grant_flags, &added),
        Some(format!(
            "{BINARY_NAME} test --allow-env=A '--allow-run-write=vitest:/t' 'a b' -- x"
        ))
    );
    for cli_args in [&[][..], &["--help".to_owned()][..]] {
        assert_eq!(
            binary_command_with(cli_args, &[], &added),
            None,
            "{cli_args:?}"
        );
    }
}

/// Gro's own checkout, its `package.json` naming Gro's package, with Gro
/// installed at `version`, or none.
fn checkout(gro: Option<&str>) -> Project {
    Project {
        package: Ok(Some(ProjectPackage {
            gro_checkout: true,
            ..package(false)
        })),
        installed: Ok(gro.map(gro_at)),
        policy: None,
    }
}

/// Each message naming the project's Node gro names the one it has: the
/// Gro it installed, Gro's own checkout's CLI, or none, saying so; and the
/// run carries which, with whether the project is Gro's checkout.
#[test]
fn a_message_names_the_project_s_node_gro() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let refused = |cli_args: &[&str], project: &Project| {
        plan_with(cli_args, Env::default(), &table, project).unwrap_err()
    };
    let installed = project(Some(VERSION));
    let absent = project(None);
    let gro = checkout(None);
    // `-A` before the command word, once the project is read
    let all = |project: &Project| {
        let error = refused(&["-A", "--allow-read=.", "check", "a b"], project);
        assert!(
            matches!(error, VerbError::AllBeforeCommand { .. }),
            "{error}"
        );
        assert_eq!(error.exit_code(), 2);
        error.to_string()
    };
    let lift = format!(
        "-A comes before the command, and {BINARY_NAME} runs each command of Gro's in a kernel box, \
         which -A can't lift"
    );
    assert_eq!(
        all(&installed),
        format!(
            "{lift}: the project's Node gro is the unconfined spelling (node_modules/.bin/gro \
             check 'a b')"
        )
    );
    assert_eq!(
        all(&checkout(Some(VERSION))),
        format!(
            "{lift}: the project's Node gro is the unconfined spelling (node_modules/.bin/gro \
             check 'a b')"
        )
    );
    assert_eq!(
        all(&gro),
        format!(
            "{lift}: the project's Node gro is the unconfined spelling (./dist/src/gro.js check 'a \
             b')"
        )
    );
    assert_eq!(
        all(&absent),
        format!(
            "{lift}: the Node gro is the unconfined spelling, and this project installs none: npm \
             i -D @fuzdev/gro"
        )
    );
    // an `--allow-net` list the command line holds prints elided, short of a `--`
    assert_eq!(
        refused(
            &[
                "-A",
                "check",
                "--allow-net=https://u:pw@x/",
                "--watch",
                "--",
                "--allow-net=b"
            ],
            &installed
        )
        .to_string(),
        format!(
            "{lift}: the project's Node gro is the unconfined spelling (node_modules/.bin/gro \
             check --allow-net=… --watch -- --allow-net=b)"
        )
    );
    // and one after a space would print whole, so the flag is refused first, wherever it is
    for cli_args in [
        &["-A", "check", "--allow-net", "https://u:pw@x/"][..],
        &["-A", "check", "--watch", "--allow-net", "https://u:pw@x/"],
    ] {
        assert_eq!(
            refused(cli_args, &installed).to_string(),
            "--allow-net takes a list after `=`, like --allow-net=example.com: --allow-net",
            "{cli_args:?}"
        );
    }
    assert!(matches!(
        refused(&["-A", "check", "--", "--allow-net", "x"], &installed),
        VerbError::AllBeforeCommand { .. }
    ));
    // a project that can't be read is refused as any command's is
    let no_project = Project {
        package: Ok(None),
        installed: Ok(None),
        policy: None,
    };
    assert_eq!(
        refused(&["-A", "check"], &no_project).to_string(),
        format!(
            "{BINARY_NAME} check runs the project at the working directory, and /p holds no \
             package.json"
        )
    );
    // `run` takes `-A` after its word, which a flag's place says
    assert!(matches!(
        refused(&["-A", "run", "x.ts"], &absent),
        VerbError::GrantFlags(GrantFlagsError::BeforeCommand { .. })
    ));
    // a forwarded section turning a check off
    let check_off = |project: &Project| {
        refused(&["check", "--", "gro", "gen", "--no-check"], project).to_string()
    };
    let head = format!(
        "{BINARY_NAME} check runs gen in check mode, writing no source, and the forwarded `-- gro \
         gen` turns that check off, a write it never grants: run {BINARY_NAME} gen for the writes"
    );
    assert_eq!(
        check_off(&installed),
        format!(
            "{head}, or node_modules/.bin/gro check -- gro gen --no-check on the project's Node \
             gro, unconfined"
        )
    );
    assert_eq!(
        check_off(&gro),
        format!(
            "{head}, or ./dist/src/gro.js check -- gro gen --no-check on the project's Node gro, \
             unconfined"
        )
    );
    assert_eq!(
        check_off(&absent),
        format!(
            "{head}; the Node gro runs it unconfined, and this project installs none: \
             npm i -D @fuzdev/gro"
        )
    );
    // that names no misplaced flag: no builtin's `Args` hold one, so nothing is forwarded to a
    // builtin, and the run goes on for Gro's CLI to refuse the flag in
    for project in [&installed, &gro, &absent] {
        let cli_args = [
            "check",
            "--no-lint",
            "--allow-net",
            "a",
            "--",
            "gro",
            "gen",
            "--no-check",
        ];
        assert!(matches!(
            plan_with(&cli_args, Env::default(), &table, project),
            Ok(VerbPlan::Run(_))
        ));
    }
    // one forwarded beside it is no grant flag
    assert!(matches!(
        refused(
            &[
                "check",
                "--",
                "gro",
                "gen",
                "--no-check",
                "--",
                "--allow-net",
                "x"
            ],
            &installed
        ),
        VerbError::CheckTurnedOff { .. }
    ));
    // a fallback with no installed Gro to run
    let none = refused(&["task", "src/a.task.ts"], &absent);
    assert!(matches!(none, VerbError::NoNodeGro { .. }), "{none}");
    assert_eq!(
        none.to_string(),
        format!(
            "{BINARY_NAME} task runs on the Node gro, because gro.policy.json's tasks don't list \
             src/a.task.ts; gro runs a task listed there, in the kernel box, and this project \
             installs none: npm i -D @fuzdev/gro"
        )
    );
    assert!(matches!(
        plan_with(&["task"], Env::default(), &table, &checkout(Some(VERSION))),
        Ok(VerbPlan::Fallback(_))
    ));
    // the run carries the project's
    let run_in = |project: &Project| match plan_with(&["check"], Env::default(), &table, project) {
        Ok(VerbPlan::Run(run)) => (run.front.node_gro(), run.front.gro_checkout),
        other => panic!("{other:?}"),
    };
    assert_eq!(run_in(&installed), (NodeGro::Installed, false));
    assert_eq!(run_in(&checkout(Some(VERSION))), (NodeGro::Installed, true));
    assert_eq!(run_in(&gro), (NodeGro::Checkout, true));
    assert_eq!(run_in(&absent), (NodeGro::Absent, false));
}

/// A name that's no builtin is refused as one where the project installs no
/// Gro, its controls escaped, while one that installed a Gro, whose version
/// may have it, and Gro's checkout leave it to Gro's CLI.
#[test]
fn a_name_that_is_no_builtin_is_refused_with_no_gro_installed() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let planned =
        |cli_args: &[&str], project: &Project| plan_with(cli_args, Env::default(), &table, project);
    let absent = project(None);
    let error = planned(&["nope\u{1b}", "--help"], &absent).unwrap_err();
    assert!(matches!(error, VerbError::NoBuiltin { .. }), "{error}");
    assert_eq!(error.exit_code(), 1);
    assert_eq!(
        error.to_string(),
        format!(
            "no builtin `nope\\u{{1b}}`; the builtins are {}. A project's task runs by its path, \
             like `{BINARY_NAME} task src/lib/foo.task.ts`, once gro.policy.json lists it or the \
             project installs @fuzdev/gro",
            table
                .builtins
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )
    );
    // ahead of the policy file, and after `-A` before the word
    let broken_policy = Project {
        policy: Some("nope".to_owned()),
        ..project(None)
    };
    assert!(matches!(
        planned(&["nope"], &broken_policy),
        Err(VerbError::NoBuiltin { .. })
    ));
    assert!(matches!(
        planned(&["-A", "nope"], &absent),
        Err(VerbError::AllBeforeCommand { .. })
    ));
    for args in [&["check"][..], &["--v"], &["src/nope"], &[""]] {
        assert!(planned(args, &absent).is_ok(), "{args:?}");
    }
    for project in [project(Some(VERSION)), checkout(None)] {
        assert!(matches!(planned(&["nope"], &project), Ok(VerbPlan::Run(_))));
    }
}

/// In Gro's own checkout, which installs no Gro, a fallback runs the
/// checkout's own build, rooted at the project's root, whatever the
/// checkout's `dist/` holds, which the exec checks; under
/// the strict mode, the default, too, since the command line decides it,
/// and no version reason applies. A Gro the checkout installed runs first, its
/// version still checked; any other project with none is refused.
#[test]
fn a_fallback_in_gro_s_own_checkout_runs_its_build() {
    let table = BuiltinGrantsTable::carried().unwrap();
    let fallback_in = |cli_args: &[&str], env: Env<'_>, project: &Project| match plan_with(
        cli_args, env, &table, project,
    ) {
        Ok(VerbPlan::Fallback(fallback)) => fallback,
        other => panic!("{cli_args:?} falls back: {other:?}"),
    };
    let strict = Env {
        fallback: Some("command"),
        ..Env::default()
    };
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    let own = FallbackGro::Checkout(PathBuf::from(ROOT));
    assert_eq!(own.dist(), Path::new("/p/dist/src"));
    for env in [Env::default(), strict, all] {
        for (cli_args, reasons) in [
            (
                &["task", "src/a.task.ts"][..],
                vec![unlisted("src/a.task.ts")],
            ),
            (&["task"], vec![FallbackReason::TaskListing]),
            (&["publish"], fallback(&["publish"]).reasons),
            (&["dev", "--x"], fallback(&["dev"]).reasons),
        ] {
            assert_eq!(
                fallback_in(cli_args, env, &checkout(None)),
                VerbFallback {
                    command: super::command_of(
                        &cli_args
                            .iter()
                            .map(|&arg| arg.to_owned())
                            .collect::<Vec<_>>()
                    ),
                    reasons,
                    gro: own.clone(),
                },
                "{cli_args:?}"
            );
        }
    }
    // a command with no reason still runs on gro
    assert!(matches!(
        plan_with(&["check"], strict, &table, &checkout(None)),
        Ok(VerbPlan::Run(_))
    ));
    // the Gro it installed runs first, and its version is still the project's files'
    let installed = fallback_in(&["dev"], Env::default(), &checkout(Some(VERSION)));
    assert_eq!(installed.gro, FallbackGro::Installed(gro_at(VERSION)));
    assert_eq!(
        installed.gro.dist(),
        Path::new("/p/node_modules/@fuzdev/gro/dist/src")
    );
    assert!(matches!(
        plan_with(&["dev"], strict, &table, &checkout(Some("0.0.1"))),
        Err(VerbError::Strict { .. })
    ));
    // a project with none, not the checkout, is refused
    let none = plan_with(&["dev"], strict, &table, &project(None)).unwrap_err();
    assert!(matches!(none, VerbError::NoNodeGro { .. }), "{none}");
    assert_eq!(none.exit_code(), 2);
}

/// The policy file the task tests read, listing a task that invokes `gen`,
/// one that invokes none, and one that invokes `test`.
const TASKS_POLICY: &str = r#"{"tasks": {
    "src/routes/post.task.ts": {"invokes": {"gen": {}}},
    "src/read.task.ts": {},
    "src/t.task.ts": {"invokes": {"test": {}}}
}}"#;

/// A project with `policy` and gro's own Gro installed, or another
/// version.
fn with_policy(policy: &'static str, gro: &str) -> Project {
    Project {
        policy: Some(policy.to_owned()),
        ..project(Some(gro))
    }
}

fn planned_in(cli_args: &[&str], env: Env<'_>, project: &Project) -> Result<VerbPlan, VerbError> {
    let table = BuiltinGrantsTable::carried().unwrap();
    plan_with(cli_args, env, &table, project)
}

fn listed(entry: &str, invokes: &[&str]) -> ListedTask {
    ListedTask {
        entry: entry.to_owned(),
        invokes: invokes.iter().map(|&name| name.to_owned()).collect(),
    }
}

/// A task the policy file lists runs on gro under the CLI's row and the
/// grants of the builtins its entry lists, writes included, as the command
/// of each would get them, whatever spelling of its path names it; the run
/// carries the file and the task.
#[test]
fn a_listed_task_runs_on_gro_under_its_entry_s_closure() {
    let project = with_policy(TASKS_POLICY, VERSION);
    let gen_run = run(&["gen"]);
    for path in [
        "src/routes/post.task.ts",
        "./src/routes/post.task.ts",
        "src/x/../routes//post.task.ts",
        "/p/src/routes/post.task.ts",
        "../p/src/routes/post.task.ts",
    ] {
        let Ok(VerbPlan::Run(run)) = planned_in(&["task", path, "Title"], Env::default(), &project)
        else {
            panic!("{path} runs on gro");
        };
        assert_eq!(
            run.front.listed_task,
            Some(listed("src/routes/post.task.ts", &["gen"])),
            "{path}"
        );
        assert_eq!(run.dirs, gen_run.dirs, "{path}");
        assert_eq!(run.grant, gen_run.grant, "{path}");
        assert_eq!(run.front.programs, gen_run.front.programs, "{path}");
        assert!(run.front.writes_root, "{path}");
        assert_eq!(run.cli_args, ["task", path, "Title"]);
        assert_eq!(
            run.policy_file,
            parse_test_policy(TASKS_POLICY).unwrap(),
            "{path}"
        );
    }
    // `{}` invokes nothing: the CLI's row, the project read-only
    let Ok(VerbPlan::Run(read)) =
        planned_in(&["task", "src/read.task.ts"], Env::default(), &project)
    else {
        panic!("a listed task runs on gro");
    };
    assert_eq!(
        read.front.listed_task,
        Some(listed("src/read.task.ts", &[]))
    );
    assert_eq!(read.dirs, dirs(&["."], &[]));
    assert!(!read.front.writes_root && read.front.programs.is_empty());
    // the grant flags join it, as any command's
    let Ok(VerbPlan::Run(flagged)) = planned_in(
        &["task", "--allow-write=src/routes", "src/read.task.ts"],
        Env::default(),
        &project,
    ) else {
        panic!("a listed task runs on gro");
    };
    assert_eq!(flagged.dirs, dirs(&["."], &["src/routes"]));
    // `test`'s whole closure, its programs included
    let Ok(VerbPlan::Run(tests)) = planned_in(&["task", "src/t.task.ts"], Env::default(), &project)
    else {
        panic!("a listed task runs on gro");
    };
    assert_eq!(tests.front.programs, run(&["test"]).front.programs);
    // every other command runs with no listed task, the file carried
    let Ok(VerbPlan::Run(check)) = planned_in(&["check"], Env::default(), &project) else {
        panic!("check runs on gro");
    };
    assert_eq!(check.front.listed_task, None);
    assert_eq!(check.policy_file, parse_test_policy(TASKS_POLICY).unwrap());
}

/// A task the policy file doesn't list falls back, its reason saying why,
/// with the hint where the file could list it; under the strict mode, the
/// default, too, since the command line decides it.
#[test]
fn an_unlisted_task_falls_back_saying_why() {
    let project = with_policy(TASKS_POLICY, VERSION);
    let reasons_in = |cli_args: &[&str], env: Env<'_>| match planned_in(cli_args, env, &project) {
        Ok(VerbPlan::Fallback(fallback)) => fallback.reasons,
        other => panic!("{cli_args:?} falls back: {other:?}"),
    };
    let strict = Env {
        fallback: Some("command"),
        ..Env::default()
    };
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    for env in [Env::default(), strict, all] {
        for (path, reason) in [
            (
                "src/other.task.ts",
                UnlistedTask::Listable("src/other.task.ts".to_owned()),
            ),
            (
                "./src/routes/../other.task.ts",
                UnlistedTask::Listable("src/other.task.ts".to_owned()),
            ),
            (
                "node_modules/@fuzdev/fuz_blog/dist/src/init.task.js",
                UnlistedTask::Package(
                    "node_modules/@fuzdev/fuz_blog/dist/src/init.task.js".to_owned(),
                ),
            ),
            (
                "../q/src/routes/post.task.ts",
                UnlistedTask::Unlistable("../q/src/routes/post.task.ts".to_owned()),
            ),
            (
                "/elsewhere/a.task.ts",
                UnlistedTask::Unlistable("../elsewhere/a.task.ts".to_owned()),
            ),
        ] {
            assert_eq!(
                reasons_in(&["task", path], env),
                [FallbackReason::ProjectTask(reason)],
                "{path}"
            );
        }
    }
    // a project with no file lists none
    assert_eq!(
        fallback(&["task", "src/routes/post.task.ts"]).reasons,
        [unlisted("src/routes/post.task.ts")]
    );
    // `-A` after the command word: an unlisted task falls back, a listed one runs to the box's refusal
    assert_eq!(
        reasons_in(&["task", "-A", "src/other.task.ts"], Env::default()),
        [unlisted("src/other.task.ts")]
    );
    let Ok(VerbPlan::Run(all)) = planned_in(
        &["task", "-A", "src/routes/post.task.ts"],
        Env::default(),
        &project,
    ) else {
        panic!("a listed task under -A is planned to run");
    };
    assert_eq!(all.grant, RunGrant::All);
}

/// A listed task falls back as every command does for another installed
/// Gro under `GRO_FALLBACK=all`, which the strict mode, the default,
/// refuses.
#[test]
fn a_listed_task_falls_back_for_another_installed_gro() {
    let project = with_policy(TASKS_POLICY, "0.0.1-older");
    let cli_args = ["task", "src/routes/post.task.ts"];
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    match planned_in(&cli_args, all, &project) {
        Ok(VerbPlan::Fallback(fallback)) => assert_eq!(
            fallback.reasons,
            [FallbackReason::VersionMismatch {
                installed: Some("0.0.1-older".to_owned()),
                binary: VERSION.to_owned(),
            }]
        ),
        other => panic!("falls back: {other:?}"),
    }
    let strict = Env::default();
    assert!(matches!(
        planned_in(&cli_args, strict, &project),
        Err(VerbError::Strict { .. })
    ));
    // an unlisted one gives both reasons, and is refused the same
    let both = match planned_in(&["task", "src/other.task.ts"], all, &project) {
        Ok(VerbPlan::Fallback(fallback)) => fallback.reasons,
        other => panic!("falls back: {other:?}"),
    };
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(matches!(
        planned_in(&["task", "src/other.task.ts"], strict, &project),
        Err(VerbError::Strict { .. })
    ));
}

/// A policy file that's refused refuses `gro task <path>`, listed or not,
/// and every command that would run on gro, exit 2, naming the file and the
/// fault; a fallback that isn't a project task's reads none.
#[test]
fn a_refused_policy_file_refuses_a_task_and_every_run() {
    let project = with_policy(r#"{"tasks": {"src/a.ts": {}}}"#, VERSION);
    for cli_args in [
        &["task", "src/a.task.ts"][..],
        &["task", "src/other.task.ts"],
        &["check"],
        &[],
        &["format", "--help"],
    ] {
        let error = planned_in(cli_args, Env::default(), &project).unwrap_err();
        assert!(
            matches!(error, VerbError::Policy(_)),
            "{cli_args:?}: {error}"
        );
        assert_eq!(error.exit_code(), crate::EXIT_USAGE);
        assert!(
            error.to_string().starts_with(
                "/p/gro.policy.json: tasks[\"src/a.ts\"] names no task a policy can list"
            ),
            "{error}"
        );
    }
    for cli_args in [&["dev"][..], &["task"], &["clean"]] {
        assert!(
            matches!(
                planned_in(cli_args, Env::default(), &project),
                Ok(VerbPlan::Fallback(_))
            ),
            "{cli_args:?}"
        );
    }
    // another installed Gro: a task's file is read first, deciding where it runs
    let older = Project {
        policy: Some("nope".to_owned()),
        ..project_with_gro("0.0.1-older")
    };
    assert!(matches!(
        planned_in(&["task", "src/a.task.ts"], Env::default(), &older),
        Err(VerbError::Policy(_))
    ));
    let all = Env {
        fallback: Some("all"),
        ..Env::default()
    };
    assert!(matches!(
        planned_in(&["check"], all, &older),
        Ok(VerbPlan::Fallback(_))
    ));
}

fn project_with_gro(version: &str) -> Project {
    project(Some(version))
}

/// A run's other refusals come before its policy file's read, as they
/// did when the box's start read it.
#[test]
fn a_run_s_other_refusals_come_before_the_policy_file() {
    let project = with_policy("nope", VERSION);
    assert!(matches!(
        planned_in(
            &["check", "--", "gro", "gen", "--no-check"],
            Env::default(),
            &project
        ),
        Err(VerbError::CheckTurnedOff { .. })
    ));
    assert!(matches!(
        planned_in(&["check", "--allow-run-env=X"], Env::default(), &project),
        Err(VerbError::RunEnvNoProgram { .. })
    ));
}

/// `check` diffs the policy file before its entry runs, its `policy_diff`
/// arg on by default, and nothing else does: not `check --no-policy_diff`,
/// given directly or in a forwarded `gro check` section, nor `check` with
/// args Node refuses, its `--help` among them, nor another builtin.
#[test]
fn only_check_diffs_the_policy_file() {
    let step = |cli_args: &[&str]| run(cli_args).front.policy_step;
    for cli_args in [
        &["check"][..],
        &["check", "--no-test"],
        &["check", "--no-policy_diff", "--policy_diff"],
        &["check", "--", "gro", "check", "--policy_diff"],
        &["check", "--", "gro", "test", "--no-policy_diff"],
    ] {
        assert_eq!(step(cli_args), PolicyStep::Diff, "{cli_args:?}");
    }
    for cli_args in [
        &["check", "--no-policy_diff"][..],
        &["check", "--policy_diff", "--no-policy_diff"],
        &["check", "--", "gro", "check", "--no-policy_diff"],
        &["check", "--help"],
        &["check", "--unknown"],
        &["check", "--policy_diff=1"],
        &["format", "--check"],
        &["gen", "--check"],
        &[],
    ] {
        assert_eq!(step(cli_args), PolicyStep::Skip, "{cli_args:?}");
    }
}
