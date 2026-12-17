//! A model of what a planned box grants at a path, for the tests.
//!
//! The plan's properties (`tests/properties.rs`) assert the box's promises of
//! it over a product of instances ([`instance`]) and hold it to the box's
//! exact list ([`listed`]), written from each instance alone; `gro_cli`'s
//! `run_box` holds the kernel to the same list for a sample of the same
//! instances, laid out on disk, so the properties stand on a model the
//! kernel agrees with by way of the list.
//!
//! The rights at a path are the union of the rights of every rule on it or
//! a directory above it, as Landlock grants: over the run's rules for the
//! run's box, and over `program_rights` of them for a program's. It reads a
//! rule's path and rights and nothing the plan derives from its rules
//! (`BoxPlan::holding`, the denied-write cause). It holds nothing of
//! Landlock's refer rule, so a move or link across rules is out of its
//! reach; it reads paths as written, so a symlink is followed by no rule of
//! it; it reads writing a file and making or removing an entry as one right,
//! as `Rights` groups them; and a program's own temporary directory, made at
//! its launch, is in no plan. A program's rights come from the same
//! `program_rights` its box is built with, a derivation the list, which
//! doesn't call it, checks.

pub mod instance;
pub mod listed;

use std::path::{Path, PathBuf};

use super::plan::{Anchor, BoxPlan, Opening, RuleSource};
use super::program::{ProgramWrites, program_rights};
use super::rules::Rights;

/// A plan's rules, each by its path, why it's there, and what it grants.
#[derive(Debug)]
pub struct Model {
    rules: Vec<(PathBuf, RuleSource, Rights)>,
}

impl Model {
    /// The model of `plan`, whose private directory is at `private`, the
    /// one rule with no path of its own.
    ///
    /// # Panics
    ///
    /// Panics when another rule has no path, which the plan never makes, or a
    /// rule lies beneath the private directory rather than on it.
    pub fn of(plan: &BoxPlan, private: &Path) -> Self {
        let rules = plan
            .rules()
            .iter()
            .map(|rule| {
                let path = plan.rule_path(rule).unwrap_or_else(|| {
                    assert!(
                        matches!(
                            &rule.opening,
                            Opening::Beneath {
                                anchor: Anchor::PrivateTemp,
                                path,
                                ..
                            } if path == Path::new(".")
                        ),
                        "a rule with no path but the private directory's own"
                    );
                    private.to_owned()
                });
                (path, rule.source, rule.rights())
            })
            .collect();
        Self { rules }
    }

    /// What the run's box grants at `path`.
    pub fn run(&self, path: &Path) -> Rights {
        self.rights_at(path, |_, rights| Some(rights))
    }

    /// What the box of a program that writes `writes` grants at `path`.
    pub fn program(&self, writes: ProgramWrites, path: &Path) -> Rights {
        self.rights_at(path, |source, rights| {
            program_rights(source, rights, writes)
        })
    }

    /// The path of each of the run's rules that writes.
    pub fn writing_rules(&self) -> impl Iterator<Item = &Path> {
        self.rules
            .iter()
            .filter(|(_, _, rights)| rights.writes())
            .map(|(path, _, _)| path.as_path())
    }

    /// The union at `path` of each rule on it or a directory above it, as
    /// `subject` keeps the rule's rights.
    fn rights_at(
        &self,
        path: &Path,
        subject: impl Fn(RuleSource, Rights) -> Option<Rights>,
    ) -> Rights {
        self.rules
            .iter()
            .filter(|(rule, _, _)| path.starts_with(rule))
            .filter_map(|&(_, source, rights)| subject(source, rights))
            .fold(Rights::NONE, |all, rights| all | rights)
    }
}
