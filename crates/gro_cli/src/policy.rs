//! `gro policy`: what the project's policy file accepts, against the host
//! modules the files of its installed packages import, printed to stdout
//! (`gro_runtime::policy::listing` reads and sorts them).
//!
//! It runs no JS, starts no V8, and writes nothing, so it runs in no box,
//! on the thread every such command gets ([`crate::thread`]). The project
//! is the working directory's, which must hold a `package.json` that isn't
//! a type marker, as a command of Gro's must; the policy file is read and
//! its packages found as a run reads them, a file it refuses refused here
//! too, with its text.
//!
//! Exit codes: `0` whatever the listing holds; `2` for no project there and
//! a policy file it refuses ([`ListingError::exit_code`],
//! [`CliError::Policy`]); `1` for the project's `node_modules` when it can't
//! be listed (any other directory that can't be is counted) and output it
//! couldn't write.
//!
//! Kind: a review signal (`listing`'s module doc names what evades it).
//! Every name and path it prints is escaped ([`escape_controls`]), and no
//! line is a command or an entry to paste: what to accept is the reader's.

use std::fmt::Write as _;
use std::path::Path;

use gro_runtime::BINARY_NAME;
use gro_runtime::policy::listing::{
    Capabilities, Census, CensusError, Listed, NotRead, PolicyListing, Unnamed, census, list,
};
use gro_runtime::policy::{POLICY_FILE, Unnameable, accepted_packages, is_acceptable, read_policy};
use gro_runtime::prose::{Conjunction, prose_list};
use gro_runtime::resolver::{
    Capability, DiskTree, MAX_MODULE_SIZE, ResolveErrorKind, read_project_package,
};
use thiserror::Error;

use crate::cli::POLICY;
use crate::error::CliError;
use crate::print::{escape_controls, stdout_line};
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
    match read_project_package(&DiskTree, &root) {
        Ok(Some(package)) if package.type_marker => {
            return Err(ListingError::TypeMarker(package.path).into());
        }
        Ok(Some(_)) => {}
        Ok(None) => return Err(ListingError::NoPackageJson(root).into()),
        Err(kind) => return Err(ListingError::Project(kind).into()),
    }
    let packages = accepted_packages(&DiskTree, &root, &read_policy(&root)?)?;
    let census = census(&root).map_err(ListingError::from)?;
    let none = Census::default();
    let listing = list(
        &DiskTree,
        &root,
        &packages,
        census.as_ref().unwrap_or(&none),
    );
    stdout_line(render(&listing, census.as_ref(), &root)).map_err(CliError::Stdout)
}

/// What a listing prints, its last line without a newline: `census` is
/// `None` where the project has no `node_modules`.
pub fn render(listing: &PolicyListing, census: Option<&Census>, root: &Path) -> String {
    let mut out = String::new();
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
                    format!(" (not found: {})", escape_controls(&kind.to_string()))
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
                why => format!(" ({})", escape_controls(&why.to_string())),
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
        let _ = writeln!(
            out,
            "{POLICY_FILE} accepts no package, and no package's files name a host module that \
             needs a grant"
        );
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

/// The listing's last line: what it is, and what gets past it.
const REVIEW_SIGNAL: &str = "a review signal: it lists what each package's own files import by \
                             name, and doesn't list what a package is handed, by a call or \
                             another's re-export, what a computed import() or a patched \
                             intrinsic reaches, or a file changed after it ran";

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
