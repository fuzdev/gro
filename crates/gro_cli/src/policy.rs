//! `gro policy`: the project's policy file against what gro runs from the
//! project, then against the host modules the files of its installed
//! packages import, printed to stdout (`gro_runtime::policy::inference`
//! walks what gro runs, and `gro_runtime::policy::listing` reads and sorts
//! the packages). `gro check` prints the same diff's sections of the file
//! ([`check_policy`], run by `crate::start`'s policy step).
//!
//! It runs no JS, starts no V8, and writes nothing, so it runs in no box,
//! on the thread every such command gets ([`crate::thread`]). The project
//! is the working directory's, which must hold a `package.json` that isn't
//! a type marker, as a command of Gro's must; the policy file is read and
//! its packages found as a run reads them, a file it refuses refused here
//! too, with its text. What gro runs resolves as a command resolves it,
//! with the `development` condition unless `NODE_ENV` is `production`, and
//! a specifier of Gro's package resolving to the binary's copy of Gro's
//! library.
//!
//! Exit codes: `0` whatever the diff and the listing hold; `2` for no
//! project there and a policy file it refuses ([`ListingError::exit_code`],
//! [`CliError::Policy`]); `1` for the project's `node_modules` when it can't
//! be listed (any other directory that can't be is counted) and output it
//! couldn't write.
//!
//! Kind: a review signal (`inference`'s and `listing`'s module docs name
//! what evades each). Every name and path it prints is escaped
//! ([`escape_controls`]), and no line is a command or an entry to paste:
//! what to accept is the reader's.

use std::fmt::Write as _;
use std::path::Path;

use gro_runtime::BINARY_NAME;
use gro_runtime::policy::inference::{
    Chain, EntryKind, EntryRefusal, Holder, Hop, InferOptions, Inference, InferredEntry, Link,
    Need, Needs, NeedsAcceptance, PolicyDiff, RefusalWhy, RunEntries, diff, infer, json_quoted,
    resolve_reason, run_entries, unbuilt_name,
};
use gro_runtime::policy::listing::{
    Census, CensusError, Listed, NotRead, PolicyListing, Unnamed, census, list,
};
use gro_runtime::policy::{
    AcceptedPackage, Capabilities, POLICY_FILE, Policy, UNREAD_NAME, Unnameable, accepted_packages,
    is_acceptable, read_policy,
};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{
    Capability, Conditions, DiskTree, GRO_PACKAGE, MAX_MODULE_SIZE, ParsedPackages,
    ResolveErrorKind, read_project_package,
};
use thiserror::Error;

use crate::cli::POLICY;
use crate::embed::load_embed;
use crate::error::CliError;
use crate::print::{escape_controls, stdout_line};
use crate::run::is_production;
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// Why `gro policy` can't list, beside the policy file's own refusals.
#[derive(Debug, Error)]
pub enum ListingError {
    /// The working directory holds no `package.json`.
    #[error(
        "{BINARY_NAME} {POLICY} lists the packages of the project at the working directory, and {} \
         holds no package.json",
        escape_controls(&.0.to_string_lossy())
    )]
    NoPackageJson(std::path::PathBuf),
    /// The working directory's `package.json` only marks a module type.
    #[error(
        "{BINARY_NAME} {POLICY} lists the packages of the project at the working directory, and {} \
         only marks a module type, as no project's package.json does",
        escape_controls(&.0.to_string_lossy())
    )]
    TypeMarker(std::path::PathBuf),
    /// The working directory's `package.json` can't be read.
    #[error("{BINARY_NAME} {POLICY} can't read the project: {}", escape_controls(&.0.to_string()))]
    Project(ResolveErrorKind),
    /// The project's `node_modules` couldn't be listed.
    #[error("{BINARY_NAME} {POLICY} can't list {}", escape_controls(&.0.to_string()))]
    Census(#[from] CensusError),
}

impl ListingError {
    /// The exit code: [`EXIT_USAGE`] where the caller must change the
    /// project or the working directory, else [`EXIT_FAILURE`], a failure
    /// to read the tree.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::NoPackageJson(_) | Self::TypeMarker(_) => EXIT_USAGE,
            Self::Project(kind) if kind.is_refusal() => EXIT_USAGE,
            Self::Project(_) | Self::Census(_) => EXIT_FAILURE,
        }
    }
}

/// Lists the project at the working directory, printing to stdout.
///
/// # Errors
///
/// Returns why it can't: the working directory unread, no project there,
/// a policy file it refuses, a directory it can't list, or stdout failing.
pub fn list_policy() -> Result<(), CliError> {
    // a real path, as a command of Gro's takes it
    let root = std::env::current_dir().map_err(CliError::Cwd)?;
    let gro_checkout = match read_project_package(&DiskTree, &root) {
        Ok(Some(package)) if package.type_marker => {
            return Err(ListingError::TypeMarker(package.path).into());
        }
        Ok(Some(package)) => package.gro_checkout,
        Ok(None) => return Err(ListingError::NoPackageJson(root).into()),
        Err(kind) => return Err(ListingError::Project(kind).into()),
    };
    let policy = read_policy(&root)?;
    // no file accepts no package, as an empty one does
    let none = Policy::default();
    let packages = accepted_packages(&DiskTree, &root, policy.as_ref().unwrap_or(&none))?;
    let entries = run_entries(&root, policy.as_ref());
    let options = InferOptions {
        conditions: Conditions {
            development: !is_production(std::env::var_os("NODE_ENV").as_deref()),
        },
        embed: Some(load_embed),
        gro_checkout,
        parsed: None,
    };
    let inference = infer(&root, &entries, options);
    let policy_diff = diff(&DiskTree, &root, &packages, &inference);
    let census = census(&root).map_err(ListingError::from)?;
    let no_census = Census::default();
    let listing = list(
        &DiskTree,
        &root,
        &packages,
        census.as_ref().unwrap_or(&no_census),
    );
    let file = policy.is_some();
    let mut out = render_diff(file, &entries, &inference, &policy_diff, &root);
    out.push_str(&render(&listing, census.as_ref(), &root, file));
    stdout_line(out).map_err(CliError::Stdout)
}

/// What `gro check` prints of its diff of the policy file before its entry
/// runs, and whether the diff fails it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyCheck {
    /// The file's sections of the diff ([`render_check`]), each line ending
    /// in a newline, empty when the file matches.
    pub text: String,
    /// Whether a package needs what the file doesn't accept it and an entry
    /// could.
    pub fails: bool,
}

/// Diffs the policy file of the project at `root`, a real path, `policy`
/// parsed and `packages` those it accepts, against what gro runs from the
/// project, for `gro check`: what gro runs ([`run_entries`]) walked as the
/// command resolves it, under the `development` condition where
/// `development`, a specifier of Gro's package resolving to the binary's
/// copy of Gro's library ([`infer`]), then sorted against the file
/// ([`diff`]) and rendered ([`render_check`]).
///
/// Its strips recurse with a module's nesting, on the caller's stack, which
/// must hold tsv's contract, as a run's thread does.
pub fn check_policy(
    root: &Path,
    policy: &Policy,
    packages: &[AcceptedPackage],
    gro_checkout: bool,
    development: bool,
    parsed: &ParsedPackages,
) -> PolicyCheck {
    let entries = run_entries(root, Some(policy));
    let options = InferOptions {
        conditions: Conditions { development },
        embed: Some(load_embed),
        gro_checkout,
        parsed: Some(parsed),
    };
    let inference = infer(root, &entries, options);
    render_check(&diff(&DiskTree, root, packages, &inference), root)
}

/// What `gro check` prints of `policy_diff`, of the project at `root`: the
/// file's sections as `gro policy` prints them, what needs acceptance, what
/// no edit to the file accepts, and what it accepts that nothing gro runs
/// imports, which fail it only for the first; not the listing, nor what
/// the entries' graphs refuse, which the commands that run them report.
pub fn render_check(policy_diff: &PolicyDiff, root: &Path) -> PolicyCheck {
    let mut text = String::new();
    push_file_sections(&mut text, policy_diff, root);
    PolicyCheck {
        text,
        fails: !policy_diff.needs_acceptance.is_empty(),
    }
}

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
fn push_file_sections(out: &mut String, policy_diff: &PolicyDiff, root: &Path) {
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
const TREE_DEPTH: usize = 8;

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

/// Why no entry can name a package, `why`, as a note says it: a package the
/// project root's `node_modules` couldn't be looked in for says why short.
fn unnameable_reason(why: &Unnameable, root: &Path) -> String {
    match why {
        Unnameable::Unread(kind) => {
            format!("{UNREAD_NAME}, because {}", resolve_reason(kind, root))
        }
        why => why.to_string(),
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

/// What a listing prints after the diff, its last line without a newline:
/// `census` is `None` where the project has no `node_modules`, and `file`
/// is whether it has a policy file.
pub fn render(listing: &PolicyListing, census: Option<&Census>, root: &Path, file: bool) -> String {
    let mut out = String::from(LISTING_HEADER);
    let PolicyListing {
        accepted_named,
        accepted_unnamed,
        named_unaccepted,
        unacceptable,
        computed,
    } = listing;
    if !accepted_named.is_empty() {
        out.push_str("accepted and named:\n");
        for listed in accepted_named {
            push_listed(&mut out, listed, "");
        }
    }
    if !accepted_unnamed.is_empty() {
        out.push_str("accepted, named by no file read:\n");
        for (listed, why) in accepted_unnamed {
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
            push_listed(&mut out, listed, &why);
        }
    }
    if !named_unaccepted.is_empty() {
        out.push_str("named, not accepted:\n");
        for listed in named_unaccepted {
            push_listed(&mut out, listed, "");
        }
        let never: Capabilities = named_unaccepted
            .iter()
            .flat_map(|listed| listed.capabilities.iter())
            .filter(|capability| !is_acceptable(*capability))
            .collect();
        if !never.is_empty() {
            let _ = writeln!(
                out,
                "  ({} can't be accepted for a package yet)",
                prose_list(&names(never), Conjunction::And)
            );
        }
    }
    if !unacceptable.is_empty() {
        out.push_str("named by a copy no entry can accept:\n");
        for copy in unacceptable {
            let why = match &copy.why {
                Unnameable::NotAtName => String::new(),
                why => format!(" ({})", escape_controls(&unnameable_reason(why, root))),
            };
            let _ = writeln!(
                out,
                "  {} at {}: {}{why}",
                escape_controls(&copy.name),
                escape_controls(&shown_path(&copy.root, root)),
                names(copy.capabilities).join(", ")
            );
        }
    }
    if accepted_named.is_empty()
        && accepted_unnamed.is_empty()
        && named_unaccepted.is_empty()
        && unacceptable.is_empty()
    {
        if file {
            let _ = writeln!(
                out,
                "{POLICY_FILE} accepts no package, and no package's files name a host module \
                 that needs a grant"
            );
        } else {
            out.push_str("no package's files name a host module that needs a grant\n");
        }
    }
    if !computed.is_empty() {
        let names: Vec<String> = computed
            .iter()
            .map(|name| escape_controls(name).into_owned())
            .collect();
        let _ = writeln!(
            out,
            "unknown, an import() of a computed name:\n  {}",
            names.join(", ")
        );
    }
    match census {
        None => out.push_str(NO_NODE_MODULES),
        Some(census) => {
            let _ = write!(
                out,
                "read {} of {} in node_modules",
                count(census.files, "file"),
                count(census.packages, "package"),
            );
            if !census.not_read.is_empty() {
                let _ = write!(out, "; not read: {}", not_read(&census.not_read));
            }
        }
    }
    out.push('\n');
    out.push_str(REVIEW_SIGNAL);
    out
}

/// The line between the diff and the listing.
const LISTING_HEADER: &str = "every installed package's files, whether gro runs them or not:\n";

/// The last line: what the diff and the listing are, and what gets past
/// them.
const REVIEW_SIGNAL: &str = "this lists what files import by name, a review signal; it doesn't \
                             see what a module is handed by a call or a re-export, what a \
                             computed import() or a patched intrinsic reaches, an unlisted task, \
                             or a file changed after it ran";

/// What a listing says where the project has no `node_modules`.
const NO_NODE_MODULES: &str = "the project has no node_modules, so no package's files were read";

/// Pushes the line of `listed`, `suffix` after its kinds of grant.
fn push_listed(out: &mut String, listed: &Listed, suffix: &str) {
    let _ = writeln!(
        out,
        "  {}: {}{suffix}",
        escape_controls(&listed.name),
        names(listed.capabilities).join(", ")
    );
}

/// The names of `capabilities`, in order.
fn names(capabilities: Capabilities) -> Vec<String> {
    capabilities
        .iter()
        .map(|capability: Capability| capability.to_string())
        .collect()
}

/// `path`, relative to `root` when it's beneath it.
fn shown_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// `n` and `noun`, plural but for one.
fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// What `not_read` counts, as a clause.
fn not_read(not_read: &NotRead) -> String {
    let NotRead {
        links,
        dangling,
        holding_project,
        unlistable,
        too_large,
        unparsed,
        unreadable,
    } = *not_read;
    let over = format!("over {} MiB", MAX_MODULE_SIZE >> 20);
    [
        (
            links,
            "1 link it doesn't follow, to nothing it read".to_owned(),
            format!("{links} links it doesn't follow, to nothing it read"),
        ),
        (
            dangling,
            "1 top-level link that leads to no directory".to_owned(),
            format!("{dangling} top-level links that lead to no directory"),
        ),
        (
            holding_project,
            "1 top-level link to the project, its node_modules, or a directory above them"
                .to_owned(),
            format!(
                "{holding_project} top-level links to the project, its node_modules, or a \
                 directory above them"
            ),
        ),
        (
            unlistable,
            "1 directory that can't be listed".to_owned(),
            format!("{unlistable} directories that can't be listed"),
        ),
        (
            too_large,
            format!("1 file {over}"),
            format!("{too_large} files {over}"),
        ),
        (
            unparsed,
            "1 file that doesn't parse as a module".to_owned(),
            format!("{unparsed} files that don't parse as a module"),
        ),
        (
            unreadable,
            "1 file that can't be read".to_owned(),
            format!("{unreadable} files that can't be read"),
        ),
    ]
    .into_iter()
    .filter_map(|(n, one, many)| match n {
        0 => None,
        1 => Some(one),
        _ => Some(many),
    })
    .collect::<Vec<_>>()
    .join(", ")
}

#[cfg(test)]
mod tests;
