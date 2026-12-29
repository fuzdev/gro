//! Why a specifier didn't resolve, and the message each reason carries.
//!
//! Each reason's message, the `Display` of [`ResolveErrorKind`] and [`UrlFault`], is [`message`]'s.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use super::Conditions;
use super::builtin::Reserved;
use super::node_builtin::{BuiltinImporter, is_known_node_builtin};
use super::roots::{Root, Roots};
use super::tree::OutsideBoxFix;
use crate::policy::POLICY_FILE;
use crate::{BINARY_NAME, CHECKOUT_GRO, ON_NODE_GRO};

mod message;

/// A specifier that didn't resolve.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot resolve '{specifier}' from {importer}: {kind}")]
pub struct ResolveError {
    /// The specifier as written.
    pub specifier: String,
    /// The importing module's URL as a frame prints it, percent-decoded
    /// (`crate::stack::shown_url`), or the working directory for an entry.
    pub importer: String,
    /// Why it failed.
    pub kind: ResolveErrorKind,
}

/// Why a specifier didn't resolve. Each message reads after
/// [`ResolveError`]'s, which names the specifier and its importer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveErrorKind {
    /// A Node built-in module: a `node:` specifier, or, `bare`, a bare
    /// specifier that is exactly a name Node resolves as one ahead of any
    /// package (the resolver's `NODE_BUILTINS`). A `node:` specifier is
    /// refused whatever it names, a built-in gro doesn't know of included.
    NodeBuiltin {
        /// The built-in's name, without `node:`.
        name: String,
        /// Whether the specifier was the bare name.
        bare: bool,
        /// Who imports it, which the fix is for.
        importer: Box<BuiltinImporter>,
    },
    /// A registry specifier: `npm:`, `jsr:`.
    Registry,
    /// A remote or inline specifier: `http:`, `https:`, `data:`.
    Remote,
    /// Any other scheme that isn't `file:`.
    UnsupportedScheme(String),
    /// A `#` specifier that names no mapping: `#` alone, or one ending in
    /// `/`, as Node refuses them.
    InvalidImportSpecifier,
    /// A `#` specifier from a module with no `package.json` at or above its
    /// directory, below any `node_modules` and any world-writable directory,
    /// whose `"imports"` it would resolve through.
    NoImportScope {
        /// The importer's directory, where the search started.
        dir: PathBuf,
        /// The world-writable directory the search stopped at, reading
        /// nothing in it; unset when it reached the filesystem's root or a
        /// `node_modules` directory.
        stopped_at: Option<PathBuf>,
    },
    /// A `#` specifier the nearest `package.json` at or above its importer's
    /// directory doesn't map: it has no `"imports"` object, no key matches,
    /// or the target is `null` or has no conditions.
    ImportNotDefined {
        /// The nearest `package.json`'s real path.
        package_json: PathBuf,
        /// Its `"imports"` keys, unset when it has no `"imports"` object.
        defined: Option<Vec<String>>,
    },
    /// A `#` specifier whose `"imports"` target names a package or a builtin
    /// module rather than a file: not a URL, and, a pattern's match
    /// substituted, a valid package name not starting with `#`. One naming
    /// a Node built-in leaves the resolver as
    /// [`ResolveErrorKind::ImportsNodeBuiltin`].
    ImportsPackage {
        /// The `"imports"` key that matched.
        key: String,
        /// The target, as JSON.
        target: Box<str>,
        /// What the target names, a pattern's match substituted.
        specifier: Box<str>,
    },
    /// A `#` specifier whose `"imports"` target is, a pattern's match
    /// substituted, exactly a name Node resolves bare as its built-in
    /// (`"#fs": "fs"`), refused as that built-in is. Its fields are boxed so
    /// the variant is no larger than the others, keeping every
    /// `ResolveError` small.
    ImportsNodeBuiltin {
        /// The `"imports"` key that matched.
        key: Box<str>,
        /// The target, as JSON.
        target: Box<str>,
        /// The built-in's name, without `node:`.
        name: Box<str>,
        /// Who imports it, which the fix is for.
        importer: Box<BuiltinImporter>,
    },
    /// A specifier the builtin table reserves without serving: the `.js`
    /// spelling of a builtin module's, a host module's not built yet, a
    /// module's whose members are modules of their own, or a respelling of
    /// any of these or of a builtin module's. It's refused ahead of
    /// any package lookup, so it never resolves to a package, gro's own Node
    /// implementation included.
    Reserved {
        /// What the table reserves it as.
        reserved: Reserved,
        /// The Node gro the fix of one not on gro yet sends it to.
        node_gro: NodeGroFix,
    },
    /// A specifier of Gro's package, or an embedded module's relative one,
    /// naming a module of Gro's library the run doesn't serve. Gro's
    /// package is gro's own, so such a specifier never resolves to a
    /// package, Gro's Node copy included.
    GroModule {
        /// The module's path in Gro's `src/lib`, as the specifier names it.
        path: Box<str>,
        /// Why it isn't served.
        fault: GroModuleFault,
    },
    /// A specifier of Gro's package that isn't a builtin, in a run that
    /// holds no copy of Gro's library: its embedder handed none in, as
    /// eval's doesn't, or the copy failed to load, for the reason given.
    NoGroLibrary(Option<Box<str>>),
    /// A specifier of an embedded module that leaves Gro's library: a
    /// relative one above `src/lib`, or one that is neither relative nor
    /// bare (absolute, a URL, a `#` specifier). An embedded module reaches
    /// Gro's other modules only by relative specifiers, and packages by
    /// name.
    OutsideGroLibrary,
    /// An embedded module's bare import that resolves to the project's own
    /// modules, a package of that name linked to the project's directory.
    /// The project's modules hold its grants, and Gro's library, which
    /// holds none, never imports them by name.
    GroImportsProject {
        /// The module's path, as the project's `"exports"` name it.
        path: PathBuf,
        /// The project root's real directory.
        project: PathBuf,
    },
    /// A package Gro's library imports that the project doesn't hold as Gro
    /// needs it: one of Gro's peer dependencies, missing or at a version
    /// outside its range, or one Gro doesn't declare.
    GroPeer {
        /// The package's name.
        name: Box<str>,
        /// What's wrong, boxed: a failure is the rare path, and it would
        /// size every resolution's error.
        fault: Box<PeerFault>,
    },
    /// The empty string.
    Empty,
    /// A specifier, its resolved URL, or its importer that isn't a valid
    /// file URL.
    InvalidUrl(UrlFault),
    /// A bare specifier whose package name is malformed: it starts with `.`,
    /// holds `%` or `\`, has an empty, `.`, or `..` segment, or is a scope
    /// with no name after it.
    InvalidPackageName,
    /// A bare specifier, other than a self-reference, from a module with no
    /// project root above it: no `package.json` outside `node_modules` that
    /// isn't a type marker, at or above the importer's directory and below
    /// any world-writable directory. No `node_modules` is searched without
    /// one.
    NoProjectRoot {
        /// The importer's directory, where the walk started.
        dir: PathBuf,
        /// The world-writable directory the walk stopped at, reading nothing
        /// in it; unset when it reached the filesystem's root.
        stopped_at: Option<PathBuf>,
    },
    /// No `node_modules/<name>` directory was found, from the importer up to
    /// the project root.
    PackageNotFound {
        /// The package name.
        name: String,
        /// The project root that bounded the search.
        bound: Box<PackageSearchBound>,
    },
    /// A package the search found through a world-writable directory: the
    /// `node_modules` it is in, its scope's directory, its own root, for a
    /// linked package the real directories holding it (up to the real
    /// `node_modules` it was found through or the importer's directories,
    /// else as many as its name has segments), or for a linked
    /// `node_modules` or scope directory its real parent. Any user can plant
    /// or replace a package there, so nothing of the package is read.
    WorldWritablePackage {
        /// The package name.
        name: String,
        /// The world-writable directory, the first checked of those that are
        /// (the `node_modules`, then the scope's, then a linked
        /// `node_modules`'s real parent, then a linked scope directory's,
        /// then a linked root's holders, outermost first, then the root).
        dir: PathBuf,
    },
    /// A `node_modules/<name>` directory without a `package.json`.
    NoPackageJson(PathBuf),
    /// A `package.json` that isn't a regular file or a JSON object, whose
    /// `"name"` or `"type"` isn't a string, or whose `"exports"` are
    /// malformed (subpath keys mixed with condition keys, numeric keys).
    InvalidPackageJson {
        /// Its real path.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// A package whose `package.json` has no `"exports"`, or one Node reads
    /// as none: `null`, a boolean, or a number.
    NoExports {
        /// The package's `package.json`.
        package_json: PathBuf,
        /// The Node gro the fix names.
        node_gro: NodeGroFix,
    },
    /// The subpath matches no `"exports"` key, or its target is `null`.
    NotExported {
        /// The subpath, `.` or `./…`.
        subpath: String,
        /// The package's `package.json`.
        package_json: PathBuf,
        /// The package's `"exports"` keys whose target this run's
        /// conditions resolve to a URL, so a key that exports nothing to
        /// this run (a `null` it reaches first, conditions it doesn't match,
        /// only invalid targets) isn't listed.
        exported: Vec<String>,
    },
    /// The subpath's target is conditional, and none of its conditions is one of
    /// the run's, or each one that is holds only unmatched conditions.
    NoMatchingCondition {
        /// The field the target is in.
        field: MapField,
        /// The subpath, `.` or `./…`, or the `#` specifier.
        subpath: String,
        /// The conditions that didn't match, in the package's order, a
        /// nested one after its matched parent and a dot (`gro.browser`).
        unmatched: Vec<String>,
        /// The conditions the run matches.
        conditions: Conditions,
    },
    /// The `"exports"` or `"imports"` target the subpath selected is
    /// invalid.
    InvalidTarget {
        /// The field the target is in.
        field: MapField,
        /// The key that matched.
        key: String,
        /// The target, as JSON.
        target: String,
        /// Why it's invalid.
        reason: TargetFault,
    },
    /// The part of the subpath a pattern's `*` matched has a `.`, `..`, or
    /// `node_modules` segment, or in `"imports"` spells one with the target
    /// around it, or substituted into the target, it makes an
    /// empty segment the target doesn't have (as a subpath ending in `/`
    /// does before a `/` in the target) or leaves the directory of the
    /// `package.json`.
    InvalidSubpath {
        /// The field the pattern is in.
        field: MapField,
        /// The pattern that matched.
        key: String,
        /// The part its `*` matched.
        matched: String,
    },
    /// A package exports the subpath as `path`, and loading it fails with
    /// `error`.
    Target {
        /// The file the package's `"exports"` name.
        path: PathBuf,
        /// Why it doesn't load.
        error: Box<Self>,
        /// The Node gro the fix names when `path` isn't an ES module.
        node_gro: NodeGroFix,
    },
    /// The `"imports"` of `package_json` map a `#` specifier to `path`, and
    /// loading it fails with `error`.
    ImportTarget {
        /// The `package.json` whose `"imports"` map it.
        package_json: PathBuf,
        /// The file they map it to.
        path: PathBuf,
        /// Why it doesn't load.
        error: Box<Self>,
    },
    /// The path has no extension. `suggestion` names the first sibling that
    /// exists with one, for the message only (resolution never probes).
    NoExtension {
        /// The specifier with the extension of an existing sibling.
        suggestion: Option<String>,
    },
    /// Nothing exists at the path. `ts_sibling` is set when a `.js`
    /// specifier's `.ts` sibling exists, or a `.mjs` specifier's `.mts` one.
    NotFound {
        /// The specifier with `.ts` in place of `.js`, or `.mts` in place of
        /// `.mjs`; for a package's target, the target's path.
        ts_sibling: Option<String>,
    },
    /// The path exists but isn't a regular file: a directory or a special
    /// file.
    NotAFile,
    /// A `.cts` file, TypeScript that compiles to `require` and
    /// `module.exports` rather than an ES module.
    CommonJs,
    /// A `.js` file whose nearest `package.json` doesn't set `"type":
    /// "module"`, so it isn't an ES module.
    NotModuleType {
        /// The `package.json` that doesn't set `"type": "module"`.
        package_json: PathBuf,
    },
    /// A `.js` file with no `package.json` above it to set `"type":
    /// "module"`, so it isn't an ES module.
    NoTypeScope {
        /// The world-writable directory the search stopped at, reading
        /// nothing in it; unset when it reached the filesystem's root or a
        /// `node_modules` directory.
        stopped_at: Option<PathBuf>,
    },
    /// A `.tsx` file: JSX isn't supported.
    Jsx,
    /// A declaration file (`.d.ts`, `.d.mts`, `.d.cts`), which holds only
    /// types.
    Declaration,
    /// A Svelte module, whose runes need the Svelte compiler: a name with
    /// `.svelte.` in it that ends in `.js` or `.ts`, the rule
    /// vite-plugin-svelte compiles by default (`.svelte.ts`,
    /// `.svelte.test.ts`). `.svelte.mts` is outside it, so it loads as
    /// TypeScript. Its fix names the Node gro.
    SvelteModule(NodeGroFix),
    /// An extension that isn't loaded as a module.
    UnsupportedExtension(String),
    /// The module's real path is outside the root it must stay inside: the
    /// importer's, for a relative or absolute specifier; the package's, for
    /// an `"exports"` target; and for a self-reference, its package's
    /// directory and the importer's root both.
    OutsideRoot {
        /// The module's real path, or its path as written when that is
        /// already outside the root.
        path: PathBuf,
        /// The root's real directory.
        root: PathBuf,
        /// The package's name when the root is an installed package's, not
        /// linked, whose files are the package's to fix, not the user's.
        package: Option<Box<str>>,
    },
    /// The module's path has a `node_modules` segment below the root it must
    /// stay inside, by its real path or as written. Only a bare specifier
    /// reaches into `node_modules`, through the package's `"exports"`.
    IntoNodeModules {
        /// The module's path: its real path, or the path as written when
        /// that is where the segment is.
        path: PathBuf,
        /// The root's real directory.
        root: PathBuf,
    },
    /// The module's real path is inside another admitted root, nested in the
    /// one it must stay inside: a package's, which only a bare specifier
    /// reaches, through its `"exports"`, or the project's, which a package
    /// never reaches.
    IntoPackageRoot {
        /// The module's real path.
        path: PathBuf,
        /// The nested root.
        root: Box<Root>,
    },
    /// A package's module imports, by a bare specifier other than its own
    /// package's self-reference, a module of the project's own root: the
    /// project linked into `node_modules` (`node_modules/app -> ..`, a
    /// workspace sibling that depends back on the app). Relative and
    /// absolute specifiers stay inside the package's root, so a bare one is
    /// the only way across, and through one a package would reach the
    /// grants the project's modules hold. The project's own bare imports
    /// of itself are unaffected.
    PackageImportsProject {
        /// The importing package's name.
        package: Box<str>,
        /// The module's path, as the project's `"exports"` name it.
        path: PathBuf,
        /// The project root's real directory.
        project: PathBuf,
    },
    /// An entry inside `node_modules` but in no package: a file directly in
    /// it, or in a directory that names no package (`.bin`, `.deno`), so it
    /// has no origin.
    InNoPackage(PathBuf),
    /// A module recorded inside one root is inside another one admitted
    /// after it, so which root it has would depend on the import order: a
    /// file reached by a relative specifier and then admitted with its
    /// package, or the reverse. The module loader raises it, since the
    /// resolver records nothing.
    RootConflict {
        /// The module's real path.
        path: PathBuf,
        /// The root it was recorded inside.
        recorded: Box<Root>,
        /// The root admitted around it.
        admitted: Box<Root>,
    },
    /// The path leads into a symlink loop, so it names no file or directory.
    SymlinkLoop(PathBuf),
    /// Reading the tree failed.
    Io {
        /// The path that failed to read.
        path: PathBuf,
        /// The failure's kind.
        kind: io::ErrorKind,
        /// The failure's message, for display.
        message: String,
    },
    /// A file a resolution read is not, at its path, the one an earlier
    /// resolution in the run read there
    /// ([`ReadRefusal::ReplacedSinceFirstRead`](super::tree::ReadRefusal::ReplacedSinceFirstRead)).
    ReadReplacedSinceFirstRead(PathBuf),
    /// A file a resolution read was replaced, or a directory on its path
    /// was, between its lookup and its read
    /// ([`ReadRefusal::ReplacedSinceLookup`](super::tree::ReadRefusal::ReplacedSinceLookup)).
    ReadReplacedSinceLookup(PathBuf),
    /// A file a resolution read lies outside the box the reads are confined
    /// to ([`ReadRefusal::OutsideBox`](super::tree::ReadRefusal::OutsideBox)),
    /// with what would let it through.
    ReadOutsideBox(PathBuf, OutsideBoxFix),
    /// A file a resolution read is none the run read before it started for
    /// an entry in no project, and no directory its loader reads from disk
    /// holds it
    /// ([`ReadRefusal::OutsideGraph`](super::tree::ReadRefusal::OutsideGraph)).
    ReadOutsideGraph(PathBuf),
}

/// Why a package Gro's library imports isn't one it may load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerFault {
    /// Gro's `package.json` declares no peer dependency of the name, so
    /// no range says which versions Gro's library works with.
    Undeclared,
    /// The project root's `node_modules` holds no package of the name.
    Missing {
        /// The range Gro declares for it.
        range: Box<str>,
        /// The `node_modules` searched.
        node_modules: PathBuf,
    },
    /// The package's version is outside the range Gro declares, or isn't
    /// one a range can be checked against.
    OutOfRange {
        /// The range Gro declares for it.
        range: Box<str>,
        /// Its `package.json`'s `"version"`, unset when that isn't a
        /// string.
        version: Option<Box<str>>,
        /// The package's real root.
        dir: PathBuf,
    },
    /// The range Gro declares isn't one the resolver reads, which a copy
    /// the build made never holds.
    UnreadRange(Box<str>),
}

/// The Node gro a fix sends code gro can't run to, as the fix names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeGroFix {
    /// The one a project installs ([`ON_NODE_GRO`]).
    Installed,
    /// Gro's own checkout's ([`CHECKOUT_GRO`]), a path relative to the
    /// checkout's root, which the fix says to run it from.
    Checkout,
    /// The one `gro task` falls back to for a task the project's policy
    /// file doesn't list, the run being the listed task by this key
    /// ([`Roots::listed_task`]), so the fix is to drop its entry: run on
    /// the Node gro by hand, it would run there once and on gro again the
    /// next time.
    Unlist(Arc<String>),
}

impl NodeGroFix {
    /// The Node gro of a run with `roots`: dropping the task's entry when
    /// the run is a task the policy file lists ([`Roots::listed_task`]),
    /// else the checkout's when the project is Gro's own checkout
    /// ([`Roots::gro_checkout`]).
    pub(crate) fn of(roots: &Roots) -> Self {
        roots.listed_task().map_or_else(
            || {
                if roots.gro_checkout() {
                    Self::Checkout
                } else {
                    Self::Installed
                }
            },
            |task| Self::Unlist(Arc::clone(task)),
        )
    }
}

impl fmt::Display for NodeGroFix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Installed => f.write_str(ON_NODE_GRO),
            Self::Checkout => write!(
                f,
                "unconfined on the Node gro from the checkout's root ({CHECKOUT_GRO} <args>)"
            ),
            Self::Unlist(task) => write!(
                f,
                "unconfined on the Node gro, by dropping {task} from {POLICY_FILE}'s tasks, so \
                 {BINARY_NAME} task falls back to it"
            ),
        }
    }
}

/// Why a module of Gro's library isn't served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroModuleFault {
    /// One of Gro's modules that run only on Node, which gro leaves
    /// out of its copy, with the Node gro its fix sends it to.
    NodeOnly(NodeGroFix),
    /// No module of Gro's has the path.
    Missing,
    /// A module under `internal/`, which Gro's package doesn't export, as
    /// its `"exports"` null `./internal/*`.
    Internal,
    /// The `.js` spelling of an embedded module's `.ts` path.
    JsSpelling,
}

/// Why a specifier, its resolved URL, or its importer isn't a valid file
/// URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlFault {
    /// Joining the specifier to the importer, or an `"exports"` target to
    /// its package's root, failed.
    Join(url::ParseError),
    /// The URL names no local path.
    NoLocalPath,
    /// The importer's URL names no local path.
    ImporterNoLocalPath,
    /// The resolved path, as the URL writes it, has an encoded `/` or `\`
    /// (`%2F` or `%5C`), which would decode to a separator the URL never
    /// had.
    EncodedSeparator(String),
    /// The resolved path, as the URL writes it, has an encoded NUL (`%00`),
    /// which no path holds.
    EncodedNul(String),
    /// The entry's path, joined to the working directory, isn't absolute.
    NotAbsolute,
}

/// The project root that bounded a `node_modules` search: the first
/// `package.json` at or above the importer's directory, outside
/// `node_modules`, that isn't a type marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageSearchBound {
    /// Its directory, whose `node_modules` was the last searched.
    pub dir: PathBuf,
    /// Its `package.json`'s real path; none where the directory bounds the
    /// search as the holder of the `node_modules` the importer is in.
    pub package_json: Option<PathBuf>,
    /// The nearest `package.json` above it and below any world-writable
    /// directory, whose `node_modules` aren't searched, as an npm or yarn
    /// workspace's root's aren't.
    pub above: Option<PathBuf>,
}

/// The field of a `package.json` that maps specifiers to targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapField {
    /// `"exports"`, a package's subpaths.
    Exports,
    /// `"imports"`, the `#` specifiers of the modules below it.
    Imports,
}

impl fmt::Display for MapField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Exports => "exports",
            Self::Imports => "imports",
        })
    }
}

/// Why an `"exports"` or `"imports"` target is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFault {
    /// It starts with `../` or `/`, or is a URL, so its text reaches outside
    /// the package. A target that starts with none of these or `./` is
    /// [`TargetFault::Bare`] in `"exports"`, and in `"imports"`
    /// [`ResolveErrorKind::ImportsPackage`] when it names a package, else
    /// [`TargetFault::NamesNothing`].
    NotRelative,
    /// An `"exports"` target that doesn't start with `./`, `../`, or `/` and
    /// isn't a URL (`x.js`, `.x`, `""`), which names nothing in the package
    /// and reaches nowhere outside it. An array falls back past it, as past
    /// [`TargetFault::NotRelative`].
    Bare,
    /// An `"imports"` target that doesn't start with `./`, `../`, or `/`,
    /// isn't a URL, and, a pattern's match substituted, names no package
    /// (`""`, `.`, `.x`, `@x`, a `#` specifier). Node resolves it
    /// as a bare specifier, never as a target, so an array doesn't fall back past it.
    NamesNothing,
    /// It has a `.`, `..`, or `node_modules` segment, percent-encoded or not.
    Segment,
    /// An `"imports"` target has an empty segment: a `//`, or a trailing `/`.
    EmptySegment,
    /// It resolves outside the directory of its `package.json`.
    Outside,
    /// It isn't a string, an array, an object, or `null`.
    NotATarget,
}

impl ResolveErrorKind {
    /// Whether the resolver refused the import for what the specifier names
    /// and the files on disk hold, a missing file included: the specifier, the
    /// project, or a package must change for it to resolve, the common case.
    /// Otherwise reading the tree failed (an I/O error, a symlink loop, a
    /// file replaced mid-run, a read refused) or the caller broke an
    /// invariant (an importer with no local path,
    /// [`UrlFault::ImporterNoLocalPath`]), which no change to the import
    /// fixes.
    pub const fn is_refusal(&self) -> bool {
        !matches!(
            self,
            Self::Io { .. }
                | Self::SymlinkLoop(_)
                | Self::ReadReplacedSinceFirstRead(_)
                | Self::ReadReplacedSinceLookup(_)
                | Self::ReadOutsideBox(..)
                | Self::ReadOutsideGraph(_)
                | Self::InvalidUrl(UrlFault::ImporterNoLocalPath)
        )
    }

    /// Whether this refuses by a rule that guards the run's boundaries,
    /// rather than finding nothing there to load: a remote, inline, or other
    /// scheme (`https:`, `data:`, `ext:`, `builtin:`), whose module would have
    /// no path in a root to take an origin from, a Node built-in, by a
    /// `node:` specifier (one naming no built-in gro knows of included, since
    /// a newer Node may have it) or a bare name Node resolves as one, or a
    /// `#` specifier whose `"imports"` target is such a bare name, which no
    /// grant allows, a name the builtin table reserves, a percent-encoded
    /// separator or NUL in a path, a package found through a world-writable
    /// directory, a path or `"exports"` target that leaves its root or
    /// crosses into another's, an `"exports"` or `"imports"` target starting
    /// with `../` or `/` or a URL like `node:fs`, with a `.`, `..`, or
    /// `node_modules` segment, or leaving its package by its text, or an
    /// `"imports"` one with an empty segment,
    /// which Node loads, a package's import of
    /// the project, a module of Gro's library reaching outside it or importing the project
    /// by name, a specifier of Gro's naming a module the run doesn't serve
    /// or a peer of Gro's missing or out of its range, or one in a run that
    /// holds no copy of Gro's library, a module whose origin is unclear, or a
    /// read outside the box or outside the files an entry in no project's run
    /// read before it started. Gro's package is gro's own, so what a run
    /// serves of it, like what the builtin table reserves, is one of gro's
    /// rules, never an optional dependency to probe for. Nothing there is a
    /// missing file or package, a malformed specifier or package (an
    /// `"exports"` or `"imports"` target that isn't a target at all, as a
    /// number, or one naming nothing, as `x.js` in `"exports"` or `.x` in
    /// `"imports"`, all of which Node refuses too), a format
    /// or feature `gro` doesn't load (a `.cts` file or a `.js` one
    /// outside `"type": "module"`, JSX, an unsupported extension, a
    /// registry, a `#` specifier mapped to a package that isn't a Node
    /// built-in), or a failed read: the
    /// same for every importer, and what probing for an optional dependency
    /// meets. A rule's refusal of an `import()` fails a `gro run` even when
    /// the program catches it.
    ///
    /// A target refused for its text counts though Node refuses it too:
    /// its text reaches past its package (a parent, an absolute path, a URL,
    /// `node_modules`), so a caught refusal is a reach for what the package
    /// doesn't hold, which the run's exit code shows; a target that names
    /// nothing or isn't one reaches nowhere. Of an array's invalid targets
    /// the last is the error, so it alone decides. Kind: the count is a review
    /// signal; what holds the package's edge is the refusal itself.
    ///
    /// A Node built-in counts so that a run exiting 0 says no `import()`
    /// of one was refused and quietly caught, as code that probes for Node
    /// and branches does, its output then differing from the Node gro's.
    /// Kind: a guardrail against careless code, not a boundary (no grant
    /// allows a built-in either way). Code that means to detect Node
    /// without failing the run does so unrecorded: `typeof process` or any
    /// other global it reads, or `import.meta.resolve('node:os')`, which
    /// imports nothing.
    pub fn guards_a_boundary(&self) -> bool {
        match self {
            Self::Remote
            | Self::UnsupportedScheme(_)
            | Self::NodeBuiltin { .. }
            | Self::Reserved { .. }
            | Self::InvalidUrl(UrlFault::EncodedSeparator(_) | UrlFault::EncodedNul(_))
            | Self::WorldWritablePackage { .. }
            | Self::InvalidTarget {
                reason:
                    TargetFault::NotRelative
                    | TargetFault::Segment
                    | TargetFault::EmptySegment
                    | TargetFault::Outside,
                ..
            }
            | Self::ImportsNodeBuiltin { .. }
            | Self::InvalidSubpath { .. }
            | Self::OutsideRoot { .. }
            | Self::IntoNodeModules { .. }
            | Self::IntoPackageRoot { .. }
            | Self::PackageImportsProject { .. }
            | Self::OutsideGroLibrary
            | Self::GroImportsProject { .. }
            | Self::GroModule { .. }
            | Self::GroPeer { .. }
            | Self::NoGroLibrary(_)
            | Self::InNoPackage(_)
            | Self::RootConflict { .. }
            | Self::ReadOutsideBox(..)
            | Self::ReadOutsideGraph(_) => true,
            Self::Target { error, .. } | Self::ImportTarget { error, .. } => {
                error.guards_a_boundary()
            }
            Self::Registry
            | Self::ImportsPackage { .. }
            | Self::InvalidTarget {
                reason: TargetFault::Bare | TargetFault::NamesNothing | TargetFault::NotATarget,
                ..
            }
            | Self::InvalidImportSpecifier
            | Self::NoImportScope { .. }
            | Self::ImportNotDefined { .. }
            | Self::Empty
            | Self::InvalidUrl(
                UrlFault::Join(_)
                | UrlFault::NoLocalPath
                | UrlFault::ImporterNoLocalPath
                | UrlFault::NotAbsolute,
            )
            | Self::InvalidPackageName
            | Self::NoProjectRoot { .. }
            | Self::PackageNotFound { .. }
            | Self::NoPackageJson(_)
            | Self::InvalidPackageJson { .. }
            | Self::NoExports { .. }
            | Self::NotExported { .. }
            | Self::NoMatchingCondition { .. }
            | Self::NoExtension { .. }
            | Self::NotFound { .. }
            | Self::NotAFile
            | Self::CommonJs
            | Self::NotModuleType { .. }
            | Self::NoTypeScope { .. }
            | Self::Jsx
            | Self::Declaration
            | Self::SvelteModule(_)
            | Self::UnsupportedExtension(_)
            | Self::SymlinkLoop(_)
            | Self::Io { .. }
            | Self::ReadReplacedSinceFirstRead(_)
            | Self::ReadReplacedSinceLookup(_) => false,
        }
    }

    /// Whether this refuses a Node built-in gro knows of, by a `node:`
    /// specifier, a bare name Node resolves as one, or a `#` specifier
    /// mapped to such a name: what was asked for is Node's, so the Node gro
    /// would run it. A `node:` specifier naming no built-in gro knows of is
    /// refused ([`ResolveErrorKind::guards_a_boundary`]) without saying so.
    pub fn names_node_builtin(&self) -> bool {
        match self {
            Self::NodeBuiltin { name, bare, .. } => *bare || is_known_node_builtin(name),
            Self::ImportsNodeBuiltin { .. } => true,
            _ => false,
        }
    }
}

/// Writes `count` specifiers quoted, joined as a list by `conjunction`
/// (`or`, `and`): `'a'`, `'a' or 'b'`, `'a', 'b', or 'c'`.
pub(super) fn write_specifiers<'a>(
    f: &mut fmt::Formatter<'_>,
    specifiers: impl Iterator<Item = &'a str>,
    count: usize,
    conjunction: &str,
) -> fmt::Result {
    let last = count.saturating_sub(1);
    for (i, specifier) in specifiers.enumerate() {
        match i {
            0 => {}
            _ if i == last && last == 1 => write!(f, " {conjunction} ")?,
            _ if i == last => write!(f, ", {conjunction} ")?,
            _ => f.write_str(", ")?,
        }
        write!(f, "'{specifier}'")?;
    }
    Ok(())
}
