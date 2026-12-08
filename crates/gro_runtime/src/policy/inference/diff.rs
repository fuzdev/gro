//! The diff of what the entries reach against what the policy file accepts.
//!
//! It sorts the packages that need what the file doesn't accept them, what it
//! accepts that nothing reached needs, and the tasks it lists that are gone.

use std::path::{Path, PathBuf};

use super::{Chain, Inference, Need, Needs};
use crate::policy::listing::{Listed, Unnamed};
use crate::policy::{
    AcceptedPackage, CAPABILITIES, Capabilities, Installed, Unnameable, check_nameable,
    is_acceptable,
};
use crate::resolver::{Capability, SourceTree};

/// A package the entries reach that needs what the file doesn't accept it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsAcceptance {
    /// Its name: its entry's in the policy file where it has one.
    pub name: String,
    /// Its real root.
    pub root: PathBuf,
    /// What it needs and isn't accepted, with the chains that reached it.
    pub needs: Needs,
    /// Why no entry can name it, where none can.
    pub unnameable: Option<Unnameable>,
}

/// A project's policy file against what gro runs from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyDiff {
    /// Packages reached that need what the file doesn't accept them and an
    /// entry of it could: a kind a package can be accepted, of a copy an
    /// entry can name, by name, then root.
    pub needs_acceptance: Vec<NeedsAcceptance>,
    /// Packages reached that need what no edit to the file accepts: a kind
    /// no package can be accepted yet, a host module not on gro yet, or
    /// anything of a copy no entry can name, by name, then root.
    pub cannot_accept: Vec<NeedsAcceptance>,
    /// What the file accepts that nothing gro runs needs, by name, with
    /// why.
    pub unneeded: Vec<(Listed, Unnamed)>,
    /// The listed tasks with no file there.
    pub gone_tasks: Vec<String>,
}

impl PolicyDiff {
    /// Whether the file accepts what the packages reached need and nothing
    /// more, and lists no task that's gone.
    pub const fn matches(&self) -> bool {
        self.needs_acceptance.is_empty()
            && self.cannot_accept.is_empty()
            && self.unneeded.is_empty()
            && self.gone_tasks.is_empty()
    }
}

/// Sorts `inference`, of the project at `project`, a real path, against
/// `packages`, those its policy file accepts. `tree` is read for whether an
/// entry can name a package no entry names.
pub fn diff(
    tree: &impl SourceTree,
    project: &Path,
    packages: &[AcceptedPackage],
    inference: &Inference,
) -> PolicyDiff {
    let mut needs_acceptance = Vec::new();
    let mut cannot_accept = Vec::new();
    for package in &inference.packages {
        let entry = packages
            .iter()
            .find(|accepted| accepted.is_at(&package.root));
        let accepted =
            |capability: Capability| entry.is_some_and(|entry| entry.accepted.accepts(capability));
        let unaccepted = package
            .needs
            .capabilities
            .iter()
            .any(|capability| !accepted(capability));
        if !unaccepted && package.needs.unbuilt.is_empty() {
            continue;
        }
        let unnameable = match entry {
            Some(_) => None,
            None => check_nameable(tree, project, &package.name, &package.root).err(),
        };
        let mut clearable = Needs::default();
        let mut uncleared = Needs::default();
        for capability in package.needs.capabilities.iter() {
            if accepted(capability) {
                continue;
            }
            let need = Need::Grant(capability);
            let sorted = if is_acceptable(capability) && unnameable.is_none() {
                &mut clearable
            } else {
                &mut uncleared
            };
            sorted.add(need, || chain_of(&package.needs, need));
        }
        for stem in &package.needs.unbuilt {
            let need = Need::Unbuilt(stem);
            uncleared.add(need, || chain_of(&package.needs, need));
        }
        let name = entry.map_or_else(|| package.name.clone(), |entry| entry.name.clone());
        for (needs, sorted) in [
            (clearable, &mut needs_acceptance),
            (uncleared, &mut cannot_accept),
        ] {
            if !needs.is_empty() {
                sorted.push(NeedsAcceptance {
                    name: name.clone(),
                    root: package.root.clone(),
                    needs,
                    unnameable: unnameable.clone(),
                });
            }
        }
    }
    needs_acceptance.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    cannot_accept.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    let mut unneeded = Vec::new();
    for package in packages {
        let needed = inference
            .packages
            .iter()
            .find(|inferred| package.is_at(&inferred.root))
            .map_or_else(Capabilities::default, |inferred| {
                inferred.needs.capabilities
            });
        let unnamed: Capabilities = CAPABILITIES
            .into_iter()
            .filter(|capability| {
                package.accepted.accepts(*capability) && !needed.contains(*capability)
            })
            .collect();
        if unnamed.is_empty() {
            continue;
        }
        let why = match &package.installed {
            Installed::Nowhere => Unnamed::NotInstalled,
            Installed::Unread(kind) => Unnamed::Unread(kind.clone()),
            Installed::At(_) => Unnamed::Read,
        };
        unneeded.push((
            Listed {
                name: package.name.clone(),
                capabilities: unnamed,
            },
            why,
        ));
    }
    unneeded.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    PolicyDiff {
        needs_acceptance,
        cannot_accept,
        unneeded,
        gone_tasks: inference.gone_tasks.clone(),
    }
}

/// The chain that reached `need` in `needs`, empty where none did.
fn chain_of(needs: &Needs, need: Need) -> Chain {
    needs
        .chain(need)
        .cloned()
        .unwrap_or_else(|| Chain::of_static([]))
}
