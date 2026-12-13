//! The acceptance check, before the run's box goes up.
//!
//! Every directory outside the project that the run's box would read whole
//! must be accepted for the project in this machine's acceptance store
//! ([`crate::accepted`]), and no rule of the box may let the run write the
//! store.
//!
//! **What needs acceptance** ([`outside_roots`]): the roots of the link
//! closure outside the project, each by its real path, both routes: where
//! the project's `node_modules`, a symlink, leads in another checkout, and
//! each package linked from outside, found in the project's `node_modules`
//! or, in turn, in a linked root's own. The box reads each whole, `.env*`
//! and `.git` included, and lets every program the run starts read it, and
//! a repo's committed symlinks choose them, so a clone would choose what
//! the run reads of the machine. Exempt is the `node_modules` of the main
//! checkout of the linked worktree the project is, its backlinks checked
//! (`git::main_checkout_node_modules`), which a clone can't forge; the
//! packages linked from it still need acceptance.
//!
//! **The check** ([`check_accepted`]), where there's a root to accept and
//! only then, so a run with none reads nothing more: a root holding the
//! home directory is refused and never accepted; with no store (neither
//! `XDG_STATE_HOME` nor `HOME` an absolute path) or no file handle for the
//! project's directory, every root is refused, naming why; else the store
//! is read and each root not in the project's `read`, by its real path
//! exactly, is refused, the refusal naming each and how it's linked. A
//! root accepted that the closure no longer holds is passed over, so a
//! closure that narrows runs; one that grows is asked again.
//!
//! **The hold-out** ([`store_held`]): a run is refused when a rule of its box
//! that writes holds the store's directory or lies in it (a write flag, an
//! `--allow-run-write=` directory, a tool directory or a top-level entry the
//! run writes), or when the store's directory lies in the project or in a
//! root the box reads, where the files there would be the store. It's
//! taken only where the plan has a rule that writes or a root outside the
//! project ([`store_may_be_held`]), so a run with neither pays nothing.
//!
//! Kind: a boundary, a native check before the box, held by the kernel's
//! rules the box then installs. Its adversary is a repo's committed
//! links, and each linked package's own; its asset is the machine's other
//! checkouts and what they hold. It is defeated by whoever accepts (the
//! store doesn't know an agent from a person; a harness can deny the
//! command to agents, a guardrail) and by an unconfined command writing the
//! store (an install, `gro dev`, `-A`, a run on the Node gro, an editor or
//! a shell), whose write persists for every project; a project made again
//! at its path on a filesystem whose handles don't change when a directory
//! is made again (no inode generation) keeps what was accepted for the one
//! before. Unboxed runs (`-A`, a fallback) read everything they're granted
//! anyway and skip it, an entry in no project's box reads no linked
//! directory, so it has none to accept, and `gro eval`'s box, which grants
//! no fs or spawn and loads only through a package's `exports`, doesn't
//! take it, so an exploit of eval's engine, or an `exports` pattern
//! reaching a JSON file, still reads a linked directory no one accepted.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::plan::{BoxFacts, BoxInputs, BoxPlan, NodeModules, PlanRefusal, RuleSource};
use crate::accepted::{KeyError, StoreError, project_key, read_store, update_store};

/// A root of the link closure outside the project, which the run's box
/// reads whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideRoot {
    /// Its real path.
    pub real: PathBuf,
    /// How the project reaches it.
    pub linked: LinkedAs,
}

/// How the project reaches a root outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkedAs {
    /// Its `node_modules` is a symlink leading there.
    NodeModules,
    /// A `node_modules` entry leads there, as listed through the root
    /// holding that `node_modules`.
    Entry(PathBuf),
}

/// The roots outside the project the box `plan`, made from `facts`, reads
/// whole.
///
/// As the [module doc](self) says: where a symlinked `node_modules`
/// leads, but the main checkout's of the linked worktree the project is,
/// then each linked package, in the closure's order. None for an entry in
/// no project, whose box reads no closure.
pub fn outside_roots(plan: &BoxPlan, facts: &BoxFacts) -> Vec<OutsideRoot> {
    let exempt = matches!(
        facts.node_modules,
        NodeModules::Link {
            main_checkout: true,
            ..
        }
    );
    plan.node_modules_link()
        .filter(|_| !exempt)
        .map(|real| OutsideRoot {
            real: real.to_owned(),
            linked: LinkedAs::NodeModules,
        })
        .into_iter()
        .chain(
            plan.bounded()
                .then_some(&facts.linked)
                .into_iter()
                .flatten()
                .map(|linked| OutsideRoot {
                    real: linked.real.clone(),
                    linked: LinkedAs::Entry(linked.entry.clone()),
                }),
        )
        .collect()
}

/// Why the run is refused for a root outside the project.
#[derive(Debug, thiserror::Error)]
pub enum AcceptanceRefusal {
    /// A root holds the home directory, which is never accepted.
    #[error("{} holds the home directory, {}", root.real.display(), home.display())]
    HoldsHome {
        /// The root.
        root: OutsideRoot,
        /// The home directory, its real path.
        home: PathBuf,
    },
    /// Neither `XDG_STATE_HOME` nor `HOME` is an absolute path, so there's no
    /// store.
    #[error("there's no acceptance store: neither XDG_STATE_HOME nor HOME is an absolute path")]
    NoStore {
        /// The roots.
        roots: Vec<OutsideRoot>,
    },
    /// The project's key can't be read.
    #[error("the project's key, {}: {error}", root.display())]
    Key {
        /// The project's root.
        root: PathBuf,
        /// Why.
        error: KeyError,
        /// The roots.
        roots: Vec<OutsideRoot>,
    },
    /// The store can't be read.
    #[error("{error}")]
    Store {
        /// Why.
        error: StoreError,
        /// The roots.
        roots: Vec<OutsideRoot>,
    },
    /// These roots aren't accepted for the project.
    #[error("not accepted: {}", roots.iter().map(|root| root.real.display().to_string()).collect::<Vec<_>>().join(", "))]
    Unaccepted {
        /// The roots.
        roots: Vec<OutsideRoot>,
    },
}

impl AcceptanceRefusal {
    /// Whether it's the caller's to change, not a failure to read.
    pub const fn is_refusal(&self) -> bool {
        match self {
            Self::HoldsHome { .. } | Self::NoStore { .. } | Self::Unaccepted { .. } => true,
            Self::Key { error, .. } => error.is_refusal(),
            Self::Store { error, .. } => error.is_refusal(),
        }
    }
}

/// The root of `roots` that holds `home`, the home directory as `HOME`
/// names it.
///
/// Compared by its real path, returned with that path; none where `HOME`
/// isn't an absolute path or where there are no roots. Unsetting `HOME`
/// passes it over, the user's choice.
pub fn holding_home<'a>(
    roots: &'a [OutsideRoot],
    home: Option<&OsStr>,
) -> Option<(&'a OutsideRoot, PathBuf)> {
    let home = Path::new(home?);
    if roots.is_empty() || !home.is_absolute() {
        return None;
    }
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
    roots
        .iter()
        .find(|root| home.starts_with(&root.real))
        .map(|root| (root, home.clone()))
}

/// Checks that the project at `root`, a real path, may read `roots`.
///
/// `roots` are the roots outside it its box reads ([`outside_roots`]),
/// checked as the [module doc](self) says by the store in `store_dir`
/// ([`crate::accepted::store_dir`]), with `home`, the home directory as
/// `HOME` names it.
///
/// # Errors
///
/// Returns the [`AcceptanceRefusal`], the first met.
pub fn check_accepted(
    root: &Path,
    roots: Vec<OutsideRoot>,
    home: Option<&OsStr>,
    store_dir: Option<&Path>,
) -> Result<(), AcceptanceRefusal> {
    if roots.is_empty() {
        return Ok(());
    }
    if let Some((held, home)) = holding_home(&roots, home) {
        return Err(AcceptanceRefusal::HoldsHome {
            root: held.clone(),
            home,
        });
    }
    let Some(store_dir) = store_dir else {
        return Err(AcceptanceRefusal::NoStore { roots });
    };
    let key = match project_key(root) {
        Ok(key) => key,
        Err(error) => {
            return Err(AcceptanceRefusal::Key {
                root: root.to_owned(),
                error,
                roots,
            });
        }
    };
    let store = match read_store(store_dir) {
        Ok(store) => store,
        Err(error) => return Err(AcceptanceRefusal::Store { error, roots }),
    };
    let unaccepted: Vec<OutsideRoot> = roots
        .into_iter()
        .filter(|outside| !store.accepts_read(&key, &outside.real))
        .collect();
    if unaccepted.is_empty() {
        Ok(())
    } else {
        Err(AcceptanceRefusal::Unaccepted { roots: unaccepted })
    }
}

/// What holds the store's directory in a run's box, refusing the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreHeld {
    /// A rule that writes, on the store's directory, a directory holding
    /// it, or one in it.
    Rule {
        /// The rule's absolute path.
        rule: PathBuf,
        /// What put it there.
        source: RuleSource,
        /// Whether the rule holds the store's directory (or is it), rather
        /// than lying in it.
        holds: bool,
    },
    /// The store's directory lies in a root the box reads: the project, or
    /// a root of the link closure.
    InRoot {
        /// The root.
        root: PathBuf,
    },
}

/// What holds `store`, the store's directory, in the box `plan`.
///
/// `store` is a real path ([`crate::accepted::real_store_dir`]) and `plan`
/// was made from `facts`; as the [module doc](self)'s hold-out says, it's
/// the first rule that writes and holds it or lies in it, else the first
/// root it lies in.
pub fn store_held(plan: &BoxPlan, facts: &BoxFacts, store: &Path) -> Option<StoreHeld> {
    let by_rule = plan.rules().iter().find_map(|rule| {
        if !rule.rights().writes() {
            return None;
        }
        let path = plan.rule_path(rule)?;
        let holds = store.starts_with(&path);
        let lies_in = path.starts_with(store);
        (holds || lies_in).then_some(StoreHeld::Rule {
            rule: path,
            source: rule.source,
            holds,
        })
    });
    by_rule.or_else(|| {
        // an entry in no project's box reads none of its root but what a
        // write flag names, a rule the search above holds
        std::iter::once(plan.root())
            .filter(|_| plan.bounded())
            .chain(plan.node_modules_link())
            .chain(
                plan.bounded()
                    .then_some(&facts.linked)
                    .into_iter()
                    .flatten()
                    .map(|linked| linked.real.as_path()),
            )
            .find(|root| store.starts_with(root))
            .map(|root| StoreHeld::InRoot {
                root: root.to_owned(),
            })
    })
}

/// Whether the store's directory needs resolving to hold it out of the
/// box `plan`, whose roots outside the project are `roots`.
///
/// It does where the plan has a rule that writes, but the private
/// directory's, a fresh directory of gro's, which holds no store and from
/// which the run reaches nothing beside it, and `/dev/null`'s, or there's a
/// root outside to accept.
///
/// A run with neither can't write the store and doesn't read it, so it
/// pays nothing for the store; a store lying in its project, or in its
/// root as an entry in no project, isn't flagged then. That clause of the
/// hold-out is an alarm about a store a repo's files could decide, read by
/// other runs, not a protection of this one.
pub fn store_may_be_held(plan: &BoxPlan, roots: &[OutsideRoot]) -> bool {
    // `/dev/null`, the one device written, holds no directory
    !roots.is_empty()
        || plan.rules().iter().any(|rule| {
            rule.rights().writes()
                && rule.source != RuleSource::Device
                && plan.rule_path(rule).is_some()
        })
}

/// Why the roots outside a project couldn't be found.
#[derive(Debug, thiserror::Error)]
pub enum OutsideRootsError {
    /// The project couldn't be read.
    #[error("the project at {}, which the kernel box reads to plan its rules, can't be read: {source}", root.display())]
    Facts {
        /// The project's root.
        root: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The box refuses the project as it is.
    #[error("{0}")]
    Plan(PlanRefusal),
}

/// The roots outside the project at `root`, a real path, that every boxed
/// run of it reads ([`outside_roots`]).
///
/// Its box is planned as a run that starts no program and is granted
/// nothing plans it: what the closure reaches doesn't hang on the run.
///
/// # Errors
///
/// Returns why the project can't be read, or what the box refuses of it
/// (a `node_modules` symlink leading anywhere but another checkout's
/// `node_modules`).
pub fn project_outside_roots(root: &Path) -> Result<Vec<OutsideRoot>, OutsideRootsError> {
    let inputs = BoxInputs {
        root: root.to_owned(),
        ..BoxInputs::default()
    };
    let facts = BoxFacts::read(&inputs).map_err(|source| OutsideRootsError::Facts {
        root: root.to_owned(),
        source,
    })?;
    let plan = BoxPlan::for_run(&inputs, &facts).map_err(OutsideRootsError::Plan)?;
    Ok(outside_roots(&plan, &facts))
}

/// Why `roots` couldn't be accepted for a project.
#[derive(Debug, thiserror::Error)]
pub enum AcceptError {
    /// A root holds the home directory, which is never accepted.
    #[error("{} holds the home directory, {}", root.real.display(), home.display())]
    HoldsHome {
        /// The root.
        root: OutsideRoot,
        /// The home directory, its real path.
        home: PathBuf,
    },
    /// A root's path isn't UTF-8, which the store can't hold.
    #[error("{} isn't UTF-8, which the store can't hold", root.real.display())]
    NotUtf8 {
        /// The root.
        root: OutsideRoot,
    },
    /// The project's key can't be read.
    #[error("the project's key, {}: {error}", root.display())]
    Key {
        /// The project's root.
        root: PathBuf,
        /// Why.
        error: KeyError,
    },
    /// The store can't be read or written.
    #[error("{0}")]
    Store(StoreError),
}

impl AcceptError {
    /// Whether it's the caller's to change, not a failure to read or write.
    pub const fn is_refusal(&self) -> bool {
        match self {
            Self::HoldsHome { .. } | Self::NotUtf8 { .. } => true,
            Self::Key { error, .. } => error.is_refusal(),
            Self::Store(error) => error.is_refusal(),
        }
    }
}

/// Accepts `roots` for the project at `root` in the store in `store_dir`.
///
/// `roots` are the roots outside the project, `root` a real path
/// ([`project_outside_roots`]), and `home` the home directory as `HOME`
/// names it. Returns those it hadn't accepted, in `roots`' order: none
/// written where none is new.
///
/// # Errors
///
/// Returns why: a root holding the home directory, or whose path isn't
/// UTF-8, the project's key unread, or the store unread or unwritten.
pub fn accept_roots(
    root: &Path,
    roots: Vec<OutsideRoot>,
    home: Option<&OsStr>,
    store_dir: &Path,
) -> Result<Vec<OutsideRoot>, AcceptError> {
    if let Some((held, home)) = holding_home(&roots, home) {
        return Err(AcceptError::HoldsHome {
            root: held.clone(),
            home,
        });
    }
    if let Some(root) = roots.iter().find(|root| root.real.to_str().is_none()) {
        return Err(AcceptError::NotUtf8 { root: root.clone() });
    }
    if roots.is_empty() {
        return Ok(roots);
    }
    let key = project_key(root).map_err(|error| AcceptError::Key {
        root: root.to_owned(),
        error,
    })?;
    update_store(store_dir, |store| {
        let new: Vec<OutsideRoot> = roots
            .into_iter()
            .filter(|outside| !store.accepts_read(&key, &outside.real))
            .collect();
        let dirs: Vec<String> = new
            .iter()
            .filter_map(|outside| outside.real.to_str().map(str::to_owned))
            .collect();
        if !new.is_empty() {
            store.accept_read(&key, &dirs);
        }
        let changed = !new.is_empty();
        (new, changed)
    })
    .map_err(AcceptError::Store)
}

/// Revokes everything the store in `store_dir` accepts for the project at
/// `root`, a real path, returning whether it accepted anything.
///
/// Where it accepted nothing it writes nothing, so no store's directory or
/// lock file is made for it.
///
/// # Errors
///
/// Returns why the store can't be read or written. A root whose path
/// isn't UTF-8 has nothing accepted, which the store can't hold.
pub fn revoke_project(root: &Path, store_dir: &Path) -> Result<bool, StoreError> {
    let Some(root) = root.to_str() else {
        return Ok(false);
    };
    // nothing to revoke writes nothing, the store's directory and lock file
    // included
    if !read_store(store_dir)?
        .projects
        .iter()
        .any(|project| project.root == root)
    {
        return Ok(false);
    }
    update_store(store_dir, |store| {
        let revoked = store.revoke(root);
        (revoked, revoked)
    })
}
