//! The box's reading of git's home config held to git itself: in a scratch
//! home, each case's configs, includes, and named files, the files git says
//! it reads (the global scope of `git config --list --show-scope
//! --show-origin --includes`, the source `git check-ignore -v` names for
//! `core.excludesFile`, and `git config --type=path` for
//! `core.attributesFile`) against what `git::home_files` says the box reads
//! (`BoxFacts::git_home`).
//!
//! The box reads more than git does on purpose, each file declared with
//! why: an include under a condition git finds false here (the box follows
//! every condition), a default config a set variable overrides (a program
//! the run starts reads it when the variable doesn't reach it), the
//! defaults of `core.excludesFile` and `core.attributesFile` in git's
//! directories, and the named files, which git's config listing never
//! names as origins. Git names a config only where it holds a key, so each
//! config here holds one.
//!
//! It runs `git` from `PATH`, and fails where there's none, naming it: the
//! check this holds would otherwise stop gating unseen.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::Scratch;
use crate::confine::needs::{NeededProgram, RunNeeds};
use crate::confine::plan::{BoxFacts, BoxInputs};

/// The needs of a run that may start git and no other program with a row.
fn git_needs() -> RunNeeds {
    RunNeeds {
        reads: [NeededProgram::Git].into(),
        ..RunNeeds::default()
    }
}

/// A case's home, with `XDG_CONFIG_HOME` and `GIT_CONFIG_GLOBAL` where set.
struct Case<'a> {
    name: &'a str,
    xdg_config_home: Option<PathBuf>,
    config_global: Option<PathBuf>,
}

/// `git` at `project` under the case's home `home`, `GIT_CONFIG_NOSYSTEM`
/// set and nothing else of the test's environment but `PATH`.
fn git(project: &Path, home: &Path, case: &Case<'_>) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(project)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C");
    if let Some(xdg) = &case.xdg_config_home {
        command.env("XDG_CONFIG_HOME", xdg);
    }
    if let Some(global) = &case.config_global {
        command.env("GIT_CONFIG_GLOBAL", global);
    }
    command
}

/// The stdout of `command`, which must succeed.
fn output(mut command: Command) -> String {
    let output = command.output().unwrap_or_else(|error| {
        panic!("git must be on PATH for this test, which holds the box's reading to it: {error}")
    });
    assert!(output.status.success(), "{command:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// What git reads for the case, each by its real path: the config files it
/// lists keys from, the excludes file `check-ignore` names, and the
/// attributes file its config resolves.
fn git_reads(project: &Path, home: &Path, case: &Case<'_>) -> BTreeSet<PathBuf> {
    let real = |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    // every scope listed, the global one kept: `--global` alone reads one
    // file, `~/.gitconfig` or else the XDG one, where git reads both
    let mut listing = git(project, home, case);
    listing.args([
        "config",
        "--list",
        "--show-scope",
        "--show-origin",
        "--includes",
    ]);
    let mut reads: BTreeSet<PathBuf> = output(listing)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let scope = fields.next().unwrap();
            let origin = fields.next().unwrap();
            (scope == "global").then(|| real(origin.strip_prefix("file:").unwrap()))
        })
        .collect();
    let mut ignored = git(project, home, case);
    ignored.args(["check-ignore", "-v", "--no-index", "ignored.txt"]);
    let ignored = output(ignored);
    let source = ignored.split(':').next().unwrap();
    reads.insert(real(source));
    let mut attributes = git(project, home, case);
    attributes.args([
        "config",
        "--global",
        "--includes",
        "--type=path",
        "--get",
        "core.attributesFile",
    ]);
    reads.insert(real(output(attributes).trim_end()));
    reads
}

/// What the box reads of git's home config for the case.
fn box_reads(project: &Path, home: &Path, case: &Case<'_>) -> BTreeSet<PathBuf> {
    let inputs = BoxInputs {
        root: project.to_owned(),
        home: Some(home.to_owned()),
        xdg_config_home: case.xdg_config_home.clone(),
        git_config_global: case.config_global.clone(),
        spawns: true,
        needs: git_needs(),
        ..BoxInputs::default()
    };
    let facts = BoxFacts::read(&inputs).unwrap();
    assert_eq!(facts.git_fault, None, "{}", case.name);
    facts.git_home.into_iter().collect()
}

/// Every file git reads of its home config the box reads, and the box
/// reads nothing more but what each case declares: under each `includeIf`
/// condition git evaluates (`gitdir:`, `gitdir/i:`, `onbranch:`,
/// `hasconfig:remote.*.url:`), true and false, relative and `~/` includes
/// nested, `core.excludesFile` and `core.attributesFile` from `~/`, with
/// neither variable set, `XDG_CONFIG_HOME` set, and `GIT_CONFIG_GLOBAL`
/// set.
#[test]
fn git_s_home_config_is_read_as_git_reads_it() {
    let scratch = Scratch::new("git_oracle");
    let home = scratch.dir("home");
    let project = scratch.dir("project");
    let write = |path: &str, text: &str| {
        let path = scratch.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let mark = |name: &str| format!("[gro]\n\tmark = {name}\n");
    let shown = project.display().to_string();
    write(
        "home/.gitconfig",
        &format!(
            "{}[remote \"origin\"]\n\turl = https://example.com/x\n\
             [include]\n\tpath = inc/a\n\
             [includeIf \"gitdir:{shown}/\"]\n\tpath = ~/inc/gitdir\n\
             [includeIf \"gitdir/i:{upper}/\"]\n\tpath = inc/gitdir_i\n\
             [includeIf \"onbranch:main\"]\n\tpath = inc/branch\n\
             [includeIf \"hasconfig:remote.*.url:https://example.com/**\"]\n\tpath = inc/hasconfig\n\
             [includeIf \"gitdir:/nowhere/\"]\n\tpath = inc/unmatched\n\
             [includeIf \"onbranch:other\"]\n\tpath = inc/other_branch\n\
             [core]\n\texcludesFile = ~/ignore_global\n\tattributesFile = ~/attrs_global\n",
            mark("gitconfig"),
            upper = shown.to_uppercase(),
        ),
    );
    write(
        "home/inc/a",
        &format!("{}[include]\n\tpath = nested\n", mark("a")),
    );
    for name in [
        "nested",
        "gitdir",
        "gitdir_i",
        "branch",
        "hasconfig",
        "unmatched",
        "other_branch",
    ] {
        write(&format!("home/inc/{name}"), &mark(name));
    }
    write("home/ignore_global", "ignored.txt\n");
    write("home/attrs_global", "*.bin binary\n");
    write("home/.config/git/config", &mark("xdg_default"));
    write("home/.config/git/ignore", "");
    write("home/.config/git/attributes", "");
    write(
        "xdg/git/config",
        &format!("{}[include]\n\tpath = inc\n", mark("xdg")),
    );
    write("xdg/git/inc", &mark("xdg_inc"));
    write("xdg/git/ignore", "");
    write(
        "global/g",
        &format!(
            "{}[include]\n\tpath = g_inc\n[core]\n\texcludesFile = ~/ignore_global\n\
             \tattributesFile = ~/attrs_global\n",
            mark("g")
        ),
    );
    write("global/g_inc", &mark("g_inc"));
    let neither = Case {
        name: "neither",
        xdg_config_home: None,
        config_global: None,
    };
    output({
        let mut init = git(&project, &home, &neither);
        init.args(["init", "-q", "-b", "main"]);
        init
    });
    let real = |path: &str| std::fs::canonicalize(scratch.path().join(path)).unwrap();
    // what the box reads beyond git in every case: the includes under a
    // false condition, and the defaults in `~/.config/git` of the named files
    let always = [
        "home/inc/unmatched",
        "home/inc/other_branch",
        "home/.config/git/ignore",
        "home/.config/git/attributes",
    ];
    let cases = [
        (neither, vec![]),
        (
            Case {
                name: "xdg",
                xdg_config_home: Some(scratch.path().join("xdg")),
                config_global: None,
            },
            // the default directory's config, which a program reads where
            // the variable doesn't reach it, and the set directory's default
            vec!["home/.config/git/config", "xdg/git/ignore"],
        ),
        (
            Case {
                name: "global",
                xdg_config_home: None,
                config_global: Some(scratch.path().join("global/g")),
            },
            // the default configs, which a program reads where the variable
            // doesn't reach it, and all they include
            vec![
                "home/.gitconfig",
                "home/inc/a",
                "home/inc/nested",
                "home/inc/gitdir",
                "home/inc/gitdir_i",
                "home/inc/branch",
                "home/inc/hasconfig",
                "home/.config/git/config",
            ],
        ),
    ];
    for (case, extra) in cases {
        let git = git_reads(&project, &home, &case);
        let boxed = box_reads(&project, &home, &case);
        let declared: BTreeSet<PathBuf> =
            always.iter().chain(&extra).map(|path| real(path)).collect();
        for path in &declared {
            assert!(
                !git.contains(path),
                "{}: git reads {}",
                case.name,
                path.display()
            );
        }
        let expected: BTreeSet<PathBuf> = git.union(&declared).cloned().collect();
        assert_eq!(boxed, expected, "{}", case.name);
    }
}
