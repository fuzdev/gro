//! `gro policy`: the project's policy file against what gro runs from the
//! project, then the directories outside the project its boxed runs read
//! whole, each with whether this machine trusts it ([`crate::trust`]), then
//! the file against the host modules the files of its installed packages
//! import, printed to stdout (`gro_runtime::policy::inference` walks what
//! gro runs, and `gro_runtime::policy::listing` reads and sorts the
//! packages). `gro check` prints the same diff's sections of the file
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
//! ([`escape_controls`]), and no line of the listing is a command or an
//! entry to paste: what to accept is the reader's. Machine trust is
//! where a printed line names a command: a run refused for a directory
//! outside the project names `gro trust`, for whoever owns the
//! machine, since there's no entry to edit, and `trust` names `untrust`;
//! neither is a line of the listing.
//!
//! The diff's rendering is [`diff`](mod@diff)'s; the listing's is here.

pub mod diff;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use diff::{push_file_sections, render_diff};
use gro_runtime::BINARY_NAME;
use gro_runtime::policy::inference::diff::{PolicyDiff, diff};
use gro_runtime::policy::inference::{InferOptions, infer, resolve_reason, run_entries};
use gro_runtime::policy::listing::{
    Census, CensusError, Listed, NotRead, PolicyListing, Unnamed, census, list,
};
use gro_runtime::policy::{
    AcceptedPackage, Capabilities, POLICY_FILE, PackageFsGrant, Policy, UNREAD_NAME, Unnameable,
    accepted_packages, is_acceptable, read_policy,
};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{
    Capability, Conditions, DiskTree, MAX_MODULE_SIZE, ParsedPackages, ResolveErrorKind,
    read_project_package,
};
use thiserror::Error;

use crate::cli::{POLICY, TRUST};
use crate::embed::load_embed;
use crate::error::CliError;
use crate::print::{escape_controls, stdout_line};
use crate::run::is_production;
use crate::trust::outside_section;
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// What `gro policy` or `gro trust` does with the project at
/// the working directory, as a refusal to find it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectUse {
    /// `gro policy` lists its packages.
    List,
    /// `gro trust` trusts directories for it.
    Trust,
}

impl ProjectUse {
    /// The command, after the binary's name: `policy` or `trust`.
    const fn command(self) -> &'static str {
        match self {
            Self::List => POLICY,
            Self::Trust => TRUST,
        }
    }

    /// What it does with the project, up to the project: `gro policy lists
    /// the packages of` or `gro trust trusts directories for`.
    fn does(self) -> String {
        let doing = match self {
            Self::List => "lists the packages of",
            Self::Trust => "trusts directories for",
        };
        format!("{BINARY_NAME} {} {doing}", self.command())
    }
}

/// Why `gro policy` can't list, or `gro trust` find its project,
/// beside the policy file's own refusals.
#[derive(Debug, Error)]
pub enum ListingError {
    /// The working directory holds no `package.json`.
    #[error(
        "{} the project at the working directory, and {} holds no package.json",
        by.does(),
        escape_controls(&dir.to_string_lossy())
    )]
    NoPackageJson {
        /// What the command does with the project.
        by: ProjectUse,
        /// The working directory.
        dir: PathBuf,
    },
    /// The working directory's `package.json` only marks a module type.
    #[error(
        "{} the project at the working directory, and {} only marks a module type, as no \
         project's package.json does",
        by.does(),
        escape_controls(&path.to_string_lossy())
    )]
    TypeMarker {
        /// What the command does with the project.
        by: ProjectUse,
        /// The `package.json`.
        path: PathBuf,
    },
    /// The working directory's `package.json` can't be read.
    #[error(
        "{BINARY_NAME} {} can't read the project: {}",
        by.command(),
        escape_controls(&kind.to_string())
    )]
    Project {
        /// What the command does with the project.
        by: ProjectUse,
        /// Why.
        kind: ResolveErrorKind,
    },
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
            Self::NoPackageJson { .. } | Self::TypeMarker { .. } => EXIT_USAGE,
            Self::Project { kind, .. } if kind.is_refusal() => EXIT_USAGE,
            Self::Project { .. } | Self::Census(_) => EXIT_FAILURE,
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
    let (root, gro_checkout) = project_at_working_dir(ProjectUse::List)?;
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
    out.push_str(&outside_section(&root)?);
    out.push_str(&render(&listing, census.as_ref(), &root, file));
    stdout_line(out).map_err(CliError::Stdout)
}

/// The project at the working directory, as a command of Gro's takes it,
/// for `by`: its root, a real path, and whether it's Gro's own checkout.
///
/// # Errors
///
/// Returns why there's none: the working directory unread, no
/// `package.json` there, one that only marks a module type, or one that
/// can't be read.
pub fn project_at_working_dir(by: ProjectUse) -> Result<(PathBuf, bool), CliError> {
    // a real path, as a command of Gro's takes it
    let root = std::env::current_dir().map_err(CliError::Cwd)?;
    match read_project_package(&DiskTree, &root) {
        Ok(Some(package)) if package.type_marker => Err(ListingError::TypeMarker {
            by,
            path: package.path,
        }
        .into()),
        Ok(Some(package)) => Ok((root, package.gro_checkout)),
        Ok(None) => Err(ListingError::NoPackageJson { by, dir: root }.into()),
        Err(kind) => Err(ListingError::Project { by, kind }.into()),
    }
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
/// ([`diff()`]) and rendered ([`render_check`]).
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
/// needs, which fail it only for the first; not the listing, nor what
/// the entries' graphs refuse, which the commands that run them report.
pub fn render_check(policy_diff: &PolicyDiff, root: &Path) -> PolicyCheck {
    let mut text = String::new();
    push_file_sections(&mut text, policy_diff, root);
    PolicyCheck {
        text,
        fails: !policy_diff.needs_acceptance.is_empty(),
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
            push_listed(&mut out, listed, &unnamed_suffix(why, root));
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
                             a gro run script, or a file changed after it ran";

/// What a listing says where the project has no `node_modules`.
const NO_NODE_MODULES: &str = "the project has no node_modules, so no package's files were read";

/// Pushes the line of `listed`, `suffix` after its kinds of grant, an accepted `fs`
/// with its directories and an accepted `net` with its hosts:
/// `dep: fs (reads src; writes src/out; temp), net (example.com, *.example.org)`.
fn push_listed(out: &mut String, listed: &Listed, suffix: &str) {
    let kinds: Vec<String> = listed
        .capabilities
        .iter()
        .map(|capability: Capability| {
            let scope = match capability {
                Capability::Fs => listed.fs.as_ref().map(directories),
                Capability::Net => listed
                    .hosts
                    .as_deref()
                    .map(|hosts| escape_controls(hosts).into_owned()),
                _ => None,
            };
            scope.map_or_else(
                || capability.to_string(),
                |scope| format!("{capability} ({scope})"),
            )
        })
        .collect();
    let _ = writeln!(
        out,
        "  {}: {}{suffix}",
        escape_controls(&listed.name),
        kinds.join(", ")
    );
}

/// What an accepted `fs` reaches, each part the entry has: `reads src, static;
/// writes static/out; temp`.
fn directories(fs: &PackageFsGrant) -> String {
    let mut parts = Vec::new();
    for (verb, dirs) in [("reads", &fs.read), ("writes", &fs.write)] {
        if !dirs.is_empty() {
            let dirs: Vec<String> = dirs.iter().map(|dir| directory(dir)).collect();
            parts.push(format!("{verb} {}", dirs.join(", ")));
        }
    }
    if fs.temp {
        parts.push("temp".to_owned());
    }
    parts.join("; ")
}

/// `dir` as a listing's line shows it: itself where it's ASCII with no space and none of
/// the line's own punctuation, and else quoted as JSON quotes it and escaped, so a name
/// never reads as the end of its list, and one that isn't ASCII is marked by its quotes.
fn directory(dir: &str) -> String {
    let is_plain = dir
        .chars()
        .all(|c| c.is_ascii_graphic() && !matches!(c, ',' | ';' | '(' | ')' | '"'));
    if is_plain {
        return dir.to_owned();
    }
    escape_controls(&serde_json::Value::from(dir).to_string()).into_owned()
}

/// What follows a package the policy file accepts and nothing names, as
/// [`push_listed`]'s `suffix`: why it wasn't found, or nothing for one
/// installed.
fn unnamed_suffix(why: &Unnamed, root: &Path) -> String {
    match why {
        Unnamed::Read => String::new(),
        Unnamed::NotInstalled => " (not installed)".to_owned(),
        Unnamed::Unread(kind) => format!(
            " (not found, because {})",
            escape_controls(&resolve_reason(kind, root))
        ),
    }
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
