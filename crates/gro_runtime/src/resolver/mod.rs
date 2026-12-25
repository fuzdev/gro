//! The strict ESM resolver: turns an import specifier into the `file:` URL of
//! a module on disk, a builtin's `builtin:` URL, or the `gro:` URL of a
//! module of Gro's embedded library (`embedded.rs`).
//!
//! The rules and every departure from Node are `src/docs/resolver.md`'s;
//! this covers what a reader of the code needs beside them.
//!
//! A pure module: no V8 or `deno_core` types. It reads the filesystem only
//! through [`SourceTree`] ([`DiskTree`] is the disk) and returns a
//! [`Resolution`] record rather than a bare URL: the URL, the [`Root`] the
//! module is inside and its [`Origin`], the [`FileId`] it found, and the
//! `package.json` files read to get there. The module loader is a thin
//! adapter over it, so static imports, `import()`, `import.meta.resolve`, and
//! the entry module ([`resolve_entry`]) all resolve the same way. The caller
//! owns the graph's [`Roots`] and passes them into `resolve_from` with the
//! importer's root it recorded, which admits nothing.
//!
//! A bare specifier the builtin table names ([`BUILTINS`]) resolves to that
//! builtin ([`Resolved::Builtin`]) before any package lookup, reading
//! nothing; whether its importer may import it is the loader's to decide.
//! One the table reserves ([`find_reserved`]) is refused there, for every
//! importer, reading nothing, and any other specifier of Gro's package is
//! Gro's embedded module ([`Resolved::Embedded`]), from the run's copy alone,
//! never a package, whose own imports resolve inside it. In Gro's own
//! checkout ([`Roots::gro_checkout`]), a relative, absolute, `file:`, or
//! `#` specifier of the project's naming a host module's own file in its
//! `src/lib` is that builtin too, as from Gro's library, reading nothing for
//! a path (`embedded.rs`'s `resolve_checkout_host_module`).
//!
//! What a command reads of the project before it starts, the packages its
//! `package.json` declares and the version of one it installed
//! ([`read_project_package`], [`read_installed_package`]), goes through the
//! same reads and the same package search, recording nothing.
//!
//! Details the published doc leaves to the code:
//!
//! - **A relative or absolute specifier's query and fragment survive
//!   resolution**, so `./a.js?x` is a separate module instance from
//!   `./a.js`.
//! - **`"exports"` is Node's `PACKAGE_EXPORTS_RESOLVE`** (`exports.rs`): exact
//!   subpaths, then single-`*` patterns by Node's ordering, conditions
//!   matched in the package's key order from [`CONDITIONS`], arrays as
//!   fallbacks, and every target checked to start with `./` and stay inside
//!   the package by its path.
//! - **`"imports"` is Node's `PACKAGE_IMPORTS_RESOLVE`** over the same
//!   matching, read from the nearest `package.json` at or above the
//!   importer's real directory (the package scope a self-reference reads),
//!   with stricter targets: a `./` path with no empty segment either, and
//!   one naming a package refused. The target keeps the importer's root,
//!   inside the directory that `package.json` was found in too.
//! - **The package search** tries the importer's own package first (a
//!   self-reference, when its `package.json` has `"exports"` and its name
//!   matches; its root is the importer's), then `node_modules/<name>` in each
//!   directory from the importer's real location up to its project root, the
//!   first that is a directory winning. Inside `node_modules` it continues
//!   past package roots, where npm hoists dependencies and where nested
//!   layouts (`node_modules/.deno/<pkg>@<version>/node_modules/`) put them,
//!   up to the directory holding the outermost `node_modules`, which is the
//!   project root for an importer there, no `package.json` read for it: a
//!   `node_modules` a symlink leads into another checkout bounds its
//!   packages' imports at that checkout, reading no file of it.
//! - **A `.js` file's `"type"`** is the nearest `package.json` above it, the
//!   search ending at a `node_modules` directory, as Node reads it; the
//!   format is read from the real file's name ([`module_format`],
//!   [`ModuleFormat`]).
//! - **Also refused**, each with its reason: a bare Node built-in name
//!   (`fs`), looked up as a package and not found; a `%2F`, `%5C`, or `%00`
//!   in a resolved path; a `package.json` over [`MAX_PACKAGE_JSON_SIZE`];
//!   and the empty specifier. A symlink loop, named as one by the OS's
//!   `ELOOP`, and a read failing [`SourceTree::read`]'s identity
//!   check fail too, but aren't refusals in
//!   [`ResolveErrorKind::is_refusal`]'s sense: no change to the import fixes
//!   them.
//!
//! Each departure from Node refuses with its own kind: containment with
//! [`ResolveErrorKind::OutsideRoot`], [`ResolveErrorKind::IntoNodeModules`],
//! and [`ResolveErrorKind::IntoPackageRoot`], a package's bare import of the
//! project's own modules with [`ResolveErrorKind::PackageImportsProject`],
//! the project root's bound with
//! [`ResolveErrorKind::NoProjectRoot`], a world-writable directory with
//! [`ResolveErrorKind::WorldWritablePackage`], an `"imports"` target naming
//! a package with [`ResolveErrorKind::ImportsPackage`] (a Node built-in's
//! bare name with [`ResolveErrorKind::ImportsNodeBuiltin`]), and one with an
//! empty segment with [`TargetFault::EmptySegment`].

mod builtin;
mod embedded;
mod entry;
mod error;
mod exports;
mod find;
mod format;
mod node_builtin;
mod package;
mod parsed;
mod project;
mod roots;
pub(crate) mod semver;
mod specifier;
#[cfg(test)]
pub(crate) mod test_tree;
#[cfg(test)]
mod tests;
mod tree;
mod walk;

pub use builtin::{
    BUILTINS, Builtin, Capability, GRO_PACKAGE, HostModule, Reserved, SPLIT_MODULES, SplitModule,
    UNBUILT_HOST_MODULES, find_builtin, find_host_module_file, find_reserved, gro_module_path,
    host_modules,
};
pub(crate) use builtin::{builtin_rows, builtin_url};
pub use embedded::{EMBEDDED_URL_PREFIX, EmbeddedModule};
pub(crate) use embedded::{GroLibrary, PeerResolutions, needs_gro_library, resolve_from_embedded};
pub use entry::{EntryBound, normalize, resolve_entry};
pub use error::{
    GroModuleFault, MapField, NodeGroFix, PackageSearchBound, PeerFault, ResolveError,
    ResolveErrorKind, TargetFault, UrlFault,
};
pub(crate) use find::is_js;
pub use format::{ModuleFormat, module_format};
pub use node_builtin::BuiltinImporter;
pub use package::PackageSearches;
pub use parsed::{ParsedPackages, Parsing};
pub use project::{
    InstalledPackage, ProjectPackage, find_installed_root, is_package_name, read_installed_package,
    read_project_package,
};
pub use roots::{Origin, Root, Roots};
pub(crate) use tree::read_checked;
pub use tree::{
    DiskTree, Entry, MAX_MODULE_SIZE, MAX_PACKAGE_JSON_SIZE, OutsideBoxFix, ReadRefusal,
    SourceTree, Stamp,
};

use std::path::{Path, PathBuf};
use url::Url;

use crate::file_id::FileId;

use embedded::{resolve_checkout_host_module, resolve_gro_package};
use find::{check_type, find_module};
use node_builtin::imports_node_builtin;
use package::{Package, resolve_import, resolve_package};
use roots::{contain, written_into_node_modules};
use specifier::{Request, parse_specifier, url_to_path};
use walk::{Consulted, PackageJson};
pub use walk::{ConsultedFile, PackageField, PackageFields};

/// The conditions a package's `"exports"` and `"imports"` match in every
/// run, in no order of their own: the first key in the package's order that
/// is one of these, or one a run adds ([`Conditions`]), wins.
pub const CONDITIONS: [&str; 3] = ["gro", "import", "default"];

/// The condition a run may add to [`CONDITIONS`], as Node's
/// `--conditions=development` adds it.
pub const DEVELOPMENT_CONDITION: &str = "development";

/// The conditions one run's resolutions match.
///
/// They're [`CONDITIONS`], and [`DEVELOPMENT_CONDITION`] when it's set. The
/// default adds none, as eval resolves; the embedder decides it per run
/// ([`RuntimeOptions::conditions`](crate::RuntimeOptions::conditions)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// Whether [`DEVELOPMENT_CONDITION`] is matched.
    pub development: bool,
}

impl Conditions {
    /// Whether `condition` is one of these.
    pub fn matches(self, condition: &str) -> bool {
        CONDITIONS.contains(&condition) || (self.development && condition == DEVELOPMENT_CONDITION)
    }

    /// Each one's name, for a message.
    pub fn names(self) -> Vec<&'static str> {
        let mut names = CONDITIONS.to_vec();
        if self.development {
            names.push(DEVELOPMENT_CONDITION);
        }
        names
    }
}

/// A resolved module on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The module's `file:` URL: its real path, with the specifier's query and
    /// fragment re-attached.
    pub url: Url,
    /// The module file's identity when it was resolved, which the loader
    /// checks the file it opens against.
    pub file_id: FileId,
    /// The root the module is inside, whose origin is the module's: its
    /// importer's for a relative or absolute specifier or a self-reference,
    /// the package's for any other bare one.
    pub root: Root,
    /// The `package.json` files read to resolve it, at their real paths, each
    /// once, with the fields read of it. A relative specifier to a `.mjs` or
    /// TypeScript file reads none, and a resolution that records nothing
    /// ([`ResolveOptions::record`]) keeps none.
    pub files_consulted: Vec<ConsultedFile>,
}

/// Whether the module at a URL has loaded, which a resolution asks before
/// the walk for a `.js` file's `"type"`.
///
/// `deno_core` serves a loaded URL from its module map, never loading it
/// again, so the walk could only refuse an import of a module already
/// running, which Node doesn't. The module graph keeps it; a URL whose load
/// failed, or that was only resolved, isn't loaded, and is walked afresh. A
/// module whose source loaded but that then failed to compile, or whose own
/// imports didn't resolve, isn't in the module map either, so an `import()`
/// retrying it loads it again, the walk skipped: its file is checked to be
/// the one resolved, so only a `"type"` changed since could differ, the
/// module's format, which grants nothing.
pub type IsLoaded<'a> = &'a dyn Fn(&Url) -> bool;

/// How one graph's resolutions run: the conditions its packages'
/// `"exports"` and `"imports"` match, which of its URLs loaded, whether it
/// records what they read, and the package searches they share.
#[derive(Clone, Copy)]
pub struct ResolveOptions<'a> {
    /// The conditions matched.
    pub conditions: Conditions,
    /// Whether a URL's module loaded ([`IsLoaded`]).
    pub loaded: IsLoaded<'a>,
    /// Whether a resolution keeps the `package.json` files it read
    /// ([`Resolution::files_consulted`]); off, it keeps none, for a graph
    /// that records none.
    pub record: bool,
    /// The graph's package searches ([`PackageSearches`]), which a
    /// resolution replays and adds to only when it records nothing.
    pub searches: Option<&'a PackageSearches>,
}

impl std::fmt::Debug for ResolveOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolveOptions")
            .field("conditions", &self.conditions)
            .field("record", &self.record)
            .field("searches", &self.searches)
            .finish_non_exhaustive()
    }
}

impl Default for ResolveOptions<'_> {
    /// The default conditions, and no URL loaded.
    fn default() -> Self {
        Self {
            conditions: Conditions::default(),
            loaded: &none_loaded,
            record: true,
            searches: None,
        }
    }
}

/// No URL's module loaded.
const fn none_loaded(_: &Url) -> bool {
    false
}

/// What a specifier resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// A module on disk.
    Module(Resolution),
    /// A builtin, which has no file and no root, and imports nothing.
    Builtin(&'static Builtin),
    /// A module of Gro's embedded library, which has no file and no root:
    /// its origin is [`Origin::Embedded`].
    Embedded(EmbeddedModule),
}

/// Resolves `specifier`, imported by the module at `importer`, a real path's
/// URL inside `importer_root`, one of `roots`, the roots its graph has
/// admitted, a specifier of Gro's package resolving in `library`, the run's
/// copy of Gro's library, which the caller obtains when
/// [`needs_gro_library`] says the specifier reads it.
///
/// A relative or absolute specifier resolves only inside the importer's
/// root, never into a `node_modules` segment below it, by its real path or
/// as written, and never into another admitted root nested in it. A bare
/// one's real path stays inside its package's real root, and a
/// self-reference's or a `#` specifier's inside the directory of the
/// `package.json` that maps it and the importer's root both, and a
/// package's module never reaches the project's root by a bare one.
/// The result names the root it is inside, which a caller admits for a
/// package; nothing is admitted here. A bare specifier the builtin table
/// names is that builtin, whoever imports it, and one it reserves is
/// refused, and nothing is read for either; any other of Gro's package is
/// Gro's embedded module, never a package, read from `library` alone
/// (`embedded.rs`). In Gro's own checkout, a module of the project's that
/// names a host module's own file in its `src/lib` by a relative, absolute,
/// `file:`, or `#` specifier gets that builtin, its path read for nothing.
///
/// `importer_root` must be the root [`Roots::containing`] finds for the
/// importer's path, since it decides containment: a caller that recorded
/// the importer's root when it resolved it passes that, skipping the walk.
/// A debug build checks it, but for the entry the embedder generated, which
/// has no path, and whose root is the one it was given.
/// A package's `"exports"` and `"imports"` match `options`' conditions,
/// and a `.js` module whose URL its `loaded` says has loaded skips the
/// walk for its `"type"` ([`IsLoaded`]).
///
/// # Errors
///
/// Returns a [`ResolveError`] when the specifier names no loadable module
/// inside its root; its kind says why.
pub(crate) fn resolve_from(
    tree: &dyn SourceTree,
    library: GroLibrary<'_>,
    specifier: &str,
    importer: &Url,
    importer_root: &Root,
    roots: &Roots,
    options: ResolveOptions<'_>,
) -> Result<Resolved, ResolveError> {
    let ResolveOptions {
        conditions,
        loaded,
        record,
        searches,
    } = options;
    let error = |kind| ResolveError {
        specifier: specifier.to_owned(),
        importer: crate::stack::shown_url(importer.as_str()),
        kind,
    };
    debug_assert!(
        importer.as_str() == crate::GENERATED_ENTRY_URL
            || importer
                .to_file_path()
                .ok()
                .and_then(|path| roots.containing(&path))
                == Some(importer_root),
        "the importer's root is the one its path is inside",
    );
    let mut consulted = Consulted::new(record);
    match parse_specifier(specifier, importer).map_err(error)? {
        Request::NodeBuiltin { name, bare } => Err(error(ResolveErrorKind::NodeBuiltin {
            name: name.to_owned(),
            bare,
            importer: Box::new(BuiltinImporter::of(importer_root, roots)),
        })),
        Request::Url(url) => {
            let path = url_to_path(&url).map_err(error)?;
            // ahead of any lookup, reading nothing
            if let Some(resolved) = resolve_checkout_host_module(&path, &url, importer_root, roots)
            {
                return resolved.map_err(error);
            }
            // as written too: an in-tree checkout linked into node_modules has none in its real path
            if written_into_node_modules(&path, &importer_root.dir) {
                // a segment past where it leaves the root is no segment below the root
                if !path.starts_with(&importer_root.dir) {
                    return Err(error(ResolveErrorKind::OutsideRoot {
                        path,
                        root: importer_root.dir.clone(),
                        package: importer_root.installed_name().map(Box::from),
                    }));
                }
                return Err(error(ResolveErrorKind::IntoNodeModules {
                    path,
                    root: importer_root.dir.clone(),
                }));
            }
            let found = find_module(
                tree,
                &path,
                Some(specifier),
                NodeGroFix::of(roots),
                |real| {
                    contain(
                        real,
                        &importer_root.dir,
                        importer_root.installed_name(),
                        roots,
                    )
                },
            )
            .map_err(error)?;
            let module = Module {
                found,
                url: &url,
                root: importer_root.clone(),
                known: None,
            };
            to_resolution(tree, module, consulted, loaded, |kind| kind)
                .map(Resolved::Module)
                .map_err(error)
        }
        Request::Package(specifier) => {
            // ahead of the package lookup, so no `package.json` is read
            if let Some(builtin) = find_builtin(specifier) {
                return Ok(Resolved::Builtin(builtin));
            }
            let node_gro = NodeGroFix::of(roots);
            if let Some(reserved) = find_reserved(specifier) {
                return Err(error(ResolveErrorKind::Reserved { reserved, node_gro }));
            }
            // ahead of the package lookup too: Gro's package is gro's own
            if let Some(resolved) = resolve_gro_package(library, specifier, node_gro.clone()) {
                return resolved.map_err(error);
            }
            // only a bare specifier walks from the importer's path
            let importer_path = importer_path(importer).map_err(error)?;
            let importer_dir = importer_path.parent().unwrap_or(&importer_path);
            let package = resolve_package(
                tree,
                specifier,
                importer_dir,
                Some(importer_root),
                roots,
                &mut consulted,
                conditions,
                searches.filter(|_| !record),
            )
            .map_err(error)?;
            let path = url_to_path(&package.url).map_err(error)?;
            // before the target is read: only the project's root has its origin,
            // and a package's self-reference keeps the package's
            if let Origin::Package { name, .. } = &importer_root.origin
                && package.root.origin == Origin::Project
            {
                return Err(error(ResolveErrorKind::PackageImportsProject {
                    package: Box::from(name.as_str()),
                    path,
                    project: package.root.dir,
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
                    node_gro,
                },
            )
            .map(Resolved::Module)
            .map_err(error)
        }
        Request::Import(specifier) => {
            let importer_path = importer_path(importer).map_err(error)?;
            let mapped = resolve_import(
                tree,
                specifier,
                &importer_path,
                importer_root,
                &mut consulted,
                conditions,
            )
            .map_err(|kind| error(imports_node_builtin(kind, importer_root, roots)))?;
            let path = url_to_path(&mapped.package.url).map_err(error)?;
            // ahead of the target's lookup
            if let Some(resolved) =
                resolve_checkout_host_module(&path, &mapped.package.url, importer_root, roots)
            {
                return resolved.map_err(error);
            }
            // the suggestions in the specifier's terms only where its text ends the path
            let hint = mapped.ends_in_match.then_some(specifier);
            let package_json = mapped.package.mapped_by.path.clone();
            find_target(
                tree,
                mapped.package,
                path,
                hint,
                roots,
                consulted,
                loaded,
                |path, error| ResolveErrorKind::ImportTarget {
                    package_json,
                    path,
                    error,
                },
            )
            .map(Resolved::Module)
            .map_err(error)
        }
    }
}

/// Finds the module at `path`, the target `package` names, inside its root
/// and its `package.json`'s directory, and resolves it there. A refusal of
/// the file is `wrap`ped with its path, since the specifier didn't name it.
#[expect(
    clippy::too_many_arguments,
    reason = "a target's package and path, and the graph's state its resolution reads"
)]
fn find_target(
    tree: &(impl SourceTree + ?Sized),
    package: Package,
    path: PathBuf,
    hint: Option<&str>,
    roots: &Roots,
    consulted: Consulted,
    loaded: IsLoaded<'_>,
    wrap: impl FnOnce(PathBuf, Box<ResolveErrorKind>) -> ResolveErrorKind,
) -> Result<Resolution, ResolveErrorKind> {
    let name = package.root.installed_name();
    let check = |real: &Path| {
        if package.scoped {
            let scope_dir = &package.mapped_by.dir;
            // the name is the importer root's, so only when the scope is that root
            contain(
                real,
                scope_dir,
                name.filter(|_| *scope_dir == package.root.dir),
                roots,
            )?;
        }
        contain(real, &package.root.dir, name, roots)
    };
    let found = match find_module(tree, &path, hint, NodeGroFix::of(roots), check) {
        Ok(found) => found,
        // the tree's failure, not the target's
        Err(kind) if !kind.is_refusal() => return Err(kind),
        // the error names the file, not the specifier
        Err(kind) => return Err(wrap(path, Box::new(kind))),
    };
    let module = Module {
        found,
        url: &package.url,
        root: package.root,
        known: Some(&package.mapped_by),
    };
    to_resolution(tree, module, consulted, loaded, |kind| {
        if kind.is_refusal() {
            wrap(path, Box::new(kind))
        } else {
            kind
        }
    })
}

/// The real path of the module at `importer`.
fn importer_path(importer: &Url) -> Result<PathBuf, ResolveErrorKind> {
    importer
        .to_file_path()
        .map_err(|()| ResolveErrorKind::InvalidUrl(UrlFault::ImporterNoLocalPath))
}

/// A module [`find_module`] found, to resolve.
struct Module<'a> {
    /// Its real path and its identity.
    found: (PathBuf, FileId),
    /// The URL the specifier named, whose query and fragment it keeps.
    url: &'a Url,
    /// The root it is inside.
    root: Root,
    /// The `package.json` that mapped it, a target's ([`check_type`]).
    known: Option<&'a PackageJson>,
}

/// The resolution of `module`, with its URL's query and fragment
/// re-attached, once a `.js` file's `"type"` is checked ([`check_type`])
/// unless `loaded` says its URL has loaded ([`IsLoaded`]), which only a
/// `.js` file's URL is asked, a refusal of it `refused`.
fn to_resolution(
    tree: &(impl SourceTree + ?Sized),
    module: Module<'_>,
    mut consulted: Consulted,
    loaded: IsLoaded<'_>,
    refused: impl FnOnce(ResolveErrorKind) -> ResolveErrorKind,
) -> Result<Resolution, ResolveErrorKind> {
    let (real_path, file_id) = module.found;
    let mut url = Url::from_file_path(&real_path)
        .map_err(|()| ResolveErrorKind::InvalidUrl(UrlFault::NoLocalPath))?;
    url.set_query(module.url.query());
    url.set_fragment(module.url.fragment());
    if is_js(&real_path) && !loaded(&url) {
        check_type(tree, &real_path, module.known, &mut consulted).map_err(refused)?;
    }
    Ok(Resolution {
        url,
        file_id,
        root: module.root,
        files_consulted: consulted.into_files(),
    })
}
