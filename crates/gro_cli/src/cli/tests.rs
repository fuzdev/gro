use std::collections::{BTreeMap, BTreeSet};

use gro_runtime::BINARY_NAME;
use gro_runtime::net_hosts::{GrantFault, HostFault};
use gro_runtime::policy::POLICY_FILE;

use super::run_flags::{
    DirFlagFault, EnvFlagFault, GrantListError, NetFlagFault, RunEnvFlagFault, RunFlagFault,
};
use super::{
    FlagDirs, Invocation, ListFlag, NamedGrant, POLICY, RUN_DESCRIPTION, RunGrant, Task, parse,
    run_help,
};
use crate::EXIT_USAGE;
use crate::error::CliError;

/// What `parse` makes of `gro run`'s arguments, in a form to compare.
#[derive(Debug, PartialEq)]
enum Run {
    /// The file, then the script's arguments.
    Runs(String, Vec<String>),
    /// `run`'s help.
    Help,
    /// [`CliError::RunNoFile`].
    NoFile,
    /// [`CliError::RunOption`], naming the option.
    Option(String),
    /// [`GrantListError::EnvBare`].
    AllowEnvBare,
    /// [`GrantListError::EnvName`].
    AllowEnvName(EnvFlagFault),
    /// [`GrantListError::DirsBare`].
    AllowDirsBare(ListFlag),
    /// [`GrantListError::Dir`].
    AllowDir(ListFlag, DirFlagFault),
    /// [`GrantListError::TempValue`].
    AllowTempValue,
    /// [`GrantListError::NetBare`].
    AllowNetBare,
    /// [`GrantListError::NetHost`].
    AllowNetHost(NetFlagFault),
    /// [`GrantListError::RunBare`].
    AllowRunBare,
    /// [`GrantListError::RunName`].
    AllowRunName(RunFlagFault),
    /// [`GrantListError::RunEnvBare`].
    AllowRunEnvBare,
    /// [`GrantListError::RunEnvName`].
    AllowRunEnvName(RunEnvFlagFault),
    /// [`CliError::AllowRunEnvAlone`].
    AllowRunEnvAlone,
    /// [`GrantListError::RunWriteBare`].
    AllowRunWriteBare,
    /// [`GrantListError::RunWriteShape`].
    AllowRunWriteShape,
    /// [`GrantListError::RunWriteProgram`].
    AllowRunWriteProgram(RunFlagFault),
    /// [`CliError::AllowRunWriteAlone`].
    AllowRunWriteAlone,
    /// [`CliError::RunWriteUngranted`], naming the program.
    UngrantedRunWrite(String),
}

fn run_outcome(args: &[&str]) -> Run {
    match parse(args) {
        Ok(Invocation::Run(run)) => Run::Runs(run.file.to_str().unwrap().to_owned(), run.args),
        Ok(Invocation::Sized(Task::Help(help))) if help == run_help() => Run::Help,
        Err(CliError::RunNoFile) => Run::NoFile,
        Err(CliError::RunOption(option)) => Run::Option(option),
        Err(CliError::GrantList(GrantListError::EnvBare)) => Run::AllowEnvBare,
        Err(CliError::GrantList(GrantListError::EnvName(fault))) => Run::AllowEnvName(fault),
        Err(CliError::GrantList(GrantListError::DirsBare(flag))) => Run::AllowDirsBare(flag),
        Err(CliError::GrantList(GrantListError::Dir(flag, fault))) => Run::AllowDir(flag, fault),
        Err(CliError::GrantList(GrantListError::TempValue)) => Run::AllowTempValue,
        Err(CliError::GrantList(GrantListError::NetBare)) => Run::AllowNetBare,
        Err(CliError::GrantList(GrantListError::NetHost(fault))) => Run::AllowNetHost(fault),
        Err(CliError::GrantList(GrantListError::RunBare)) => Run::AllowRunBare,
        Err(CliError::GrantList(GrantListError::RunName(fault))) => Run::AllowRunName(fault),
        Err(CliError::GrantList(GrantListError::RunEnvBare)) => Run::AllowRunEnvBare,
        Err(CliError::GrantList(GrantListError::RunEnvName(fault))) => Run::AllowRunEnvName(fault),
        Err(CliError::AllowRunEnvAlone) => Run::AllowRunEnvAlone,
        Err(CliError::GrantList(GrantListError::RunWriteBare)) => Run::AllowRunWriteBare,
        Err(CliError::GrantList(GrantListError::RunWriteShape)) => Run::AllowRunWriteShape,
        Err(CliError::GrantList(GrantListError::RunWriteProgram(fault))) => {
            Run::AllowRunWriteProgram(fault)
        }
        Err(CliError::AllowRunWriteAlone) => Run::AllowRunWriteAlone,
        Err(CliError::RunWriteUngranted(program)) => Run::UngrantedRunWrite(program),
        _ => panic!("{args:?} is not one of run's outcomes"),
    }
}

/// What `gro run` with `args` (after `run`) grants.
fn grant(args: &[&str]) -> RunGrant {
    let args = [&["run"][..], args].concat();
    match parse(&args) {
        Ok(Invocation::Run(run)) => run.grant,
        _ => panic!("{args:?} runs a file"),
    }
}

fn env(names: &[&str]) -> RunGrant {
    RunGrant::Named(NamedGrant {
        env: names.iter().map(|&name| name.to_owned()).collect(),
        temp: false,
        run: BTreeSet::new(),
        run_env: BTreeSet::new(),
        net: BTreeSet::new(),
    })
}

fn runs(file: &str, args: &[&str]) -> Run {
    Run::Runs(
        file.to_owned(),
        args.iter().map(|&arg| arg.to_owned()).collect(),
    )
}

fn option(option: &str) -> Run {
    Run::Option(option.to_owned())
}

/// `run` reads gro's options up to the file, the first argument not
/// starting with `-` or the one after `--`, and passes every later
/// argument to the script as written.
#[test]
fn run_parses_its_options_up_to_the_file() {
    use Run::{AllowDir, AllowDirsBare, AllowEnvBare, AllowEnvName, Help, NoFile};
    let cases: Vec<(&[&str], Run)> = vec![
        // the file alone, and the file with the script's arguments
        (&["run", "a.js"], runs("a.js", &[])),
        (&["run", "a.js", "b.js", "c"], runs("a.js", &["b.js", "c"])),
        // arguments that look like gro's options are the script's
        (
            &[
                "run",
                "a.js",
                "--help",
                "--x",
                "-A",
                "--allow-env=A",
                "help",
            ],
            runs("a.js", &["--help", "--x", "-A", "--allow-env=A", "help"]),
        ),
        // `--` before the file ends gro's options, after it is the script's
        (&["run", "--", "-a.js"], runs("-a.js", &[])),
        (&["run", "--", "--"], runs("--", &[])),
        (&["run", "--", "help"], runs("help", &[])),
        (
            &["run", "--", "a.js", "--", "x"],
            runs("a.js", &["--", "x"]),
        ),
        (&["run", "a.js", "--"], runs("a.js", &["--"])),
        // an empty string is an argument like any other
        (&["run", "a.js", "", "x", ""], runs("a.js", &["", "x", ""])),
        (&["run", ""], runs("", &[])),
        // the help trigger before the file, whatever follows it
        (&["run", "--help"], Help),
        (&["run", "help"], Help),
        (&["run", "--help", "a.js", "--x"], Help),
        (&["run", "--help", "--", "a.js"], Help),
        (&["run", "--help", "--"], Help),
        (&["help", "run"], Help),
        (&["--help", "run", "a.js"], Help),
        // no file
        (&["run"], NoFile),
        (&["run", "--"], NoFile),
        // the grant options before the file, the help trigger beside them
        (&["run", "-A", "a.js"], runs("a.js", &[])),
        (
            &["run", "--allow-env=A", "a.js", "-A"],
            runs("a.js", &["-A"]),
        ),
        (
            &["run", "--allow-env=A", "-A", "--", "-a.js", "--allow-env="],
            runs("-a.js", &["--allow-env="]),
        ),
        (&["run", "-A", "--help", "a.js"], Help),
        (&["run", "--allow-env=A", "help"], Help),
        // an option before the file, named as written
        (&["run", "--x", "a.js"], option("--x")),
        (&["run", "-AB", "a.js"], option("-AB")),
        (&["run", "-a", "a.js"], option("-a")),
        (&["run", "--allow-all", "a.js"], option("--allow-all")),
        (&["run", "--allow-envA", "a.js"], option("--allow-envA")),
        (
            &["run", "--allow-reads=.", "a.js"],
            option("--allow-reads=."),
        ),
        (&["run", "--allow-readx", "a.js"], option("--allow-readx")),
        (
            &["run", "--allow-writes=.", "a.js"],
            option("--allow-writes=."),
        ),
        (&["run", "--allow-writex", "a.js"], option("--allow-writex")),
        (&["run", "--allow-envx=A", "a.js"], option("--allow-envx=A")),
        (&["run", "--allow-nets=x", "a.js"], option("--allow-nets=x")),
        // `--allow-net` with no hosts, and what no host is, under `-A` too
        (&["run", "--allow-net", "a.js"], Run::AllowNetBare),
        (&["run", "--allow-net", "a.test", "a.js"], Run::AllowNetBare),
        (
            &["run", "-A", "--allow-net=", "a.js"],
            Run::AllowNetHost(NetFlagFault::Fault(GrantFault::Host(HostFault::Empty))),
        ),
        (
            &["run", "--allow-net=a.test,a.*.test", "a.js"],
            Run::AllowNetHost(NetFlagFault::Glob("a.*.test".to_owned())),
        ),
        (
            &["run", "--allow-net=a.test", "a.js", "--allow-net="],
            runs("a.js", &["--allow-net="]),
        ),
        (&["run", "-"], option("-")),
        (&["run", "--help", "--x"], option("--x")),
        (&["run", "--x", "--help"], option("--x")),
        // `--allow-env` with no names, and a name no variable can have
        (&["run", "--allow-env", "a.js"], AllowEnvBare),
        (&["run", "--allow-env", "A", "a.js"], AllowEnvBare),
        (&["run", "--help", "--allow-env"], AllowEnvBare),
        (&["run", "-A", "--allow-env", "a.js"], AllowEnvBare),
        (
            &["run", "--allow-env=", "a.js"],
            AllowEnvName(EnvFlagFault::Empty),
        ),
        (
            &["run", "--allow-env=A,", "a.js"],
            AllowEnvName(EnvFlagFault::Empty),
        ),
        (
            &["run", "--allow-env=,A", "a.js"],
            AllowEnvName(EnvFlagFault::Empty),
        ),
        (
            &["run", "--allow-env=A,,B", "a.js"],
            AllowEnvName(EnvFlagFault::Empty),
        ),
        (
            &["run", "--allow-env=A=B", "a.js"],
            AllowEnvName(EnvFlagFault::Equals),
        ),
        (
            &["run", "--allow-env==", "a.js"],
            AllowEnvName(EnvFlagFault::Equals),
        ),
        (
            &["run", "--allow-env=A\0", "a.js"],
            AllowEnvName(EnvFlagFault::Nul),
        ),
        (
            &["run", "--allow-env=A,B*", "a.js"],
            AllowEnvName(EnvFlagFault::Glob("B*".to_owned())),
        ),
        (
            &["run", "-A", "--allow-env=*", "a.js"],
            AllowEnvName(EnvFlagFault::Glob("*".to_owned())),
        ),
        // the first fault in the order the arguments come
        (
            &["run", "--allow-env=A=1", "--x", "a.js"],
            AllowEnvName(EnvFlagFault::Equals),
        ),
        (&["run", "--x", "--allow-env=", "a.js"], option("--x")),
        (&["run", "--allow-env=A"], NoFile),
        // the directory flags, bare, and listing a path that names nothing
        (
            &["run", "--allow-read=.", "--allow-write=/x,y", "a.js", "-A"],
            runs("a.js", &["-A"]),
        ),
        (
            &["run", "--allow-read", "a.js"],
            AllowDirsBare(ListFlag::Read),
        ),
        (
            &["run", "--allow-write", "a.js"],
            AllowDirsBare(ListFlag::Write),
        ),
        (
            &["run", "-A", "--allow-write", "a.js"],
            AllowDirsBare(ListFlag::Write),
        ),
        (
            &["run", "--allow-run-in", "a.js"],
            AllowDirsBare(ListFlag::RunIn),
        ),
        // the temp flag: bare, never given a value, a script's after the file
        (&["run", "--allow-temp", "a.js"], runs("a.js", &[])),
        (
            &["run", "a.js", "--allow-temp"],
            runs("a.js", &["--allow-temp"]),
        ),
        (&["run", "--allow-temp=x", "a.js"], Run::AllowTempValue),
        (&["run", "--allow-temp=", "a.js"], Run::AllowTempValue),
        (
            &["run", "-A", "--allow-temp=1", "a.js"],
            Run::AllowTempValue,
        ),
        (&["run", "--allow-temps", "a.js"], option("--allow-temps")),
        (
            &["run", "--allow-read=", "a.js"],
            AllowDir(ListFlag::Read, DirFlagFault::Empty),
        ),
        (
            &["run", "--allow-write=a,", "a.js"],
            AllowDir(ListFlag::Write, DirFlagFault::Empty),
        ),
        (
            &["run", "--allow-read=,a", "a.js"],
            AllowDir(ListFlag::Read, DirFlagFault::Empty),
        ),
        (
            &["run", "--allow-read=a,,b", "a.js"],
            AllowDir(ListFlag::Read, DirFlagFault::Empty),
        ),
        (
            &["run", "--allow-write=a\0", "a.js"],
            AllowDir(ListFlag::Write, DirFlagFault::Nul),
        ),
        (
            &["run", "--allow-read=a", "--allow-write=", "--x", "a.js"],
            AllowDir(ListFlag::Write, DirFlagFault::Empty),
        ),
        // a `~` no one expands, alone or leading a path, on each flag
        // that lists directories; one elsewhere in a path is its text
        (
            &["run", "--allow-read=~", "a.js"],
            AllowDir(ListFlag::Read, DirFlagFault::Home),
        ),
        (
            &["run", "--allow-read=a,~/.rustup", "a.js"],
            AllowDir(ListFlag::Read, DirFlagFault::Home),
        ),
        (
            &["run", "--allow-write=~/out", "a.js"],
            AllowDir(ListFlag::Write, DirFlagFault::Home),
        ),
        (
            &["run", "--allow-run-in=~/.cargo/bin", "a.js"],
            AllowDir(ListFlag::RunIn, DirFlagFault::Home),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=x:~/out", "a.js"],
            AllowDir(ListFlag::RunWrite, DirFlagFault::Home),
        ),
        (
            &["run", "--allow-read=a/~,~x,./~", "a.js"],
            runs("a.js", &[]),
        ),
        (&["run", "--allow-write=a"], NoFile),
        // the run flags: bare, a name no program can be granted by, and
        // the variables' flag only beside the programs'
        (
            &[
                "run",
                "--allow-run=git",
                "--allow-run-env=A,B_*",
                "a.js",
                "x",
            ],
            runs("a.js", &["x"]),
        ),
        (&["run", "--allow-run", "a.js"], Run::AllowRunBare),
        (&["run", "-A", "--allow-run", "a.js"], Run::AllowRunBare),
        (
            &["run", "--allow-run=git", "--allow-run-env", "a.js"],
            Run::AllowRunEnvBare,
        ),
        (
            &["run", "--allow-runs=git", "a.js"],
            option("--allow-runs=git"),
        ),
        (
            &["run", "--allow-run-envs=A", "a.js"],
            option("--allow-run-envs=A"),
        ),
        (
            &["run", "--allow-run=", "a.js"],
            Run::AllowRunName(RunFlagFault::Empty),
        ),
        (
            &["run", "--allow-run=a,", "a.js"],
            Run::AllowRunName(RunFlagFault::Empty),
        ),
        (
            &["run", "--allow-run=a\0", "a.js"],
            Run::AllowRunName(RunFlagFault::Nul),
        ),
        (
            &["run", "--allow-run=*", "a.js"],
            Run::AllowRunName(RunFlagFault::Glob("*".to_owned())),
        ),
        (
            &["run", "--allow-run=git*", "a.js"],
            Run::AllowRunName(RunFlagFault::Glob("git*".to_owned())),
        ),
        (
            &["run", "--allow-run=/usr/bin/git", "a.js"],
            Run::AllowRunName(RunFlagFault::Absolute("/usr/bin/git".to_owned())),
        ),
        (
            &["run", "--allow-run=../x/tool", "a.js"],
            Run::AllowRunName(RunFlagFault::Climb("../x/tool".to_owned())),
        ),
        (
            &["run", "--allow-run=bin/../../tool", "a.js"],
            Run::AllowRunName(RunFlagFault::Climb("bin/../../tool".to_owned())),
        ),
        // a `~` no one expands, alone or leading a name; one elsewhere is
        // the name's text
        (
            &["run", "--allow-run=git,~", "a.js"],
            Run::AllowRunName(RunFlagFault::Home),
        ),
        (
            &["run", "--allow-run=~/bin/tool", "a.js"],
            Run::AllowRunName(RunFlagFault::Home),
        ),
        (&["run", "--allow-run=bin/~,~x", "a.js"], runs("a.js", &[])),
        (
            &["run", "--allow-run=bin/../tool,./b/./c,..x,a..", "a.js"],
            runs("a.js", &[]),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::Empty),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=A=1", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::Equals),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=A\0", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::Nul),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=*", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::GlobAlone),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=A*B", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::GlobNotLast("A*B".to_owned())),
        ),
        (
            &["run", "--allow-run=git", "--allow-run-env=A**", "a.js"],
            Run::AllowRunEnvName(RunEnvFlagFault::GlobNotLast("A**".to_owned())),
        ),
        (&["run", "--allow-run-env=A", "a.js"], Run::AllowRunEnvAlone),
        (
            &["run", "-A", "--allow-run-env=A", "a.js"],
            Run::AllowRunEnvAlone,
        ),
        (
            &["run", "--help", "--allow-run-env=A"],
            Run::AllowRunEnvAlone,
        ),
        (&["run", "--allow-run-env=A"], Run::AllowRunEnvAlone),
        (&["run", "--allow-run-env=A", "--allow-run=git"], NoFile),
        // the write flag of one program: its program then `:` then its
        // directories, only beside --allow-run naming the program
        (
            &[
                "run",
                "--allow-run=x",
                "--allow-run-write=x:out,a:b",
                "a.js",
            ],
            runs("a.js", &[]),
        ),
        (
            &["run", "--allow-run-write=x:out", "--allow-run=y,x", "a.js"],
            runs("a.js", &[]),
        ),
        (
            &["run", "a.js", "--allow-run-write=x:out"],
            runs("a.js", &["--allow-run-write=x:out"]),
        ),
        (
            &["run", "--allow-run-write", "a.js"],
            Run::AllowRunWriteBare,
        ),
        (
            &["run", "--allow-run=x", "--allow-run-writes=x:a", "a.js"],
            option("--allow-run-writes=x:a"),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=", "a.js"],
            Run::AllowRunWriteShape,
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=out", "a.js"],
            Run::AllowRunWriteShape,
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=:out", "a.js"],
            Run::AllowRunWriteShape,
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=x:", "a.js"],
            Run::AllowRunWriteShape,
        ),
        (
            &[
                "run",
                "--allow-run=x,y",
                "--allow-run-write=x,y:out",
                "a.js",
            ],
            Run::AllowRunWriteShape,
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=x*:out", "a.js"],
            Run::AllowRunWriteProgram(RunFlagFault::Glob("x*".to_owned())),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=/x:out", "a.js"],
            Run::AllowRunWriteProgram(RunFlagFault::Absolute("/x".to_owned())),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=../x:out", "a.js"],
            Run::AllowRunWriteProgram(RunFlagFault::Climb("../x".to_owned())),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=~/x:out", "a.js"],
            Run::AllowRunWriteProgram(RunFlagFault::Home),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=x\0:out", "a.js"],
            Run::AllowRunWriteProgram(RunFlagFault::Nul),
        ),
        (
            &["run", "--allow-run=x", "--allow-run-write=x:a,,b", "a.js"],
            AllowDir(ListFlag::RunWrite, DirFlagFault::Empty),
        ),
        (
            &["run", "--allow-run-write=x:out", "a.js"],
            Run::AllowRunWriteAlone,
        ),
        (
            &[
                "run",
                "--allow-run-in=bin",
                "--allow-run-write=x:out",
                "a.js",
            ],
            Run::AllowRunWriteAlone,
        ),
        (
            &["run", "-A", "--allow-run-write=x:out", "a.js"],
            Run::AllowRunWriteAlone,
        ),
        (
            &["run", "--allow-run=y", "--allow-run-write=x:out", "a.js"],
            Run::UngrantedRunWrite("x".to_owned()),
        ),
        (
            &[
                "run",
                "-A",
                "--allow-run=y",
                "--allow-run-write=x:out",
                "a.js",
            ],
            Run::UngrantedRunWrite("x".to_owned()),
        ),
    ];
    for (args, expected) in cases {
        assert_eq!(run_outcome(args), expected, "{args:?}");
    }
}

/// With neither grant option `run` grants the env host module no name;
/// `--allow-env=`, repeatable, grants the names it lists, one set,
/// as written, case and all; `-A`, wherever it comes before the file,
/// grants everything, and the names beside it add nothing.
#[test]
fn run_s_grant_options_name_what_they_grant() {
    assert_eq!(grant(&["a.js"]), env(&[]));
    assert_eq!(grant(&["a.js", "-A", "--allow-env=A"]), env(&[]));
    assert_eq!(grant(&["--allow-env=A", "a.js"]), env(&["A"]));
    assert_eq!(
        grant(&[
            "--allow-env=b,A,a",
            "--allow-env=A",
            "--allow-env=Ä, x",
            "a.js"
        ]),
        RunGrant::Named(NamedGrant {
            env: BTreeSet::from(["A", "a", "b", "Ä", " x"].map(ToOwned::to_owned)),
            temp: false,
            run: BTreeSet::new(),
            run_env: BTreeSet::new(),
            net: BTreeSet::new(),
        })
    );
    assert_eq!(
        grant(&["--allow-temp", "--allow-env=A", "a.js"]),
        RunGrant::Named(NamedGrant {
            env: BTreeSet::from(["A".to_owned()]),
            temp: true,
            run: BTreeSet::new(),
            run_env: BTreeSet::new(),
            net: BTreeSet::new(),
        })
    );
    for args in [
        &["-A", "a.js"][..],
        &["--allow-temp", "-A", "a.js"],
        &["--allow-env=A", "-A", "a.js"],
        &["-A", "--allow-env=A", "a.js"],
        &["-A", "-A", "--", "a.js"],
    ] {
        assert_eq!(grant(args), RunGrant::All, "{args:?}");
    }
}

/// `--allow-run=` and `--allow-run-env=`, each repeatable, grant the
/// names they list, one set each, as written, the variables' as
/// patterns; under `-A` they're checked and add nothing.
#[test]
fn the_run_flags_name_the_programs_and_variables_they_grant() {
    use gro_runtime::EnvPattern;
    assert_eq!(
        grant(&[
            "--allow-run=git,cargo",
            "--allow-run-env=CARGO_*,HOME",
            "--allow-run=./bin/tool,git",
            "--allow-run-env=RUSTUP_*",
            "a.js",
        ]),
        RunGrant::Named(NamedGrant {
            env: BTreeSet::new(),
            temp: false,
            net: BTreeSet::new(),
            run: BTreeSet::from(["./bin/tool", "cargo", "git"].map(ToOwned::to_owned)),
            run_env: BTreeSet::from([
                EnvPattern::Prefix("CARGO_".to_owned()),
                EnvPattern::Exact("HOME".to_owned()),
                EnvPattern::Prefix("RUSTUP_".to_owned()),
            ]),
        })
    );
    assert_eq!(
        grant(&["--allow-run=git", "-A", "--allow-run-env=A", "a.js"]),
        RunGrant::All
    );
}

/// `--allow-net=`, repeatable, grants the hosts it lists, one set, each as written, a
/// person's `*` among them; under `-A` they're checked and add nothing.
#[test]
fn the_net_flag_names_the_hosts_it_grants() {
    assert_eq!(
        grant(&[
            "--allow-net=example.com,localhost:3000",
            "--allow-net=*",
            "--allow-net=[::1]:80,example.com",
            "a.js",
        ]),
        RunGrant::Named(NamedGrant {
            env: BTreeSet::new(),
            temp: false,
            net: BTreeSet::from(
                ["*", "[::1]:80", "example.com", "localhost:3000"].map(ToOwned::to_owned)
            ),
            run: BTreeSet::new(),
            run_env: BTreeSet::new(),
        })
    );
    assert_eq!(grant(&["--allow-net=a.test", "-A", "a.js"]), RunGrant::All);
}

/// Each fault a host of `--allow-net=` can have is refused with its own text, which
/// shows a value only of a glob: what isn't a host can be a URL, credentials and all.
#[test]
fn the_net_flag_s_faults_each_say_what_a_host_is() {
    let host = "an --allow-net host";
    let more = "holds more than a host, like a path or credentials: name it as example.com or \
                example.com:8080";
    let star = "a '*' in an --allow-net host stands alone, for every host at a public address, or \
                is the whole first part of a name, like '*.example.com'";
    for (hosts, fault) in [
        (
            "",
            format!(
                "{host} is empty: --allow-net=example.com,localhost:3000 lists hosts separated \
                 by single commas"
            ),
        ),
        (
            "a.test,,b.test",
            format!(
                "{host} is empty: --allow-net=example.com,localhost:3000 lists hosts separated \
                 by single commas"
            ),
        ),
        (
            "https://a.test",
            format!(
                "{host} is given with a scheme: name the host alone, as example.com, which \
                 grants http and https"
            ),
        ),
        ("a.test/hunter2", format!("{host} {more}")),
        ("me:hunter2@a.test", format!("{host} {more}")),
        (
            "a.test:65536",
            format!("{host}'s port isn't a number up to 65535"),
        ),
        (
            "a.test:25",
            format!("{host}'s port is one net.fetch never reaches: 25"),
        ),
        (
            "::1",
            "an --allow-net IPv6 address goes in brackets, like [::1] or [::1]:3000".to_owned(),
        ),
        ("a.*.com", format!("{star}: a.*.com")),
        ("*.b.test,*a.test", format!("{star}: *a.test")),
        ("*:80", format!("{star}: *:80")),
        ("*.a.test/hunter2", format!("{host} {more}")),
        (
            "*.a.test:25",
            format!("{host}'s port is one net.fetch never reaches: 25"),
        ),
        (
            "*.1.2.3.4",
            format!("{host} isn't a hostname or hostname:port"),
        ),
        ("*\u{1b}[2J", format!("{host} {more}")),
        ("hunter2 a", format!("{host} {more}")),
        (
            "nas.lan=192.168.1.5",
            format!("{host} isn't a hostname or hostname:port"),
        ),
    ] {
        let flag = format!("--allow-net={hosts}");
        let refused = |args: &[&str]| match parse(args) {
            Err(error) => {
                assert_eq!(error.exit_code(), EXIT_USAGE, "{hosts}");
                error.to_string()
            }
            Ok(_) => panic!("{hosts} is a usage error"),
        };
        let help = format!("\nRun {BINARY_NAME} run --help for more information.");
        let expected = format!("{fault}{help}");
        assert_eq!(refused(&["run", &flag, "a.js"]), expected, "{hosts}");
        assert_eq!(refused(&["run", "-A", &flag, "a.js"]), expected, "{hosts}");
    }
}

/// The directory flags, each repeatable, list their directories as
/// written, one set each, a path both read and written in both; under
/// `-A` too, where the run still checks them.
#[test]
fn the_directory_flags_list_their_directories() {
    let dirs = |args: &[&str]| {
        let args = [&["run"][..], args].concat();
        match parse(&args) {
            Ok(Invocation::Run(run)) => (run.grant, run.dirs),
            _ => panic!("{args:?} runs a file"),
        }
    };
    let set = |dirs: &[&str]| dirs.iter().map(|&dir| dir.to_owned()).collect();
    assert_eq!(dirs(&["a.js"]), (env(&[]), FlagDirs::default()));
    assert_eq!(
        dirs(&[
            "--allow-read=b,/a",
            "--allow-write=b",
            "--allow-read=./c, d,/a",
            "--allow-run-in=x,b",
            "--allow-run-in=x",
            "a.js",
            "--allow-read=e",
        ]),
        (
            RunGrant::Named(NamedGrant {
                env: BTreeSet::new(),
                temp: false,
                run: BTreeSet::new(),
                run_env: BTreeSet::new(),
                net: BTreeSet::new(),
            }),
            FlagDirs {
                read: set(&["/a", " d", "./c", "b"]),
                write: set(&["b"]),
                run_in: set(&["b", "x"]),
                run_write: BTreeMap::new(),
            }
        )
    );
    assert_eq!(
        dirs(&["--allow-write=w", "--allow-run-in=w", "-A", "a.js"]),
        (
            RunGrant::All,
            FlagDirs {
                read: set(&[]),
                write: set(&["w"]),
                run_in: set(&["w"]),
                run_write: BTreeMap::new(),
            }
        )
    );
    // the variables' flag passes on to programs an exec root finds
    assert!(matches!(
        parse(&["run", "--allow-run-in=x", "--allow-run-env=A", "a.js"]),
        Ok(Invocation::Run(_))
    ));
}

/// The usage errors of the grant options say what was wrong without
/// echoing what follows a `=`, which can be a value, and point at the
/// help; exit 2, as every usage error.
#[test]
fn the_grant_options_usage_errors_echo_no_value() {
    let message = |args: &[&str]| match parse(&[&["run"][..], args].concat()) {
        Err(error) => {
            assert_eq!(error.exit_code(), EXIT_USAGE, "{args:?}");
            error.to_string()
        }
        Ok(_) => panic!("{args:?} is a usage error"),
    };
    let help = format!("\nRun {BINARY_NAME} run --help for more information.");
    assert_eq!(
        message(&["--allow-env", "a.js"]),
        format!("--allow-env takes the names it grants, as --allow-env=A,B{help}")
    );
    assert_eq!(
        message(&["--allow-env=TOKEN=hunter2", "a.js"]),
        format!("an --allow-env name holds a `=`, which no variable's name holds{help}")
    );
    assert_eq!(
        message(&["--allow-env=A,", "a.js"]),
        format!(
            "an --allow-env name is empty: --allow-env=A,B lists names separated by single \
                 commas{help}"
        )
    );
    assert_eq!(
        message(&["--allow-env=AWS_*", "a.js"]),
        format!("an --allow-env name is exact, never a glob: AWS_*{help}")
    );
    assert_eq!(
        message(&["--allow-env=\u{1b}[2J\u{202e}*", "a.js"]),
        format!("an --allow-env name is exact, never a glob: \\u{{1b}}[2J\\u{{202e}}*{help}")
    );
    assert_eq!(
        message(&["--allow-env=A\0", "a.js"]),
        format!("an --allow-env name holds a NUL byte{help}")
    );
    assert_eq!(
        message(&["--allow-read", "a.js"]),
        format!("--allow-read takes the directories it grants, as --allow-read=a,/b{help}")
    );
    assert_eq!(
        message(&["--allow-write", "a.js"]),
        format!("--allow-write takes the directories it grants, as --allow-write=a,/b{help}")
    );
    assert_eq!(
        message(&["--allow-write=a,", "a.js"]),
        format!(
            "a --allow-write directory is empty: --allow-write=a,/b lists directories \
                 separated by single commas{help}"
        )
    );
    assert_eq!(
        message(&["--allow-read=a\0", "a.js"]),
        format!("a --allow-read directory holds a NUL byte{help}")
    );
    assert_eq!(
        message(&["--allow-read=~/.rustup", "a.js"]),
        format!(
            "a --allow-read directory starts with ~, which gro doesn't expand, so name the \
                 home directory as $HOME, like --allow-read=$HOME/a{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=vitest", "--allow-run-write=vitest:~", "a.js"]),
        format!(
            "a --allow-run-write directory starts with ~, which gro doesn't expand, so name \
                 the home directory as $HOME, like --allow-run-write=vitest:$HOME/a{help}"
        )
    );
    assert_eq!(
        message(&["--allow-net", "a.js"]),
        format!(
            "--allow-net takes the hosts it grants, as --allow-net=example.com,localhost:3000{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run", "a.js"]),
        format!("--allow-run takes the programs it grants, as --allow-run=git,cargo{help}")
    );
    assert_eq!(
        message(&["--allow-run=a,,b", "a.js"]),
        format!(
            "an --allow-run name is empty: --allow-run=a,b lists names separated by single \
                 commas{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=\u{1b}[2J*", "a.js"]),
        format!("an --allow-run name is exact, never a glob: \\u{{1b}}[2J*{help}")
    );
    assert_eq!(
        message(&["--allow-run=/bin/sh", "a.js"]),
        format!(
            "an --allow-run name is found on PATH, or beneath the project's root when it \
                 holds /, never absolute: /bin/sh{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=../sh", "a.js"]),
        format!(
            "an --allow-run name holding / resolves beneath the project's root, and this one \
                 climbs above it: ../sh{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=~/bin/tool", "a.js"]),
        format!(
            "an --allow-run name starts with ~, which gro doesn't expand, so grant its directory \
                 with --allow-run-in, like --allow-run-in=$HOME/bin, and find the program there \
                 by its bare name{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=x", "--allow-run-write=~/x:out", "a.js"]),
        format!(
            "an --allow-run-write program starts with ~, which gro doesn't expand, so name it \
                 as the tool is called or as --allow-run names it{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=git", "--allow-run-env", "a.js"]),
        format!(
            "--allow-run-env takes the variables it lets programs be passed, as \
                 --allow-run-env=A,B_*{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run=git", "--allow-run-env=TOKEN=hunter2", "a.js"]),
        format!("an --allow-run-env name holds a `=`, which no variable's name holds{help}")
    );
    assert_eq!(
        message(&["--allow-run=git", "--allow-run-env=*", "a.js"]),
        format!("an --allow-run-env glob needs a prefix: * alone would pass every variable{help}")
    );
    assert_eq!(
        message(&["--allow-run=git", "--allow-run-env=A*B", "a.js"]),
        format!("an --allow-run-env glob ends in its one *, after a prefix: A*B{help}")
    );
    assert_eq!(
        message(&["--allow-run-env=A", "a.js"]),
        format!(
            "--allow-run-env passes variables to the programs --allow-run or --allow-run-in \
                 grants, and `{BINARY_NAME} run` was given neither{help}"
        )
    );
    assert_eq!(
        message(&["--allow-run-in", "a.js"]),
        format!("--allow-run-in takes the directories it grants, as --allow-run-in=a,/b{help}")
    );
    assert_eq!(
        message(&["--allow-run-in=a,,b", "a.js"]),
        format!(
            "a --allow-run-in directory is empty: --allow-run-in=a,/b lists directories \
                 separated by single commas{help}"
        )
    );
}

/// `gro run --help`, written by hand, reads as argh writes the other
/// commands' help, and `gro --help` lists `run` first, as described
/// there.
#[test]
fn run_s_help_reads_as_argh_s() {
    const EXPECTED: &str = "\
Usage: {BINARY_NAME} run [--allow-env=<names>] [--allow-read=<dirs>] [--allow-write=<dirs>] [--allow-temp] [--allow-net=<hosts>] [--allow-run=<names>] [--allow-run-in=<dirs>] [--allow-run-env=<names>] [--allow-run-write=<program>:<dirs>] [-A] [--] <file> [<args...>]

run an ES module (.js, .mjs, .ts, or .mts) from disk

Positional Arguments:
  file              the module to run: a path relative to the working directory,
                    or absolute
  args              the script's arguments, every one after the file as written,
                    flags and `--` included, read from `@fuzdev/gro/args.ts`

Options:
  --allow-env=<names>
                    grant the project's modules `@fuzdev/gro/env.ts` with these
                    environment variables, a comma-separated list of exact names;
                    repeatable
  --allow-read=<dirs>
                    grant the project's modules `@fuzdev/gro/fs.ts` reading these
                    directories, a comma-separated list of existing ones,
                    relative to the working directory or absolute; repeatable;
                    the project's root is read without it, but for an entry in
                    no project (no package.json at or above it, short of a
                    world-writable directory, holds more than \"type\" or
                    \"sideEffects\"), whose directory is read only as named, as
                    is a module there that no import names by a string literal
  --allow-write=<dirs>
                    grant the project's modules `@fuzdev/gro/fs.ts` writing these
                    directories, as --allow-read lists them; a directory only
                    written isn't read
  --allow-temp      grant the project's modules `@fuzdev/gro/fs.ts` making fresh
                    directories under the OS's temporary directory, each read
                    and written by the run, with fs.temp_dir; nothing else of
                    that directory
  --allow-net=<hosts>
                    grant the project's modules `@fuzdev/gro/net.ts` with these
                    hosts, a comma-separated list, each a hostname for any port
                    or hostname:port; repeatable. A name reaches public addresses
                    only, but localhost, which reaches the machine's own
                    loopback; any other address is reached only as itself, named
                    here. '*.example.com' is every name under example.com, not
                    example.com itself, and '*' every host at a public address,
                    each quoted for the shell. The programs the run starts get
                    none of it
  --allow-run=<names>
                    grant the project's modules `@fuzdev/gro/spawn.ts` making
                    these programs, a comma-separated list of exact names, each
                    found on PATH, or beneath the project's root when it holds
                    `/`, and pinned as the run starts; repeatable. Each runs in
                    a kernel box of its own inside the run's, writing only a
                    temporary directory of its own and what --allow-run-write
                    names for it, and reading what the run's box reads; most
                    can be made to run code by their arguments or environment,
                    a shell, git, and cargo among them, and the root's env
                    values set any variable; hand library code a narrowed
                    root, which refuses env values
  --allow-run-in=<dirs>
                    grant the project's modules `@fuzdev/gro/spawn.ts` making
                    programs found beneath these directories with program_in
                    and find_in, as --allow-read lists them, each held as the
                    run starts; repeatable. A directory also granted by
                    --allow-write runs what the run writes there; a program
                    found there runs in a box of its own, as --allow-run's do
  --allow-run-env=<names>
                    let the programs --allow-run grants, and those found
                    beneath what --allow-run-in grants, be passed these
                    environment variables, when a program's pass_env names
                    them, a comma-separated list of exact names or PREFIX_*
                    globs; repeatable; only beside --allow-run or
                    --allow-run-in
  --allow-run-write=<program>:<dirs>
                    let one program --allow-run grants write these directories
                    from its box: its name, `:`, then directories as
                    --allow-write lists them; repeatable, one program each,
                    only beside --allow-run
  -A                run unconfined: every grant at its widest, to every module,
                    every environment variable and every directory among them
  --help, help      display usage information";
    assert_eq!(run_help(), EXPECTED.replace("{BINARY_NAME}", BINARY_NAME));
    let Ok(Invocation::Sized(Task::Help(eval))) = parse(&["eval", "--help"]) else {
        panic!("eval --help prints its help");
    };
    // argh's own lines for the help trigger and a positional's wrapping
    assert_eq!(eval.trim_end().lines().last(), run_help().lines().last());
    assert!(eval.contains("\nPositional Arguments:\n  module            the module to evaluate"));
    let Ok(Invocation::Sized(Task::Help(top))) = parse(&["--help"]) else {
        panic!("--help prints the help");
    };
    let run = top.find(&format!("\n  run               {RUN_DESCRIPTION}\n"));
    let eval = top.find("\n  eval              evaluate an ES module");
    assert!(run.is_some() && run < eval, "{top}");
    assert!(
        top.contains(&format!(
            "\n  {POLICY}            show what {POLICY_FILE} would change, then what \
             installed\n                    packages import\n"
        )),
        "{top}"
    );
}

/// A usage error argh refused prints no part of an argument past its
/// first `=` and no raw character [`crate::print::is_escaped`] names,
/// whatever the arguments: lists of every size up to thousands, of
/// arguments empty to very long, of controls, line breaks, bidi marks,
/// and non-ASCII, each value after a first `=` made of characters
/// nothing else holds, so one shown anywhere is a value shown. Its one
/// line break is gro's own, between its two lines, and its length is
/// bounded.
#[test]
fn a_refused_argument_list_prints_no_value_and_no_raw_control() {
    use super::{MAX_SHOWN_ARGUMENT, MAX_SHOWN_ARGUMENTS, invalid_arguments};
    const PLAIN: &[char] = &[
        'a',
        'Z',
        '-',
        ' ',
        '\u{e9}',
        '\u{1f600}',
        '\u{1b}',
        '\n',
        '\r',
        '\t',
        '\0',
        '\u{7f}',
        '\u{9b}',
        '\u{202e}',
        '\u{2066}',
        '\u{200e}',
        '"',
        '\u{2026}',
        ':',
        '[',
    ];
    // what follows a first `=`: any of PLAIN, another `=`, and three
    // characters only a value holds
    const MARKS: &[char] = &['\u{5024}', '\u{79d8}', '\u{5bc6}'];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |bound: usize| -> usize {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(bound).unwrap()).unwrap()
    };
    let text = |len: usize, value: bool, next: &mut dyn FnMut(usize) -> usize| -> String {
        (0..len)
            .map(|_| {
                if value && next(3) == 0 {
                    MARKS[next(MARKS.len())]
                } else if value && next(8) == 0 {
                    '='
                } else {
                    PLAIN[next(PLAIN.len())]
                }
            })
            .collect()
    };
    for round in 0..300 {
        let count = [0, 1, 2, 5, 16, 17, 40, 3000][round % 8];
        let args: Vec<String> = (0..count)
            .map(|_| {
                let len = [0, 1, 3, 40, 200, 5000][next(6)];
                let head = text(len, false, &mut next);
                if next(2) == 0 {
                    let value_len = [0, 1, 20, 3000][next(4)];
                    // at least one mark, so the value is never all plain
                    format!("{head}={}{}", MARKS[0], text(value_len, true, &mut next))
                } else {
                    head
                }
            })
            .collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let message = invalid_arguments(&args).to_string();
        assert!(
            !message.contains(MARKS),
            "{round}: a value was printed: {message:?}"
        );
        assert_eq!(message.matches('\n').count(), 1, "{round}: {message:?}");
        assert!(
            !message
                .chars()
                .any(|c| c != '\n' && crate::print::is_escaped(c)),
            "{round}: a raw control: {message:?}"
        );
        let bound = MAX_SHOWN_ARGUMENTS * (MAX_SHOWN_ARGUMENT + 2) + 200;
        assert!(
            message.chars().count() <= bound,
            "{round}: {}",
            message.len()
        );
    }
}

/// `eval` with no module says one is required, whatever options come with
/// it, as `run` with no file does; an option missing its value, a second
/// module, or an option `eval` doesn't take is still argh's refusal.
#[test]
fn eval_with_no_module_says_one_is_required() {
    let required = format!(
        "a module to evaluate is required\nRun {BINARY_NAME} eval --help for more information."
    );
    for args in [
        &["eval"][..],
        &["eval", "--jit"],
        &["eval", "--driver", "-"],
        &["eval", "--export", "x", "--graph"],
        &["eval", "--timeout", "5"],
        &["eval", "--"],
    ] {
        match parse(args) {
            Err(error @ CliError::EvalNoModule) => {
                assert_eq!(error.to_string(), required, "{args:?}");
                assert_eq!(error.exit_code(), EXIT_USAGE, "{args:?}");
            }
            Err(error) => panic!("{args:?}: {error}"),
            Ok(_) => panic!("{args:?} parsed"),
        }
    }
    for args in [
        &["eval", "--driver"][..],
        &["eval", "--timeout"],
        &["eval", "--timeout", "x"],
        &["eval", "a.js", "b.js"],
        &["eval", "a.js", "--driver"],
        &["eval", "a.js", "--export"],
        &["eval", "--driver", "-", "a.js", "--export"],
        &["eval", "--unknown"],
        // it takes no grant flag
        &["eval", "--allow-net=a.test", "a.js"],
        &["eval", "a.js", "--allow-net=a.test"],
        &["--version", "eval"],
    ] {
        assert!(
            matches!(parse(args), Err(CliError::InvalidArguments { .. })),
            "{args:?}"
        );
    }
}

/// argh's refusals print gro's own line naming the command, then the
/// arguments as [`echo_argument`] prints them, and the help pointer:
/// an argument crafted to look like argh's own words, to run into the
/// next argument, to be part of another, or to forge a line changes
/// nothing of that.
#[test]
fn a_refusal_by_argh_is_made_of_the_arguments() {
    let message = |args: &[&str]| match parse(args) {
        Err(error @ CliError::InvalidArguments { .. }) => error.to_string(),
        _ => panic!("{args:?} is refused by argh"),
    };
    assert_eq!(
        message(&["eval", "--export", ": T=", "a.js", "T=hunter2"]),
        format!(
            "invalid arguments to {BINARY_NAME} eval: eval --export : T=\u{2026} a.js \
                 T=\u{2026}\nRun {BINARY_NAME} eval --help for more information."
        )
    );
    assert_eq!(
        message(&[
            "eval",
            "--export",
            "argument: a=b",
            "a.js",
            "a=b\nerror: fake second line"
        ]),
        format!(
            "invalid arguments to {BINARY_NAME} eval: eval --export argument: a=\u{2026} \
                 a.js a=\u{2026}\nRun {BINARY_NAME} eval --help for more information."
        )
    );
    assert_eq!(
        message(&["eval", "--export", "=", "a.js", "TOKEN=hunter2"]),
        format!(
            "invalid arguments to {BINARY_NAME} eval: eval --export =\u{2026} a.js \
                 TOKEN=\u{2026}\nRun {BINARY_NAME} eval --help for more information."
        )
    );
    assert_eq!(
        message(&["eval", "--export", "x=", "a.js", "x=\u{1b}[2Jsecret"]),
        format!(
            "invalid arguments to {BINARY_NAME} eval: eval --export x=\u{2026} a.js \
                 x=\u{2026}\nRun {BINARY_NAME} eval --help for more information."
        )
    );
    assert_eq!(
        message(&["--version", "--unknown", "-\u{1b}[2J", ""]),
        format!(
            "invalid arguments to {BINARY_NAME}: --version --unknown -\\u{{1b}}[2J \"\"\nRun \
                 {BINARY_NAME} --help for more information."
        )
    );
    let many: Vec<String> = std::iter::once("--version".to_owned())
        .chain((0..19).map(|i| format!("--x{i}")))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(
        message(&many).contains(" --x14 \u{2026} (4 more)\n"),
        "{}",
        message(&many)
    );
    let long = format!("--{}", "y".repeat(200));
    assert!(message(&["--version", &long]).contains(&format!("--{}\u{2026}\n", "y".repeat(78))));
}

/// `gro`'s help names a command of gro's in its notes.
#[test]
fn the_binary_s_help_names_a_command_of_gro_s() {
    let Ok(Invocation::Sized(Task::Help(help))) = parse(&["--help"]) else {
        panic!("--help prints the help");
    };
    assert!(
        help.contains(&format!(
            "Notes:\n  {BINARY_NAME} <command> runs a command of Gro's, which {BINARY_NAME} \
                 alone lists"
        )),
        "{help}"
    );
}

/// `--timeout`'s help names the default eval takes.
#[test]
fn the_timeout_s_help_names_the_default() {
    let Ok(Invocation::Sized(Task::Help(help))) = parse(&["eval", "--help"]) else {
        panic!("eval --help prints its help");
    };
    let default = format!(
        "(default: {})",
        gro_runtime::eval::DEFAULT_TIMEOUT.as_millis()
    );
    assert!(help.contains(&default), "{help}");
}

#[test]
fn a_grant_flag_is_its_name_exactly_up_to_any_list() {
    use super::{GrantFlag, ListFlag};
    assert_eq!(GrantFlag::parse("-A"), Some(GrantFlag::All));
    assert_eq!(GrantFlag::parse("--allow-temp"), Some(GrantFlag::Temp));
    assert_eq!(
        GrantFlag::parse("--allow-temp="),
        Some(GrantFlag::TempWithValue)
    );
    assert_eq!(
        GrantFlag::parse("--allow-run"),
        Some(GrantFlag::List(ListFlag::Run, None))
    );
    assert_eq!(
        GrantFlag::parse("--allow-run-in="),
        Some(GrantFlag::List(ListFlag::RunIn, Some("")))
    );
    assert_eq!(
        GrantFlag::parse("--allow-run-env=A=B,C"),
        Some(GrantFlag::List(ListFlag::RunEnv, Some("A=B,C")))
    );
    for flag in ListFlag::ALL {
        let listed = format!("{}=x", flag.spelled());
        assert_eq!(
            GrantFlag::parse(&listed),
            Some(GrantFlag::List(flag, Some("x")))
        );
    }
    for other in [
        "-A=x",
        "-AA",
        "-a",
        "--allow-",
        "--allow-nets",
        "--allow-READ",
        "--allowread",
        "--allow-runx=y",
        "-allow-read=.",
        " --allow-read=.",
        "--allow-read =.",
        "--allow-read\u{a0}=.",
        "--allow\u{2010}read=.",
        "--allow-re\u{301}ad=.",
        "--help",
        "x",
    ] {
        assert_eq!(GrantFlag::parse(other), None, "{other}");
    }
}

/// `make-script-cache` takes an engine by its name and a directory, and
/// refuses another engine's name, a missing or extra argument, and a flag
/// with its usage.
#[test]
fn make_script_cache_takes_an_engine_and_a_directory() {
    use gro_runtime::code_cache::scripts::ScriptEngine;
    for engine in ScriptEngine::ALL {
        match parse(&["make-script-cache", engine.name(), "dir"]) {
            Ok(Invocation::Sized(Task::MakeScriptCache(parsed, dir))) => {
                assert_eq!((parsed, dir.to_str()), (engine, Some("dir")));
            }
            _ => panic!("{engine:?}"),
        }
    }
    for args in [
        &["make-script-cache", "eval_jit", "dir"][..],
        &["make-script-cache", "jit", "dir"],
        &["make-script-cache", "run"],
        &["make-script-cache", "run", "dir", "more"],
    ] {
        assert!(
            matches!(
                parse(args),
                Err(CliError::InternalUsage("make-script-cache", _))
            ),
            "{args:?}"
        );
    }
    assert!(matches!(
        parse(&["make-script-cache", "run", "--help"]),
        Err(CliError::InternalFlag("make-script-cache", _))
    ));
}
