//! Gro's embedded library: the specifiers of Gro's package, from any
//! importer, and every specifier of an embedded module.
//!
//! A specifier of Gro's package (`@fuzdev/gro`, or one past
//! `@fuzdev/gro/`) that the builtin table neither names nor reserves names
//! a module of Gro's library by its path in `src/lib`, `@fuzdev/gro` alone
//! its `index.ts`, and resolves to the copy the run holds, never to a
//! package, whatever `node_modules` or the importer's own package holds: a
//! planted or stale install of Gro never runs as Gro. A path under
//! `internal/` is refused, as the package's `"exports"` null it on Node,
//! and so is one the copy leaves out to run on Node, and one Gro has no
//! module at, the `.js` spelling of a module's `.ts` path among them.
//!
//! An embedded module's URL is its path in the `gro:` scheme,
//! `gro:lib/<path>`, which the resolver refuses from source like every
//! scheme but `file:`, so only a specifier of Gro's reaches one. It's an
//! opaque-path URL, no base for another (`new URL('./x.ts', import.meta.url)`
//! throws), so nothing in the embed may resolve a path through its
//! `import.meta.url`, and none does: its own imports are specifiers. Its
//! relative specifiers resolve by their text, inside `src/lib`, never above
//! it, and row first: a path that is a host module's file is that builtin
//! ([`HostModule::file`]), or refused as unbuilt, so the Node file never
//! loads. A bare one is a builtin, a reserved specifier, or one of Gro's
//! package as from any importer, or else a package resolved from the
//! project root's `node_modules`, with no self-reference, as Gro installed
//! there would find it, so one package serves Gro's library and the
//! project's modules alike. That package must be one of Gro's peer
//! dependencies, at a version in the range Gro's `package.json` declares,
//! which the copy carries ([`super::semver`]): one Gro doesn't declare, one
//! the project doesn't install, and one at another version are each
//! refused, naming the package, the range, and the install that fixes it.
//! The check holds against version skew, not against a project that means
//! to defeat it, whose `package.json` names any version it likes. Any other
//! specifier is refused: an embedded module reaches nothing outside
//! `src/lib` but by a package's name.
//!
//! A graph keeps the module each such package specifier resolved to
//! ([`PeerResolutions`]): another embedded module importing it later is
//! given that module, unless a root admitted since would change it.
//!
//! Gro's own checkout ([`Roots::gro_checkout`]) runs its source the same
//! way: a module of the project's that names a host module's own file in
//! the checkout's `src/lib`, by a relative, absolute, `file:`, or `#`
//! specifier, gets that builtin, or the refusal as unbuilt
//! ([`resolve_checkout_host_module`]).

use std::collections::HashMap;
use std::path::Path;

use url::Url;

use super::builtin::{
    GRO_PACKAGE, HostModule, Reserved, find_builtin, find_host_module_file, find_reserved,
    gro_module_path,
};
use super::error::{GroModuleFault, NodeGroFix, PeerFault, ResolveError, ResolveErrorKind};
use super::package::{parse_package_name, resolve_package};
use super::roots::{Origin, Root, Roots};
use super::semver::{Version, VersionRange};
use super::tree::SourceTree;
use super::walk::Consulted;
use super::{Conditions, Resolution, ResolveOptions, Resolved, find_target};
use crate::embed::{Embed, EmbedError, code_text};

/// Gro's library as a resolution is handed it, as data.
///
/// It's the run's copy, or why there's none: `None` when the run holds none
/// and the reason when its copy failed to load. The caller obtains it, so a
/// resolution reads
/// nothing but its [`SourceTree`]; one from a module on disk needs it only
/// when [`needs_gro_library`] says so, and is handed `Err(None)`, never
/// read, otherwise.
pub type GroLibrary<'a> = Result<Embed<'static>, Option<&'a str>>;

/// Whether resolving `specifier` from a module on disk reads Gro's library:
/// a specifier of Gro's package that the builtin table neither names nor
/// reserves, the one [`resolve_gro_package`] serves.
pub fn needs_gro_library(specifier: &str) -> bool {
    (specifier == GRO_PACKAGE || gro_module_path(specifier).is_some())
        && find_builtin(specifier).is_none()
        && find_reserved(specifier).is_none()
}

/// What an embedded module's URL begins with: the rest is its path in
/// `src/lib`.
pub const EMBEDDED_URL_PREFIX: &str = "gro:lib/";

/// The module `@fuzdev/gro` alone names, the package's entry.
const PACKAGE_ENTRY: &str = "index.ts";

/// The directory of Gro's modules its package doesn't export.
const INTERNAL_DIR: &str = "internal/";

/// A module of Gro's embedded library.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedModule {
    /// Its index in the copy, in its paths' order, which keys a graph's
    /// URL of it.
    pub index: usize,
    /// Its path in Gro's `src/lib`.
    pub path: &'static str,
    /// Its code's bytes, stripped of its types when the copy was made, so
    /// it loads as it is, checked as UTF-8 where it's read
    /// ([`EmbeddedModule::code`]).
    pub text: &'static [u8],
    /// Its imports, as the copy carries them, read from its code when the
    /// copy was made (`crate::loader::prepass::read_import_lines`).
    pub imports: &'static str,
    /// V8's cache of its compiled code, when the embedder paired one with
    /// the copy (`crate::code_cache`).
    pub code_cache: Option<&'static [u8]>,
}

impl std::fmt::Debug for EmbeddedModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedModule")
            .field("index", &self.index)
            .field("path", &self.path)
            .field("text", &self.text.len())
            .field("imports", &self.imports.lines().count())
            .field("code_cache", &self.code_cache.map(<[u8]>::len))
            .finish()
    }
}

impl EmbeddedModule {
    /// Its code, checked as UTF-8 now.
    ///
    /// # Errors
    ///
    /// Returns [`EmbedError::Malformed`] when it isn't UTF-8.
    pub fn code(&self) -> Result<&'static str, EmbedError> {
        code_text(self.text)
    }

    /// Its URL, `gro:lib/<path>`.
    ///
    /// # Errors
    ///
    /// Returns why the URL doesn't parse, which a path the copy holds never
    /// makes.
    pub fn url(&self) -> Result<Url, url::ParseError> {
        Url::parse(&format!("{EMBEDDED_URL_PREFIX}{}", self.path))
    }
}

/// What a specifier of Gro's package names, when `specifier` is one:
/// `@fuzdev/gro` alone, or one past `@fuzdev/gro/`, a refusal's fix
/// naming `node_gro`. The builtin table is asked first, by the caller.
pub(super) fn resolve_gro_package(
    library: GroLibrary<'_>,
    specifier: &str,
    node_gro: NodeGroFix,
) -> Option<Result<Resolved, ResolveErrorKind>> {
    let path = if specifier == GRO_PACKAGE {
        PACKAGE_ENTRY
    } else {
        gro_module_path(specifier)?
    };
    if path.starts_with(INTERNAL_DIR) {
        return Some(Err(ResolveErrorKind::GroModule {
            path: Box::from(path),
            fault: GroModuleFault::Internal,
        }));
    }
    Some(resolve_lib_path(library, path, node_gro))
}

/// What the path `path` in `src/lib` names: a host module's builtin, or
/// its refusal as unbuilt, else the run's copy of the module, else the
/// refusal of a path the copy leaves out or doesn't have, a refusal's fix
/// naming `node_gro`.
fn resolve_lib_path(
    library: GroLibrary<'_>,
    path: &str,
    node_gro: NodeGroFix,
) -> Result<Resolved, ResolveErrorKind> {
    if let Some(module) = find_host_module_file(path) {
        return to_host_module(module, node_gro);
    }
    let embed = library.map_err(|reason| ResolveErrorKind::NoGroLibrary(reason.map(Box::from)))?;
    if let Some(module) = find_embedded(embed, path) {
        return Ok(Resolved::Embedded(module));
    }
    let fault = if embed.is_left_out(path) {
        GroModuleFault::NodeOnly(node_gro)
    } else if path
        .strip_suffix(".js")
        .is_some_and(|stem| embed.contains(&format!("{stem}.ts")))
    {
        GroModuleFault::JsSpelling
    } else {
        GroModuleFault::Missing
    };
    Err(ResolveErrorKind::GroModule {
        path: Box::from(path),
        fault,
    })
}

/// The module at `path` in `embed`, with the path, code, and code cache
/// it holds.
fn find_embedded(embed: Embed<'static>, path: &str) -> Option<EmbeddedModule> {
    embed.module(path).map(|module| EmbeddedModule {
        index: module.index,
        path: module.path,
        text: module.code,
        imports: module.imports,
        code_cache: module.code_cache,
    })
}

/// The packages one graph's embedded modules resolved, each by its
/// specifier, with the module that later imports of it from Gro's library
/// are given while it still holds.
///
/// A performance memo, protecting nothing: many modules of the library
/// import one module of a peer, and each import would otherwise walk the
/// project root's `node_modules` and read the package's `package.json`
/// again. It belongs to one graph, whose project root, copy of Gro's
/// library, recording, and tree are fixed, so a module resolved depends
/// only on the specifier, the conditions, which its caller may vary, and
/// two things of the roots the graph admits as it goes: the origin of a
/// root admitted at the package's directory, which a resolution takes over
/// its own, and the roots admitted inside it, which its target must not
/// reach into. A specifier is resolved again once any of these differs
/// from what it was resolved with. Only a module is kept: a refusal is
/// resolved again at the next import, so a package installed since is
/// found, and a failed read isn't kept: it may not recur.
///
/// What it keeps is what the resolution found then: a package changed in
/// `node_modules` since isn't looked up again for a specifier already
/// resolved, as a URL already loaded isn't read again. Its files consulted
/// are the first resolution's, which the graph already holds, as it holds
/// that resolution's reads, so a record in full is the same with it.
#[derive(Debug, Clone, Default)]
pub struct PeerResolutions(HashMap<Box<str>, PeerResolution>);

/// A module [`PeerResolutions`] keeps, with what it was resolved under.
#[derive(Debug, Clone)]
struct PeerResolution {
    /// The conditions matched.
    conditions: Conditions,
    /// How many roots were admitted inside its package's root
    /// ([`Roots::admitted_inside`]).
    inside: usize,
    /// The module.
    resolution: Resolution,
}

impl PeerResolution {
    /// Whether resolving again under `conditions` and `roots` would give
    /// the same module, the tree unchanged.
    fn holds(&self, conditions: Conditions, roots: &Roots) -> bool {
        let root = &self.resolution.root;
        self.conditions == conditions
            && roots
                .get(&root.dir)
                .is_none_or(|admitted| admitted.origin == root.origin)
            && roots.admitted_inside(&root.dir) == self.inside
    }
}

impl PeerResolutions {
    /// The module kept for `specifier` while it holds under `conditions`
    /// and `roots`, else `resolve`'s answer, its module kept.
    fn get_or_resolve(
        &mut self,
        specifier: &str,
        conditions: Conditions,
        roots: &Roots,
        resolve: impl FnOnce() -> Result<Resolution, ResolveErrorKind>,
    ) -> Result<Resolution, ResolveErrorKind> {
        if let Some(kept) = self.0.get(specifier)
            && kept.holds(conditions, roots)
        {
            return Ok(kept.resolution.clone());
        }
        let resolved = resolve();
        if let Ok(resolution) = &resolved {
            let kept = PeerResolution {
                conditions,
                inside: roots.admitted_inside(&resolution.root.dir),
                resolution: resolution.clone(),
            };
            self.0.insert(Box::from(specifier), kept);
        } else {
            self.0.remove(specifier);
        }
        resolved
    }
}

/// Resolves `specifier`, imported by the embedded module at `importer`,
/// whose path in `src/lib` is `importer_path`, as the module doc says, in
/// `library`, the run's copy, which the importer was loaded from. A bare
/// specifier for a package resolves from the project's root in `roots`,
/// reading `tree`, as `options` says ([`ResolveOptions`]), or is answered
/// from `peers`, the graph's earlier answers.
///
/// # Errors
///
/// Returns a [`ResolveError`] when the specifier names nothing an embedded
/// module may import, or a package that doesn't resolve.
#[expect(
    clippy::too_many_arguments,
    reason = "the specifier and its importer, and the graph's state its resolution reads"
)]
pub fn resolve_from_embedded(
    tree: &dyn SourceTree,
    library: GroLibrary<'_>,
    specifier: &str,
    importer: &Url,
    importer_path: &str,
    roots: &Roots,
    options: ResolveOptions<'_>,
    peers: &mut PeerResolutions,
) -> Result<Resolved, ResolveError> {
    let error = |kind| ResolveError {
        specifier: specifier.to_owned(),
        importer: crate::stack::shown_url(importer.as_str()),
        kind,
    };
    let node_gro = NodeGroFix::of(roots);
    if specifier.starts_with("./") || specifier.starts_with("../") {
        let path = join_lib_path(importer_path, specifier)
            .ok_or_else(|| error(ResolveErrorKind::OutsideGroLibrary))?;
        return resolve_lib_path(library, &path, node_gro).map_err(error);
    }
    if specifier.is_empty() {
        return Err(error(ResolveErrorKind::Empty));
    }
    if specifier.starts_with(['/', '#'])
        || specifier == "."
        || specifier == ".."
        || Url::parse(specifier).is_ok()
    {
        return Err(error(ResolveErrorKind::OutsideGroLibrary));
    }
    if let Some(builtin) = find_builtin(specifier) {
        return Ok(Resolved::Builtin(builtin));
    }
    if let Some(reserved) = find_reserved(specifier) {
        return Err(error(ResolveErrorKind::Reserved { reserved, node_gro }));
    }
    if let Some(resolved) = resolve_gro_package(library, specifier, node_gro) {
        return resolved.map_err(error);
    }
    let embed =
        library.map_err(|reason| error(ResolveErrorKind::NoGroLibrary(reason.map(Box::from))))?;
    peers
        .get_or_resolve(specifier, options.conditions, roots, || {
            resolve_peer(tree, embed, specifier, roots, options)
        })
        .map(Resolved::Module)
        .map_err(error)
}

/// Resolves the bare `specifier` of a package, imported by Gro's library,
/// from the project root's `node_modules`, once its version is checked
/// against the range of Gro's peer dependency of its name in `embed`.
fn resolve_peer(
    tree: &(impl SourceTree + ?Sized),
    embed: Embed<'static>,
    specifier: &str,
    roots: &Roots,
    options: ResolveOptions<'_>,
) -> Result<Resolution, ResolveErrorKind> {
    let ResolveOptions {
        conditions,
        loaded,
        record,
        searches,
    } = options;
    let (name, _) = parse_package_name(specifier)?;
    let peer = |fault| ResolveErrorKind::GroPeer {
        name: Box::from(name),
        fault: Box::new(fault),
    };
    // before anything is read: Gro imports only what it declares
    let range = embed
        .peer_range(name)
        .ok_or_else(|| peer(PeerFault::Undeclared))?;
    let mut consulted = Consulted::new(record);
    let project = roots.project();
    let package = resolve_package(
        tree,
        specifier,
        &project.dir,
        None,
        roots,
        &mut consulted,
        conditions,
        searches.filter(|_| !record),
    )
    .map_err(|kind| match kind {
        ResolveErrorKind::PackageNotFound { .. } => peer(PeerFault::Missing {
            range: Box::from(range),
            node_modules: project.dir.join("node_modules"),
        }),
        kind => kind,
    })?;
    let path = super::specifier::url_to_path(&package.url)?;
    // before the target is read: only the project's root has its origin
    let version = match &package.root.origin {
        Origin::Package { version, .. } => version.as_deref(),
        Origin::Project | Origin::Embedded => {
            return Err(ResolveErrorKind::GroImportsProject {
                path,
                project: package.root.dir,
            });
        }
    };
    let parsed =
        VersionRange::parse(range).map_err(|_| peer(PeerFault::UnreadRange(Box::from(range))))?;
    if !version
        .and_then(Version::parse)
        .is_some_and(|version| parsed.contains(&version))
    {
        return Err(peer(PeerFault::OutOfRange {
            range: Box::from(range),
            version: version.map(Box::from),
            dir: package.root.dir,
        }));
    }
    find_target(
        tree,
        package,
        path,
        None,
        roots,
        consulted,
        loaded,
        |path, error| ResolveErrorKind::Target {
            path,
            error,
            node_gro: NodeGroFix::of(roots),
        },
    )
}

/// What a host module's file resolves to: its builtin, or its refusal as
/// unbuilt, its fix naming `node_gro`.
const fn to_host_module(
    module: HostModule,
    node_gro: NodeGroFix,
) -> Result<Resolved, ResolveErrorKind> {
    match module {
        HostModule::Builtin(builtin) => Ok(Resolved::Builtin(builtin)),
        HostModule::Unbuilt(stem) => Err(ResolveErrorKind::Reserved {
            reserved: Reserved::Unbuilt(stem),
            node_gro,
        }),
    }
}

/// The directory of Gro's library in its checkout, below the project root.
const CHECKOUT_LIB_DIR: &str = "src/lib";

/// What the module at `path`, whose URL is `url`, is when one of Gro's own
/// checkout's modules ([`Roots::gro_checkout`]) imports it by a relative,
/// absolute, `file:`, or `#` specifier: a host module's own file in the
/// checkout's `src/lib` ([`HostModule::file`]) is that builtin, or refused
/// as unbuilt, as from Gro's library, so the Node implementation never
/// loads there either; `None` for any other path, which resolves on disk.
///
/// Decided by the path's text alone, before anything is looked up or read.
/// The importer's root must be the project's, so a package's module is
/// never mapped; a URL with a query or fragment is a module instance of its
/// own, and a path ending in `/` names a directory (which
/// `Path::strip_prefix` would hide, since it drops a trailing separator), so
/// both go to disk.
///
/// A resolution rule, not a protection: a project whose `package.json`
/// claims Gro's name gains nothing by it, since `@fuzdev/gro/<file>`
/// resolves to the same builtin from any project, under the same grant
/// check when the graph links. It changes only what a path in Gro's own
/// checkout runs: Gro's source, which imports its host modules by their
/// files, runs on their builtins, as Gro's library does.
pub(super) fn resolve_checkout_host_module(
    path: &Path,
    url: &Url,
    importer_root: &Root,
    roots: &Roots,
) -> Option<Result<Resolved, ResolveErrorKind>> {
    if !roots.gro_checkout()
        || importer_root.origin != Origin::Project
        || url.query().is_some()
        || url.fragment().is_some()
        // a directory's path, which names no file
        || url.path().ends_with('/')
    {
        return None;
    }
    let below = path
        .strip_prefix(&importer_root.dir)
        .ok()?
        .strip_prefix(CHECKOUT_LIB_DIR)
        .ok()?;
    find_host_module_file(below.to_str()?)
        .map(|module| to_host_module(module, NodeGroFix::Checkout))
}

/// The path in `src/lib` that the relative `specifier` names from the
/// module at `importer_path`, by its text alone: `.` segments dropped and
/// each `..` taking the segment before it, an empty one included, or
/// `None` past `src/lib`.
fn join_lib_path(importer_path: &str, specifier: &str) -> Option<String> {
    // the importer's directory, its own name dropped, as its segments and
    // their count, which an empty segment makes no shorter
    let (dir, mut segments) = importer_path
        .rsplit_once('/')
        .map_or(("", 0), |(dir, _)| (dir, dir.matches('/').count() + 1));
    let mut path = String::with_capacity(importer_path.len() + specifier.len());
    path.push_str(dir);
    for segment in specifier.split('/') {
        match segment {
            "." => {}
            ".." => {
                segments = segments.checked_sub(1)?;
                path.truncate(if segments == 0 {
                    0
                } else {
                    path.rfind('/').unwrap_or(0)
                });
            }
            segment => {
                if segments > 0 {
                    path.push('/');
                }
                path.push_str(segment);
                segments += 1;
            }
        }
    }
    Some(path)
}
