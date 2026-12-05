//! What a module graph has resolved and loaded: its admitted roots, the
//! root and file of each URL, the imports between them, the metadata files
//! read on the way, and the failures. Free of `deno_core` types.
//!
//! A run's graph is its record, kept for the host to read after the run,
//! whether it succeeded or failed. How much it records is all or nothing
//! ([`Recording`]): off, it keeps only what loading needs, the roots and
//! each URL's root and file, and every other insert returns before it
//! allocates or clones anything; full, it keeps the whole record:
//!
//! - **Records**: each URL resolved, the entry's included: a module's with
//!   the root it is inside and its file's identity, and, recording in full,
//!   once loaded, its [`ModuleFormat`] and the BLAKE3 hash of the bytes read
//!   for it; a builtin's with the builtin, once an import of it is granted.
//!   The first record stands, so a module's identity, format, and hash
//!   describe one file, the one the load checked and V8 ran. A module of
//!   Gro's embedded library is recorded with its path and code, which it
//!   loads from, having no file, and an entry the embedder generated with
//!   its root and source.
//! - **Edges**: each import that resolved and was admitted, by its importer,
//!   its specifier as written, and how it was reached ([`Reach`]), to the
//!   URL it resolved to. `import.meta.resolve` adds none: it imports nothing.
//! - **Consulted files**: every `package.json` a resolution read, the
//!   entry's and `import.meta.resolve`'s included, each once with the
//!   fields every resolution read of it, and, in
//!   [`Graph::reads`], each read once per run with the hash of its bytes.
//! - **Absent paths**: each path a resolution went on past finding nothing
//!   of the kind it looked for ([`Reads::absent`]), since a resolution that
//!   succeeds depends on them staying absent.
//! - **Failures**: each resolution or load that failed, by where it was
//!   reached from, with the reason as data ([`FailureReason`]), never parsed
//!   from a message. A site keeps each distinct failure once, in the order
//!   each first happened.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::ops::Bound;
use std::path::{Path, PathBuf};

use tsv_ts::UnsupportedConstruct;
use url::Url;

use super::grant::GrantRefusal;
use super::reads::{Reads, RecordingTree};
use crate::embed::{Embed, LoadEmbed, RunEmbed};
use crate::file_id::FileId;
use crate::resolver::{
    self, Builtin, Conditions, ConsultedFile, EmbeddedModule, ModuleFormat, Origin, PackageFields,
    PackageSearches, ParsedPackages, Parsing, PeerResolutions, Resolution, ResolveError,
    ResolveErrorKind, ResolveOptions, Resolved, Root, Roots, SourceTree,
};

/// The origin every embedded module's record has, which no root does.
static EMBEDDED_ORIGIN: Origin = Origin::Embedded;

/// How much a graph records beyond what loading needs.
#[derive(Debug, Clone, Copy)]
pub enum Recording {
    /// Only the roots and each URL's root and file, which loading reads;
    /// nothing else is recorded or built.
    Off,
    /// The whole record: besides what loading needs, each load's format and
    /// hash, the edges, the consulted files with their reads' hashes, the
    /// paths found absent, and the failures.
    Full,
}

impl Recording {
    /// Whether this is the whole record.
    pub const fn is_full(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// What a graph has resolved and loaded: the roots it admitted, the record of
/// each URL, and, recording in full, the imports between them, the files
/// consulted, and the failures.
///
/// Its fields are read through accessors and written only through its
/// methods, which keep the paths index in step with the records.
#[derive(Debug, Clone)]
pub struct Graph {
    /// How much it records, fixed when it is made.
    recording: Recording,
    /// See [`Graph::roots`].
    roots: Roots,
    /// The run's copy of Gro's library, which a specifier of Gro's package
    /// and an embedded module's imports resolve in.
    embed: RunEmbed,
    /// The conditions its packages' `"exports"` and `"imports"` match.
    conditions: Conditions,
    /// See [`Graph::records`].
    records: HashMap<Url, Record>,
    /// See [`Graph::edges`].
    edges: BTreeMap<Edge, Url>,
    /// See [`Graph::consulted`].
    consulted: BTreeMap<PathBuf, PackageFields>,
    /// See [`Graph::reads`].
    reads: Reads,
    /// The `package.json` files its resolutions parsed.
    parsed: ParsedPackages,
    /// The packages its embedded modules resolved.
    peers: PeerResolutions,
    /// The package searches its resolutions made, used only when it
    /// records nothing.
    searches: PackageSearches,
    /// The URL of each embedded module resolved, by its index in the
    /// copy, made once.
    embedded_urls: Vec<Option<Url>>,
    /// The URL of the importer the last resolution parsed
    /// ([`Graph::importer_url`]).
    importer: Option<Url>,
    /// See [`Graph::failures`].
    failures: BTreeMap<FailureSite, Vec<Failure>>,
    /// The recorded URLs by their real path, which `Path`'s ordering
    /// compares by component, so the paths under a directory are one range.
    /// A path has more than one URL when specifiers differ in their query or
    /// fragment. Built at the first admission that can conflict, so a graph
    /// whose new roots are all outside every admitted one never builds it.
    paths: Option<BTreeMap<PathBuf, Vec<Url>>>,
}

/// What a URL resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    /// A module on disk.
    Module(ModuleRecord),
    /// A builtin: no file, no root, and never an importer, since a builtin
    /// imports nothing.
    Builtin(&'static Builtin),
    /// A module of Gro's embedded library: no file and no root, its origin
    /// [`Origin::Embedded`], loaded from its code as it is.
    Embedded(EmbeddedModule),
    /// The entry the embedder generated: no file, the root it was given,
    /// whose origin is its own, loaded from its source as it is.
    Generated(GeneratedRecord),
}

/// What the entry the embedder generated is recorded with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedRecord {
    /// The root its imports resolve inside, as a module there does.
    pub root: Root,
    /// Its source, JavaScript, never stripped.
    pub source: String,
}

/// What a URL resolved to on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRecord {
    /// The root it resolved inside.
    pub root: Root,
    /// Its file's identity, the one loading it must find.
    pub file_id: FileId,
    /// What its load read, once it loaded, recording in full; unset
    /// otherwise.
    pub loaded: Option<Loaded>,
    /// Whether a load of it returned its source, kept for a `.js` file
    /// whether the graph records or not, and for every module recording in
    /// full: an import of its URL from then on skips the walk for a `.js`
    /// file's `"type"` ([`Graph::resolve`]), the only URL asked.
    pub sourced: bool,
}

/// What a module's load read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loaded {
    /// How its source became the JS V8 evaluated.
    pub format: ModuleFormat,
    /// The BLAKE3 hash of the bytes read from its file, before any strip.
    pub hash: blake3::Hash,
}

/// An import: the module that imported, the specifier, and how it was
/// reached.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    /// The importing module's URL.
    pub importer: Url,
    /// The specifier as written.
    pub specifier: String,
    /// How it was reached.
    pub reach: Reach,
}

/// How an import was reached, as `deno_core` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// A static import of a module loaded with the entry's graph.
    Static,
    /// Resolved for a graph an `import()` loads: the `import()` call's own
    /// specifier, and every static import of the modules that load brings
    /// in, since `deno_core` resolves them all as dynamic.
    Dynamic,
}

/// How a failed specifier was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reached {
    /// By an import, static or dynamic.
    Import(Reach),
    /// By `import.meta.resolve`, which resolves without loading.
    MetaResolve,
}

/// Where a failure happened: what failed, from where, and how it was
/// reached.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FailureSite {
    /// The specifier as written for a failed resolution, the resolved URL for
    /// a failed load.
    pub specifier: String,
    /// The importing module's URL as `deno_core` named it; unset for a load
    /// `deno_core` names no importer for (the entry's, and the module an
    /// `import()` call loads), and for an `import()` in code compiled from a
    /// string, which has no importer of its own
    /// ([`FailureReason::StringCompiledImport`]).
    pub importer: Option<String>,
    /// How it was reached.
    pub reached: Reached,
}

/// A failed resolution or load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Where the import is in its importer, when `deno_core` says: it gives a
    /// position only for a static import's load. `deno_core` finds it by
    /// applying V8's UTF-16 source offset to the importer's bytes, so after
    /// non-ASCII text in the importer the line and column can both be wrong.
    pub at: Option<Position>,
    /// Why it failed.
    pub reason: FailureReason,
}

/// Why a resolution or load failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailureReason {
    /// The resolver refused the specifier, or admitting its root conflicted
    /// with a module already recorded ([`ResolveErrorKind::RootConflict`]).
    Resolve(ResolveErrorKind),
    /// The importer is not a URL this graph resolved: not a URL at all, or
    /// never resolved here.
    UnknownImporter,
    /// A builtin the importer may not import: the run imports none (eval's,
    /// a grant-free one included), or holds not its grant, or the importer's
    /// package isn't accepted it.
    NotGranted {
        /// The builtin.
        builtin: &'static Builtin,
        /// Why.
        refusal: GrantRefusal,
    },
    /// The resolved module didn't load.
    Load(LoadFailure),
    /// An import or `import.meta.resolve` from the driver, a module whose
    /// source the host provides itself and which imports nothing.
    DriverImport,
    /// An `import()`, in a graph that refuses every one, whatever its
    /// specifier.
    DynamicImport,
    /// An `import()` in code compiled from a string, which has no importer
    /// of its own: V8 can share that code between the modules compiling the
    /// same string and names the first one as the importer, so its site
    /// names none.
    StringCompiledImport,
}

impl FailureReason {
    /// Whether this refuses by one of gro's rules, which guard the run's
    /// authority and containment, rather than saying that nothing is there
    /// to load, that what's asked for isn't supported, or that a read
    /// failed: a builtin the importer isn't granted, or asked for with
    /// import attributes, an `import()` in code compiled from a string, an
    /// importer the graph never resolved, eval's rules, and the resolver's
    /// refusals by rule ([`ResolveErrorKind::guards_a_boundary`]). Such a
    /// refusal of an `import()` fails a `gro run` whether or not the
    /// program caught it, so a `try`/`catch` can't hide a probe for
    /// authority or for Node's built-ins, while probing for an optional
    /// dependency or a feature doesn't.
    pub fn guards_a_boundary(&self) -> bool {
        match self {
            Self::Resolve(kind) => kind.guards_a_boundary(),
            Self::Load(failure) => failure.guards_a_boundary(),
            Self::UnknownImporter
            | Self::NotGranted { .. }
            | Self::DriverImport
            | Self::DynamicImport
            | Self::StringCompiledImport => true,
        }
    }
}

/// Why a resolved module didn't load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadFailure {
    /// Its URL was never resolved here, so there is no file to check.
    NeverResolved,
    /// An import attribute under a key the language leaves unsupported: any
    /// but `type`. Refused before anything resolves, whatever the
    /// specifier, it says nothing of any module.
    UnsupportedAttribute,
    /// An import of this builtin module with import attributes, which it
    /// takes none of, refused before its grant is checked.
    BuiltinAttributes(&'static Builtin),
    /// A file whose import's `type` doesn't match its format: refused by
    /// the file's name, before anything is read.
    ModuleType(ModuleTypeMismatch),
    /// Its URL names no local file. Defense in depth: a recorded URL is a
    /// resolved file's or a builtin's, which `deno_core` serves as its
    /// synthetic module without a load, so it can't happen.
    NoLocalPath,
    /// Its file's name doesn't load as a module. Defense in depth: a
    /// recorded URL passed the same table when it resolved, so it can't
    /// happen.
    Format(ResolveErrorKind),
    /// The file at its path isn't the one resolved: replaced since, or a
    /// directory on its path was.
    ReplacedSinceLookup,
    /// Opening, inspecting, or reading the file failed.
    Read(io::ErrorKind),
    /// The file lies outside the box the reads are confined to
    /// ([`ReadRefusal::OutsideBox`](crate::resolver::ReadRefusal::OutsideBox)),
    /// so it wasn't read.
    OutsideBox,
    /// The file is no module of the import graph the run read before it
    /// started for an entry in no project, and no directory the run's
    /// loader reads from disk holds it (`prepass`).
    OutsideGraph,
    /// The file at its path isn't the one the run read before it started
    /// for an entry in no project (`prepass`): replaced since, so it isn't
    /// loaded.
    ChangedSinceGraph,
    /// A JS module the run read before it started for an entry in no
    /// project whose imports tsv couldn't read (`prepass`), at a position in
    /// its own source when tsv reports one.
    ImportsUnread {
        /// Why the parse failed.
        failure: StripFailure,
        /// Where in the module's source.
        at: Option<Position>,
    },
    /// The file holds more than [`MAX_MODULE_SIZE`](crate::resolver::MAX_MODULE_SIZE)
    /// bytes, so it wasn't read whole.
    TooLarge,
    /// Its TypeScript was refused by the strip, at a position in its own
    /// source when tsv reports one.
    Strip {
        /// Why the strip refused it.
        failure: StripFailure,
        /// Where in the module's source.
        at: Option<Position>,
    },
}

/// How an import's `type` fails to match the file it resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleTypeMismatch {
    /// A `.json` file imported with no `type`: it loads only as a JSON
    /// module, imported `with {type: 'json'}`.
    Untyped,
    /// A file that isn't `.json` imported `with {type: 'json'}`: only a
    /// `.json` file loads as a JSON module, whatever the file holds.
    NotJson,
    /// A `type` other than `'json'`, which loads no module.
    Unsupported,
}

/// A position in a module's source: a 1-based line and column.
///
/// A strip's column counts UTF-16 units, as V8's frames do; an importer's is
/// `deno_core`'s (see [`Failure::at`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The line, 1-based.
    pub line: u32,
    /// The column, 1-based.
    pub column: u32,
}

/// Why a strip was refused, as the record of a failed load says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripFailure {
    /// The source doesn't parse as a TypeScript module.
    Parse,
    /// The source nests or chains past tsv's depth limits.
    TooDeep,
    /// TypeScript with runtime semantics, which blanking can't erase.
    Unsupported(UnsupportedConstruct),
    /// A failure a later tsv adds.
    Other,
}

impl LoadFailure {
    /// Whether this refuses by one of gro's rules: import attributes on a
    /// builtin module, which names authority, a read outside the box, a
    /// module outside the import graph an entry in no project's run read
    /// before it started or one whose imports it couldn't read there, each
    /// loading from a directory `--allow-read=` names, or one
    /// of the loads that can't happen (a URL never resolved here or naming
    /// no file, a name the resolver's table refuses), each a load that
    /// skipped resolution. An unsupported attribute's key and a `type` that
    /// doesn't match its file's name are the same for every importer,
    /// decided by the specifier's text and the file's name alone, so `try { await import('./x.json', {with: {type:
    /// 'json'}}) }` detects a feature as probing for an optional dependency
    /// does; a
    /// failed or raced read, a file changed since that pre-pass read it, a
    /// module too large, and a strip's refusal are not rules either.
    pub fn guards_a_boundary(&self) -> bool {
        match self {
            Self::NeverResolved
            | Self::BuiltinAttributes(_)
            | Self::NoLocalPath
            | Self::OutsideBox
            | Self::OutsideGraph
            | Self::ImportsUnread { .. } => true,
            Self::Format(kind) => kind.guards_a_boundary(),
            Self::UnsupportedAttribute
            | Self::ModuleType(_)
            | Self::ReplacedSinceLookup
            | Self::ChangedSinceGraph
            | Self::Read(_)
            | Self::TooLarge
            | Self::Strip { .. } => false,
        }
    }
}

impl Record {
    /// The record of `resolution`, not yet loaded.
    fn new(resolution: &Resolution) -> Self {
        Self::Module(ModuleRecord {
            root: resolution.root.clone(),
            file_id: resolution.file_id,
            loaded: None,
            sourced: false,
        })
    }

    /// Its module's record, when it is one on disk.
    pub const fn module(&self) -> Option<&ModuleRecord> {
        match self {
            Self::Module(module) => Some(module),
            Self::Builtin(_) | Self::Embedded(_) | Self::Generated(_) => None,
        }
    }
}

impl Graph {
    /// The graph of `entry`, resolved with `roots`, recording as `recording`
    /// says, with the files its resolution consulted.
    pub fn new(entry: &Resolution, roots: Roots, recording: Recording) -> Self {
        let mut graph = Self::empty(roots, recording);
        graph.consult(entry.files_consulted.iter().cloned());
        graph.record(&entry.url, Record::new(entry));
        graph
    }

    /// The graph of the entry the embedder generated at `url`, recorded with
    /// `source` inside the project's root of `roots`, recording as
    /// `recording` says.
    pub fn generated(url: &Url, source: String, roots: Roots, recording: Recording) -> Self {
        let root = roots.project().clone();
        let mut graph = Self::empty(roots, recording);
        graph.record(url, Record::Generated(GeneratedRecord { root, source }));
        graph
    }

    /// Whether its entry is one the embedder generated
    /// ([`Graph::generated`]), a command of Gro's.
    pub fn is_generated(&self) -> bool {
        self.records
            .values()
            .any(|record| matches!(record, Record::Generated(_)))
    }

    /// A graph of `roots` with nothing recorded.
    fn empty(roots: Roots, recording: Recording) -> Self {
        Self {
            recording,
            roots,
            embed: RunEmbed::default(),
            conditions: Conditions::default(),
            records: HashMap::new(),
            edges: BTreeMap::new(),
            consulted: BTreeMap::new(),
            reads: Reads::default(),
            parsed: ParsedPackages::default(),
            peers: PeerResolutions::default(),
            searches: PackageSearches::default(),
            embedded_urls: Vec::new(),
            importer: None,
            failures: BTreeMap::new(),
            paths: None,
        }
    }

    /// The graph, its packages' `"exports"` and `"imports"` matching
    /// `conditions`.
    #[must_use]
    pub fn with_conditions(self, conditions: Conditions) -> Self {
        Self { conditions, ..self }
    }

    /// The graph, its resolutions served the `package.json` files in
    /// `parsed`, parsed before it was made, as it serves its own parses: a
    /// file's only while its lookup finds the identity and stamp it was
    /// parsed at ([`ParsedPackages`]).
    #[must_use]
    pub fn with_parsed(self, parsed: ParsedPackages) -> Self {
        Self { parsed, ..self }
    }

    /// The graph, its reads starting from `reads`, what the entry's
    /// resolution read and found absent, recording in full; off, `reads`
    /// is dropped.
    #[must_use]
    pub fn with_reads(self, reads: Reads) -> Self {
        if self.is_full() {
            Self { reads, ..self }
        } else {
            self
        }
    }

    /// The graph, a specifier of Gro's package resolving to the copy of
    /// Gro's library `load` gives, loaded the first time one does; with
    /// none, the graph holds no copy.
    #[must_use]
    pub fn with_embed(self, load: Option<LoadEmbed>) -> Self {
        Self {
            embed: RunEmbed::new(load),
            ..self
        }
    }

    /// Gro's library if a resolution has loaded it, never loading it.
    pub(crate) fn loaded_embed(&self) -> Option<Embed<'static>> {
        self.embed.loaded()
    }

    /// Admits the root of `resolution` and records its URL inside it, with
    /// its file, changing nothing on an error.
    ///
    /// A new root around a module already recorded inside an outer one is
    /// a conflict, never first-wins: the module's origin would depend on
    /// which import ran first. A URL resolved again inside the same root is
    /// no change, since `deno_core` can resolve a specifier twice, and its
    /// first record stands: a load checks that file, and a URL already
    /// loaded is served from `deno_core`'s module map, never read again.
    /// Resolved again inside another root, it is a conflict.
    pub fn admit(&mut self, resolution: &Resolution) -> Result<(), ResolveErrorKind> {
        let root = &resolution.root;
        let conflict =
            |path: PathBuf, recorded: &Root, admitted: &Root| ResolveErrorKind::RootConflict {
                path,
                recorded: Box::new(recorded.clone()),
                admitted: Box::new(admitted.clone()),
            };
        let new_root = self.roots.get(&root.dir).is_none();
        // a module recorded inside a root holds no `node_modules` segment
        // below it, so only a new root some admitted root contains can hold one
        if new_root
            && self.roots.containing(&root.dir).is_some()
            && let Some((path, recorded)) =
                self.recorded_under(&root.dir).find(|(path, recorded)| {
                    // one nested in the recorded root would now hold the module
                    root.dir != recorded.dir
                        && root.dir.starts_with(&recorded.dir)
                        && root.contains(path)
                })
        {
            return Err(conflict(path.to_owned(), recorded, root));
        }
        // a builtin's URL is no file's, so only a module's record is at it
        if let Some(recorded) = self.records.get(&resolution.url).and_then(Record::module) {
            let path = || resolution.url.to_file_path().unwrap_or_default();
            if recorded.root.dir != root.dir {
                return Err(conflict(path(), &recorded.root, root));
            }
            // the first record stands
            return Ok(());
        }
        if new_root {
            self.roots.admit(root.clone());
        }
        // built only now, so a URL already recorded clones nothing
        self.record(&resolution.url, Record::new(resolution));
        Ok(())
    }

    /// Records the builtin at `url`, imported and granted, unless it is
    /// recorded already.
    pub fn admit_builtin(&mut self, url: &Url, builtin: &'static Builtin) {
        if !self.records.contains_key(url) {
            self.record(url, Record::Builtin(builtin));
        }
    }

    /// Records the embedded module at `url`, imported, unless it is
    /// recorded already.
    pub fn admit_embedded(&mut self, url: &Url, module: EmbeddedModule) {
        if !self.records.contains_key(url) {
            self.record(url, Record::Embedded(module));
        }
    }

    /// The URL `referrer` parses to, kept for the next resolution, since
    /// `deno_core` resolves a module's imports one after another, each
    /// naming its importer by the same text: a referrer that is the kept
    /// URL's text is that URL, which parsing it again would give.
    ///
    /// # Errors
    ///
    /// Returns why `referrer` doesn't parse.
    pub fn importer_url(&mut self, referrer: &str) -> Result<Url, url::ParseError> {
        if let Some(url) = &self.importer
            && url.as_str() == referrer
        {
            return Ok(url.clone());
        }
        let url = Url::parse(referrer)?;
        self.importer = Some(url.clone());
        Ok(url)
    }

    /// The URL of the embedded `module` ([`EmbeddedModule::url`]), made the
    /// first time it's asked for and kept by the module's index.
    ///
    /// # Errors
    ///
    /// Returns why the URL doesn't parse, which a path the copy holds never
    /// makes.
    pub fn embedded_url(&mut self, module: &EmbeddedModule) -> Result<Url, url::ParseError> {
        if let Some(Some(url)) = self.embedded_urls.get(module.index) {
            return Ok(url.clone());
        }
        let url = module.url()?;
        if self.embedded_urls.len() <= module.index {
            self.embedded_urls.resize(module.index + 1, None);
        }
        if let Some(kept) = self.embedded_urls.get_mut(module.index) {
            *kept = Some(url.clone());
        }
        Ok(url)
    }

    /// The origin of the recorded module at `url`, if it is one: its root's
    /// for a module on disk and for a generated entry, [`Origin::Embedded`]
    /// for an embedded one.
    pub fn origin(&self, url: &Url) -> Option<&Origin> {
        match self.records.get(url)? {
            Record::Module(module) => Some(&module.root.origin),
            Record::Generated(generated) => Some(&generated.root.origin),
            Record::Embedded(_) => Some(&EMBEDDED_ORIGIN),
            Record::Builtin(_) => None,
        }
    }

    /// The root of the recorded module at `url`, if it has one: a module's on
    /// disk and a generated entry's; an embedded module has none.
    pub fn root(&self, url: &Url) -> Option<&Root> {
        match self.records.get(url)? {
            Record::Module(module) => Some(&module.root),
            Record::Generated(generated) => Some(&generated.root),
            Record::Embedded(_) | Record::Builtin(_) => None,
        }
    }

    /// The project's root, and every package root a bare specifier resolved
    /// into.
    pub const fn roots(&self) -> &Roots {
        &self.roots
    }

    /// What each URL resolved to, the entry's included.
    pub const fn records(&self) -> &HashMap<Url, Record> {
        &self.records
    }

    /// The URL each import resolved to, the first resolution's, recording
    /// in full.
    pub const fn edges(&self) -> &BTreeMap<Edge, Url> {
        &self.edges
    }

    /// Every `package.json` the graph's resolutions read, at its real path,
    /// with the fields they read of it, recording in full.
    pub const fn consulted(&self) -> &BTreeMap<PathBuf, PackageFields> {
        &self.consulted
    }

    /// Each metadata file's single read, with its hash, and the paths found
    /// absent, the entry's resolution's among them when the caller passed
    /// its record in ([`Graph::with_reads`]), recording in full.
    pub const fn reads(&self) -> &Reads {
        &self.reads
    }

    /// What failed at each site, recording in full: each distinct failure
    /// once, in the order each first happened. One equal to a failure
    /// already there is skipped, since `deno_core` can resolve a specifier
    /// twice and a retried import fails the same way, but another reason at
    /// the same site is kept: a caught `import()` with attributes and a
    /// later plain `import()` of the same URL are one site, and the second
    /// can be the failure that ends the run.
    ///
    /// A run records at most one failure reached statically: `deno_core`
    /// stops the entry's load at its first error, and linking reuses the
    /// specifiers it already resolved, so it resolves none again.
    pub const fn failures(&self) -> &BTreeMap<FailureSite, Vec<Failure>> {
        &self.failures
    }

    /// Resolves `specifier`, imported by the recorded module at `importer`,
    /// from the root it was recorded inside, a generated entry's included,
    /// or for an embedded module from its path in Gro's library, reading
    /// `tree`, through the graph's reads when recording in full, a
    /// package's `"exports"` and `"imports"` matching the graph's
    /// conditions, a `.js` module whose URL a load returned the source of
    /// ([`ModuleRecord::sourced`]) skipping the walk for its `"type"`
    /// ([`resolver::IsLoaded`]). Admits and records nothing. `None` when
    /// `importer` was never recorded as a module.
    pub(crate) fn resolve(
        &mut self,
        tree: &impl SourceTree,
        specifier: &str,
        importer: &Url,
    ) -> Option<Result<Resolved, ResolveError>> {
        let conditions = self.conditions;
        let tree = &Parsing::new(tree, &self.parsed);
        let records = &self.records;
        let loaded = |url: &Url| {
            records
                .get(url)
                .and_then(Record::module)
                .is_some_and(|module| module.sourced)
        };
        let options = ResolveOptions {
            conditions,
            loaded: &loaded,
            record: self.recording.is_full(),
            searches: Some(&self.searches),
        };
        match records.get(importer)? {
            // the record's root is the one its path is inside: admitting a
            // root around a recorded module is a conflict, so none moves it;
            // a generated entry's is the one it was given
            record @ (Record::Module(_) | Record::Generated(_)) => {
                let importer_root = match record {
                    Record::Generated(generated) => &generated.root,
                    Record::Module(module) => &module.root,
                    Record::Embedded(_) | Record::Builtin(_) => return None,
                };
                // obtained only for a specifier that reads it, so a run that
                // names none never loads its copy; otherwise never read
                let library = if resolver::needs_gro_library(specifier) {
                    self.embed.get()
                } else {
                    Err(None)
                };
                Some(if self.recording.is_full() {
                    let tree = RecordingTree::new(tree, &mut self.reads);
                    resolver::resolve_from(
                        &tree,
                        library,
                        specifier,
                        importer,
                        importer_root,
                        &self.roots,
                        options,
                    )
                } else {
                    resolver::resolve_from(
                        tree,
                        library,
                        specifier,
                        importer,
                        importer_root,
                        &self.roots,
                        options,
                    )
                })
            }
            Record::Embedded(module) => {
                let path = module.path;
                // loaded already: the importer came from it
                let library = self.embed.get();
                Some(if self.recording.is_full() {
                    let tree = RecordingTree::new(tree, &mut self.reads);
                    resolver::resolve_from_embedded(
                        &tree,
                        library,
                        specifier,
                        importer,
                        path,
                        &self.roots,
                        options,
                        &mut self.peers,
                    )
                } else {
                    resolver::resolve_from_embedded(
                        tree,
                        library,
                        specifier,
                        importer,
                        path,
                        &self.roots,
                        options,
                        &mut self.peers,
                    )
                })
            }
            Record::Builtin(_) => None,
        }
    }

    /// How much the graph records.
    pub const fn recording(&self) -> Recording {
        self.recording
    }

    /// Whether the graph records in full.
    pub const fn is_full(&self) -> bool {
        self.recording.is_full()
    }

    /// Adds `files` to the files consulted, each kept once with the fields
    /// read of it in every resolution, recording in full; otherwise `files`
    /// is never iterated.
    pub fn consult(&mut self, files: impl IntoIterator<Item = ConsultedFile>) {
        if self.is_full() {
            for file in files {
                let fields = self.consulted.entry(file.path).or_default();
                *fields = fields.union(file.fields);
            }
        }
    }

    /// Records that the import of `specifier` by `importer`, reached as
    /// `reach`, resolved to `url`, recording in full, unless it resolved
    /// before: the first resolution stands.
    pub fn link(&mut self, importer: &Url, specifier: &str, reach: Reach, url: &Url) {
        if !self.is_full() {
            return;
        }
        let edge = Edge {
            importer: importer.clone(),
            specifier: specifier.to_owned(),
            reach,
        };
        self.edges.entry(edge).or_insert_with(|| url.clone());
    }

    /// Records that a load of `url` returned its source
    /// ([`ModuleRecord::sourced`]), and, recording in full, what it read,
    /// `loaded`, unless it loaded before: the first load stands, as
    /// `deno_core` evaluates only the first.
    pub fn load(&mut self, url: &Url, loaded: Option<Loaded>) {
        // only a `.js` file's marker is asked, so recording nothing, no other
        // URL is looked up
        if !self.is_full() && !resolver::is_js(Path::new(url.path())) {
            return;
        }
        if let Some(Record::Module(record)) = self.records.get_mut(url) {
            record.sourced = true;
            if let Some(loaded) = loaded.filter(|_| self.recording.is_full()) {
                record.loaded.get_or_insert(loaded);
            }
        }
    }

    /// Records `failure` at the site of `specifier`, imported by `importer`
    /// and reached as `reached`, recording in full, unless an equal failure
    /// is recorded there (see [`Graph::failures`]); off, it does nothing.
    pub fn fail(
        &mut self,
        specifier: &str,
        importer: Option<&str>,
        reached: Reached,
        failure: Failure,
    ) {
        if !self.is_full() {
            return;
        }
        let site = FailureSite {
            specifier: specifier.to_owned(),
            importer: importer.map(str::to_owned),
            reached,
        };
        let failures = self.failures.entry(site).or_default();
        if !failures.contains(&failure) {
            failures.push(failure);
        }
    }

    /// Records `url` as `record`, by its path too once the paths are indexed.
    fn record(&mut self, url: &Url, record: Record) {
        if let Some(paths) = &mut self.paths {
            index_path(paths, url);
        }
        self.records.insert(url.clone(), record);
    }

    /// Every recorded real path under the directory `dir`, its own included,
    /// in path order, with the root of each of its records, indexing the
    /// paths first if they aren't yet.
    fn recorded_under<'a>(
        &'a mut self,
        dir: &'a Path,
    ) -> impl Iterator<Item = (&'a Path, &'a Root)> {
        let records = &self.records;
        let paths = self.paths.get_or_insert_with(|| {
            let mut paths = BTreeMap::new();
            for url in records.keys() {
                index_path(&mut paths, url);
            }
            paths
        });
        paths
            .range::<Path, _>((Bound::Included(dir), Bound::Unbounded))
            .take_while(move |(path, _)| path.starts_with(dir))
            .flat_map(|(path, urls)| {
                urls.iter()
                    .filter_map(|url| records.get(url)?.module())
                    .map(move |record| (path.as_path(), &record.root))
            })
    }
}

/// Adds `url` to `paths` by its real path, if it names one.
fn index_path(paths: &mut BTreeMap<PathBuf, Vec<Url>>, url: &Url) {
    if let Ok(path) = url.to_file_path() {
        paths.entry(path).or_default().push(url.clone());
    }
}

#[cfg(test)]
mod tests;
