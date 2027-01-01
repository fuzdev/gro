use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};

use gro_runtime::confine::needs::RunNeeds;

use super::{
    Conditions, EXIT_FAILURE, Ended, Environment, FsGrant, GrantedDir, GrantedDirs, ProgramGrant,
    RUNTIME_VERSION, RunSpec, exit_code, exit_now, real_temp_dir, runtime_options,
};
use crate::cli::{Invocation, RunInvocation, parse};

/// No program granted by the table's policy, as `gro run`'s flags grant
/// none.
static NO_TABLE_PROGRAMS: BTreeMap<String, ProgramGrant> = BTreeMap::new();

/// What `gro run`'s flags, `run`, hand the run, as [`super::start_spec`]
/// hands a file's run: no table program, the resolver's conditions
/// alone, and the env and spawn host modules only when a flag names
/// something for them.
fn spec(run: &RunInvocation) -> RunSpec<'_> {
    RunSpec {
        grant: &run.grant,
        dirs: &run.dirs,
        programs: &NO_TABLE_PROGRAMS,
        needs: super::NO_NEEDS,
        args: &run.args,
        packages: &[],
        conditions: Conditions::default(),
        verb: false,
    }
}

/// An environment of a test's own, never the process's, which records
/// what was read of it.
#[derive(Default)]
struct TestEnvironment {
    /// Its variables, in order.
    vars: Vec<(OsString, OsString)>,
    /// Each name asked for by [`Environment::var`].
    asked: RefCell<Vec<String>>,
    /// Whether [`Environment::vars`] was called.
    listed: Cell<bool>,
}

impl TestEnvironment {
    fn of(vars: &[(&[u8], &[u8])]) -> Self {
        Self {
            vars: vars
                .iter()
                .map(|(name, value)| {
                    (
                        OsString::from_vec(name.to_vec()),
                        OsString::from_vec(value.to_vec()),
                    )
                })
                .collect(),
            ..Self::default()
        }
    }
}

impl Environment for TestEnvironment {
    fn var(&self, name: &str) -> Option<OsString> {
        self.asked.borrow_mut().push(name.to_owned());
        self.vars
            .iter()
            .find(|(var, _)| var.as_encoded_bytes() == name.as_bytes())
            .map(|(_, value)| value.clone())
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.listed.set(true);
        self.vars.clone()
    }
}

/// The run `args` (after `run`) ask for.
fn invocation(args: &[&str]) -> RunInvocation {
    let args = [&["run"][..], args].concat();
    let Ok(Invocation::Run(run)) = parse(&args) else {
        panic!("{args:?} runs a file");
    };
    run
}

/// `--allow-temp` grants `fs.temp_dir` and names the OS's temporary
/// directory as Node's `os.tmpdir()` does: the first of `TMPDIR`, `TMP`,
/// and `TEMP` set and not empty, else `/tmp`, a trailing `/` dropped but
/// from `/`, a relative one resolved against the working directory; `-A`
/// names it too; a run granting neither names none, and reads no
/// variable for it.
#[test]
fn the_temp_flag_names_the_temporary_directory() {
    let named = |args: &[&str], vars: &[(&[u8], &[u8])]| {
        let environment = TestEnvironment::of(vars);
        let options = runtime_options(
            &spec(&invocation(args)),
            &environment,
            GrantedDirs::default(),
            Path::new("/w"),
        );
        (options, environment.asked.take())
    };
    for (vars, expected) in [
        (&[][..], "/tmp"),
        (&[(&b"TMPDIR"[..], &b"/t/"[..])], "/t"),
        (&[(b"TMPDIR", b""), (b"TMP", b"/x"), (b"TEMP", b"/y")], "/x"),
        (&[(b"TEMP", b"rel/")], "/w/rel"),
        (&[(b"TMPDIR", b"/")], "/"),
    ] {
        let (options, _) = named(&["--allow-temp", "a.js"], vars);
        assert_eq!(options.temp_dir, Some(PathBuf::from(expected)), "{vars:?}");
        let gro_runtime::Authority::Confined {
            project: grants, ..
        } = options.authority
        else {
            panic!("a run without -A is confined");
        };
        assert!(grants.fs.is_some_and(|fs| fs.temp));
        let (options, _) = named(&["-A", "a.js"], vars);
        assert_eq!(options.temp_dir, Some(PathBuf::from(expected)), "{vars:?}");
    }
    let (options, asked) = named(&["a.js"], &[(b"TMPDIR", b"/t")]);
    assert_eq!(options.temp_dir, None);
    assert_eq!(asked, Vec::<String>::new());
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    assert!(grants.fs.is_some_and(|fs| !fs.temp));
}

/// The temporary directory is named by its real path as the run
/// starts, a symlink on it resolved, so `fs.temp_dir` refuses one made
/// since; a path with nothing there passes with its `.` and `..`
/// resolved by their text.
#[test]
fn the_temporary_directory_is_named_by_its_real_path() {
    let base = std::env::temp_dir().join(format!("gro_cli_temp_dir_{}", std::process::id()));
    let real = base.join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, base.join("link")).unwrap();
    let expected = std::fs::canonicalize(&real).unwrap();
    let named = [
        real_temp_dir(&base.join("link")),
        real_temp_dir(&base.join("link/./")),
        real_temp_dir(&base.join("missing/./x/..")),
    ];
    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(named, [expected.clone(), expected, base.join("missing")]);
}

/// A program's code passes as it is, however the run ended: the one
/// it gave `exit`, and the one it set when it ran to completion; with
/// none set, a run that ran to completion exits 0.
#[test]
fn a_program_s_code_passes_as_it_is() {
    assert_eq!(exit_code(Ended::Completed(None), false), 0);
    for code in [0, 1, 2, 3, 13, 101, 254, 255] {
        assert_eq!(exit_code(Ended::Completed(Some(code)), false), code);
        assert_eq!(exit_code(Ended::Exited(code), false), code);
    }
}

/// A run that failed exits with the failure's code: the code the
/// program set is no part of how it ended.
#[test]
fn a_failed_run_exits_with_the_failure_s_code() {
    for code in [1, 2] {
        assert_eq!(exit_code(Ended::Failed(code), false), code);
        assert_eq!(exit_code(Ended::Failed(code), true), code);
    }
}

/// A refused `import()` turns 0 into 1 however the run ended, a
/// program's `exit(0)` and a set code of 0 included, and leaves every
/// other code as it is.
#[test]
fn a_refusal_fails_a_run_that_ended_with_0() {
    for ended in [
        Ended::Completed(None),
        Ended::Completed(Some(0)),
        Ended::Exited(0),
    ] {
        assert_eq!(exit_code(ended, true), EXIT_FAILURE, "{ended:?}");
        assert_eq!(exit_code(ended, false), 0, "{ended:?}");
    }
    for code in [1, 2, 3, 255] {
        for ended in [
            Ended::Completed(Some(code)),
            Ended::Exited(code),
            Ended::Failed(code),
        ] {
            assert_eq!(exit_code(ended, true), code, "{ended:?}");
            assert_eq!(exit_code(ended, false), code, "{ended:?}");
        }
    }
}

/// The script's arguments reach the runtime's options in order and as
/// written, whatever they look like.
#[test]
fn the_runtime_receives_the_script_s_arguments() {
    let script_args = [
        "--help",
        "",
        "--",
        "-x",
        "b c",
        "--allow-env=A",
        "a.js",
        "é",
    ];
    let args = [&["run", "--", "a.js"][..], &script_args].concat();
    let Ok(Invocation::Run(run)) = parse(&args) else {
        panic!("{args:?} runs a.js");
    };
    assert_eq!(
        runtime_options(
            &spec(&run),
            &TestEnvironment::default(),
            GrantedDirs::default(),
            Path::new("/w")
        )
        .args,
        script_args
    );
    let Ok(Invocation::Run(run)) = parse(&["run", "a.js"]) else {
        panic!("runs a.js");
    };
    assert!(
        runtime_options(
            &spec(&run),
            &TestEnvironment::default(),
            GrantedDirs::default(),
            Path::new("/w")
        )
        .args
        .is_empty()
    );
}

/// The runtime is named as the build names itself.
#[test]
fn the_runtime_is_named_with_the_build_s_version() {
    let Ok(Invocation::Run(run)) = parse(&["run", "a.js"]) else {
        panic!("runs a.js");
    };
    assert_eq!(
        runtime_options(
            &spec(&run),
            &TestEnvironment::default(),
            GrantedDirs::default(),
            Path::new("/w")
        )
        .runtime_version,
        RUNTIME_VERSION
    );
}

/// `run` grants the args host module, the exit host module, whose
/// step is the CLI's, the stdout and stderr host modules, and the fs
/// host module, its root the project's tree to read, and nothing else,
/// reading no environment variable.
#[test]
fn the_run_grants_args_exit_the_streams_and_fs() {
    let run = invocation(&["a.js"]);
    let environment = TestEnvironment::of(&[(b"HOME", b"/home/a")]);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    assert_eq!(
        options.authority,
        gro_runtime::Authority::confined(gro_runtime::Grants {
            args: Some(gro_runtime::ArgsGrant {}),
            exit: Some(gro_runtime::ExitGrant {}),
            stdin: Some(gro_runtime::StdinGrant {}),
            stdout: Some(gro_runtime::StdoutGrant {}),
            stderr: Some(gro_runtime::StderrGrant {}),
            env: None,
            fs: Some(FsGrant::default()),
            spawn: None,
            net: None,
        })
    );
    assert_eq!(options.env, gro_runtime::EnvVars::default());
    assert_eq!(options.spawn_env, gro_runtime::EnvVars::default());
    assert!(environment.asked.borrow().is_empty());
    assert!(!environment.listed.get());
    let cli_step: gro_runtime::ExitStep = exit_now;
    assert!(
        options
            .exit_step
            .is_some_and(|step| std::ptr::fn_addr_eq(step, cli_step))
    );
}

/// `--allow-env=` grants the env host module exactly the names its
/// options list, together, and the run reads only those of the
/// environment, each by name, a value that isn't UTF-8 decoded with
/// U+FFFD, and an unset one left out.
#[test]
fn allow_env_grants_and_reads_exactly_its_names() {
    let run = invocation(&[
        "--allow-env=B,A",
        "--allow-env=C,A",
        "a.js",
        "--allow-env=D",
    ]);
    let environment =
        TestEnvironment::of(&[(b"A", b"1"), (b"B", b"b\xff"), (b"D", b"4"), (b"E", b"5")]);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    assert_eq!(
        options.authority,
        gro_runtime::Authority::confined(gro_runtime::Grants {
            args: Some(gro_runtime::ArgsGrant {}),
            exit: Some(gro_runtime::ExitGrant {}),
            stdin: Some(gro_runtime::StdinGrant {}),
            stdout: Some(gro_runtime::StdoutGrant {}),
            stderr: Some(gro_runtime::StderrGrant {}),
            env: Some(gro_runtime::EnvGrant {
                names: ["A", "B", "C"].map(ToOwned::to_owned).into(),
            }),
            fs: Some(FsGrant::default()),
            spawn: None,
            net: None,
        })
    );
    assert_eq!(*environment.asked.borrow(), ["A", "B", "C"]);
    assert!(!environment.listed.get());
    let read: Vec<(&str, &str)> = options.env.iter().collect();
    assert_eq!(read, [("A", "1"), ("B", "b\u{fffd}")]);
    assert_eq!(options.args, ["--allow-env=D"]);
}

/// `-A` runs unconfined, its `--allow-env=` names checked and adding
/// nothing, and the run reads every variable whose name the env host
/// module could ask for, in order: a name that isn't UTF-8, an empty
/// one, and one holding a `=` are left out, and a `*` is a name like
/// any other.
#[test]
fn allow_all_runs_unconfined_and_reads_every_variable() {
    for args in [&["-A", "a.js"][..], &["--allow-env=A", "-A", "-A", "a.js"]] {
        let run = invocation(args);
        let environment = TestEnvironment::of(&[
            (b"B", b"2"),
            (b"N\xff", b"x"),
            (b"", b"empty"),
            (b"K=V", b"x"),
            (b"A*", b"glob"),
            (b"A", b"1"),
            (b"B", b"again"),
        ]);
        let options = runtime_options(
            &spec(&run),
            &environment,
            GrantedDirs::default(),
            Path::new("/w"),
        );
        assert_eq!(
            options.authority,
            gro_runtime::Authority::Unconfined,
            "{args:?}"
        );
        // asked by name only for the temporary directory, which `-A` names
        assert_eq!(*environment.asked.borrow(), ["TMPDIR", "TMP", "TEMP"]);
        assert!(environment.listed.get());
        let read: Vec<(&str, &str)> = options.env.iter().collect();
        assert_eq!(read, [("B", "2"), ("A*", "glob"), ("A", "1")], "{args:?}");
    }
}

/// The fs grant the directory flags make reaches a confined run's
/// authority as it's given, and an unconfined run's holds none, `-A`
/// reading and writing everything whatever the flags list.
#[test]
fn the_fs_grant_reaches_a_confined_run_only() {
    let id = gro_runtime::file_id::FileId {
        dev: 1,
        ino: 2,
        born: None,
    };
    let granted = |real: &str| GrantedDir {
        real: real.into(),
        id,
    };
    let fs = FsGrant {
        read: [("/r".into(), granted("/r"))].into(),
        write: [("/w".into(), granted("/w"))].into(),
        temp: false,
    };
    let run = invocation(&["--allow-read=/r", "a.js"]);
    let options = runtime_options(
        &spec(&run),
        &TestEnvironment::default(),
        GrantedDirs {
            fs: fs.clone(),
            ..GrantedDirs::default()
        },
        Path::new("/w"),
    );
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    assert_eq!(grants.fs, Some(fs.clone()));
    let run = invocation(&["--allow-read=/r", "-A", "a.js"]);
    let dirs = GrantedDirs {
        fs,
        ..GrantedDirs::default()
    };
    let options = runtime_options(
        &spec(&run),
        &TestEnvironment::default(),
        dirs,
        Path::new("/w"),
    );
    assert_eq!(options.authority, gro_runtime::Authority::Unconfined);
}

/// The realm's `fs` grant of a run's flags, through [`granted_dirs`] and
/// [`runtime_options`] as `gro run` takes them: the directories
/// `--allow-read=` and `--allow-write=` list, each as its flag grants it,
/// and none of those `--allow-run-in=` or `--allow-run-write=` list, in the
/// project or out of it, which widen the programs' boxes, while Gro's own
/// code gains nothing by them. Where the run's box holds a rule for one of
/// those directories, the realm is the only wall between it and Gro's own
/// code.
///
/// [`granted_dirs`]: super::granted_dirs
#[test]
fn the_realm_s_fs_grant_is_the_read_and_write_flags_alone() {
    use super::{DirCheck, granted_dirs};

    let base = RemovedOnDrop::new("gro_cli_realm_fs");
    let base = &base.0;
    let root = base.join("project");
    for dir in ["r", "w", "in", "rw", "../in_out", "../rw_out"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let run = invocation(&[
        "--allow-read=r",
        "--allow-write=w",
        "--allow-run-in=in,../in_out",
        "--allow-run=vitest",
        "--allow-run-write=vitest:rw,../rw_out",
        "a.js",
    ]);
    let granted = granted_dirs(&run.dirs, &root, DirCheck::Noted).unwrap();
    let options = runtime_options(
        &spec(&run),
        &TestEnvironment::default(),
        granted.dirs,
        &root,
    );
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    let fs = grants.fs.expect("an fs grant");
    let keys = |dirs: &BTreeMap<PathBuf, GrantedDir>| dirs.keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&fs.read), [root.join("r")], "the realm reads");
    assert_eq!(keys(&fs.write), [root.join("w")], "the realm writes");
    assert!(!fs.temp);
}

/// The hints say what grants each need, in the order first needed for
/// env, one line a flag: env's first, naming the variables a shell
/// passes as printed, `some of what` when it can't show every one, a
/// need past the record's bound included, and no line when it can show
/// none; then each fs line once, read, a symlink out of its root,
/// write, then a handle to open, each fixed text naming no path; and last,
/// once, where the flags go, after any line naming a flag to add and never
/// after only the symlink's or the handle's.
#[test]
fn the_hints_name_env_s_variables_and_fs_s_kinds() {
    use gro_runtime::{FsNeed, NeededGrant, Refusals};

    use super::refusals::grant_hints;

    let hints = |needed: &[NeededGrant], more_names: bool| {
        grant_hints(
            &Refusals {
                needed: needed.to_vec(),
                more_names: if more_names {
                    vec![gro_runtime::NameKind::Env]
                } else {
                    Vec::new()
                },
                ..Refusals::default()
            },
            None,
        )
    };
    let env = |name: &str| NeededGrant::Env(name.to_owned());
    let go = "hint: grant flags go right after the command word, before any path or other arg";
    let read = "hint: add --allow-read naming the directory to grant what fs refused";
    let write = "hint: add --allow-write naming the directory to grant what fs refused, \
                     then open it with fs.open_dir and write through that handle";
    let open_dir = "hint: the run grants what fs refused, but a handle keeps the grant it was \
                    opened with, as fs.project keeps the project's: open the directory with \
                    fs.open_dir and use that handle";
    let link = "hint: fs refused a symlink leaving its root \
                (an absolute target, or a .. above the root, even one leading back in): \
                keep the link relative within its root, or open its target's directory by its \
                own path with fs.open_dir, under a flag naming it where no root already holds it";
    assert!(hints(&[], false).is_empty());
    assert_eq!(
        hints(
            &[
                NeededGrant::Fs(FsNeed::OpenDir),
                NeededGrant::Fs(FsNeed::Write),
                NeededGrant::Fs(FsNeed::LinkTarget),
                env("HOME"),
                NeededGrant::Fs(FsNeed::Read),
                env("A_1"),
            ],
            false
        ),
        [
            "hint: add --allow-env=HOME,A_1 to grant what env refused",
            read,
            link,
            write,
            open_dir,
            go,
        ]
    );
    assert_eq!(hints(&[NeededGrant::Fs(FsNeed::Read)], false), [read, go]);
    assert_eq!(hints(&[NeededGrant::Fs(FsNeed::LinkTarget)], false), [link]);
    assert_eq!(hints(&[NeededGrant::Fs(FsNeed::Write)], false), [write, go]);
    // a new top-level entry, which no flag lets through, has its own line in
    // the write's place, beside the write's for any other path
    let top_level = "hint: a new entry at the project's top level stays read-only in the run's box, so \
                     add --allow-write naming a directory already there, open it with fs.open_dir, and \
                     write through that handle, or create the entry before the run";
    assert_eq!(
        hints(&[NeededGrant::Fs(FsNeed::TopLevelEntry)], false),
        [top_level, go]
    );
    assert_eq!(
        hints(
            &[
                NeededGrant::Fs(FsNeed::TopLevelEntry),
                NeededGrant::Fs(FsNeed::Write),
            ],
            false
        ),
        [write, top_level, go]
    );
    // a new top-level dot-entry, which the box keeps read-only made or not,
    // has its own line, naming no flag, and the new entry's beside it
    let top_level_dot = "hint: the run's box keeps the project's top-level dot-entries read-only, \
                         there before the run or not, so write this one outside the run";
    assert_eq!(
        hints(&[NeededGrant::Fs(FsNeed::TopLevelDotEntry)], false),
        [top_level_dot]
    );
    assert_eq!(
        hints(
            &[
                NeededGrant::Fs(FsNeed::TopLevelDotEntry),
                NeededGrant::Fs(FsNeed::TopLevelEntry),
            ],
            false
        ),
        [top_level, top_level_dot, go]
    );
    assert_eq!(
        hints(&[NeededGrant::Fs(FsNeed::OpenDir)], false),
        [open_dir]
    );
    assert_eq!(
        hints(
            &[
                NeededGrant::Fs(FsNeed::OpenDir),
                NeededGrant::Fs(FsNeed::LinkTarget)
            ],
            false
        ),
        [link, open_dir]
    );
    assert_eq!(
        hints(&[NeededGrant::Fs(FsNeed::Read)], true),
        [read, go],
        "a variable past the bound makes no fs line"
    );
    assert_eq!(
        hints(&[env("A"), env("A B")], false),
        [
            "hint: add --allow-env=A to grant some of what env refused",
            go
        ]
    );
    assert_eq!(
        hints(&[env("A")], true),
        [
            "hint: add --allow-env=A to grant some of what env refused",
            go
        ]
    );
    assert_eq!(
        hints(&[env("A B")], false),
        Vec::<String>::new(),
        "an env name it can't show makes no line"
    );
}

/// What `net` refused has a line for each kind of need, naming no host.
#[test]
fn the_hints_say_what_a_net_refusal_needed() {
    use gro_runtime::{NeededGrant, NetNeed, Refusals};

    let hints = |needs: &[NetNeed]| {
        super::refusals::grant_hints(
            &Refusals {
                needed: needs.iter().copied().map(NeededGrant::Net).collect(),
                ..Refusals::default()
            },
            None,
        )
    };
    let go = "hint: grant flags go right after the command word, before any path or other arg";
    let child = "hint: localhost here is the machine's: reach a server the run started through \
                 its child's net, like child.net.fetch";
    for (need, hint) in [
        (
            NetNeed::Host,
            "hint: add --allow-net naming the host to grant what net refused",
        ),
        (
            NetNeed::Every,
            "hint: only a run granted '*' narrows to '*': add --allow-net='*' to grant what net \
             refused, or narrow to the hosts the run is granted",
        ),
        (
            NetNeed::Named,
            "hint: '*' grants only hosts at public addresses: add --allow-net naming the host \
             itself to grant what net refused",
        ),
        (
            NetNeed::Address,
            "hint: no grant of that name reaches an address that isn't public: fetch the address \
             itself, under --allow-net naming it",
        ),
        (
            NetNeed::Redirect,
            "hint: a redirect led to a host the run isn't granted: add --allow-net naming it to \
             follow it",
        ),
    ] {
        assert_eq!(hints(&[need]), [hint, go]);
        assert_eq!(hints(&[NetNeed::Child, need]), [child, hint, go]);
    }
    assert_eq!(hints(&[NetNeed::Child]), [child]);
}

/// What `net` refused a package has a line for each kind of need its entry lacks,
/// by the entry's path and naming no host, then what the run lacks; an import not
/// accepted has its own.
#[test]
fn the_hints_say_what_a_package_s_net_refusal_needed() {
    use gro_runtime::resolver::Capability;
    use gro_runtime::{NeededGrant, NetNeed, Refusals};

    let hints = |needed: Vec<NeededGrant>| {
        super::refusals::grant_hints(
            &Refusals {
                needed,
                ..Refusals::default()
            },
            None,
        )
    };
    let entry = |name: &str, need| NeededGrant::PackageNet {
        name: name.to_owned(),
        need,
    };
    let import = |name: &str| NeededGrant::Package {
        name: name.to_owned(),
        capability: Capability::Net,
    };
    let go = "hint: grant flags go right after the command word, before any path or other arg";
    for (need, hint) in [
        (
            NetNeed::Host,
            "hint: add the host to packages[\"dep\"].net.hosts in the project's gro.policy.json \
             to grant what net refused package 'dep'",
        ),
        (
            NetNeed::Every,
            "hint: only a package accepted '*' narrows to '*': add '*' to \
             packages[\"dep\"].net.hosts in the project's gro.policy.json to grant what net \
             refused package 'dep', or narrow to the hosts it's accepted",
        ),
        (
            NetNeed::Named,
            "hint: '*' accepts only hosts at public addresses: add the host itself to \
             packages[\"dep\"].net.hosts in the project's gro.policy.json to grant what net \
             refused package 'dep'",
        ),
        (
            NetNeed::Redirect,
            "hint: a redirect led to a host package 'dep' isn't accepted: add it to \
             packages[\"dep\"].net.hosts in the project's gro.policy.json to follow it",
        ),
    ] {
        assert_eq!(hints(vec![entry("dep", need)]), [hint]);
        assert_eq!(hints(vec![entry("not a name", need)]), Vec::<String>::new());
    }
    assert_eq!(
        hints(vec![entry("dep", NetNeed::Address)]),
        [
            "hint: no grant of that name reaches an address that isn't public: have package \
             'dep' fetch the address itself, and name it both in packages[\"dep\"].net.hosts in \
             the project's gro.policy.json and in --allow-net",
            go
        ]
    );
    assert_eq!(
        hints(vec![
            entry("dep", NetNeed::Host),
            NeededGrant::Net(NetNeed::Host)
        ]),
        [
            "hint: add the host to packages[\"dep\"].net.hosts in the project's gro.policy.json \
             to grant what net refused package 'dep'",
            "hint: add --allow-net naming the host to grant what net refused",
            go
        ]
    );
    assert_eq!(
        hints(vec![import("dep")]),
        [
            "hint: add packages[\"dep\"].net, naming the hosts it reaches, in the project's \
             gro.policy.json to grant what packages imported"
        ]
    );
    assert_eq!(
        hints(vec![import("dep"), import("@s/b")]),
        [
            "hint: add packages[\"dep\"].net and packages[\"@s/b\"].net, naming the hosts each \
             reaches, in the project's gro.policy.json to grant what packages imported"
        ]
    );
}

/// Each need alone ends its hints with the line saying where grant flags
/// go when its hint names a flag to add, an entry's own directory named by
/// its flag or not, and never when it names none: a symlink's, a handle's,
/// or the policy file's.
#[test]
fn the_hints_say_where_flags_go_after_a_flag_to_add_alone() {
    use gro_runtime::resolver::Capability;
    use gro_runtime::{FsNeed, NeededGrant, NetNeed, Refusals};

    use super::EntryDir;
    use super::refusals::grant_hints;

    let go = "hint: grant flags go right after the command word, before any path or other arg";
    let dir = EntryDir {
        root: "/s/a".to_owned(),
        flag: ".".to_owned(),
        stopped_at: None,
    };
    let package = |capability: Capability| NeededGrant::Package {
        name: "dep".to_owned(),
        capability,
    };
    let flagged = [
        NeededGrant::Module(Capability::Env),
        NeededGrant::Module(Capability::Spawn),
        NeededGrant::Env("A".to_owned()),
        NeededGrant::Run("git".to_owned()),
        NeededGrant::RunEnv("A".to_owned()),
        NeededGrant::Fs(FsNeed::Read),
        NeededGrant::Fs(FsNeed::Write),
        NeededGrant::Fs(FsNeed::TopLevelEntry),
        NeededGrant::Fs(FsNeed::Temp),
        NeededGrant::Fs(FsNeed::EntryDirRead),
        NeededGrant::Fs(FsNeed::EntryDirWrite),
        NeededGrant::EntryDirImport,
        NeededGrant::RunIn,
        NeededGrant::Net(NetNeed::Host),
        NeededGrant::Net(NetNeed::Every),
        NeededGrant::Net(NetNeed::Named),
        NeededGrant::Net(NetNeed::Address),
        NeededGrant::Net(NetNeed::Redirect),
    ];
    let unflagged = [
        NeededGrant::Net(NetNeed::Child),
        NeededGrant::Fs(FsNeed::LinkTarget),
        NeededGrant::Fs(FsNeed::TopLevelDotEntry),
        NeededGrant::Fs(FsNeed::OpenDir),
        package(Capability::Exit),
        package(Capability::Fs),
        NeededGrant::PackageFs {
            name: "dep".to_owned(),
            need: FsNeed::Read,
        },
    ];
    for (needed, says) in flagged
        .iter()
        .map(|needed| (needed, true))
        .chain(unflagged.iter().map(|needed| (needed, false)))
    {
        let refused = Refusals {
            needed: vec![needed.clone()],
            ..Refusals::default()
        };
        for entry_dir in [None, Some(&dir)] {
            let hints = grant_hints(&refused, entry_dir);
            assert!(!hints.is_empty(), "{needed:?}");
            assert_eq!(
                hints.iter().filter(|hint| *hint == go).count(),
                usize::from(says),
                "{needed:?} {entry_dir:?}: {hints:?}"
            );
            assert_eq!(
                hints.last().map(String::as_str) == Some(go),
                says,
                "{needed:?}"
            );
        }
    }
}

/// The hint of what the policy file could accept names each package and kind
/// by its JSON path, the rows the run lacks first; a package whose name isn't
/// plainly npm's is left out, the line saying it shows some, as one past the
/// record's bound is, and there's none when it can show none.
#[test]
fn the_policy_s_hint_names_packages_and_kinds() {
    use gro_runtime::resolver::Capability::{self, Args, Exit, Stdout};
    use gro_runtime::{NameKind, NeededGrant, Refusals};

    let hints = |needed: &[(&str, Capability)], more: bool| {
        super::refusals::grant_hints(
            &Refusals {
                needed: needed
                    .iter()
                    .map(|(name, capability)| NeededGrant::Package {
                        name: (*name).to_owned(),
                        capability: *capability,
                    })
                    .collect(),
                more_names: if more {
                    vec![NameKind::Package]
                } else {
                    Vec::new()
                },
                ..Refusals::default()
            },
            None,
        )
    };
    let hint = |what: &str, paths: &str| {
        vec![format!(
            "hint: set {paths} to true in the project's gro.policy.json to grant {what} packages \
             imported"
        )]
    };
    assert_eq!(hints(&[], false), Vec::<String>::new());
    assert_eq!(
        hints(&[("a", Stdout)], false),
        hint("what", "packages[\"a\"].stdout")
    );
    assert_eq!(
        hints(&[("a.b_c~d-e", Args), ("@s/n", Exit)], false),
        hint(
            "what",
            "packages[\"a.b_c~d-e\"].args and packages[\"@s/n\"].exit"
        )
    );
    assert_eq!(
        hints(&[("a", Args)], true),
        hint("some of what", "packages[\"a\"].args")
    );
    for name in [
        "",
        ".a",
        "_a",
        "-A",
        "~",
        "a b",
        "a\"b",
        "a\u{1b}[31m",
        "a>b",
        "a*",
        "\u{fc}",
        "a\u{fc}",
        "@s/n\u{fc}",
        "a\u{202e}b",
        "\u{441}hal",
        "\u{3164}",
        "a!",
        "a/b",
        "/a",
        "@s",
        "@s/",
        "@/n",
        "@s/.n",
        "@s/n/o",
        "@@s/n",
    ] {
        assert_eq!(
            hints(&[(name, Args)], false),
            Vec::<String>::new(),
            "{name}"
        );
        assert_eq!(
            hints(&[(name, Args), ("a", Exit)], false),
            hint("some of what", "packages[\"a\"].exit"),
            "{name}"
        );
    }
}

/// The packages a policy file accepts are none of the run's grants: what the
/// project is granted, the programs pinned, and everything the run is handed
/// are the same with them as without.
#[test]
fn accepted_packages_widen_no_run() {
    use gro_runtime::policy::{AcceptedGrants, AcceptedPackage, Installed};
    use gro_runtime::{Authority, RunPins};

    let run = invocation(&[
        "--allow-env=HOME",
        "--allow-read=/r",
        "--allow-run=git",
        "a.js",
    ]);
    let packages = [AcceptedPackage {
        name: "dep".to_owned(),
        installed: Installed::At(PathBuf::from("/w/node_modules/dep")),
        accepted: AcceptedGrants {
            stdout: Some(gro_runtime::StdoutGrant {}),
            ..AcceptedGrants::default()
        },
    }];
    let environment = TestEnvironment::of(&[(b"PATH", b"/usr/bin:/bin"), (b"HOME", b"/h")]);
    let options = |packages: &[AcceptedPackage]| {
        let spec = RunSpec {
            packages,
            ..spec(&run)
        };
        runtime_options(&spec, &environment, GrantedDirs::default(), Path::new("/w"))
    };
    let (with, without) = (options(&packages), options(&[]));
    let grants = |authority: &Authority| match authority {
        Authority::Confined { project, packages } => (project.clone(), packages.clone()),
        Authority::Unconfined => panic!("a run without -A is confined"),
    };
    assert_eq!(grants(&with.authority).0, grants(&without.authority).0);
    assert_eq!(grants(&with.authority).1, packages);
    assert_eq!(grants(&without.authority).1, []);
    assert_eq!(
        with.env.iter().collect::<Vec<_>>(),
        without.env.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        with.spawn_env.iter().collect::<Vec<_>>(),
        without.spawn_env.iter().collect::<Vec<_>>()
    );
    assert_eq!(with.temp_dir, without.temp_dir);
    let pins = |authority: &Authority| {
        RunPins::pin(authority, Some("/usr/bin:/bin"), Path::new("/w")).files()
    };
    assert_eq!(pins(&with.authority), pins(&without.authority));
    // unconfined, it's handed none
    let run = invocation(&["-A", "a.js"]);
    let spec = RunSpec {
        packages: &packages,
        ..spec(&run)
    };
    let options = runtime_options(&spec, &environment, GrantedDirs::default(), Path::new("/w"));
    assert_eq!(options.authority, Authority::Unconfined);
}

/// Each free global's hint says what stands for it, in one shape.
#[test]
fn each_free_global_s_hint_says_what_stands_for_it() {
    use gro_runtime::{BINARY_NAME, FreeGlobal};

    use super::refusals::free_global_hint;

    let hints: Vec<String> = FreeGlobal::ALL.into_iter().map(free_global_hint).collect();
    let host = "a run reaches the system through Gro's host modules, each an import, like \
                    '@fuzdev/gro/fs.ts', '@fuzdev/gro/spawn.ts', and '@fuzdev/gro/env.ts'";
    assert_eq!(
        hints,
        [
            format!(
                "hint: {BINARY_NAME} has no global 'process': Gro's process modules are imports, \
                 and {BINARY_NAME} has '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts', \
                 '@fuzdev/gro/exit.ts', '@fuzdev/gro/stdin.ts', '@fuzdev/gro/stdout.ts', \
                 '@fuzdev/gro/stderr.ts', \
                 '@fuzdev/gro/cwd.ts', '@fuzdev/gro/pid.ts', and '@fuzdev/gro/runtime_version.ts'"
            ),
            format!("hint: {BINARY_NAME} has no global 'Deno': {host}"),
            format!("hint: {BINARY_NAME} has no global 'Bun': {host}"),
            format!(
                "hint: {BINARY_NAME} has no global 'require': it loads ES modules only, so use \
                 import or import()"
            ),
            format!("hint: {BINARY_NAME} has no global '__dirname': use import.meta.dirname"),
            format!("hint: {BINARY_NAME} has no global '__filename': use import.meta.filename"),
            format!("hint: {BINARY_NAME} has no global 'global': use globalThis"),
            format!(
                "hint: {BINARY_NAME} has no global 'Buffer': use Uint8Array, with TextEncoder and \
                 TextDecoder for text"
            ),
            format!(
                "hint: {BINARY_NAME} has no global 'fetch': the network is an import, net.fetch \
                 from '@fuzdev/gro/net.ts'"
            ),
        ]
    );
}

/// A builtin module the run's grants lack the row of names the flag
/// that grants it, first, once each, in the order each was needed,
/// naming no name; a row `gro run` always grants has no hint.
#[test]
fn the_module_hints_name_the_flag_first() {
    use gro_runtime::resolver::Capability;
    use gro_runtime::{NeededGrant, Refusals};

    use super::refusals::grant_hints;

    let hints = grant_hints(
        &Refusals {
            needed: vec![
                NeededGrant::Env("HOME".to_owned()),
                NeededGrant::Module(Capability::Spawn),
                NeededGrant::Module(Capability::Fs),
                NeededGrant::Module(Capability::Env),
            ],
            ..Refusals::default()
        },
        None,
    );
    assert_eq!(
        hints,
        [
            "hint: add --allow-run naming each program the run starts, or --allow-run-in \
                 naming a directory holding them, to grant the import of '@fuzdev/gro/spawn.ts'",
            "hint: add --allow-env naming each variable the run reads to grant the import of \
                 '@fuzdev/gro/env.ts'",
            "hint: add --allow-env=HOME to grant what env refused",
            "hint: grant flags go right after the command word, before any path or other arg",
        ]
    );
}

/// A refusal past an entry in no project's import graph hints the read
/// flag naming the entry's directory, quoted for a shell, or the fixed
/// line where the run can't name it as one directory.
#[test]
fn the_import_graph_hint_names_the_entry_s_directory() {
    use gro_runtime::{NeededGrant, Refusals};

    use super::EntryDir;
    use super::refusals::grant_hints;

    let refused = Refusals {
        needed: vec![NeededGrant::EntryDirImport],
        ..Refusals::default()
    };
    let fixed = "hint: add --allow-read naming the entry's directory to load its modules from disk";
    let go = "hint: grant flags go right after the command word, before any path or other arg";
    assert_eq!(grant_hints(&refused, None), [fixed, go]);
    let dir = |flag: &str| EntryDir {
        root: "/s/a b".to_owned(),
        flag: flag.to_owned(),
        stopped_at: None,
    };
    assert_eq!(grant_hints(&refused, Some(&dir("a,b"))), [fixed, go]);
    assert_eq!(
        grant_hints(&refused, Some(&dir("/s/a b"))),
        [
            "hint: /s/a b is in no project: no package.json at or above the entry holds more \
                 than \"type\" or \"sideEffects\". The run loads only the import graph it read \
                 before it started: add '--allow-read=/s/a b' to load from disk in the entry's \
                 directory",
            go,
        ]
    );
    // a walk that stopped at a world-writable directory says so, and how a
    // project above it is found
    let stopped = EntryDir {
        stopped_at: Some("/s".to_owned()),
        ..dir(".")
    };
    assert_eq!(
        grant_hints(&refused, Some(&stopped)),
        [
            "hint: /s/a b is in no project: the search for a package.json at or above the \
                 entry stopped at /s, which is world-writable, so nothing in it or above it is \
                 read. When the project's package.json is in it or above it, remove that \
                 directory's other-write bit (chmod o-w). The run loads only the import graph it \
                 read before it started: add --allow-read=. to load from disk in the entry's \
                 directory",
            go,
        ]
    );
}

/// The spawn hints name the programs a shell passes as printed, never
/// a path or a name a shell or the CLI would read otherwise, and the
/// variables to forward as env's rule names them, each line `some of
/// what` when it can't show every name of its kind, in the order env,
/// programs, variables, then fs.
#[test]
fn the_spawn_hints_name_plain_programs_and_variables() {
    use gro_runtime::{FsNeed, NameKind, NeededGrant, Refusals};

    use super::refusals::grant_hints;

    let hints = |needed: &[NeededGrant], more_names: &[NameKind]| {
        grant_hints(
            &Refusals {
                needed: needed.to_vec(),
                more_names: more_names.to_vec(),
                ..Refusals::default()
            },
            None,
        )
    };
    let run = |name: &str| NeededGrant::Run(name.to_owned());
    let run_env = |name: &str| NeededGrant::RunEnv(name.to_owned());
    assert_eq!(
        hints(
            &[
                NeededGrant::Fs(FsNeed::Temp),
                run_env("CARGO_HOME"),
                run("git"),
                NeededGrant::Env("HOME".to_owned()),
                run("c++"),
                run("x.py"),
                run("a_b-1"),
            ],
            &[]
        ),
        [
            "hint: add --allow-env=HOME to grant what env refused",
            "hint: add --allow-run=git,c++,x.py,a_b-1 to grant what spawn refused",
            "hint: add --allow-run-env=CARGO_HOME to grant what spawn refused",
            "hint: add --allow-temp to grant what fs refused",
            "hint: grant flags go right after the command word, before any path or other arg",
        ]
    );
    for unshown in [
        "./bin/tool",
        "-x",
        ".",
        "..",
        ".hidden",
        "_x",
        "+x",
        "a b",
        "$(x)",
        "a;b",
        "é",
        "a*",
    ] {
        assert_eq!(
            hints(&[run(unshown), run("git")], &[]),
            [
                "hint: add --allow-run=git to grant some of what spawn refused",
                "hint: grant flags go right after the command word, before any path or other arg",
            ],
            "{unshown}"
        );
        assert!(hints(&[run(unshown)], &[]).is_empty(), "{unshown}");
    }
    assert_eq!(
        hints(&[run("git"), run_env("A")], &[NameKind::Run]),
        [
            "hint: add --allow-run=git to grant some of what spawn refused",
            "hint: add --allow-run-env=A to grant what spawn refused",
            "hint: grant flags go right after the command word, before any path or other arg",
        ]
    );
}

/// The `--allow-run-env=` hint names each variable as env's rule names
/// them and a namespace's glob, a prefix of those characters holding a
/// letter or a digit and ending in `_`, then its `*`, in the order
/// needed, the whole value quoted for a shell when it holds a glob and
/// bare when it doesn't; any other glob, which would grant past a
/// namespace, one covering a registry token of cargo's, and any name of
/// another character, it leaves out, saying `some of what`, as it does past
/// its bound. Env's hint names no glob.
#[test]
fn the_run_env_hint_names_a_namespace_s_glob_quoted() {
    use gro_runtime::{NameKind, NeededGrant, Refusals};

    use super::refusals::grant_hints;

    let hints = |names: &[&str], more_names: &[NameKind]| {
        grant_hints(
            &Refusals {
                needed: names
                    .iter()
                    .map(|name| NeededGrant::RunEnv((*name).to_owned()))
                    .collect(),
                more_names: more_names.to_vec(),
                ..Refusals::default()
            },
            None,
        )
    };
    let all =
        |value: &str| format!("hint: add --allow-run-env={value} to grant what spawn refused");
    let some = |value: &str| {
        format!("hint: add --allow-run-env={value} to grant some of what spawn refused")
    };
    let go = "hint: grant flags go right after the command word, before any path or other arg";
    // a line and the one saying where its flag goes
    let flagged = |line: String| [line, go.to_owned()];
    assert_eq!(hints(&["RUSTC"], &[]), flagged(all("RUSTC")));
    assert_eq!(
        hints(&["RUSTC", "A_1", "b"], &[]),
        flagged(all("RUSTC,A_1,b"))
    );
    assert_eq!(hints(&["RUSTUP_*"], &[]), flagged(all("'RUSTUP_*'")));
    assert_eq!(
        hints(&["CARGO_PROFILE_*", "RUSTUP_*", "RUSTC"], &[]),
        flagged(all("'CARGO_PROFILE_*,RUSTUP_*,RUSTC'"))
    );
    assert_eq!(
        hints(&["RUSTC", "GIT_*"], &[]),
        flagged(all("'RUSTC,GIT_*'"))
    );
    assert_eq!(
        hints(&["A_B_*", "A_*", "1_*", "A__*", "_A_*"], &[]),
        flagged(all("'A_B_*,A_*,1_*,A__*,_A_*'"))
    );
    for unshown in [
        "A*",
        "CARGO*",
        "C_A*",
        "A_*_*",
        "a-b_*",
        "$X_*",
        "A B_*",
        "é_*",
        "A,B_*",
        "A'_*",
        "*",
        "_*",
        "__*",
        "a b",
        "$(x)",
        "A,B",
        "é",
        "CARGO_*",
        "CARGO_REGISTRY_*",
        "CARGO_REGISTRIES_*",
        "CARGO_REGISTRIES_MINE_*",
    ] {
        assert_eq!(
            hints(&[unshown, "GIT_*", "RUSTC"], &[]),
            flagged(some("'GIT_*,RUSTC'")),
            "{unshown}"
        );
        assert!(hints(&[unshown], &[]).is_empty(), "{unshown}");
    }
    assert_eq!(
        hints(&["GIT_*"], &[NameKind::RunEnv]),
        flagged(some("'GIT_*'"))
    );
    assert_eq!(
        hints(&["RUSTC"], &[NameKind::RunEnv]),
        flagged(some("RUSTC"))
    );
    let env = grant_hints(
        &Refusals {
            needed: vec![
                NeededGrant::Env("CARGO_*".to_owned()),
                NeededGrant::Env("HOME".to_owned()),
            ],
            ..Refusals::default()
        },
        None,
    );
    assert_eq!(
        env,
        [
            "hint: add --allow-env=HOME to grant some of what env refused",
            go
        ]
    );
}

/// A listed refusal's line names what refused it, and for `fs` the
/// kind of grant it needed in the words of that kind's hint, or that it
/// needed none, its message escaped.
#[test]
fn a_listed_refusal_names_what_refused_it_and_an_fs_one_its_need() {
    use gro_runtime::{AddressRefusal, FsNeed, Refusal, RefusedBy};

    use super::refusals::refusal_line;

    let line = |by: RefusedBy, message: &str| {
        refusal_line(&Refusal {
            by,
            message: message.to_owned(),
            package: None,
        })
    };
    assert_eq!(
        line(RefusedBy::Fs(Some(FsNeed::Read)), "not_granted: /r"),
        "error: fs refused a read: not_granted: /r"
    );
    assert_eq!(
        line(RefusedBy::Fs(Some(FsNeed::LinkTarget)), "not_granted: /l"),
        "error: fs refused a symlink leaving its root: not_granted: /l"
    );
    assert_eq!(
        line(RefusedBy::Fs(Some(FsNeed::Write)), "not_granted: /w"),
        "error: fs refused a write: not_granted: /w"
    );
    assert_eq!(
        line(RefusedBy::Fs(Some(FsNeed::OpenDir)), "not_granted: /o"),
        "error: fs refused what the run grants: not_granted: /o"
    );
    assert_eq!(
        line(RefusedBy::Fs(None), "not_granted: /n\u{1b}[2K\u{2028}"),
        "error: fs refused what no grant allows: not_granted: /n\\u{1b}[2K\\u{2028}"
    );
    assert_eq!(
        line(RefusedBy::Env, "not_granted: HOME\n"),
        "error: env refused: not_granted: HOME\\u{a}"
    );
    assert_eq!(
        line(RefusedBy::Net(None), "not_granted: b.test:443"),
        "error: net refused: not_granted: b.test:443"
    );
    assert_eq!(
        line(
            RefusedBy::Net(Some(AddressRefusal::of([10, 0, 0, 5].into()))),
            "not_granted: 10.0.0.5:80"
        ),
        "error: net refused 10.0.0.5, a private address: not_granted: 10.0.0.5:80"
    );
    let of_package = |by: RefusedBy, name: &str, message: &str| {
        refusal_line(&Refusal {
            by,
            message: message.to_owned(),
            package: Some(name.to_owned()),
        })
    };
    assert_eq!(
        of_package(RefusedBy::Net(None), "dep", "not_granted: b.test:443"),
        "error: net refused package 'dep': not_granted: b.test:443"
    );
    assert_eq!(
        of_package(
            RefusedBy::Net(Some(AddressRefusal::of([10, 0, 0, 5].into()))),
            "a\u{1b}",
            "not_granted: 10.0.0.5:80"
        ),
        "error: net refused package 'a\\u{1b}' the address 10.0.0.5, a private address: not_granted: \
         10.0.0.5:80"
    );
    assert_eq!(
        line(RefusedBy::Import, "cannot resolve 'ext:x'"),
        "error: import() refused: cannot resolve 'ext:x'"
    );
    assert_eq!(
        line(RefusedBy::Spawn, "not_granted: git\u{1b}[2K"),
        "error: spawn refused: not_granted: git\\u{1b}[2K"
    );
}

/// A flag's directory is noted when its real path isn't its text,
/// resolved against the working directory with its `.` and `..`
/// resolved by their text: through a symlink, a `..` after one
/// included, and never for a path that is real already however it's
/// spelled; the typed text and the real path printed escaped.
#[test]
fn a_flag_through_a_symlink_is_noted_with_its_real_path() {
    use std::path::Path;

    use super::grant_note;
    use crate::cli::ListFlag;

    let note = |flag: ListFlag, dir: &str, real: &str| {
        grant_note(flag, None, dir, &Path::new("/c").join(dir), Path::new(real))
    };
    for dir in [
        "d", "./d", "d/", "d/.", "x/../d", "/c/d", "/c//d/", "/../c/d",
    ] {
        assert_eq!(note(ListFlag::Read, dir, "/c/d"), None, "{dir}");
    }
    assert_eq!(
        note(ListFlag::Read, "l", "/elsewhere"),
        Some("note: --allow-read=l grants /elsewhere".to_owned())
    );
    assert_eq!(
        note(ListFlag::Write, "l/..", "/r"),
        Some("note: --allow-write=l/.. grants /r".to_owned())
    );
    assert_eq!(
        note(ListFlag::Read, "l\u{1b}[2K", "/r\u{202e}"),
        Some("note: --allow-read=l\\u{1b}[2K grants /r\\u{202e}".to_owned())
    ); // the write flag of one program names it, escaped too
    assert_eq!(
        grant_note(
            ListFlag::RunWrite,
            Some("v\u{1b}"),
            "l",
            Path::new("/c/l"),
            Path::new("/r")
        ),
        Some("note: --allow-run-write=v\\u{1b}:l grants /r".to_owned())
    );
}

/// For a command of Gro's, a directory any directory flag lists that
/// lies inside the project by its text, relative or absolute, and
/// leads out of it through a symlink is refused, naming the flag as
/// written and the real path to type instead; one leading through a
/// symlink that stays inside is noted, as is one typed outside; and
/// `gro run` notes each, the path being the person's.
#[test]
fn a_command_s_directory_leading_out_of_the_project_is_refused() {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{DirCheck, GrantedDirs, granted_dirs};
    use crate::cli::{FlagDirs, ListFlag};
    use crate::error::CliError;

    let base = RemovedOnDrop::new("gro_cli_leaves_project");
    let base = &base.0;
    let root = base.join("project");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(base.join("outside")).unwrap();
    std::os::unix::fs::symlink("../outside", root.join("out")).unwrap();
    std::os::unix::fs::symlink("src", root.join("in")).unwrap();
    std::os::unix::fs::symlink(".", root.join("self")).unwrap();
    std::os::unix::fs::symlink("outside", base.join("link")).unwrap();
    // the project by another path, a link to it outside, as a `$PWD`
    // through a symlinked directory names it
    std::os::unix::fs::symlink("project", base.join("alias")).unwrap();
    let outside = base.join("outside");
    let flags = |flag: ListFlag, dir: &str| {
        let mut dirs = FlagDirs::default();
        let dir = BTreeSet::from([dir.to_owned()]);
        match flag {
            ListFlag::Read => dirs.read = dir,
            ListFlag::Write => dirs.write = dir,
            ListFlag::RunIn => dirs.run_in = dir,
            ListFlag::RunWrite => dirs.run_write = BTreeMap::from([("vitest".to_owned(), dir)]),
            ListFlag::Env | ListFlag::Net | ListFlag::Run | ListFlag::RunEnv => unreachable!(),
        }
        dirs
    };
    let refused = |flag: ListFlag, dir: &str| match granted_dirs(
        &flags(flag, dir),
        &root,
        DirCheck::Project(&root),
    ) {
        Err(error @ CliError::LeavesProject { .. }) => {
            assert_eq!(error.exit_code(), crate::EXIT_USAGE);
            error.to_string()
        }
        other => panic!("{flag} {dir}: {other:?}"),
    };
    let mut results = Vec::new();
    for flag in [
        ListFlag::Read,
        ListFlag::Write,
        ListFlag::RunIn,
        ListFlag::RunWrite,
    ] {
        let program = if flag == ListFlag::RunWrite {
            "vitest:"
        } else {
            ""
        };
        for dir in [
            "out",
            "./out/",
            "src/../out",
            &root.join("out").to_string_lossy(),
            "../alias/out",
            &base.join("alias/out").to_string_lossy(),
            "self/out",
        ] {
            results.push((
                refused(flag, dir),
                format!(
                    "{flag}={program}{dir} names {dir}, which leads out of the project to {} \
                         through a symlink: a directory typed inside the project must be inside \
                         it, so name {} itself to grant it",
                    outside.display(),
                    outside.display()
                ),
            ));
        }
        // inside through a symlink, the root itself through one, and
        // outside by its text, noted
        for (dir, real) in [
            ("in", root.join("src")),
            ("self", root.clone()),
            ("../link", outside.clone()),
        ] {
            let granted = granted_dirs(&flags(flag, dir), &root, DirCheck::Project(&root)).unwrap();
            assert_eq!(
                granted.notes,
                [format!(
                    "note: {flag}={program}{dir} grants {}",
                    real.display()
                )],
                "{flag} {dir}"
            );
        }
        // `gro run` notes it
        let granted = granted_dirs(&flags(flag, "out"), &root, DirCheck::Noted).unwrap();
        assert_eq!(
            granted.notes,
            [format!(
                "note: {flag}={program}out grants {}",
                outside.display()
            )]
        );
    }
    // the run's write directories stay apart from every grant of the
    // realm's
    let granted = granted_dirs(
        &flags(ListFlag::RunWrite, "../outside"),
        &root,
        DirCheck::Project(&root),
    )
    .unwrap();
    assert_eq!(granted.dirs, GrantedDirs::default());
    assert!(granted.resolved.is_empty());
    assert_eq!(
        granted.run_writes,
        [gro_runtime::confine::plan::RunWriteDir {
            named: "vitest".to_owned(),
            dir: "../outside".to_owned(),
            real: outside,
        }]
    );
    for (found, expected) in results {
        assert_eq!(found, expected);
    }
}

/// A directory of a test's own under the system's temporary directory,
/// by its real path, removed with what it holds when dropped, a failed
/// case's included.
struct RemovedOnDrop(PathBuf);

impl RemovedOnDrop {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("{name}_{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        Self(base)
    }
}

impl Drop for RemovedOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// For a command of Gro's, a directory any directory flag lists whose
/// real path lies in a top-level dot-entry or `node_modules` its text
/// doesn't name is refused, naming that entry's path to type instead:
/// through a link in a directory, a top-level link, a link into
/// `node_modules`, and the project reached through a link outside it.
/// The entry named outright is honored, by any spelling, as before; a
/// link inside to an ordinary directory is noted; and `gro run` notes
/// the link into the entry.
#[test]
fn a_command_s_directory_leading_into_an_unnamed_entry_is_refused() {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{DirCheck, granted_dirs};
    use crate::cli::{FlagDirs, ListFlag};
    use crate::error::CliError;

    let base = RemovedOnDrop::new("gro_cli_into_entry");
    let base = &base.0;
    let root = base.join("project");
    for dir in ["src/lib", ".git/hooks", "node_modules/x"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::os::unix::fs::symlink("../.git", root.join("src/fixtures")).unwrap();
    std::os::unix::fs::symlink(".git", root.join("out")).unwrap();
    std::os::unix::fs::symlink("../node_modules/x", root.join("src/nm")).unwrap();
    std::os::unix::fs::symlink("lib", root.join("src/in")).unwrap();
    std::os::unix::fs::symlink("project", base.join("alias")).unwrap();
    let flags = |flag: ListFlag, dir: &str| {
        let mut dirs = FlagDirs::default();
        let dir = BTreeSet::from([dir.to_owned()]);
        match flag {
            ListFlag::Read => dirs.read = dir,
            ListFlag::Write => dirs.write = dir,
            ListFlag::RunIn => dirs.run_in = dir,
            ListFlag::RunWrite => dirs.run_write = BTreeMap::from([("vitest".to_owned(), dir)]),
            ListFlag::Env | ListFlag::Net | ListFlag::Run | ListFlag::RunEnv => unreachable!(),
        }
        dirs
    };
    let alias = base.join("alias");
    for flag in [
        ListFlag::Read,
        ListFlag::Write,
        ListFlag::RunIn,
        ListFlag::RunWrite,
    ] {
        let program = if flag == ListFlag::RunWrite {
            "vitest:"
        } else {
            ""
        };
        for (dir, entry) in [
            ("src/fixtures", ".git"),
            ("src/fixtures/hooks", ".git/hooks"),
            ("out", ".git"),
            ("./out/hooks", ".git/hooks"),
            ("src/nm", "node_modules/x"),
            (&alias.join("src/fixtures").to_string_lossy(), ".git"),
            ("../alias/out", ".git"),
        ] {
            match granted_dirs(&flags(flag, dir), &root, DirCheck::Project(&root)) {
                Err(error @ CliError::LinksIntoEntry { .. }) => {
                    assert_eq!(error.exit_code(), crate::EXIT_USAGE);
                    assert_eq!(
                        error.to_string(),
                        format!(
                            "{flag}={program}{dir} names {dir}, which leads through a symlink \
                                 to {entry}: name {entry} itself to grant it"
                        )
                    );
                }
                other => panic!("{flag} {dir}: {other:?}"),
            }
        }
        // the entry named outright, by any spelling, as before
        for dir in [
            ".git",
            "./.git/hooks",
            &root.join(".git").to_string_lossy(),
            &alias.join(".git/hooks").to_string_lossy(),
            "node_modules/x",
            "src/../node_modules",
        ] {
            let granted = granted_dirs(&flags(flag, dir), &root, DirCheck::Project(&root))
                .unwrap_or_else(|error| panic!("{flag} {dir}: {error}"));
            assert!(
                granted.notes.is_empty() || dir.starts_with(&*alias.to_string_lossy()),
                "{flag} {dir}: {:?}",
                granted.notes
            );
        }
        // a link inside to an ordinary directory is noted
        let granted =
            granted_dirs(&flags(flag, "src/in"), &root, DirCheck::Project(&root)).unwrap();
        assert_eq!(
            granted.notes,
            [format!(
                "note: {flag}={program}src/in grants {}",
                root.join("src/lib").display()
            )]
        );
        // `gro run` notes the link into the entry
        let granted = granted_dirs(&flags(flag, "src/fixtures"), &root, DirCheck::Noted).unwrap();
        assert_eq!(
            granted.notes,
            [format!(
                "note: {flag}={program}src/fixtures grants {}",
                root.join(".git").display()
            )]
        );
    }
}

/// A verb's run grants the env and spawn host modules though it names
/// nothing for them, since its entry imports both; each table program
/// by its policy, a flag's by the flag; a child's environment read
/// whole when a program may be passed it, else the base set and what
/// the table's lists and the flags name; and its condition.
#[test]
fn a_verb_s_run_grants_its_closure_s_programs_by_their_policies() {
    use std::collections::BTreeSet;

    use gro_runtime::{EnvPattern, PassEnvGrant, ProgramGrant};

    use crate::cli::{FlagDirs, NamedGrant, RunGrant};
    use crate::start::RunStart;
    use crate::verb::prepass::CommandStart;

    let vars: &[(&[u8], &[u8])] = &[(b"PATH", b"/bin"), (b"GIT_DIR", b"/g"), (b"SECRET", b"s")];
    let git = ProgramGrant::Table {
        pass_env: PassEnvGrant::Names(vec![EnvPattern::Prefix("GIT_".to_owned())]),
        env: BTreeMap::new(),
    };
    let vitest = ProgramGrant::Table {
        pass_env: PassEnvGrant::All {
            omit_env: BTreeSet::new(),
        },
        env: BTreeMap::new(),
    };
    let run = |programs: &[(&str, &ProgramGrant)], development| RunStart {
        cli_args: vec!["check".to_owned()],
        root: PathBuf::from("/w"),
        cwd: PathBuf::from("/w"),
        grant: RunGrant::Named(NamedGrant {
            env: BTreeSet::new(),
            temp: false,
            run: programs
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .chain(["cargo".to_owned()])
                .collect(),
            run_env: BTreeSet::new(),
            net: BTreeSet::new(),
        }),
        dirs: FlagDirs::default(),
        flag_dirs: FlagDirs::default(),
        run_writes: BTreeMap::new(),
        may_start: BTreeSet::new(),
        policy: crate::verb::fallback::FallbackPolicy::All,
        policy_file: gro_runtime::policy::Policy::default(),
        development,
        front: CommandStart {
            written: vec!["check".to_owned()],
            grant_flags: Vec::new(),
            writes_root: false,
            tools: BTreeMap::new(),
            declared: BTreeSet::new(),
            programs: programs
                .iter()
                .map(|(name, program)| ((*name).to_owned(), (*program).clone()))
                .collect(),
            gro: None,
            gro_checkout: false,
            home: None,
            log_level: None,
            version: String::new(),
            listed_task: None,
            policy_step: crate::verb::prepass::PolicyStep::Skip,
        },
    };
    let options = |run: &RunStart<CommandStart>, environment: &TestEnvironment| {
        runtime_options(
            &super::start_spec(&RunStart::from(run.clone()), &[]),
            environment,
            GrantedDirs::default(),
            Path::new("/w"),
        )
    };
    let listed = TestEnvironment::of(vars);
    let git_only = options(&run(&[("git", &git)], true), &listed);
    let read: Vec<(&str, &str)> = git_only.spawn_env.iter().collect();
    assert_eq!(read, [("PATH", "/bin"), ("GIT_DIR", "/g")]);
    assert!(git_only.conditions.development);
    assert_eq!(git_only.args, ["check"]);
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = git_only.authority
    else {
        panic!("confined");
    };
    assert_eq!(grants.env.map(|env| env.names), Some(BTreeSet::new()));
    let spawn = grants.spawn.unwrap();
    assert_eq!(spawn.programs["git"], git);
    assert_eq!(
        spawn.programs["cargo"],
        ProgramGrant::Flag {
            forward: Vec::new(),
            unflagged: Vec::new(),
        }
    );
    let whole = TestEnvironment::of(vars);
    let with_vitest = options(
        &run(
            &[("git", &git), ("node_modules/.bin/vitest", &vitest)],
            false,
        ),
        &whole,
    );
    let read: Vec<(&str, &str)> = with_vitest.spawn_env.iter().collect();
    assert_eq!(read, [("PATH", "/bin"), ("GIT_DIR", "/g"), ("SECRET", "s")]);
    assert!(!with_vitest.conditions.development);
}

/// `--allow-run=` grants the spawn host module its programs, each
/// forwarded what `--allow-run-env=` lists, and the run reads for
/// children the base set and each exact name, by name, the whole
/// environment's listing only when a glob is granted, keeping what a
/// glob covers; a run granting no program reads none of it, and `-A`
/// hands children what it reads for `env`, everything.
#[test]
fn allow_run_grants_its_programs_and_reads_only_what_children_may_get() {
    use gro_runtime::{EnvPattern, ProgramGrant, SpawnGrant};

    let vars: &[(&[u8], &[u8])] = &[
        (b"PATH", b"/bin"),
        (b"HOME", b"/h"),
        (b"CARGO_HOME", b"/c\xff"),
        (b"CARGO\xff", b"x"),
        (b"XCARGO_HOME", b"x"),
        (b"SECRET", b"s"),
        (b"TOKEN", b"t"),
    ];
    let run = invocation(&[
        "--allow-run=git,cargo",
        "--allow-run-env=TOKEN,UNSET",
        "a.js",
    ]);
    let environment = TestEnvironment::of(vars);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    let forward = vec![
        EnvPattern::Exact("TOKEN".to_owned()),
        EnvPattern::Exact("UNSET".to_owned()),
    ];
    let program = ProgramGrant::Flag {
        forward,
        unflagged: Vec::new(),
    };
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    assert_eq!(
        grants.spawn,
        Some(SpawnGrant {
            programs: [
                ("cargo".to_owned(), program.clone()),
                ("git".to_owned(), program),
            ]
            .into(),
            exec_roots: BTreeMap::new(),
        })
    );
    assert_eq!(
        *environment.asked.borrow(),
        [
            "PATH",
            "HOME",
            "TMPDIR",
            "TERM",
            "NO_COLOR",
            "FORCE_COLOR",
            "TOKEN",
            "UNSET"
        ]
    );
    assert!(!environment.listed.get());
    let read: Vec<(&str, &str)> = options.spawn_env.iter().collect();
    assert_eq!(read, [("PATH", "/bin"), ("HOME", "/h"), ("TOKEN", "t")]);
    assert_eq!(options.env, gro_runtime::EnvVars::default());

    // what the program-needs rows pass each program, for it alone, with
    // git's glob then read from the whole environment, and no `CARGO_*`
    let needs = RunNeeds::of([("git", None), ("cargo", None)], false);
    let vars: &[(&[u8], &[u8])] = &[
        (b"PATH", b"/bin"),
        (b"CARGO_HOME", b"/c"),
        (b"CARGO_REGISTRY_TOKEN", b"t"),
        (b"GIT_DIR", b"/g"),
        (b"TOKEN", b"t"),
    ];
    let environment = TestEnvironment::of(vars);
    let options = runtime_options(
        &spec(&run).with_needs(&needs),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    let programs = grants.spawn.unwrap().programs;
    let flag = |names: &[&str]| ProgramGrant::Flag {
        forward: ["TOKEN", "UNSET"]
            .map(|name| EnvPattern::parse(name).unwrap())
            .to_vec(),
        unflagged: names
            .iter()
            .map(|name| EnvPattern::parse(name).unwrap())
            .collect(),
    };
    assert_eq!(
        programs["git"],
        flag(&["GIT_*", "XDG_CONFIG_HOME", "SUDO_UID"])
    );
    assert_eq!(programs["cargo"], flag(&["CARGO_HOME", "CARGO_TARGET_DIR"]));
    assert_eq!(options.spawn_env.get("CARGO_REGISTRY_TOKEN"), None);
    assert_eq!(options.spawn_env.get("CARGO_HOME"), Some("/c"));
    assert_eq!(options.spawn_env.get("GIT_DIR"), Some("/g"));

    let vars: &[(&[u8], &[u8])] = &[
        (b"PATH", b"/bin"),
        (b"HOME", b"/h"),
        (b"CARGO_HOME", b"/c\xff"),
        (b"CARGO\xff", b"x"),
        (b"XCARGO_HOME", b"x"),
        (b"SECRET", b"s"),
        (b"TOKEN", b"t"),
    ];
    let run = invocation(&["--allow-run=git", "--allow-run-env=CARGO_*", "a.js"]);
    let environment = TestEnvironment::of(vars);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    assert!(environment.listed.get());
    let read: Vec<(&str, &str)> = options.spawn_env.iter().collect();
    assert_eq!(
        read,
        [
            ("PATH", "/bin"),
            ("HOME", "/h"),
            ("CARGO_HOME", "/c\u{fffd}")
        ]
    );

    // the variables' flag names nothing without a program, so a run
    // granting no program reads nothing for children
    let run = invocation(&["--allow-env=HOME", "a.js"]);
    let environment = TestEnvironment::of(vars);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    assert_eq!(*environment.asked.borrow(), ["HOME"]);
    assert_eq!(options.spawn_env, gro_runtime::EnvVars::default());

    let run = invocation(&["--allow-run=git", "-A", "a.js"]);
    let environment = TestEnvironment::of(vars);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    assert_eq!(options.authority, gro_runtime::Authority::Unconfined);
    assert_eq!(options.spawn_env, options.env);
    assert_eq!(options.spawn_env.iter().count(), 6);
}

/// `--allow-run-in=` grants `spawn` with its exec roots, each as the
/// flags resolved it, passed what `--allow-run-env=` forwards, though
/// no program is named, and reads what a child may be given; with
/// neither flag, the run grants no `spawn` and reads nothing for
/// children.
#[test]
fn allow_run_in_grants_exec_roots_and_reads_what_children_may_get() {
    let id = gro_runtime::file_id::FileId {
        dev: 1,
        ino: 2,
        born: None,
    };
    let dir = GrantedDir {
        real: "/real/x".into(),
        id,
    };
    let dirs = GrantedDirs {
        exec_roots: [(PathBuf::from("/x"), dir.clone())].into(),
        ..GrantedDirs::default()
    };
    let run = invocation(&["--allow-run-in=/x", "--allow-run-env=A", "a.js"]);
    assert!(super::grants_programs(&run.grant, &run.dirs));
    let environment = TestEnvironment::of(&[(b"A", b"1"), (b"PATH", b"/bin")]);
    let options = runtime_options(&spec(&run), &environment, dirs, Path::new("/w"));
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    let forward = vec![gro_runtime::EnvPattern::Exact("A".to_owned())];
    assert_eq!(
        grants.spawn,
        Some(gro_runtime::SpawnGrant {
            programs: BTreeMap::new(),
            exec_roots: [(
                PathBuf::from("/x"),
                gro_runtime::ExecRootGrant { dir, forward }
            )]
            .into(),
        })
    );
    assert_eq!(
        options.spawn_env.iter().collect::<Vec<_>>(),
        [("PATH", "/bin"), ("A", "1")]
    );
    let run = invocation(&["--allow-read=/x", "a.js"]);
    assert!(!super::grants_programs(&run.grant, &run.dirs));
    let environment = TestEnvironment::of(&[(b"PATH", b"/bin")]);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    let gro_runtime::Authority::Confined {
        project: grants, ..
    } = options.authority
    else {
        panic!("a run without -A is confined");
    };
    assert_eq!(grants.spawn, None);
    assert!(environment.asked.borrow().is_empty());
}

/// The variable a child of [`a_refused_raise_of_the_open_files_limit_fails_nothing`]
/// runs its half by.
const READY_CHILD: &str = "GRO_CLI_TEST_READY_CHILD";

/// A run that grants a program is made ready to start them though the
/// kernel refuses to raise the soft limit on open descriptors, as Node
/// goes on: the raise is best-effort. In a child process, since making
/// ready marks every inherited descriptor close-on-exec.
#[test]
fn a_refused_raise_of_the_open_files_limit_fails_nothing() {
    if std::env::var_os(READY_CHILD).is_some() {
        let refused = || Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(super::ready_to_spawn(refused).is_ok());
        return;
    }
    let test = "run::tests::a_refused_raise_of_the_open_files_limit_fails_nothing";
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture", "--quiet"])
        .env(READY_CHILD, "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // a filter that matches no test exits 0 as well
    assert!(String::from_utf8_lossy(&output.stdout).contains(" 1 passed;"));
}

/// The variables' `Debug` names them and prints no value.
#[test]
fn the_variables_debug_prints_no_value() {
    let run = invocation(&["--allow-env=TOKEN", "a.js"]);
    let environment = TestEnvironment::of(&[(b"TOKEN", b"secret-value")]);
    let options = runtime_options(
        &spec(&run),
        &environment,
        GrantedDirs::default(),
        Path::new("/w"),
    );
    let printed = format!("{options:?}");
    assert!(printed.contains("TOKEN"), "{printed}");
    assert!(!printed.contains("secret-value"), "{printed}");
}

/// A package's `fs` refusal names the package, its need in the hint's
/// words, `what its handle lacks` for a handle to open and `a symlink
/// leaving a directory it's accepted` for a link; its hints come one per
/// package and kind, each naming the JSON path the policy file would
/// accept it at, never a path, after the line for the packages whose `fs`
/// import the file could accept, and before the run's own flag hints, which
/// still print where the run lacks the grant too.
#[test]
fn a_package_s_fs_refusal_names_the_package_and_its_entry() {
    use gro_runtime::resolver::Capability;
    use gro_runtime::{FsNeed, NeededGrant, Refusal, Refusals, RefusedBy};

    use super::refusals::{grant_hints, refusal_line};

    let line = |need: Option<FsNeed>| {
        refusal_line(&Refusal {
            by: RefusedBy::Fs(need),
            message: "not_granted: /p/secret".to_owned(),
            package: Some("dep".to_owned()),
        })
    };
    for (need, words) in [
        (Some(FsNeed::Read), "a read"),
        (Some(FsNeed::Write), "a write"),
        (
            Some(FsNeed::LinkTarget),
            "a symlink leaving a directory it's accepted",
        ),
        (Some(FsNeed::Temp), "a temporary directory"),
        (Some(FsNeed::OpenDir), "what its handle lacks"),
        (None, "what no grant allows"),
    ] {
        assert_eq!(
            line(need),
            format!("error: fs refused package 'dep' {words}: not_granted: /p/secret")
        );
    }
    assert_eq!(
        refusal_line(&Refusal {
            by: RefusedBy::Fs(Some(FsNeed::Read)),
            message: "not_granted: /p".to_owned(),
            package: Some("a\u{1b}".to_owned()),
        }),
        "error: fs refused package 'a\\u{1b}' a read: not_granted: /p"
    );
    let package = |name: &str, need| NeededGrant::PackageFs {
        name: name.to_owned(),
        need,
    };
    let hints = grant_hints(
        &Refusals {
            needed: vec![
                package("dep", FsNeed::Read),
                NeededGrant::Package {
                    name: "other".to_owned(),
                    capability: Capability::Fs,
                },
                package("dep", FsNeed::Write),
                NeededGrant::Fs(FsNeed::Write),
                package("@s/b", FsNeed::Temp),
                NeededGrant::Fs(FsNeed::Temp),
                package("dep", FsNeed::OpenDir),
                package("dep", FsNeed::LinkTarget),
                package("not a name", FsNeed::Read),
                NeededGrant::Package {
                    name: "args_pkg".to_owned(),
                    capability: Capability::Args,
                },
            ],
            ..Refusals::default()
        },
        None,
    );
    assert_eq!(
        hints,
        [
            "hint: set packages[\"args_pkg\"].args to true in the project's gro.policy.json to \
             grant what packages imported",
            "hint: add packages[\"other\"].fs, naming the directories each reads and writes, in \
             the project's gro.policy.json to grant what packages imported",
            "hint: add the directory to packages[\"dep\"].fs.read in the project's \
             gro.policy.json to grant what fs refused package 'dep'",
            "hint: add the directory to packages[\"dep\"].fs.write, at or beneath one \
             packages[\"dep\"].fs.read names, in the project's gro.policy.json to grant what fs \
             refused package 'dep'",
            "hint: set packages[\"@s/b\"].fs.temp to true in the project's gro.policy.json to \
             grant what fs refused package '@s/b'",
            "hint: what fs refused package 'dep' is granted it: open the directory with \
             fs.open_dir and use that handle",
            "hint: fs refused package 'dep' a symlink leaving a directory gro.policy.json \
             accepts it: accept the target's directory in the project by its own path and \
             open it there with fs.open_dir, or keep the link within the directory",
            "hint: add --allow-write naming the directory to grant what fs refused, then open it \
             with fs.open_dir and write through that handle",
            "hint: add --allow-temp to grant what fs refused",
            "hint: grant flags go right after the command word, before any path or other arg",
        ]
    );
}
