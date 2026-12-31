//! The grammar of the grant flags' lists and the faults it refuses with:
//! the names `--allow-env=`, `--allow-run=`, and `--allow-run-env=` list,
//! the program and directories `--allow-run-write=` lists, and the
//! directories the directory flags list, each checked as
//! [`RunGrantBuilder::add`](super::RunGrantBuilder::add) reads it and each
//! refusal a [`GrantListError`].

use gro_runtime::net_hosts::{GrantFault, HostFault, Hosts};
use gro_runtime::{EnvNameFault, EnvPattern, EnvPatternFault, env_name_fault};
use thiserror::Error;

use super::{
    ALLOW_ENV, ALLOW_NET, ALLOW_RUN, ALLOW_RUN_ENV, ALLOW_RUN_WRITE, ALLOW_TEMP, ListFlag,
};
use crate::print::escape_controls;

/// Why a grant flag's list is refused, as [`RunGrantBuilder::add`] checks
/// it: `gro run`'s usage error ([`CliError::GrantList`]), which adds its
/// help's hint, and the verb's ([`GrantFlagsError::List`]), which doesn't.
///
/// [`RunGrantBuilder::add`]: super::RunGrantBuilder::add
/// [`CliError::GrantList`]: crate::error::CliError::GrantList
/// [`GrantFlagsError::List`]: crate::verb::grant_flags::GrantFlagsError::List
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GrantListError {
    /// `--allow-env` with no names, which grants none.
    #[error("{ALLOW_ENV} takes the names it grants, as {ALLOW_ENV}=A,B")]
    EnvBare,
    /// `--allow-env=` listing a name no variable can have.
    #[error("{0}")]
    EnvName(EnvFlagFault),
    /// `--allow-read`, `--allow-write`, or `--allow-run-in` with no
    /// directories, which grants none.
    #[error("{0} takes the directories it grants, as {0}=a,/b")]
    DirsBare(ListFlag),
    /// `--allow-temp=` with a value, which it takes none of; the value isn't
    /// echoed.
    #[error(
        "{ALLOW_TEMP} takes no value: it grants fresh directories under the OS's temporary \
         directory, as {ALLOW_TEMP}"
    )]
    TempValue,
    /// `--allow-net` with no hosts, which grants none.
    #[error("{ALLOW_NET} takes the hosts it grants, as {ALLOW_NET}=example.com,localhost:3000")]
    NetBare,
    /// `--allow-net=` listing what no host is.
    #[error("{0}")]
    NetHost(NetFlagFault),
    /// `--allow-run` with no names, which grants none.
    #[error("{ALLOW_RUN} takes the programs it grants, as {ALLOW_RUN}=git,cargo")]
    RunBare,
    /// `--allow-run=` listing a name it can't grant.
    #[error("{0}")]
    RunName(RunFlagFault),
    /// `--allow-run-env` with no names, which passes none.
    #[error(
        "{ALLOW_RUN_ENV} takes the variables it lets programs be passed, as \
         {ALLOW_RUN_ENV}=A,B_*"
    )]
    RunEnvBare,
    /// `--allow-run-env=` listing a name that names no variable or glob.
    #[error("{0}")]
    RunEnvName(RunEnvFlagFault),
    /// `--allow-run-write` with no program and directories, which grants
    /// none.
    #[error(
        "{ALLOW_RUN_WRITE} takes a program and the directories it may write, as \
         {ALLOW_RUN_WRITE}=vitest:src"
    )]
    RunWriteBare,
    /// `--allow-run-write=` naming no one program before a `:` with
    /// directories after it: no `:`, nothing before or after it, or a `,`
    /// before it, which would name two.
    #[error(
        "{ALLOW_RUN_WRITE} names one program, then `:`, then the directories it may write, like \
         {ALLOW_RUN_WRITE}=vitest:src,test"
    )]
    RunWriteShape,
    /// `--allow-run-write=` naming a program no `--allow-run=` name could
    /// be.
    #[error("{}", run_write_program_fault(.0))]
    RunWriteProgram(RunFlagFault),
    /// `--allow-read=`, `--allow-write=`, `--allow-run-in=`, or
    /// `--allow-run-write=` listing a path that names nothing, or one that
    /// is `~` or starts with `~/`.
    #[error(
        "{}",
        match .1 {
            DirFlagFault::Empty => format!(
                "a {0} directory is empty: {0}={1} lists directories separated by single \
                 commas",
                .0,
                dir_list_example(*.0)
            ),
            DirFlagFault::Nul => format!("a {} directory holds a NUL byte", .0),
            DirFlagFault::Home => format!(
                "a {0} directory starts with ~, which gro doesn't expand, so name the home \
                 directory as $HOME, like {0}={1}",
                .0,
                home_dir_example(*.0)
            ),
        }
    )]
    Dir(ListFlag, DirFlagFault),
}

/// The example of a directory list [`GrantListError::Dir`] shows for
/// `flag`: `vitest:a,/b` for `--allow-run-write`, which names its program
/// first, and `a,/b` for the rest.
const fn dir_list_example(flag: ListFlag) -> &'static str {
    match flag {
        ListFlag::RunWrite => "vitest:a,/b",
        ListFlag::Env
        | ListFlag::Read
        | ListFlag::Write
        | ListFlag::Net
        | ListFlag::Run
        | ListFlag::RunIn
        | ListFlag::RunEnv => "a,/b",
    }
}

/// The example of a directory under the home directory
/// [`GrantListError::Dir`] shows for `flag` when a path starts with `~`:
/// `vitest:$HOME/a` for `--allow-run-write`, which names its program
/// first, and `$HOME/a` for the rest.
const fn home_dir_example(flag: ListFlag) -> &'static str {
    match flag {
        ListFlag::RunWrite => "vitest:$HOME/a",
        ListFlag::Env
        | ListFlag::Read
        | ListFlag::Write
        | ListFlag::Net
        | ListFlag::Run
        | ListFlag::RunIn
        | ListFlag::RunEnv => "$HOME/a",
    }
}

/// [`GrantListError::RunWriteProgram`]'s message: `fault` for the program
/// `--allow-run-write=` names, which is named as the tool is called or as
/// `--allow-run=` names it, escaped ([`escape_controls`]). An empty name
/// is [`GrantListError::RunWriteShape`]'s.
fn run_write_program_fault(fault: &RunFlagFault) -> String {
    match fault {
        RunFlagFault::Empty => GrantListError::RunWriteShape.to_string(),
        RunFlagFault::Nul => format!("an {ALLOW_RUN_WRITE} program holds a NUL byte"),
        RunFlagFault::Glob(name) => format!(
            "an {ALLOW_RUN_WRITE} program is exact, never a glob: {}",
            escape_controls(name)
        ),
        RunFlagFault::Absolute(name) => format!(
            "an {ALLOW_RUN_WRITE} program is named as the tool is called or as {ALLOW_RUN} names \
             it, never by an absolute path: {}",
            escape_controls(name)
        ),
        RunFlagFault::Climb(name) => format!(
            "an {ALLOW_RUN_WRITE} program holding / resolves beneath the project's root, and this \
             one climbs above it: {}",
            escape_controls(name)
        ),
        RunFlagFault::Home => format!(
            "an {ALLOW_RUN_WRITE} program starts with ~, which gro doesn't expand, so name it as \
             the tool is called or as {ALLOW_RUN} names it"
        ),
    }
}

/// The names `--allow-env=` lists in `names`, split at each comma, each
/// held to the rule the env host module's `narrow` holds a name to: not
/// empty, no NUL byte, no `=`, and no `*`, every name being exact.
///
/// # Errors
///
/// Returns [`GrantListError::EnvName`] for the first name that breaks it.
pub(super) fn check_env_flag_names(names: &str) -> Result<Vec<String>, GrantListError> {
    names
        .split(',')
        .map(|name| {
            env_name_fault(name, false).map_or_else(
                || Ok(name.to_owned()),
                |fault| {
                    Err(GrantListError::EnvName(match fault {
                        EnvNameFault::Glob => EnvFlagFault::Glob(name.to_owned()),
                        EnvNameFault::Empty => EnvFlagFault::Empty,
                        EnvNameFault::Nul => EnvFlagFault::Nul,
                        EnvNameFault::Equals => EnvFlagFault::Equals,
                    }))
                },
            )
        })
        .collect()
}

/// Why a name `--allow-env=` lists can't be granted. Only a glob's name is
/// kept, echoed escaped ([`escape_controls`]): a name holding a `=` is
/// never echoed, since what follows it can be a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvFlagFault {
    /// An empty name: a list that's empty, or starts, ends, or doubles a
    /// comma.
    Empty,
    /// A name holding a NUL byte.
    Nul,
    /// A name holding a `=`.
    Equals,
    /// A name holding a `*`, which names no glob.
    Glob(String),
}

impl std::fmt::Display for EnvFlagFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str(
                "an --allow-env name is empty: --allow-env=A,B lists names separated by single \
                 commas",
            ),
            Self::Nul => f.write_str("an --allow-env name holds a NUL byte"),
            Self::Equals => {
                f.write_str("an --allow-env name holds a `=`, which no variable's name holds")
            }
            Self::Glob(name) => write!(
                f,
                "an --allow-env name is exact, never a glob: {}",
                escape_controls(name)
            ),
        }
    }
}

/// The hosts `--allow-net=` lists in `hosts`, split at each comma, each as
/// `Hosts::granted` takes it.
///
/// # Errors
///
/// Returns [`GrantListError::NetHost`] for the item at fault.
pub(super) fn check_net_flag_hosts(hosts: &str) -> Result<Vec<String>, GrantListError> {
    let listed: Vec<&str> = hosts.split(',').collect();
    match Hosts::granted(listed.iter().copied()) {
        Ok(_) => Ok(listed.into_iter().map(str::to_owned).collect()),
        Err(invalid) => {
            let item = listed.get(invalid.index).copied().unwrap_or_default();
            Err(GrantListError::NetHost(match invalid.fault {
                GrantFault::Host(HostFault::Glob) => NetFlagFault::Glob(item.to_owned()),
                fault => NetFlagFault::Fault(fault),
            }))
        }
    }
}

/// Why a host `--allow-net=` lists can't be granted. Only a glob's text is kept,
/// echoed escaped: what isn't a host can be a URL, credentials and all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetFlagFault {
    /// A host holding a `*` where none goes.
    Glob(String),
    /// Any other fault.
    Fault(GrantFault),
}

impl std::fmt::Display for NetFlagFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fault = match self {
            Self::Glob(item) => {
                return write!(
                    f,
                    "a '*' in an --allow-net host stands alone, for every host at a public \
                     address, or is the whole first part of a name, like '*.example.com': {}",
                    escape_controls(item)
                );
            }
            Self::Fault(fault) => fault,
        };
        match fault {
            GrantFault::BlockedPort(port) => write!(
                f,
                "an --allow-net host's port is one net.fetch never reaches: {port}"
            ),
            GrantFault::Host(fault) => f.write_str(match fault {
                HostFault::Empty => {
                    "an --allow-net host is empty: --allow-net=example.com,localhost:3000 lists \
                     hosts separated by single commas"
                }
                HostFault::Scheme => {
                    "an --allow-net host is given with a scheme: name the host alone, as \
                     example.com, which grants http and https"
                }
                HostFault::MoreThanAHost => {
                    "an --allow-net host holds more than a host, like a path or credentials: \
                     name it as example.com or example.com:8080"
                }
                HostFault::Port => "an --allow-net host's port isn't a number up to 65535",
                HostFault::UnbracketedIpv6 => {
                    "an --allow-net IPv6 address goes in brackets, like [::1] or [::1]:3000"
                }
                HostFault::Glob | HostFault::NotAHost => {
                    "an --allow-net host isn't a hostname or hostname:port"
                }
            }),
        }
    }
}

/// The names `--allow-run=` lists in `names`, split at each comma, each a
/// program's name as a program asks for it: not empty, no NUL byte, no
/// `*`, every name being exact, not `~` or starting with `~/`, not
/// absolute, and, holding `/`, not climbing above the project's root by
/// `..`, which a name holding `/` resolves beneath. Whether each is found is decided as the run starts.
///
/// # Errors
///
/// Returns [`GrantListError::RunName`] for the first name that breaks it.
pub(super) fn check_run_flag_names(names: &str) -> Result<Vec<String>, GrantListError> {
    names
        .split(',')
        .map(|name| {
            run_name_fault(name).map_or_else(
                || Ok(name.to_owned()),
                |fault| Err(GrantListError::RunName(fault)),
            )
        })
        .collect()
}

/// Why `name` can't be a program's name as a program asks for it, if it
/// can't: empty, holding a NUL byte or a `*`, `~` or starting with `~/`,
/// which would name a path beneath the project's root through a directory
/// `~`, never the home directory, absolute, or holding `/` and climbing
/// above the project's root by `..`.
fn run_name_fault(name: &str) -> Option<RunFlagFault> {
    if name.is_empty() {
        Some(RunFlagFault::Empty)
    } else if name.contains('\0') {
        Some(RunFlagFault::Nul)
    } else if name.contains('*') {
        Some(RunFlagFault::Glob(name.to_owned()))
    } else if name == "~" || name.starts_with("~/") {
        Some(RunFlagFault::Home)
    } else if name.starts_with('/') {
        Some(RunFlagFault::Absolute(name.to_owned()))
    } else if name.contains('/') && climbs(name) {
        Some(RunFlagFault::Climb(name.to_owned()))
    } else {
        None
    }
}

/// The program `--allow-run-write=` names in `listed` and the directories
/// it lists for it: the value split at its first `:`, the program before
/// it held to the rules an `--allow-run=` name is ([`run_name_fault`]),
/// one name and so no `,`, and the directories after it read as
/// [`check_dir_flag`] reads them, so a directory may hold a `:`.
///
/// # Errors
///
/// Returns [`GrantListError::RunWriteShape`] for a value with no `:`,
/// nothing before or after it, or a `,` before it;
/// [`GrantListError::RunWriteProgram`] for a program no `--allow-run=`
/// name could be; and [`GrantListError::Dir`] for the first directory
/// [`check_dir_flag`] refuses.
pub(super) fn check_run_write_flag(listed: &str) -> Result<(String, Vec<String>), GrantListError> {
    let Some((program, dirs)) = listed.split_once(':') else {
        return Err(GrantListError::RunWriteShape);
    };
    if program.is_empty() || dirs.is_empty() || program.contains(',') {
        return Err(GrantListError::RunWriteShape);
    }
    if let Some(fault) = run_name_fault(program) {
        return Err(GrantListError::RunWriteProgram(fault));
    }
    Ok((
        program.to_owned(),
        check_dir_flag(ListFlag::RunWrite, dirs)?,
    ))
}

/// Whether `path`, relative, climbs above where it starts by a `..`, its
/// `.` and `..` resolved by their text.
fn climbs(path: &str) -> bool {
    let mut depth = 0_usize;
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => match depth.checked_sub(1) {
                Some(up) => depth = up,
                None => return true,
            },
            _ => depth += 1,
        }
    }
    false
}

/// Why a name `--allow-run=` lists can't be granted. A name is echoed,
/// escaped ([`escape_controls`]): it's a program's, never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunFlagFault {
    /// An empty name: a list that's empty, or starts, ends, or doubles a
    /// comma.
    Empty,
    /// A name holding a NUL byte.
    Nul,
    /// A name holding a `*`, which names no glob.
    Glob(String),
    /// An absolute name.
    Absolute(String),
    /// A name holding `/` that climbs above the project's root.
    Climb(String),
    /// `~` or a name starting with `~/`, which gro doesn't expand and
    /// shells leave after `=`.
    Home,
}

impl std::fmt::Display for RunFlagFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str(
                "an --allow-run name is empty: --allow-run=a,b lists names separated by single \
                 commas",
            ),
            Self::Nul => f.write_str("an --allow-run name holds a NUL byte"),
            Self::Glob(name) => write!(
                f,
                "an --allow-run name is exact, never a glob: {}",
                escape_controls(name)
            ),
            Self::Absolute(name) => write!(
                f,
                "an --allow-run name is found on PATH, or beneath the project's root when it \
                 holds /, never absolute: {}",
                escape_controls(name)
            ),
            Self::Climb(name) => write!(
                f,
                "an --allow-run name holding / resolves beneath the project's root, and this \
                 one climbs above it: {}",
                escape_controls(name)
            ),
            Self::Home => f.write_str(
                "an --allow-run name starts with ~, which gro doesn't expand, so grant its \
                 directory with --allow-run-in, like --allow-run-in=$HOME/bin, and find the \
                 program there by its bare name",
            ),
        }
    }
}

/// The patterns `--allow-run-env=` lists in `names`, split at each comma,
/// each a variable's exact name or a `PREFIX_*` glob ([`EnvPattern`]).
///
/// # Errors
///
/// Returns [`GrantListError::RunEnvName`] for the first that names
/// neither.
pub(super) fn check_run_env_flag_names(names: &str) -> Result<Vec<EnvPattern>, GrantListError> {
    names
        .split(',')
        .map(|name| {
            EnvPattern::parse(name).map_err(|fault| {
                GrantListError::RunEnvName(match fault {
                    EnvPatternFault::Name(EnvNameFault::Empty) => RunEnvFlagFault::Empty,
                    EnvPatternFault::Name(EnvNameFault::Nul) => RunEnvFlagFault::Nul,
                    EnvPatternFault::Name(EnvNameFault::Equals) => RunEnvFlagFault::Equals,
                    EnvPatternFault::Name(EnvNameFault::Glob) | EnvPatternFault::GlobNotLast => {
                        RunEnvFlagFault::GlobNotLast(name.to_owned())
                    }
                    EnvPatternFault::GlobAlone => RunEnvFlagFault::GlobAlone,
                })
            })
        })
        .collect()
}

/// Why a name `--allow-run-env=` lists can't be granted. Only a glob's name
/// is kept, echoed escaped ([`escape_controls`]): a name holding a `=` is
/// never echoed, since what follows it can be a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnvFlagFault {
    /// An empty name: a list that's empty, or starts, ends, or doubles a
    /// comma.
    Empty,
    /// A name holding a NUL byte.
    Nul,
    /// A name holding a `=`.
    Equals,
    /// A `*` before a name's last character.
    GlobNotLast(String),
    /// A `*` alone, which would pass every variable without saying so.
    GlobAlone,
}

impl std::fmt::Display for RunEnvFlagFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str(
                "an --allow-run-env name is empty: --allow-run-env=A,B_* lists names separated \
                 by single commas",
            ),
            Self::Nul => f.write_str("an --allow-run-env name holds a NUL byte"),
            Self::Equals => {
                f.write_str("an --allow-run-env name holds a `=`, which no variable's name holds")
            }
            Self::GlobNotLast(name) => write!(
                f,
                "an --allow-run-env glob ends in its one *, after a prefix: {}",
                escape_controls(name)
            ),
            Self::GlobAlone => f.write_str(
                "an --allow-run-env glob needs a prefix: * alone would pass every variable",
            ),
        }
    }
}

/// The directories `flag` lists in `listed`, split at each comma, each as
/// written: not empty, holding no NUL byte, and not `~` or starting with
/// `~/`, which shells mostly leave as written after a flag's `=`, so it
/// would name a directory `~` in the working directory, never the home
/// directory. A path holding a comma can't be listed. Whether each
/// exists, and is a directory, a run checks before it starts.
///
/// # Errors
///
/// Returns [`GrantListError::Dir`] for the first directory that breaks it.
pub(super) fn check_dir_flag(flag: ListFlag, listed: &str) -> Result<Vec<String>, GrantListError> {
    listed
        .split(',')
        .map(|dir| {
            if dir.is_empty() {
                Err(GrantListError::Dir(flag, DirFlagFault::Empty))
            } else if dir.contains('\0') {
                Err(GrantListError::Dir(flag, DirFlagFault::Nul))
            } else if dir == "~" || dir.starts_with("~/") {
                Err(GrantListError::Dir(flag, DirFlagFault::Home))
            } else {
                Ok(dir.to_owned())
            }
        })
        .collect()
}

/// Why a directory `--allow-read=`, `--allow-write=`, `--allow-run-in=`,
/// or `--allow-run-write=` lists can't be granted, before it's looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirFlagFault {
    /// An empty path: a list that's empty, or starts, ends, or doubles a
    /// comma.
    Empty,
    /// A path holding a NUL byte.
    Nul,
    /// `~` or a path starting with `~/`, which gro doesn't expand and
    /// shells leave after `=`.
    Home,
}
