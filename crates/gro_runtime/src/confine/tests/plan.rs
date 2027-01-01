//! Tests for the box's plan: a few closures' rules, whole, and each flag's,
//! from inputs and facts written here, every rule rendered as one line.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::confine::model::instance::{ToolSet, table_tools};
use crate::confine::needs::{NeededProgram, RunNeeds};
use crate::confine::plan::{
    Anchor, BoxFacts, BoxInputs, BoxPlan, DirFlag, EntryKind, GRO_CODE, GrantedFlagDir, LinkedRoot,
    NodeModules, Opening, PlanRefusal, PlannedRule, ProgramFile, RootWriter, RuleSource,
    RunWriteDir, RunWriteGrant, TopEntry,
};
use crate::confine::program::ProgramWrites;
use crate::confine::rules::{Need, RealRights, Rights};
use crate::confine::tool_dirs::{ToolDir, ToolDirs};

/// The needs of a run that may start git and no other program with a row.
fn git_needs() -> RunNeeds {
    RunNeeds {
        reads: [NeededProgram::Git].into(),
        ..RunNeeds::default()
    }
}

/// `names` as a set.
fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

/// A project at `/p` with a top-level entry of each kind the plan tells
/// apart, its policy file among them, an installed `node_modules`, a split
/// `/lib64` beside a merged `/bin` and `/lib`, a linked package, and git's
/// home config.
fn facts() -> BoxFacts {
    let entry = |name: &str, kind| TopEntry {
        name: name.into(),
        kind,
    };
    let file = EntryKind::File { links: 1 };
    BoxFacts {
        entries: vec![
            entry(".env", file),
            entry(".git", EntryKind::Directory),
            entry(".svelte-kit", EntryKind::Directory),
            entry("AGENTS.md", EntryKind::Symlink),
            entry("CLAUDE.md", file),
            entry("fifo", EntryKind::Other),
            entry("gro.policy.json", file),
            entry("linked.txt", EntryKind::File { links: 2 }),
            entry("node_modules", EntryKind::Directory),
            entry("package.json", file),
            entry("src", EntryKind::Directory),
        ],
        node_modules: NodeModules::Directory,
        system: vec![
            ("/bin".into(), EntryKind::Symlink),
            ("/lib".into(), EntryKind::Symlink),
            ("/lib64".into(), EntryKind::Directory),
        ],
        linked: vec![LinkedRoot {
            real: "/elsewhere/pkg".into(),
            entry: "/p/node_modules/pkg".into(),
        }],
        git_home: vec!["/h/.gitconfig".into()],
        git_dirs: vec!["/m/.git".into()],
        git_fault: None,
        need_reads: Vec::new(),
        need_fault: None,
        policy_file: Some("gro.policy.json".into()),
    }
}

/// The `node` the project's tools run under.
fn node() -> ProgramFile {
    ProgramFile::Node {
        found: "/h/bin/node".into(),
        real: "/h/node/bin/node".into(),
        script: false,
    }
}

/// A run at `/p` of a command whose closure writes the root when `writes`,
/// grants the grants table's `tools`, and pins `programs`, in a project declaring
/// `declared`.
fn inputs(
    writes: bool,
    tools: &[&str],
    declared: &[&str],
    programs: Vec<ProgramFile>,
) -> BoxInputs {
    BoxInputs {
        root: "/p".into(),
        writes_root: writes,
        tools: table_tools(tools),
        spawns: !programs.is_empty(),
        needs: if programs.is_empty() {
            RunNeeds::default()
        } else {
            git_needs()
        },
        declared: set(declared),
        programs,
        home: Some("/h".into()),
        ..BoxInputs::default()
    }
}

/// `rights` as `r`, `w`, and `x`, a plain write (`Rights::WRITE_PLAIN`)
/// as `p`.
fn rights(rights: Rights) -> &'static str {
    let (r, w, p, x) = (
        Rights::READ,
        Rights::WRITE,
        Rights::WRITE_PLAIN,
        Rights::EXECUTE,
    );
    [
        (r, "r"),
        (w, "w"),
        (p, "p"),
        (x, "x"),
        (r | w, "rw"),
        (r | p, "rp"),
        (r | x, "rx"),
        (w | x, "wx"),
        (r | w | x, "rwx"),
    ]
    .into_iter()
    .find_map(|(each, name)| (each == rights).then_some(name))
    .unwrap()
}

/// A rule as one line: how it opens, its path, its rights, its need, and
/// its source.
fn line(rule: &PlannedRule) -> String {
    let need = match rule.need {
        Need::Required => "req",
        Need::Optional => "opt",
    };
    let opening = match &rule.opening {
        Opening::Real { path, rights } => {
            assert_eq!(rule.rights(), Rights::from(*rights));
            let rights = match rights {
                RealRights::Read => "r",
                RealRights::ReadExecute => "rx",
            };
            format!("real {} {rights}", path.display())
        }
        Opening::OwnProc => {
            assert_eq!(rule.rights(), Rights::READ);
            format!("own {} r", rule.opening.path().display())
        }
        Opening::Beneath {
            anchor,
            path,
            rights: granted,
        } => {
            assert_eq!(rule.rights(), *granted);
            let anchor = match anchor {
                Anchor::Project => "project",
                Anchor::Slash => "/",
                Anchor::PrivateTemp => "temp",
            };
            format!("{anchor} {} {}", path.display(), rights(*granted))
        }
    };
    format!("{opening} {need} {:?}", rule.source)
}

/// The plan's rules, one line each, then what it skipped.
fn render(plan: &BoxPlan) -> Vec<String> {
    plan.rules()
        .iter()
        .map(line)
        .chain(
            plan.skipped()
                .iter()
                .map(|skipped| format!("skip {} {:?}", skipped.path.display(), skipped.why)),
        )
        .collect()
}

/// The lines every boxed run starts with, after the project's.
const SYSTEM: &[&str] = &[
    "project . r req Project",
    "real /elsewhere/pkg LINKED opt Linked",
    "real /usr rx req System",
    "real /etc r req System",
    "real /lib64 rx opt System",
    "real /dev/zero r opt Device",
    "real /dev/urandom r opt Device",
    "real /dev/random r opt Device",
    "/ dev/null rw req Device",
    "PROC r req Proc",
];

/// The per-entry write set of [`facts`].
const ENTRIES: &[&str] = &[
    "project CLAUDE.md w req Entry",
    "project package.json w req Entry",
    "project src w req Entry",
];

/// What a run that may start a program gets, but its programs'.
const SPAWNING: &[&str] = &[
    "project node_modules rx opt NodeModules",
    "real /h/.gitconfig r opt GitHome",
    "real /m/.git r opt GitDir",
    "temp . rwx req PrivateTemp",
];

/// What [`facts`]' plan skips, in the order it meets them.
const SKIPPED: &[&str] = &[
    "skip /bin Covered",
    "skip /lib Covered",
    "skip /p/AGENTS.md Symlink",
    "skip /p/fifo Other",
    "skip /p/gro.policy.json Policy",
    "skip /p/linked.txt Linked",
];

/// `lines` joined from parts, the system's with the linked package's
/// rights filled in, and what of `/proc` the run reads.
fn expected(spawns: bool, parts: &[&[&str]]) -> Vec<String> {
    let (linked, proc) = if spawns {
        ("rx", "real /proc")
    } else {
        ("r", "own /proc/self")
    };
    let mut lines: Vec<String> = SYSTEM
        .iter()
        .map(|line| line.replace("LINKED", linked).replace("PROC", proc))
        .collect();
    for part in parts {
        lines.extend(part.iter().map(|&line| line.to_owned()));
    }
    let entries = parts.contains(&ENTRIES);
    lines.extend(
        SKIPPED
            .iter()
            .filter(|line| entries || line.contains("Covered"))
            .map(|&line| line.to_owned()),
    );
    lines
}

/// The plans of a few shapes of closure, whole: what each reads, writes,
/// and executes, and what it skips. Which shapes the closures have, and the
/// promises of each over every flag, are `gro_cli`'s join and the plan's
/// properties' (`properties.rs`); these are the rules themselves, the
/// facts' worktree `.git` among them, and the tool directories a project's
/// declared packages leave out.
#[test]
fn each_closure_shape_plans_its_box() {
    let every = ["@sveltejs/kit", "vite", "vitest"];
    let git = ProgramFile::Direct {
        real: "/usr/bin/git".into(),
    };
    for (shape, inputs, lines) in [
        (
            "writing the root, granting no tool",
            inputs(true, ToolSet::None.names(), &every, Vec::new()),
            expected(false, &[ENTRIES]),
        ),
        (
            "check mode, granting every tool and git",
            inputs(false, ToolSet::Check.names(), &every, vec![node(), git]),
            expected(
                true,
                &[
                    &[
                        "real /h/node/bin/node rx req Node",
                        "real /usr/bin/git rx req Program",
                    ],
                    SPAWNING,
                    &[
                        "project .svelte-kit p req ToolDir(SvelteKit)",
                        "project .svelte-kit/generated/build p req ToolDir(SvelteKitBuild)",
                        "project .svelte-kit/generated/dev p req ToolDir(SvelteKitDev)",
                        "project .svelte-kit/types p req ToolDir(SvelteKitTypes)",
                        "project node_modules/$app p req ToolDir(App)",
                        "project node_modules/.vite-temp p req ToolDir(ViteTemp)",
                        "project node_modules/.vite/vitest p req ToolDir(Vitest)",
                    ],
                ],
            ),
        ),
        // svelte-check's and svelte-kit's own, never vitest's
        (
            "granting svelte-check and svelte-kit",
            inputs(false, ToolSet::Typecheck.names(), &every, vec![node()]),
            expected(
                true,
                &[
                    &["real /h/node/bin/node rx req Node"],
                    SPAWNING,
                    &[
                        "project .svelte-kit p req ToolDir(SvelteKit)",
                        "project .svelte-kit/generated/build p req ToolDir(SvelteKitBuild)",
                        "project .svelte-kit/generated/dev p req ToolDir(SvelteKitDev)",
                        "project .svelte-kit/types p req ToolDir(SvelteKitTypes)",
                        "project node_modules/$app p req ToolDir(App)",
                        "project node_modules/.vite-temp p req ToolDir(ViteTemp)",
                    ],
                ],
            ),
        ),
        // of svelte-kit's own the project declares only what `.vite-temp`
        // takes
        (
            "granting svelte-kit, declaring vitest",
            inputs(
                false,
                ToolSet::SvelteKit.names(),
                &["vitest", "@fuzdev/fuz_css"],
                vec![node()],
            ),
            expected(
                true,
                &[
                    &["real /h/node/bin/node rx req Node"],
                    SPAWNING,
                    &["project node_modules/.vite-temp p req ToolDir(ViteTemp)"],
                ],
            ),
        ),
        (
            "granting svelte-kit and vitest, declaring none of their packages",
            inputs(false, ToolSet::Test.names(), &["zod"], vec![node()]),
            expected(true, &[&["real /h/node/bin/node rx req Node"], SPAWNING]),
        ),
    ] {
        let plan = BoxPlan::for_run(&inputs, &facts()).unwrap();
        assert_eq!(render(&plan), lines, "{shape}");
        assert_eq!(plan.private_temp(), inputs.spawns, "{shape}");
        assert_eq!(plan.note(check_command), None, "{shape}");
        assert_eq!(
            plan.tool_dirs().count(),
            lines.iter().filter(|line| line.contains("ToolDir")).count(),
            "{shape}"
        );
    }
}

/// What a run that writes its root's entries leaves out of them, for its
/// mounts to keep read-only: each entry no rule writes
/// as an entry, a flag's or a tool directory's among them, one the facts lack
/// too, a FIFO, and no symlink; and nothing where it writes no entry.
#[test]
fn the_entries_left_out_are_the_mounts_to_keep() {
    let every = ["@sveltejs/kit", "vite", "vitest"];
    let left_out = |inputs: &BoxInputs, facts: &BoxFacts| -> Vec<String> {
        BoxPlan::for_run(inputs, facts)
            .unwrap()
            .left_out()
            .iter()
            .map(|path| path.display().to_string())
            .collect()
    };
    let kept = [
        "/p/.env",
        "/p/.git",
        "/p/.svelte-kit",
        "/p/fifo",
        "/p/gro.policy.json",
        "/p/linked.txt",
        "/p/node_modules",
    ];
    let writing = inputs(true, ToolSet::Check.names(), &every, vec![node()]);
    assert_eq!(left_out(&writing, &facts()), kept);
    // a tool directory the run makes is no entry of the facts
    let mut fresh = facts();
    fresh.entries.retain(|entry| entry.name != ".svelte-kit");
    let mut made = kept.to_vec();
    made.retain(|path| *path != "/p/.svelte-kit");
    made.push("/p/.svelte-kit");
    assert_eq!(left_out(&writing, &fresh), made);
    let check = inputs(false, ToolSet::Check.names(), &every, vec![node()]);
    assert_eq!(left_out(&check, &facts()), [""; 0]);
}

/// Each program of the grants table writes the tool directories its
/// `write` names and no other's, beside what `--allow-run-write=` names for
/// it; a program of the table that names none writes nothing of its own;
/// and a run that starts no program has no write set at all.
#[test]
fn each_program_writes_its_own_tool_directories() {
    let mut check = inputs(
        false,
        &["eslint", "svelte-check", "svelte-kit", "tsc", "vitest"],
        &["@sveltejs/kit", "vite", "vitest"],
        vec![node()],
    );
    check.run_writes = vec![vitest_writes(&[("src", "/p/src")])];
    let plan = BoxPlan::for_run(&check, &facts()).unwrap();
    let dirs = |dirs: &[ToolDir]| dirs.iter().copied().collect::<ToolDirs>();
    let own = |dirs: ToolDirs| ProgramWrites {
        tool_dirs: dirs,
        ..ProgramWrites::NONE
    };
    let kit = dirs(&[ToolDir::SvelteKit, ToolDir::App, ToolDir::ViteTemp]);
    let svelte_check = dirs(&[
        ToolDir::SvelteKitBuild,
        ToolDir::SvelteKitDev,
        ToolDir::SvelteKitTypes,
        ToolDir::ViteTemp,
    ]);
    let vitest = dirs(&[
        ToolDir::SvelteKitDev,
        ToolDir::SvelteKitTypes,
        ToolDir::ViteTemp,
        ToolDir::Vitest,
    ]);
    assert_eq!(
        plan.writes_by_name(),
        BTreeMap::from([
            (
                "node_modules/.bin/svelte-check".to_owned(),
                own(svelte_check)
            ),
            ("node_modules/.bin/svelte-kit".to_owned(), own(kit)),
            (
                "node_modules/.bin/vitest".to_owned(),
                ProgramWrites {
                    tool_dirs: vitest,
                    root: false,
                    run_write: Some(0),
                    toolchains: false,
                }
            ),
        ])
    );
    assert_eq!(
        plan.program_writes(),
        [
            ProgramWrites::NONE,
            own(svelte_check),
            own(kit),
            ProgramWrites {
                tool_dirs: vitest,
                root: false,
                run_write: Some(0),
                toolchains: false,
            },
        ]
    );
    // no program but vitest writes its cache, and none writes what `dev`
    // optimizes beside it
    let writers = |dir: ToolDir| -> Vec<String> {
        plan.writes_by_name()
            .into_iter()
            .filter(|(_, writes)| writes.tool_dirs.contains(dir))
            .map(|(program, _)| program)
            .collect()
    };
    assert_eq!(writers(ToolDir::Vitest), ["node_modules/.bin/vitest"]);
    assert_eq!(
        writers(ToolDir::SvelteKit),
        ["node_modules/.bin/svelte-kit"]
    );
    // and only svelte-check beside `svelte-kit` writes what `vite build` runs
    assert_eq!(
        writers(ToolDir::SvelteKitBuild),
        ["node_modules/.bin/svelte-check"]
    );
    assert_eq!(
        writers(ToolDir::SvelteKitTypes),
        ["node_modules/.bin/svelte-check", "node_modules/.bin/vitest"]
    );
    assert_eq!(writers(ToolDir::App), ["node_modules/.bin/svelte-kit"]);
    check.spawns = false;
    let still = BoxPlan::for_run(&check, &facts()).unwrap();
    assert!(still.writes_by_name().is_empty() && still.program_writes().is_empty());
}

/// A directory `--allow-run-write=` names is written plain, as the tool
/// directories are, where it is one, lies in one or in where a linked
/// `node_modules` leads, or holds one, by whole components; every other
/// keeps the whole write.
#[test]
fn a_run_write_flag_in_a_tool_directory_writes_plain() {
    let run_write = |dirs: &[(&str, &str)], facts: &BoxFacts| -> Vec<String> {
        let mut named = inputs(
            false,
            &["svelte-kit", "vitest"],
            &["@sveltejs/kit", "vite", "vitest"],
            vec![node()],
        );
        named.run_writes = vec![vitest_writes(dirs)];
        render(&BoxPlan::for_run(&named, facts).unwrap())
            .into_iter()
            .filter(|line| line.contains("RunWrite"))
            .collect()
    };
    assert_eq!(
        run_write(
            &[
                (".svelte-kit/generated/dev", "/p/.svelte-kit/generated/dev"),
                (
                    ".svelte-kit/generated/dev/x",
                    "/p/.svelte-kit/generated/dev/x"
                ),
                (".svelte-kit/generated", "/p/.svelte-kit/generated"),
                ("node_modules", "/p/node_modules"),
                (".svelte-kit2", "/p/.svelte-kit2"),
                (".svelte-ki", "/p/.svelte-ki"),
                ("src", "/p/src"),
                ("/elsewhere", "/elsewhere"),
            ],
            &facts()
        ),
        [
            "/ p/.svelte-kit/generated/dev rp req RunWrite(0)",
            "/ p/.svelte-kit/generated/dev/x rp req RunWrite(0)",
            "/ p/.svelte-kit/generated rp req RunWrite(0)",
            "/ p/node_modules rp req RunWrite(0)",
            "/ p/.svelte-kit2 rw req RunWrite(0)",
            "/ p/.svelte-ki rw req RunWrite(0)",
            "/ p/src rw req RunWrite(0)",
            "/ elsewhere rw req RunWrite(0)",
        ]
    );
    // where a linked `node_modules` leads, in it or holding it, and not a
    // sibling of it
    let mut linked = facts();
    linked.node_modules = NodeModules::Link {
        real: "/shared/node_modules".into(),
        present: ToolDirs::EMPTY,
        checkout: true,
        main_checkout: false,
    };
    assert_eq!(
        run_write(
            &[
                ("/shared/node_modules/$app", "/shared/node_modules/$app"),
                ("/shared", "/shared"),
                ("/shared/out", "/shared/out"),
            ],
            &linked
        ),
        [
            "/ shared/node_modules/$app rp req RunWrite(0)",
            "/ shared rp req RunWrite(0)",
            "/ shared/out rw req RunWrite(0)",
        ]
    );
}

/// vitest's own cache is made only where the project declares vitest, not
/// `vite` alone, though `.vite-temp` is.
#[test]
fn vitest_s_cache_is_made_only_for_a_declared_vitest() {
    let plan = BoxPlan::for_run(
        &inputs(false, &["vitest"], &["vite"], vec![node()]),
        &facts(),
    )
    .unwrap();
    let dirs: Vec<ToolDir> = plan.tool_dirs().map(|(dir, _)| dir).collect();
    assert_eq!(dirs, [ToolDir::ViteTemp]);
}

/// Vitest's module cache is in its own tool directory, by absolute path,
/// only where Vitest's box is the table's alone: the run starts vitest,
/// made `node_modules/.vite/vitest` in the project's own `node_modules`, and
/// no `--allow-read=`, `--allow-run-in=`, `--allow-run=` of a program the
/// table doesn't grant, or `--allow-run-write=vitest:` widens its box; a
/// write flag, gro's code's alone, and another program's
/// `--allow-run-write=` leave it.
#[test]
fn vitest_s_module_cache_is_given_only_to_the_table_s_box() {
    let cache = Some(PathBuf::from(
        "/p/node_modules/.vite/vitest/boxed-module-cache",
    ));
    // `test` in a project declaring vitest, with `flags` and `run_writes`
    let test = |flags: &[(DirFlag, &str, &str)], run_writes: Vec<RunWriteGrant>| BoxInputs {
        declared: set(&["vitest"]),
        ..run_writing(false, flags, run_writes)
    };
    let mut linked = facts();
    linked.node_modules = NodeModules::Link {
        real: "/shared/node_modules".into(),
        present: vitest_dirs(),
        checkout: true,
        main_checkout: false,
    };
    let python = named_writes("/usr/bin/python3", "python3", &[("../out", "/out")]);
    for (case, inputs, facts, expected) in [
        ("test", test(&[], Vec::new()), facts(), cache.clone()),
        (
            "a write flag",
            test(&[(DirFlag::Write, "../out", "/out")], Vec::new()),
            facts(),
            cache.clone(),
        ),
        (
            "another program's write flag",
            test(&[], vec![python]),
            facts(),
            cache,
        ),
        (
            "vitest's write flag",
            test(&[], vec![vitest_writes(&[("src", "/p/src")])]),
            facts(),
            None,
        ),
        (
            "a read flag",
            test(&[(DirFlag::Read, "../data", "/data")], Vec::new()),
            facts(),
            None,
        ),
        (
            "a run-in flag",
            test(&[(DirFlag::RunIn, "/opt/x", "/opt/x")], Vec::new()),
            facts(),
            None,
        ),
        (
            "a program a flag grants",
            BoxInputs {
                flag_programs: true,
                ..test(&[], Vec::new())
            },
            facts(),
            None,
        ),
        ("a linked node_modules", test(&[], Vec::new()), linked, None),
        (
            "vitest undeclared",
            BoxInputs {
                declared: set(&["vite"]),
                ..test(&[], Vec::new())
            },
            facts(),
            None,
        ),
        (
            "no vitest",
            BoxInputs {
                tools: table_tools(&["svelte-kit"]),
                ..test(&[], Vec::new())
            },
            facts(),
            None,
        ),
        (
            "no program",
            BoxInputs {
                spawns: false,
                programs: Vec::new(),
                ..test(&[], Vec::new())
            },
            facts(),
            None,
        ),
    ] {
        let plan = BoxPlan::for_run(&inputs, &facts).unwrap();
        assert_eq!(plan.vitest_module_cache(), expected, "{case}");
    }
}

/// `check` with the grant flags `flags`, each resolved to its real path.
fn flagged(flags: &[(DirFlag, &str, &str)]) -> BoxInputs {
    BoxInputs {
        flags: flags
            .iter()
            .map(|&(flag, dir, real)| GrantedFlagDir {
                flag,
                dir: dir.to_owned(),
                real: real.into(),
            })
            .collect(),
        ..inputs(false, &[], &[], Vec::new())
    }
}

/// A read flag reads by real path, a run-in flag reads and executes, a
/// write flag writes beneath `/`, an excluded entry included, and one
/// naming the root by any spelling is the per-entry set.
#[test]
fn grant_flags_widen_the_box() {
    for (case, inputs, added) in [
        (
            "read",
            flagged(&[(DirFlag::Read, "../data", "/data")]),
            vec!["real /data r req Flag(Read)"],
        ),
        (
            "run-in",
            flagged(&[(DirFlag::RunIn, "/opt/x", "/opt/x")]),
            vec!["real /opt/x rx req Flag(RunIn)"],
        ),
        (
            "write beside",
            flagged(&[(DirFlag::Write, "../out", "/out")]),
            vec!["/ out rw req Flag(Write)"],
        ),
        (
            "write an excluded entry",
            flagged(&[(DirFlag::Write, ".git", "/p/.git")]),
            vec!["/ p/.git rw req Flag(Write)"],
        ),
    ] {
        let plan = BoxPlan::for_run(&inputs, &facts()).unwrap();
        let mut lines = expected(false, &[]);
        lines.splice(
            lines.len() - 2..lines.len() - 2,
            added.iter().map(|&line| line.to_owned()),
        );
        assert_eq!(render(&plan), lines, "{case}");
    }
    for spelling in [".", "./", "../p"] {
        let plan = BoxPlan::for_run(&flagged(&[(DirFlag::Write, spelling, "/p")]), &facts());
        assert_eq!(
            render(&plan.unwrap()),
            expected(false, &[ENTRIES]),
            "{spelling}"
        );
    }
}

/// A write flag above the root, a script `node` no run-in flag admits, a
/// `node_modules` symlink above the root, and a run that writes its root's
/// entries where the root is `/` are refused; a read or run-in flag above the
/// root isn't, nor a run at `/` that writes nothing there but its tool
/// directories or what a flag names.
#[test]
fn the_plan_refuses_what_no_box_holds() {
    let shim = ProgramFile::Node {
        found: "/h/.asdf/shims/node".into(),
        real: "/h/.asdf/shims/node".into(),
        script: true,
    };
    let mut run_in = flagged(&[(DirFlag::RunIn, "~/.asdf", "/h/.asdf")]);
    run_in.programs = vec![shim.clone()];
    run_in.spawns = true;
    run_in.needs = git_needs();
    let mut read = flagged(&[(DirFlag::Read, "~/.asdf", "/h/.asdf")]);
    read.programs = vec![shim.clone()];
    read.spawns = true;
    read.needs = git_needs();
    // a `node` found through a link of its own, whose real path the
    // run-in flag covers
    let mut linked_shim = run_in.clone();
    linked_shim.programs = vec![ProgramFile::Node {
        found: "/h/bin/node".into(),
        real: "/h/.asdf/shims/node".into(),
        script: true,
    }];
    let mut deep = flagged(&[(DirFlag::Write, "~", "/h")]);
    deep.root = "/h/dev/p".into();
    let mut nested = inputs(false, &[], &[], Vec::new());
    nested.root = "/w/node_modules/p".into();
    // each run at `/`: the entries written by its closure or a flag's root,
    // then none of them
    let at_root = |mut inputs: BoxInputs| {
        inputs.root = "/".into();
        inputs
    };
    let linked = |real: &str| {
        let mut linked = facts();
        linked.node_modules = NodeModules::Link {
            real: real.into(),
            present: ToolDirs::EMPTY,
            checkout: true,
            main_checkout: false,
        };
        linked
    };
    for (case, inputs, facts, refusal) in [
        (
            "write ..",
            flagged(&[(DirFlag::Write, "..", "/")]),
            facts(),
            Some(PlanRefusal::WriteAboveRoot {
                program: None,
                dir: "..".into(),
                real: "/".into(),
            }),
        ),
        (
            "read ..",
            flagged(&[(DirFlag::Read, "..", "/")]),
            facts(),
            None,
        ),
        (
            "run-in ..",
            flagged(&[(DirFlag::RunIn, "..", "/")]),
            facts(),
            None,
        ),
        (
            "a script node",
            inputs(false, &["vitest"], &[], vec![shim]),
            facts(),
            Some(PlanRefusal::ScriptNode {
                found: "/h/.asdf/shims/node".into(),
            }),
        ),
        ("a script node a run-in flag admits", run_in, facts(), None),
        (
            "a script node a read flag doesn't admit",
            read,
            facts(),
            Some(PlanRefusal::ScriptNode {
                found: "/h/.asdf/shims/node".into(),
            }),
        ),
        (
            "a script node found through a link, admitted by its real path",
            linked_shim,
            facts(),
            None,
        ),
        (
            "write an ancestor but /",
            deep,
            facts(),
            Some(PlanRefusal::WriteAboveRoot {
                program: None,
                dir: "~".into(),
                real: "/h".into(),
            }),
        ),
        (
            "node_modules to /",
            inputs(false, &[], &[], Vec::new()),
            linked("/"),
            Some(PlanRefusal::NodeModulesLink { real: "/".into() }),
        ),
        (
            "node_modules to a node_modules holding the project",
            nested,
            linked("/w/node_modules"),
            Some(PlanRefusal::NodeModulesLink {
                real: "/w/node_modules".into(),
            }),
        ),
        (
            "node_modules into the home directory",
            inputs(false, &[], &[], Vec::new()),
            linked("/h/.ssh"),
            Some(PlanRefusal::NodeModulesLink {
                real: "/h/.ssh".into(),
            }),
        ),
        (
            "node_modules into the project",
            inputs(false, &[], &[], Vec::new()),
            linked("/p/.git"),
            Some(PlanRefusal::NodeModulesLink {
                real: "/p/.git".into(),
            }),
        ),
        (
            "node_modules named so, inside the project",
            inputs(false, &[], &[], Vec::new()),
            linked("/p/src/node_modules"),
            Some(PlanRefusal::NodeModulesLink {
                real: "/p/src/node_modules".into(),
            }),
        ),
        (
            "another checkout's node_modules",
            inputs(false, &[], &[], Vec::new()),
            linked("/h/dev/q/node_modules"),
            None,
        ),
        (
            "the root at /, its entries written by the closure",
            at_root(inputs(true, &[], &[], Vec::new())),
            facts(),
            Some(PlanRefusal::WritesFilesystemRoot),
        ),
        (
            "the root at /, named by a write flag",
            at_root(flagged(&[(DirFlag::Write, ".", "/")])),
            facts(),
            Some(PlanRefusal::WritesFilesystemRoot),
        ),
        (
            "the root at /, named by a program's write flag",
            at_root(run_writing(false, &[], vec![vitest_writes(&[(".", "/")])])),
            facts(),
            Some(PlanRefusal::WritesFilesystemRoot),
        ),
        (
            "the root at /, a tool's directories written",
            at_root(inputs(false, &["vitest"], &[], Vec::new())),
            facts(),
            None,
        ),
        (
            "the root at /, a directory in it named by a write flag",
            at_root(flagged(&[(DirFlag::Write, "srv", "/srv")])),
            facts(),
            None,
        ),
    ] {
        assert_eq!(BoxPlan::for_run(&inputs, &facts).err(), refusal, "{case}");
    }
    assert_eq!(
        PlanRefusal::WritesFilesystemRoot.to_string(),
        "the project's root is /, which the kernel box can't mount for the run; run from a \
         directory below it"
    );
}

/// A `node_modules` that is a symlink is followed: read, and read and
/// executed for a run that may start a program, at its real path, with a
/// note naming where it leads. No tool directory is made there, whatever
/// flag names it: `--allow-write=` naming it, or a directory holding it, is
/// gro's own code's alone, and a program writes there only by a rule
/// `--allow-run-write=` makes for it, which the note names.
#[test]
fn a_symlinked_node_modules_is_followed() {
    let mut linked = facts();
    linked.node_modules = NodeModules::Link {
        real: "/shared/node_modules".into(),
        present: ToolDirs::EMPTY,
        checkout: true,
        main_checkout: false,
    };
    let kit = || {
        inputs(
            false,
            &["svelte-kit", "vitest"],
            &["@sveltejs/kit", "vite", "vitest"],
            vec![node()],
        )
    };
    // neither tool's directories are there yet, so each flag names the
    // target itself
    let none_writes = "note: node_modules is a symlink to /shared/node_modules, which the box \
                       follows to read and execute, and no tool writes in it; that checkout's \
                       own commands run what a tool writes there, and this command's tools \
                       write there with: fgro check \
                       '--allow-run-write=svelte-kit:/shared/node_modules' \
                       '--allow-run-write=vitest:/shared/node_modules' --no-lint";
    // no flag: read and execute alone, the project's own tool directories
    // made, SvelteKit's and vitest's own beneath `.svelte-kit`, none in the
    // link's target
    let plan = BoxPlan::for_run(&kit(), &linked).unwrap();
    let rendered = render(&plan);
    assert_eq!(rendered[1], "real /shared/node_modules rx req NodeModules");
    assert!(
        !rendered.iter().any(|line| line.contains("node_modules/")),
        "{rendered:#?}"
    );
    assert!(
        rendered
            .iter()
            .any(|line| line.contains("ToolDir(SvelteKit)"))
    );
    assert_eq!(plan.note(check_command).as_deref(), Some(none_writes));
    // a write flag naming it, or a directory holding it: its rule, gro's
    // own code's, written plain, and no tool directory there
    for (dir, real) in [
        ("../shared/node_modules", "/shared/node_modules"),
        ("/shared", "/shared"),
    ] {
        let mut flagged = kit();
        flagged.flags = vec![GrantedFlagDir {
            flag: DirFlag::Write,
            dir: dir.to_owned(),
            real: real.into(),
        }];
        let plan = BoxPlan::for_run(&flagged, &linked).unwrap();
        let rendered = render(&plan);
        assert!(
            rendered
                .iter()
                .any(|line| *line == format!("/ {} rp req Flag(Write)", &real[1..])),
            "{dir}: {rendered:#?}"
        );
        assert!(
            !rendered
                .iter()
                .any(|line| line.contains("ToolDir(App)") || line.contains("ToolDir(Vite")),
            "{dir}: {rendered:#?}"
        );
        assert_eq!(plan.tool_dirs().count(), 3, "{dir}: {rendered:#?}");
        assert_eq!(
            plan.note(check_command).as_deref(),
            Some(none_writes),
            "{dir}"
        );
    }
    // `--allow-run-write=` naming it, a directory in it, or one holding it,
    // for one program: that program's rule, no tool directory, and the note
    // names each program writing there, once and sorted, then the flags for
    // the rest, by the program's identity, whatever name the flag gave it
    let rest = "; that checkout's own commands run what a tool writes there, and the rest of \
                this command's tools write there with: fgro check \
                '--allow-run-write=svelte-kit:/shared/node_modules' --no-lint";
    for (case, run_writes, writers) in [
        (
            "its target",
            vec![vitest_writes(&[(
                "/shared/node_modules",
                "/shared/node_modules",
            )])],
            Some(("vitest writes", rest)),
        ),
        (
            "a directory holding it",
            vec![vitest_writes(&[("/shared", "/shared")])],
            Some(("vitest writes", rest)),
        ),
        (
            "directories in it, two programs",
            vec![
                vitest_writes(&[
                    ("/shared/node_modules/.vite", "/shared/node_modules/.vite"),
                    (
                        "/shared/node_modules/.vite-temp",
                        "/shared/node_modules/.vite-temp",
                    ),
                ]),
                named_writes(
                    "node_modules/.bin/svelte-kit",
                    "svelte-kit",
                    &[("/shared/node_modules/$app", "/shared/node_modules/$app")],
                ),
            ],
            Some(("svelte-kit and vitest write", "")),
        ),
        (
            "its target as typed through a path that isn't its real one",
            vec![vitest_writes(&[(
                "../shared/node_modules",
                "/shared/node_modules",
            )])],
            Some(("vitest writes", rest)),
        ),
        (
            "one program by two names, by the first",
            vec![RunWriteGrant {
                dirs: vec![
                    RunWriteDir {
                        named: "node_modules/.bin/vitest".to_owned(),
                        dir: "/shared/node_modules/.vite".to_owned(),
                        real: "/shared/node_modules/.vite".into(),
                    },
                    RunWriteDir {
                        named: "vitest".to_owned(),
                        dir: "/shared/node_modules/.vite-temp".to_owned(),
                        real: "/shared/node_modules/.vite-temp".into(),
                    },
                ],
                ..vitest_writes(&[])
            }],
            Some(("node_modules/.bin/vitest writes", rest)),
        ),
        (
            "a directory elsewhere",
            vec![vitest_writes(&[("out", "/p/out")])],
            None,
        ),
        (
            "a sibling of its target",
            vec![vitest_writes(&[("/shared/out", "/shared/out")])],
            None,
        ),
    ] {
        let mut named = kit();
        named.run_writes = run_writes;
        let plan = BoxPlan::for_run(&named, &linked).unwrap();
        let rendered = render(&plan);
        assert!(
            rendered.iter().any(|line| line.contains("RunWrite(")),
            "{case}: {rendered:#?}"
        );
        assert_eq!(plan.tool_dirs().count(), 3, "{case}: {rendered:#?}");
        let expected = writers.map_or_else(
            || none_writes.to_owned(),
            |(writers, rest)| {
                format!(
                    "note: node_modules is a symlink to /shared/node_modules, which the box \
                     follows to read and execute, and of the tools only {writers} in it, where \
                     --allow-run-write= names{rest}"
                )
            },
        );
        assert_eq!(plan.note(check_command), Some(expected), "{case}");
    }
    // under a command whose closure writes the root, a program's directory
    // where the link leads is outside the project, never the corner's
    let mut gen_named = kit();
    gen_named.writes_root = true;
    gen_named.run_writes = vec![vitest_writes(&[(
        "/shared/node_modules",
        "/shared/node_modules",
    )])];
    let named_plan = BoxPlan::for_run(&gen_named, &linked).unwrap();
    let rendered = render(&named_plan);
    assert!(
        rendered.contains(&"/ shared/node_modules rp req RunWrite(0)".to_owned()),
        "{rendered:#?}"
    );
    assert!(
        !rendered
            .iter()
            .any(|line| line.starts_with("project node_modules")),
        "{rendered:#?}"
    );
    assert_eq!(
        plan.node_modules_link(),
        Some(std::path::Path::new("/shared/node_modules"))
    );
    // read alone for a run that starts nothing, as its note says
    let plan = BoxPlan::for_run(&inputs(true, &[], &[], Vec::new()), &linked).unwrap();
    assert_eq!(
        render(&plan)[1],
        "real /shared/node_modules r req NodeModules"
    );
    assert_eq!(
        plan.note(check_command).as_deref(),
        Some(
            "note: node_modules is a symlink to /shared/node_modules, which the box follows to \
             read"
        )
    );
    // and for one whose realm has a temporary directory but starts nothing
    let mut temp_only = inputs(true, &[], &[], Vec::new());
    temp_only.temp = true;
    let plan = BoxPlan::for_run(&temp_only, &linked).unwrap();
    assert_eq!(
        plan.note(check_command).as_deref(),
        Some(
            "note: node_modules is a symlink to /shared/node_modules, which the box follows to \
             read"
        )
    );
}

/// Where a linked `node_modules` leads into a checkout, the note names the
/// command again with a flag for each of the command's tools that writes a
/// tool directory there the declared dependencies call for, quoted for a
/// shell: its directories where all of them are there, else the target
/// itself; a target that's no checkout's, one a shell or the flag would
/// read otherwise, a command with no such tool, and a command line with no
/// command word get the flag's shape alone.
#[test]
fn a_linked_node_modules_note_names_each_tool_s_flag() {
    let note_in = |target: &str,
                   present: ToolDirs,
                   checkout: bool,
                   declared: &[&str],
                   tools: &[&str],
                   command: &dyn Fn(&[String]) -> Option<String>| {
        let mut linked = facts();
        linked.node_modules = NodeModules::Link {
            real: target.into(),
            present,
            checkout,
            main_checkout: false,
        };
        let inputs = inputs(false, tools, declared, vec![node()]);
        BoxPlan::for_run(&inputs, &linked)
            .unwrap()
            .note(command)
            .unwrap()
    };
    let note = |target: &str, present: ToolDirs, declared: &[&str], tools: &[&str]| {
        note_in(target, present, true, declared, tools, &check_command)
    };
    let all = [ToolDir::App, ToolDir::ViteTemp, ToolDir::Vitest]
        .into_iter()
        .collect::<ToolDirs>();
    let declared = ["@sveltejs/kit", "vite", "vitest"];
    let tools = ["svelte-check", "svelte-kit", "vitest"];
    let head = |target: &str| {
        format!(
            "note: node_modules is a symlink to {target}, which the box follows to read and \
             execute, and no tool writes in it"
        )
    };
    let with = "; that checkout's own commands run what a tool writes there, and this command's \
                tools write there with: fgro check ";
    let t = "/w/main/node_modules";
    assert_eq!(
        note(t, all, &declared, &tools),
        format!(
            "{}{with}'--allow-run-write=svelte-check:{t}/.vite-temp' \
             '--allow-run-write=svelte-kit:{t}/$app,{t}/.vite-temp' \
             '--allow-run-write=vitest:{t}/.vite-temp,{t}/.vite/vitest' --no-lint",
            head(t)
        )
    );
    // one of a tool's directories missing: the target, which exists
    let app = std::iter::once(ToolDir::App).collect::<ToolDirs>();
    assert_eq!(
        note(t, app, &declared, &tools),
        format!(
            "{}{with}'--allow-run-write=svelte-check:{t}' '--allow-run-write=svelte-kit:{t}' \
             '--allow-run-write=vitest:{t}' --no-lint",
            head(t)
        )
    );
    // only what the declared dependencies call for
    assert_eq!(
        note(t, all, &["@sveltejs/kit"], &tools),
        format!(
            "{}{with}'--allow-run-write=svelte-kit:{t}/$app' --no-lint",
            head(t)
        )
    );
    let shape = ": --allow-run-write=<program>:<dirs> naming where it leads lets that tool write \
                 there";
    for target in [
        "/w/it's/node_modules",
        "/w/a,b/node_modules",
        "/w/a\\b/node_modules",
        "/w/caf\u{e9}/node_modules",
        "/w/a\u{200b}b/node_modules",
        "/w/a\tb/node_modules",
    ] {
        assert_eq!(
            note(target, all, &declared, &tools),
            format!("{}{shape}", head(target)),
            "{target:?}"
        );
    }
    assert_eq!(note(t, all, &declared, &[]), format!("{}{shape}", head(t)));
    // no `package.json` beside it, like a global npm prefix's
    // `lib/node_modules`: no checkout, so no flags to paste
    assert_eq!(
        note_in(t, all, false, &declared, &tools, &check_command),
        format!("{}{shape}", head(t))
    );
    // no command word to put the flags after
    assert_eq!(
        note_in(t, all, true, &declared, &tools, &|_| None),
        format!("{}{shape}", head(t))
    );
}

/// A command line `check --no-lint` rendered with `flags`, the grant flags
/// after its command word, as the CLI renders the whole command.
#[expect(clippy::unnecessary_wraps, reason = "the shape `BoxPlan::note` takes")]
fn check_command(flags: &[String]) -> Option<String> {
    Some(format!("fgro check {} --no-lint", flags.join(" ")))
}

/// The program `program`, named `named` on the command line, with the
/// directories `dirs` lists for it, each as written and its real path.
fn named_writes(program: &str, named: &str, dirs: &[(&str, &str)]) -> RunWriteGrant {
    RunWriteGrant {
        program: program.to_owned(),
        dirs: dirs
            .iter()
            .map(|&(dir, real)| RunWriteDir {
                named: named.to_owned(),
                dir: dir.to_owned(),
                real: real.into(),
            })
            .collect(),
    }
}

/// The rule that holds the temporary directory a spawning run makes its
/// private directory in: a flag on its parent, on the directory itself, on
/// `/`, a read or run-in flag, never a write flag, whose directory no
/// program takes, and the project's own read, compared by components, so `/tmpx`
/// holds nothing of `/tmp`, nor `/tmp/a` of `/tmp`; the system's rules hold
/// none of `/tmp`'s, and the private directory's own rule is never one.
#[test]
fn a_rule_holding_the_temporary_directory_is_found() {
    let spawning = |flags: &[(DirFlag, &str, &str)]| BoxInputs {
        spawns: true,
        needs: git_needs(),
        programs: vec![node()],
        ..flagged(flags)
    };
    let holding = |flags: &[(DirFlag, &str, &str)], dir: &str| {
        BoxPlan::for_run(&spawning(flags), &facts())
            .unwrap()
            .holding(std::path::Path::new(dir))
    };
    let flag = |flag| Some((PathBuf::from("/tmp"), RuleSource::Flag(flag)));
    assert_eq!(
        holding(&[(DirFlag::Read, "/tmp", "/tmp")], "/tmp/base"),
        flag(DirFlag::Read)
    );
    assert_eq!(
        holding(&[(DirFlag::Read, "/tmp", "/tmp")], "/tmp"),
        flag(DirFlag::Read)
    );
    assert_eq!(
        holding(&[(DirFlag::RunIn, "/tmp", "/tmp")], "/tmp"),
        flag(DirFlag::RunIn)
    );
    // a write flag's directory is gro's own code's, which no program takes
    assert_eq!(holding(&[(DirFlag::Write, "/tmp", "/tmp")], "/tmp"), None);
    assert_eq!(
        holding(&[(DirFlag::Read, "/", "/")], "/tmp"),
        Some((PathBuf::from("/"), RuleSource::Flag(DirFlag::Read)))
    );
    assert_eq!(holding(&[(DirFlag::Read, "/tmpx", "/tmpx")], "/tmp"), None);
    assert_eq!(holding(&[(DirFlag::Read, "/tmp", "/tmp")], "/tmpx"), None);
    assert_eq!(
        holding(&[(DirFlag::Read, "/tmp/a", "/tmp/a")], "/tmp"),
        None
    );
    assert_eq!(holding(&[], "/tmp"), None);
    assert_eq!(
        holding(&[], "/p/src"),
        Some((PathBuf::from("/p/."), RuleSource::Project))
    );
    // `--allow-temp`'s private directory is the run's alone
    let temp = BoxInputs {
        temp: true,
        ..spawning(&[])
    };
    let plan = BoxPlan::for_run(&temp, &facts()).unwrap();
    assert!(plan.private_temp());
    assert_eq!(plan.holding(std::path::Path::new("/tmp")), None);
}

/// The program `node_modules/.bin/vitest`, a tool of the table, with the
/// directories `dirs` lists for it, each as written and its real path.
fn vitest_writes(dirs: &[(&str, &str)]) -> RunWriteGrant {
    RunWriteGrant {
        program: "node_modules/.bin/vitest".to_owned(),
        dirs: dirs
            .iter()
            .map(|&(dir, real)| RunWriteDir {
                named: "vitest".to_owned(),
                dir: dir.to_owned(),
                real: real.into(),
            })
            .collect(),
    }
}

/// A run of `test`, or of a command whose closure writes the root when
/// `writes`, with the write flags `flags` and `--allow-run-write=` naming
/// `run_writes`.
fn run_writing(
    writes: bool,
    flags: &[(DirFlag, &str, &str)],
    run_writes: Vec<RunWriteGrant>,
) -> BoxInputs {
    BoxInputs {
        writes_root: writes,
        spawns: true,
        needs: git_needs(),
        programs: vec![node()],
        run_writes,
        tools: table_tools(&["vitest"]),
        ..flagged(flags)
    }
}

/// The tool directories the carried table's vitest writes.
fn vitest_dirs() -> ToolDirs {
    table_tools(&["vitest"])["node_modules/.bin/vitest"].tool_dirs
}

/// A directory `--allow-run-write=` names that holds the root is refused,
/// naming the flag as written; where gro's own code writes the whole
/// project, by the closure or a write flag naming the root, one under a
/// dot-entry or `node_modules` by its real path is refused unless a write
/// flag names it or a directory holding it short of the root.
#[test]
fn the_plan_refuses_a_run_write_flag_gro_s_code_would_write_through() {
    let refused = |inputs: &BoxInputs| BoxPlan::for_run(inputs, &facts()).err();
    assert_eq!(
        refused(&run_writing(
            false,
            &[],
            vec![vitest_writes(&[("..", "/")])]
        )),
        Some(PlanRefusal::WriteAboveRoot {
            program: Some("vitest".to_owned()),
            dir: "..".to_owned(),
            real: "/".into(),
        })
    );
    let above = refused(&run_writing(
        false,
        &[],
        vec![vitest_writes(&[("../..", "/")])],
    ))
    .unwrap();
    assert_eq!(
        above.to_string(),
        "--allow-run-write=vitest:../.. names /, which holds the project, and no kernel rule \
         beneath it can leave the project's .git and node_modules out: name directories inside \
         the project or beside it"
    );
    let corner = |dir: &str| PlanRefusal::RealmWritesProgramDir {
        program: "vitest".to_owned(),
        dir: dir.to_owned(),
        cause: RootWriter::Closure,
    };
    for (dir, real) in [
        (".git", "/p/.git"),
        (".git/hooks", "/p/.git/hooks"),
        ("node_modules", "/p/node_modules"),
        ("node_modules/.cache", "/p/node_modules/.cache"),
        (".svelte-kit", "/p/.svelte-kit"),
        // a top-level symlink to `.git`, by its real path
        ("out", "/p/.git"),
    ] {
        assert_eq!(
            refused(&run_writing(true, &[], vec![vitest_writes(&[(dir, real)])])),
            Some(corner(dir)),
            "{dir}"
        );
        // with no write on the root by gro's code it's honored
        assert_eq!(
            refused(&run_writing(
                false,
                &[],
                vec![vitest_writes(&[(dir, real)])]
            )),
            None,
            "{dir}"
        );
        // a write flag naming it, or a directory holding it short of the
        // root, puts both on the command line
        assert_eq!(
            refused(&run_writing(
                true,
                &[(DirFlag::Write, dir, real)],
                vec![vitest_writes(&[(dir, real)])]
            )),
            None,
            "{dir}"
        );
    }
    assert_eq!(
        refused(&run_writing(
            true,
            &[(DirFlag::Write, "node_modules", "/p/node_modules")],
            vec![vitest_writes(&[(
                "node_modules/.cache",
                "/p/node_modules/.cache"
            )])]
        )),
        None
    );
    // the root itself, an ordinary entry, and a directory outside the
    // project aren't the corner's
    for (dir, real) in [
        (".", "/p"),
        ("src", "/p/src"),
        ("../.x", "/.x"),
        ("lib", "/o/node_modules/x"),
    ] {
        assert_eq!(
            refused(&run_writing(true, &[], vec![vitest_writes(&[(dir, real)])])),
            None,
            "{dir}"
        );
    }
    // a write flag naming the root makes gro's code write it, under any
    // command, and is named as written
    assert_eq!(
        refused(&run_writing(
            false,
            &[(DirFlag::Write, "./", "/p")],
            vec![vitest_writes(&[(".git", "/p/.git")])]
        )),
        Some(PlanRefusal::RealmWritesProgramDir {
            program: "vitest".to_owned(),
            dir: ".git".to_owned(),
            cause: RootWriter::Flag("./".to_owned()),
        })
    );
    // the message, with and without the command's name
    let refusal = corner(".git");
    assert_eq!(
        refusal.message(Some("fgro gen"), GRO_CODE),
        "--allow-run-write=vitest:.git would let Gro's own code write .git as well, since fgro \
         gen writes the project and only the kernel box keeps it out of .git, node_modules, and \
         the dot-entries: add --allow-write=.git to grant it to both"
    );
    assert!(
        refusal
            .to_string()
            .contains("since the command writes the project")
    );
}

/// A rule `--allow-run-write=` makes on the OS's temporary directory, or
/// one holding it, is found holding it, since its program takes it; the
/// program boxes of the run are one writing nothing and each program's own.
#[test]
fn a_run_write_flag_holding_the_temporary_directory_is_found() {
    let plan = BoxPlan::for_run(
        &run_writing(false, &[], vec![vitest_writes(&[("/tmp", "/tmp")])]),
        &facts(),
    )
    .unwrap();
    assert_eq!(
        plan.holding(std::path::Path::new("/tmp/base")),
        Some((PathBuf::from("/tmp"), RuleSource::RunWrite(0)))
    );
    assert_eq!(
        plan.program_writes(),
        [
            ProgramWrites::NONE,
            ProgramWrites {
                tool_dirs: vitest_dirs(),
                root: false,
                run_write: Some(0),
                toolchains: false,
            }
        ]
    );
    // one naming the root writes its entries; a run that starts nothing
    // has no program to write anything
    let rooted = BoxPlan::for_run(
        &run_writing(false, &[], vec![vitest_writes(&[(".", "/p")])]),
        &facts(),
    )
    .unwrap();
    assert_eq!(
        rooted.program_writes()[1],
        ProgramWrites {
            tool_dirs: vitest_dirs(),
            root: true,
            run_write: Some(0),
            toolchains: false,
        }
    );
    let still = BoxInputs {
        spawns: false,
        programs: Vec::new(),
        ..run_writing(false, &[], vec![vitest_writes(&[("/tmp", "/tmp")])])
    };
    assert_eq!(
        BoxPlan::for_run(&still, &facts()).unwrap().program_writes(),
        []
    );
}

/// A spawning run that may not start git reads none of git's files outside
/// the project and isn't refused when they can't be read.
#[test]
fn git_s_files_hang_on_git() {
    let mut cargo = inputs(
        false,
        &[],
        &[],
        vec![ProgramFile::Direct {
            real: "/usr/bin/cargo".into(),
        }],
    );
    cargo.needs = RunNeeds::default();
    let plan = BoxPlan::for_run(&cargo, &facts()).unwrap();
    let lines = render(&plan);
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("GitHome") || line.contains("GitDir")),
        "{lines:#?}"
    );
    let faulty = BoxFacts {
        git_fault: Some(crate::confine::git::GitFault {
            path: "/h/.gitconfig".into(),
            why: "unreadable".to_owned(),
            read: crate::confine::git::GitRead::Home,
        }),
        ..facts()
    };
    assert!(BoxPlan::for_run(&cargo, &faulty).is_ok());
    cargo.needs = git_needs();
    assert!(matches!(
        BoxPlan::for_run(&cargo, &faulty),
        Err(PlanRefusal::Git(_))
    ));
}

/// The root of an entry in no project gets no rule of its own, its
/// loader's reads served from before the box, so nothing a spawning run
/// starts reads it, unless a read or run-in flag names it, or
/// `--allow-run-write=` names it for that program, which reads it then; a
/// write flag naming it reads the root itself for the run alone; a
/// project's root reaches every program's box.
#[test]
fn an_unbounded_root_reaches_no_program_unless_a_flag_names_it() {
    let loose = |flags: &[(DirFlag, &str, &str)]| BoxInputs {
        unbounded: true,
        spawns: true,
        programs: vec![ProgramFile::Direct {
            real: "/usr/bin/cat".into(),
        }],
        ..flagged(flags)
    };
    let holding = |inputs: &BoxInputs| {
        BoxPlan::for_run(inputs, &facts())
            .unwrap()
            .holding(std::path::Path::new("/p/src"))
    };
    let plan = BoxPlan::for_run(&loose(&[]), &facts()).unwrap();
    assert!(
        !render(&plan)
            .iter()
            .any(|line| line.starts_with("project . ")),
        "{:#?}",
        render(&plan)
    );
    let written = BoxPlan::for_run(&loose(&[(DirFlag::Write, ".", "/p")]), &facts()).unwrap();
    assert!(
        render(&written).contains(&"project . r req UnboundedRoot".to_owned()),
        "{:#?}",
        render(&written)
    );
    assert_eq!(holding(&loose(&[])), None);
    for flag in [DirFlag::Read, DirFlag::RunIn] {
        assert_eq!(
            holding(&loose(&[(flag, ".", "/p")])),
            Some((PathBuf::from("/p"), RuleSource::Flag(flag)))
        );
    }
    // a write flag's directory is gro's own code's
    assert_eq!(holding(&loose(&[(DirFlag::Write, ".", "/p")])), None);
    let writes_root = ProgramWrites {
        root: true,
        run_write: Some(0),
        ..ProgramWrites::NONE
    };
    for (source, writes, granted) in [
        (RuleSource::UnboundedRoot, ProgramWrites::NONE, None),
        (RuleSource::UnboundedRoot, writes_root, Some(Rights::READ)),
        (RuleSource::Project, ProgramWrites::NONE, Some(Rights::READ)),
    ] {
        assert_eq!(
            crate::confine::program::program_rights(source, Rights::READ, writes),
            granted,
            "{source:?} {writes:?}"
        );
    }
    let bounded = BoxInputs {
        unbounded: false,
        ..loose(&[])
    };
    assert_eq!(
        holding(&bounded),
        Some((PathBuf::from("/p/."), RuleSource::Project))
    );
}

/// Beside an entry in no project, which resolves no package, the box reads
/// no `node_modules`: not where a symlinked one leads, which it neither
/// notes nor refuses whatever it leads to, nor the link closure, nor the
/// directory a run that may start a program reads; a project's are read.
#[test]
fn an_unbounded_root_s_node_modules_gets_no_rule() {
    let spawning = |unbounded| BoxInputs {
        unbounded,
        ..inputs(
            false,
            &[],
            &[],
            vec![ProgramFile::Direct {
                real: "/usr/bin/cat".into(),
            }],
        )
    };
    let reads_node_modules = |lines: &[String]| {
        lines.iter().any(|line| {
            line.contains("NodeModules") || line.contains("Linked") || line.contains("/elsewhere")
        })
    };
    let plan = BoxPlan::for_run(&spawning(true), &facts()).unwrap();
    assert!(!reads_node_modules(&render(&plan)), "{:#?}", render(&plan));
    let plan = BoxPlan::for_run(&spawning(false), &facts()).unwrap();
    assert!(reads_node_modules(&render(&plan)), "{:#?}", render(&plan));
    for real in ["/c/node_modules", "/h/.ssh"] {
        let linked = BoxFacts {
            node_modules: NodeModules::Link {
                real: real.into(),
                present: ToolDirs::EMPTY,
                checkout: true,
                main_checkout: false,
            },
            ..facts()
        };
        let plan = BoxPlan::for_run(&spawning(true), &linked).unwrap();
        assert!(!reads_node_modules(&render(&plan)), "{:#?}", render(&plan));
        assert_eq!(plan.node_modules_link(), None);
        assert_eq!(plan.note(|_| None), None);
    }
    let odd = BoxFacts {
        node_modules: NodeModules::Link {
            real: "/h/.ssh".into(),
            present: ToolDirs::EMPTY,
            checkout: false,
            main_checkout: false,
        },
        ..facts()
    };
    assert!(matches!(
        BoxPlan::for_run(&spawning(false), &odd),
        Err(PlanRefusal::NodeModulesLink { .. })
    ));
}
