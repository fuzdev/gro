//! `gro policy`'s listing: what the project's policy file accepts, against
//! the host modules each installed package's own files name by import.
//!
//! [`census`] reads the project's `node_modules` by its real path, every
//! package there and in each `node_modules` beneath one, a file belonging to
//! the package whose directory follows the last `node_modules` in its path.
//! A link at the top level, `node_modules/<name>` or
//! `node_modules/@scope/<name>`, is read at its real root, once however many
//! names lead there, but where that root is the project or the
//! `node_modules`, or holds either. A top-level entry whose name starts with
//! `.` names no package (`.bin`, `.vite`); where it's a directory, or a link
//! to one read as the top level's links are, it may be a package manager's
//! store (pnpm's `.pnpm`, Deno's `.deno`), and the `node_modules` in each
//! directory in it is read, each real root once. No link beneath the top
//! level is followed, a store's own entries included (a link there to a
//! file, as `.bin` holds, is none), and one is counted only where it leads
//! nowhere or outside every package the walk read. A name in a
//! `node_modules` that isn't UTF-8 names no package and is skipped, as is
//! every copy of Gro's own package, whose modules a run never loads from
//! disk. A file is read when a run loads it as a JS or TypeScript module by
//! its name (`.js`, `.mjs`, `.ts`, or `.mts`, but a declaration file or a
//! Svelte module: `module_format`; never a `.json`, which imports nothing),
//! is a regular file of at most [`MAX_MODULE_SIZE`], and
//! parses as a module, as V8 evaluates every module a run loads; a file read
//! otherwise, and a directory that can't be listed, is counted
//! ([`NotRead`]). Its imports are the records the loader's pre-pass follows
//! (`loader::prepass::loading_records`): `import type` and `export type`
//! name nothing, `import {type A}` names its module. A specifier names a
//! host module only as the builtin table matches one, exactly.
//!
//! [`list`] then sorts what was read against the packages the file accepts,
//! by the identity the link check uses (`loader/grant.rs`): an entry
//! accepts the package at its real root, and a copy no entry can name
//! ([`check_nameable`]) is listed as one.
//!
//! Kind: a review signal (adversary: a careless dependency, an agent's
//! drift; asset: a reviewer's picture of what the file accepts). It reports
//! what files name, not what runs: a computed `import()` is listed as
//! unknown, and a module handed a host module or a handle, a package that
//! reexports one, a patched intrinsic, a file it didn't read, and a file
//! changed after it read all evade it. It enforces nothing; the link check
//! does.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::FileType;
use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use tsv_ts::{Goal, ImportsOptions};

use super::{
    AcceptedPackage, CAPABILITIES, Capabilities, Installed, PackageFsGrant, Unnameable,
    check_nameable,
};
use crate::loader::prepass::loading_records;
use crate::resolver::{
    Capability, GRO_PACKAGE, MAX_MODULE_SIZE, ModuleFormat, NodeGroFix, ResolveErrorKind,
    SourceTree, find_builtin, module_format,
};

/// The directory a project's packages are installed in.
const NODE_MODULES: &str = "node_modules";

/// One copy of a package the census read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageCopy {
    /// Its name, its directory's beneath the `node_modules` it's in.
    pub name: String,
    /// Its real root.
    pub root: PathBuf,
    /// The kinds of grant the host modules its files name need.
    pub named: Capabilities,
    /// Whether one of its files has an `import()` of a computed name.
    pub computed: bool,
}

/// What the census didn't read, by why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NotRead {
    /// Links beneath the top level leading nowhere, or to what's in no
    /// package the walk read, which no walk follows.
    pub links: usize,
    /// Links at the top level that lead to no directory.
    pub dangling: usize,
    /// Packages and scopes whose real root is the project or its
    /// `node_modules`, or holds either.
    pub holding_project: usize,
    /// Directories that couldn't be listed.
    pub unlistable: usize,
    /// Modules larger than [`MAX_MODULE_SIZE`].
    pub too_large: usize,
    /// Modules that don't parse as a module.
    pub unparsed: usize,
    /// Modules that couldn't be opened or read, or aren't regular files.
    pub unreadable: usize,
}

impl NotRead {
    /// Whether nothing went unread.
    pub const fn is_empty(&self) -> bool {
        self.links == 0
            && self.dangling == 0
            && self.holding_project == 0
            && self.unlistable == 0
            && self.too_large == 0
            && self.unparsed == 0
            && self.unreadable == 0
    }
}

/// What [`census`] read of a project's `node_modules`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Census {
    /// Each copy read whose files name a host module that needs a grant, or
    /// have an `import()` of a computed name, in the order read.
    pub copies: Vec<PackageCopy>,
    /// How many copies were read.
    pub packages: usize,
    /// How many modules were read and parsed.
    pub files: usize,
    /// What wasn't read.
    pub not_read: NotRead,
}

/// The project's own `node_modules`, which the census couldn't list.
#[derive(Debug, thiserror::Error)]
#[error("{}: {source}", .dir.display())]
pub struct CensusError {
    /// The directory.
    pub dir: PathBuf,
    /// Why.
    #[source]
    pub source: std::io::Error,
}

/// Reads the `node_modules` of the project whose root is `project`, a real
/// path, as the module doc says: none where there's no directory there.
///
/// Its parses recurse with a module's nesting, on the caller's stack, which
/// must hold tsv's contract (`tsv_ts::STACK_SIZE`), as a load's does.
///
/// # Errors
///
/// Returns the project's own `node_modules` when it can't be listed; any
/// other directory that can't be is counted.
pub fn census(project: &Path) -> Result<Option<Census>, CensusError> {
    let top = project.join(NODE_MODULES);
    // the project's real node_modules: a link to another checkout's is read there
    let Ok(modules) = std::fs::canonicalize(&top) else {
        return Ok(None);
    };
    if !modules.is_dir() {
        return Ok(None);
    }
    let listed = entries(&modules).map_err(|source| CensusError { dir: top, source })?;
    let mut walk = Walk {
        project,
        modules: modules.clone(),
        read_roots: HashSet::new(),
        links: Vec::new(),
        census: Census::default(),
    };
    walk.packages(&modules, listed, true);
    let Walk {
        read_roots,
        links,
        mut census,
        ..
    } = walk;
    census.not_read.links += links
        .iter()
        .filter(|target| !target.ancestors().any(|dir| read_roots.contains(dir)))
        .count();
    Ok(Some(census))
}

/// A census's walk.
struct Walk<'a> {
    /// The project's root, a real path.
    project: &'a Path,
    /// The project's `node_modules`, by its real path.
    modules: PathBuf,
    /// The real roots read so far, so a package reached twice is read once.
    read_roots: HashSet<PathBuf>,
    /// The real targets of the links beneath the top level, each counted
    /// once the walk is done unless it's in a package the walk read.
    links: Vec<PathBuf>,
    /// What's been read.
    census: Census,
}

impl Walk<'_> {
    /// The entries of the directory `dir`, as [`entries`] lists them, or
    /// none, the directory counted, where it can't be listed.
    fn listed(&mut self, dir: &Path) -> Vec<(OsString, FileType)> {
        entries(dir).unwrap_or_else(|_| {
            self.census.not_read.unlistable += 1;
            Vec::new()
        })
    }

    /// Reads each package in the `node_modules` at `dir`, a real path:
    /// the project root's own when `top`.
    fn node_modules(&mut self, dir: &Path, top: bool) {
        let listed = self.listed(dir);
        self.packages(dir, listed, top);
    }

    /// Reads each package `listed` holds, the entries of the `node_modules`
    /// at `dir`, a real path: the project root's own when `top`, where an
    /// entry whose name starts with `.` may be a package manager's store.
    fn packages(&mut self, dir: &Path, listed: Vec<(OsString, FileType)>, top: bool) {
        for (name, kind) in listed {
            // a name that isn't UTF-8 is no package's: a specifier names none
            let Some(name) = name.to_str() else {
                continue;
            };
            let path = dir.join(name);
            if name.starts_with('.') {
                if top && let Some(store) = self.followed(&path, kind, top) {
                    if self.holds_project(&store) {
                        self.census.not_read.holding_project += 1;
                    } else {
                        self.store(&store);
                    }
                }
                continue;
            }
            if !name.starts_with('@') {
                self.package(name.to_owned(), &path, kind, top);
                continue;
            }
            let Some(scope) = self.followed(&path, kind, top) else {
                continue;
            };
            if self.holds_project(&scope) {
                self.census.not_read.holding_project += 1;
                continue;
            }
            for (inner, inner_kind) in self.listed(&scope) {
                let Some(inner) = inner.to_str() else {
                    continue;
                };
                let inner_path = scope.join(inner);
                self.package(format!("{name}/{inner}"), &inner_path, inner_kind, top);
            }
        }
    }

    /// Reads the store a package manager keeps at `dir`, a real path, an
    /// entry of the project's `node_modules` or where one leads, as pnpm's
    /// `.pnpm` and Deno's `.deno` lay one out: the `node_modules` in each of
    /// its directories, a link among them to anything but a file noted as
    /// any beneath the top level is ([`Walk::link`]).
    fn store(&mut self, dir: &Path) {
        for (name, kind) in self.listed(dir) {
            let path = dir.join(name);
            // a link to a file is no store's entry: `.bin`'s, a program's
            if kind.is_symlink() && !path.is_file() {
                self.link(&path);
                continue;
            }
            if !kind.is_dir() {
                continue;
            }
            let modules = path.join(NODE_MODULES);
            if std::fs::symlink_metadata(&modules).is_ok_and(|metadata| metadata.is_dir()) {
                self.node_modules(&modules, false);
            }
        }
    }

    /// Whether the real directory `root` is the project or its
    /// `node_modules`, or holds either.
    fn holds_project(&self, root: &Path) -> bool {
        self.project.starts_with(root) || self.modules.starts_with(root)
    }

    /// Notes the link at `path`, beneath the top level, which no walk
    /// follows: counted, once the walk is done, unless it leads into a
    /// package the walk read where it is, and at once where it leads nowhere.
    fn link(&mut self, path: &Path) {
        match std::fs::canonicalize(path) {
            Ok(real) => self.links.push(real),
            Err(_) => self.census.not_read.links += 1,
        }
    }

    /// The real directory of the entry at `path`, of `kind`, in a
    /// `node_modules`: itself for a directory, its target for a link at the
    /// top level, counted where that's no directory; `None` for anything
    /// else, a link beneath the top level counted ([`Walk::link`]).
    fn followed(&mut self, path: &Path, kind: FileType, top: bool) -> Option<PathBuf> {
        if kind.is_dir() {
            return Some(path.to_owned());
        }
        if !kind.is_symlink() {
            return None;
        }
        if !top {
            self.link(path);
            return None;
        }
        match std::fs::canonicalize(path) {
            Ok(real) if real.is_dir() => Some(real),
            _ => {
                self.census.not_read.dangling += 1;
                None
            }
        }
    }

    /// Reads the package `name` at `path`, of `kind`.
    fn package(&mut self, name: String, path: &Path, kind: FileType, top: bool) {
        if name == GRO_PACKAGE {
            return;
        }
        let Some(root) = self.followed(path, kind, top) else {
            return;
        };
        if self.holds_project(&root) {
            self.census.not_read.holding_project += 1;
            return;
        }
        if !self.read_roots.insert(root.clone()) {
            return;
        }
        let mut copy = PackageCopy {
            name,
            root,
            named: Capabilities::default(),
            computed: false,
        };
        let root = copy.root.clone();
        self.files(&root, &mut copy);
        self.census.packages += 1;
        if !copy.named.is_empty() || copy.computed {
            self.census.copies.push(copy);
        }
    }

    /// Reads the files beneath `dir` into `copy`, each `node_modules` there a
    /// directory of other packages.
    fn files(&mut self, dir: &Path, copy: &mut PackageCopy) {
        for (name, kind) in self.listed(dir) {
            let path = dir.join(&name);
            if kind.is_symlink() {
                self.link(&path);
            } else if kind.is_dir() {
                if name == NODE_MODULES {
                    self.node_modules(&path, false);
                } else {
                    self.files(&path, copy);
                }
            } else if is_module(&path) {
                if kind.is_file() {
                    self.module(&path, copy);
                } else {
                    // a FIFO, a socket, or a device, never opened
                    self.census.not_read.unreadable += 1;
                }
            }
        }
    }

    /// Reads the module at `path` into `copy`, or counts why it wasn't.
    fn module(&mut self, path: &Path, copy: &mut PackageCopy) {
        let not_read = &mut self.census.not_read;
        let source = match read_module(path) {
            Ok(source) => source,
            Err(ModuleUnread::TooLarge) => {
                not_read.too_large += 1;
                return;
            }
            Err(ModuleUnread::Unreadable) => {
                not_read.unreadable += 1;
                return;
            }
        };
        let Ok(imports) =
            tsv_ts::parse_imports_with(&source, ImportsOptions::new().goal(Goal::Module))
        else {
            not_read.unparsed += 1;
            return;
        };
        self.census.files += 1;
        for (record, _) in loading_records(&imports) {
            match record.specifier_value(&source) {
                Some(specifier) => {
                    if let Some(capability) = find_builtin(&specifier).and_then(|row| row.grant) {
                        copy.named.insert(capability);
                    }
                }
                None => copy.computed = true,
            }
        }
    }
}

/// Whether the file at `path` is a module the census reads: one a run loads
/// as JS or TypeScript by its name ([`module_format`]), `.js`, `.mjs`,
/// `.ts`, or `.mts`, but a declaration file or a Svelte module; never a JSON
/// module, which imports nothing, so the census reads no `package.json` or
/// other data file.
fn is_module(path: &Path) -> bool {
    matches!(
        module_format(path, NodeGroFix::Installed),
        Ok(ModuleFormat::Js | ModuleFormat::TypeScript)
    )
}

/// The entries of the directory `dir`, by name, sorted, each with its type
/// as listed, a link's own.
fn entries(dir: &Path) -> std::io::Result<Vec<(OsString, FileType)>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        entries.push((entry.file_name(), kind));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// Why a module wasn't read.
enum ModuleUnread {
    /// It's larger than [`MAX_MODULE_SIZE`].
    TooLarge,
    /// It couldn't be opened or read, or isn't a regular file.
    Unreadable,
}

/// The text of the module at `path`, opened without following a link at
/// its name or blocking, read only from a regular file of at most
/// [`MAX_MODULE_SIZE`], decoded as the loader decodes one.
fn read_module(path: &Path) -> Result<String, ModuleUnread> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| ModuleUnread::Unreadable)?;
    let metadata = file.metadata().map_err(|_| ModuleUnread::Unreadable)?;
    if !metadata.is_file() {
        return Err(ModuleUnread::Unreadable);
    }
    if metadata.len() > MAX_MODULE_SIZE {
        return Err(ModuleUnread::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_MODULE_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ModuleUnread::Unreadable)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_MODULE_SIZE {
        return Err(ModuleUnread::TooLarge);
    }
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

/// What `package`'s entry accepts that `named` doesn't hold, listed with
/// why, none where it accepts nothing more: for a listing, what no file
/// read names, and for a diff, what nothing reached needs.
pub(super) fn unnamed_of(
    package: &AcceptedPackage,
    named: Capabilities,
) -> Option<(Listed, Unnamed)> {
    let unnamed: Capabilities = CAPABILITIES
        .into_iter()
        .filter(|capability| package.accepted.accepts(*capability) && !named.contains(*capability))
        .collect();
    if unnamed.is_empty() {
        return None;
    }
    let why = match &package.installed {
        Installed::Nowhere => Unnamed::NotInstalled,
        Installed::Unread(kind) => Unnamed::Unread(kind.clone()),
        Installed::At(_) => Unnamed::Read,
    };
    Some((
        Listed {
            name: package.name.clone(),
            capabilities: unnamed,
            fs: accepted_fs(package, unnamed),
            hosts: accepted_hosts(package, unnamed),
        },
        why,
    ))
}

/// The directories `package`'s entry accepts, where `listed`, kinds it accepts,
/// holds `fs`.
fn accepted_fs(package: &AcceptedPackage, listed: Capabilities) -> Option<PackageFsGrant> {
    let fs = package.accepted.fs.as_ref()?;
    listed.contains(Capability::Fs).then(|| fs.clone())
}

/// The hosts `package`'s entry accepts, where `listed`, kinds it accepts, holds
/// `net`.
fn accepted_hosts(package: &AcceptedPackage, listed: Capabilities) -> Option<String> {
    let net = package.accepted.net.as_ref()?;
    listed
        .contains(Capability::Net)
        .then(|| net.hosts.to_string())
}

/// What looking for a package found, where its entry accepts a kind of grant
/// that no file read names (a listing) or that nothing reached needs (a
/// diff).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unnamed {
    /// The package is installed.
    Read,
    /// The project root's `node_modules` holds no package of that name.
    NotInstalled,
    /// The package couldn't be looked for.
    Unread(Box<ResolveErrorKind>),
}

/// A package a listing names, and the kinds of grant it lists for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Its name: its entry's in the policy file where it has one.
    pub name: String,
    /// The kinds of grant.
    pub capabilities: Capabilities,
    /// The directories its entry accepts, where the kinds are ones it accepts and
    /// `fs` is among them.
    pub fs: Option<PackageFsGrant>,
    /// The hosts its entry accepts, normalized, where the kinds are ones it accepts
    /// and `net` is among them.
    pub hosts: Option<String>,
}

/// A copy of a package no entry can name, and the kinds of grant its files
/// name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unacceptable {
    /// Its name.
    pub name: String,
    /// Its real root.
    pub root: PathBuf,
    /// The kinds of grant.
    pub capabilities: Capabilities,
    /// Why no entry can name it.
    pub why: Unnameable,
}

/// A project's policy file against its packages' imports, each group sorted
/// by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyListing {
    /// Accepted, and named by a file of the package.
    pub accepted_named: Vec<Listed>,
    /// Accepted, and named by no file read, with why.
    pub accepted_unnamed: Vec<(Listed, Unnamed)>,
    /// Named by a file of a package an entry can name, and not accepted.
    pub named_unaccepted: Vec<Listed>,
    /// Named by a file of a copy no entry can name.
    pub unacceptable: Vec<Unacceptable>,
    /// The packages with an `import()` of a computed name, by name.
    pub computed: Vec<String>,
}

/// Sorts `census`, read in the project at `project`, a real path, against
/// `packages`, those its policy file accepts. `tree` is read for whether an
/// entry can name a copy no entry names.
pub fn list(
    tree: &impl SourceTree,
    project: &Path,
    packages: &[AcceptedPackage],
    census: &Census,
) -> PolicyListing {
    let mut accepted_named = BTreeMap::<String, Capabilities>::new();
    let mut named_unaccepted = BTreeMap::<String, Capabilities>::new();
    let mut unacceptable = Vec::new();
    let mut computed = Vec::new();
    // what each entry's package's files name, by the entry's index
    let mut named_by_entry = vec![Capabilities::default(); packages.len()];
    for package in &census.copies {
        let entry = packages
            .iter()
            .position(|accepted| accepted.is_at(&package.root));
        let name = entry.map_or(&package.name, |index| &packages[index].name);
        if package.computed {
            computed.push(name.clone());
        }
        if let Some(index) = entry {
            named_by_entry[index] = package.named;
            for capability in package.named.iter() {
                let group = if packages[index].accepted.accepts(capability) {
                    &mut accepted_named
                } else {
                    &mut named_unaccepted
                };
                group.entry(name.clone()).or_default().insert(capability);
            }
            continue;
        }
        if package.named.is_empty() {
            continue;
        }
        match check_nameable(tree, project, &package.name, &package.root) {
            Ok(()) => {
                named_unaccepted.insert(name.clone(), package.named);
            }
            Err(why) => unacceptable.push(Unacceptable {
                name: name.clone(),
                root: package.root.clone(),
                capabilities: package.named,
                why,
            }),
        }
    }
    let mut accepted_unnamed: Vec<(Listed, Unnamed)> = packages
        .iter()
        .zip(named_by_entry)
        .filter_map(|(package, named)| unnamed_of(package, named))
        .collect();
    accepted_unnamed.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    unacceptable.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    computed.sort();
    computed.dedup();
    let accepted_named = accepted_named
        .into_iter()
        .map(|(name, capabilities)| {
            let entry = packages.iter().find(|package| package.name == name);
            Listed {
                fs: entry.and_then(|entry| accepted_fs(entry, capabilities)),
                hosts: entry.and_then(|entry| accepted_hosts(entry, capabilities)),
                name,
                capabilities,
            }
        })
        .collect();
    let named_unaccepted = named_unaccepted
        .into_iter()
        .map(|(name, capabilities)| Listed {
            name,
            capabilities,
            fs: None,
            hosts: None,
        })
        .collect();
    PolicyListing {
        accepted_named,
        accepted_unnamed,
        named_unaccepted,
        unacceptable,
        computed,
    }
}

#[cfg(test)]
mod tests;
