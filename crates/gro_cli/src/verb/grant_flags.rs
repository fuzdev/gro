//! The verb's grant flags, split off its command line: the twin of Gro's
//! `to_grant_flags` (`src/lib/task_args.ts`), held to
//! `tests/fixtures/verb/grant_flags.json`, which that function writes.
//!
//! The flags are the run of them right after the command word, spelled as
//! `gro run` spells them before its file ([`GrantFlag`]), one grammar for
//! both. Only their spelling is checked here: what each lists is the
//! grant's to check, as `gro run` checks it. Anything after the run is the
//! command's: a flag spelled `--allow-*` there stays in its args, where
//! Gro's `to_task_args` refuses it before the first `--` (and for `gro
//! run`, before its script's path), and everything from the first `--` is
//! forwarded as written. A `--help` in the
//! run is kept for the command, as `gro run` takes it among its flags.
//! What the flags list is read and checked by [`to_run_grant`], through the
//! reader `gro run`'s flags go through ([`RunGrantBuilder`]).
//!
//! Kind: the native parse of the trusted command line: it refuses a slip (a
//! misplaced or misspelled flag) rather than let it quietly become a task's
//! arg or a grant, and bounds nothing against the project, which doesn't
//! write the command line.

use gro_runtime::BINARY_NAME;
use gro_runtime::verb::closure::{RUN_TASK_NAME, is_task_path_input};
use thiserror::Error;

use crate::cli::run_flags::GrantListError;
use crate::cli::{
    ALLOW_ALL, ALLOW_TEMP, FlagDirs, GrantFlag, ListFlag, RUN, RunGrant, RunGrantBuilder,
    is_grant_flag_like, run_env_without_run, run_write_without_run,
};
use crate::print::{echo_argument, escape_controls};

/// A command line with its grant flags split off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantFlagsSplit {
    /// The grant flags, as written, in order.
    pub grant_flags: Vec<String>,
    /// The command line without them, everything else as written, a
    /// `--help` among them kept right after the command word.
    pub cli_args: Vec<String>,
}

/// The refusal of `flag` before the command word `command` (none when no
/// argument names one): where grant flags go, and for `-A` before a
/// command of Gro's, that the box can't lift it, which the pre-pass
/// follows with the spelling that runs unconfined, once it has read the
/// project (`super::prepass::VerbError::AllBeforeCommand`); `run` takes
/// `-A` after its word.
fn before_command(flag: &str, command: Option<&str>) -> String {
    if refuses_all(flag, command) {
        format!(
            "-A comes before the command, and {BINARY_NAME} runs each command of Gro's in a kernel \
             box, which -A can't lift"
        )
    } else {
        let command = command.map_or_else(|| "<command>".into(), escape_controls);
        format!(
            "{} comes before the command: grant flags go right after the command word, like \
             `{BINARY_NAME} {command} {}`",
            echo_argument(flag),
            echo_argument(flag)
        )
    }
}

/// Whether `flag` before the command word `command` is `-A` before a
/// command of Gro's, which no flag's place lifts.
fn refuses_all(flag: &str, command: Option<&str>) -> bool {
    flag == ALLOW_ALL && command != Some(RUN)
}

/// The refusal of the first of `args` that's a grant flag that takes a list
/// and has no `=`, none when there's none. Given among misplaced flags it
/// comes before any word on their place: moved, the flag would be refused
/// again, and the argument after it, which a message would print, is likely
/// its list, which can hold a credential.
pub fn bare_list_flag<'a>(args: impl IntoIterator<Item = &'a String>) -> Option<GrantFlagsError> {
    args.into_iter()
        .find_map(|arg| match GrantFlag::parse(arg) {
            Some(GrantFlag::List(list_flag, None)) => Some(GrantFlagsError::TakesAList {
                flag: arg.clone(),
                list_flag,
            }),
            _ => None,
        })
}

/// Why a command line's grant flags are refused. Each names the flag as
/// [`echo_argument`] prints it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GrantFlagsError {
    /// A grant flag before the command word, where it would be the CLI's
    /// arg, or Gro's. `-A` is named apart: right after the command word it
    /// is refused too, for every command gro runs in its box, the
    /// project's Node gro being the unconfined spelling.
    #[error(
        "{}",
        before_command(.flag, .command.as_deref())
    )]
    BeforeCommand {
        /// The flag, as written.
        flag: String,
        /// The first argument naming no flag before any `--`, which the
        /// hint puts first, or none.
        command: Option<String>,
        /// The command line without the grant flags before the command
        /// word, which the refusal of `-A` names on the Node gro.
        rest: Vec<String>,
    },
    /// `--allow-temp` given a value.
    #[error("{ALLOW_TEMP} takes no value: {}", echo_argument(.flag))]
    TakesNoValue {
        /// The flag, as written.
        flag: String,
    },
    /// A flag that lists, with no list or an empty one.
    #[error(
        "{name} takes a list after `=`, like {name}={example}: {}",
        echo_argument(.flag),
        name = .list_flag.spelled(),
        example = .list_flag.example()
    )]
    TakesAList {
        /// The flag, as written.
        flag: String,
        /// Which flag it is.
        list_flag: ListFlag,
    },
    /// An argument spelled `--allow-*` in the run that's no grant flag.
    #[error("{} is no grant flag: they're {}", echo_argument(.flag), flag_names())]
    NoGrantFlag {
        /// The argument, as written.
        flag: String,
    },
    /// `run` given `--allow-run-env` with neither `--allow-run` nor
    /// `--allow-run-in`, whose programs alone it passes variables to.
    #[error("{}", run_env_without_run(&format!("{BINARY_NAME} {RUN_TASK_NAME}")))]
    RunEnvWithoutRun,
    /// `run` given `--allow-run-write` with no `--allow-run`, whose
    /// programs alone it lets write.
    #[error("{}", run_write_without_run(&format!("{BINARY_NAME} {RUN_TASK_NAME}")))]
    RunWriteWithoutRun,
    /// A flag's list refused, as `gro run` refuses it, without its help's
    /// hint.
    #[error(transparent)]
    List(#[from] GrantListError),
}

impl GrantFlagsError {
    /// The command line without the grant flags before the command word,
    /// when this refuses `-A` before a command of Gro's, which the
    /// refusal names on the Node gro.
    pub fn all_before_command(&self) -> Option<&[String]> {
        match self {
            Self::BeforeCommand {
                flag,
                command,
                rest,
            } if refuses_all(flag, command.as_deref()) => Some(rest),
            _ => None,
        }
    }
}

/// Every grant flag's name, as [`GrantFlagsError::NoGrantFlag`] lists them.
fn flag_names() -> String {
    [ALLOW_ALL, ALLOW_TEMP]
        .into_iter()
        .chain(ListFlag::ALL.map(ListFlag::spelled))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Splits the grant flags off `cli_args`, the args after the CLI's own
/// path, the command word first.
///
/// # Errors
///
/// Returns why the flags are refused: before the command word, the first
/// that lists and has no `=`, else the first of any; then in the run, a
/// flag spelled `--allow-*` that's no grant flag, one that lists with no
/// list, and `--allow-temp` with a value, each in the order they come, then
/// `run` given `--allow-run-env` alone, then `run` given
/// `--allow-run-write` with no `--allow-run`.
pub fn split_grant_flags(cli_args: &[String]) -> Result<GrantFlagsSplit, GrantFlagsError> {
    let leading = || {
        cli_args
            .iter()
            .take_while(|arg| *arg != "--" && arg.starts_with('-'))
    };
    if let Some(refused) = bare_list_flag(leading()) {
        return Err(refused);
    }
    for arg in leading() {
        if is_grant_flag_like(arg) {
            let command = cli_args
                .iter()
                .take_while(|arg| *arg != "--")
                .find(|arg| !arg.starts_with('-'))
                .cloned();
            let mut before = true;
            let rest = cli_args
                .iter()
                .filter(|arg| {
                    before &= *arg != "--" && arg.starts_with('-');
                    !(before && is_grant_flag_like(arg))
                })
                .cloned()
                .collect();
            return Err(GrantFlagsError::BeforeCommand {
                flag: arg.clone(),
                command,
                rest,
            });
        }
    }
    let command = cli_args.first();
    // with no command word there's no run, the args starting with a flag, or
    // with a path the CLI refuses there
    let has_command =
        command.is_some_and(|command| !command.starts_with('-') && !is_task_path_input(command));
    let mut end = if has_command { 1 } else { cli_args.len() };
    let mut help_flags = Vec::new();
    let mut grant_flags = Vec::new();
    for arg in cli_args.get(end..).unwrap_or_default() {
        if arg == "--help" {
            help_flags.push(arg.clone());
        } else if is_grant_flag_like(arg) {
            match GrantFlag::parse(arg) {
                Some(GrantFlag::TempWithValue) => {
                    return Err(GrantFlagsError::TakesNoValue { flag: arg.clone() });
                }
                Some(GrantFlag::List(list_flag, None | Some(""))) => {
                    return Err(GrantFlagsError::TakesAList {
                        flag: arg.clone(),
                        list_flag,
                    });
                }
                Some(GrantFlag::All | GrantFlag::Temp | GrantFlag::List(_, Some(_))) => {}
                None => return Err(GrantFlagsError::NoGrantFlag { flag: arg.clone() }),
            }
            grant_flags.push(arg.clone());
        } else {
            break;
        }
        end += 1;
    }
    let lists = |flag: ListFlag| {
        grant_flags
            .iter()
            .any(|arg| matches!(GrantFlag::parse(arg), Some(GrantFlag::List(f, _)) if f == flag))
    };
    if command.is_some_and(|command| command == RUN_TASK_NAME)
        && lists(ListFlag::RunEnv)
        && !lists(ListFlag::Run)
        && !lists(ListFlag::RunIn)
    {
        return Err(GrantFlagsError::RunEnvWithoutRun);
    }
    if command.is_some_and(|command| command == RUN_TASK_NAME)
        && lists(ListFlag::RunWrite)
        && !lists(ListFlag::Run)
    {
        return Err(GrantFlagsError::RunWriteWithoutRun);
    }
    let cli_args = match command {
        Some(command) if !grant_flags.is_empty() => std::iter::once(command.clone())
            .chain(help_flags)
            .chain(cli_args[end..].iter().cloned())
            .collect(),
        _ => cli_args.to_vec(),
    };
    Ok(GrantFlagsSplit {
        grant_flags,
        cli_args,
    })
}

/// What `grant_flags`, the flags [`split_grant_flags`] split off, grant,
/// and the directories they list, each read and checked as `gro run`
/// reads and checks its own ([`RunGrantBuilder`]). `--allow-run-env=` is
/// taken alone: the split refuses it so for `run`, and it forwards to the
/// programs a command's closure grants by a list. So is
/// `--allow-run-write=`, which names a program of the closure's as often
/// as one `--allow-run=` grants, resolved by the pre-pass.
///
/// # Errors
///
/// Returns [`GrantFlagsError::List`] for the first flag whose list `gro
/// run` refuses, and [`GrantFlagsError::NoGrantFlag`] for an argument
/// that's no grant flag, which no split leaves.
pub fn to_run_grant(grant_flags: &[String]) -> Result<(RunGrant, FlagDirs), GrantFlagsError> {
    let mut grant = RunGrantBuilder::default();
    for flag in grant_flags {
        let parsed = GrantFlag::parse(flag)
            .ok_or_else(|| GrantFlagsError::NoGrantFlag { flag: flag.clone() })?;
        grant.add(parsed)?;
    }
    Ok(grant.build())
}

#[cfg(test)]
mod tests {
    use gro_runtime::BINARY_NAME;
    use serde_json::Value;

    use std::collections::BTreeSet;

    use gro_runtime::EnvPattern;

    use super::{GrantFlagsError, flag_names, split_grant_flags, to_run_grant};
    use crate::cli::run_flags::{DirFlagFault, GrantListError, RunFlagFault};
    use crate::cli::{FlagDirs, ListFlag, NamedGrant, RunGrant};
    use crate::verb::tests::{has_fields, read_fixture, strings, walk_enumerated};

    /// The refusal's kind as the fixture names it, the flag it names, and
    /// for `before_command` the hint's command.
    fn kind(error: &GrantFlagsError) -> (&'static str, Option<&str>, Option<&str>) {
        match error {
            GrantFlagsError::BeforeCommand { flag, command, .. } => {
                ("before_command", Some(flag), command.as_deref())
            }
            GrantFlagsError::TakesNoValue { flag } => ("takes_no_value", Some(flag), None),
            GrantFlagsError::TakesAList { flag, .. } => ("takes_a_list", Some(flag), None),
            GrantFlagsError::NoGrantFlag { flag } => ("no_grant_flag", Some(flag), None),
            GrantFlagsError::RunEnvWithoutRun => ("run_env_without_run", None, None),
            GrantFlagsError::RunWriteWithoutRun => ("run_write_without_run", None, None),
            GrantFlagsError::List(error) => panic!("the split reads no list: {error}"),
        }
    }

    #[test]
    fn the_split_is_to_grant_flags_s() {
        let fixture = read_fixture("grant_flags.json");
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() > 1);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let result = split_grant_flags(&strings(&case["argv"]));
            if let Some(refusal) = case.get("refusal") {
                assert!(
                    has_fields(case, &["name", "argv", "refusal", "error"]),
                    "{name}"
                );
                let error = result.expect_err(name);
                let (kind, flag, command) = kind(&error);
                assert_eq!(kind, refusal["kind"], "{name}");
                assert_eq!(flag, refusal.get("flag").and_then(Value::as_str), "{name}");
                assert_eq!(
                    command,
                    refusal.get("command").and_then(Value::as_str),
                    "{name}"
                );
                let fields: &[&str] = match kind {
                    "before_command" => &["kind", "flag", "command"],
                    "run_env_without_run" | "run_write_without_run" => &["kind"],
                    _ => &["kind", "flag"],
                };
                assert!(has_fields(refusal, fields), "{name}");
            } else {
                assert!(
                    has_fields(case, &["name", "argv", "cli_args", "grant_flags"]),
                    "{name}"
                );
                let split = result.unwrap_or_else(|error| panic!("{name}: {error}"));
                assert_eq!(split.grant_flags, strings(&case["grant_flags"]), "{name}");
                assert_eq!(split.cli_args, strings(&case["cli_args"]), "{name}");
            }
        }
    }

    /// The grant flags are `to_grant_flags`'s, one no case names among them, each bare
    /// or taking a list as it does there, and listed in its order.
    #[test]
    fn the_grant_flags_are_to_grant_flags_s() {
        let fixture = read_fixture("grant_flags.json");
        let flags = &fixture["flags"];
        assert!(has_fields(flags, &["bare", "listing"]));
        let [bare, listing] = ["bare", "listing"].map(|field| strings(&flags[field]));
        assert_eq!(listing, ListFlag::ALL.map(ListFlag::spelled));
        assert_eq!([bare, listing].concat().join(", "), flag_names());
    }

    /// Holds the split of `argv` to `outcome`, which names its args by
    /// position: the grant flags, or the refusal's flag and its hint's
    /// command.
    fn hold_split(argv: &[String], outcome: &Value) {
        let line = argv.join(" ");
        let at = |field: &str| {
            outcome
                .get(field)
                .and_then(Value::as_u64)
                .map(|index| argv[usize::try_from(index).unwrap()].as_str())
        };
        let result = split_grant_flags(argv);
        match outcome["outcome"].as_str().unwrap() {
            "split" => {
                assert!(
                    has_fields(outcome, &["key", "argv", "outcome", "grant_flags"]),
                    "{line}"
                );
                let positions: BTreeSet<usize> = outcome["grant_flags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|index| usize::try_from(index.as_u64().unwrap()).unwrap())
                    .collect();
                let split = result.unwrap_or_else(|error| panic!("{line}: {error}"));
                let (grant_flags, cli_args): (Vec<_>, Vec<_>) = argv
                    .iter()
                    .enumerate()
                    .partition(|(index, _)| positions.contains(index));
                let args = |pairs: Vec<(usize, &String)>| -> Vec<String> {
                    pairs.into_iter().map(|(_, arg)| arg.clone()).collect()
                };
                assert_eq!(split.grant_flags, args(grant_flags), "{line}");
                assert_eq!(split.cli_args, args(cli_args), "{line}");
            }
            "refused" => {
                assert!(
                    has_fields(
                        outcome,
                        &["key", "argv", "outcome", "kind", "flag", "command"]
                    ),
                    "{line}"
                );
                let error = result.expect_err(&line);
                let (kind, flag, command) = kind(&error);
                assert_eq!(kind, outcome["kind"], "{line}");
                assert_eq!(flag, at("flag"), "{line}");
                assert_eq!(command, at("command"), "{line}");
            }
            other => panic!("{line}: an unknown outcome: {other}"),
        }
    }

    /// Every command line the fixture enumerates: each start of one
    /// followed by each token, split as `to_grant_flags` splits it, every
    /// outcome reached.
    #[test]
    fn each_enumerated_line_splits_as_to_grant_flags_does() {
        let fixture = read_fixture("grant_flags.json");
        let starts = walk_enumerated(&fixture, hold_split);
        // the lines start after none, then after each token, so they're
        // two tokens long at least
        let tokens = strings(&fixture["enumerated"][0]["tokens"]);
        assert!(starts.iter().any(Vec::is_empty));
        for token in tokens {
            assert!(starts.contains(&vec![token.clone()]), "{token}");
        }
    }

    #[test]
    fn a_refusal_names_the_flag_up_to_its_value() {
        let refused = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
            split_grant_flags(&argv).unwrap_err().to_string()
        };
        assert_eq!(
            refused(&["--allow-env=TOKEN=secret", "check"]),
            format!(
                "--allow-env=… comes before the command: grant flags go right after the command \
                 word, like `{BINARY_NAME} check --allow-env=…`"
            )
        );
        // the pre-pass names the spelling that runs unconfined, once it has
        // read the project
        let lift = format!(
            "-A comes before the command, and {BINARY_NAME} runs each command of Gro's in a kernel \
             box, which -A can't lift"
        );
        assert_eq!(refused(&["-A"]), lift);
        assert_eq!(refused(&["-A", "check"]), lift);
        // the whole command line, the grant flags before the command word dropped
        let all = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
            split_grant_flags(&argv)
                .unwrap_err()
                .all_before_command()
                .map(<[String]>::to_vec)
        };
        assert_eq!(
            all(&["-A", "--allow-read=.", "format", "--check", "--", "-A"]),
            Some(
                ["format", "--check", "--", "-A"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        // a grant flag after the command word is the command's, kept
        assert_eq!(
            all(&["-A", "format", "-A"]),
            Some(["format", "-A"].map(str::to_owned).to_vec())
        );
        assert_eq!(all(&["-A"]), Some(Vec::new()));
        assert_eq!(all(&["-A", "run", "x.ts"]), None);
        assert_eq!(all(&["--allow-read=.", "check"]), None);
        assert_eq!(
            refused(&["-A", "run", "x.ts"]),
            format!(
                "-A comes before the command: grant flags go right after the command word, like \
                 `{BINARY_NAME} run -A`"
            )
        );
        assert_eq!(
            refused(&["check", "--allow-temp=x"]),
            "--allow-temp takes no value: --allow-temp=…"
        );
        assert_eq!(
            refused(&["check", "--allow-run-in"]),
            "--allow-run-in takes a list after `=`, like --allow-run-in=a,b: --allow-run-in"
        );
        assert_eq!(
            refused(&["check", "--allow-net="]),
            "--allow-net takes a list after `=`, like --allow-net=example.com: --allow-net=…"
        );
        assert_eq!(
            refused(&["test", "--allow-run-write=", "--", "-u"]),
            "--allow-run-write takes a list after `=`, like --allow-run-write=vitest:src: \
             --allow-run-write=…"
        );
        assert_eq!(
            refused(&["run", "--allow-run-write=x:secret", "x.ts"]),
            format!(
                "--allow-run-write lets a program --allow-run grants write, and \
                 `{BINARY_NAME} run` was given no --allow-run"
            )
        );
        assert_eq!(
            refused(&["check", "--allow-watch=secret\u{1b}"]),
            "--allow-watch=… is no grant flag: they're -A, --allow-temp, --allow-env, \
             --allow-read, --allow-write, --allow-net, --allow-run, --allow-run-in, --allow-run-env, \
             --allow-run-write"
        );
        assert_eq!(
            refused(&["check", "--allow-\u{1b}[2J"]),
            "--allow-\\u{1b}[2J is no grant flag: they're -A, --allow-temp, --allow-env, \
             --allow-read, --allow-write, --allow-net, --allow-run, --allow-run-in, --allow-run-env, \
             --allow-run-write"
        );
        assert_eq!(
            refused(&["run", "--allow-run-env=X", "x.ts"]),
            format!(
                "--allow-run-env passes variables to the programs --allow-run or --allow-run-in \
                 grants, and `{BINARY_NAME} run` was given neither"
            )
        );
        assert!(matches!(
            split_grant_flags(&["check".to_owned(), "--allow-write=".to_owned()]),
            Err(GrantFlagsError::TakesAList {
                list_flag: ListFlag::Write,
                ..
            })
        ));
    }

    /// A flag that lists and has no `=` before the command word is refused
    /// as that, whatever comes before it, naming nothing of what's after
    /// it; one with its `=`, and one that takes no list, by its place.
    #[test]
    fn a_misplaced_flag_with_no_list_is_told_it_takes_one() {
        let refused = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
            split_grant_flags(&argv).unwrap_err().to_string()
        };
        for flag in ListFlag::ALL {
            let takes_a_list = format!(
                "{flag} takes a list after `=`, like {flag}={}: {flag}",
                flag.example()
            );
            let bare = flag.spelled();
            for argv in [
                &[bare, "https://u:pw@x/", "run", "x.ts"][..],
                &[bare],
                &["-A", bare, "https://u:pw@x/", "check"],
                &["--allow-read=.", bare, "https://u:pw@x/"],
                &["--version", bare, "https://u:pw@x/"],
            ] {
                assert_eq!(refused(argv), takes_a_list, "{argv:?}");
            }
            assert_eq!(
                refused(&[&format!("{flag}=https://u:pw@x/"), "check"]),
                format!(
                    "{flag}=… comes before the command: grant flags go right after the command \
                     word, like `{BINARY_NAME} check {flag}=…`"
                )
            );
        }
        assert_eq!(
            refused(&["--allow-temp", "check"]),
            format!(
                "--allow-temp comes before the command: grant flags go right after the command \
                 word, like `{BINARY_NAME} check --allow-temp`"
            )
        );
        // past the word it's no longer misplaced before the command
        assert!(refused(&["-A", "run", "--allow-net", "x.ts"]).starts_with("-A comes before"));
    }

    /// The verb's grant flags are read by `gro run`'s reader once the
    /// split leaves them: a list it refuses is refused, though the split
    /// passed its spelling; a flag given twice joins one set; `-A` grants
    /// everything beside it; and `--allow-run-env=` is taken alone.
    #[test]
    fn the_verb_s_grant_flags_are_read_as_fgro_run_reads_its_own() {
        let read = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
            to_run_grant(&split_grant_flags(&argv).unwrap().grant_flags)
        };
        let set = |items: &[&str]| -> BTreeSet<String> {
            items.iter().map(|&item| item.to_owned()).collect()
        };
        for (argv, flag) in [
            (["check", "--allow-read=,"], ListFlag::Read),
            (["check", "--allow-write=a,,b"], ListFlag::Write),
            (["check", "--allow-run-in=a,"], ListFlag::RunIn),
            (["check", "--allow-run-write=vitest:a,"], ListFlag::RunWrite),
        ] {
            assert!(
                matches!(read(&argv), Err(GrantFlagsError::List(GrantListError::Dir(refused, DirFlagFault::Empty))) if refused == flag),
                "{argv:?}"
            );
        }
        for (argv, flag) in [
            (["check", "--allow-read=~"], ListFlag::Read),
            (["check", "--allow-write=~/out"], ListFlag::Write),
            (["check", "--allow-run-in=~/.cargo"], ListFlag::RunIn),
            (
                ["check", "--allow-run-write=vitest:~/out"],
                ListFlag::RunWrite,
            ),
        ] {
            assert!(
                matches!(read(&argv), Err(GrantFlagsError::List(GrantListError::Dir(refused, DirFlagFault::Home))) if refused == flag),
                "{argv:?}"
            );
        }
        assert!(matches!(
            read(&["check", "--allow-env=A=B"]),
            Err(GrantFlagsError::List(GrantListError::EnvName(_)))
        ));
        assert!(matches!(
            read(&["check", "--allow-run=../x"]),
            Err(GrantFlagsError::List(GrantListError::RunName(_)))
        ));
        assert!(matches!(
            read(&["check", "--allow-run=~/bin/x"]),
            Err(GrantFlagsError::List(GrantListError::RunName(
                RunFlagFault::Home
            )))
        ));
        assert!(matches!(
            read(&["check", "--allow-run-env=*"]),
            Err(GrantFlagsError::List(GrantListError::RunEnvName(_)))
        ));
        assert_eq!(
            read(&["check", "--allow-read=a,,b"])
                .unwrap_err()
                .to_string(),
            "a --allow-read directory is empty: --allow-read=a,/b lists directories separated \
             by single commas"
        );
        // a command's hosts are read as `gro run`'s are, before anything of it runs
        assert_eq!(
            read(&["check", "--allow-net=a.test,b c"])
                .unwrap_err()
                .to_string(),
            "an --allow-net host holds more than a host, like a path or credentials: name it as \
             example.com or example.com:8080"
        );
        assert!(matches!(
            to_run_grant(&["--bogus".to_owned()]),
            Err(GrantFlagsError::NoGrantFlag { flag }) if flag == "--bogus"
        ));
        let (grant, dirs) = read(&[
            "check",
            "--allow-env=A",
            "--allow-env=B,A",
            "--allow-read=x",
            "--allow-net=a.test:81,*",
            "--allow-run-env=GIT_*",
            "--allow-net=a.test:81",
            "--allow-temp",
            "--",
            "--allow-read=,",
        ])
        .unwrap();
        assert_eq!(
            grant,
            RunGrant::Named(NamedGrant {
                env: set(&["A", "B"]),
                temp: true,
                run: BTreeSet::new(),
                run_env: BTreeSet::from([EnvPattern::Prefix("GIT_".to_owned())]),
                net: set(&["*", "a.test:81"]),
            })
        );
        assert_eq!(
            dirs,
            FlagDirs {
                read: set(&["x"]),
                ..FlagDirs::default()
            }
        );
        assert_eq!(
            read(&["check", "--allow-env=A", "-A", "--allow-read=y"])
                .unwrap()
                .0,
            RunGrant::All
        );
    }
}
