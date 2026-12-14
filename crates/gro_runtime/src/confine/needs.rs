//! What a program needs from outside the project wherever a run may start
//! it.
//!
//! The grants table's program-needs section ([`ProgramNeeds`]), which rows
//! apply to a run ([`RunNeeds`]), and what cargo and rustup read for the box
//! (`cargo_reads`, `rustup_reads`); git's reads are `git.rs`'s.
//!
//! **The rows.** Each is keyed by the program it's for, and applies to a
//! program the run grants by that name (`git`, `cargo`), or to one found on
//! `PATH` whose pinned file is that program whatever name it's granted as
//! (`rustup`, whose proxies `cargo` and `rustc` are links to it, or hard
//! links beside it); never to one granted by a path (`./tools/cargo`) or
//! found beneath an exec root. A command of Gro's takes the reads of a row
//! marked `run_by_tools` whenever it may start any program, since its tools run
//! that one (git, which a test starts). A row applying to a program lets
//! its `pass_env` name the row's variables with no `--allow-run-env=`, lets
//! its box execute what it writes where the row says so (cargo's build
//! scripts and test binaries, in the directories `--allow-run-write=` names
//! for it), and has the box read what the program reads outside the
//! project, run-wide: every program's box reads what the run's does.
//!
//! **Cargo** reads its config files, `.cargo/config.toml` and the legacy
//! `.cargo/config` in every directory above the project's root and in its
//! home, and its home's `registry` and `git` directories, its caches of
//! the crates and git repositories it builds from, read only, so the run
//! rewrites no crate source a build outside it reads. Its home is
//! `CARGO_HOME` where that is set and absolute, and `~/.cargo` beside it,
//! which a program reads when the variable doesn't reach it. The rest of
//! its home is left out: `credentials.toml` holds registry tokens, and so
//! can `CARGO_*`, which no row passes. Each config file is held to a
//! regular file by its real path and opened without waiting, so a FIFO
//! planted at one, or a device, is refused before the box naming it,
//! rather than waited on; nothing is read from it. Cargo's `include` key
//! names more files, which the box doesn't read: cargo fails on one it
//! can't read, naming it, whether or not it's marked `optional`.
//!
//! **Rustup** reads its `settings.toml` and executes its `toolchains`, in
//! `RUSTUP_HOME` where that is set and absolute and in `~/.rustup`, and a
//! `rust-toolchain.toml` or legacy `rust-toolchain` above the project's
//! root picks the toolchain, so each is read as cargo's config files are:
//! rustup falls back to its default toolchain on one it can't read, with
//! no word, as cargo skips a legacy `config` it can't. The toolchains are
//! executed by the boxes of the programs the rustup row applies to alone.
//!
//! **What a link may choose.** A repository can hold the project in a
//! directory of its own, and then it writes the files above the project
//! too, so no link it can commit picks what the box reads. A file found
//! above the project, itself or its `.cargo` a link, must lead within
//! the directory there that holds it. And no path read, one of the
//! program's homes included, leads out of the project or a directory
//! above it (but `/` and those that are or hold the home directory, the
//! user's own) by a link in it, as a config of the user's that links
//! into a dotfiles repository could, or a `CARGO_HOME` in the
//! repository. A `HOME` in a repository holding the project is read as
//! the user's own, as git's reads take it, so that repository's links
//! lead its files anywhere. The program's own home is the user's, so
//! its files may link elsewhere, and one met above the project is read
//! as the home's. A directory that is or holds the home directory is
//! refused, since a rule on it would read all of it. Each refusal names
//! the path and its fix ([`NeedFaultWhy`]). What a link within the
//! repository leads to there is read, an untracked file among it.
//!
//! Kind: the rows are facts the box's rules are derived from, part of its
//! boundary, held by the kernel's rules and gro's native checks of the
//! run's own spawns and reads. Their adversary is code a program runs (a
//! build script, a proc macro, a test) and the run's own code; the asset is
//! the rest of the home directory. What defeats them: code cargo builds is
//! code reading what cargo's box reads, every config file, cache, and
//! toolchain above among it, and a registry token the user put in a config
//! file rather than `credentials.toml` is read with it, the same class as
//! a token in git's home config; a config or toolchain file a process
//! outside the run changes between the read here and the box's opening.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::git::{OpenFault, follows_link_in, open_regular};
use super::plan::RuleSource;
use crate::EnvPattern;
use crate::verb::table::{BUILTIN_GRANTS_JSON, TableError, literal_true};

/// A program the grants table's program-needs section has a row for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeededProgram {
    /// `git`: its home config and the project's git directories
    /// (`git.rs`).
    Git,
    /// `cargo`: its config files and its home's caches (`cargo_reads`).
    Cargo,
    /// `rustup`, whose proxies run as `cargo` and `rustc`: its settings,
    /// its toolchains, and the toolchain files above the project
    /// (`rustup_reads`).
    Rustup,
}

impl NeededProgram {
    /// The program's name, as a row's key and a refusal spell it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Cargo => "cargo",
            Self::Rustup => "rustup",
        }
    }

    /// What a run that takes its row is granted, as a refusal says it.
    const fn granted(self) -> &'static str {
        match self {
            Self::Rustup => "a program of rustup's",
            Self::Git | Self::Cargo => self.name(),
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
    /// Whether its program's box executes what it writes where
    /// `--allow-run-write=` names directories for it.
    #[serde(default, deserialize_with = "literal_true")]
    pub execute_writes: bool,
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
    /// Whether its box executes what it writes.
    pub execute_writes: bool,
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
                    need.execute_writes |= row.execute_writes;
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

    /// Whether the box of the program granted as `name` executes what it
    /// writes.
    pub fn executes_writes(&self, name: &str) -> bool {
        self.programs
            .get(name)
            .is_some_and(|need| need.execute_writes)
    }

    /// Whether the box of the program granted as `name` executes rustup's
    /// toolchains.
    pub fn executes_toolchains(&self, name: &str) -> bool {
        self.programs
            .get(name)
            .is_some_and(|need| need.rows.contains(&NeededProgram::Rustup))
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

/// Why what cargo or rustup reads can't be read for the box.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "the kernel box can't read what {name} reads outside the project: {path} {why}. A run granted \
     {granted} is refused, since {name} could skip the file without a word: {fix}",
    name = .program.name(),
    path = .path.display(),
    why = .why.text(),
    granted = .program.granted(),
    fix = .why.fix()
)]
pub struct NeedFault {
    /// The program whose read it's in.
    pub program: NeededProgram,
    /// The file or directory, as the program names it.
    pub path: PathBuf,
    /// What's wrong.
    pub why: NeedFaultWhy,
}

/// What's wrong with a path cargo or rustup reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeedFaultWhy {
    /// It isn't a regular file: a FIFO, a device, a directory.
    NotRegular,
    /// It can't be opened.
    Unopenable,
    /// It leads out of the project through a link in the project.
    LeavesProject,
    /// It's above the project and leads out of the directory there that
    /// holds it.
    LeavesItsDirectory,
    /// It leads into this directory above the project and out of it again,
    /// through a link in it.
    LeavesDirectoryAbove(PathBuf),
    /// It's a directory's, and leads to one that is or holds the home
    /// directory.
    HoldsHome,
}

impl NeedFaultWhy {
    /// What's wrong, after the path.
    fn text(&self) -> Cow<'static, str> {
        match self {
            Self::NotRegular => OpenFault::NotRegular.why().into(),
            Self::Unopenable => OpenFault::Unopenable.why().into(),
            Self::LeavesProject => "leads out of the project through a link in it".into(),
            Self::LeavesItsDirectory => {
                "links out of the directory above the project that holds it".into()
            }
            Self::LeavesDirectoryAbove(above) => format!(
                "leads out of {}, above the project, through a link in it",
                above.display()
            )
            .into(),
            Self::HoldsHome => "leads to a directory that is or holds the home directory".into(),
        }
    }

    /// What fixes it.
    const fn fix(&self) -> &'static str {
        match self {
            Self::NotRegular => "replace or remove it",
            Self::Unopenable => "make it readable, or remove it",
            Self::LeavesProject | Self::LeavesDirectoryAbove(_) => {
                "put the file or directory itself there"
            }
            Self::LeavesItsDirectory => "put the file itself there",
            Self::HoldsHome => "point it at a directory of its own",
        }
    }
}

impl From<OpenFault> for NeedFaultWhy {
    fn from(fault: OpenFault) -> Self {
        match fault {
            OpenFault::Unopenable => Self::Unopenable,
            OpenFault::NotRegular => Self::NotRegular,
        }
    }
}

/// The process inputs a program's home reads depend on.
#[derive(Debug, Clone, Copy)]
pub(super) struct NeedInputs<'a> {
    /// The project's root, a real path.
    pub root: &'a Path,
    /// `HOME`, absolute, if it's set.
    pub home: Option<&'a Path>,
    /// The program's home variable (`CARGO_HOME`, `RUSTUP_HOME`), absolute,
    /// if it's set.
    pub program_home: Option<&'a Path>,
}

/// What a program's home holds that the box reads, each by its real path,
/// with its rule's source.
pub(super) type NeedReads = Vec<(PathBuf, RuleSource)>;

/// What cargo reads outside the project, each that exists: the config
/// files above the root and in each home, then each home's `registry` and
/// `git`, `CARGO_HOME`'s first.
///
/// # Errors
///
/// Returns the first [`NeedFault`]: a path a link of the project's, or of a
/// repository holding it, leads away ([`Found::real`], [`Found::above`]), a
/// config file that isn't a regular file or can't be opened, or a cache
/// directory that is or holds the home directory.
pub(super) fn cargo_reads(inputs: &NeedInputs<'_>) -> Result<NeedReads, NeedFault> {
    let homes = homes(inputs, ".cargo");
    let mut found = Found::new(NeededProgram::Cargo, inputs, &homes);
    for ancestor in inputs.root.ancestors().skip(1) {
        for name in CARGO_CONFIGS {
            let path = ancestor.join(".cargo").join(name);
            found.above(ancestor, &path, RuleSource::CargoConfig)?;
        }
    }
    for home in &homes {
        for name in CARGO_CONFIGS {
            found.file(&home.join(name), RuleSource::CargoConfig)?;
        }
    }
    for home in &homes {
        for name in ["registry", "git"] {
            found.dir(&home.join(name), RuleSource::CargoCache)?;
        }
    }
    Ok(found.reads)
}

/// What rustup reads outside the project, each that exists: the toolchain
/// files above the root, then each home's `settings.toml` and
/// `toolchains`, `RUSTUP_HOME`'s first.
///
/// # Errors
///
/// Returns the first [`NeedFault`], as [`cargo_reads`] does.
pub(super) fn rustup_reads(inputs: &NeedInputs<'_>) -> Result<NeedReads, NeedFault> {
    let homes = homes(inputs, ".rustup");
    let mut found = Found::new(NeededProgram::Rustup, inputs, &homes);
    for ancestor in inputs.root.ancestors().skip(1) {
        for name in ["rust-toolchain.toml", "rust-toolchain"] {
            found.above(ancestor, &ancestor.join(name), RuleSource::RustupConfig)?;
        }
    }
    for home in &homes {
        found.file(&home.join("settings.toml"), RuleSource::RustupConfig)?;
    }
    for home in &homes {
        found.dir(&home.join("toolchains"), RuleSource::RustupToolchains)?;
    }
    Ok(found.reads)
}

/// Cargo's config files in a `.cargo` directory or its home, the legacy
/// name too, which cargo skips with no word where it can't read it.
const CARGO_CONFIGS: [&str; 2] = ["config.toml", "config"];

/// A program's homes: its variable's, then `default` in the home
/// directory, which a program reads when the variable doesn't reach it,
/// each once.
fn homes(inputs: &NeedInputs<'_>, default: &str) -> Vec<PathBuf> {
    let mut homes: Vec<PathBuf> = inputs
        .program_home
        .map(Path::to_owned)
        .into_iter()
        .collect();
    if let Some(home) = inputs.home {
        let default = home.join(default);
        if !homes.contains(&default) {
            homes.push(default);
        }
    }
    homes
}

/// The reads found so far, each once.
struct Found {
    /// The program they're for.
    program: NeededProgram,
    /// The project's root, a real path.
    root: PathBuf,
    /// The directories a repository holding the project may write whole, the
    /// innermost first: the root and each directory above it but `/` and
    /// those that are or hold the home directory.
    trees: Vec<PathBuf>,
    /// The home directory's real path, if it has one, which no directory
    /// read may be or hold.
    home: Option<PathBuf>,
    /// The real paths of the program's homes.
    homes: Vec<PathBuf>,
    /// The reads, in the order met.
    reads: NeedReads,
}

impl Found {
    /// None found yet for `program`, whose homes are `homes`.
    fn new(program: NeededProgram, inputs: &NeedInputs<'_>, homes: &[PathBuf]) -> Self {
        let home = inputs
            .home
            .and_then(|home| std::fs::canonicalize(home).ok());
        let trees = inputs
            .root
            .ancestors()
            .filter(|dir| {
                dir.parent().is_some() && !home.as_ref().is_some_and(|home| home.starts_with(dir))
            })
            .map(Path::to_owned)
            .collect();
        Self {
            program,
            root: inputs.root.to_owned(),
            trees,
            home,
            homes: homes
                .iter()
                .filter_map(|home| std::fs::canonicalize(home).ok())
                .collect(),
            reads: Vec::new(),
        }
    }

    /// The fault at `path` for `why`.
    fn fault(&self, path: &Path, why: NeedFaultWhy) -> NeedFault {
        NeedFault {
            program: self.program,
            path: path.to_owned(),
            why,
        }
    }

    /// `path`'s real path, none when it resolves to nothing, as the
    /// program finds it outside the box too.
    ///
    /// # Errors
    ///
    /// Returns the fault when it leads out of one of `trees` by a link in
    /// it, which may be a repository's to commit, whoever made the path, as
    /// when a config in the home directory links into a dotfiles repository
    /// holding the project. A path that climbs out by `..`, like a
    /// `CARGO_HOME` of `$PWD/../cargo`, follows no link there.
    fn real(&self, path: &Path) -> Result<Option<PathBuf>, NeedFault> {
        let Ok(real) = std::fs::canonicalize(path) else {
            return Ok(None);
        };
        match self
            .trees
            .iter()
            .find(|tree| !real.starts_with(tree) && follows_link_in(path, tree))
        {
            None => Ok(Some(real)),
            Some(tree) if *tree == self.root => Err(self.fault(path, NeedFaultWhy::LeavesProject)),
            Some(tree) => Err(self.fault(path, NeedFaultWhy::LeavesDirectoryAbove(tree.clone()))),
        }
    }

    /// Adds the regular file at `path`, beneath `above`, a directory above
    /// the project, a real path, as [`Found::file`] does; one in a home of
    /// the program's is passed over, read with the home's.
    ///
    /// # Errors
    ///
    /// Returns the fault when it leads out of `above`, whatever `above` is:
    /// a repository holding the project writes the files above it, so a
    /// link it commits there, the file's or its directory's, would choose
    /// what the box reads.
    fn above(&mut self, above: &Path, path: &Path, source: RuleSource) -> Result<(), NeedFault> {
        let in_home = path
            .parent()
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .is_some_and(|dir| self.homes.contains(&dir));
        if in_home {
            return Ok(());
        }
        if std::fs::canonicalize(path).is_ok_and(|real| !real.starts_with(above)) {
            return Err(self.fault(path, NeedFaultWhy::LeavesItsDirectory));
        }
        self.file(path, source)
    }

    /// Adds the regular file at `path`, by its real path, when anything
    /// is there.
    fn file(&mut self, path: &Path, source: RuleSource) -> Result<(), NeedFault> {
        if let Some(real) = self.real(path)? {
            open_regular(&real).map_err(|fault| self.fault(path, fault.into()))?;
            self.add(real, source);
        }
        Ok(())
    }

    /// Adds the directory at `path`, by its real path, when it is one;
    /// nothing for anything else, which the program fails on itself.
    fn dir(&mut self, path: &Path, source: RuleSource) -> Result<(), NeedFault> {
        let Some(real) = self.real(path)?.filter(|real| real.is_dir()) else {
            return Ok(());
        };
        if self
            .home
            .as_ref()
            .is_some_and(|home| home.starts_with(&real))
        {
            return Err(self.fault(path, NeedFaultWhy::HoldsHome));
        }
        self.add(real, source);
        Ok(())
    }

    /// Adds `real` once.
    fn add(&mut self, real: PathBuf, source: RuleSource) {
        if !self.reads.iter().any(|(held, _)| *held == real) {
            self.reads.push((real, source));
        }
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
