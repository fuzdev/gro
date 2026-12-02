//! The link-time grant check: whether an importer may import a builtin, by
//! the run's [`Authority`] and the importer's origin.
//!
//! Kind: a boundary, native, for obtaining a host module by importing it
//! (adversary: a package built to steal; asset: the grant), checked for a
//! static import and `import()` alike. A module handed what another obtained
//! imports nothing, and is never asked about here.

use std::path::{Path, PathBuf};

use url::Url;

use super::graph::Graph;
use crate::policy::{
    AcceptedPackage, Installed, POLICY_FILE, Unnameable, check_nameable, is_acceptable,
};
use crate::resolver::{Builtin, Capability, Origin, ResolveErrorKind, SourceTree};
use crate::{Authority, Grants, ON_NODE_GRO};

/// Why a builtin isn't granted to its importer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantRefusal {
    /// The run holds no authority, eval's, which imports no builtin.
    Eval,
    /// The importer is Gro's embedded library, which holds no grant.
    Library,
    /// The importer is the project's, and the run doesn't grant it.
    Run,
    /// The importer is a package's.
    Package {
        /// The package's name: its entry's in the policy file where it has
        /// one, else its origin's.
        name: String,
        /// Which half of the overlap is missing.
        missing: PackageRefusal,
    },
}

/// Why a package isn't granted what its module imports: what the project's
/// policy file would have to accept and doesn't, or what the run lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageRefusal {
    /// No package can be accepted the grant.
    Unacceptable,
    /// The file could accept it for the package, and doesn't; `run` is whether
    /// the run holds it.
    Unaccepted {
        /// Whether the run holds it, so accepting it lets the import through.
        run: bool,
    },
    /// No entry of the file can name the package, at `root`.
    Unnameable {
        /// Its real root.
        root: PathBuf,
        /// Why.
        why: Unnameable,
    },
    /// The file accepts it for the package of that name at `accepted`, and
    /// this one is at `root`.
    OtherCopy {
        /// Its real root.
        root: PathBuf,
        /// The accepted one's.
        accepted: PathBuf,
    },
    /// The file accepts it for the package of that name, which couldn't be
    /// looked for as the run started.
    Unread(Box<ResolveErrorKind>),
    /// The file accepts it for the package of that name, which wasn't
    /// installed as the run started and is now.
    Late,
    /// The file accepts it, and the run lacks it.
    Run,
    /// The file accepts it, a grant the package imports as an instance of
    /// its own, and the run declared none for the package as it started.
    NoInstance,
}

/// Whether the module at `importer`, of `origin`, may import `builtin` under
/// `authority`, or why not. With no authority (eval's) nothing is imported, a
/// grant-free builtin included, which is checked before the grant. Gro's
/// embedded library imports only a grant-free one, under every authority, and
/// a package in a confined run one its run grants that the run's policy file
/// accepts for it.
///
/// `tree` is read only for a refusal, which says whether the file can name
/// the package.
pub(super) fn check_grant(
    graph: &Graph,
    authority: Option<&Authority>,
    tree: &impl SourceTree,
    builtin: &Builtin,
    importer: &Url,
    origin: &Origin,
) -> Result<(), GrantRefusal> {
    let Some(authority) = authority else {
        return Err(GrantRefusal::Eval);
    };
    let Some(capability) = builtin.grant else {
        return Ok(());
    };
    match (authority, origin) {
        (_, Origin::Embedded) => Err(GrantRefusal::Library),
        (Authority::Unconfined, _) => Ok(()),
        (Authority::Confined { project, .. }, Origin::Project) => {
            if project.holds(capability) {
                Ok(())
            } else {
                Err(GrantRefusal::Run)
            }
        }
        (Authority::Confined { project, packages }, Origin::Package { name, .. }) => {
            #[expect(
                clippy::expect_used,
                reason = "a package's origin is read from its module's root, by `Graph::origin`"
            )]
            let root = graph
                .root(importer)
                .expect("a package's module has a root, its identity");
            // an entry names it, where one does, whatever name it's imported by
            let entry = packages.iter().find(|package| package.is_at(&root.dir));
            let name = entry.map_or(name, |entry| &entry.name);
            let file = (packages.as_slice(), entry);
            check_package(graph, project, file, tree, capability, name, &root.dir).map_err(
                |missing| GrantRefusal::Package {
                    name: name.clone(),
                    missing,
                },
            )
        }
    }
}

/// Whether the package `name` at the real root `root` holds `capability`: the
/// run grants it, and the run's policy file, which accepts `packages`, accepts
/// it in `entry`, the one for the package at that root.
fn check_package(
    graph: &Graph,
    run: &Grants,
    (packages, entry): (&[AcceptedPackage], Option<&AcceptedPackage>),
    tree: &impl SourceTree,
    capability: Capability,
    name: &str,
    root: &Path,
) -> Result<(), PackageRefusal> {
    let holds = run.holds(capability);
    if let Some(entry) = entry
        && entry.accepted.accepts(capability)
    {
        return if holds {
            Ok(())
        } else {
            Err(PackageRefusal::Run)
        };
    }
    if !is_acceptable(capability) {
        return Err(PackageRefusal::Unacceptable);
    }
    // an entry of that name, accepting it, for a package that isn't this one
    let named = packages
        .iter()
        .find(|package| package.name == name && package.accepted.accepts(capability));
    if entry.is_some() {
        return Err(PackageRefusal::Unaccepted { run: holds });
    }
    match named.map(|named| &named.installed) {
        Some(Installed::At(accepted)) => {
            return Err(PackageRefusal::OtherCopy {
                root: root.to_owned(),
                accepted: accepted.clone(),
            });
        }
        Some(Installed::Unread(kind)) => return Err(PackageRefusal::Unread(kind.clone())),
        Some(Installed::Nowhere) | None => {}
    }
    Err(
        match check_nameable(tree, &graph.roots().project().dir, name, root) {
            Err(why) => PackageRefusal::Unnameable {
                root: root.to_owned(),
                why,
            },
            Ok(()) if named.is_some() => PackageRefusal::Late,
            Ok(()) => PackageRefusal::Unaccepted { run: holds },
        },
    )
}

impl GrantRefusal {
    /// The reason in the message of the refused import of `builtin`, in
    /// `graph`. A package's refusal under a command of Gro's, whose entry is
    /// generated, names the Node gro, which runs the package's import,
    /// unconfined, but where the policy file lets it through, accepting it or
    /// in the next run, and in Gro's own checkout, which installs no Gro for
    /// the package to import.
    pub(super) fn reason(&self, graph: &Graph, builtin: &Builtin) -> String {
        let Some(capability) = builtin.grant else {
            // a grant-free builtin is refused only in eval
            return "eval imports no builtin module".to_owned();
        };
        let needs = format!("it needs the grant '{capability}'");
        match self {
            Self::Eval => format!("{needs}, and eval imports no builtin module"),
            Self::Library => format!(
                "{needs}, and Gro's library holds no grant, whatever the run grants: its code is \
                 handed what it uses"
            ),
            Self::Run => format!("{needs}, which this run doesn't grant"),
            Self::Package { name, missing } => {
                let on_node = graph.is_generated()
                    && !graph.roots().gro_checkout()
                    && !matches!(
                        missing,
                        PackageRefusal::Unaccepted { run: true }
                            | PackageRefusal::Late
                            | PackageRefusal::Run
                            | PackageRefusal::NoInstance
                    );
                let fix = if on_node {
                    format!(". Fix: run this {ON_NODE_GRO}")
                } else {
                    String::new()
                };
                let reason = missing.reason(capability, name);
                format!("{needs}, {reason}{fix}")
            }
        }
    }
}

impl PackageRefusal {
    /// Why the package `name` isn't granted `capability`, as a clause.
    fn reason(&self, capability: Capability, name: &str) -> String {
        match self {
            Self::Unacceptable => format!(
                "which package '{name}' isn't granted: {POLICY_FILE} can't accept '{capability}' \
                 for a package yet"
            ),
            Self::Unaccepted { run } => {
                let lacks = if *run {
                    ""
                } else {
                    ", and this run doesn't grant it"
                };
                format!(
                    "which package '{name}' isn't granted: {POLICY_FILE} doesn't accept it{lacks}"
                )
            }
            Self::Unnameable { root, why } => format!(
                "which package '{name}' at {} isn't granted: {POLICY_FILE} doesn't accept it, and \
                 {why}",
                root.display()
            ),
            Self::Late => format!(
                "which package '{name}' isn't granted: {POLICY_FILE} accepts it, but the package \
                 wasn't installed when the run started"
            ),
            Self::OtherCopy { root, accepted } => format!(
                "which package '{name}' at {} isn't granted: {POLICY_FILE} accepts the one at {}",
                root.display(),
                accepted.display()
            ),
            Self::Unread(kind) => format!(
                "which package '{name}' isn't granted: {POLICY_FILE} accepts the one in the \
                 project root's node_modules, which couldn't be found: {kind}"
            ),
            Self::Run => format!(
                "which {POLICY_FILE} accepts for package '{name}', but this run doesn't grant it"
            ),
            Self::NoInstance => format!(
                "which {POLICY_FILE} accepts for package '{name}', but the run started with no \
                 namespace of the package's own to give it"
            ),
        }
    }
}
