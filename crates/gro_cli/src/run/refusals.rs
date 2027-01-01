//! What a run's refusals print: one line for each refusal
//! ([`report_refused`]), then the hints naming the grants the refused
//! calls needed ([`grant_hints`]), and the hint for a global the run's code
//! used free ([`free_global_hint`]).

use gro_runtime::policy::{POLICY_FILE, is_npm_name, package_path};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{BUILTINS, Capability, SPLIT_MODULES, find_builtin};
use gro_runtime::{
    BINARY_NAME, FreeGlobal, FsNeed, NameKind, NeededGrant, NetNeed, Refusal, Refusals, RefusedBy,
};

use super::EntryDir;
use crate::cli::{
    ALLOW_ENV, ALLOW_NET, ALLOW_READ, ALLOW_RUN, ALLOW_RUN_ENV, ALLOW_RUN_IN, ALLOW_TEMP,
    ALLOW_WRITE,
};
use crate::print::{escape_controls, shell_quote, stderr_line};

/// What follows a run's refusals on stderr, however many and however the
/// run ended: a refusal fails the run, and a program can't catch its way
/// out of one.
const REFUSALS_FAIL: &str = "error: a refusal fails the run, whether or not the program caught it";

/// The hint closing [`grant_hints`]' lines when any of them names a grant
/// flag to add: where the flag goes, since one after the entry's path is
/// the program's arg and one after a task's path is refused as the task's.
const GRANT_FLAGS_GO: &str =
    "hint: grant flags go right after the command word, before any path or other arg";

/// Prints to stderr each refusal `refused` lists, one line each
/// ([`refusal_line`]), then one line counting the refusals it doesn't
/// list, then, when there were any, [`REFUSALS_FAIL`]; then the hints
/// saying what grants the refused calls' needs ([`grant_hints`]), naming
/// `entry_dir` for one in the entry's own directory, if any does, which the
/// refusal that is the run's uncaught error, not listed, has too.
pub(super) fn report_refused(refused: &Refusals, entry_dir: Option<&EntryDir>) {
    for refusal in &refused.listed {
        stderr_line(refusal_line(refusal));
    }
    match refused.unlisted {
        0 => {}
        1 => stderr_line("error: 1 more refusal, not listed"),
        more => stderr_line(format_args!("error: {more} more refusals, not listed")),
    }
    if !refused.is_empty() {
        stderr_line(REFUSALS_FAIL);
    }
    for hint in grant_hints(refused, entry_dir) {
        stderr_line(hint);
    }
}

/// A listed refusal's line, escaped ([`escape_controls`]): `error:
/// import() refused: <message>`, `error: env refused: <message>`, `error:
/// spawn refused: <message>`, `error: net refused: <message>`, the address after
/// `refused` where that's what was, or `error: fs refused <need>: <message>`,
/// the need in its hint's words. An `fs` or a `net` one of a package's handle has
/// `package '<name>'` right after `refused`.
/// `src/docs/run.md` §A refusal fails the run states the rules.
pub(super) fn refusal_line(refusal: &Refusal) -> String {
    let message = escape_controls(&refusal.message);
    let package = refusal.package.as_deref().map_or_else(String::new, |name| {
        format!(" package '{}'", escape_controls(name))
    });
    match refusal.by {
        RefusedBy::Import => format!("error: import() refused: {message}"),
        RefusedBy::Env => format!("error: env refused: {message}"),
        RefusedBy::Spawn => format!("error: spawn refused: {message}"),
        RefusedBy::Net(None) => format!("error: net refused{package}: {message}"),
        RefusedBy::Net(Some(refused)) => {
            format!(
                "error: net refused{package}{} {}, {refused}: {message}",
                if refusal.package.is_some() {
                    " the address"
                } else {
                    ""
                },
                refused.address
            )
        }
        RefusedBy::Fs(need) => {
            let need = match need {
                Some(FsNeed::Read | FsNeed::EntryDirRead) => "a read",
                Some(FsNeed::LinkTarget) if refusal.package.is_some() => {
                    "a symlink leaving a directory it's accepted"
                }
                Some(FsNeed::LinkTarget) => "a symlink leaving its root",
                Some(
                    FsNeed::Write
                    | FsNeed::EntryDirWrite
                    | FsNeed::TopLevelEntry
                    | FsNeed::TopLevelDotEntry,
                ) => "a write",
                Some(FsNeed::OpenDir) if refusal.package.is_some() => "what its handle lacks",
                Some(FsNeed::OpenDir) => "what the run grants",
                Some(FsNeed::Temp) => "a temporary directory",
                None => "what no grant allows",
            };
            format!("error: fs refused{package} {need}: {message}")
        }
    }
}

/// The hint lines saying what grants the refused calls' needs
/// (`refused.needed`), made of that data, never of a listed message: for
/// each builtin module imported that the run's grants lack the
/// row of, the flag that grants it ([`module_hint`]), naming no name; one
/// naming each grant the policy file could accept for a package that
/// imported what needs it ([`package_hint`]); one
/// for `--allow-env=` naming each variable that's a [`hint_name`], one for
/// `--allow-run=` naming each program that's a [`hint_program`], and one
/// for `--allow-run-env=` naming each variable or glob that's a
/// [`hint_forward`], its value quoted for a shell when it holds a glob,
/// each saying `some of what` when it can't show every name of its kind;
/// then each fs line once, then the exec root's, then `net`'s
/// ([`net_hint`]), fixed text naming no
/// path but the project's root where it's the entry's own
/// directory, with no project's `package.json` at or above it, which the
/// embedder resolved, never a path the program chose: `entry_dir`, with the
/// flag's value naming it ([`entry_dir_flag`](super::entry_dir_flag)), each quoted for a shell, or
/// none where the run can't name it or a flag can't list it as one
/// directory (it holds a `,`), which the fixed read and write lines stand
/// in for; last, once, when any line names a grant flag to add,
/// [`GRANT_FLAGS_GO`], saying where the flag goes, which the lines naming
/// none, a symlink's, a handle's, and the policy file's, don't need.
/// `src/docs/run.md` §A refusal fails the run states the rules.
pub(super) fn grant_hints(refused: &Refusals, entry_dir: Option<&EntryDir>) -> Vec<String> {
    let mut names: Vec<&str> = Vec::new();
    let mut programs: Vec<&str> = Vec::new();
    let mut forwarded: Vec<&str> = Vec::new();
    let more = |kind: NameKind| refused.more_names.contains(&kind);
    let (mut some_env, mut some_run, mut some_run_env) = (
        more(NameKind::Env),
        more(NameKind::Run),
        more(NameKind::RunEnv),
    );
    let (mut read, mut link, mut write, mut open_dir, mut temp, mut run_in) =
        (false, false, false, false, false, false);
    let mut top_level = false;
    let mut top_level_dot = false;
    let (mut entry_read, mut entry_write, mut entry_import) = (false, false, false);
    let mut hints: Vec<String> = refused
        .needed
        .iter()
        .filter_map(|needed| match needed {
            NeededGrant::Module(capability) => module_hint(*capability),
            _ => None,
        })
        .collect();
    // each line from here naming a flag to add sets it
    let mut flagged = !hints.is_empty();
    hints.extend(package_hint(refused));
    hints.extend(package_fs_hint(refused));
    hints.extend(package_net_hint(refused));
    hints.extend(refused.needed.iter().filter_map(|needed| match needed {
        NeededGrant::PackageFs { name, need } if is_npm_name(name) => {
            Some(package_fs_need_hint(name, *need))
        }
        NeededGrant::PackageNet { name, need } if is_npm_name(name) => {
            // the one of a package's that names a flag
            flagged |= *need == NetNeed::Address;
            Some(package_net_need_hint(name, *need))
        }
        _ => None,
    }));
    for needed in &refused.needed {
        match needed {
            NeededGrant::Module(_)
            | NeededGrant::Package { .. }
            | NeededGrant::PackageFs { .. }
            | NeededGrant::PackageNet { .. }
            | NeededGrant::Net(_) => {}
            NeededGrant::Env(name) if hint_name(name) => names.push(name),
            NeededGrant::Env(_) => some_env = true,
            NeededGrant::Run(name) if hint_program(name) => programs.push(name),
            NeededGrant::Run(_) => some_run = true,
            NeededGrant::RunEnv(name) if hint_forward(name) => forwarded.push(name),
            NeededGrant::RunEnv(_) => some_run_env = true,
            NeededGrant::Fs(FsNeed::Read) => read = true,
            NeededGrant::Fs(FsNeed::LinkTarget) => link = true,
            NeededGrant::Fs(FsNeed::Write) => write = true,
            NeededGrant::Fs(FsNeed::OpenDir) => open_dir = true,
            NeededGrant::Fs(FsNeed::Temp) => temp = true,
            NeededGrant::Fs(FsNeed::EntryDirRead) => entry_read = true,
            NeededGrant::Fs(FsNeed::EntryDirWrite) => entry_write = true,
            NeededGrant::Fs(FsNeed::TopLevelEntry) => top_level = true,
            NeededGrant::Fs(FsNeed::TopLevelDotEntry) => top_level_dot = true,
            NeededGrant::RunIn => run_in = true,
            NeededGrant::EntryDirImport => entry_import = true,
        }
    }
    for (flag, listed, some, refused_by) in [
        (ALLOW_ENV, names, some_env, "env"),
        (ALLOW_RUN, programs, some_run, "spawn"),
        (ALLOW_RUN_ENV, forwarded, some_run_env, "spawn"),
    ] {
        if !listed.is_empty() {
            let what = if some { "some of what" } else { "what" };
            // quoted only where a glob's `*` would expand in a shell
            hints.push(format!(
                "hint: add {flag}={} to grant {what} {refused_by} refused",
                shell_quote(&listed.join(","))
            ));
            flagged = true;
        }
    }
    // the entry's own directory by its flag, where the run names it and
    // the flag can list it as one directory
    let named = entry_dir.filter(|dir| !dir.flag.contains(','));
    if named.is_none() {
        read |= entry_read;
        write |= entry_write;
    }
    let named_read = named
        .filter(|_| entry_read)
        .map(|dir| entry_dir_hint(false, dir));
    let named_write = named
        .filter(|_| entry_write)
        .map(|dir| entry_dir_hint(true, dir));
    flagged |= named_read.is_some() || named_write.is_some() || entry_import;
    flagged |= read || write || top_level || temp || run_in;
    hints.extend(named_read);
    if entry_import {
        hints.push(entry_dir_import_hint(named));
    }
    if read {
        hints.push(format!(
            "hint: add {ALLOW_READ} naming the directory to grant what fs refused"
        ));
    }
    if link {
        hints.push(
            "hint: fs refused a symlink leaving its root \
             (an absolute target, or a .. above the root, even one leading back in): \
             keep the link relative within its root, or open its target's directory by its \
             own path with fs.open_dir, under a flag naming it where no root already holds it"
                .to_owned(),
        );
    }
    hints.extend(named_write);
    if write {
        hints.push(format!(
            "hint: add {ALLOW_WRITE} naming the directory to grant what fs refused, \
             then open it with fs.open_dir and write through that handle"
        ));
    }
    if top_level {
        hints.push(
            "hint: a new entry at the project's top level stays read-only in the run's box, so \
             add --allow-write naming a directory already there, open it with fs.open_dir, and \
             write through that handle, or create the entry before the run"
                .to_owned(),
        );
    }
    if top_level_dot {
        hints.push(
            "hint: the run's box keeps the project's top-level dot-entries read-only, there \
             before the run or not, so write this one outside the run"
                .to_owned(),
        );
    }
    if open_dir {
        hints.push(
            "hint: the run grants what fs refused, but a handle keeps the grant it was opened \
             with, as fs.project keeps the project's: open the directory with fs.open_dir and \
             use that handle"
                .to_owned(),
        );
    }
    if temp {
        hints.push(format!("hint: add {ALLOW_TEMP} to grant what fs refused"));
    }
    if run_in {
        hints.push(format!(
            "hint: add {ALLOW_RUN_IN} naming the directory to grant what spawn refused"
        ));
    }
    for needed in &refused.needed {
        if let NeededGrant::Net(need) = needed {
            hints.push(net_hint(*need));
            flagged |= *need != NetNeed::Child;
        }
    }
    if flagged {
        hints.push(GRANT_FLAGS_GO.to_owned());
    }
    hints
}

/// The hint for a refusal in the project's root where it's the entry's own
/// directory, `dir`, with no project's `package.json` at or above it (a
/// type marker's isn't one): the write flag where `write`, else the read
/// flag, naming it as [`entry_dir_flag`](super::entry_dir_flag) does, quoted for a shell
/// ([`shell_quote`]), and its path escaped. A write's says what the flag
/// leaves out in the run's kernel box: the per-entry set, which a new
/// top-level entry isn't in.
fn entry_dir_hint(write: bool, dir: &EntryDir) -> String {
    let (flag, verb, rest) = if write {
        (
            ALLOW_WRITE,
            "writes",
            "; in the run's kernel box a new entry at its top level stays read-only, so write in \
             a directory already there",
        )
    } else {
        (ALLOW_READ, "reads", "")
    };
    format!(
        "hint: {} is in no project: {}. The run {verb} the entry's directory only as a flag \
         grants: add {} to grant what fs refused{rest}",
        escape_controls(&dir.root),
        no_project_reason(dir),
        shell_quote(&format!("{flag}={}", dir.flag))
    )
}

/// Why the entry's directory, `dir`, is in no project: no project's
/// `package.json` at or above the entry, or the walk for one stopped at a
/// world-writable directory, which hides one in it or above it.
fn no_project_reason(dir: &EntryDir) -> String {
    dir.stopped_at.as_deref().map_or_else(
        || {
            "no package.json at or above the entry holds more than \"type\" or \"sideEffects\""
                .to_owned()
        },
        |stopped_at| {
            format!(
                "the search for a package.json at or above the entry stopped at {}, which is \
                 world-writable, so nothing in it or above it is read. When the project's \
                 package.json is in it or above it, remove that directory's other-write bit \
                 (chmod o-w)",
                escape_controls(stopped_at)
            )
        },
    )
}

/// The hint for a module the loader refused, or a `package.json` it didn't
/// read, past the import graph an entry in no project's run read before it
/// started, or a JS module there whose imports tsv couldn't read: the read
/// flag naming its directory, `dir`, as [`entry_dir_hint`] names it, or,
/// where the run can't name it, the fixed line.
fn entry_dir_import_hint(dir: Option<&EntryDir>) -> String {
    dir.map_or_else(
        || {
            format!(
                "hint: add {ALLOW_READ} naming the entry's directory to load its modules from \
                 disk"
            )
        },
        |dir| {
            format!(
                "hint: {} is in no project: {}. The run loads only the import graph it read \
                 before it started: add {} to load from disk in the entry's directory",
                escape_controls(&dir.root),
                no_project_reason(dir),
                shell_quote(&format!("{ALLOW_READ}={}", dir.flag))
            )
        },
    )
}

/// The hint for `global`, which the run's uncaught error says was free:
/// what of Gro's stands for it, from the builtin table, so it follows the
/// table as host modules land. `src/docs/run.md` §A hint for another
/// runtime's global states the set.
pub(super) fn free_global_hint(global: FreeGlobal) -> String {
    let what = match global {
        FreeGlobal::Process => {
            let built: Vec<String> = SPLIT_MODULES
                .iter()
                .filter(|split| split.stem == "@fuzdev/gro/process")
                .flat_map(|split| split.modules.iter())
                .filter(|module| find_builtin(module).is_some())
                .map(|module| format!("'{module}'"))
                .collect();
            format!(
                "Gro's process modules are imports, and {BINARY_NAME} has {}",
                prose_list(&built, Conjunction::And)
            )
        }
        FreeGlobal::Deno | FreeGlobal::Bun => "a run reaches the system through Gro's host \
             modules, each an import, like '@fuzdev/gro/fs.ts', '@fuzdev/gro/spawn.ts', and \
             '@fuzdev/gro/env.ts'"
            .to_owned(),
        FreeGlobal::Require => "it loads ES modules only, so use import or import()".to_owned(),
        FreeGlobal::Dirname => "use import.meta.dirname".to_owned(),
        FreeGlobal::Filename => "use import.meta.filename".to_owned(),
        FreeGlobal::Global => "use globalThis".to_owned(),
        FreeGlobal::Buffer => {
            "use Uint8Array, with TextEncoder and TextDecoder for text".to_owned()
        }
        FreeGlobal::Fetch => {
            "the network is an import, net.fetch from '@fuzdev/gro/net.ts'".to_owned()
        }
    };
    format!(
        "hint: {BINARY_NAME} has no global '{}': {what}",
        global.name()
    )
}

/// The hint naming the flag that grants a builtin module needing
/// `capability`, which the project imported and the run's grants lack:
/// `--allow-env` for `env`, `--allow-net` for `net`, `--allow-run` or
/// `--allow-run-in` for `spawn`,
/// naming no name, since the import says none; none for the rows `gro
/// run` grants the project whatever its flags.
fn module_hint(capability: Capability) -> Option<String> {
    let flags = match capability {
        Capability::Env => format!("{ALLOW_ENV} naming each variable the run reads"),
        Capability::Spawn => format!(
            "{ALLOW_RUN} naming each program the run starts, \
             or {ALLOW_RUN_IN} naming a directory holding them,"
        ),
        Capability::Net => format!("{ALLOW_NET} naming each host the run reaches"),
        Capability::Args
        | Capability::Exit
        | Capability::Stdin
        | Capability::Stdout
        | Capability::Stderr
        | Capability::Fs => return None,
    };
    let specifier = BUILTINS
        .iter()
        .find(|builtin| builtin.grant == Some(capability))?
        .specifier;
    Some(format!(
        "hint: add {flags} to grant the import of '{specifier}'"
    ))
}

/// The hint for what `net` refused for want of `need`. It names no host, since the
/// program or a server chose it.
fn net_hint(need: NetNeed) -> String {
    match need {
        NetNeed::Host => {
            format!("hint: add {ALLOW_NET} naming the host to grant what net refused")
        }
        NetNeed::Every => format!(
            "hint: only a run granted '*' narrows to '*': add {ALLOW_NET}='*' to grant what net \
             refused, or narrow to the hosts the run is granted"
        ),
        NetNeed::Named => format!(
            "hint: '*' grants only hosts at public addresses: add {ALLOW_NET} naming the host \
             itself to grant what net refused"
        ),
        NetNeed::Address => format!(
            "hint: no grant of that name reaches an address that isn't public: fetch the address \
             itself, under {ALLOW_NET} naming it"
        ),
        NetNeed::Redirect => format!(
            "hint: a redirect led to a host the run isn't granted: add {ALLOW_NET} naming it to \
             follow it"
        ),
        NetNeed::Child => "hint: localhost here is the machine's: reach a server the run started \
                           through its child's net, like child.net.fetch"
            .to_owned(),
    }
}

/// The hint naming what the policy file could accept for the packages that
/// imported what needs it, if any did, but for `fs` and `net`, whose entries are
/// objects, not `true`, each with its own line ([`package_fs_hint`],
/// [`package_net_hint`]).
fn package_hint(refused: &Refusals) -> Option<String> {
    let (paths, what) = package_paths(refused, |capability| {
        !matches!(capability, Capability::Fs | Capability::Net)
    })?;
    let paths = prose_list(&paths, Conjunction::And);
    Some(format!(
        "hint: set {paths} to true in the project's {POLICY_FILE} to grant {what} packages imported"
    ))
}

/// The hint naming the packages whose import of `fs` the policy file could
/// let through by accepting them `fs`.
fn package_fs_hint(refused: &Refusals) -> Option<String> {
    let (paths, what) = package_paths(refused, |capability| capability == Capability::Fs)?;
    let paths = prose_list(&paths, Conjunction::And);
    Some(format!(
        "hint: add {paths}, naming the directories each reads and writes, in the project's \
         {POLICY_FILE} to grant {what} packages imported"
    ))
}

/// The hint naming the packages whose import of `net` the policy file could
/// let through by accepting them `net`.
fn package_net_hint(refused: &Refusals) -> Option<String> {
    let (paths, what) = package_paths(refused, |capability| capability == Capability::Net)?;
    let each = if paths.len() == 1 { "it" } else { "each" };
    Some(format!(
        "hint: add {}, naming the hosts {each} reaches, in the project's {POLICY_FILE} to grant \
         {what} packages imported",
        prose_list(&paths, Conjunction::And)
    ))
}

/// What packages imported that needs a capability `wanted` takes, as a hint
/// names it: each package's kind of grant by its JSON path in the policy
/// file, of a package whose name [`is_npm_name`] takes, beside `what`, or
/// `some of what` when it can't show each. None when it can show none.
fn package_paths(
    refused: &Refusals,
    wanted: impl Fn(Capability) -> bool,
) -> Option<(Vec<String>, &'static str)> {
    let mut some = refused.more_names.contains(&NameKind::Package);
    let mut paths = Vec::new();
    for needed in &refused.needed {
        let NeededGrant::Package { name, capability } = needed else {
            continue;
        };
        if !wanted(*capability) {
            continue;
        }
        if is_npm_name(name) {
            paths.push(format!("{}.{capability}", package_path(name)));
        } else {
            some = true;
        }
    }
    let what = if some { "some of what" } else { "what" };
    (!paths.is_empty()).then_some((paths, what))
}

/// The hint for what `fs` refused the package `name`, one [`is_npm_name`]
/// takes, for want of `need`: the JSON path in the policy file that would
/// accept it, never a directory, or the handle that does it already.
fn package_fs_need_hint(name: &str, need: FsNeed) -> String {
    let path = package_path(name);
    let refused = format!("what fs refused package '{name}'");
    match need {
        FsNeed::Read | FsNeed::EntryDirRead => format!(
            "hint: add the directory to {path}.fs.read in the project's {POLICY_FILE} to grant \
             {refused}"
        ),
        FsNeed::Write
        | FsNeed::EntryDirWrite
        | FsNeed::TopLevelEntry
        | FsNeed::TopLevelDotEntry => format!(
            "hint: add the directory to {path}.fs.write, at or beneath one {path}.fs.read \
             names, in the project's {POLICY_FILE} to grant {refused}"
        ),
        FsNeed::Temp => format!(
            "hint: set {path}.fs.temp to true in the project's {POLICY_FILE} to grant {refused}"
        ),
        FsNeed::OpenDir => format!(
            "hint: {refused} is granted it: open the directory with fs.open_dir and use that \
             handle"
        ),
        FsNeed::LinkTarget => format!(
            "hint: fs refused package '{name}' a symlink leaving a directory {POLICY_FILE} \
             accepts it: accept the target's directory in the project by its own path and open \
             it there with fs.open_dir, or keep the link within the directory"
        ),
    }
}

/// The hint for what `net` refused the package `name`, one [`is_npm_name`]
/// takes, for want of `need` in its entry: the JSON path in the policy file that
/// would accept it, never the host, since the package or a server chose it.
fn package_net_need_hint(name: &str, need: NetNeed) -> String {
    let hosts = format!("{}.net.hosts", package_path(name));
    let file = format!("in the project's {POLICY_FILE}");
    let refused = format!("to grant what net refused package '{name}'");
    match need {
        // a child's is the project's, never a package's
        NetNeed::Host | NetNeed::Child => {
            format!("hint: add the host to {hosts} {file} {refused}")
        }
        NetNeed::Every => format!(
            "hint: only a package accepted '*' narrows to '*': add '*' to {hosts} {file} \
             {refused}, or narrow to the hosts it's accepted"
        ),
        NetNeed::Named => format!(
            "hint: '*' accepts only hosts at public addresses: add the host itself to {hosts} \
             {file} {refused}"
        ),
        NetNeed::Address => format!(
            "hint: no grant of that name reaches an address that isn't public: have package \
             '{name}' fetch the address itself, and name it both in {hosts} {file} and in \
             {ALLOW_NET}"
        ),
        NetNeed::Redirect => format!(
            "hint: a redirect led to a host package '{name}' isn't accepted: add it to {hosts} \
             {file} to follow it"
        ),
    }
}

/// Whether the hint names `name`: ASCII letters, digits, and `_` only,
/// which every shell passes as printed, since the program chose the name
/// and pasting the hint mustn't run anything.
fn hint_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether the `--allow-run-env=` hint names `pattern`, a variable or a
/// glob a program's `pass_env` gave: a [`hint_name`], or a namespace's
/// glob, a [`hint_name`] holding a letter or a digit and ending in `_`,
/// then its `*` (`CARGO_*`, `A__*`), which the hint quotes for a shell. A
/// glob of any other prefix (`A*`, `CARGO*`, `_*`) isn't named, since the
/// program chose it and pasting it would grant names past one namespace
/// (`A*` holds `AWS_SECRET_ACCESS_KEY`), nor is one over cargo's registry
/// tokens ([`covers_registry_token`]).
fn hint_forward(pattern: &str) -> bool {
    pattern.strip_suffix('*').map_or_else(
        || hint_name(pattern),
        |prefix| {
            prefix.ends_with('_')
                && hint_name(prefix)
                && prefix.bytes().any(|b| b.is_ascii_alphanumeric())
                && !covers_registry_token(prefix)
        },
    )
}

/// Whether the glob of `prefix` covers a registry token of cargo's:
/// `CARGO_REGISTRY_TOKEN`, or a named registry's
/// `CARGO_REGISTRIES_<name>_TOKEN`. A cargo given it passes it to every
/// build script it runs, and the variables that say where cargo's files are
/// need no flag, so the hint never offers it.
fn covers_registry_token(prefix: &str) -> bool {
    const NAMED: &str = "CARGO_REGISTRIES_";
    "CARGO_REGISTRY_TOKEN".starts_with(prefix)
        || NAMED.starts_with(prefix)
        || prefix.starts_with(NAMED)
}

/// Whether the hint names the program `name`: a plain name, of ASCII
/// letters, digits, `.`, `_`, `+`, and `-`, starting with a letter or a
/// digit, so a shell passes it as printed, it's never taken for a flag,
/// and it's never `.` or `..`; a name holding `/` is a path, which the
/// hint leaves to its reader.
fn hint_program(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}
