//! A suite: the declarative input to a run, read from a JSON file.
//!
//! A suite lists runtimes and workloads, and a run measures every pair of the
//! two, a *row*, but for a workload that names the runtimes it runs under.
//! Adding a workload or a runtime shim is a change to a suite
//! file and the scripts it names, never to the runner.
//!
//! ```json
//! {
//!   "name": "smoke",
//!   "version": 1,
//!   "samples": 4,
//!   "runtimes": [
//!     {"name": "node", "program": "node", "v8_args": ["-p", "process.versions.v8"]},
//!     {"name": "deno", "program": "deno", "args": ["run", {"file": "shims/deno.js"}]}
//!   ],
//!   "workloads": [{"name": "empty", "script": "empty.js", "warmup": 1}]
//! }
//! ```
//!
//! A row's command is the runtime's `program`, its `args`, its `cold` args
//! when the workload is cold, then the workload's `script`, or its `args`
//! where it runs a runtime's command rather than a file. Files (a
//! `{"file": …}` argument and every script) are relative to the suite file's
//! directory, which is also each command's working directory but for a
//! workload of `args`, and are passed to the runtime as absolute paths. A `program` containing a `/` is a file
//! too; any other is looked up on `PATH`.
//!
//! A `program` names the real executable, not a script wrapping it (a file
//! starting with `#!`), which the run refuses: the hash would name the wrapper,
//! not the runtime. A multi-call binary that dispatches on its name (a version
//! manager's shim) still works, since the run passes the `program` as written
//! as its `argv[0]`.
//!
//! Every command runs with a cleared environment holding only `PATH` and
//! `HOME`, plus what the suite sets for the runtime (its `env`, and its
//! `cold` env on a cold row), so nothing in the caller's environment
//! (`NODE_OPTIONS`, `DENO_DIR`, cargo's `LD_LIBRARY_PATH`) changes what a run
//! measures.
//!
//! A workload can name a `collection` of the corpora checkout the suite pins,
//! and the suite pins each collection its workloads name by that
//! collection's own tree id, so a corpora commit that leaves those
//! collections alone doesn't move the pin. The run writes a fresh copy of the
//! collection from its pinned tree, puts the
//! workload's script at the copy's root under its own file name, and runs it
//! from there ([`collection`](crate::collection)), so the script's relative
//! imports are relative to the copy (`./src/lib/array.ts`) and stay inside
//! the collection's own root. The command still runs from the suite file's
//! directory.
//!
//! A workload can instead name a `project`, a committed directory holding its
//! script and pinned by the hash of its files: the run writes a fresh copy
//! of it, refused when it hashes otherwise, with a generated `node_modules`
//! of stub packages and links to sibling checkouts
//! ([`project`](crate::project)), and runs the script from the copy.
//!
//! A workload of `args` runs from the root of its collection's or project's
//! copy, so the command it runs takes the copy for the project it's run in.
//! A collection's workloads can name the `node_modules` the run writes into
//! its copy ([`NodeModules`]), laid out as a real install's: stubs, and
//! installed packages copied whole, none a link.
//!
//! A runtime can read a file on stdin (`stdin`, opened fresh for each
//! process), and can say what its stdout holds (`stdout`): before any timed
//! sample, each row runs once, untimed, and must exit successfully with
//! stdout of that shape, or the run fails. A suite's `parity` names runtimes
//! whose stdout values must be equal on every workload, and its `gate` names
//! the rows judged against an incumbent; every other row is reported only.
//!
//! Every process of a runtime a run spawns has a deadline, the suite's
//! `timeout_ms` or two minutes: one still running past it is killed, and the
//! run fails.
//!
//! Everything runtime-specific (a flag, a variable, a shim file) sits in the
//! runtime's entry and counts against that runtime; workload scripts are web
//! standards only, run unmodified by every runtime, but for a workload of one
//! runtime's own API (an `fgro` builtin's import), which names the runtimes
//! it runs under.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::BenchError;

/// A suite file's contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    /// The suite's name, recorded with its version.
    pub name: String,
    /// Bumped whenever the workload set or a project's files change, since a
    /// score compares only within one version.
    pub version: u32,
    /// The timed samples per row (and for the noise row's copy), each a
    /// fresh process. Even, so the schedule's round pairs balance a linear
    /// drift across rows: exactly for a row's mean, approximately for its
    /// median.
    pub samples: NonZeroU32,
    /// The runtimes the workloads run under. The run's A/A noise row copies
    /// its first row: the first workload under the first runtime it runs
    /// under.
    pub runtimes: Vec<Runtime>,
    /// The workloads, each run by every runtime, or by the ones it names.
    pub workloads: Vec<Workload>,
    /// The corpora checkout the workloads' collections are copied from, each
    /// collection pinned: the run refuses a collection at another tree or
    /// with local changes, so a re-pin is a suite change, never a silent
    /// one.
    #[serde(default)]
    pub corpora: Option<CorporaPin>,
    /// Runtimes whose stdout values ([`Stdout`]) must be equal on every
    /// workload, checked on the untimed run before any sample: the run fails
    /// naming the workload and where the values first differ. Absent or
    /// empty serializes as no key, like every field added to the suite since
    /// the first record, so an older suite's config hash doesn't move.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parity: Vec<String>,
    /// The rows judged against an incumbent in the report. Without one, the
    /// report gates each `fgro` row against Node, where the suite has it;
    /// with one, only the rows it names, and every other row is reported
    /// only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<Gate>,
    /// Size limits, by runtime name, that fail a run crossing one before
    /// any sample ([`Budget`]). Left out of the config hash, since a limit
    /// changes nothing a run measures.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub budgets: BTreeMap<String, Budget>,
    /// Makes the suite a prices suite: every other runtime is a variant of
    /// the one it names, the default, with one of its defaults turned off,
    /// and the run prints what each costs ([`Prices`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prices: Option<Prices>,
    /// How long any one process of the run may take, in milliseconds,
    /// before it's killed and the run fails: every sample, warmup,
    /// correctness run, and probe. Absent, [`DEFAULT_TIMEOUT_MS`]. Left out
    /// of the config hash, since a deadline changes nothing a run measures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<NonZeroU64>,
}

/// The deadline on each process when a suite gives no `timeout_ms`: two
/// minutes, far past any startup a suite times, so only a hung process
/// reaches it.
pub const DEFAULT_TIMEOUT_MS: u64 = 120_000;

/// A runtime's size limits, each in bytes; a run whose runtime crosses one
/// fails before its samples, naming the budget, the size, and the limit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// The executable as installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The executable gzipped at gzip's default level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gzip_bytes: Option<u64>,
    /// The startup snapshot the run was given
    /// ([`RunContext::snapshot`](crate::run::RunContext::snapshot)), which a
    /// run without one fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_bytes: Option<u64>,
}

/// A prices suite's default: the runtime every other one is priced against.
///
/// Each other runtime is the default with one of its defaults
/// turned off (by a variable or a flag in its entry), named for that
/// default, and its price on a workload is the default's median less its
/// own: what keeping the default costs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    /// The runtime with every default on.
    pub default: String,
}

/// Which rows a suite judges, and against which runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// The incumbent each gated row is judged against, on the same workload.
    pub against: String,
    /// The runtimes judged.
    pub runtimes: Vec<String>,
    /// The workloads they're judged on; their other workloads are reported
    /// only.
    pub workloads: Vec<String>,
}

// TODO: a check of a failing envelope (exit 1, `ok: false` of a named kind),
// for the memory suite's large-`AggregateError` workload, once eval's
// uncaught-error report stops copying each member's message

/// What a runtime's stdout holds, checked on each row's untimed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stdout {
    /// One `fgro eval` envelope with `ok: true`; its value is the envelope's
    /// `value`.
    Envelope,
}

/// A corpora checkout, a clone of `fuzdev/corpora`, and the collections of it
/// the workloads read, each pinned,
/// `{"path": …, "collections": {"fuz_util": "<tree id>"}}`.
///
/// Only what a workload reads is pinned: a corpora commit that adds, renames,
/// or edits other collections leaves the suite valid. A workload's
/// `collection`, a copy written from the pinned tree, is the supported way to
/// read the corpora; a script that imports the corpora checkout by path reads
/// it unpinned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorporaPin {
    /// The checkout, relative to the suite file's directory.
    pub path: PathBuf,
    /// Each collection a workload names, by its directory name under
    /// `collections/`, with the tree id of that directory at `HEAD`
    /// (`git rev-parse HEAD:collections/<name>`): the bytes its workloads
    /// read, and the tree its copy is written from.
    pub collections: BTreeMap<String, String>,
}

/// A JS runtime and how to invoke it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    /// The name rows and the record use, unique in the suite.
    pub name: String,
    /// The executable: a path relative to the suite (when it contains a `/`)
    /// or a name looked up on `PATH`.
    pub program: String,
    /// Arguments before the workload's script, such as a subcommand or a
    /// shim.
    #[serde(default)]
    pub args: Vec<Arg>,
    /// Arguments that print the runtime's version as the first line of
    /// stdout.
    #[serde(default = "default_version_args")]
    pub version_args: Vec<String>,
    /// Arguments that print the runtime's V8 version, for runtimes on V8.
    #[serde(default)]
    pub v8_args: Option<Vec<String>>,
    /// Variables set for every process of the runtime, beside `PATH` and
    /// `HOME`, such as a switch keeping background work out of the samples.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// How the runtime runs a cold workload. Required when it runs one, so
    /// each runtime states how it goes cold.
    #[serde(default)]
    pub cold: Option<Cold>,
    /// A file every process of the runtime reads on stdin, hashed as an
    /// artifact and opened fresh for each process before its timed span.
    /// Absent, stdin is the null device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdin: Option<FileArg>,
    /// What the runtime's stdout holds, checked once per row before the
    /// samples. Absent, only the exit status is checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout: Option<Stdout>,
    /// Another install this runtime's rows copy packages from: a package a
    /// workload copies from inside one install is copied, for this runtime's
    /// rows, from the same path inside the other, so two runtimes run
    /// interleaved each on its own install, as an A/B's base runs on its
    /// revision's; a package the other install has nothing at is copied
    /// from the first, as for every other runtime. A workload whose runtimes copy different packages runs
    /// each set from a copy of its own. Set by the program that runs the
    /// suite, never read from a suite file, so no suite's config hash
    /// depends on it.
    #[serde(skip)]
    pub packages_from: Option<PackagesFrom>,
}

/// [`Runtime::packages_from`]: the install a package is copied from in
/// place of another's, each a canonical directory, as the `node_modules`
/// a workload's packages are resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagesFrom {
    /// The install a workload's package is found in.
    pub from: PathBuf,
    /// The install the runtime's rows copy it from instead.
    pub to: PathBuf,
}

/// What a cold row adds to the runtime's command.
///
/// These are the switches that turn off the runtime's on-disk caches of
/// transpile output and compiled code, so a cold load neither reads nor
/// writes them. Empty for a runtime with no such cache by default, whose cold
/// and warm rows run the same command.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cold {
    /// Arguments after the runtime's `args`, before the script.
    #[serde(default)]
    pub args: Vec<Arg>,
    /// Variables beside the runtime's `env`, overriding it where both set one.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

fn default_version_args() -> Vec<String> {
    vec!["--version".to_owned()]
}

/// One command-line argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Arg {
    /// Passed as written.
    Text(String),
    /// A file the run hashes as an artifact, passed as an absolute path.
    File(FileArg),
}

/// A file argument, `{"file": "path"}` in a suite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileArg {
    /// The path, relative to the suite file's directory.
    pub file: PathBuf,
}

/// A workload: a script every runtime runs unmodified, or every one it
/// names, or the arguments a command line of each runtime ends with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workload {
    /// The name rows and the record use, unique in the suite.
    pub name: String,
    /// The script, relative to the suite file's directory. A workload names
    /// a script or `args`, not both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<PathBuf>,
    /// The arguments after the runtime's own, in place of a script, passed
    /// as written, for a workload that runs a runtime's command rather than
    /// a file (`fgro -v`, or none for its listing). It runs from the root of
    /// its collection's or project's copy, so the command sees the copy as
    /// the project it's run in. Absent serializes as no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Untimed processes per row before its timed samples, interleaved like
    /// them. They warm what outlives a process (the page cache, a runtime's
    /// on-disk caches); warming inside a process is the workload's own
    /// business.
    #[serde(default)]
    pub warmup: u32,
    /// Whether its rows run cold, with each runtime's [`Cold`] switches;
    /// otherwise a row runs with the runtime's on-disk caches as they are by
    /// default, warmed by the warmup processes.
    #[serde(default)]
    pub cold: bool,
    /// The workload's weight relative to the other workloads', reserved for
    /// a suite objective nothing computes yet (a weighted geomean of
    /// per-workload scores); for now it only feeds the config hash. Part of
    /// the suite's version, like the workload set.
    #[serde(default = "default_weight")]
    pub weight: u32,
    /// A collection of the suite's pinned corpora (a directory of its
    /// `collections/`) the workload runs inside: the run copies it from its
    /// pin in `corpora.collections` and runs the script from the copy's
    /// root, so the script's relative imports are written relative to that
    /// root. Absent runs the script where it is, and serializes as no key, so
    /// the config hash of a suite that names none doesn't depend on the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The `node_modules` the run writes into its collection's copy, as a
    /// real install's: every workload naming the collection names the same.
    /// Absent writes none, and serializes as no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_modules: Option<NodeModules>,
    /// Whether the run makes its collection's or project's copy a git
    /// repository of its own, every file committed but its `node_modules`,
    /// which the repository ignores, so a command that reads the workspace
    /// (`check --workspace`) reads a clean one of the copy's own, never the
    /// checkout the copy sits in: every workload naming a collection says the
    /// same of it (a project's copy is its workload's own). False serializes
    /// as no key, so the config hash of a suite that names none doesn't
    /// depend on the field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub git: bool,
    /// A committed project the workload runs inside: the run copies it fresh,
    /// writes its `node_modules`, and runs the script from the copy. The
    /// script is a file inside the project's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    /// The runtimes it runs under, by name, when it's of one runtime's own
    /// API (an `fgro` builtin's import) and can't run under every one;
    /// every runtime when absent. Absent serializes as no key, so the config
    /// hash of a suite that names none doesn't depend on the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtimes: Option<Vec<String>>,
}

impl Workload {
    /// Whether it runs under the runtime named `runtime`.
    pub fn runs_under(&self, runtime: &str) -> bool {
        self.runtimes
            .as_ref()
            .is_none_or(|names| names.iter().any(|name| name == runtime))
    }

    /// What its command line ends with: its script, or its args; none when
    /// it names both or neither, which validation refuses.
    pub fn tail(&self) -> Option<Tail<'_>> {
        match (&self.script, &self.args) {
            (Some(script), None) => Some(Tail::Script(script)),
            (None, Some(args)) => Some(Tail::Args(args)),
            _ => None,
        }
    }
}

/// What a workload's command line ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tail<'a> {
    /// A script, relative to the suite file's directory, passed as an
    /// absolute path.
    Script(&'a Path),
    /// Arguments, passed as written.
    Args(&'a [String]),
}

/// The `node_modules` the run writes into a collection's copy,
/// `{"stub_packages": N, "packages": {…}}`, laid out as a real install's:
/// each package a directory of its own files, none a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeModules {
    /// How many stub packages it holds beside its packages, as a
    /// [`Project`]'s `stub_packages` are, for the breadth of a real install.
    #[serde(default)]
    pub stub_packages: u32,
    /// Packages copied into it, by package name (`a` or `@scope/a`), each
    /// from an installed package's directory given relative to the suite
    /// file's directory: its regular files and directories, as installed. A
    /// missing directory fails the run.
    #[serde(default)]
    pub packages: BTreeMap<String, PathBuf>,
}

/// A workload's project,
/// `{"dir": …, "stub_packages": N, "packages": {…}, "links": {…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// The committed directory, relative to the suite file's directory,
    /// holding the project's own files and no `node_modules`.
    pub dir: PathBuf,
    /// The pin of the directory's files, their
    /// [`project_blake3`](crate::project::project_blake3): the run refuses a
    /// copy that hashes otherwise, so the config hash covers the files the
    /// workload reads. A change to them bumps the suite's `version`, which a
    /// test holds against the history: no record of the suite's current
    /// version may name other files.
    pub blake3: String,
    /// How many stub packages the copy's `node_modules` holds: directories
    /// each holding only a `package.json` with a name, `"type": "module"`,
    /// and `"exports"`, so a runtime that walks `node_modules` has the
    /// breadth of a real project's to walk.
    #[serde(default)]
    pub stub_packages: u32,
    /// Packages copied into the copy's `node_modules`, as a
    /// [`NodeModules`]' `packages` are: by package name, each from an
    /// installed package's directory given relative to the suite file's
    /// directory, its regular files and directories, as a real install lays
    /// one out. A runtime resolves a copied package as it does an installed
    /// one, where a linked one's real path lies outside the copy. A missing
    /// directory fails the run. Absent serializes as no key, so the config
    /// hash of a suite that copies none doesn't depend on the field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packages: BTreeMap<String, PathBuf>,
    /// Packages linked into the copy's `node_modules`, by package name (`a`
    /// or `@scope/a`), each a symlink to a checkout given relative to the
    /// suite file's directory. A missing checkout fails the run.
    #[serde(default)]
    pub links: BTreeMap<String, PathBuf>,
    /// Files the run generates into the copy, by their path in it (plain
    /// segments, outside `node_modules`, and none the committed directory
    /// has), so a large input needn't be committed. Absent serializes as no
    /// key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generate: BTreeMap<PathBuf, Generate>,
}

/// A file a project's copy gets generated, the same bytes on every run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Generate {
    /// An ES module whose default export is an array of small records, as
    /// JSON text, of at most `bytes` bytes and within a record's length of
    /// it ([`write_data_module`](crate::project::write_data_module)).
    DataModule {
        /// The module's size.
        bytes: u64,
    },
}

const fn default_weight() -> u32 {
    1
}

impl Suite {
    /// The deadline on each process of the run: `timeout_ms`, or
    /// [`DEFAULT_TIMEOUT_MS`].
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.map_or(DEFAULT_TIMEOUT_MS, NonZeroU64::get))
    }

    /// Reads and validates the suite file at `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read, isn't a suite, or fails
    /// [`validate`](Self::validate).
    pub fn load(path: &Path) -> Result<Self, BenchError> {
        let text = fs::read_to_string(path).map_err(|source| BenchError::SuiteRead {
            path: path.to_owned(),
            source,
        })?;
        let suite: Self = serde_json::from_str(&text).map_err(|source| BenchError::SuiteParse {
            path: path.to_owned(),
            source,
        })?;
        suite.validate()?;
        Ok(suite)
    }

    /// The rows a run measures, workload by workload, each in runtime order:
    /// every workload paired with every runtime it runs under.
    pub fn rows(&self) -> impl Iterator<Item = (&Workload, &Runtime)> {
        self.workloads.iter().flat_map(|workload| {
            self.runtimes
                .iter()
                .filter(|runtime| workload.runs_under(&runtime.name))
                .map(move |runtime| (workload, runtime))
        })
    }

    /// Checks what the types can't: something to run, an even sample count,
    /// unique names, workloads' runtime lists that name runtimes (at least
    /// one, and every `parity` runtime), a `cold` entry on every runtime
    /// that runs a cold workload,
    /// workload projects that hold their scripts, workload collections that
    /// the corpora pin names, each with one script per entry file name, a
    /// pin for no collection no workload names, and `parity` and `gate`
    /// naming what the suite has.
    ///
    /// # Errors
    ///
    /// Fails with [`BenchError::SuiteInvalid`] saying what's wrong.
    pub fn validate(&self) -> Result<(), BenchError> {
        if self.runtimes.is_empty() || self.workloads.is_empty() {
            return Err(BenchError::SuiteInvalid(
                "a suite needs at least one runtime and one workload".to_owned(),
            ));
        }
        if self.samples.get() % 2 == 1 {
            return Err(BenchError::SuiteInvalid(format!(
                "`samples` is {}, but must be even: the schedule balances drift across rows only over pairs of rounds",
                self.samples
            )));
        }
        unique("runtime", self.runtimes.iter().map(|r| r.name.as_str()))?;
        unique("workload", self.workloads.iter().map(|w| w.name.as_str()))?;
        self.validate_tails()?;
        self.validate_workload_runtimes()?;
        if let Some((workload, runtime)) = self
            .rows()
            .find(|(workload, runtime)| workload.cold && runtime.cold.is_none())
        {
            return Err(BenchError::SuiteInvalid(format!(
                "the workload `{}` is cold, but the runtime `{}` has no `cold` entry saying how it goes cold (`{{}}` when it has no on-disk cache)",
                workload.name, runtime.name
            )));
        }
        self.validate_projects()?;
        self.validate_collections()?;
        self.validate_checks()?;
        self.validate_budgets_and_prices()
    }

    /// Checks that each workload names a script or args, not both, and that
    /// one with args has a copy to run in, a collection or a project.
    fn validate_tails(&self) -> Result<(), BenchError> {
        for workload in &self.workloads {
            let invalid = |problem: &str| {
                Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` {problem}",
                    workload.name
                )))
            };
            match (&workload.script, &workload.args) {
                (Some(_), Some(_)) => return invalid("names both a script and args"),
                (None, None) => return invalid("names neither a script nor args"),
                (None, Some(_)) if workload.collection.is_none() && workload.project.is_none() => {
                    return invalid(
                        "has args, so it runs from a copy's root, and names no collection or project to copy",
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Checks each workload's `runtimes`: at least one, each once, each a
    /// runtime the suite has, and every `parity` runtime among them, since
    /// parity holds on every workload.
    fn validate_workload_runtimes(&self) -> Result<(), BenchError> {
        for workload in &self.workloads {
            let Some(names) = &workload.runtimes else {
                continue;
            };
            let invalid = |problem: String| {
                Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` {problem}",
                    workload.name
                )))
            };
            if names.is_empty() {
                return invalid("names no runtime to run under".to_owned());
            }
            unique(
                &format!("workload `{}` runtime", workload.name),
                names.iter().map(String::as_str),
            )?;
            if let Some(name) = names
                .iter()
                .find(|name| !self.runtimes.iter().any(|r| &r.name == *name))
            {
                return invalid(format!(
                    "names the runtime `{name}`, which the suite doesn't have"
                ));
            }
            if let Some(name) = self.parity.iter().find(|name| !names.contains(name)) {
                return invalid(format!(
                    "doesn't run under the parity runtime `{name}`, and parity holds on every workload"
                ));
            }
        }
        Ok(())
    }

    /// Checks that `budgets` and `prices` name the suite's runtimes, and that
    /// a prices suite has a variant to price.
    fn validate_budgets_and_prices(&self) -> Result<(), BenchError> {
        let has = |name: &str| self.runtimes.iter().any(|r| r.name == name);
        if let Some(name) = self.budgets.keys().find(|name| !has(name)) {
            return Err(BenchError::SuiteInvalid(format!(
                "`budgets` names the runtime `{name}`, which the suite doesn't have"
            )));
        }
        if let Some(prices) = &self.prices {
            if !has(&prices.default) {
                return Err(BenchError::SuiteInvalid(format!(
                    "`prices` names the runtime `{}`, which the suite doesn't have",
                    prices.default
                )));
            }
            if self.runtimes.len() < 2 {
                return Err(BenchError::SuiteInvalid(
                    "`prices` prices variants of its default, so the suite needs another runtime"
                        .to_owned(),
                ));
            }
        }
        Ok(())
    }

    /// Each project's pin by its directory as the suite writes it, which
    /// the run's record carries: one entry for workloads sharing a
    /// directory, whose pins validation holds equal.
    pub fn project_pins(&self) -> BTreeMap<String, String> {
        self.workloads
            .iter()
            .filter_map(|workload| workload.project.as_ref())
            .map(|project| {
                (
                    project.dir.to_string_lossy().into_owned(),
                    project.blake3.clone(),
                )
            })
            .collect()
    }

    /// Checks each workload's `project`: no `collection` beside it, a name
    /// that's one plain path segment (it names the copy), a script inside
    /// its directory by plain segments, links and copies naming packages,
    /// none both, and a pin
    /// that's a blake3 hash in lowercase hex, the same for every workload
    /// sharing the directory.
    fn validate_projects(&self) -> Result<(), BenchError> {
        let mut pins: BTreeMap<&Path, &str> = BTreeMap::new();
        for workload in &self.workloads {
            let Some(project) = &workload.project else {
                continue;
            };
            let invalid = |problem: String| {
                Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` {problem}",
                    workload.name
                )))
            };
            if workload.collection.is_some() {
                return invalid("names both a collection and a project".to_owned());
            }
            if !is_plain_segment(&workload.name) {
                return invalid(
                    "has a project, so its name must be a single directory name".to_owned(),
                );
            }
            if let Some(script) = &workload.script
                && !script
                    .strip_prefix(&project.dir)
                    .is_ok_and(is_plain_relative)
            {
                return invalid(format!(
                    "has the script `{}`, which isn't a file inside its project `{}`",
                    script.display(),
                    project.dir.display()
                ));
            }
            let is_hex = project.blake3.len() == 64
                && project
                    .blake3
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
            if !is_hex {
                return invalid(format!(
                    "pins its project by `{}`, which isn't a blake3 hash in lowercase hex",
                    project.blake3
                ));
            }
            if *pins
                .entry(project.dir.as_path())
                .or_insert(project.blake3.as_str())
                != project.blake3
            {
                return invalid(format!(
                    "pins its project `{}` otherwise than another workload does",
                    project.dir.display()
                ));
            }
            let named = project
                .links
                .keys()
                .map(|name| ("links", name))
                .chain(project.packages.keys().map(|name| ("copies", name)));
            for (verb, name) in named {
                if !is_package_name(name) {
                    return invalid(format!(
                        "{verb} `{name}`, which isn't a package name (`a` or `@scope/a`)"
                    ));
                }
                if crate::project::is_stub_name(name, project.stub_packages) {
                    return invalid(format!(
                        "{verb} `{name}`, which is one of the {} stub packages its `node_modules` gets",
                        project.stub_packages
                    ));
                }
            }
            if let Some(name) = project
                .packages
                .keys()
                .find(|name| project.links.contains_key(*name))
            {
                return invalid(format!("both copies and links `{name}`"));
            }
            for (path, generate) in &project.generate {
                let in_node_modules = path
                    .components()
                    .next()
                    .is_some_and(|first| first.as_os_str() == "node_modules");
                if !is_plain_relative(path) || in_node_modules {
                    return invalid(format!(
                        "generates `{}`, which isn't a path inside its project outside `node_modules`",
                        path.display()
                    ));
                }
                let Generate::DataModule { bytes } = generate;
                if *bytes < crate::project::DATA_MODULE_MIN_BYTES {
                    return invalid(format!(
                        "generates `{}` of {bytes} bytes, below a data module's least, {}",
                        path.display(),
                        crate::project::DATA_MODULE_MIN_BYTES
                    ));
                }
            }
        }
        Ok(())
    }

    /// Checks the names `parity` and `gate` use: known runtimes and
    /// workloads, each once, parity's runtimes each with a `stdout`, and a
    /// gate's incumbent not among the runtimes it judges.
    fn validate_checks(&self) -> Result<(), BenchError> {
        let runtime = |name: &str| self.runtimes.iter().find(|r| r.name == name);
        let unknown = |kind: &str, name: &str, field: &str| {
            Err(BenchError::SuiteInvalid(format!(
                "`{field}` names the {kind} `{name}`, which the suite doesn't have"
            )))
        };
        if !self.parity.is_empty() {
            if self.parity.len() < 2 {
                return Err(BenchError::SuiteInvalid(
                    "`parity` compares runtimes, so it names at least two".to_owned(),
                ));
            }
            unique("parity runtime", self.parity.iter().map(String::as_str))?;
            for name in &self.parity {
                match runtime(name) {
                    None => return unknown("runtime", name, "parity"),
                    Some(found) if found.stdout.is_none() => {
                        return Err(BenchError::SuiteInvalid(format!(
                            "`parity` compares the runtime `{name}`, which has no `stdout` saying what its value is"
                        )));
                    }
                    Some(_) => {}
                }
            }
        }
        if let Some(gate) = &self.gate {
            for name in std::iter::once(&gate.against).chain(&gate.runtimes) {
                if runtime(name).is_none() {
                    return unknown("runtime", name, "gate");
                }
            }
            for name in &gate.workloads {
                if !self.workloads.iter().any(|w| &w.name == name) {
                    return unknown("workload", name, "gate");
                }
            }
            unique("gate runtime", gate.runtimes.iter().map(String::as_str))?;
            unique("gate workload", gate.workloads.iter().map(String::as_str))?;
            if gate.runtimes.is_empty() || gate.workloads.is_empty() {
                return Err(BenchError::SuiteInvalid(
                    "`gate` names at least one runtime and one workload".to_owned(),
                ));
            }
            if gate.runtimes.contains(&gate.against) {
                return Err(BenchError::SuiteInvalid(format!(
                    "`gate` judges the runtime `{}` against itself",
                    gate.against
                )));
            }
        }
        Ok(())
    }

    /// Checks each workload's `collection`: it needs the suite's `corpora`
    /// and a pin there, it names a directory of `collections/` (one plain
    /// path segment), and the scripts sharing a collection's copy have
    /// distinct file names, since each sits at the copy's root under its own.
    /// Then checks the pin names only collections a workload names.
    fn validate_collections(&self) -> Result<(), BenchError> {
        let mut entries: BTreeMap<(&str, &OsStr), &Path> = BTreeMap::new();
        let mut node_modules: BTreeMap<&str, Option<&NodeModules>> = BTreeMap::new();
        let mut git: BTreeMap<&str, bool> = BTreeMap::new();
        for workload in &self.workloads {
            let Some(collection) = &workload.collection else {
                if workload.git && workload.project.is_none() {
                    return Err(BenchError::SuiteInvalid(format!(
                        "the workload `{}` names `git`, which the run makes only of a collection's or a project's copy",
                        workload.name
                    )));
                }
                if workload.node_modules.is_some() {
                    return Err(BenchError::SuiteInvalid(format!(
                        "the workload `{}` names `node_modules`, which the run writes only into a collection's copy",
                        workload.name
                    )));
                }
                continue;
            };
            if *git.entry(collection).or_insert(workload.git) != workload.git {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` makes the collection `{collection}`'s copy a git repository where another workload doesn't, or the reverse, and they share its copy",
                    workload.name
                )));
            }
            let written = workload.node_modules.as_ref();
            if *node_modules.entry(collection).or_insert(written) != written {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` names another `node_modules` for the collection `{collection}` than another workload does, and they share its copy",
                    workload.name
                )));
            }
            if let Some(written) = written {
                for name in written.packages.keys() {
                    if !is_package_name(name) {
                        return Err(BenchError::SuiteInvalid(format!(
                            "the workload `{}` copies `{name}` into `node_modules`, which isn't a package name (`a` or `@scope/a`)",
                            workload.name
                        )));
                    }
                    if crate::project::is_stub_name(name, written.stub_packages) {
                        return Err(BenchError::SuiteInvalid(format!(
                            "the workload `{}` copies `{name}` into `node_modules`, which is one of its {} stub packages",
                            workload.name, written.stub_packages
                        )));
                    }
                }
            }
            let Some(corpora) = &self.corpora else {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` names the collection `{collection}`, but the suite pins no `corpora`",
                    workload.name
                )));
            };
            if !is_plain_segment(collection) {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` names the collection `{collection}`, which isn't a single directory name",
                    workload.name
                )));
            }
            if let Some(own) = &workload.script {
                let Some(entry) = own.file_name() else {
                    return Err(BenchError::SuiteInvalid(format!(
                        "the workload `{}` has the script `{}`, which names no file",
                        workload.name,
                        own.display()
                    )));
                };
                let script = entries.entry((collection, entry)).or_insert(own);
                if *script != own {
                    return Err(BenchError::SuiteInvalid(format!(
                        "the scripts `{}` and `{}` would both be the entry `{}` of the collection `{collection}`",
                        script.display(),
                        own.display(),
                        entry.to_string_lossy()
                    )));
                }
            }
            if !corpora.collections.contains_key(collection) {
                return Err(BenchError::SuiteInvalid(format!(
                    "the workload `{}` names the collection `{collection}`, which `corpora.collections` doesn't pin",
                    workload.name
                )));
            }
        }
        if let Some(corpora) = &self.corpora {
            if corpora.collections.is_empty() {
                return Err(BenchError::SuiteInvalid(
                    "`corpora` pins no collection, so no workload reads it".to_owned(),
                ));
            }
            let named = |name: &str| {
                self.workloads
                    .iter()
                    .any(|w| w.collection.as_deref() == Some(name))
            };
            if let Some(name) = corpora.collections.keys().find(|name| !named(name)) {
                return Err(BenchError::SuiteInvalid(format!(
                    "`corpora.collections` pins `{name}`, which no workload names"
                )));
            }
        }
        Ok(())
    }

    /// The blake3 hash of the suite as parsed (defaults filled, formatting
    /// ignored), its `budgets` and `timeout_ms` left out: two runs with the
    /// same hash ran the same rows the same way.
    ///
    /// # Panics
    ///
    /// Never: a suite always serializes.
    pub fn config_hash(&self) -> String {
        // a size limit or a deadline changes nothing a run measures
        let measured = Self {
            budgets: BTreeMap::new(),
            timeout_ms: None,
            ..self.clone()
        };
        #[expect(
            clippy::expect_used,
            reason = "a suite serializes infallibly: its maps have string keys, and paths parsed from JSON are UTF-8"
        )]
        let json = serde_json::to_vec(&measured).expect("a suite serializes to JSON");
        blake3::hash(&json).to_hex().to_string()
    }
}

/// Whether `name` is one plain path segment: not empty, `.`, or `..`, and
/// with no separator.
fn is_plain_segment(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

/// Whether `path` is one or more plain segments, with no root, `.`, or `..`.
pub(crate) fn is_plain_relative(path: &Path) -> bool {
    path.components().next().is_some()
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

/// Whether `name` is a package name as a `node_modules` path spells it: one
/// plain segment, or `@scope/` then one, never starting with `.`.
pub(crate) fn is_package_name(name: &str) -> bool {
    let segment =
        |part: &str| is_plain_segment(part) && !part.starts_with('.') && !part.starts_with('@');
    name.strip_prefix('@').map_or_else(
        || segment(name),
        |scoped| {
            scoped
                .split_once('/')
                .is_some_and(|(scope, rest)| segment(scope) && segment(rest))
        },
    )
}

fn unique<'a>(kind: &str, names: impl Iterator<Item = &'a str>) -> Result<(), BenchError> {
    let mut seen = HashSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(BenchError::SuiteInvalid(format!(
                "the {kind} name `{name}` is used twice"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
