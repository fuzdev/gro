//! A command's closure: the builtins a command line runs and the grants a
//! run of it is held to, or why it can't run on gro.
//!
//! It's read from the grants table before any JS runs, the union of the
//! builtins' grants with the CLI's own row.
//!
//! The rules are the Node gro's, each step's (`src/lib/task_args.ts`,
//! `forwarded_args.ts`, `invoke_task.ts`, `run_task.ts`), and
//! `command_closure.json` holds them to it
//! (`src/test/command_closure_fixture.gen.ts` writes it from a reference
//! closure, whose comment says where each rule comes from):
//!
//! - The CLI's own row always.
//! - The command is the first positional of the args before any `--`, after
//!   the grant flags are split off: none is the listing or `--version`,
//!   `task` lists the project's tasks or, given a task file, runs a project
//!   task, whose grants no table holds ([`ClosureFallback::ProjectTask`]);
//!   the pre-pass gives one the policy file lists its entry's closure
//!   ([`task_closure`]), matched by its path ([`to_task_path`]); and `run`
//!   with a path runs a script. A name the table doesn't hold runs
//!   nothing: Node refuses it.
//! - The command's args are its direct args with the last `-- gro <name>`
//!   section's merged over them (`argv.rs`). A flag keyed `_` reaches the
//!   positionals that name the command, as Node's parse has it, and those
//!   after the name are the command's `_` arg, in its direct args or its
//!   section, as a forwarded section's are its builtin's.
//! - Each builtin's invokes join transitively. One marked `when` joins only
//!   when that boolean arg of the command's is on, read against the
//!   command's `Args` as the table records them, its default and its `no-`
//!   dual applied (`check --no-test` holds no `test`, `check --build` its
//!   `build`); the table holds no `when` on a builtin another invokes
//!   ([`super::table::TableError`]).
//! - An invoke marked `check` drops the writes of the invoked builtin's
//!   grants, and of those it invokes in turn. The mark holds whatever the
//!   command line forwards, where on Node a section turning its check mode
//!   off (`-- gro gen --no-check`) runs it writing: the closure names each
//!   such builtin ([`CommandClosure::check_turned_off`]), and the caller
//!   refuses the command line before anything runs.
//! - The command itself runs in check mode, its writes dropped the same way,
//!   when its args set `check` and the table marks it check-capable, some
//!   invoke marking it `check` (`gro gen --check`, `gro format --check`).
//! - A builtin that declares no grants means the command runs on the Node
//!   Gro ([`ClosureFallback::Ungranted`]), and so does `install` set in the
//!   command's args with a builtin in the closure granting the install role,
//!   `npm_cli` ([`ClosureFallback::Install`]).
//! - No closure's programs hold the install role: installing is no grant
//!   inside a run, so a boxed `gro sync`, whose builtin grants the role for
//!   its `install` arg, starts no npm. The command that installs is recorded
//!   as its fallback instead.
//!
//! A command line that asks a builtin for its help alone ([`asks_help`])
//! runs none of the builtin's code on Node, which prints the help from its
//! `Args` before it parses them, so where the builtin's closure would leave
//! it to Node, the caller may run it under the CLI's row alone
//! ([`cli_row_closure`]), the listing's.
//!
//! The closure reads each builtin's args as the table records them, a
//! boolean's default or `null`, so it reads a boolean's value and whether a
//! forwarded section's keys are the invoked builtin's, never a non-boolean
//! arg's type or a `--help` as such; the command's own args only as
//! `ArgvKeys::fits` (`argv.rs`) reads them, to drop `check_turned_off` for
//! args Node refuses, a `--help` among them, as no builtin's `Args` hold
//! `help`. Where Node refuses args or answers with help, it runs no builtin
//! (or fails the invoked step), and the closure is the command's as though
//! the args were valid, no more than the valid command would get, and more
//! than a refusal needs.
//!
//! Kind: the boundary for what grants a run gets, the verb's run held to
//! its closure joined to the grant flags. The adversary is the project's
//! code (its config, genfiles, and the modules its tools load), which runs
//! inside the run; the asset is everything outside the union. It holds
//! against deliberate code because it's computed natively before any of
//! that code runs; what it can't bound is the union itself, which the
//! command line chose.

use std::collections::BTreeSet;

use super::argv::{ArgvKeys, ParsedArgv, parse_argv};
use super::table::{BuiltinGrantsTable, BuiltinProgramGrant, BuiltinTaskGrants};
use crate::host::spawn::pins::{Climb, lexical_segments};

/// The command word that runs a project task by its path, or lists them.
pub const TASK_VERB: &str = "task";

/// The builtin that runs a script with Gro's loader, taking every arg after
/// its path as the script's.
pub const RUN_TASK_NAME: &str = "run";

/// The command word that marks a forwarded section as a Gro task's args.
const GRO_COMMAND: &str = "gro";

/// The program role whose closure runs an install, under `install`.
const NPM_CLI_ROLE: &str = "npm_cli";

/// The arg of the command that installs, with a builtin in its closure
/// granting [`NPM_CLI_ROLE`].
const INSTALL_ARG: &str = "install";

/// The arg that runs a check-capable command in check mode.
const CHECK_ARG: &str = "check";

/// The arg that asks a builtin for its help.
const HELP_ARG: &str = "help";

/// The builtin that diffs the project's policy file on gro before it runs,
/// unless its `policy_diff` arg is off.
pub const CHECK_COMMAND: &str = "check";

/// The arg of [`CHECK_COMMAND`] that turns its diff of the policy file off
/// by its `no-` dual.
const POLICY_ARG: &str = "policy_diff";

/// A command line's closure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandClosure {
    /// The builtins it runs, each in check mode or not, one reached both
    /// ways held both ways.
    pub builtins: BTreeSet<ClosureBuiltin>,
    /// The union of their grants and the CLI's own row.
    pub grants: ClosureGrants,
    /// Why it runs on the Node gro, if it does, by the closure's own rules;
    /// a policy's fallback is the caller's.
    pub fallback: BTreeSet<ClosureFallback>,
    /// The builtins an invoke marked `check` runs whose forwarded section,
    /// the last `-- gro <name>`, turns the check off: Node runs each
    /// writing, its `check: false` merged over the invoke's `check: true`,
    /// where the closure holds it to its reads.
    pub check_turned_off: BTreeSet<String>,
}

/// A builtin in a closure.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClosureBuiltin {
    /// Its name.
    pub name: String,
    /// Whether it runs in check mode, without its writes to the project.
    pub check: bool,
}

/// The union of a closure's grants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosureGrants {
    /// The directories read, relative to the project root.
    pub read: BTreeSet<String>,
    /// The directories written, relative to the project root.
    pub write: BTreeSet<String>,
    /// The environment variables read.
    pub env: BTreeSet<String>,
    /// The programs started, a role two builtins grant differently held
    /// each way.
    pub programs: BTreeSet<ClosureProgram>,
    /// Whether the project's modules load.
    pub project_modules: bool,
    /// Whether standard output is written.
    pub stdout: bool,
    /// Whether standard error is written.
    pub stderr: bool,
}

/// A program in a closure: its role and its grant.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClosureProgram {
    /// The role it's granted by.
    pub role: String,
    /// The grant.
    pub grant: BuiltinProgramGrant,
}

/// Why a closure runs on the Node gro.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClosureFallback {
    /// The builtin declares no grants, so nothing states what it reaches.
    Ungranted {
        /// The builtin.
        builtin: String,
    },
    /// The command installs packages, which needs the network.
    Install,
    /// The command runs a project task, whose grants no table holds; the
    /// pre-pass gives one the policy file lists its entry's closure
    /// ([`task_closure`]).
    ProjectTask,
}

impl ClosureGrants {
    /// Adds `grants`, without their writes when `check`, and without the
    /// install role, which no run holds.
    fn add(&mut self, grants: &BuiltinTaskGrants, check: bool) {
        self.read.extend(grants.fs.read.iter().cloned());
        if !check {
            self.write.extend(grants.fs.write.iter().cloned());
        }
        self.env.extend(grants.env.iter().cloned());
        self.programs.extend(
            grants
                .programs
                .iter()
                .filter(|(role, _)| *role != NPM_CLI_ROLE)
                .map(|(role, grant)| ClosureProgram {
                    role: role.clone(),
                    grant: grant.clone(),
                }),
        );
        self.project_modules |= grants.project_modules;
        self.stdout |= grants.stdout;
        self.stderr |= grants.stderr;
    }
}

/// The closure of the command line `cli_args`, the args after the CLI's own
/// path with the grant flags split off, read from `table`.
pub fn command_closure(table: &BuiltinGrantsTable, cli_args: &[String]) -> CommandClosure {
    let mut closure = cli_row_closure(table);
    match to_command(cli_args) {
        Command::None => {}
        Command::ProjectTask(_) => {
            closure.fallback.insert(ClosureFallback::ProjectTask);
        }
        Command::Builtin { name, args } => {
            if table.builtins.contains_key(&name) {
                let own = table.args_of(&name);
                let check = args.flag(CHECK_ARG, own) && table.is_check_capable(&name);
                let rest = split_direct(cli_args).1;
                visit(table, &mut closure, &name, Some(&args), rest, check);
                // args its `Args` refuse, or a malformed `gro` section, run no builtin on
                // Node, so no section's check turns off
                if !args.fits(own) || has_malformed_section(rest) {
                    closure.check_turned_off.clear();
                }
                if args.flag(INSTALL_ARG, own) && grants_install(table, &closure) {
                    closure.fallback.insert(ClosureFallback::Install);
                }
            }
        }
    }
    closure
}

/// Whether a builtin `closure` runs grants the install role.
fn grants_install(table: &BuiltinGrantsTable, closure: &CommandClosure) -> bool {
    closure.builtins.iter().any(|builtin| {
        table
            .builtins
            .get(&builtin.name)
            .and_then(Option::as_ref)
            .is_some_and(|grants| grants.programs.contains_key(NPM_CLI_ROLE))
    })
}

/// The closure of a command line that runs no builtin, the listing's: the
/// CLI's own row of `table` alone, reading the project and loading its
/// modules, writing nothing and starting no program.
pub fn cli_row_closure(table: &BuiltinGrantsTable) -> CommandClosure {
    let mut closure = CommandClosure::default();
    closure.grants.add(&table.cli, false);
    closure
}

/// The closure of a project task the policy file lists, invoking the
/// builtins `invokes`.
///
/// It's the CLI's own row and each builtin's grants, writes included, as
/// the command `gro <builtin>` gets them, and those of the builtins it
/// invokes in turn, which for a listable builtin are none.
pub fn task_closure(table: &BuiltinGrantsTable, invokes: &[String]) -> CommandClosure {
    let mut closure = cli_row_closure(table);
    for name in invokes {
        visit(table, &mut closure, name, None, &[], false);
    }
    closure
}

/// The path of the project task `cli_args` run, as written, none when they
/// run none.
///
/// `cli_args` are the args after the CLI's own path with the grant flags
/// split off.
pub fn project_task_path(cli_args: &[String]) -> Option<String> {
    match to_command(cli_args) {
        Command::ProjectTask(path) => Some(path),
        Command::None | Command::Builtin { .. } => None,
    }
}

/// The task path `path`, relative to the project's root or absolute, as the
/// Node gro names a task (`to_task_path`).
///
/// It's resolved against `root`, an absolute path, by its text, `.` and
/// `..` resolved, then made relative to `root`, a `..` for each name of the
/// root it leaves. No symlink is followed, so two spellings of one file
/// through a link are two paths.
pub fn to_task_path(path: &str, root: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{root}/{path}")
    };
    let to = lexical_segments(&absolute, Climb::Clamp).unwrap_or_default();
    let from = lexical_segments(root, Climb::Clamp).unwrap_or_default();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    std::iter::repeat_n("..", from.len() - common)
        .chain(to[common..].iter().copied())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `cli_args` run [`CHECK_COMMAND`] with its `policy_diff` arg on.
///
/// The args are read from `table` as [`command_closure`] reads a command's,
/// the last `-- gro check` section's merged over the direct ones, and must
/// be args its `Args` hold, since Node runs no builtin for args it refuses,
/// a `--help` among them.
///
/// `cli_args` are the args after the CLI's own path with the grant flags
/// split off.
pub fn diffs_policy(table: &BuiltinGrantsTable, cli_args: &[String]) -> bool {
    match to_command(cli_args) {
        Command::Builtin { name, args } if name == CHECK_COMMAND => {
            let own = table.args_of(&name);
            args.fits(own) && args.flag(POLICY_ARG, own)
        }
        Command::None | Command::ProjectTask(_) | Command::Builtin { .. } => false,
    }
}

/// Whether `cli_args` ask the builtin their command word names for its help
/// alone, as Node answers it.
///
/// `cli_args` are the args after the CLI's own path with the grant flags
/// split off. They ask with no `--` anywhere, so nothing is forwarded, and
/// `help` set `true` last among the direct args, a bare `--help`, which
/// `run_task` reads before it parses the args, printing the help from the
/// builtin's `Args` and running none of the builtin. A `help` given a value
/// or turned off (`--help=1`, `--help --no-help`) isn't asked: Node reads
/// its truthiness, which the closure doesn't.
pub fn asks_help(cli_args: &[String]) -> bool {
    if cli_args.iter().any(|arg| arg == "--") {
        return false;
    }
    let direct = parse_argv(cli_args);
    first_positional(&direct).is_some_and(|word| word != TASK_VERB)
        && direct.keys.flag(HELP_ARG, None)
}

/// Adds the builtin `name` to `closure`, in check mode or not, and the
/// builtins it invokes; `args` are its args when it's the command, `None`
/// when another invokes it, and `rest` the command line from its first
/// `--`.
fn visit(
    table: &BuiltinGrantsTable,
    closure: &mut CommandClosure,
    name: &str,
    args: Option<&ArgvKeys>,
    rest: &[String],
    check: bool,
) {
    let builtin = ClosureBuiltin {
        name: name.to_owned(),
        check,
    };
    if !closure.builtins.insert(builtin) {
        return;
    }
    let Some(Some(grants)) = table.builtins.get(name) else {
        closure.fallback.insert(ClosureFallback::Ungranted {
            builtin: name.to_owned(),
        });
        return;
    };
    closure.grants.add(grants, check);
    for (invoked, invoke) in &grants.invokes {
        // the table holds a `when` only on the command's invokes
        if let Some(when) = &invoke.when
            && !args.is_some_and(|args| args.flag(when, table.args_of(name)))
        {
            continue;
        }
        if invoke.check && turns_check_off(table, rest, invoked) {
            closure.check_turned_off.insert(invoked.clone());
        }
        visit(table, closure, invoked, None, rest, check || invoke.check);
    }
}

/// Whether the forwarded section of `rest` that runs the builtin `name`
/// sets its `check` arg `false` once merged over the `check: true` an
/// invoke marked `check` passes it, as `invoke_task` merges them and
/// `run_task` parses them against the builtin's `Args`: args `Args`
/// refuses, an unknown key or a value given a boolean, run nothing.
fn turns_check_off(table: &BuiltinGrantsTable, rest: &[String], name: &str) -> bool {
    to_forwarded_args(rest, name).is_some_and(|forwarded| {
        let args = table.args_of(name);
        let invoked = parse_argv(&[format!("--{CHECK_ARG}")])
            .keys
            .merge(&forwarded);
        invoked.fits(args) && !invoked.flag(CHECK_ARG, args)
    })
}

/// What a command line runs.
enum Command {
    /// No builtin and no project task: the listing, `--version`, or `gro
    /// task`'s listing.
    None,
    /// A project task, by its path as written.
    ProjectTask(String),
    /// The builtin `name`, or a name Node refuses, with its args, the
    /// forwarded section's merged over the direct ones.
    Builtin { name: String, args: ArgvKeys },
}

/// What `cli_args` run, as `to_task_args` and `invoke_cli` read them.
fn to_command(cli_args: &[String]) -> Command {
    // `gro run <path> ...` takes every arg after its path as the script's
    if cli_args.first().is_some_and(|first| first == RUN_TASK_NAME)
        && cli_args[1..]
            .iter()
            .take_while(|arg| *arg != "--")
            .any(|arg| !arg.starts_with('-'))
    {
        return Command::Builtin {
            name: RUN_TASK_NAME.to_owned(),
            args: ArgvKeys::default(),
        };
    }
    let (direct, rest) = split_direct(cli_args);
    let direct = parse_argv(direct);
    let Some(name) = first_positional(&direct) else {
        return Command::None;
    };
    if name == TASK_VERB {
        return match direct.positionals.get(1) {
            Some(path) if is_task_path(path) => Command::ProjectTask(path.clone()),
            _ => Command::None,
        };
    }
    let forwarded = to_forwarded_args(rest, &name).unwrap_or_default();
    Command::Builtin {
        args: direct.command_keys().merge(&forwarded),
        name,
    }
}

/// The command word of `cli_args`, as the closure reads it.
///
/// `cli_args` are the args after the CLI's own path with the grant flags
/// split off. The word is the first positional of the args before the first
/// `--`, as Node's parse reads them, none when there's none or a flag keyed
/// `_` replaced them. It may be a path, which names no builtin.
pub fn command_word(cli_args: &[String]) -> Option<String> {
    first_positional(&parse_argv(split_direct(cli_args).0))
}

/// `cli_args` split at the first `--`: the direct args, and the rest from
/// it on.
fn split_direct(cli_args: &[String]) -> (&[String], &[String]) {
    let forwarded_index = cli_args.iter().position(|arg| arg == "--");
    cli_args.split_at(forwarded_index.unwrap_or(cli_args.len()))
}

/// The first positional of `direct`, none when a flag keyed `_` replaced
/// the positionals.
fn first_positional(direct: &ParsedArgv) -> Option<String> {
    if direct.replaced {
        return None;
    }
    direct.positionals.first().cloned()
}

/// The keys of the last section of `rest`, the args from the first `--`,
/// that runs the builtin `name`, `-- gro <name> ...`, as
/// `to_forwarded_args_by_command` reads it. A malformed `gro` section makes
/// Node refuse the command line, so it's passed over.
fn to_forwarded_args(rest: &[String], name: &str) -> Option<ArgvKeys> {
    rest.split(|arg| arg == "--")
        .filter(|section| section.first().is_some_and(|first| first == GRO_COMMAND))
        .rev()
        .find_map(|section| {
            let parsed = parse_argv(&section[1..]);
            (!parsed.replaced && parsed.positionals.first().map(String::as_str) == Some(name))
                .then(|| parsed.command_keys())
        })
}

/// Whether a `gro` section of `rest`, the args from the first `--`, is one
/// `to_forwarded_args_by_command` refuses, so Node runs no builtin: a flag
/// left its positionals a boolean, it names no task, `gro task` names no path, or
/// it names a path without `gro task`.
fn has_malformed_section(rest: &[String]) -> bool {
    rest.split(|arg| arg == "--")
        .filter(|section| section.first().is_some_and(|first| first == GRO_COMMAND))
        .any(|section| {
            let parsed = parse_argv(&section[1..]);
            // a boolean given `_` and kept names nothing; a list it leads names
            // `true` or `false`
            if parsed.replaced {
                return !parsed.relisted;
            }
            match parsed.positionals.first().map(String::as_str) {
                None | Some("") => true,
                Some(TASK_VERB) => parsed.positionals.get(1).is_none_or(String::is_empty),
                Some(name) => is_task_path_input(name),
            }
        })
}

/// Whether `path` ends in a task file suffix, `.task.ts` or `.task.js`, as
/// Gro's `is_task_path` tests it.
pub fn is_task_path(path: &str) -> bool {
    path.ends_with(".task.ts") || path.ends_with(".task.js")
}

/// Whether a command word names a path rather than a builtin: it holds a
/// `/` or ends in a task file suffix, as Gro's `is_task_path_input` tests
/// it.
pub fn is_task_path_input(input: &str) -> bool {
    input.contains('/') || is_task_path(input)
}

#[cfg(test)]
mod tests;
