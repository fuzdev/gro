use gro_bench::git::git_command;

use super::*;
use crate::{EXIT_INPUT, root};

/// The exit code of `error` as the xtask returns it.
fn bench_exit_code(error: BenchError) -> u8 {
    XtaskError::from(error).exit_code()
}

fn bench_args(args: &[&str]) -> Bench {
    let mut all = vec!["xtask", "bench"];
    all.extend(args);
    match crate::parse_args(&all.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()) {
        Ok(crate::Xtask {
            command: crate::Subcommand::Bench(bench),
        }) => bench,
        _ => unreachable!("not a bench command line: {args:?}"),
    }
}

fn plan(args: &[&str]) -> Result<BenchPlan, String> {
    BenchPlan::parse(bench_args(args), Vec::new()).map_err(|error| error.to_string())
}

#[test]
fn the_flags_parse_into_one_plan() {
    assert_eq!(
        plan(&["report", "--history", "h.jsonl"]),
        Ok(BenchPlan::Report {
            history: Some(PathBuf::from("h.jsonl"))
        })
    );
    let run = |requested| BenchPlan::Run {
        suite: PathBuf::from("s.json"),
        history: None,
        attest_quiet: false,
        samples: None,
        requested,
    };
    assert_eq!(
        plan(&["s.json"]),
        Ok(run(Requested::Record(Recorded::Wall)))
    );
    assert_eq!(
        plan(&["s.json", "--phases"]),
        Ok(run(Requested::Record(Recorded::Phases)))
    );
    assert_eq!(
        plan(&["s.json", "--counters"]),
        Ok(run(Requested::Record(Recorded::Counters)))
    );
    assert_eq!(
        plan(&["s.json", "--counters", "--base", "HEAD", "--base-dir", "d"]),
        Ok(run(Requested::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(PathBuf::from("d")),
        }))
    );
}

#[test]
fn flags_that_dont_combine_are_refused_with_their_usage() {
    for (args, message) in [
        (
            &["report", "--counters"][..],
            "bench: `report` takes only --history",
        ),
        (
            &["report", "--samples", "4"],
            "bench: `report` takes only --history",
        ),
        (
            &["s.json", "--phases", "--counters"],
            "bench: --phases and --counters measure apart: a phases build counts more",
        ),
        (
            &["s.json", "--base", "HEAD"],
            "bench: --base compares instruction counts, so it needs --counters",
        ),
        (
            &["s.json", "--base-dir", "d"],
            "bench: --base-dir is where --base builds, so it needs --base",
        ),
    ] {
        assert_eq!(plan(args), Err(message.to_owned()), "{args:?}");
    }
    let error = BenchPlan::parse(
        bench_args(&["s.json", "--counters", "--base", "HEAD"]),
        ["RUSTC".to_owned(), "PATH".to_owned()],
    )
    .unwrap_err();
    assert_eq!(error.exit_code(), EXIT_INPUT);
    assert!(
        error.to_string().contains("would take RUSTC and"),
        "{error}"
    );
}

/// An A/B keeps the fgro runtimes, each beside its base copy, and a
/// workload that names its runtimes runs under each named fgro's copy
/// too, or is left out when it names no fgro runtime.
#[test]
fn an_a_b_runs_a_workload_of_named_runtimes_under_the_base_copy_too() {
    let suite: Suite = serde_json::from_str(
        r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "node", "program": "node", "stdout": "envelope"},
                    {"name": "fgro", "program": "fgro", "stdout": "envelope"}],
                "workloads": [{"name": "all", "script": "all.js"},
                    {"name": "fgro_only", "script": "f.js", "runtimes": ["fgro"]},
                    {"name": "node_only", "script": "n.js", "runtimes": ["node"]}]}"#,
    )
    .unwrap();
    let fgro_names = BTreeSet::from(["fgro".to_owned()]);
    let base = base_suite(&suite, &fgro_names, Path::new("/base/fgro"), None);
    base.validate().unwrap();
    let rows: Vec<(&str, &str)> = base
        .rows()
        .map(|(workload, runtime)| (workload.name.as_str(), runtime.name.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("all", "fgro"),
            ("all", "fgro_base"),
            ("fgro_only", "fgro"),
            ("fgro_only", "fgro_base"),
        ]
    );
    assert_eq!(base.runtimes[1].program, "/base/fgro");
}

/// An A/B whose base runs on its own install has each base copy copy its
/// packages from it, and the checkout's runtimes copy theirs as before.
#[test]
fn an_a_b_s_base_copies_copy_their_packages_from_the_base_s_install() {
    let suite: Suite = serde_json::from_str(
        r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "fgro", "program": "fgro"},
                    {"name": "fgro_cold", "program": "fgro"}],
                "workloads": [{"name": "all", "script": "all.js"}]}"#,
    )
    .unwrap();
    let fgro_names = BTreeSet::from(["fgro".to_owned(), "fgro_cold".to_owned()]);
    let packages_from = PackagesFrom {
        from: PathBuf::from("/checkout/node_modules"),
        to: PathBuf::from("/base/install/node_modules"),
    };
    let base = base_suite(
        &suite,
        &fgro_names,
        Path::new("/base/fgro"),
        Some(&packages_from),
    );
    let swaps: Vec<(&str, Option<&PackagesFrom>)> = base
        .runtimes
        .iter()
        .map(|runtime| (runtime.name.as_str(), runtime.packages_from.as_ref()))
        .collect();
    assert_eq!(
        swaps,
        [
            ("fgro", None),
            ("fgro_base", Some(&packages_from)),
            ("fgro_cold", None),
            ("fgro_cold_base", Some(&packages_from)),
        ]
    );
    let shared = base_suite(&suite, &fgro_names, Path::new("/base/fgro"), None);
    assert!(
        shared
            .runtimes
            .iter()
            .all(|runtime| runtime.packages_from.is_none())
    );
}

/// The packages a suite copies from the checkout's install are found by
/// their real paths inside it, from a project's packages and a
/// collection's `node_modules` alike; one copied from elsewhere, or from
/// nothing, isn't.
#[test]
fn the_packages_a_suite_copies_from_the_install_are_found() {
    let scratch =
        std::env::temp_dir().join(format!("xtask_bench_installed_{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    for dir in [
        "real/node_modules/@s/a",
        "real/node_modules/b",
        "fixtures/c",
        "suite",
    ] {
        fs::create_dir_all(scratch.join(dir)).unwrap();
    }
    // the install reached through a link, as a checkout may be
    std::os::unix::fs::symlink(scratch.join("real"), scratch.join("root")).unwrap();
    let suite: Suite = serde_json::from_str(
        r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "fgro", "program": "fgro"}],
                "workloads": [
                    {"name": "p", "script": "p/main.js", "project": {"dir": "p", "blake3": "0",
                        "packages": {"@s/a": "../root/node_modules/@s/a", "c": "../fixtures/c",
                            "gone": "../root/node_modules/gone"}}},
                    {"name": "l", "args": [], "collection": "x",
                        "node_modules": {"packages": {"b": "../root/node_modules/b"}}}]}"#,
    )
    .unwrap();
    let installed = scratch.join("root/node_modules").canonicalize().unwrap();
    let found = installed_packages(&suite, &scratch.join("suite"), &installed);
    fs::remove_dir_all(&scratch).unwrap();
    assert_eq!(found, BTreeSet::from(["@s/a".to_owned(), "b".to_owned()]));
}

#[test]
fn a_prices_suite_refuses_phases_and_base_and_a_runtime_not_fgro() {
    let suite = |runtime: &str| -> Suite {
        serde_json::from_str(&format!(
            r#"{{"name": "s", "version": 1, "samples": 2, "prices": {{"default": "{runtime}"}},
                    "runtimes": [{{"name": "{runtime}", "program": "{runtime}"}}],
                    "workloads": [{{"name": "w", "script": "w.js"}}]}}"#
        ))
        .unwrap()
    };
    let prices = suite("fgro");
    let kind = |requested: Requested| {
        requested
            .for_suite(&prices)
            .map_err(|error| error.to_string())
    };
    assert_eq!(
        kind(Requested::Record(Recorded::Wall)),
        Ok(RunKind::Prices { counters: false })
    );
    assert_eq!(
        kind(Requested::Record(Recorded::Counters)),
        Ok(RunKind::Prices { counters: true })
    );
    let replaced = Err(
        "bench: a prices suite runs the priced build, which --phases and --base would replace"
            .to_owned(),
    );
    assert_eq!(kind(Requested::Record(Recorded::Phases)), replaced);
    assert_eq!(
        kind(Requested::Ab {
            rev: "HEAD".to_owned(),
            dir: None
        }),
        replaced
    );
    let error = Requested::Record(Recorded::Wall)
        .for_suite(&suite("node"))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "bench: a prices suite prices fgro's defaults, and its runtime `node` isn't fgro"
    );
}

#[test]
fn a_suite_without_prices_runs_as_requested() {
    let suite: Suite = serde_json::from_str(
        r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "node", "program": "node"}],
                "workloads": [{"name": "w", "script": "w.js"}]}"#,
    )
    .unwrap();
    for recorded in [Recorded::Wall, Recorded::Phases, Recorded::Counters] {
        assert_eq!(
            Requested::Record(recorded).for_suite(&suite).unwrap(),
            RunKind::Record(recorded)
        );
    }
    assert_eq!(
        Requested::Ab {
            rev: "HEAD".to_owned(),
            dir: None
        }
        .for_suite(&suite)
        .unwrap(),
        RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: None
        }
    );
}

#[test]
fn a_relative_history_is_absolute_against_the_current_directory() {
    let root = root();
    let history = history_path(&root, Some(PathBuf::from("history.jsonl"))).unwrap();
    assert!(history.is_absolute());
    assert_eq!(
        history,
        std::env::current_dir().unwrap().join("history.jsonl")
    );
    // cargo runs tests from the crate's directory, inside the checkout
    assert!(history.starts_with(&root));
    assert_eq!(history_path(&root, None).unwrap(), root.join(HISTORY));
    assert!(history_path(&root, Some(PathBuf::new())).is_err());
}

#[test]
fn a_history_with_dot_dot_is_normalized() {
    let root = root();
    let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
    // outside the checkout's root when run from `crates/xtask`, inside it otherwise
    let history = history_path(&root, Some(PathBuf::from("../x.jsonl"))).unwrap();
    assert_eq!(history, cwd.parent().unwrap().join("x.jsonl"));
    assert!(history.components().all(|part| matches!(
        part,
        std::path::Component::RootDir | std::path::Component::Normal(_)
    )));
    // `..` and `/` name no file, and the directory must exist
    assert!(history_path(&root, Some(PathBuf::from(".."))).is_err());
    assert!(history_path(&root, Some(PathBuf::from("no_such_dir/x.jsonl"))).is_err());
}

#[test]
fn a_history_naming_a_directory_is_rejected() {
    let root = root();
    // cargo runs tests from `crates/xtask`, which holds `src/`
    assert!(Path::new("src").is_dir());
    let error = history_path(&root, Some(PathBuf::from("src"))).unwrap_err();
    assert!(error.to_string().ends_with("is a directory"), "{error}");
    assert!(history_path(&root, Some(PathBuf::from("src/"))).is_err());
}

#[test]
fn an_fgro_runtime_must_be_the_build_by_name_or_by_program() {
    let suite = |runtimes: &str| -> Suite {
        serde_json::from_str(&format!(
            r#"{{"name": "s", "version": 1, "samples": 2, "runtimes": [{runtimes}],
                    "workloads": [{{"name": "w", "script": "w.js"}}]}}"#
        ))
        .unwrap()
    };
    let dir = root();
    // stands in for the built binary: any existing executable, canonical
    let built = gro_bench::run::find_program("cargo", &dir).expect("cargo is on PATH");
    let other = gro_bench::run::find_program("sh", &dir).expect("sh is on PATH");
    assert_ne!(built, other);
    let refused = |runtimes: &str| {
        matches!(
            check_fgro_programs(&suite(runtimes), &dir, &built),
            Err(BenchError::SuiteInvalid(ref message)) if message.contains("release snapshot build")
        )
    };
    let program = other.display();
    // named fgro, another program
    assert!(refused(&format!(
        r#"{{"name": "fgro", "program": "{program}"}}"#
    )));
    // another name, a program named fgro that isn't the build
    assert!(refused(r#"{"name": "mine", "program": "./missing/fgro"}"#));
    // neither: not fgro, so not checked
    assert!(!refused(&format!(
        r#"{{"name": "sh", "program": "{program}"}}"#
    )));
    // the build itself passes
    let built_program = built.display();
    assert!(!refused(&format!(
        r#"{{"name": "fgro", "program": "{built_program}"}}"#
    )));
}

/// The fakes are committed executables, not written by the test, since
/// a file just written can't run while another thread's fork holds it
/// open for writing (`ETXTBSY`).
#[test]
fn a_measurement_build_is_refused_as_the_timed_release() {
    let fakes = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measurement_guard");
    let code = |result: StepResult| result.map_err(|error| error.exit_code());
    assert_eq!(
        code(refuse_measurement_build(&fakes.join("release"))),
        Ok(())
    );
    for build in ["phases", "prices"] {
        assert_eq!(
            code(refuse_measurement_build(&fakes.join(build))),
            Err(EXIT_INPUT),
            "{build}"
        );
    }
    // and a priced build must say it is one
    assert_eq!(
        code(require_marker(&fakes.join("prices"), PRICES_MARKER)),
        Ok(())
    );
    assert_eq!(
        code(require_marker(&fakes.join("release"), PRICES_MARKER)),
        Err(EXIT_INPUT)
    );
}

/// A build that exits unsuccessfully is refused with the stderr that
/// says why (or its stdout, with no stderr, or nothing, with neither),
/// and one that can't be spawned keeps its own exit code.
#[test]
fn a_build_that_doesnt_run_is_refused_with_its_stderr() {
    let fakes = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/measurement_guard");
    for (build, ending) in [
        ("fails", "(exit status: 3): the build is broken"),
        (
            "fails_on_stdout",
            "(exit status: 4): the build is broken on stdout",
        ),
        (
            "fails_on_both",
            "(exit status: 5): the build is broken on both",
        ),
        ("killed", "(signal: 9 (SIGKILL))"),
    ] {
        let Err(error) = refuse_measurement_build(&fakes.join(build)) else {
            panic!("the failing build {build} passed");
        };
        assert_eq!(error.exit_code(), EXIT_INPUT, "{build}");
        let message = error.to_string();
        assert!(message.ends_with(ending), "{build}: {message}");
    }
    let Err(error) = refuse_measurement_build(&fakes.join("missing")) else {
        panic!("a missing build passed");
    };
    assert!(matches!(error, XtaskError::Spawn { .. }), "{error}");
    assert_eq!(error.exit_code(), 1);
}

/// A bench error maps to the exit code its `is_input_error` says.
#[test]
fn bench_errors_map_to_their_exit_codes() {
    let input = BenchError::SuiteInvalid("test".to_owned());
    assert_eq!(bench_exit_code(input), EXIT_INPUT);
    let other = BenchError::ArtifactsChanged {
        paths: vec![PathBuf::from("suite.json")],
    };
    assert_eq!(bench_exit_code(other), 1);
}

/// An A/B refuses a base dir that isn't the bench's before anything
/// in it is written, removed, or checked out: a checkout named by
/// mistake, the same through a symlink, one whose `src` is a symlink to
/// it, and one holding a left lock beside a file of someone's. Its
/// first check is the target's, which the bench runs before the head's
/// release build, and taking the dir checks again.
#[test]
fn a_base_dir_not_the_bench_s_is_refused_before_anything_is_written() {
    use std::os::unix::fs::symlink;
    fn snapshot(dir: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let mtime = meta.modified().unwrap();
            if meta.file_type().is_symlink() {
                out.push(format!(
                    "{} -> {:?} {mtime:?}",
                    path.display(),
                    fs::read_link(&path).unwrap()
                ));
            } else if meta.is_dir() {
                out.push(format!("{}/ {mtime:?}", path.display()));
                snapshot(&path, out);
            } else {
                out.push(format!(
                    "{} {:?} {mtime:?}",
                    path.display(),
                    fs::read(&path).unwrap()
                ));
            }
        }
    }
    let base = std::env::temp_dir().join(format!("xtask_base_refused_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    // a checkout named by mistake, with uncommitted work and a stray lock
    let checkout = base.join("checkout");
    fs::create_dir_all(checkout.join("src/.git")).unwrap();
    fs::write(checkout.join("src/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(checkout.join("src/work.rs"), "uncommitted").unwrap();
    fs::write(checkout.join("lock"), "keep me").unwrap();
    // a base dir that is a symlink to the checkout
    let linked_dir = base.join("linked_dir");
    symlink(&checkout, &linked_dir).unwrap();
    // an unmarked dir whose src is a symlink to the checkout's src
    let linked_src = base.join("linked_src");
    fs::create_dir_all(&linked_src).unwrap();
    symlink(checkout.join("src"), linked_src.join("src")).unwrap();
    // an unmarked dir holding a left lock and one stray file
    let stray = base.join("stray");
    fs::create_dir_all(&stray).unwrap();
    fs::write(stray.join("lock"), "4242\n").unwrap();
    fs::write(stray.join("notes.txt"), "mine").unwrap();
    let mut before = Vec::new();
    snapshot(&base, &mut before);
    let names = BTreeSet::from(["fgro".to_owned()]);
    let mut suite: Suite = serde_json::from_str(
        r#"{"name": "s", "version": 1, "samples": 2,
                "runtimes": [{"name": "fgro", "program": "fgro"}],
                "workloads": [{"name": "w", "script": "w.js"}]}"#,
    )
    .unwrap();
    for dir in [&checkout, &linked_dir, &linked_src, &stray] {
        let kind = RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.clone()),
        };
        let target = || BaseTarget {
            rev: "HEAD".to_owned(),
            sha: "0".repeat(40),
            dir: dir.clone(),
        };
        for error in [
            base_target(&root(), &kind).map(drop).unwrap_err(),
            prepare_base(&root(), Path::new("."), Some(target()), &names, &mut suite)
                .map(drop)
                .unwrap_err(),
        ] {
            let mut now = Vec::new();
            snapshot(&base, &mut now);
            assert_eq!(before, now, "{}: {error}", dir.display());
            assert_eq!(error.exit_code(), EXIT_INPUT, "{}: {error}", dir.display());
            // the base dir's own refusal, not an earlier step's
            let owned = format!("bench failed: the base dir {} holds files (", dir.display());
            assert!(error.to_string().starts_with(&owned), "{error}");
        }
    }
    fs::remove_dir_all(&base).unwrap();
}

/// An A/B refuses a `--base` that names no commit at the target's
/// check, which the bench runs before the head's release build, and
/// writes nothing in its base dir.
#[test]
fn a_base_naming_no_commit_is_refused_by_the_target() {
    let base = std::env::temp_dir().join(format!("xtask_base_no_rev_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let rev = "refs/heads/xtask-no-such-branch";
    let kind = RunKind::Ab {
        rev: rev.to_owned(),
        dir: Some(base.clone()),
    };
    let error = base_target(&root(), &kind).map(drop).unwrap_err();
    assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "bench: --base {rev} names no commit in {}",
            root().display()
        )
    );
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    fs::remove_dir_all(&base).unwrap();
}

/// An A/B refuses a base dir whose clone lacks the commit `--base`
/// names, one made from another checkout, at the target's check, which
/// the bench runs before the head's release build, and writes nothing in
/// it; a clone of the checkout passes.
#[test]
fn a_base_clone_without_the_commit_is_refused_by_the_target() {
    let base = std::env::temp_dir().join(format!("xtask_base_clone_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let git = |dir: &Path, args: &[&str]| {
        let status = git_command()
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    // a base dir an earlier run marked, its clone made from another checkout
    let other = base.join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join(".bench-base"), "").unwrap();
    git(&other, &["init", "--quiet", "src"]);
    let head = |dir: &Path| fs::read(dir.join("src/.git/HEAD")).unwrap();
    let before = (
        head(&other),
        fs::read_dir(other.join("src")).unwrap().count(),
    );
    let kind = |dir: &Path| RunKind::Ab {
        rev: "HEAD".to_owned(),
        dir: Some(dir.to_path_buf()),
    };
    let error = base_target(&root(), &kind(&other)).map(drop).unwrap_err();
    let sha = base::resolve(&root(), "HEAD").unwrap();
    assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "bench failed: the base dir's clone {} has no commit {sha} (--base HEAD): \
                 remove it for the bench to clone {} again, or pass another --base-dir",
            other.join("src").display(),
            root().display()
        )
    );
    let after = (
        head(&other),
        fs::read_dir(other.join("src")).unwrap().count(),
    );
    assert_eq!(before, after);
    // a clone of the checkout, as the bench makes it
    let own = base.join("own");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join(".bench-base"), "").unwrap();
    let root_arg = root().display().to_string();
    git(
        &own,
        &[
            "clone",
            "--quiet",
            "--shared",
            "--no-checkout",
            &root_arg,
            "src",
        ],
    );
    let target = base_target(&root(), &kind(&own)).unwrap().unwrap();
    assert_eq!(target.sha, sha);
    fs::remove_dir_all(&base).unwrap();
}

/// An A/B refuses a marked base dir whose clone is a symlink, at the
/// target's check, before git runs there, even where the link names a
/// clone holding the commit, whose forced checkout would write the tree
/// it links to.
#[test]
fn a_base_clone_that_is_a_symlink_is_refused_by_the_target() {
    let base = std::env::temp_dir().join(format!("xtask_base_linked_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let status = git_command()
        .arg("-C")
        .arg(&base)
        .args(["clone", "--quiet", "--shared", "--no-checkout"])
        .arg(root())
        .arg("elsewhere")
        .status()
        .unwrap();
    assert!(status.success());
    let dir = base.join("linked");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".bench-base"), "").unwrap();
    std::os::unix::fs::symlink(base.join("elsewhere"), dir.join("src")).unwrap();
    let listed = || fs::read_dir(base.join("elsewhere")).unwrap().count();
    let before = listed();
    let kind = RunKind::Ab {
        rev: "HEAD".to_owned(),
        dir: Some(dir.clone()),
    };
    let error = base_target(&root(), &kind).map(drop).unwrap_err();
    assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "bench failed: the base dir's clone {} is a symlink, and the bench's forced \
                 checkout there would write the tree it links to: remove the link for the bench \
                 to clone {} again, or pass another --base-dir",
            dir.join("src").display(),
            root().display()
        )
    );
    assert_eq!(listed(), before);
    fs::remove_dir_all(&base).unwrap();
}

/// An A/B refuses a marked base dir whose clone's `.git` is a symlink to
/// a repository holding the commit, at the target's check, before git
/// runs there, and writes nothing in that repository.
#[test]
fn a_base_clone_whose_git_is_a_symlink_is_refused_by_the_target() {
    check_linked_git_is_refused("symlink", |git_dir, src| {
        std::os::unix::fs::symlink(git_dir, src.join(".git")).unwrap();
    });
}

/// An A/B refuses a marked base dir whose clone's `.git` is a `gitdir:`
/// file naming a repository holding the commit, at the target's check,
/// before git runs there, and writes nothing in that repository.
#[test]
fn a_base_clone_whose_git_is_a_gitdir_file_is_refused_by_the_target() {
    check_linked_git_is_refused("gitdir_file", |git_dir, src| {
        fs::write(src.join(".git"), format!("gitdir: {}\n", git_dir.display())).unwrap();
    });
}

/// Makes a clone of the checkout holding the commit, links a marked base
/// dir's `src/.git` to its `.git` by `link`, and checks the target
/// refuses it, leaving the clone's `.git` as it was.
fn check_linked_git_is_refused(name: &str, link: impl FnOnce(&Path, &Path)) {
    let base = std::env::temp_dir().join(format!(
        "xtask_base_linked_git_{name}_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let status = git_command()
        .arg("-C")
        .arg(&base)
        .args(["clone", "--quiet", "--shared", "--no-checkout"])
        .arg(root())
        .arg("elsewhere")
        .status()
        .unwrap();
    assert!(status.success());
    let git_dir = base.join("elsewhere/.git");
    let dir = base.join("linked");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join(".bench-base"), "").unwrap();
    link(&git_dir, &dir.join("src"));
    let state = || {
        let mut entries: Vec<_> = fs::read_dir(&git_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        entries.sort();
        (fs::read(git_dir.join("HEAD")).unwrap(), entries)
    };
    let before = state();
    let kind = RunKind::Ab {
        rev: "HEAD".to_owned(),
        dir: Some(dir.clone()),
    };
    let result = base_target(&root(), &kind).map(drop);
    let after = state();
    fs::remove_dir_all(&base).unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "bench failed: the base dir's clone's .git {} is no directory, and the bench's \
                 forced checkout there would write the repository it names: remove the clone for \
                 the bench to clone {} again, or pass another --base-dir",
            dir.join("src/.git").display(),
            root().display()
        )
    );
    assert_eq!(after, before);
}

/// An A/B passes a base dir without a clone at the target's check,
/// missing or marked and empty: the build makes the clone.
#[test]
fn a_base_dir_without_a_clone_passes_the_target() {
    let base = std::env::temp_dir().join(format!("xtask_base_fresh_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let marked = base.join("marked");
    fs::create_dir_all(&marked).unwrap();
    fs::write(marked.join(".bench-base"), "").unwrap();
    for dir in [base.join("absent"), marked] {
        let kind = RunKind::Ab {
            rev: "HEAD".to_owned(),
            dir: Some(dir.clone()),
        };
        match base_target(&root(), &kind) {
            Ok(Some(_)) => {}
            Ok(None) => panic!("{}: no target", dir.display()),
            Err(error) => panic!("{}: {error}", dir.display()),
        }
    }
    fs::remove_dir_all(&base).unwrap();
}

/// An A/B refuses a base dir whose clone's `.git` is no repository,
/// never passed by a repository holding the commit that git would find
/// above it.
#[test]
fn a_base_clone_that_is_no_repository_is_refused() {
    let base = std::env::temp_dir().join(format!("xtask_base_no_repo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    // the base dir sits inside a clone of the checkout, which holds the commit
    let status = git_command()
        .arg("-C")
        .arg(&base)
        .args(["clone", "--quiet", "--shared", "--no-checkout"])
        .arg(root())
        .arg("enclosing")
        .status()
        .unwrap();
    assert!(status.success());
    let dir = base.join("enclosing/bench_base");
    fs::create_dir_all(dir.join("src/.git")).unwrap();
    fs::write(dir.join(".bench-base"), "").unwrap();
    let kind = RunKind::Ab {
        rev: "HEAD".to_owned(),
        dir: Some(dir.clone()),
    };
    let result = base_target(&root(), &kind).map(drop);
    fs::remove_dir_all(&base).unwrap();
    let error = result.unwrap_err();
    let sha = base::resolve(&root(), "HEAD").unwrap();
    assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "bench failed: the base dir's clone {} has no commit {sha} (--base HEAD): \
                 remove it for the bench to clone {} again, or pass another --base-dir",
            dir.join("src").display(),
            root().display()
        )
    );
}
