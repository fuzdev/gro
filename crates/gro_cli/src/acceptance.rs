//! The texts of machine acceptance (`gro_runtime::confine::acceptance`):
//! the refusal of a run whose box would read a directory outside the
//! project that this machine hasn't accepted for it, and of one whose box
//! would let it write the acceptance store, and each root's line, which
//! names how the project reaches it.
//!
//! Kind: review signals, naming what the check refused; the check is the
//! boundary. Every path is escaped ([`escape_controls`]).

use std::path::Path;

use gro_runtime::BINARY_NAME;
use gro_runtime::confine::acceptance::{AcceptanceRefusal, LinkedAs, OutsideRoot};
use gro_runtime::confine::plan::DirFlag;

use crate::cli::POLICY;
use crate::print::escape_controls;
use crate::start::RuleHolder;

/// What the refusals say the box reads of each root.
const READ_WHOLE: &str = "whole, .env* and .git included";

/// `root`'s line, indented, for the project at `project`: its real path,
/// then how the project reaches it, `(linked as node_modules/<name>)` for
/// an entry in the project's own `node_modules`, `(linked from <entry>)`
/// for one in a linked root's, and `(where node_modules leads)`.
pub fn root_line(root: &OutsideRoot, project: &Path) -> String {
    let real = escape_controls(&root.real.to_string_lossy()).into_owned();
    let how = match &root.linked {
        LinkedAs::NodeModules => "where node_modules leads".to_owned(),
        LinkedAs::Entry(entry) => entry.strip_prefix(project).map_or_else(
            |_| format!("linked from {}", escape_controls(&entry.to_string_lossy())),
            |within| format!("linked as {}", escape_controls(&within.to_string_lossy())),
        ),
    };
    format!("  {real} ({how})")
}

/// The lines of `roots`, each [`root_line`], for the project at `project`.
fn root_lines(roots: &[OutsideRoot], project: &Path) -> String {
    roots
        .iter()
        .map(|root| root_line(root, project))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The command that accepts, as the refusal names it.
pub fn accept_command() -> String {
    format!("{BINARY_NAME} {POLICY} accept")
}

/// [`AcceptanceRefusal`]'s message, for the project at `project`.
pub fn acceptance_message(refusal: &AcceptanceRefusal, project: &Path) -> String {
    let start = format!("the kernel box would read directories outside the project, {READ_WHOLE}");
    let refuses = format!("so {BINARY_NAME} refuses the run");
    match refusal {
        AcceptanceRefusal::Unaccepted { roots } => format!(
            "{start}, that this machine hasn't accepted for it, {refuses}:\n{}\nhint: accepting \
             them is for whoever owns this machine, with `{}` in {}",
            root_lines(roots, project),
            accept_command(),
            escape_controls(&project.to_string_lossy())
        ),
        AcceptanceRefusal::HoldsHome { root, home } => format!(
            "the kernel box would read a directory outside the project, {READ_WHOLE}, that holds \
             the home directory, {}, which this machine never accepts for a project, {refuses}:\n{}",
            escape_controls(&home.to_string_lossy()),
            root_line(root, project)
        ),
        AcceptanceRefusal::NoStore { roots } => format!(
            "{start}, and this machine has no acceptance store to accept them in, since neither \
             XDG_STATE_HOME nor HOME is an absolute path, {refuses}:\n{}",
            root_lines(roots, project)
        ),
        AcceptanceRefusal::Key { root, error, roots } => format!(
            "{start}, and this machine accepts them for a project by its directory's file handle, \
             which can't be read for {}: {}, {refuses}:\n{}",
            escape_controls(&root.to_string_lossy()),
            escape_controls(&error.to_string()),
            root_lines(roots, project)
        ),
        AcceptanceRefusal::Store { error, roots } => format!(
            "{start}, and this machine's acceptance store can't be read to check them, {refuses}: \
             {}: {}\n{}",
            escape_controls(&error.path.to_string_lossy()),
            escape_controls(&error.fault.to_string()),
            root_lines(roots, project)
        ),
    }
}

/// The refusal of a run whose box has a rule on `rule` that writes and
/// that `holds` the acceptance store's directory `store` (or lies in it),
/// put there by `holder`, with the fix: narrowing the flag, or moving the
/// store.
pub fn store_held_message(store: &Path, rule: &Path, holder: &RuleHolder, holds: bool) -> String {
    let store = escape_controls(&store.to_string_lossy()).into_owned();
    let rule = escape_controls(&rule.to_string_lossy()).into_owned();
    let relation = if holds { "holds it" } else { "lies in it" };
    let start = format!("this machine's acceptance store is in {store}");
    let writes = "could write what this machine accepts for every project";
    match holder {
        RuleHolder::Flag(flag) => {
            let flag = DirFlag::spelled(*flag);
            format!(
                "{start}, and {flag}={rule} {relation}, so the run {writes}: narrow {flag} to a \
                 directory that neither holds nor lies in {store}"
            )
        }
        RuleHolder::RunWrite { program } => {
            let program = escape_controls(program);
            format!(
                "{start}, and --allow-run-write={program}:{rule} {relation}, so {program} {writes}: \
                 narrow {program}'s directories to ones that neither hold nor lie in {store}"
            )
        }
        RuleHolder::Rule => format!(
            "{start}, and the box's rule on {rule}, which the run writes, {relation}, so the run \
             {writes}: point XDG_STATE_HOME elsewhere"
        ),
    }
}

/// The refusal of a run whose box reads `root`, which holds the acceptance
/// store's directory `store`.
pub fn store_in_root_message(store: &Path, root: &Path) -> String {
    format!(
        "this machine's acceptance store is in {}, which lies in {}, a directory the kernel box \
         reads, so the files there would decide what this machine accepts: point \
         XDG_STATE_HOME outside it",
        escape_controls(&store.to_string_lossy()),
        escape_controls(&root.to_string_lossy())
    )
}
