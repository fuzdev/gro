//! Resolving a bare specifier through the package it names.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use url::Url;

use super::Conditions;
use super::error::{NodeGroFix, PackageSearchBound, ResolveErrorKind};
use super::exports::{resolve_exports, resolve_imports};
use super::roots::{Origin, Root, Roots};
use super::tree::{Entry, SourceTree};
use super::walk::{
    Consulted, PackageJson, Walk, find_bound, in_node_modules, is_world_writable, lookup,
    package_scope, read_package_json,
};

/// Splits a bare specifier into its package name and its subpath (`.` or
/// `./…`), as Node does, refusing a malformed name. Node accepts empty, `.`,
/// and `..` segments in a scoped name; they're refused here, since they name
/// a directory other than the package's.
pub(super) fn parse_package_name(specifier: &str) -> Result<(&str, String), ResolveErrorKind> {
    let mut end = specifier.find('/');
    if specifier.starts_with('@') {
        let Some(scope_end) = end else {
            return Err(ResolveErrorKind::InvalidPackageName);
        };
        end = specifier[scope_end + 1..]
            .find('/')
            .map(|index| scope_end + 1 + index);
    }
    let (name, rest) = specifier.split_at(end.unwrap_or(specifier.len()));
    if name.starts_with('.')
        || name.contains(['%', '\\'])
        || name
            .split('/')
            .any(|segment| matches!(segment, "" | "." | ".."))
    {
        return Err(ResolveErrorKind::InvalidPackageName);
    }
    Ok((name, format!(".{rest}")))
}

/// What a bare or `#` specifier names: the URL its package's `"exports"`
/// or `"imports"` give, not yet checked to exist, the root it must stay
/// inside, and the `package.json` that maps it.
pub(super) struct Package {
    /// The target's URL.
    pub(super) url: Url,
    /// The package's root, or for a self-reference or a `#` specifier the
    /// importer's.
    pub(super) root: Root,
    /// The `package.json` whose `"exports"` or `"imports"` map the target,
    /// read and its directory checked by this resolution: the package
    /// root's, or for a self-reference or a `#` specifier the importer's
    /// package scope, so a `.js` target's walk for its `"type"` ends there
    /// without reading it again.
    pub(super) mapped_by: PackageJson,
    /// Whether it is a self-reference's or a `#` specifier's, whose target
    /// must stay inside its `mapped_by`'s directory too.
    pub(super) scoped: bool,
}

/// What a `#` specifier names through the `"imports"` of the nearest
/// `package.json` at or above its importer's directory.
pub(super) struct Mapped {
    /// The target's URL, inside the importer's root and the directory of
    /// the `package.json` whose `"imports"` map it.
    pub(super) package: Package,
    /// Whether the target's path ends in the specifier's text after the
    /// key's `*`.
    pub(super) ends_in_match: bool,
}

/// Resolves the `#` specifier `specifier`, imported by the module at
/// `importer_path` inside `importer_root`, through the `"imports"` of the
/// nearest `package.json` at or above its directory, the package scope a
/// self-reference reads. The target keeps the importer's root, and stays
/// inside the directory that `package.json` was found in too.
pub(super) fn resolve_import(
    tree: &(impl SourceTree + ?Sized),
    specifier: &str,
    importer_path: &Path,
    importer_root: &Root,
    consulted: &mut Consulted,
    conditions: Conditions,
) -> Result<Mapped, ResolveErrorKind> {
    let importer_dir = importer_path.parent().unwrap_or(importer_path);
    let scope = match package_scope(tree, importer_dir, None)? {
        Walk::Found(scope) => scope.into_owned(),
        Walk::NotFound { stopped_at } => {
            return Err(ResolveErrorKind::NoImportScope {
                dir: importer_dir.to_owned(),
                stopped_at,
            });
        }
    };
    let Some(imports) = scope.imports(consulted) else {
        return Err(ResolveErrorKind::ImportNotDefined {
            package_json: scope.path,
            defined: None,
        });
    };
    let import = resolve_imports(&scope.dir, &scope.path, imports, specifier, conditions)?;
    Ok(Mapped {
        package: Package {
            url: import.url,
            root: importer_root.clone(),
            mapped_by: scope,
            scoped: true,
        },
        ends_in_match: import.ends_in_match,
    })
}

/// Resolves a bare specifier, imported from the directory `importer_dir`,
/// to its package's `"exports"` target and root. A package root already in
/// `roots` keeps the origin it was admitted with.
///
/// `self_reference` is the importer's root when the importer is a module
/// there, whose own package a specifier of its name resolves through first;
/// unset, as for Gro's embedded library, which has no package around it,
/// the search goes straight to `node_modules`.
pub(super) fn resolve_package(
    tree: &(impl SourceTree + ?Sized),
    specifier: &str,
    importer_dir: &Path,
    self_reference: Option<&Root>,
    roots: &Roots,
    consulted: &mut Consulted,
    conditions: Conditions,
) -> Result<Package, ResolveErrorKind> {
    let (name, subpath) = parse_package_name(specifier)?;

    // a self-reference: the importer's own package, by its name, resolved from
    // the directory the package.json was found in (the importer's real one),
    // not the file's real path, which a symlinked package.json moves
    let scope = match package_scope(tree, importer_dir, None)? {
        Walk::Found(scope) => Some(scope.into_owned()),
        Walk::NotFound { .. } => None,
    };
    let scope = scope.as_ref();
    if let Some(importer_root) = self_reference
        && let Some(scope) = scope
        && let Some(exports) = scope.exports(consulted)
        && scope.name(consulted) == Some(name)
    {
        let url = resolve_exports(&scope.dir, &scope.path, exports, &subpath, conditions)?;
        return Ok(Package {
            url,
            root: importer_root.clone(),
            mapped_by: scope.clone(),
            scoped: true,
        });
    }

    // the bound first, so no node_modules is consulted outside the project
    let (bound_dir, bound_package_json) = match find_bound(tree, importer_dir, scope, consulted)? {
        Walk::Found(bound) => (
            bound.dir,
            bound.package_json.map(|package_json| match package_json {
                Cow::Borrowed(package_json) => package_json.path.clone(),
                Cow::Owned(package_json) => package_json.path,
            }),
        ),
        Walk::NotFound { stopped_at } => {
            return Err(ResolveErrorKind::NoProjectRoot {
                dir: importer_dir.to_owned(),
                stopped_at,
            });
        }
    };
    let (node_modules, package_dir, root) =
        find_in_node_modules(tree, name, importer_dir, &bound_dir, bound_package_json)?;
    check_holders(
        tree,
        name,
        importer_dir,
        &bound_dir,
        &node_modules,
        &package_dir,
        &root,
    )?;
    let package_json =
        read_package_json(tree, &root)?.ok_or(ResolveErrorKind::NoPackageJson(package_dir))?;
    let exports = package_json
        .exports(consulted)
        .ok_or_else(|| ResolveErrorKind::NoExports {
            package_json: package_json.path.clone(),
            node_gro: NodeGroFix::of(roots),
        })?;
    let url = resolve_exports(&root, &package_json.path, exports, &subpath, conditions)?;
    // one directory under two names keeps its first admission's origin
    let origin = roots.get(&root).map_or_else(
        || Origin::Package {
            name: name.to_owned(),
            version: package_json.version(consulted).map(str::to_owned),
            linked: !in_node_modules(&root),
        },
        |admitted| admitted.origin.clone(),
    );
    Ok(Package {
        url,
        root: Root { dir: root, origin },
        mapped_by: package_json,
        scoped: false,
    })
}

/// Finds the package `name` installed in the `node_modules` of the project
/// root `project_dir`, a real path holding a `package.json`, as
/// [`resolve_package`] finds a package imported from that directory, refused
/// when a directory holding it is world-writable ([`check_holders`]): the
/// directory it was found at and its real root, or `None` when it isn't there.
pub(super) fn find_installed(
    tree: &(impl SourceTree + ?Sized),
    name: &str,
    project_dir: &Path,
) -> Result<Option<(PathBuf, PathBuf)>, ResolveErrorKind> {
    let found = find_in_node_modules(
        tree,
        name,
        project_dir,
        project_dir,
        Some(project_dir.join("package.json")),
    );
    let (node_modules, package_dir, root) = match found {
        Ok(found) => found,
        Err(ResolveErrorKind::PackageNotFound { .. }) => return Ok(None),
        Err(kind) => return Err(kind),
    };
    check_holders(
        tree,
        name,
        project_dir,
        project_dir,
        &node_modules,
        &package_dir,
        &root,
    )?;
    Ok(Some((package_dir, root)))
}

/// Finds the package `name` in the `node_modules` of each directory from
/// `importer_dir` up to the project root `bound_dir`, whose `package.json`
/// is `bound_package_json` where one bounds it, the first that is a
/// directory winning: its `node_modules`, its directory as found, and its
/// real root.
fn find_in_node_modules(
    tree: &(impl SourceTree + ?Sized),
    name: &str,
    importer_dir: &Path,
    bound_dir: &Path,
    bound_package_json: Option<PathBuf>,
) -> Result<(PathBuf, PathBuf, PathBuf), ResolveErrorKind> {
    let mut found = None;
    for dir in importer_dir.ancestors() {
        let node_modules = dir.join("node_modules");
        let package_dir = node_modules.join(name);
        if let Some(Entry::Dir(root)) = lookup(tree, &package_dir)? {
            found = Some((node_modules, package_dir, root));
            break;
        }
        tree.note_absent(&package_dir);
        if dir == bound_dir {
            break;
        }
    }
    found.ok_or_else(|| package_not_found(tree, name, bound_dir.to_owned(), bound_package_json))
}

/// Refuses the package `name`, found at `package_dir` in `node_modules`
/// with its real root `root`, when a directory holding it is
/// world-writable: that `node_modules`, its scope's directory, the root,
/// and the real directories holding a linked one. `importer_dir`'s
/// directories up to the project root `bound_dir` were checked by the walk
/// to it.
fn check_holders(
    tree: &(impl SourceTree + ?Sized),
    name: &str,
    importer_dir: &Path,
    bound_dir: &Path,
    node_modules: &Path,
    package_dir: &Path,
    root: &Path,
) -> Result<(), ResolveErrorKind> {
    // a real path holds no symlink, so a root at the path it was found at
    // has none on it: the node_modules and the scope's directory are their
    // own real paths, and aren't looked up
    let linked = root != package_dir;
    // nothing in a world-writable directory is read: not the node_modules the
    // package is found in, its scope's directory, or its root, nor, for a
    // linked root, the real directories holding it (where pnpm's and Deno's
    // stores install it), outermost first
    let scope_dir = name
        .split_once('/')
        .map(|(scope, _)| node_modules.join(scope));
    // a linked root is held by every directory between it and the first one
    // already checked: the real node_modules it was found through (pnpm's and
    // Deno's stores there), or the importer's directories up to the project
    // root (a dependency's store entry beside its importer's included); one
    // reaching neither is held by as many directories as its name has
    // segments, a store's layout (`<store>/<name>`, `<store>/@scope/<name>`),
    // and no further: every ancestor would reach `/tmp`, refusing any package
    // linked from a checkout under it, since it is world-writable
    let real_node_modules =
        real_dir(tree, node_modules, linked)?.unwrap_or(Cow::Borrowed(node_modules));
    // the walks to the scope and to the project root checked these
    let walked: Vec<&Path> = importer_dir
        .ancestors()
        .take_while(|dir| dir.starts_with(bound_dir))
        .collect();
    let between = root
        .ancestors()
        .skip(1)
        .position(|dir| dir == &*real_node_modules || walked.contains(&dir));
    let mut holders: Vec<&Path> = root
        .ancestors()
        .skip(1)
        .take(between.unwrap_or_else(|| name.split('/').count()))
        .collect();
    holders.reverse();
    // a linked node_modules or scope directory is held by its real parent, as
    // a linked root is, unless that's already checked: the importer's
    // directories, or for a scope directory the real node_modules
    let real_scope_dir = match &scope_dir {
        Some(scope_dir) => real_dir(tree, scope_dir, linked)?,
        None => None,
    };
    let linked_holders = [Some(&real_node_modules), real_scope_dir.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|dir| dir.parent())
        .filter(|dir| *dir != &*real_node_modules && !walked.contains(dir));
    let mut checked: Vec<&Path> = Vec::new();
    // an importer's own node_modules or scope directory, inside the package
    // it imports from, was checked by the walk to the project root
    for dir in [Some(node_modules), scope_dir.as_deref()]
        .into_iter()
        .flatten()
        .filter(|dir| !walked.contains(dir))
        .chain(linked_holders)
        .chain(holders)
        .chain([root])
    {
        if checked.contains(&dir) {
            continue;
        }
        checked.push(dir);
        if is_world_writable(tree, dir)? {
            return Err(ResolveErrorKind::WorldWritablePackage {
                name: name.to_owned(),
                dir: dir.to_owned(),
            });
        }
    }
    Ok(())
}

/// The real path of the directory `dir`, looked up only when `linked` says
/// a symlink may be on it, else `dir` itself; `None` when it is no
/// directory now.
fn real_dir<'d>(
    tree: &(impl SourceTree + ?Sized),
    dir: &'d Path,
    linked: bool,
) -> Result<Option<Cow<'d, Path>>, ResolveErrorKind> {
    if !linked {
        return Ok(Some(Cow::Borrowed(dir)));
    }
    Ok(match lookup(tree, dir)? {
        Some(Entry::Dir(path)) => Some(Cow::Owned(path)),
        _ => None,
    })
}

/// The error for a package the search didn't find up to the project root at
/// `dir`, whose `package.json` is `package_json`. The nearest `package.json`
/// above that directory is named as unsearched, the walk to it stopping at a
/// world-writable directory as every walk does.
fn package_not_found(
    tree: &(impl SourceTree + ?Sized),
    name: &str,
    dir: PathBuf,
    package_json: Option<PathBuf>,
) -> ResolveErrorKind {
    // only for the message, so a failure to look is no `package.json`, and a
    // failure to read a directory's mode stops the walk
    let above = dir
        .ancestors()
        .skip(1)
        .take_while(|dir| matches!(tree.is_world_writable(dir), Ok(false)))
        .find_map(|dir| match tree.lookup(&dir.join("package.json")) {
            Ok(Some(Entry::File { path, .. })) => Some(path),
            _ => None,
        });
    ResolveErrorKind::PackageNotFound {
        name: name.to_owned(),
        bound: Box::new(PackageSearchBound {
            dir,
            package_json,
            above,
        }),
    }
}
