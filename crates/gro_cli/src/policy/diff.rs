//! Rendering the diff: the file's sections, the packages that need
//! acceptance with their chains, and the refusals of each entry's graph as a
//! tree of the modules on the way to them.

use std::fmt::Write as _;
use std::path::Path;

use gro_runtime::policy::inference::diff::{NeedsAcceptance, PolicyDiff};
use gro_runtime::policy::inference::{
    Chain, EntryKind, EntryRefusal, Holder, Hop, Inference, InferredEntry, Link, Need, Needs,
    RefusalWhy, RunEntries, json_quoted, resolve_reason, unbuilt_name,
};
use gro_runtime::policy::listing::Unnamed;
use gro_runtime::policy::{POLICY_FILE, Unnameable, is_acceptable};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::GRO_PACKAGE;

use super::{count, push_listed, shown_path, unnameable_reason};
use crate::print::escape_controls;

/// What the diff prints, each line ending in a newline: `file` is whether
/// the project has a policy file, and `entries` what gro runs, which
/// `inference` walked and `policy_diff` sorts against the file.
pub fn render_diff(
    file: bool,
    entries: &RunEntries,
    inference: &Inference,
    policy_diff: &PolicyDiff,
    root: &Path,
) -> String {
    let mut out = String::new();
    if !file {
        out.push_str(
            "gro.policy.json doesn't exist here, so the project accepts no package and lists no \
             task\n",
        );
    }
    let tasks = entries.count(EntryKind::ListedTask);
    let mut runs = Vec::new();
    if entries.count(EntryKind::Config) > 0 {
        runs.push("gro.config.ts".to_owned());
    }
    let genfiles = entries.count(EntryKind::Genfile);
    if genfiles > 0 {
        runs.push(count(genfiles, "genfile"));
    }
    if tasks > 0 {
        runs.push(count(tasks, "listed task"));
    }
    if runs.is_empty() {
        out.push_str(
            "gro runs none of the project's own modules here, with no gro.config.ts, no genfile \
             under src, and no listed task\n",
        );
    } else {
        let _ = writeln!(out, "gro runs {} here", prose_list(&runs, Conjunction::And));
    }
    if !inference.project.is_empty() {
        let _ = writeln!(
            out,
            "the project's own modules reach {}",
            prose_list(&need_names(&inference.project), Conjunction::And)
        );
    }
    push_file_sections(&mut out, policy_diff, root);
    let fails = inference.entries.iter().any(InferredEntry::fails);
    if fails {
        out.push_str("fails on gro:\n");
        push_refusals(&mut out, inference, true, root);
    }
    if !entries.entries.is_empty() && policy_diff.matches() && !fails {
        if file {
            let tasks = if tasks > 0 {
                ", and each listed task loads on gro"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "gro.policy.json matches what gro runs here, accepting what the packages reached \
                 need and nothing more{tasks}"
            );
        } else {
            out.push_str("no package gro runs here needs a grant\n");
        }
    }
    let refused_if_run = inference
        .entries
        .iter()
        .any(|entry| entry.refused.iter().any(|refusal| !refusal.fatal));
    if refused_if_run {
        out.push_str("refused if its import() runs:\n");
        push_refusals(&mut out, inference, false, root);
    }
    if inference
        .entries
        .iter()
        .any(|entry| !entry.computed.is_empty())
    {
        out.push_str("an import() of a computed name, unknown to this diff:\n");
        for entry in &inference.entries {
            if entry.computed.is_empty() {
                continue;
            }
            let holders: Vec<String> = entry
                .computed
                .iter()
                .map(|holder| match holder {
                    Holder::Project => "the project".to_owned(),
                    Holder::Package(name) => escape_controls(name).into_owned(),
                })
                .collect();
            let _ = writeln!(
                out,
                "  {}, in {}",
                escape_controls(&entry.shown),
                prose_list(&holders, Conjunction::And)
            );
        }
    }
    out
}

/// Pushes the sections of `policy_diff` that are the file's: what needs
/// acceptance, what needs what no edit to the file accepts, and what it
/// accepts that nothing gro runs imports, with the tasks it lists that are
/// gone, each under its header, and none that's empty.
pub(super) fn push_file_sections(out: &mut String, policy_diff: &PolicyDiff, root: &Path) {
    if !policy_diff.needs_acceptance.is_empty() {
        out.push_str(NEEDS_ACCEPTANCE);
        for package in &policy_diff.needs_acceptance {
            push_needs_acceptance(out, package, root);
        }
    }
    if !policy_diff.cannot_accept.is_empty() {
        let _ = writeln!(out, "needs what {POLICY_FILE} can't accept:");
        for package in &policy_diff.cannot_accept {
            push_needs_acceptance(out, package, root);
        }
    }
    if !policy_diff.unreached.is_empty() || !policy_diff.gone_tasks.is_empty() {
        out.push_str("accepted, imported by nothing gro runs:\n");
        for (listed, why) in &policy_diff.unreached {
            let why = match why {
                Unnamed::Read => String::new(),
                Unnamed::NotInstalled => " (not installed)".to_owned(),
                Unnamed::Unread(kind) => {
                    format!(
                        " (not found, because {})",
                        escape_controls(&resolve_reason(kind, root))
                    )
                }
            };
            push_listed(out, listed, &why);
        }
        for task in &policy_diff.gone_tasks {
            let _ = writeln!(
                out,
                "  {}, listed with no file there",
                escape_controls(task)
            );
        }
    }
}

/// The header of the packages that need what the file doesn't accept them
/// and an entry could.
const NEEDS_ACCEPTANCE: &str = "needs acceptance:\n";

/// Pushes the rows of `package`, which needs what the file doesn't accept
/// it: its kinds, why some can't be accepted, and each one's chain, a need
/// its chain's last module imports by an `import()` marked so.
fn push_needs_acceptance(out: &mut String, package: &NeedsAcceptance, root: &Path) {
    let needs = &package.needs;
    let mut notes = Vec::new();
    let never: Vec<String> = needs
        .capabilities
        .iter()
        .filter(|capability| !is_acceptable(*capability))
        .map(|capability| capability.to_string())
        .collect();
    if !never.is_empty() {
        notes.push(format!(
            "{} can't be accepted for a package yet",
            prose_list(&never, Conjunction::And)
        ));
    }
    if !needs.unbuilt.is_empty() {
        let unbuilt: Vec<&str> = needs
            .unbuilt
            .iter()
            .map(|stem| unbuilt_name(stem))
            .collect();
        let verb = if unbuilt.len() == 1 {
            "isn't"
        } else {
            "aren't"
        };
        notes.push(format!(
            "{} {verb} on gro yet",
            prose_list(&unbuilt, Conjunction::And)
        ));
    }
    let name = escape_controls(&package.name);
    let name = match &package.unnameable {
        None => name.into_owned(),
        Some(why) => {
            notes.push(match why {
                Unnameable::NotAtName => "a copy no entry can accept".to_owned(),
                why => escape_controls(&unnameable_reason(why, root)).into_owned(),
            });
            format!(
                "{name} at {}",
                escape_controls(&shown_path(&package.root, root))
            )
        }
    };
    let notes = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join("; "))
    };
    let _ = writeln!(out, "  {name}: {}{notes}", need_names(needs).join(", "));
    let all = needs
        .capabilities
        .iter()
        .map(Need::Grant)
        .chain(needs.unbuilt.iter().map(|stem| Need::Unbuilt(stem)));
    for need in all {
        if let Some(chain) = needs.chain(need) {
            let by_import = if chain.last_by_import { BY_IMPORT } else { "" };
            let _ = writeln!(
                out,
                "    {}{by_import}: {}",
                need_name(need),
                shown_chain(chain, root)
            );
        }
    }
}

/// Pushes each entry with a refusal that's `fatal`, or one that isn't, and
/// beneath it first a row for each peer of Gro's it reaches that gro
/// refuses, whatever the subpaths, then the modules on the way to each
/// module that imports what else is refused, as a tree: each module once,
/// as `-> ` and its path, its arrow under the start of its importer's path
/// (two columns past the entry's name for the first hop), so where a line
/// sits says what imports it, and a module two chains share prints once,
/// never elided; then each module's refusals two columns past its arrow,
/// before the modules beneath it. Past [`TREE_DEPTH`] hops the arrow stays
/// at that depth's column and the hop's depth is printed in brackets
/// (`-> [9] path`), so a line's width never grows with the depth.
/// Specifiers refused as Node built-ins, or as host modules not on gro yet,
/// share one row per importing module, where the first of them is; any
/// other refusal is a row of its own. Modules print in the order the walk
/// first reached them.
fn push_refusals(out: &mut String, inference: &Inference, fatal: bool, root: &Path) {
    for entry in &inference.entries {
        let (peers, refusals): (Vec<&EntryRefusal>, Vec<&EntryRefusal>) = entry
            .refused
            .iter()
            .filter(|refusal| refusal.fatal == fatal)
            .partition(|refusal| matches!(refusal.why, RefusalWhy::Peer { .. }));
        if peers.is_empty() && refusals.is_empty() {
            continue;
        }
        let what = match entry.kind {
            EntryKind::ListedTask => " (listed)",
            EntryKind::Gro => ", which every command runs",
            EntryKind::Config | EntryKind::Genfile => "",
        };
        let _ = writeln!(out, "  {}{what}", escape_controls(&entry.shown));
        for peer in peers {
            if let RefusalWhy::Peer { name, why } = &peer.why {
                let _ = writeln!(
                    out,
                    "    reaches the package {}, which gro refuses, because {}",
                    quoted(name),
                    escape_controls(why)
                );
            }
        }
        RefusalTree::of(&refusals).push(out, root);
        let more = if fatal {
            entry.more_fatal
        } else {
            entry.more_if_run
        };
        match more {
            0 => {}
            1 => out.push_str("    and 1 more refusal beneath this entry\n"),
            more => {
                let _ = writeln!(out, "    and {more} more refusals beneath this entry");
            }
        }
    }
}

/// The hops of a refusal's tree indented by their depth, past which a hop
/// prints at this depth's column with its depth: deep enough for the
/// chains of real projects' graphs, which rarely pass six hops, and shallow
/// enough that a line starts within the first 28 columns.
pub(super) const TREE_DEPTH: usize = 8;

/// An entry's refusals as a tree of the modules on the way to them.
struct RefusalTree<'a> {
    /// Each module, the entry first, with its children and its refusals.
    nodes: Vec<RefusalNode<'a>>,
}

/// A module in a [`RefusalTree`].
struct RefusalNode<'a> {
    /// The module, with how its importer imports it.
    link: &'a Link,
    /// The modules it imports on the way to a refusal, in the order reached.
    children: Vec<usize>,
    /// What it imports that's refused, in the order reached.
    refusals: Vec<&'a EntryRefusal>,
}

impl<'a> RefusalTree<'a> {
    /// The tree of `refusals`, each of whose chains starts at the entry.
    fn of(refusals: &[&'a EntryRefusal]) -> Self {
        let mut nodes: Vec<RefusalNode<'a>> = Vec::new();
        for refusal in refusals {
            let Some((first, rest)) = refusal.chain.links.split_first() else {
                continue;
            };
            if nodes.is_empty() {
                nodes.push(RefusalNode {
                    link: first,
                    children: Vec::new(),
                    refusals: Vec::new(),
                });
            }
            let mut at = 0;
            for link in rest {
                let found = nodes[at]
                    .children
                    .iter()
                    .copied()
                    .find(|child| nodes[*child].link == link);
                at = found.unwrap_or_else(|| {
                    nodes.push(RefusalNode {
                        link,
                        children: Vec::new(),
                        refusals: Vec::new(),
                    });
                    let child = nodes.len() - 1;
                    nodes[at].children.push(child);
                    child
                });
            }
            nodes[at].refusals.push(refusal);
        }
        Self { nodes }
    }

    /// Pushes each node, depth first, the entry's hop already printed: its
    /// hop, its rows, then its children, by a stack, so no depth recurses.
    fn push(&self, out: &mut String, root: &Path) {
        let mut stack = vec![(0, 0)];
        while let Some((at, depth)) = stack.pop() {
            let Some(node) = self.nodes.get(at) else {
                continue;
            };
            let rows = if depth == 0 {
                4
            } else {
                let arrow = 3 * depth.min(TREE_DEPTH) + 1;
                let hop = shown_link(node.link, root);
                if depth > TREE_DEPTH {
                    let _ = writeln!(out, "{:arrow$}-> [{depth}] {hop}", "");
                } else {
                    let _ = writeln!(out, "{:arrow$}-> {hop}", "");
                }
                arrow + 2
            };
            for row in refusal_rows(&node.refusals) {
                let _ = writeln!(out, "{:rows$}{row}", "");
            }
            stack.extend(node.children.iter().rev().map(|child| (*child, depth + 1)));
        }
    }
}

/// The rows of `refusals`, all of one importing module: the Node built-ins
/// in one row and the host modules not on gro yet in another, each where
/// its first is, those imported by an `import()` apart from the rest and
/// marked so, and any other refusal in a row of its own.
fn refusal_rows(refusals: &[&EntryRefusal]) -> Vec<String> {
    let mut rows = Vec::new();
    // by whether they're Node built-ins, then whether by an `import()`
    let mut slots: [[Option<usize>; 2]; 2] = [[None; 2]; 2];
    for refusal in refusals {
        let Some(specifier) = &refusal.specifier else {
            rows.push(Row::Text(entry_row(&refusal.why)));
            continue;
        };
        let specifier = quoted(specifier);
        let by_import = refusal.chain.last_by_import;
        let builtin = match &refusal.why {
            RefusalWhy::NodeBuiltin => true,
            RefusalWhy::Unbuilt => false,
            why => {
                rows.push(Row::Text(import_row(&specifier, by_import, why)));
                continue;
            }
        };
        let slot = &mut slots[usize::from(builtin)][usize::from(by_import)];
        if let Some(Row::Joined { specifiers, .. }) = slot.and_then(|at| rows.get_mut(at)) {
            specifiers.push(specifier);
        } else {
            *slot = Some(rows.len());
            rows.push(Row::Joined {
                builtin,
                by_import,
                specifiers: vec![specifier],
            });
        }
    }
    rows.into_iter()
        .map(|row| match row {
            Row::Text(text) => text,
            Row::Joined {
                builtin,
                by_import,
                specifiers,
            } => {
                let noun = match (builtin, specifiers.len()) {
                    (true, 1) => "a Node built-in",
                    (true, _) => "Node built-ins",
                    (false, 1) => "a host module not on gro yet",
                    (false, _) => "host modules not on gro yet",
                };
                let by_import = if by_import { BY_IMPORT } else { "" };
                format!(
                    "imports {}{by_import}, {noun}",
                    prose_list(&specifiers, Conjunction::And)
                )
            }
        })
        .collect()
}

/// A row of an importing module's refusals.
enum Row {
    /// A row of its own.
    Text(String),
    /// The specifiers refused as Node built-ins, or as host modules not on
    /// gro yet, joined.
    Joined {
        /// Whether they're Node built-ins.
        builtin: bool,
        /// Whether they're imported by an `import()`.
        by_import: bool,
        /// Each, quoted.
        specifiers: Vec<String>,
    },
}

/// What marks an import that's an `import()`, after what it imports.
const BY_IMPORT: &str = " by import()";

/// What marks a module of a chain its importer imports by an `import()`,
/// before its path.
const IMPORT_CALL: &str = "import() ";

/// The row of an import of `specifier`, quoted, by an `import()` where
/// `by_import`, refused for `why`, neither a Node built-in nor a host module
/// not on gro yet.
fn import_row(specifier: &str, by_import: bool, why: &RefusalWhy) -> String {
    let by_import = if by_import { BY_IMPORT } else { "" };
    match why {
        RefusalWhy::Unresolved(why) | RefusalWhy::Peer { why, .. } => format!(
            "imports {specifier}{by_import}, which gro refuses, because {}",
            escape_controls(why)
        ),
        RefusalWhy::Unparsed => {
            format!("imports {specifier}{by_import}, which doesn't parse as a module on gro")
        }
        RefusalWhy::Unloaded(why) => format!(
            "imports {specifier}{by_import}, which doesn't load on gro, because {}",
            escape_controls(why)
        ),
        RefusalWhy::NodeBuiltin => format!("imports {specifier}{by_import}, a Node built-in"),
        RefusalWhy::Unbuilt => {
            format!("imports {specifier}{by_import}, a host module not on gro yet")
        }
    }
}

/// The row of the entry itself, refused for `why`.
fn entry_row(why: &RefusalWhy) -> String {
    match why {
        RefusalWhy::Unresolved(why) => {
            format!("doesn't resolve on gro, because {}", escape_controls(why))
        }
        RefusalWhy::Unparsed => "doesn't parse as a module on gro".to_owned(),
        RefusalWhy::Unloaded(why) => {
            format!("doesn't load on gro, because {}", escape_controls(why))
        }
        RefusalWhy::NodeBuiltin | RefusalWhy::Unbuilt | RefusalWhy::Peer { .. } => {
            "doesn't load on gro".to_owned()
        }
    }
}

/// `specifier` quoted as JSON quotes it, then escaped, so no specifier a
/// module writes ends its quotes or holds a character a terminal acts on.
fn quoted(specifier: &str) -> String {
    escape_controls(&json_quoted(specifier)).into_owned()
}

/// The names of what `needs` holds: its kinds of grant in order, then the
/// host modules not on gro yet.
fn need_names(needs: &Needs) -> Vec<String> {
    needs
        .capabilities
        .iter()
        .map(|capability| capability.to_string())
        .chain(
            needs
                .unbuilt
                .iter()
                .map(|stem| unbuilt_name(stem).to_owned()),
        )
        .collect()
}

/// The name of `need`.
fn need_name(need: Need) -> String {
    match need {
        Need::Grant(capability) => capability.to_string(),
        Need::Unbuilt(stem) => unbuilt_name(stem).to_owned(),
    }
}

/// `chain`'s modules, each as [`shown_link`] shows it, joined by ` -> `.
fn shown_chain(chain: &Chain, root: &Path) -> String {
    chain
        .links
        .iter()
        .map(|link| shown_link(link, root))
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// `link`'s module as [`shown_hop`] shows it, after `import() ` where its
/// importer imports it by an `import()`.
fn shown_link(link: &Link, root: &Path) -> String {
    let hop = shown_hop(&link.hop, root);
    if link.by_import {
        format!("{IMPORT_CALL}{hop}")
    } else {
        hop
    }
}

/// `hop`: a file shown as [`shown_path`] shows it and escaped, and a module
/// of Gro's library by its specifier.
fn shown_hop(hop: &Hop, root: &Path) -> String {
    match hop {
        Hop::File(path) => escape_controls(&shown_path(path, root)).into_owned(),
        Hop::Gro(path) => format!("{GRO_PACKAGE}/{path}"),
    }
}
