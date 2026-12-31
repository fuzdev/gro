//! The prose of what the box says once the run is going: each rule of the
//! box as its messages read it (`WallRule`), the cause a refused write
//! gains ([`denied_write_cause`]), and the note a run that failed after a
//! tool did ends with ([`walls_note`]), each text built from the rules the
//! box installed; and the line an interrupted run prints in the walls
//! note's place ([`interrupted_note`]).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gro_runtime::DeniedWriteCause;
use gro_runtime::confine::mounts::RunMounts;
use gro_runtime::confine::plan::{BoxPlan, DirFlag, RuleSource};
use gro_runtime::confine::run::{RunConfined, RunNetwork};
use gro_runtime::policy::POLICY_FILE;
use gro_runtime::prose::{Conjunction, prose_list};

use super::{FrontEnd, RunStart};
use crate::print::escape_controls;

/// A rule of the run's box as its messages read it: its path, why it's
/// there, and whether it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WallRule {
    /// Its absolute path when it opened.
    pub(super) path: PathBuf,
    /// Why it's there.
    pub(super) source: RuleSource,
    /// Whether it grants writing.
    pub(super) writes: bool,
}

/// `confined`'s rules, as its messages read them.
pub(super) fn wall_rules(confined: &RunConfined) -> Vec<WallRule> {
    confined
        .rules()
        .iter()
        .map(|rule| WallRule {
            path: rule.path().to_owned(),
            source: rule.source(),
            writes: rule.rights().writes(),
        })
        .collect()
}

/// `path` as a message names it: beneath `root` where it's there, else
/// whole, escaped.
fn shown(root: &Path, path: &Path) -> String {
    let shown = path.strip_prefix(root).unwrap_or(path);
    escape_controls(&shown.to_string_lossy()).into_owned()
}

/// The top-level entries the box writes, summarized.
const ENTRIES: &str = "the top-level entries the project had as it started (but .git, \
                       node_modules, the dot-entries, symlinks, hard-linked files, \
                       gro.policy.json)";

/// Where `rules`, a box's for the project at `root`, let gro's own code
/// write, through the fs host module, as a clause: `write only to <a>, <b>,
/// and <c>`, or `write nothing`. The top-level entries the box writes are
/// summarized, counted only when gro's code writes the root, `writes_root`;
/// the tool and flag directories are named, then the run's private
/// directory; what the box grants programs alone is left out.
fn writes_clause(root: &Path, rules: &[WallRule], writes_root: bool) -> String {
    let writing = || rules.iter().filter(|rule| rule.writes);
    let mut named = Vec::new();
    if writes_root && writing().any(|rule| rule.source == RuleSource::Entry) {
        named.push(ENTRIES.to_owned());
    }
    named.extend(
        writing()
            .filter(|rule| matches!(rule.source, RuleSource::ToolDir(_) | RuleSource::Flag(_)))
            .map(|rule| shown(root, &rule.path)),
    );
    if writing().any(|rule| rule.source == RuleSource::PrivateTemp) {
        named.push("a temporary directory of the run's".to_owned());
    }
    if named.is_empty() {
        "write nothing".to_owned()
    } else {
        format!("write only to {}", prose_list(&named, Conjunction::And))
    }
}

/// Where `rules`, a box's for the project at `root`, let the tools write,
/// each in a box of its own, as a clause: a temporary directory of each
/// one's own, then each program's own directories, by `plan`'s write sets
/// (`BoxPlan::writes_by_name`): the tool directories its table entry names
/// that the box made, the top-level entries summarized for one whose
/// `--allow-run-write=` names the root, and what that flag names for it.
/// A program of the grants table is named as the table names it, one only
/// `--allow-run-write=` names as the flag first names it, and a program
/// that writes nothing of the project is left out. What `--allow-write=`
/// names is left out, as no tool writes it.
fn tools_writes_clause(root: &Path, rules: &[WallRule], plan: &BoxPlan) -> String {
    let writing = || rules.iter().filter(|rule| rule.writes);
    let mut own: Vec<(String, Vec<String>)> = Vec::new();
    for (program, writes) in plan.writes_by_name() {
        let named = plan.tools().get(&program).map_or_else(
            || {
                writes
                    .run_write
                    .and_then(|index| plan.run_write(index))
                    .and_then(|grant| grant.dirs.first())
                    .map(|dir| dir.named.clone())
            },
            |tool| Some(tool.name.clone()),
        );
        let Some(named) = named else {
            continue;
        };
        let mut dirs: Vec<String> = writing()
            .filter(|rule| {
                matches!(rule.source, RuleSource::ToolDir(dir) if writes.tool_dirs.contains(dir))
            })
            .map(|rule| shown(root, &rule.path))
            .collect();
        if writes.root && writing().any(|rule| rule.source == RuleSource::Entry) {
            dirs.push(ENTRIES.to_owned());
        }
        if let Some(index) = writes.run_write {
            dirs.extend(
                writing()
                    .filter(|rule| rule.source == RuleSource::RunWrite(index))
                    .map(|rule| shown(root, &rule.path)),
            );
        }
        // a directory the flag names that's also one of its tool directories
        // is named once
        let mut seen = BTreeSet::new();
        dirs.retain(|dir| seen.insert(dir.clone()));
        if !dirs.is_empty() {
            own.push((escape_controls(&named).into_owned(), dirs));
        }
    }
    own.sort();
    let temp = writing().any(|rule| rule.source == RuleSource::PrivateTemp);
    let own = (!own.is_empty()).then(|| {
        let each: Vec<String> = own
            .iter()
            .map(|(name, dirs)| format!("{name}: {}", dirs.join(", ")))
            .collect();
        format!("their own directories ({})", each.join("; "))
    });
    match (temp, own) {
        (true, Some(own)) => {
            format!("write only to a temporary directory of their own and to {own}")
        }
        (true, None) => "write only to a temporary directory of their own".to_owned(),
        (false, Some(own)) => format!("write only to {own}"),
        (false, None) => "write nothing".to_owned(),
    }
}

/// What stays read-only to gro's own code in the project at `root` under
/// `rules`, though a run's grants may write it, as a clause: `.git` but
/// where a write rule of the realm's covers it, `node_modules` (but its
/// tool directories, where any is there) but where such a rule covers it,
/// the other dot-entries (than those named writable), the policy file where
/// `policy` says the box left it out of the entries gro's own code writes,
/// and a new top-level entry. A rule `--allow-run-write=` makes is a
/// program's, never the realm's, so it covers nothing here.
fn read_only_clause(root: &Path, rules: &[WallRule], policy: bool) -> String {
    // a write rule covering `path`: on it or on a directory holding it
    let covered = |path: &Path| {
        rules
            .iter()
            .filter(|rule| {
                rule.writes
                    && !matches!(
                        rule.source,
                        RuleSource::ToolDir(_) | RuleSource::RunWrite(_)
                    )
            })
            .any(|rule| path.starts_with(&rule.path))
    };
    let node_modules: Vec<PathBuf> = std::iter::once(root.join("node_modules"))
        .chain(
            rules
                .iter()
                .filter(|rule| rule.source == RuleSource::NodeModules && !rule.writes)
                .map(|rule| rule.path.clone()),
        )
        .collect();
    let mut kept = Vec::new();
    if !covered(&root.join(".git")) {
        kept.push(".git".to_owned());
    }
    if !node_modules.iter().any(|path| covered(path)) {
        let tools = rules
            .iter()
            .any(|rule| matches!(rule.source, RuleSource::ToolDir(dir) if dir.in_node_modules()));
        kept.push(if tools {
            "node_modules but its tool directories".to_owned()
        } else {
            "node_modules".to_owned()
        });
    }
    kept.push("the other dot-entries".to_owned());
    if policy {
        kept.push(POLICY_FILE.to_owned());
    }
    kept.push("a new top-level entry".to_owned());
    format!("{} stay read-only", prose_list(&kept, Conjunction::And))
}

/// What a write through the fs host module that the kernel refuses gains,
/// in `run`, boxed by `rules` ([`gro_runtime::DeniedWriteCause`]), whose
/// own code writes the project's root when `writes_root` says so, its box
/// leaving the project's policy file out of those entries when
/// `policy_skipped` does: where the box lets gro's own code write and what
/// stays read-only, added only to the refusal of a path no write rule
/// holds, and those rules' paths, every rule that writes among them, a
/// program's too, since the kernel lets the run write beneath each.
///
/// Kind: a review signal; the box is the wall.
pub(super) fn denied_write_cause(
    run: &RunStart,
    rules: &[WallRule],
    writes_root: bool,
    policy_skipped: bool,
) -> DeniedWriteCause {
    let cause = format!(
        "the run's kernel box lets {} {}; {}",
        run.named(),
        writes_clause(&run.root, rules, writes_root),
        read_only_clause(&run.root, rules, writes_root && policy_skipped)
    );
    let writable = rules
        .iter()
        .filter(|rule| rule.writes)
        .map(|rule| rule.path.clone())
        .collect();
    DeniedWriteCause { cause, writable }
}

/// The note a run boxed by `rules`, in `network` and `mounts`, prints when it
/// failed and a tool it started ended other than by exiting 0, by no signal
/// of the run's, which may be a wall the tool met or only its own failure, so
/// the note says it may not be the cause: an exit code is the tool's own, and
/// a tool that exits nonzero by design (`git diff --quiet`, `grep` finding
/// nothing) ends as one at a wall does. Then what each tool's box, nested
/// in the run's, lets it reach and write, each program's own directories
/// by `plan`'s write sets, and which flag widens what, naming the programs
/// the command may start, and leaving `--allow-run-write=` out where it
/// may start none by a name.
///
/// Kind: a review signal the run's code can print as well, and set off by
/// starting a program that fails.
pub(super) fn walls_note(
    run: &RunStart,
    rules: &[WallRule],
    plan: &BoxPlan,
    network: &RunNetwork,
    mounts: RunMounts,
) -> String {
    // in the run's own namespace a socket is made and finds no route, and
    // a host name finds no resolver, which a tool's lookup reports first;
    // in the host's, the denylist refuses the socket itself, with `EPERM`,
    // which a lookup reports as no resolver too
    let (network, unreachable) = match network {
        RunNetwork::Namespace | RunNetwork::Priced => (
            "reach no network but the run's own loopback",
            ", or finds no network (ENETUNREACH, or EAI_AGAIN for a host name)",
        ),
        RunNetwork::InetRefused { .. } | RunNetwork::Host => (
            "reach no network",
            ", or finds no network (EAI_AGAIN for a host name)",
        ),
    };
    // a read-only mount answers a write before Landlock does
    let errors = match mounts {
        RunMounts::ReadOnly => {
            "EROFS (\"Read-only file system\") for a write anywhere else (ENOENT from Node's \
             recursive mkdir), or with EACCES, EXDEV, EPERM, or ENOSYS"
        }
        RunMounts::Host => "EACCES, EXDEV, EPERM, or ENOSYS",
    };
    let names: Vec<String> = run
        .may_start
        .iter()
        .map(|name| escape_controls(name).into_owned())
        .collect();
    // a program found beneath an exec root has no name the flag takes, so
    // a run that may start no other names none
    let run_write = if names.is_empty() {
        String::new()
    } else {
        format!(
            "--allow-run-write=<program>:<dirs> lets one of them ({}) write more, ",
            prose_list(&names, Conjunction::Or)
        )
    };
    let (tools, tool, writer, reacher) = match run.front {
        FrontEnd::Command(_) => ("tools", "tool", "Gro's own code writes", "it reaches"),
        FrontEnd::File(_) => (
            "programs",
            "program",
            "the run's modules write",
            "they reach",
        ),
    };
    format!(
        "note: a {tool} the run started ended other than by exiting 0, which may be its own \
         failure and not a wall; {}'s {tools} each ran in a kernel box of their own inside the \
         run's, which lets them {network}, {}, and {}: a {tool} that hits a wall fails with \
         {errors}{unreachable}; {run_write}--allow-read=, --allow-run=, \
         and --allow-run-in= widen every box, --allow-write= widens only what {writer}, and \
         --allow-net= only what {reacher}",
        run.named(),
        tools_writes_clause(&run.root, rules, plan),
        tools_runs_clause(rules, plan)
    )
}

/// What the programs of a run boxed by `rules` may execute, as a clause:
/// the system's programs and the run's pinned ones always, then what
/// `node_modules` (or a linked package), their temporary directories, and
/// the directories `--allow-run-in=` names hold, each where a rule is, and
/// in parentheses what one program executes that no other does: rustup's
/// toolchains, and what it writes ([`own_runs`]).
fn tools_runs_clause(rules: &[WallRule], plan: &BoxPlan) -> String {
    let own = own_runs(rules, plan);
    let has = |wanted: fn(&RuleSource) -> bool| rules.iter().any(|rule| wanted(&rule.source));
    let mut holding = Vec::new();
    let mut plural = false;
    if has(|source| matches!(source, RuleSource::NodeModules | RuleSource::Linked)) {
        holding.push("node_modules");
    }
    if has(|source| *source == RuleSource::PrivateTemp) {
        holding.push("their temporary directory");
    }
    if has(|source| *source == RuleSource::Flag(DirFlag::RunIn)) {
        holding.push("the directories --allow-run-in= names");
        plural = true;
    }
    if holding.is_empty() {
        return format!("run only the system's programs and the programs the run grants{own}");
    }
    let verb = if plural || holding.len() > 1 {
        "hold"
    } else {
        "holds"
    };
    format!(
        "run only the system's programs, the programs the run grants, and what {} {verb}{own}",
        prose_list(&holding, Conjunction::And)
    )
}

/// What each program's box executes that no other's does, by `plan`'s
/// needs, as a parenthesis after a space: rustup's toolchains, where
/// `rules` holds them, for a rustup proxy, and what `--allow-run-write=`
/// lets it write for one that executes that, as cargo does. Nothing where no
/// program has any.
fn own_runs(rules: &[WallRule], plan: &BoxPlan) -> String {
    let needs = plan.needs();
    let toolchains = rules
        .iter()
        .any(|rule| rule.source == RuleSource::RustupToolchains);
    let each: Vec<String> = needs
        .programs
        .keys()
        .filter_map(|name| {
            let writes = plan.run_writes().iter().any(|grant| grant.program == *name);
            let mut runs = Vec::new();
            if toolchains && needs.executes_toolchains(name) {
                runs.push("rustup's toolchains");
            }
            if writes && needs.executes_writes(name) {
                runs.push("what it writes");
            }
            (!runs.is_empty()).then(|| {
                format!(
                    "{} runs {} too",
                    escape_controls(name),
                    prose_list(&runs, Conjunction::And)
                )
            })
        })
        .collect();
    if each.is_empty() {
        String::new()
    } else {
        format!(" ({})", each.join("; "))
    }
}

/// The line `run` prints when it's interrupted while a tool it started
/// runs, in [`walls_note`]'s place: when a `SIGINT`, `SIGTERM`, or `SIGHUP`
/// ends it with a tool alive (`gro_sys::signal::note_on_signal`), or when
/// a tool ended by one or exited with its code, as a watch mode that reads
/// the terminal raw does when it takes Ctrl-C itself
/// (`gro_runtime::ChildFailure::Interrupted`). One short line, since that
/// is how a watch mode is quit, whole on its own and true in either network
/// the box takes: the walls a tool most often waits on rather than fails
/// at, the network, which no box reaches past the run's own loopback, and a
/// directory no box reads, with the flag that opens one, which takes the
/// same form on both front ends. It names no path the run chose.
///
/// Kind: a review signal; the box is the wall, and the note says a wall
/// may be why a tool seemed stuck, never that it was.
pub(super) fn interrupted_note(run: &RunStart) -> String {
    let tool = match run.front {
        FrontEnd::Command(_) => "tool",
        FrontEnd::File(_) => "program",
    };
    format!(
        "note: interrupted; a boxed {tool} that looked stuck may have been waiting on the \
         network or an unreadable directory (--allow-read=)"
    )
}
