use std::collections::BTreeSet;

use super::{
    ClosureBuiltin, ClosureFallback, CommandClosure, asks_help, cli_row_closure, command_closure,
    project_task_path, task_closure, to_task_path,
};
use crate::verb::table::{BuiltinGrantsTable, test_args, test_summaries};

/// A table of `builtins`, the JSON of each builtin's row by name, its CLI
/// row reading `.`.
fn table(builtins: &str) -> BuiltinGrantsTable {
    let args = test_args(builtins);
    let summaries = test_summaries(builtins);
    BuiltinGrantsTable::parse(&format!(
        r#"{{"description": "", "cli": {{"fs": {{"read": ["."]}}}}, "builtins": {builtins}, "args": {args}, "summaries": {summaries}}}"#
    ))
    .unwrap()
}

fn closure(table: &BuiltinGrantsTable, cli_args: &[&str]) -> CommandClosure {
    let cli_args: Vec<String> = cli_args.iter().map(|&arg| arg.to_owned()).collect();
    command_closure(table, &cli_args)
}

fn builtins(closure: &CommandClosure) -> Vec<(&str, bool)> {
    closure
        .builtins
        .iter()
        .map(|ClosureBuiltin { name, check }| (name.as_str(), *check))
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

/// `a` invokes `b` in check mode, `b` invokes `c`, and `c` invokes `d`,
/// each writing a directory of its own; `a` also invokes `c` writing.
const CHAIN: &str = r#"{
    "a": {"fs": {"write": ["a"]}, "invokes": {"b": {"check": true}}},
    "b": {"fs": {"write": ["b"]}, "invokes": {"c": {}}},
    "c": {"fs": {"write": ["c"]}, "invokes": {"d": {}}},
    "d": {"fs": {"read": ["d"], "write": ["d"]}, "env": ["D"]},
    "e": {"fs": {"write": ["e"]}, "invokes": {"b": {"check": true}, "c": {}}}
}"#;

#[test]
fn a_check_mark_drops_writes_transitively() {
    let table = table(CHAIN);
    let a = closure(&table, &["a"]);
    assert_eq!(
        builtins(&a),
        [("a", false), ("b", true), ("c", true), ("d", true)]
    );
    // what the marked builtins reach, but for their writes
    assert_eq!(a.grants.write, set(&["a"]));
    assert_eq!(a.grants.read, set(&[".", "d"]));
    assert_eq!(a.grants.env, set(&["D"]));
    // a builtin reached both ways is held both ways, writing
    let e = closure(&table, &["e"]);
    assert_eq!(
        builtins(&e),
        [
            ("b", true),
            ("c", false),
            ("c", true),
            ("d", false),
            ("d", true),
            ("e", false)
        ]
    );
    assert_eq!(e.grants.write, set(&["c", "d", "e"]));
    // the command itself is never in check mode
    assert_eq!(closure(&table, &["b"]).grants.write, set(&["b", "c", "d"]));
}

#[test]
fn a_check_capable_command_s_own_check_drops_its_writes() {
    let table = table(CHAIN);
    let builtins_and_writes = |cli_args: &[&str]| {
        let closure = closure(&table, cli_args);
        (
            builtins(&closure)
                .into_iter()
                .map(|(name, check)| (name.to_owned(), check))
                .collect::<Vec<_>>(),
            closure.grants.write,
        )
    };
    let checked = (
        vec![
            ("b".to_owned(), true),
            ("c".to_owned(), true),
            ("d".to_owned(), true),
        ],
        BTreeSet::new(),
    );
    // `b` is check-capable, `a` and `e` invoking it marked `check`
    assert_eq!(builtins_and_writes(&["b", "--check"]), checked);
    assert_eq!(
        builtins_and_writes(&["b", "--no-check", "--check"]),
        checked
    );
    assert_eq!(
        builtins_and_writes(&["b", "--", "gro", "b", "--check"]),
        checked
    );
    assert_eq!(
        builtins_and_writes(&["b", "--check", "--no-check"]).1,
        set(&["b", "c", "d"])
    );
    assert_eq!(
        builtins_and_writes(&["b", "--check", "--", "gro", "b", "--no-check"]).1,
        set(&["b", "c", "d"])
    );
    assert_eq!(
        builtins_and_writes(&["b", "--check=true"]).1,
        set(&["b", "c", "d"])
    );
    // `c` and `a` aren't: nothing marks an invoke of them `check`
    assert_eq!(builtins_and_writes(&["c", "--check"]).1, set(&["c", "d"]));
    assert_eq!(builtins_and_writes(&["a", "--check"]).1, set(&["a"]));
}

#[test]
fn a_forwarded_section_turning_an_invoke_s_check_off_is_named() {
    let table = table(CHAIN);
    let turned_off = |cli_args: &[&str]| closure(&table, cli_args).check_turned_off;
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check"]),
        set(&["b"])
    );
    // `no-check` set later wins; a value is refused by the builtin's `Args`, running nothing
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--check", "--no-check"]),
        set(&["b"])
    );
    // the check kept, or a later section for the builtin keeping it
    assert_eq!(turned_off(&["a"]), set(&[]));
    assert_eq!(turned_off(&["a", "--", "gro", "b", "--check"]), set(&[]));
    assert_eq!(turned_off(&["a", "--", "gro", "b", "--x"]), set(&[]));
    assert_eq!(turned_off(&["a", "--", "gro", "b", "--check=1"]), set(&[]));
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check=1"]),
        set(&[])
    );
    // the command's own args refused by its `Args`: Node runs nothing, the section included
    assert_eq!(
        turned_off(&["a", "--no-no-x=y", "--", "gro", "b", "--no-check"]),
        set(&[])
    );
    // an unknown key: the builtin's `Args` refuse the section, which runs nothing
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check", "--y"]),
        set(&[])
    );
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check", "--", "gro", "b"]),
        set(&[])
    );
    // a malformed `gro` section anywhere: Node refuses the command line, running nothing
    for malformed in [
        &["gro"][..],
        &["gro", "--no-check"],
        &["gro", ""],
        &["gro", "task"],
        &["gro", "task", ""],
        &["gro", "src/x.task.ts"],
        &["gro", "--no-_", "b"],
    ] {
        let before = [
            &["a", "--"][..],
            malformed,
            &["--", "gro", "b", "--no-check"],
        ]
        .concat();
        let after = [&["a", "--", "gro", "b", "--no-check", "--"][..], malformed].concat();
        assert_eq!(turned_off(&before), set(&[]), "{before:?}");
        assert_eq!(turned_off(&after), set(&[]), "{after:?}");
    }
    // well formed: a list a boolean given `_` leads names `true` or `false`,
    // which Node accepts
    for relisted in [
        &["gro", "--_", "--_=x"][..],
        &["gro", "--no-_", "--_", "x"],
        &["gro", "task", "--_", "--_=x"],
    ] {
        let line = [
            &["a", "--"][..],
            relisted,
            &["--", "gro", "b", "--no-check"],
        ]
        .concat();
        assert_eq!(turned_off(&line), set(&["b"]), "{line:?}");
    }
    // a value given `_` that's empty names nothing
    assert_eq!(
        turned_off(&[
            "a",
            "--",
            "gro",
            "--_=",
            "b",
            "--",
            "gro",
            "b",
            "--no-check"
        ]),
        set(&[])
    );
    // well formed: a project task's section, and a tool's, leave the builtin's in force
    assert_eq!(
        turned_off(&[
            "a",
            "--",
            "gro",
            "task",
            "src/x.task.ts",
            "--",
            "gro",
            "b",
            "--no-check"
        ]),
        set(&["b"])
    );
    // a builtin no `check` invoke runs, the command itself, and a tool's section
    assert_eq!(turned_off(&["a", "--", "gro", "c", "--no-check"]), set(&[]));
    assert_eq!(turned_off(&["b", "--", "gro", "b", "--no-check"]), set(&[]));
    assert_eq!(turned_off(&["a", "--", "b", "--no-check"]), set(&[]));
    assert_eq!(
        turned_off(&["e", "--", "gro", "b", "--no-check"]),
        set(&["b"])
    );
}

#[test]
fn positionals_after_the_name_are_the_command_s_underscore_arg() {
    // `a` and `b` hold no `_`, as `test_args` gives none; `h` and `i` hold it
    let positional = |key: &str| format!(r#""{key}": {{"check": false, "_": null}}"#);
    let table = BuiltinGrantsTable::parse(&format!(
        r#"{{"description": "", "cli": {{}}, "builtins": {{
            "a": {{"invokes": {{"b": {{"check": true}}, "i": {{"check": true}}}}}},
            "b": {{"fs": {{"write": ["b"]}}}},
            "h": {{"invokes": {{"b": {{"check": true}}}}}},
            "i": {{"fs": {{"write": ["i"]}}}}
        }}, "args": {{"a": {{"check": false}}, "b": {{"check": false}}, {}, {}}},
        "summaries": {{"a": "", "b": "", "h": "", "i": ""}}}}"#,
        positional("h"),
        positional("i")
    ))
    .unwrap();
    let turned_off = |cli_args: &[&str]| closure(&table, cli_args).check_turned_off;
    // the command's `Args` refuse its positional, so Node runs no section
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check"]),
        set(&["b"])
    );
    assert_eq!(
        turned_off(&["a", "x", "--", "gro", "b", "--no-check"]),
        set(&[])
    );
    assert_eq!(
        turned_off(&["a", "--", "gro", "a", "x", "--", "gro", "b", "--no-check"]),
        set(&[])
    );
    // a positional the command's `Args` hold, in its direct args or its section
    assert_eq!(
        turned_off(&["h", "x", "--", "gro", "b", "--no-check"]),
        set(&["b"])
    );
    assert_eq!(
        turned_off(&["h", "--", "gro", "h", "x", "--", "gro", "b", "--no-check"]),
        set(&["b"])
    );
    // an invoked builtin's section with a positional its `Args` refuse, or hold
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "x", "--no-check"]),
        set(&[])
    );
    assert_eq!(
        turned_off(&["a", "--", "gro", "i", "x", "--no-check"]),
        set(&["i"])
    );
    // a flag's value is no positional
    assert_eq!(
        turned_off(&["a", "--", "gro", "b", "--no-check", "--check", "x"]),
        set(&[])
    );
    assert_eq!(
        turned_off(&["a", "--x=1", "--", "gro", "b", "--no-check"]),
        set(&[])
    );
}

#[test]
fn a_flag_keyed_underscore_names_the_command_as_node_s_positionals() {
    let table = table(
        r#"{"a": {"invokes": {"b": {"when": "x"}}}, "b": {"env": ["B"]}, "c": {"env": ["C"]}}"#,
    );
    let env = |cli_args: &[&str]| closure(&table, cli_args).grants.env;
    assert_eq!(env(&["--_=c"]), set(&["C"]));
    assert_eq!(env(&["--_", "c"]), set(&["C"]));
    assert_eq!(env(&["--_=a", "--x"]), set(&["B"]));
    assert_eq!(env(&["a", "--", "gro", "--_=a", "--x"]), set(&["B"]));
    // a boolean `_` replaces them, so no builtin is named, and its section is passed over
    assert_eq!(env(&["c", "-_"]), set(&[]));
    assert_eq!(env(&["--no-_", "c"]), set(&[]));
    assert_eq!(env(&["a", "--", "gro", "--no-_", "a", "--x"]), set(&[]));
    // `-_ a` gives `_` the value `a`: the later section runs `a`, without `--x`
    assert_eq!(
        env(&["a", "--", "gro", "a", "--x", "--", "gro", "-_", "a"]),
        set(&[])
    );
    // a replaced section, whose command line Node refuses, is passed over
    assert_eq!(
        env(&["a", "--", "gro", "a", "--x", "--", "gro", "a", "--no-_"]),
        set(&["B"])
    );
}

#[test]
fn a_when_invoke_joins_as_the_command_s_args_set_it() {
    let table = table(
        r#"{
            "a": {"invokes": {"b": {"when": "x"}, "c": {}}},
            "b": {"fs": {"write": ["b"]}},
            "c": {}
        }"#,
    );
    let joins = |cli_args: &[&str]| {
        closure(&table, cli_args)
            .builtins
            .iter()
            .any(|builtin| builtin.name == "b")
    };
    assert!(!joins(&["a"]));
    assert!(joins(&["a", "--x"]));
    assert!(!joins(&["a", "--x", "--no-x"]));
    // `x` has no `no-x` pair in its `Args`, so Node refuses `--no-no-x`, running nothing
    assert!(!joins(&["a", "--no-no-x"]));
    // the last section forwarded to the command, merged over its args
    assert!(joins(&["a", "--", "gro", "a", "--x"]));
    assert!(!joins(&["a", "--x", "--", "gro", "a", "--no-x"]));
    assert!(!joins(&[
        "a", "--", "gro", "a", "--x", "--", "gro", "a", "--no-x"
    ]));
    assert!(joins(&[
        "a", "--", "gro", "a", "--no-x", "--", "gro", "a", "--x"
    ]));
    // a section forwarded to another command, or to a tool, isn't the command's
    assert!(!joins(&["a", "--", "gro", "c", "--x"]));
    assert!(!joins(&["a", "--", "vitest", "--x"]));
    // a value is no boolean's `true`
    assert!(!joins(&["a", "--x=true"]));
}

#[test]
fn a_when_invoke_on_by_default_leaves_with_its_flag() {
    let table = table(
        r#"{
            "a": {"invokes": {"b": {"when": "on", "check": true}, "c": {}}},
            "b": {"fs": {"write": ["b"]}, "env": ["B"]},
            "c": {}
        }"#,
    );
    let joins = |cli_args: &[&str]| {
        closure(&table, cli_args)
            .builtins
            .iter()
            .any(|builtin| builtin.name == "b")
    };
    // on by its default, off by its dual, the later given winning
    assert!(joins(&["a"]));
    assert!(!joins(&["a", "--no-on"]));
    assert!(!joins(&["a", "--on=false"]));
    assert!(joins(&["a", "--no-on", "--on"]));
    assert!(!joins(&["a", "--on", "--no-on"]));
    assert!(joins(&["a", "--no-no-on"]));
    assert!(!joins(&["a", "--", "gro", "a", "--no-on"]));
    // off, its grants leave the closure, and a forwarded section turning its check off runs nothing
    let off = closure(&table, &["a", "--no-on", "--", "gro", "b", "--no-check"]);
    assert!(off.grants.env.is_empty() && off.check_turned_off.is_empty());
    let on = closure(&table, &["a", "--", "gro", "b", "--no-check"]);
    assert_eq!(on.grants.env, set(&["B"]));
    assert_eq!(on.check_turned_off, set(&["b"]));
}

#[test]
fn a_builtin_with_no_grants_and_an_install_run_on_node() {
    let table = table(
        r#"{
            "a": {"invokes": {"n": {}, "s": {"when": "install"}}},
            "n": null,
            "s": {"programs": {"npm_cli": {"name": "npm"}}},
            "t": {"programs": {"npm_cli": {"name": "npm"}}},
            "u": {"invokes": {"n": {}, "v": {"check": true}}},
            "v": {"invokes": {"n": {}}}
        }"#,
    );
    let ungranted = ClosureFallback::Ungranted {
        builtin: "n".to_owned(),
    };
    assert_eq!(
        closure(&table, &["a"]).fallback,
        BTreeSet::from([ungranted.clone()])
    );
    assert_eq!(
        closure(&table, &["a", "--install"]).fallback,
        BTreeSet::from([ClosureFallback::Install, ungranted.clone()])
    );
    // `install` without the npm role installs nothing; with it, it's the command's arg
    assert_eq!(closure(&table, &["n", "--install"]).fallback.len(), 1);
    assert_eq!(
        closure(&table, &["t", "--install"]).fallback,
        BTreeSet::from([ClosureFallback::Install])
    );
    assert!(closure(&table, &["t"]).fallback.is_empty());
    // reached in both modes, it's one fallback
    assert_eq!(
        closure(&table, &["u"]).fallback,
        BTreeSet::from([ungranted])
    );
}

#[test]
fn a_bare_help_among_the_direct_args_asks_for_the_help_alone() {
    let asks = |cli_args: &[&str]| {
        asks_help(
            &cli_args
                .iter()
                .map(|&arg| arg.to_owned())
                .collect::<Vec<_>>(),
        )
    };
    for cli_args in [
        &["a", "--help"][..],
        &["--help", "--x=1", "a"],
        &["a", "--x", "y", "--help", "-z"],
        &["a", "--no-help", "--help"],
        &["--x=1", "a", "--help"],
    ] {
        assert!(asks(cli_args), "{cli_args:?}");
    }
    for cli_args in [
        // no command word, or `task`'s listing or project task
        &["--help"][..],
        &["task", "--help"],
        &["task", "src/a.task.ts", "--help"],
        // a forwarded section, before or after it
        &["a", "--help", "--"],
        &["a", "--help", "--", "gro", "b"],
        &["a", "--", "gro", "a", "--help"],
        // turned off, or given a value Node reads by its truthiness
        &["a", "--help", "--no-help"],
        &["a", "--help=1"],
        &["a", "--help", "x", "--help=true"],
        // a word after it is its value, the first naming no command
        &["--help", "a"],
        &["a", "--help", "y"],
        &["a"],
        &["a", "-h"],
    ] {
        assert!(!asks(cli_args), "{cli_args:?}");
    }
}

#[test]
fn the_cli_row_s_closure_is_the_listing_s() {
    let table = table(CHAIN);
    assert_eq!(cli_row_closure(&table), closure(&table, &[]));
    assert_eq!(cli_row_closure(&table).grants.read, set(&["."]));
}

#[test]
fn a_command_line_names_its_command_as_node_reads_it() {
    let table = table(r#"{"a": {"env": ["A"]}, "run": null}"#);
    let cli_row = closure(&table, &[]);
    assert!(cli_row.builtins.is_empty() && cli_row.fallback.is_empty());
    assert_eq!(cli_row.grants.read, set(&["."]));
    // no command word, or a flag taking it as its value
    for cli_args in [
        &["--version"][..],
        &["--x", "a"],
        &["--", "gro", "a"],
        &["task"],
        &["task", "src/lib"],
        &["nope"],
        &["src/a.task.ts"],
    ] {
        assert_eq!(closure(&table, cli_args), cli_row, "{cli_args:?}");
    }
    assert_eq!(closure(&table, &["--x=1", "a"]).grants.env, set(&["A"]));
    assert_eq!(closure(&table, &["--no-x", "a"]).grants.env, set(&["A"]));
    for path in ["src/a.task.ts", "a.task.js"] {
        assert_eq!(
            closure(&table, &["task", path]).fallback,
            BTreeSet::from([ClosureFallback::ProjectTask])
        );
    }
    // a script's args are its own, whatever they spell
    let run = closure(&table, &["run", "x.ts", "--", "gro", "a"]);
    assert_eq!(builtins(&run), [("run", false)]);
}

/// A task's path is named as the Node gro's `to_task_path` names it,
/// each value below what it returns for the root `/w/p`.
#[test]
fn a_task_path_is_named_as_node_names_it() {
    for (path, named) in [
        ("src/a.task.ts", "src/a.task.ts"),
        ("./src/a.task.ts", "src/a.task.ts"),
        ("src/x/../a.task.ts", "src/a.task.ts"),
        ("src/./a.task.ts", "src/a.task.ts"),
        ("src//a.task.ts", "src/a.task.ts"),
        ("/w/p/src/a.task.ts", "src/a.task.ts"),
        ("../p/src/a.task.ts", "src/a.task.ts"),
        ("../../../w/p/a.task.ts", "a.task.ts"),
        ("/../w/p/a.task.ts", "a.task.ts"),
        ("a.task.ts/", "a.task.ts"),
        ("../a.task.ts", "../a.task.ts"),
        ("/elsewhere/a.task.ts", "../../elsewhere/a.task.ts"),
        ("/w/pp/a.task.ts", "../pp/a.task.ts"),
        ("/w/p", ""),
    ] {
        assert_eq!(to_task_path(path, "/w/p"), named, "{path}");
    }
    assert_eq!(to_task_path("a.task.ts", "/"), "a.task.ts");
    assert_eq!(to_task_path("/a.task.ts", "/"), "a.task.ts");
}

#[test]
fn a_project_task_s_path_is_its_second_positional() {
    let path = |cli_args: &[&str]| {
        project_task_path(
            &cli_args
                .iter()
                .map(|&arg| arg.to_owned())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        path(&["task", "./src/a.task.ts", "x"]).as_deref(),
        Some("./src/a.task.ts")
    );
    assert_eq!(
        path(&["--x=1", "task", "a.task.js", "--", "gro", "gen"]).as_deref(),
        Some("a.task.js")
    );
    for cli_args in [&["task"][..], &["task", "src/lib"], &["a"], &[]] {
        assert_eq!(path(cli_args), None, "{cli_args:?}");
    }
}

/// A listed task's closure is the CLI's row joined with each builtin's
/// grants, writing, as the command of that builtin gets them.
#[test]
fn a_listed_task_s_closure_joins_its_builtins_writing() {
    let table = table(CHAIN);
    let invokes =
        |names: &[&str]| -> Vec<String> { names.iter().map(|&name| name.to_owned()).collect() };
    assert_eq!(task_closure(&table, &[]), cli_row_closure(&table));
    let d = task_closure(&table, &invokes(&["d"]));
    assert_eq!(builtins(&d), [("d", false)]);
    assert_eq!(d.grants.write, set(&["d"]));
    assert_eq!(d.grants.read, set(&[".", "d"]));
    assert_eq!(d.grants.env, set(&["D"]));
    assert!(d.fallback.is_empty());
    // the command `c`'s closure, its invokes joining in turn
    assert_eq!(
        task_closure(&table, &invokes(&["c"])),
        closure(&table, &["c"])
    );
    // a builtin with no grants falls back, as its command would
    let ungranted = table_with_ungranted();
    assert_eq!(
        task_closure(&ungranted, &invokes(&["n"])).fallback,
        BTreeSet::from([ClosureFallback::Ungranted {
            builtin: "n".to_owned()
        }])
    );
}

/// No closure holds the install role: a command that installs runs on
/// the Node gro, and one that doesn't starts no installer, whether the
/// role is its own builtin's or one it invokes.
#[test]
fn no_closure_holds_the_install_role() {
    let table = table(
        r#"{
            "a": {"invokes": {"s": {"when": "install"}}},
            "s": {"programs": {"npm_cli": {"name": "npm"}, "x_cli": {"name": "x"}}}
        }"#,
    );
    let s = closure(&table, &["s"]);
    assert!(s.fallback.is_empty());
    let roles: Vec<&str> = s.grants.programs.iter().map(|p| p.role.as_str()).collect();
    assert_eq!(roles, ["x_cli"]);
    assert_eq!(
        closure(&table, &["s", "--install"]).fallback,
        BTreeSet::from([ClosureFallback::Install])
    );
    assert_eq!(
        closure(&table, &["a", "--install"]).fallback,
        BTreeSet::from([ClosureFallback::Install])
    );
    assert!(closure(&table, &["a"]).fallback.is_empty());
    assert!(task_closure(&table, &["s".to_owned()]).fallback.is_empty());
    // and the carried table's, for every builtin with and without `install`
    let carried = BuiltinGrantsTable::carried().unwrap();
    for name in carried.builtins.keys() {
        for cli_args in [vec![name.as_str()], vec![name.as_str(), "--install"]] {
            let closure = closure(&carried, &cli_args);
            assert!(
                closure
                    .grants
                    .programs
                    .iter()
                    .all(|program| program.role != "npm_cli"),
                "{cli_args:?}"
            );
        }
        let task = task_closure(&carried, std::slice::from_ref(name));
        assert!(
            task.grants
                .programs
                .iter()
                .all(|program| program.role != "npm_cli"),
            "{name}"
        );
    }
}

fn table_with_ungranted() -> BuiltinGrantsTable {
    table(r#"{"n": null}"#)
}
