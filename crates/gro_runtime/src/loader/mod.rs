//! The `deno_core` module loader: a thin adapter over [`crate::resolver`] that
//! reads the resolved modules from disk, stripping TypeScript's types in
//! process ([`strip`]). The rules it applies are `src/docs/resolver.md`'s (a
//! file loaded is the file resolved, origins, root conflicts) and
//! `src/docs/typescript.md`'s; this covers how the loader holds them.
//!
//! Static imports, `import()`, and `import.meta.resolve` all reach
//! `resolver::resolve_from`, from the importer's recorded root. The entry
//! module is resolved before the runtime starts
//! ([`resolver::resolve_entry`](crate::resolver::resolve_entry)), so its URL
//! arrives here already final, with the roots its graph starts with.
//!
//! The loader owns the graph's [`Roots`], the [`Root`](crate::resolver::Root)
//! each URL resolved inside, and its [`FileId`],
//! and passes the roots into every resolution. A bare specifier's package
//! root is admitted when it resolves, and one admitted around a module
//! already recorded inside an outer one is refused
//! ([`crate::resolver::ResolveErrorKind::RootConflict`]).
//! `import.meta.resolve` admits and records nothing. A module is read only
//! from a file opened without blocking and found to have its recorded
//! identity, never from the path again; the first resolution's record
//! stands, and a URL already loaded is served from `deno_core`'s module map,
//! so an import of it skips the walk for a `.js` file's `"type"`
//! ([`resolver::IsLoaded`](crate::resolver::IsLoaded) has the one case
//! that loads again unwalked).
//!
//! Every load failure, a strip's refusal included, reaches JS as a
//! `TypeError`, which `import()` can catch: `deno_core` rethrows each as one,
//! whatever its class.
//!
//! A builtin ([`Resolved::Builtin`](crate::resolver::Resolved::Builtin)) is
//! checked against the run's [`Authority`] at link time, for a static import
//! and `import()` alike: one whose grant the importer isn't granted is
//! refused ([`FailureReason::NotGranted`]), the message naming the grant. A
//! loader made without an authority, as eval's is, imports no builtin, a
//! grant-free one included, checked before the grant; a confined run's
//! package module is granted only what both the run grants and the project's
//! policy file accepts for its package ([`grant`]), and imports a grant-free
//! builtin as the project does, while an unconfined run grants every module
//! every builtin. A granted import returns the builtin's `builtin:` URL, which
//! `deno_core` serves as the builtin's synthetic module, never asking the
//! loader to load it.
//! `import.meta.resolve` returns that URL to any importer, granted or not:
//! it imports nothing, and the URL imports nothing either, its scheme
//! refused from source.
//!
//! `deno_core` runs a builtin's backing script the first time a run imports
//! it, and an `import()`'s inside the call, on its caller's stack. So the
//! loader answers `deno_core`'s `should_load_synthetic_esm` from the stack
//! left: a first `import()` of a builtin with less than
//! [`headroom::BUILTIN_IMPORT_STACK`] left has its module built from the
//! event loop instead, the script run whole there, and settles a
//! turn later (`headroom.rs` has why, and the measurement behind the
//! amount). The grant is checked as the import resolves, before
//! `deno_core` asks, so what a rule refuses doesn't depend on the stack.
//!
//! A module of Gro's embedded library
//! ([`Resolved::Embedded`](crate::resolver::Resolved::Embedded)) has no
//! file: it's recorded with its path and code, its origin
//! [`Origin::Embedded`](crate::resolver::Origin::Embedded), which the grant
//! check refuses every builtin that needs a grant under any authority, and
//! loads from its code as it is, never read or stripped, since the copy was
//! stripped when it was made. Its imports resolve from its path in the
//! library (`resolver::resolve_from_embedded`).
//!
//! A JS module loaded from disk, read there or served from the pre-pass's
//! read graph, is handed the code cache of a peer file of Gro's whose code
//! it is byte for byte, once the run has loaded Gro's library, which holds
//! that cache (`code_cache::peers`); one loaded before, and any other,
//! compiles from its source. A builtin's backing script is handed the code
//! cache the run's engine's blob holds of its template, matched by its
//! source (`code_cache::scripts`), which the runtime hands the loader as it
//! starts; anything unmatched compiles from its source.
//!
//! An entry the embedder generated
//! ([`GeneratedEntry`](crate::GeneratedEntry)) has no file either: it's
//! recorded with the root it was given and its source, which it loads from
//! as it is, JS never stripped, its origin its root's, the
//! project's. Its URL's scheme is refused from source, so no module imports
//! it, and its imports resolve from its root as a module there does, but
//! for a relative specifier, which has no path to join and is refused.
//!
//! An `import()` in code compiled from a string (an `eval`, a `Function`
//! constructor, a string passed to a timer) is refused, whatever it names
//! and whatever its attributes, ahead of every other check of the import
//! but eval's own rules ([`FailureReason::StringCompiledImport`]): V8 names
//! as its importer the function that compiled it, or for a string timer the
//! runtime's own timer script, and gro gives the code neither's imports.
//! Its record names no importer. A function such code calls that was
//! defined in a module imports as that module.
//!
//! Import attributes are refused: an attribute under any key but `type`
//! before anything resolves, as the language orders it, for a file and a
//! builtin alike ([`LoadFailure::UnsupportedAttribute`]); any attribute of
//! an import that resolves to a builtin, before its grant is checked, the
//! builtin neither admitted nor linked ([`LoadFailure::BuiltinAttributes`]),
//! whether the table names it, a module of Gro's library names a host
//! module's file, or Gro's own checkout does, which may read its
//! `package.json` for a `#` specifier first; and a file's `type` when it
//! loads, before it's read, against its format by its name: a `.json` file
//! loads as a JSON module only `with {type: 'json'}`, and any other module
//! only with no `type` ([`LoadFailure::ModuleType`]). A static import's
//! attributes and an `import()`'s alike reach the loader, the latter through gro's patch of
//! `deno_core`, since the runtime's import-attributes callback, the
//! unpatched route, runs on every static import as well.
//!
//! Its [`Rules`] refuse more than the resolver does, for eval: every
//! `import()`, before anything is resolved, and every import from the
//! driver, a module whose source the host provides and that resolves to
//! itself, as the root of its own load, and to nothing else. Both are
//! recorded as failures of their own ([`FailureReason::DriverImport`],
//! [`FailureReason::DynamicImport`]). The default rules refuse nothing more.
//!
//! With [`Rules::box_roots`] set, as eval sets them, every read the loader
//! makes, a module's or a `package.json`'s, is checked against the box first
//! (`boxed.rs`), one served from an earlier read's bytes
//! ([`RecordingTree`](reads::RecordingTree)) included. A refused read is
//! recorded once ([`Loader::breach`]) for the caller to fail the run on,
//! whatever the run did with the error, and, recording in full, as the
//! failure of its resolution or load
//! ([`crate::resolver::ResolveErrorKind::ReadOutsideBox`],
//! [`LoadFailure::OutsideBox`]).
//!
//! With a read graph ([`Loader::with_read_graph`]), as `gro run` gives an
//! entry with no project's `package.json` at or above it in a confined
//! run, every module and `package.json` read before the run started is
//! served from that read by its identity, never read again, and any other
//! is read from disk only beneath a directory `--allow-read=` names, the
//! rest refused, needing that flag ([`prepass`]).
//!
//! An `import()` refused by one of gro's rules
//! ([`FailureReason::guards_a_boundary`]), or an import in a module it
//! loads, is listed in the loader's [`Refusals`], whatever the graph
//! records and whatever the program does with the rejection, which
//! [`run_main`](crate::run_main) returns for its caller to fail the run by.
//! `import.meta.resolve`, which imports nothing, lists none, and neither
//! does a static import of the entry's graph, whose refusal ends the run as
//! its error.
//!
//! The loader keeps the run's [`Graph`], recording as [`Recording`] says (the
//! graph's module doc lists the record, each loaded module's
//! [`ModuleFormat`](crate::resolver::ModuleFormat) among it); recording in
//! full, resolutions read through a [`RecordingTree`](reads::RecordingTree).
//! Either way the graph keeps each `package.json`'s parse for the run
//! ([`ParsedPackages`]), so a settled file
//! its lookup finds unchanged isn't read or parsed again.
//! Recording changes nothing JS sees but how that tree treats a file read again
//! mid-run: one rewritten in place is served its first read's bytes, and one
//! replaced is refused. Every error keeps its message and class. `deno_core`
//! resolves every import of a graph `import()` loads as dynamic ([`Reach`]),
//! not only the call's own.

mod boxed;
pub mod grant;
pub mod graph;
pub mod headroom;
mod load;
pub mod prepass;
pub mod reads;
pub mod refused;
mod resolve;
pub mod strip;
pub mod walk;
mod walk_memo;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use deno_core::error::ModuleLoaderError;
use deno_core::{
    ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader, ModuleSource,
    ModuleSourceCode, ModuleSpecifier, ModuleType, RequestedModuleType, ResolutionKind,
    SourceCodeCacheInfo,
};
use url::Url;

use crate::bootstrap::Instances;
use crate::code_cache::scripts::ScriptCache;
use crate::confine::BoxRoots;
use crate::embed::{Embed, LoadEmbed};
use crate::file_id::FileId;
use crate::resolver::{
    Conditions, DiskTree, EmbeddedModule, OutsideBoxFix, ParsedPackages, Resolution, Roots,
    SourceTree,
};
use crate::stack::shown_url;
use crate::{Authority, BINARY_NAME};
use boxed::{BoxCheck, Boxed};
use graph::{
    Failure, FailureReason, Graph, LoadFailure, Position, Reach, Reached, Record, Recording,
};
use headroom::Headroom;
use load::{load, load_embedded, load_generated};
use prepass::{ReadGraph, Served, ServedTree, needs_read_flag};
use reads::Reads;
use refused::{NetNeeds, NotGranted, Refusals};
use resolve::{Granting, resolve_into};

/// The run's record of refusals as the run's state holds it, where any
/// native member reaches it: the loader's, which lists each `import()`
/// it refuses by rule, and each call a native member refuses for a grant,
/// which the member records as it throws. `exit` takes it and hands it to the
/// embedder's step, so a run its program ends reports its refusals as one
/// that ends on its own does.
#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Default))]
pub struct RefusalLog(Rc<RefCell<Refusals>>);

impl RefusalLog {
    /// The refusals recorded so far, taken: the record starts again.
    pub fn take(&self) -> Refusals {
        self.0.take()
    }

    /// Records a call a native member refused about `target`, throwing
    /// `not_granted`, `refused` naming its module and what would have
    /// allowed it ([`Refusals::record_not_granted`]).
    pub fn record_not_granted(&self, refused: NotGranted, target: &str) {
        self.0.borrow_mut().record_not_granted(refused, target);
    }

    /// Records an `fs` call refused `outside_root` about `target`, a path
    /// a root of the run already grants the call
    /// ([`Refusals::record_outside_granted`]).
    pub fn record_outside_granted(&self, target: &str) {
        self.0.borrow_mut().record_outside_granted(target);
    }

    /// Records a `net` refusal another machine's answer brought
    /// ([`Refusals::record_net_answer`]).
    pub fn record_net_answer(&self, target: &str, needs: NetNeeds) {
        self.0.borrow_mut().record_net_answer(target, needs);
    }
}

/// Resolves through the strict resolver over the disk, and loads `.js` and
/// `.mjs` files as ES modules, `.ts` and `.mts` files as ES modules
/// stripped of their types, `.json` files imported `with {type: 'json'}` as
/// JSON modules, and Gro's embedded modules as they are.
#[derive(Debug)]
pub struct Loader {
    /// What the graph resolved and loaded, and, recording in full, the rest
    /// of its record.
    graph: RefCell<Graph>,
    /// What was refused by rule so far: `import()`s, and the native
    /// members' calls a [`RefusalLog`] records.
    refused: Rc<RefCell<Refusals>>,
    /// [`Rules::refuse_dynamic_import`].
    refuse_dynamic_import: bool,
    /// [`Rules::driver`].
    driver: Option<Url>,
    /// The box of [`Rules::box_roots`], and the first read it refused.
    box_check: BoxCheck,
    /// The import graph read before the run started, which serves the
    /// loads and the `package.json` reads of an entry in no project
    /// ([`Loader::with_read_graph`]).
    served: Option<Served>,
    /// The run's authority, which each builtin import is checked against;
    /// unset, no builtin is imported.
    authority: Option<Authority>,
    /// The instances the authority declares ([`Instances::of`]), which a
    /// package's import of a row resolves to.
    instances: Instances,
    /// The stack left where `deno_core` asks whether to build a builtin's
    /// module there.
    headroom: Headroom,
    /// Whether a Node built-in gro knows of was refused, by an import or
    /// `import.meta.resolve`, caught or not.
    node_builtin_refused: Cell<bool>,
    /// The run's engine's blob of the lazily loaded scripts' code cache,
    /// undecoded, empty for none ([`Loader::hand_script_cache`]).
    script_cache: Cell<&'static [u8]>,
}

/// What a loader refuses beyond the resolver's rules, fixed when it is made.
/// The default refuses nothing more, as `gro run` loads.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// Refuses every `import()`, whatever its specifier, before resolving
    /// it, so nothing a dynamic import names is read.
    pub refuse_dynamic_import: bool,
    /// The URL of the driver, a module whose source the host provides
    /// itself (eval's stdin driver): it resolves to itself as the root of
    /// its own load, and every import and `import.meta.resolve` from it is
    /// refused, since it has no place on disk to resolve against.
    pub driver: Option<Url>,
    /// The roots of the box the run's process is confined to: a module or a
    /// `package.json` whose real path lies under none of them isn't read.
    pub box_roots: Option<BoxRoots>,
}

/// Why an import from the driver is refused, the reason in its message.
const DRIVER_IMPORT_FREE: &str = "a stdin driver is import-free";

/// The one import attribute key supported, as the language names it: an
/// attribute under any other is refused before anything resolves.
const SUPPORTED_ATTRIBUTE: &str = "type";

/// The referrer `deno_core` names for the root of a load it starts itself,
/// as it resolves a side module's own URL, the driver's (an internal of
/// `deno_core`'s, not a URL).
const ROOT_REFERRER: &str = ".";

/// Where a recorded URL's module comes from, as loading reads its record.
#[derive(Clone)]
enum Source {
    /// The file the resolution found.
    File(FileId),
    /// Gro's embedded module.
    Embedded(EmbeddedModule),
    /// The entry the embedder generated, with its source.
    Generated(String),
    /// A builtin, which `deno_core` serves without a load.
    Builtin,
}

/// A failed resolution or load: the reason as data, which the graph records
/// when it records failures ([`Graph::fail`]), and the message of the error
/// `deno_core` rethrows to JS, or [`Unshown`] for a walk that keeps only the
/// reason.
#[derive(Debug, Clone)]
struct Refused<M = String> {
    /// Why, boxed, since it can hold a
    /// [`crate::resolver::ResolveErrorKind`], and a failure
    /// is the rare path.
    reason: Box<FailureReason>,
    /// The message JS sees.
    message: M,
}

impl Refused {
    /// A refusal for `reason`, reaching JS as a `TypeError` with `message`:
    /// `deno_core` rethrows every load failure to JS as a `TypeError`
    /// (`js_class_and_message_to_exception`), so no other class is given.
    fn new(reason: FailureReason, message: String) -> Self {
        Self {
            reason: Box::new(reason),
            message,
        }
    }
}

impl<M: RefusalMessage> Refused<M> {
    /// A refusal for `reason`, its message made by `message` only where `M`
    /// is one that's shown.
    fn of(reason: FailureReason, message: impl FnOnce() -> String) -> Self {
        Self {
            message: M::build(message),
            reason: Box::new(reason),
        }
    }
}

/// A refusal's message, built only by a caller that shows it: the loader's,
/// for the error it rethrows to JS ([`String`]), and never by a walk that
/// keeps only the reason ([`Unshown`]), which meets a refused import at
/// every builtin it reaches and would format each message only to drop it.
trait RefusalMessage {
    /// The message `message` makes, or none.
    fn build(message: impl FnOnce() -> String) -> Self;
}

impl RefusalMessage for String {
    fn build(message: impl FnOnce() -> Self) -> Self {
        message()
    }
}

/// No message: a refusal whose reason alone is kept.
#[derive(Debug, Clone, Copy)]
struct Unshown;

impl RefusalMessage for Unshown {
    fn build(_message: impl FnOnce() -> String) -> Self {
        Self
    }
}

impl Loader {
    /// A loader for the graph of `entry`, already resolved with `roots`,
    /// recording as `recording` says, importing no builtin.
    pub fn new(entry: &Resolution, roots: Roots, recording: Recording) -> Self {
        Self::of(Graph::new(entry, roots, recording))
    }

    /// A loader for the graph of the entry the embedder generated at `url`,
    /// with `source`, inside the project's root of `roots`, recording as
    /// `recording` says, importing no builtin.
    pub fn generated(url: &Url, source: String, roots: Roots, recording: Recording) -> Self {
        Self::of(Graph::generated(url, source, roots, recording))
    }

    /// A loader of `graph`, refusing nothing beyond the resolver's rules,
    /// importing no builtin.
    fn of(graph: Graph) -> Self {
        Self {
            graph: RefCell::new(graph),
            refused: Rc::default(),
            refuse_dynamic_import: false,
            driver: None,
            box_check: BoxCheck::new(None, OutsideBoxFix::NoFlag),
            served: None,
            authority: None,
            instances: Instances::default(),
            headroom: Headroom::default(),
            node_builtin_refused: Cell::new(false),
            script_cache: Cell::new(&[]),
        }
    }

    /// Hands the loader `blob`, the run's engine's blob of the lazily
    /// loaded scripts' code cache (`code_cache::scripts`), which the
    /// runtime picks as it starts, from its snapshot by its engine.
    pub(crate) fn hand_script_cache(&self, blob: &'static [u8]) {
        self.script_cache.set(blob);
    }

    /// The loader, its packages' `"exports"` and `"imports"` matching
    /// `conditions` ([`Graph::with_conditions`]).
    #[must_use]
    pub fn with_conditions(self, conditions: Conditions) -> Self {
        let graph = self.graph.into_inner().with_conditions(conditions);
        Self {
            graph: RefCell::new(graph),
            ..self
        }
    }

    /// The loader, its graph's resolutions served the `package.json` files
    /// in `parsed` ([`Graph::with_parsed`]).
    #[must_use]
    pub fn with_parsed(self, parsed: ParsedPackages) -> Self {
        let graph = self.graph.into_inner().with_parsed(parsed);
        Self {
            graph: RefCell::new(graph),
            ..self
        }
    }

    /// The loader, granting the builtins `authority` grants, a package's
    /// import of a row resolving to the instance the authority declares for
    /// it, if any ([`Instances::of`]).
    #[must_use]
    pub fn with_authority(self, authority: Authority) -> Self {
        Self {
            instances: Instances::of(&authority),
            authority: Some(authority),
            ..self
        }
    }

    /// The instances the loader's authority declares, which the runtime
    /// over it serves.
    pub const fn instances(&self) -> Instances {
        self.instances
    }

    /// The loader, its graph's reads starting from `reads`, the record of
    /// the entry's resolution, recording in full ([`Graph::with_reads`]).
    #[must_use]
    pub fn with_reads(self, reads: Reads) -> Self {
        let graph = self.graph.into_inner().with_reads(reads);
        Self {
            graph: RefCell::new(graph),
            ..self
        }
    }

    /// The loader, a specifier of Gro's package resolving to the copy of
    /// Gro's library `load` gives ([`Graph::with_embed`]).
    #[must_use]
    pub fn with_embed(self, load: Option<LoadEmbed>) -> Self {
        let graph = self.graph.into_inner().with_embed(load);
        Self {
            graph: RefCell::new(graph),
            ..self
        }
    }

    /// The loader, serving `graph`, the import graph of an entry in no
    /// project read before the run started ([`prepass`]): its modules and
    /// `package.json` files from those reads, anything else from disk only
    /// beneath `disk`, the directories `--allow-read=` names, each a real
    /// path.
    #[must_use]
    pub fn with_read_graph(self, graph: ReadGraph, disk: Vec<PathBuf>) -> Self {
        Self {
            served: Some(Served::new(graph, disk)),
            ..self
        }
    }

    /// The loader, refusing what `rules` says beyond the resolver's rules.
    #[must_use]
    pub fn with_rules(self, rules: Rules) -> Self {
        let Rules {
            refuse_dynamic_import,
            driver,
            box_roots,
        } = rules;
        Self {
            refuse_dynamic_import,
            driver,
            // eval's box, the only one `Rules` sets, takes no grant flag
            box_check: BoxCheck::new(box_roots, OutsideBoxFix::NoFlag),
            ..self
        }
    }

    /// Records `refused` as the failure of `specifier`, reached from
    /// `referrer` as `reached`, at `at` in its importer when `deno_core`
    /// says, lists it among the refused `import()`s when it's a rule's
    /// refusal of what one reached, records what would have granted a refused
    /// import of a builtin, and returns the error JS sees.
    fn record_refused(
        &self,
        specifier: &str,
        referrer: Option<&str>,
        reached: Reached,
        at: Option<Position>,
        refused: Refused,
    ) -> ModuleLoaderError {
        let Refused { reason, message } = refused;
        if needs_read_flag(&reason) {
            self.refused.borrow_mut().need_entry_dir_import();
        }
        if let FailureReason::Resolve(kind) = &*reason
            && kind.names_node_builtin()
        {
            self.node_builtin_refused.set(true);
        }
        if reached == Reached::Import(Reach::Dynamic) && reason.guards_a_boundary() {
            self.refused.borrow_mut().record_import(&message);
        }
        if let FailureReason::NotGranted { builtin, refusal } = &*reason
            && let Some(capability) = builtin.grant
        {
            self.refused.borrow_mut().need_grant(capability, refusal);
        }
        let failure = Failure {
            at,
            reason: *reason,
        };
        self.graph
            .borrow_mut()
            .fail(specifier, referrer, reached, failure);
        ModuleLoaderError::type_error(message)
    }

    /// Refuses an import or `import.meta.resolve` reached from the driver,
    /// when `referrer` is the driver.
    fn refuse_from_driver(
        &self,
        specifier: &str,
        referrer: &str,
        reached: Reached,
    ) -> Result<(), ModuleLoaderError> {
        if self
            .driver
            .as_ref()
            .is_none_or(|driver| driver.as_str() != referrer)
        {
            return Ok(());
        }
        let verb = if reached == Reached::MetaResolve {
            "resolve"
        } else {
            "import"
        };
        let refused = Refused::new(
            FailureReason::DriverImport,
            format!(
                "cannot {verb} '{specifier}' from the driver: {DRIVER_IMPORT_FREE}, so it can \
                 neither import nor resolve a module"
            ),
        );
        Err(self.record_refused(specifier, Some(referrer), reached, None, refused))
    }

    /// The first path a read was refused at for lying outside
    /// [`Rules::box_roots`], if any.
    pub fn breach(&self) -> Option<&Path> {
        self.box_check.breach()
    }

    /// Resolves as [`Loader::resolve_reached`] over the disk, each read
    /// checked against the box, or served from a read graph.
    fn resolve_on_disk(
        &self,
        specifier: &str,
        referrer: &str,
        reached: Reached,
        attributed: bool,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        if let Some(served) = &self.served {
            let tree = ServedTree { served };
            return self.resolve_reached(&tree, specifier, referrer, reached, attributed);
        }
        let tree = Boxed {
            check: &self.box_check,
            tree: &DiskTree,
        };
        self.resolve_reached(&tree, specifier, referrer, reached, attributed)
    }

    /// Whether the resolver refused a Node built-in gro knows of so far, by
    /// an import or `import.meta.resolve`, whether or not the program caught
    /// the refusal ([`crate::resolver::ResolveErrorKind::names_node_builtin`]).
    pub const fn node_builtin_refused(&self) -> bool {
        self.node_builtin_refused.get()
    }

    /// What was refused by rule so far, taken from the loader, which starts
    /// its record again.
    pub fn take_refused(&self) -> Refusals {
        self.refused.take()
    }

    /// The run's record of refusals, the loader's, as the runtime's
    /// state holds it for the native members.
    pub fn refusal_log(&self) -> RefusalLog {
        RefusalLog(Rc::clone(&self.refused))
    }

    /// The graph, taken from the loader.
    #[cfg(test)]
    pub fn into_graph(self) -> Graph {
        self.graph.into_inner()
    }

    /// The graph, taken from the loader when this is its last share, or a
    /// copy of it as it stands when another share is still alive.
    #[cfg(test)]
    pub fn take_graph(self: Rc<Self>) -> Graph {
        Rc::try_unwrap(self).map_or_else(|loader| loader.graph_clone(), Self::into_graph)
    }

    /// The graph as it stands, borrowed: nothing may load while it's held.
    pub fn graph(&self) -> std::cell::Ref<'_, Graph> {
        self.graph.borrow()
    }

    /// A copy of the whole graph as it stands.
    #[cfg(test)]
    pub fn graph_clone(&self) -> Graph {
        self.graph.borrow().clone()
    }

    /// Resolves `specifier`, imported by the module at `referrer`, reading
    /// `tree`. Reached by an import, the result's root is admitted and its
    /// URL recorded; reached by `import.meta.resolve`, neither is. Recording
    /// in full, an import is also recorded as an edge, and either way the
    /// files the resolution consulted and a failure are. An import with
    /// import attributes, `attributed`, that resolves to a builtin module is
    /// refused before its grant is checked, the builtin neither admitted nor
    /// linked ([`LoadFailure::BuiltinAttributes`]).
    fn resolve_reached(
        &self,
        tree: &impl SourceTree,
        specifier: &str,
        referrer: &str,
        reached: Reached,
        attributed: bool,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        let resolved = resolve_into(
            &mut self.graph.borrow_mut(),
            Granting {
                authority: self.authority.as_ref(),
                instances: self.instances,
            },
            tree,
            specifier,
            referrer,
            reached,
            attributed,
        );
        // `deno_core` gives no position to a resolution
        resolved.map_err(|refused| {
            self.record_refused(specifier, Some(referrer), reached, None, refused)
        })
    }

    /// Resolves `specifier`, imported by the module at `referrer` as `kind`
    /// says, with the import attributes `attributes`: the entry's URL as it
    /// is, already resolved; a refusal of this loader's own rules, of an
    /// `import()` whose calling code `from_string_code` says was compiled
    /// from a string (asked only for an `import()`), or of an attribute
    /// under a key the language leaves unsupported, in that order; else the
    /// resolver's answer over the disk, a builtin module it names refused
    /// when the import has attributes.
    fn resolve_import(
        &self,
        specifier: &str,
        referrer: &str,
        kind: ResolutionKind,
        attributes: &HashMap<String, String>,
        from_string_code: impl FnOnce() -> bool,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        let reach = match kind {
            // the entry, already resolved by `resolver::resolve_entry`
            ResolutionKind::MainModule => {
                return Url::parse(specifier)
                    .map_err(|error| ModuleLoaderError::type_error(error.to_string()));
            }
            ResolutionKind::Import => Reach::Static,
            ResolutionKind::DynamicImport => Reach::Dynamic,
        };
        // the root of the driver's own load, which `deno_core` resolves as a
        // static import from its root referrer
        if let Some(driver) = &self.driver
            && reach == Reach::Static
            && referrer == ROOT_REFERRER
            && specifier == driver.as_str()
        {
            return Ok(driver.clone());
        }
        self.refuse_by_rules(specifier, referrer, reach)?;
        // first, so nothing refused in string code names V8's referrer
        if reach == Reach::Dynamic && from_string_code() {
            return Err(self.refuse_string_code(specifier));
        }
        let attributed = !attributes.is_empty();
        if attributed {
            self.refuse_unsupported_attribute(specifier, referrer, reach, attributes)?;
        }
        self.resolve_on_disk(specifier, referrer, Reached::Import(reach), attributed)
    }

    /// Refuses an import from the driver, and with
    /// [`Rules::refuse_dynamic_import`] every `import()`, recording why.
    fn refuse_by_rules(
        &self,
        specifier: &str,
        referrer: &str,
        reach: Reach,
    ) -> Result<(), ModuleLoaderError> {
        let reached = Reached::Import(reach);
        self.refuse_from_driver(specifier, referrer, reached)?;
        if reach == Reach::Dynamic && self.refuse_dynamic_import {
            let refused = Refused::new(
                FailureReason::DynamicImport,
                format!(
                    "cannot import '{specifier}' from {referrer}: import() is refused in eval, \
                     whatever it names. Fix: import the module with a static import",
                    referrer = shown_url(referrer),
                ),
            );
            return Err(self.record_refused(specifier, Some(referrer), reached, None, refused));
        }
        Ok(())
    }

    /// Refuses an import with an attribute under any key but `type`, the one
    /// key supported, reached as `reach` from `referrer`, recording why
    /// ([`LoadFailure::UnsupportedAttribute`]). The language
    /// refuses such an attribute before the host resolves anything, for a
    /// file and a builtin module alike; of several, the message names the
    /// least, so it doesn't follow the map's order.
    fn refuse_unsupported_attribute(
        &self,
        specifier: &str,
        referrer: &str,
        reach: Reach,
        attributes: &HashMap<String, String>,
    ) -> Result<(), ModuleLoaderError> {
        let Some(key) = attributes
            .keys()
            .filter(|key| key.as_str() != SUPPORTED_ATTRIBUTE)
            .min()
        else {
            return Ok(());
        };
        let refused = Refused::new(
            FailureReason::Load(LoadFailure::UnsupportedAttribute),
            format!(
                "cannot import '{specifier}' from {referrer}: the import attribute '{key}' is not \
                 supported; only '{SUPPORTED_ATTRIBUTE}' is",
                referrer = shown_url(referrer),
            ),
        );
        Err(self.record_refused(
            specifier,
            Some(referrer),
            Reached::Import(reach),
            None,
            refused,
        ))
    }

    /// Refuses an `import()` of `specifier` in code compiled from a string,
    /// recording why under no importer: V8 names the module that compiled the
    /// string, or for a string timer the runtime's own timer script, and gro
    /// gives the code neither's imports.
    fn refuse_string_code(&self, specifier: &str) -> ModuleLoaderError {
        let refused = Refused::new(
            FailureReason::StringCompiledImport,
            format!(
                "cannot import '{specifier}' from code compiled from a string (eval, a Function \
                 constructor, or a string passed to a timer): {BINARY_NAME} gives such code no \
                 importer, not even the module that compiled it. Fix: call import() in a module \
                 and pass what it returns to the compiled code"
            ),
        );
        self.record_refused(
            specifier,
            None,
            Reached::Import(Reach::Dynamic),
            None,
            refused,
        )
    }

    /// Loads the module at `specifier`, a URL resolved here, from the file
    /// its resolution found, reached as `reach` from `referrer` when
    /// `deno_core` names one. Recording in full, records what the load read,
    /// or why it failed.
    fn load_reached(
        &self,
        specifier: &ModuleSpecifier,
        requested: &RequestedModuleType,
        reach: Reach,
        referrer: Option<&ModuleLoadReferrer>,
    ) -> Result<ModuleSource, ModuleLoaderError> {
        // only what loading reads of the record, copied, so nothing is cloned
        let (source, recording) = {
            let graph = self.graph.borrow();
            let source = graph.records().get(specifier).map(|record| match record {
                Record::Module(module) => Source::File(module.file_id),
                Record::Embedded(module) => Source::Embedded(*module),
                Record::Generated(generated) => Source::Generated(generated.source.clone()),
                Record::Builtin(_) => Source::Builtin,
            });
            (source, graph.recording())
        };
        let from_disk = matches!(source, Some(Source::File(_)));
        // `deno_core` loads only what `resolve` returned, which recorded it,
        // and serves a builtin as its synthetic module, never loading it
        let result = match source {
            None => Err(Refused::new(
                FailureReason::Load(LoadFailure::NeverResolved),
                format!(
                    "cannot load {specifier}: it was never resolved",
                    specifier = shown_url(specifier.as_str())
                ),
            )),
            Some(Source::Builtin) => Err(Refused::new(
                FailureReason::Load(LoadFailure::NoLocalPath),
                format!(
                    "cannot load {specifier}: a builtin has no file to load",
                    specifier = shown_url(specifier.as_str())
                ),
            )),
            Some(Source::Embedded(module)) => load_embedded(specifier, requested, module),
            Some(Source::Generated(source)) => load_generated(specifier, requested, source),
            Some(Source::File(file_id)) => self.served.as_ref().map_or_else(
                || {
                    load(specifier, requested, file_id, recording, |path| {
                        self.box_check.check_read(path)
                    })
                },
                |served| served.load(specifier, requested, file_id, recording),
            ),
        };
        match result {
            Ok((mut source, loaded)) => {
                let mut graph = self.graph.borrow_mut();
                if from_disk {
                    hand_peer_cache(graph.loaded_embed(), specifier, &mut source);
                }
                graph.load(specifier, loaded);
                Ok(source)
            }
            Err(refused) => {
                let at = referrer.and_then(|referrer| {
                    Some(Position {
                        line: u32::try_from(referrer.line_number).ok()?,
                        column: u32::try_from(referrer.column_number).ok()?,
                    })
                });
                Err(self.record_refused(
                    specifier.as_str(),
                    referrer.map(|referrer| referrer.specifier.as_str()),
                    Reached::Import(reach),
                    at,
                    refused,
                ))
            }
        }
    }
}

impl ModuleLoader for Loader {
    fn resolve(
        &self,
        specifier: &str,
        referrer: &str,
        kind: ResolutionKind,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        // `deno_core` resolves an `import()`, and any import with attributes,
        // with a scope, so neither is here
        self.resolve_import(specifier, referrer, kind, &HashMap::new(), || false)
    }

    /// Resolves as [`ModuleLoader::resolve`] does, refusing an `import()` in
    /// code compiled from a string, an attribute under any key but `type`,
    /// and an import of a builtin module with import attributes.
    /// `deno_core` passes a static import's attributes here, and an
    /// `import()`'s through gro's patch of it (`vendor/README.md`).
    ///
    /// `deno_core` resolves an `import()`'s own specifier here inside V8's
    /// dynamic-import callback, the function that called `import()` the top
    /// JS frame on the stack, and each import of the modules it loads later,
    /// from the event loop, with no JS frame on the stack.
    fn resolve_with_scope(
        &self,
        scope: &mut v8::PinScope,
        specifier: &str,
        referrer: &str,
        kind: ResolutionKind,
        import_attributes: &HashMap<String, String>,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        self.resolve_import(specifier, referrer, kind, import_attributes, || {
            called_from_string_code(scope)
        })
    }

    /// Resolves as an import does, roots and all, but admits no root and
    /// records no URL: the URL it returns isn't imported, and importing it
    /// resolves it again, as an absolute specifier.
    fn import_meta_resolve(
        &self,
        specifier: &str,
        referrer: &str,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        self.refuse_from_driver(specifier, referrer, Reached::MetaResolve)?;
        self.resolve_on_disk(specifier, referrer, Reached::MetaResolve, false)
    }

    /// Whether `deno_core` builds a builtin's module from the event loop
    /// rather than here: when less than
    /// [`BUILTIN_IMPORT_STACK`](headroom::BUILTIN_IMPORT_STACK) is left above
    /// V8's limit. `deno_core` asks inside an `import()` of a builtin it
    /// hasn't evaluated, before it would build or evaluate the module on the
    /// importer's stack, and from the event loop, as a load reaches a builtin
    /// it hasn't registered or one that is a load's root, an `import.defer()`
    /// of a built one included, where nearly the whole stack is left and the
    /// answer is no (a yes there would send the builtin through
    /// `prepare_load` to [`load`](ModuleLoader::load), which refuses it).
    fn should_load_synthetic_esm(&self, _specifier: &str) -> bool {
        self.headroom.is_short()
    }

    fn load(
        &self,
        specifier: &ModuleSpecifier,
        referrer: Option<&ModuleLoadReferrer>,
        options: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        let reach = if options.is_dynamic_import {
            Reach::Dynamic
        } else {
            Reach::Static
        };
        ModuleLoadResponse::Sync(self.load_reached(
            specifier,
            &options.requested_module_type,
            reach,
            referrer,
        ))
    }

    /// The cache of the script `deno_core` loads lazily at `specifier`, a
    /// builtin's backing script, whose source is `source`, when the run's
    /// engine's blob holds one of that source, byte for byte
    /// (`code_cache::scripts`); none for anything unmatched, which compiles
    /// from its source. A web script's is `crate::web_script`'s to find.
    fn get_code_cache(
        &self,
        specifier: &ModuleSpecifier,
        source: &str,
    ) -> Option<SourceCodeCacheInfo> {
        let data = ScriptCache::decode(self.script_cache.get())
            .ok()
            .and_then(|cache| cache.find(specifier.as_str(), source));
        #[cfg(feature = "testing")]
        crate::code_cache::testing::script(specifier.as_str(), data.is_some());
        Some(SourceCodeCacheInfo {
            // the key `deno_core` hands back with a cache it made after a
            // rejection, which the loader keeps none of: the cache is held
            // to its source by its BLAKE3
            hash: 0,
            data: Some(Cow::Borrowed(data?)),
        })
    }

    /// V8 rejected the code cache a module was handed, an embedded module's,
    /// a peer file's, or a backing script's, and `deno_core` made
    /// `_code_cache` in its place, which nothing keeps. Only the `testing`
    /// feature's report hears of it; without it, `deno_core`'s default
    /// drops the cache too.
    #[cfg(feature = "testing")]
    fn code_cache_ready(
        &self,
        specifier: ModuleSpecifier,
        _hash: u64,
        _code_cache: &[u8],
    ) -> std::pin::Pin<Box<dyn Future<Output = ()>>> {
        crate::code_cache::testing::rejected(specifier.as_str());
        Box::pin(std::future::ready(()))
    }
}

/// Hands `source`, the module at `specifier` as a load from disk returned
/// it, the peer file's code cache whose code it is byte for byte, when
/// `embed`, the run's library once loaded, holds one
/// (`code_cache::peers`): a JS module's text, as V8 compiles it, whichever
/// path loaded it, from disk or served from the pre-pass's read graph. A
/// module loaded before the run loads the library is handed none.
fn hand_peer_cache(
    embed: Option<Embed<'static>>,
    specifier: &ModuleSpecifier,
    source: &mut ModuleSource,
) {
    let Some(peers) = embed.and_then(|embed| embed.peer_cache()) else {
        return;
    };
    let (ModuleType::JavaScript, ModuleSourceCode::String(code)) =
        (&source.module_type, &source.code)
    else {
        return;
    };
    let Some(data) = peers.find(code.as_bytes()) else {
        return;
    };
    #[cfg(feature = "testing")]
    crate::code_cache::testing::peer(specifier.as_str());
    #[cfg(not(feature = "testing"))]
    let _ = specifier;
    source.code_cache = Some(SourceCodeCacheInfo {
        // the key `deno_core` hands back with a cache it made after a
        // rejection, which the loader keeps none of, as for an embedded
        // module's: the cache is held to its code by its BLAKE3
        hash: 0,
        data: Some(Cow::Borrowed(data)),
    });
}

/// Whether the top JS frame on the stack runs code compiled from a string:
/// an `eval`, direct or indirect, a `Function` constructor (async and
/// generator ones included), or a string passed to a timer, which
/// `deno_web` runs through an indirect `eval`.
///
/// Asked in V8's dynamic-import callback, the top frame is the function
/// holding the `import()` call: V8 calls the callback from that function's
/// own frame, a stack trace lists an inlined function as a frame of its own,
/// innermost first, and the frames it skips (V8's builtins and scripts that
/// aren't user JS) never hold an `import()` call. V8 names the referrer of
/// that call from the same function's script, and for a script compiled from
/// a string, which is exactly when the frame `is_eval`, from the function
/// that compiled it.
fn called_from_string_code(scope: &v8::PinScope) -> bool {
    // with no JS frame on the stack, as when the imports of a module an
    // `import()` loads resolve, the trace is empty, and reading a frame past
    // its end reads out of bounds and crashes the process
    v8::StackTrace::current_stack_trace(scope, 1)
        .filter(|trace| trace.get_frame_count() > 0)
        .and_then(|trace| trace.get_frame(scope, 0))
        .is_some_and(|frame| frame.is_eval())
}

#[cfg(test)]
mod tests;
