//! The program-needs rows that apply to a run, what cargo and rustup read
//! for the box, and the rules the plan makes of both.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{Scratch, set_mode};
use crate::EnvPattern;
use crate::confine::needs::{NeededProgram, RunNeeds};
use crate::confine::plan::{
    Anchor, BoxFacts, BoxInputs, BoxPlan, DirFlag, EntryKind, GrantedFlagDir, LinkedRoot,
    NodeModules, Opening, ProgramFile, RuleSource, RunWriteDir, RunWriteGrant, TopEntry,
};
use crate::confine::program::{ProgramWrites, program_rights};
use crate::confine::rules::Rights;
use crate::confine::tool_dirs::ToolDirs;
use crate::test_support::require_modes_bind;

/// The rows that apply to programs granted as `granted`.
fn needs(granted: &[(&str, Option<&Path>)], tools_start: bool) -> RunNeeds {
    RunNeeds::of(granted.iter().copied(), tools_start)
}

fn patterns(names: &[&str]) -> Vec<EnvPattern> {
    names
        .iter()
        .map(|name| EnvPattern::parse(name).unwrap())
        .collect()
}

/// Git's row applies to a program granted as `git` and, its reads alone, to
/// a command that may start any program; a program by a path, whatever its
/// file, takes none, and neither does one with no row.
#[test]
fn git_s_row_is_git_s_and_every_command_s_that_starts_a_program() {
    let git = needs(&[("git", Some(Path::new("/usr/bin/git")))], false);
    assert!(git.reads(NeededProgram::Git));
    assert_eq!(
        git.pass_env("git"),
        patterns(&["GIT_*", "XDG_CONFIG_HOME", "SUDO_UID"])
    );
    assert!(!git.executes_writes("git") && !git.executes_toolchains("git"));
    // pinned or not, its row goes by the name
    assert_eq!(needs(&[("git", None)], false), git);
    let command = needs(&[("cat", None)], true);
    assert_eq!(command.reads, BTreeSet::from([NeededProgram::Git]));
    assert!(command.programs.is_empty());
    for none in [
        needs(&[("cat", None)], false),
        needs(&[("./bin/git", Some(Path::new("/p/bin/git")))], false),
        needs(&[], false),
    ] {
        assert_eq!(none, RunNeeds::default());
    }
}

/// Cargo's row goes by the name, and rustup's by the file a name on `PATH`
/// pinned, a link to `rustup` or a hard link beside it, so a distribution's
/// cargo takes cargo's alone and a `rustc` of rustup's takes rustup's alone;
/// a project's own file named `rustup` takes none. Each passes exact names:
/// no token of `CARGO_*`.
#[test]
fn rustup_s_row_goes_by_the_file() {
    let scratch = Scratch::new("needs_rustup");
    let bin = scratch.dir("bin");
    let other = scratch.dir("other");
    std::fs::write(bin.join("rustup"), "rustup").unwrap();
    std::fs::hard_link(bin.join("rustup"), bin.join("cargo")).unwrap();
    std::fs::write(other.join("rustup"), "rustup").unwrap();
    std::fs::write(other.join("cargo"), "cargo").unwrap();
    let (linked, hard, distro) = (bin.join("rustup"), bin.join("cargo"), other.join("cargo"));
    let cargo_env = ["CARGO_HOME", "CARGO_TARGET_DIR"];
    let rustup_env = ["RUSTUP_HOME", "RUSTUP_TOOLCHAIN"];
    for real in [&linked, &hard] {
        let both = needs(&[("cargo", Some(real.as_path()))], false);
        assert_eq!(
            both.reads,
            BTreeSet::from([NeededProgram::Cargo, NeededProgram::Rustup]),
            "{}",
            real.display()
        );
        assert_eq!(
            both.pass_env("cargo"),
            patterns(&[cargo_env, rustup_env].concat())
        );
        assert!(both.executes_writes("cargo") && both.executes_toolchains("cargo"));
    }
    let alone = needs(&[("cargo", Some(distro.as_path()))], false);
    assert_eq!(alone.reads, BTreeSet::from([NeededProgram::Cargo]));
    assert_eq!(alone.pass_env("cargo"), patterns(&cargo_env));
    assert!(alone.executes_writes("cargo") && !alone.executes_toolchains("cargo"));
    let rustc = needs(&[("rustc", Some(linked.as_path())), ("cat", None)], false);
    assert_eq!(rustc.reads, BTreeSet::from([NeededProgram::Rustup]));
    assert_eq!(rustc.pass_env("rustc"), patterns(&rustup_env));
    assert!(!rustc.executes_writes("rustc") && rustc.executes_toolchains("rustc"));
    assert_eq!(rustc.pass_env("cat"), []);
    assert_eq!(
        needs(&[("./tools/rustup", Some(linked.as_path()))], false),
        RunNeeds::default()
    );
}

/// A run at `root` with `HOME` at `home` whose programs `reads` are for.
fn inputs(root: &Path, home: &Path, reads: &[NeededProgram]) -> BoxInputs {
    BoxInputs {
        root: root.to_owned(),
        home: Some(home.to_owned()),
        spawns: true,
        needs: RunNeeds {
            reads: reads.iter().copied().collect(),
            ..RunNeeds::default()
        },
        ..BoxInputs::default()
    }
}

/// The facts' reads for `inputs` beneath `scratch`, each path from there,
/// with its source: what the directories above it hold, wherever the
/// temporary directory is, is the machine's.
fn reads(inputs: &BoxInputs, scratch: &Scratch) -> Vec<(String, RuleSource)> {
    let facts = BoxFacts::read(inputs).unwrap();
    assert_eq!(facts.need_fault, None);
    facts
        .need_reads
        .into_iter()
        .filter_map(|(path, source)| {
            let beneath = path.strip_prefix(scratch.path()).ok()?;
            Some((beneath.to_str().unwrap().to_owned(), source))
        })
        .collect()
}

/// The refusal of a run like `inputs`, if it's refused.
fn refusal_of(inputs: &BoxInputs) -> Option<String> {
    let facts = BoxFacts::read(inputs).unwrap();
    BoxPlan::for_run(inputs, &facts)
        .err()
        .map(|refusal| refusal.to_string())
}

/// What `program`'s refusal says of `path`, and the fix.
fn says(program: NeededProgram, path: &Path, why: &str, fix: &str) -> String {
    let (name, granted) = match program {
        NeededProgram::Rustup => ("rustup", "a program of rustup's"),
        _ => ("cargo", "cargo"),
    };
    format!(
        "the kernel box can't read what {name} reads outside the project: {} {why}. A run granted \
         {granted} is refused, since {name} could skip the file without a word: {fix}",
        path.display()
    )
}

const NOT_REGULAR: (&str, &str) = ("isn't a regular file", "replace or remove it");
const LEAVES_PROJECT: (&str, &str) = (
    "leads out of the project through a link in it",
    "put the file or directory itself there",
);
const LINKS_OUT: (&str, &str) = (
    "links out of the directory above the project that holds it",
    "put the file itself there",
);
const HOLDS_HOME: (&str, &str) = (
    "leads to a directory that is or holds the home directory",
    "point it at a directory of its own",
);

fn write(path: PathBuf) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "").unwrap();
}

/// Cargo reads both names of its config above the project and in its homes,
/// and each home's registry and git checkouts, whole, and nothing else of a
/// home; the project's own config is its tree's. Rustup reads its settings,
/// its toolchains, and both toolchain files above the project. Each reads
/// its variable's home and the default beside it, and none for a run that
/// doesn't start it, nor for a relative home.
#[test]
fn cargo_and_rustup_read_their_homes_and_the_files_above_the_project() {
    let scratch = Scratch::new("needs_reads");
    let project = scratch.dir("h/dev/p");
    let home = scratch.path().join("h");
    for path in [
        "h/dev/p/.cargo/config.toml",
        "h/dev/.cargo/config.toml",
        "h/.cargo/config",
        "h/.cargo/credentials.toml",
        "h/.cargo/registry/src/x.rs",
        "h/.cargo/git/db/x",
        "h/.cargo/bin/rustup",
        "cargo/config.toml",
        "cargo/credentials",
        "cargo/registry/x",
        "h/dev/rust-toolchain.toml",
        "h/rust-toolchain",
        "h/.rustup/settings.toml",
        "h/.rustup/toolchains/t/bin/cargo",
        "h/.rustup/downloads/x",
        "rustup/toolchains/u/bin/cargo",
    ] {
        write(scratch.path().join(path));
    }
    let cargo = inputs(&project, &home, &[NeededProgram::Cargo]);
    let default = [
        ("h/dev/.cargo/config.toml", RuleSource::CargoConfig),
        ("h/.cargo/config", RuleSource::CargoConfig),
        ("h/.cargo/registry", RuleSource::CargoCache),
        ("h/.cargo/git", RuleSource::CargoCache),
    ]
    .map(|(path, source)| (path.to_owned(), source));
    assert_eq!(reads(&cargo, &scratch), default);
    let moved = BoxInputs {
        cargo_home: Some(scratch.path().join("cargo")),
        rustup_home: Some(scratch.path().join("rustup")),
        ..cargo.clone()
    };
    let mut both = default.to_vec();
    both.insert(1, ("cargo/config.toml".to_owned(), RuleSource::CargoConfig));
    both.insert(3, ("cargo/registry".to_owned(), RuleSource::CargoCache));
    assert_eq!(reads(&moved, &scratch), both);
    let relative = BoxInputs {
        cargo_home: Some("cargo".into()),
        ..cargo
    };
    assert_eq!(reads(&relative, &scratch), default);

    let rustup = BoxInputs {
        rustup_home: moved.rustup_home,
        ..inputs(&project, &home, &[NeededProgram::Rustup])
    };
    assert_eq!(
        reads(&rustup, &scratch),
        [
            ("h/dev/rust-toolchain.toml", RuleSource::RustupConfig),
            ("h/rust-toolchain", RuleSource::RustupConfig),
            ("h/.rustup/settings.toml", RuleSource::RustupConfig),
            ("rustup/toolchains", RuleSource::RustupToolchains),
            ("h/.rustup/toolchains", RuleSource::RustupToolchains),
        ]
        .map(|(path, source)| (path.to_owned(), source))
    );
    assert_eq!(reads(&inputs(&project, &home, &[]), &scratch), []);
}

/// What cargo or rustup reads that isn't what it should be refuses the run,
/// naming it, rather than leave it out, as cargo would a legacy `config` it
/// can't read: a FIFO, never waited on, a directory, a file the user can't
/// open, a link the project makes that leads out of it, and a directory that
/// is or holds the home. `/dev/null` reads as empty, a dangling link as missing,
/// and a config that links into the project as its file.
#[test]
fn a_file_the_box_can_t_grant_refuses_the_run_naming_it() {
    use NeededProgram::{Cargo, Rustup};
    require_modes_bind("a_file_the_box_can_t_grant_refuses_the_run_naming_it");
    let scratch = Scratch::new("needs_faults");
    let project = scratch.dir("h/p");
    let home = scratch.path().join("h");
    scratch.dir("h/.cargo");
    scratch.dir("h/.rustup");
    let at = |path: &str| scratch.path().join(path);
    let clear = |path: &str| {
        let path = at(path);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => std::fs::remove_dir(&path).unwrap(),
            Ok(_) => std::fs::remove_file(&path).unwrap(),
            Err(_) => {}
        }
    };
    let refusal = |program| refusal_of(&inputs(&project, &home, &[program]));
    let cargo_says = |path: &str, (why, fix)| Some(says(Cargo, &at(path), why, fix));
    let fifo = |path: &str| {
        let made = std::process::Command::new("mkfifo")
            .arg(at(path))
            .status()
            .unwrap();
        assert!(made.success());
    };
    for path in ["h/.cargo/config", "h/.cargo/config.toml"] {
        fifo(path);
        assert_eq!(refusal(Cargo), cargo_says(path, NOT_REGULAR));
        assert_eq!(refusal(Rustup), None);
        clear(path);
        std::fs::create_dir(at(path)).unwrap();
        assert_eq!(refusal(Cargo), cargo_says(path, NOT_REGULAR));
        clear(path);
        std::fs::write(at(path), "").unwrap();
        set_mode(&at(path), 0o000);
        assert_eq!(
            refusal(Cargo),
            cargo_says(path, ("can't be opened", "make it readable, or remove it"))
        );
        clear(path);
        for harmless in ["/dev/null", "missing"] {
            scratch.link(Path::new(harmless), path);
            assert_eq!(refusal(Cargo), None, "{harmless}");
            clear(path);
        }
    }
    for path in ["h/rust-toolchain", "h/.rustup/settings.toml"] {
        fifo(path);
        assert_eq!(
            refusal(Rustup),
            Some(says(Rustup, &at(path), NOT_REGULAR.0, NOT_REGULAR.1))
        );
        assert_eq!(refusal(Cargo), None);
        clear(path);
    }
    // a config of the user's that links into the project, as a dotfiles
    // project's does, is its file there, and never where the project's own
    // link leads
    scratch.link(&project.join("cargo.toml"), "h/.cargo/config.toml");
    std::fs::write(project.join("cargo.toml"), "").unwrap();
    assert_eq!(refusal(Cargo), None);
    clear("h/p/cargo.toml");
    std::fs::write(at("h/secret"), "").unwrap();
    scratch.link(&at("h/secret"), "h/p/cargo.toml");
    assert_eq!(
        refusal(Cargo),
        cargo_says("h/.cargo/config.toml", LEAVES_PROJECT)
    );
    clear("h/.cargo/config.toml");
    clear("h/p/cargo.toml");
    // and a directory's
    scratch.dir("h/kept");
    scratch.link(&at("h/kept"), "h/p/cache");
    scratch.link(&project.join("cache"), "h/.cargo/registry");
    assert_eq!(
        refusal(Cargo),
        cargo_says("h/.cargo/registry", LEAVES_PROJECT)
    );
    clear("h/.cargo/registry");
    clear("h/p/cache");
    // one that is or holds the home directory, `HOME` a link to it or not
    scratch.link(&home, "home_link");
    for holds in [home.as_path(), scratch.path()] {
        for (dir, named) in [("registry", &home), ("git", &at("home_link"))] {
            let path = format!("h/.cargo/{dir}");
            scratch.link(holds, &path);
            assert_eq!(
                refusal_of(&inputs(&project, named, &[Cargo])),
                Some(says(
                    Cargo,
                    &named.join(".cargo").join(dir),
                    HOLDS_HOME.0,
                    HOLDS_HOME.1
                ))
            );
            clear(&path);
        }
    }
    // one that holds the project alone is the user's to read whole
    let nested = scratch.dir("h/.cargo/git/checkouts/p");
    assert_eq!(refusal_of(&inputs(&nested, &home, &[Cargo])), None);
    // a file where a directory goes is the program's own failure
    write(at("h/.cargo/registry"));
    assert_eq!(refusal(Cargo), None);
}

/// The project in a directory of a repository at `h/work/repo`, the home at
/// `h`, with a token and a key there.
fn repository(name: &str) -> (Scratch, PathBuf, PathBuf) {
    let scratch = Scratch::new(name);
    let project = scratch.dir("h/work/repo/packages/p");
    let home = scratch.path().join("h");
    for dir in ["h/.cargo", "h/work/repo/.cargo"] {
        scratch.dir(dir);
    }
    write(home.join(".cargo/credentials.toml"));
    write(home.join(".ssh/key"));
    (scratch, project, home)
}

/// A repository holding the project in a directory of its own writes the
/// files above it too, so one that links out of the directory holding it
/// refuses the run, itself a link, its `.cargo`, or a link it leads to;
/// one leading within that directory is read there.
#[test]
fn a_file_above_the_project_never_links_out_of_its_directory() {
    use NeededProgram::{Cargo, Rustup};
    let (scratch, project, home) = repository("needs_above");
    let repo = home.join("work/repo");
    let token = home.join(".cargo/credentials.toml");
    let run = |program| inputs(&project, &home, &[program]);
    for (program, at) in [
        (Cargo, "h/work/repo/.cargo/config"),
        (Cargo, "h/work/repo/.cargo/config.toml"),
        (Rustup, "h/work/repo/rust-toolchain"),
        (Rustup, "h/work/repo/packages/rust-toolchain.toml"),
        // a directory of the user's, above the repository, alike
        (Rustup, "h/work/rust-toolchain"),
    ] {
        let path = scratch.path().join(at);
        let linked = Some(says(program, &path, LINKS_OUT.0, LINKS_OUT.1));
        scratch.link(&token, at);
        assert_eq!(refusal_of(&run(program)), linked, "{at}");
        std::fs::remove_file(&path).unwrap();
        // by a second link beside it
        scratch.link(&token, "h/work/repo/packages/next");
        scratch.link(&repo.join("packages/next"), at);
        assert_eq!(refusal_of(&run(program)), linked, "{at}, a chain");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(repo.join("packages/next")).unwrap();
    }
    // within it, through a link of its own
    write(repo.join("shared/config.toml"));
    scratch.link(&repo.join("shared"), "h/work/repo/linked");
    scratch.link(
        &repo.join("linked/config.toml"),
        "h/work/repo/.cargo/config.toml",
    );
    let shared = (
        "h/work/repo/shared/config.toml".to_owned(),
        RuleSource::CargoConfig,
    );
    assert_eq!(reads(&run(Cargo), &scratch), [shared]);
    std::fs::remove_dir_all(repo.join(".cargo")).unwrap();
    // the `.cargo` directory a link, to one of the user's elsewhere
    write(home.join("other/config.toml"));
    scratch.link(&home.join("other"), "h/work/repo/.cargo");
    assert_eq!(
        refusal_of(&run(Cargo)),
        Some(says(
            Cargo,
            &repo.join(".cargo/config.toml"),
            LINKS_OUT.0,
            LINKS_OUT.1
        ))
    );
    // and to cargo's own home, which adds nothing to what's read there
    std::fs::remove_file(repo.join(".cargo")).unwrap();
    scratch.link(&home.join(".cargo"), "h/work/repo/.cargo");
    write(home.join(".cargo/config"));
    let own = ("h/.cargo/config".to_owned(), RuleSource::CargoConfig);
    assert_eq!(reads(&run(Cargo), &scratch), [(own.0.clone(), own.1)]);
    // a file straight above the home directory's projects is held too, and
    // with no `HOME` so is all of it
    std::fs::remove_file(repo.join(".cargo")).unwrap();
    let homeless = |program| BoxInputs {
        home: None,
        ..run(program)
    };
    assert_eq!(reads(&homeless(Cargo), &scratch), [own]);
    scratch.link(
        &scratch.dir("outside").join("toolchain"),
        "h/rust-toolchain",
    );
    write(scratch.path().join("outside/toolchain"));
    for run in [run(Rustup), homeless(Rustup)] {
        assert_eq!(
            refusal_of(&run),
            Some(says(
                Rustup,
                &home.join("rust-toolchain"),
                LINKS_OUT.0,
                LINKS_OUT.1
            ))
        );
    }
}

/// A path the user links into a repository holding the project, as a
/// dotfiles repository's config is, is read where it is there, and refuses
/// the run where the repository's own link leads it out again, a home's
/// file or directory or a file above the repository; the same link in the
/// user's other directories, or leading elsewhere from the home, is the
/// user's.
#[test]
fn a_path_through_the_repository_never_leads_out_of_it() {
    use NeededProgram::{Cargo, Rustup};
    let (scratch, project, home) = repository("needs_through");
    let repo = home.join("work/repo");
    let run = |program| inputs(&project, &home, &[program]);
    scratch.dir("h/.rustup");
    scratch.dir("h/work/.cargo");
    scratch.dir("h/kept");
    for (program, from, to) in [
        (Cargo, "h/.cargo/config.toml", "h/.ssh/key"),
        (Cargo, "h/.cargo/registry", "h/kept"),
        (Cargo, "h/work/.cargo/config", "h/work/sibling/.env"),
        (Rustup, "h/.rustup/settings.toml", "h/.ssh/key"),
        (Rustup, "h/.rustup/toolchains", "h/kept"),
        (Rustup, "h/work/rust-toolchain", "h/work/sibling/.env"),
    ] {
        write(home.join("work/sibling/.env"));
        let path = scratch.path().join(from);
        scratch.link(&repo.join("mine"), from);
        scratch.link(&scratch.path().join(to), "h/work/repo/mine");
        assert_eq!(
            refusal_of(&run(program)),
            Some(says(
                program,
                &path,
                &format!(
                    "leads out of {}, above the project, through a link in it",
                    repo.display()
                ),
                "put the file or directory itself there"
            )),
            "{from}"
        );
        std::fs::remove_file(repo.join("mine")).unwrap();
        // the repository's own file, and not its link
        if to.ends_with("kept") {
            scratch.dir("h/work/repo/mine");
        } else {
            write(repo.join("mine"));
        }
        let read = reads(&run(program), &scratch);
        assert_eq!(read.len(), 1, "{from}");
        assert_eq!(read[0].0, "h/work/repo/mine", "{from}");
        std::fs::remove_file(&path).unwrap();
        if to.ends_with("kept") {
            std::fs::remove_dir(repo.join("mine")).unwrap();
        } else {
            std::fs::remove_file(repo.join("mine")).unwrap();
        }
        // past the repository, a home's link is the user's
        if !path.starts_with(home.join("work")) {
            scratch.link(&scratch.path().join(to), from);
            let read = reads(&run(program), &scratch);
            assert_eq!(read.len(), 1, "{from}");
            assert_eq!(read[0].0, to, "{from}");
            std::fs::remove_file(&path).unwrap();
        }
    }
}

/// A home named through the project by `..`, as `$PWD/../cargo` names one,
/// follows no link there, so it's the user's and read, one reached by a
/// link to such a path too; the same path through a link of the project's
/// refuses the run.
#[test]
fn a_home_named_by_climbing_out_of_the_project_is_read() {
    let scratch = Scratch::new("needs_climbs");
    let project = scratch.dir("h/work/repo/p");
    let home = scratch.path().join("h");
    scratch.dir("h/work/repo/p/sub");
    write(home.join("work/cargo/config.toml"));
    let config = "h/work/cargo/config.toml".to_owned();
    let run = |cargo_home: PathBuf| BoxInputs {
        cargo_home: Some(cargo_home),
        ..inputs(&project, &home, &[NeededProgram::Cargo])
    };
    scratch.link(&project.join("../../cargo"), "h/linked");
    for climbs in [
        project.join("../../cargo"),
        project.join("sub/../../../cargo"),
        home.join("linked"),
    ] {
        assert_eq!(
            reads(&run(climbs), &scratch),
            [(config.clone(), RuleSource::CargoConfig)]
        );
    }
    scratch.link(&home.join("work/cargo"), "h/work/repo/p/out");
    for through in ["out", "sub/../out"] {
        let path = project.join(through);
        assert_eq!(
            refusal_of(&run(path.clone())),
            Some(says(
                NeededProgram::Cargo,
                &path.join("config.toml"),
                LEAVES_PROJECT.0,
                LEAVES_PROJECT.1
            ))
        );
    }
}

/// The rules of `plan` from `source`, each its path and what it grants.
fn rules_from(plan: &BoxPlan, source: RuleSource) -> Vec<(PathBuf, Rights)> {
    plan.rules()
        .iter()
        .filter(|rule| rule.source == source)
        .map(|rule| (rule.opening.path().to_owned(), rule.rights()))
        .collect()
}

/// A run granting a rustup cargo, `sh`, and, `--allow-run-write=` naming
/// `dirs` for each, at `/p`.
fn cargo_plan(dirs: &[&str]) -> BoxPlan {
    let grant = |program: &str| RunWriteGrant {
        program: program.to_owned(),
        dirs: dirs
            .iter()
            .map(|dir| RunWriteDir {
                named: program.to_owned(),
                dir: (*dir).to_owned(),
                real: (*dir).into(),
            })
            .collect(),
    };
    let inputs = BoxInputs {
        root: "/p".into(),
        spawns: true,
        run_writes: vec![grant("cargo"), grant("sh")],
        needs: needs(
            &[
                ("cargo", Some(Path::new("/h/.cargo/bin/rustup"))),
                ("sh", None),
            ],
            false,
        ),
        ..BoxInputs::default()
    };
    let entry = |name: &str, kind| TopEntry {
        name: name.into(),
        kind,
    };
    let facts = BoxFacts {
        entries: vec![
            entry(".git", EntryKind::Directory),
            entry("target", EntryKind::Directory),
            entry("x.sh", EntryKind::File { links: 1 }),
        ],
        need_reads: vec![
            ("/h/.cargo/config.toml".into(), RuleSource::CargoConfig),
            ("/h/.cargo/registry".into(), RuleSource::CargoCache),
            ("/h/.rustup/settings.toml".into(), RuleSource::RustupConfig),
            ("/h/.rustup/toolchains".into(), RuleSource::RustupToolchains),
        ],
        ..BoxFacts::default()
    };
    BoxPlan::for_run(&inputs, &facts).unwrap()
}

/// Every program reads what cargo and rustup do, none writes it, and the
/// toolchains alone execute, for the rustup proxy alone.
#[test]
fn the_reads_are_every_program_s_and_the_toolchains_run_for_a_proxy_alone() {
    let plan = cargo_plan(&[]);
    let read_execute = Rights::READ | Rights::EXECUTE;
    for (source, path, rights) in [
        (
            RuleSource::CargoConfig,
            "/h/.cargo/config.toml",
            Rights::READ,
        ),
        (RuleSource::CargoCache, "/h/.cargo/registry", Rights::READ),
        (
            RuleSource::RustupConfig,
            "/h/.rustup/settings.toml",
            Rights::READ,
        ),
        (
            RuleSource::RustupToolchains,
            "/h/.rustup/toolchains",
            read_execute,
        ),
    ] {
        assert_eq!(rules_from(&plan, source), [(path.into(), rights)]);
        assert_eq!(
            program_rights(source, rights, ProgramWrites::NONE),
            Some(Rights::READ),
            "{source:?}"
        );
    }
    let writes = plan.writes_by_name();
    assert!(writes["cargo"].toolchains && !writes["sh"].toolchains);
    assert_eq!(
        program_rights(RuleSource::RustupToolchains, read_execute, writes["cargo"]),
        Some(read_execute)
    );
    // beside a rustup `rustc`, a distribution's cargo executes none of them
    let inputs = BoxInputs {
        root: "/p".into(),
        spawns: true,
        needs: needs(
            &[
                ("cargo", Some(Path::new("/usr/bin/cargo"))),
                ("rustc", Some(Path::new("/h/.cargo/bin/rustup"))),
            ],
            false,
        ),
        ..BoxInputs::default()
    };
    let writes = BoxPlan::for_run(&inputs, &BoxFacts::default())
        .unwrap()
        .writes_by_name();
    assert!(writes["rustc"].toolchains && !writes.contains_key("cargo"));
}

/// Cargo executes the directories `--allow-run-write=` names for it, and
/// another program's on the same directories don't execute; one naming the
/// root executes each entry the box lets it write, by rules of cargo's own
/// that the entries' rules, which every such program takes, don't carry.
#[test]
fn cargo_alone_executes_what_it_writes() {
    let read_write = Rights::READ | Rights::WRITE;
    let target = || PathBuf::from("p/target");
    let plan = cargo_plan(&["/p/target"]);
    assert_eq!(
        rules_from(&plan, RuleSource::RunWrite(0)),
        [(target(), read_write | Rights::EXECUTE)]
    );
    assert_eq!(
        rules_from(&plan, RuleSource::RunWrite(1)),
        [(target(), read_write)]
    );
    let plan = cargo_plan(&["/p"]);
    let entries = |rights: Rights| ["target", "x.sh"].map(|name| (PathBuf::from(name), rights));
    assert_eq!(rules_from(&plan, RuleSource::Entry), entries(Rights::WRITE));
    assert_eq!(
        rules_from(&plan, RuleSource::RunWrite(0)),
        entries(Rights::EXECUTE)
    );
    assert_eq!(rules_from(&plan, RuleSource::RunWrite(1)), []);
    assert!(plan.rules().iter().all(|rule| {
        rule.source != RuleSource::RunWrite(0) || matches!(rule.opening, Opening::Beneath { .. })
    }));
    let cargo = plan.writes_by_name()["cargo"];
    for (writes, executes) in [(cargo, true), (plan.writes_by_name()["sh"], false)] {
        assert_eq!(
            program_rights(RuleSource::RunWrite(0), Rights::EXECUTE, writes).is_some(),
            executes
        );
    }
}

/// Why a rule from `source` may read under the home directory, as
/// `box.md`'s list of what's readable there gives the reasons, or `None`
/// for a source that never may. No arm is a wildcard, so a new source
/// fails to build here until it's given its reason or none.
const fn home_reason(source: RuleSource) -> Option<&'static str> {
    match source {
        RuleSource::Node | RuleSource::Program => Some("a program the run pins"),
        RuleSource::Flag(_) | RuleSource::RunWrite(_) => Some("what a grant flag names"),
        RuleSource::Project
        | RuleSource::UnboundedRoot
        | RuleSource::Entry
        | RuleSource::ToolDir(_)
        | RuleSource::NodeModules
        | RuleSource::Linked => Some("the project's own trees"),
        RuleSource::PrivateTemp => Some("the run's temporary directory"),
        RuleSource::GitHome | RuleSource::GitDir => Some("what git reads"),
        RuleSource::CargoConfig
        | RuleSource::CargoCache
        | RuleSource::RustupConfig
        | RuleSource::RustupToolchains => Some("what cargo and rustup read"),
        RuleSource::System | RuleSource::Device | RuleSource::Proc => None,
    }
}

/// Everything a run reads under the home directory is there for one of the
/// reasons `box.md` lists, by the input that names it: a run at `/p` whose
/// pinned programs, grant flags, run-write directory, linked package,
/// linked `node_modules`, and git's, cargo's, and rustup's files, as facts
/// written here, all lie under `/h`, each rule under `/h` traced to its
/// source's reason and to the path an input gave that source. The private
/// temporary directory's rules are anchored where `TMPDIR` puts it, which
/// these inputs don't name.
#[test]
fn what_is_readable_under_home_is_there_for_a_listed_reason() {
    let home = Path::new("/h");
    let flag = |flag, real: &str| GrantedFlagDir {
        flag,
        dir: real.to_owned(),
        real: real.into(),
    };
    let inputs = BoxInputs {
        root: "/p".into(),
        spawns: true,
        programs: vec![
            ProgramFile::Node {
                found: "/h/bin/node".into(),
                real: "/h/node/bin/node".into(),
                script: false,
            },
            ProgramFile::Direct {
                real: "/h/bin/tool".into(),
            },
        ],
        flags: vec![
            flag(DirFlag::Read, "/h/read"),
            flag(DirFlag::RunIn, "/h/run_in"),
            flag(DirFlag::Write, "/h/write"),
        ],
        run_writes: vec![RunWriteGrant {
            program: "cargo".to_owned(),
            dirs: vec![RunWriteDir {
                named: "cargo".to_owned(),
                dir: "/h/run_write".to_owned(),
                real: "/h/run_write".into(),
            }],
        }],
        home: Some(home.to_owned()),
        needs: needs(
            &[
                ("cargo", Some(Path::new("/h/.cargo/bin/rustup"))),
                ("git", None),
            ],
            true,
        ),
        ..BoxInputs::default()
    };
    let facts = BoxFacts {
        entries: vec![TopEntry {
            name: "src".into(),
            kind: EntryKind::Directory,
        }],
        node_modules: NodeModules::Link {
            real: "/h/other/node_modules".into(),
            present: ToolDirs::default(),
            checkout: true,
            main_checkout: false,
        },
        linked: vec![LinkedRoot {
            real: "/h/pkg".into(),
            entry: "/p/node_modules/pkg".into(),
        }],
        git_home: vec!["/h/.gitconfig".into()],
        git_dirs: vec!["/h/main/.git".into()],
        need_reads: vec![
            ("/h/.cargo/config.toml".into(), RuleSource::CargoConfig),
            ("/h/.cargo/registry".into(), RuleSource::CargoCache),
            ("/h/.rustup/settings.toml".into(), RuleSource::RustupConfig),
            ("/h/.rustup/toolchains".into(), RuleSource::RustupToolchains),
        ],
        ..BoxFacts::default()
    };
    let plan = BoxPlan::for_run(&inputs, &facts).unwrap();
    // the paths an input gave each source
    let named = |source: RuleSource| -> Vec<PathBuf> {
        match source {
            RuleSource::Node | RuleSource::Program => inputs
                .programs
                .iter()
                .map(|program| match program {
                    ProgramFile::Direct { real } | ProgramFile::Node { real, .. } => real.clone(),
                })
                .collect(),
            RuleSource::Flag(kind) => inputs
                .flags
                .iter()
                .filter(|flag| flag.flag == kind)
                .map(|flag| flag.real.clone())
                .collect(),
            RuleSource::RunWrite(index) => inputs.run_writes[index]
                .dirs
                .iter()
                .map(|dir| dir.real.clone())
                .collect(),
            RuleSource::NodeModules => vec!["/h/other/node_modules".into()],
            RuleSource::Linked => facts
                .linked
                .iter()
                .map(|linked| linked.real.clone())
                .collect(),
            RuleSource::GitHome => facts.git_home.clone(),
            RuleSource::GitDir => facts.git_dirs.clone(),
            _ => facts
                .need_reads
                .iter()
                .filter(|(_, need)| *need == source)
                .map(|(path, _)| path.clone())
                .collect(),
        }
    };
    let mut reasons = BTreeSet::new();
    for rule in plan.rules() {
        let path = match &rule.opening {
            Opening::Real { path, .. } => path.clone(),
            Opening::OwnProc => rule.opening.path().to_owned(),
            Opening::Beneath {
                anchor: Anchor::Slash,
                path,
                ..
            } => Path::new("/").join(path),
            Opening::Beneath {
                anchor: Anchor::Project,
                path,
                ..
            } => inputs.root.join(path),
            // where `TMPDIR` puts it, the run's temporary directory's reason
            Opening::Beneath {
                anchor: Anchor::PrivateTemp,
                ..
            } => continue,
        };
        if !path.starts_with(home) {
            continue;
        }
        let reason = home_reason(rule.source);
        assert!(
            reason.is_some(),
            "{} from {:?} under the home directory",
            path.display(),
            rule.source
        );
        assert!(
            named(rule.source).contains(&path),
            "{} from {:?}, which no input named",
            path.display(),
            rule.source
        );
        reasons.extend(reason);
    }
    // the control: every reason an input here gives was met
    assert_eq!(
        reasons,
        BTreeSet::from([
            "a program the run pins",
            "what a grant flag names",
            "the project's own trees",
            "what git reads",
            "what cargo and rustup read",
        ])
    );
}
