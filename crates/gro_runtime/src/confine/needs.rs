//! What a program needs from outside the project wherever a run may start
//! it.
//!
//! The grants table's program-needs section ([`ProgramNeeds`]) and which
//! rows apply to a run ([`RunNeeds`]).
//!
//! **The rows.** Each is keyed by the program it's for, and applies to a
//! program the run grants by that name (`git`), or to one found on `PATH`
//! whose pinned file is that program whatever name it's granted as; never
//! to one granted by a path (`./tools/git`) or found beneath an exec root.
//! A command of Gro's takes the reads of a row marked `run_by_tools` whenever it
//! may start any program, since its tools run that one (git, which a test
//! starts). A row applying to a program lets its `pass_env` name the row's
//! variables with no `--allow-run-env=`, and has the box read what the
//! program reads outside the project, run-wide: every program's box reads
//! what the run's does. Git's reads are `git.rs`'s.
//!
//! Kind: the rows are facts the box's rules are derived from, part of its
//! boundary, held by the kernel's rules and gro's native checks of the
//! run's own spawns and reads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::EnvPattern;
use crate::verb::table::{BUILTIN_GRANTS_JSON, TableError, literal_true};

/// A program the grants table's program-needs section has a row for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeededProgram {
    /// `git`: its home config and the project's git directories
    /// (`git.rs`).
    Git,
}

impl NeededProgram {
    /// The program's name, as a row's key spells it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
        }
    }
}

/// How a row finds the programs it applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedMatch {
    /// A program the run grants by the row's name.
    Name,
    /// A program found on `PATH` whose pinned file is the row's program, by
    /// name or as a hard link beside it (`is_program_file`).
    File,
}

/// A row of the program-needs section: the TS genfile's `program_needs`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramNeedRow {
    /// How it finds its programs.
    #[serde(rename = "match")]
    pub found: NeedMatch,
    /// Whether a command of Gro's takes it whenever it may start any
    /// program, since its tools run this one.
    #[serde(default, deserialize_with = "literal_true")]
    pub run_by_tools: bool,
    /// What its program's `pass_env` may name with no `--allow-run-env=`.
    #[serde(deserialize_with = "patterns")]
    pub pass_env: Vec<EnvPattern>,
}

/// The grants table's program-needs section, by program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct ProgramNeeds(pub BTreeMap<NeededProgram, ProgramNeedRow>);

/// What the program-needs rows give one program the run grants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramNeed {
    /// The rows that apply to it.
    pub rows: BTreeSet<NeededProgram>,
    /// What its `pass_env` may name with no flag, every row's.
    pub pass_env: Vec<EnvPattern>,
}

/// The program-needs rows that apply to a run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunNeeds {
    /// The rows whose reads the run's box reads, run-wide.
    pub reads: BTreeSet<NeededProgram>,
    /// What the rows give each program they apply to, by the name the run
    /// grants it as.
    pub programs: BTreeMap<String, ProgramNeed>,
}

impl ProgramNeeds {
    /// The section of the table the binary carries, the rest of it passed
    /// over: for `gro run`, which reads no other part of it.
    ///
    /// # Errors
    ///
    /// Returns why it isn't the section, as
    /// [`BuiltinGrantsTable::carried`](crate::verb::table::BuiltinGrantsTable::carried)
    /// does.
    pub fn carried() -> Result<Self, TableError> {
        #[derive(Deserialize)]
        struct Section {
            program_needs: ProgramNeeds,
        }
        serde_json::from_str::<Section>(BUILTIN_GRANTS_JSON)
            .map(|section| section.program_needs)
            .map_err(TableError::Json)
    }

    /// The rows that apply to a run granting `granted`, each program by
    /// the name it's granted as with its pinned file's real path where it
    /// pinned one, a command's tools taking the rows marked `run_by_tools` when
    /// `tools_start` says it may start any program.
    pub fn for_run<'a>(
        &self,
        granted: impl IntoIterator<Item = (&'a str, Option<&'a Path>)>,
        tools_start: bool,
    ) -> RunNeeds {
        let mut needs = RunNeeds::default();
        if tools_start {
            needs.reads.extend(
                self.0
                    .iter()
                    .filter(|(_, row)| row.run_by_tools)
                    .map(|(program, _)| *program),
            );
        }
        for (name, real) in granted {
            let mut need = ProgramNeed::default();
            for (program, row) in &self.0 {
                let applies = match row.found {
                    NeedMatch::Name => name == program.name(),
                    NeedMatch::File => {
                        !name.contains('/')
                            && real.is_some_and(|real| is_program_file(real, program.name()))
                    }
                };
                if applies {
                    need.rows.insert(*program);
                    need.pass_env.extend(row.pass_env.iter().cloned());
                }
            }
            if !need.rows.is_empty() {
                needs.reads.extend(need.rows.iter().copied());
                needs.programs.insert(name.to_owned(), need);
            }
        }
        needs
    }
}

impl RunNeeds {
    /// What the program granted as `name` may be passed with no flag.
    pub fn pass_env(&self, name: &str) -> &[EnvPattern] {
        self.programs
            .get(name)
            .map_or(&[], |need| need.pass_env.as_slice())
    }

    /// Whether the run's box reads what `program` reads.
    pub fn reads(&self, program: NeededProgram) -> bool {
        self.reads.contains(&program)
    }
}

/// Whether `real`, a pinned program's real path, is the program `name`:
/// its file is named so, or is a hard link of the file named so beside it,
/// as an installer that links its proxies makes them.
fn is_program_file(real: &Path, name: &str) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    if real.file_name().is_some_and(|file| file == name) {
        return true;
    }
    let Some(beside) = real.parent().map(|dir| dir.join(name)) else {
        return false;
    };
    match (std::fs::metadata(real), std::fs::metadata(beside)) {
        (Ok(this), Ok(that)) => {
            this.is_file() && this.dev() == that.dev() && this.ino() == that.ino()
        }
        _ => false,
    }
}

/// Reads a row's `pass_env`: names and `PREFIX_*` globs, as a program's
/// `pass_env` names them.
fn patterns<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EnvPattern>, D::Error> {
    Vec::<String>::deserialize(deserializer)?
        .iter()
        .map(|text| {
            EnvPattern::parse(text).map_err(|_| {
                serde::de::Error::custom(format!("`{text}` names no variable or namespace"))
            })
        })
        .collect()
}
