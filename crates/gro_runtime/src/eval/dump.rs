//! The graph dump: the run's module graph as data, the envelope's `graph`
//! when the caller asks for it (`graph_version` [`GRAPH_VERSION`]).
//!
//! Built from the [`Graph`] the run's loader recorded in full, after the
//! run, so it names exactly what was read: each module loaded, with the
//! hash of the bytes read for it, each `package.json` consulted, with the
//! hash of its one read, and each path a resolution went on past finding
//! absent. Every array is sorted, so the dump is a function of the graph,
//! not of the order the run reached things in.
//!
//! A file's id is location-independent: its real path relative to the
//! project's real directory P, `project:<path>` under P (`node_modules`
//! included) and `linked:<path>` outside it (with `..` segments), the path
//! joined by `/`, with `%`, `?`, and `#` percent-encoded, so a module's
//! query and fragment, which join its id as its URL has them, can't be
//! mistaken for part of a file's name. The absolute paths are only in
//! `local`, which a cache must never key on.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use url::Url;

use crate::loader::graph::{Graph, Reach, Record};
use crate::resolver::{ModuleFormat, Origin, PackageField};

/// The dump's version, its first field.
///
/// It moves with any change to its shape that a reader must know about: a
/// new field, a new id prefix, or a new value of `origin.kind`, `format`,
/// `reach`, or a consulted file's `fields`.
pub const GRAPH_VERSION: u32 = 3;

/// The module graph of a run, as the envelope's `graph` writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphDump {
    /// The dump's version, [`GRAPH_VERSION`].
    pub graph_version: u32,
    /// The modules the graph was loaded from: the entry alone.
    pub roots: Vec<String>,
    /// Every module the run resolved, by id.
    pub modules: Vec<DumpModule>,
    /// Every `package.json` a resolution read, by id.
    pub consulted: Vec<DumpConsulted>,
    /// Every path a resolution went on past, finding nothing of the kind it
    /// looked for: a `package.json` with no file there, on a walk up, or a
    /// package with no directory there, in a `node_modules` it searched.
    /// Each is the path as looked up.
    pub absent: Vec<String>,
    /// The absolute paths, for watching and re-hashing, never for a key.
    pub local: DumpLocal,
}

/// A module the run resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpModule {
    /// Its id: its real path's, with its URL's query and fragment.
    pub id: String,
    /// The BLAKE3 hash of the bytes read for it, before any strip, in hex;
    /// unset when it didn't load, which only a failed run leaves.
    pub blake3: Option<String>,
    /// Where it comes from, its root's origin.
    pub origin: DumpOrigin,
    /// How its source became the JS V8 ran; unset when it didn't load.
    pub format: Option<DumpFormat>,
    /// Each import of it that resolved, by specifier, then reach.
    pub imports: Vec<DumpImport>,
}

/// Where a module comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DumpOrigin {
    /// The project's own files.
    Project,
    /// An installed or linked package.
    Package {
        /// The name it was first imported by.
        name: String,
        /// Its `package.json` `"version"`, unset when that isn't a string.
        version: Option<String>,
        /// Whether its real root is outside every `node_modules`.
        linked: bool,
    },
}

/// How a module's source became the JS V8 ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DumpFormat {
    /// Run as written.
    #[serde(rename = "javascript")]
    Js,
    /// Stripped of its types.
    Typescript,
    /// A JSON module, its one export the `default` its text parses to.
    Json,
}

/// An import that resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpImport {
    /// The specifier as written.
    pub specifier: String,
    /// The id of the module it resolved to.
    pub resolved: String,
    /// How it was reached.
    pub reach: DumpReach,
}

/// How an import was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DumpReach {
    /// A static import of the entry's graph.
    Static,
    /// Reached through an `import()`'s graph, which eval refuses before
    /// resolving, so none appears in its dump today.
    Dynamic,
}

/// A `package.json` a resolution read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpConsulted {
    /// Its id.
    pub id: String,
    /// The BLAKE3 hash of the bytes of its one read in the run, in hex.
    pub blake3: String,
    /// The fields the run's resolutions read of it, each once, in order:
    /// what their outcomes depended on, beside the file being a valid
    /// `package.json`.
    pub fields: Vec<DumpField>,
}

/// A field of a `package.json` a resolution read, the resolver's
/// [`PackageField`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DumpField {
    /// `"exports"`: a package's, or a self-reference's.
    Exports,
    /// `"imports"`: a `#` specifier's.
    Imports,
    /// Its keys, which say whether it is a type marker the walk for the
    /// project root passes or the root it ends at.
    Keys,
    /// `"name"`: a self-reference's, and the project root's, which says
    /// whether the project is Gro's own checkout.
    Name,
    /// `"type"`: a `.js` module's.
    Type,
    /// `"version"`: a package's origin's.
    Version,
}

/// The absolute paths behind the ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpLocal {
    /// The project's real directory, P, every id's base.
    pub project: String,
    /// The roots of the box the run's process was confined to: P, then
    /// each root of the link closure.
    #[serde(rename = "box")]
    pub box_roots: Vec<String>,
    /// Each id's absolute path: a module's without its query and fragment.
    pub paths: BTreeMap<String, String>,
}

/// Why a graph has no dump.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DumpError {
    /// A path in it isn't UTF-8, so no id can name it as written.
    #[error("the graph names {}, which isn't a UTF-8 path, so no id can name it", .0.display())]
    NotUtf8(PathBuf),
    /// A module's URL names no local path.
    #[error("the graph names the module {0}, whose URL names no local path")]
    NotAPath(Url),
    /// A consulted file has no read recorded: a host bug, which fails the
    /// eval as `internal`.
    #[error("the graph names {} as consulted with no read of it recorded", .0.display())]
    Unread(PathBuf),
    /// A builtin module is recorded, which eval never imports: a host bug,
    /// which fails the eval as `internal`.
    #[error("the graph records the builtin module {0}, which eval never imports")]
    Builtin(Url),
    /// A module of Gro's embedded library is recorded, which eval never
    /// holds: a host bug, which fails the eval as `internal`.
    #[error("the graph records Gro's embedded module {0}, which eval never holds")]
    Embedded(Url),
    /// An entry the embedder generated is recorded, which eval never runs:
    /// a host bug, which fails the eval as `internal`.
    #[error("the graph records the generated entry {0}, which eval never runs")]
    Generated(Url),
}

/// The dump of `graph`, whose entry is `entry` and whose process was
/// confined to `box_roots`.
///
/// # Errors
///
/// Returns why the graph can't be dumped: a path that isn't UTF-8, a module
/// URL with no path, a consulted file the run didn't record reading, or a
/// builtin module recorded.
pub(super) fn dump_graph(
    graph: &Graph,
    entry: &Url,
    box_roots: &[PathBuf],
) -> Result<GraphDump, DumpError> {
    let project = &graph.roots().project().dir;
    let mut ids = Ids {
        project,
        paths: BTreeMap::new(),
    };
    let roots = vec![ids.module_id(entry)?];
    let modules = dump_modules(graph, &mut ids)?;
    let consulted = dump_consulted(graph, &mut ids)?;
    let mut absent = graph
        .reads()
        .absent()
        .iter()
        .map(|path| ids.path_id(path))
        .collect::<Result<Vec<_>, _>>()?;
    absent.sort();
    absent.dedup();
    let box_roots = box_roots
        .iter()
        .map(|root| to_utf8(root).map(str::to_owned))
        .collect::<Result<_, _>>()?;
    Ok(GraphDump {
        graph_version: GRAPH_VERSION,
        roots,
        modules,
        consulted,
        absent,
        local: DumpLocal {
            project: to_utf8(project)?.to_owned(),
            box_roots,
            paths: ids.paths,
        },
    })
}

/// The ids a dump names its paths and modules by, and each id's absolute
/// path, kept as each is named.
struct Ids<'a> {
    /// The project's real directory, which ids are relative to.
    project: &'a Path,
    /// Each id's absolute path, [`DumpLocal::paths`].
    paths: BTreeMap<String, String>,
}

impl Ids<'_> {
    /// The id of the absolute path `path`, kept with its path.
    fn path_id(&mut self, path: &Path) -> Result<String, DumpError> {
        let id = to_path_id(path, self.project)?;
        self.paths.insert(id.clone(), to_utf8(path)?.to_owned());
        Ok(id)
    }

    /// The id of the module at `url`: its path's, then its query and
    /// fragment.
    fn module_id(&mut self, url: &Url) -> Result<String, DumpError> {
        let path = url
            .to_file_path()
            .map_err(|()| DumpError::NotAPath(url.clone()))?;
        let mut id = self.path_id(&path)?;
        if let Some(query) = url.query() {
            id.push('?');
            id.push_str(query);
        }
        if let Some(fragment) = url.fragment() {
            id.push('#');
            id.push_str(fragment);
        }
        Ok(id)
    }
}

/// Every module `graph` recorded, with its imports, in id order.
fn dump_modules(graph: &Graph, ids: &mut Ids<'_>) -> Result<Vec<DumpModule>, DumpError> {
    // eval's loader imports no builtin, so it records none; checked before
    // the edges are named, since the edge to one would fail first, as a URL
    // with no path, the error-free `null`
    // TODO: a graph version that links one names it by a `builtin:` id and a
    // `builtin` origin, with no hash or format, its edges' `resolved` that id
    let records = graph
        .records()
        .iter()
        .map(|(url, record)| match record {
            Record::Module(record) => Ok((url, record)),
            Record::Builtin(_) => Err(DumpError::Builtin(url.clone())),
            Record::Embedded(_) => Err(DumpError::Embedded(url.clone())),
            Record::Generated(_) => Err(DumpError::Generated(url.clone())),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut imports: BTreeMap<&Url, Vec<DumpImport>> = BTreeMap::new();
    for (edge, resolved) in graph.edges() {
        imports.entry(&edge.importer).or_default().push(DumpImport {
            specifier: edge.specifier.clone(),
            resolved: ids.module_id(resolved)?,
            reach: match edge.reach {
                Reach::Static => DumpReach::Static,
                Reach::Dynamic => DumpReach::Dynamic,
            },
        });
    }
    let mut modules = Vec::with_capacity(records.len());
    for (url, record) in records {
        let mut imports = imports.remove(url).unwrap_or_default();
        imports.sort_by(|a, b| {
            (&a.specifier, a.reach, &a.resolved).cmp(&(&b.specifier, b.reach, &b.resolved))
        });
        modules.push(DumpModule {
            id: ids.module_id(url)?,
            blake3: record.loaded.map(|loaded| loaded.hash.to_hex().to_string()),
            origin: match &record.root.origin {
                Origin::Project => DumpOrigin::Project,
                Origin::Package {
                    name,
                    version,
                    linked,
                } => DumpOrigin::Package {
                    name: name.clone(),
                    version: version.clone(),
                    linked: *linked,
                },
                // no root has it: an embedded module's record isn't a root's
                Origin::Embedded => return Err(DumpError::Embedded(url.clone())),
            },
            format: record.loaded.map(|loaded| match loaded.format {
                ModuleFormat::Js => DumpFormat::Js,
                ModuleFormat::TypeScript => DumpFormat::Typescript,
                ModuleFormat::Json => DumpFormat::Json,
            }),
            imports,
        });
    }
    // an edge is recorded only from a module the loader recorded
    debug_assert!(
        imports.is_empty(),
        "edges from importers with no record: {:?}",
        imports.keys().collect::<Vec<_>>()
    );
    modules.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(modules)
}

/// Every file `graph` consulted, with the hash of its one read and the
/// fields read of it, in id order.
fn dump_consulted(graph: &Graph, ids: &mut Ids<'_>) -> Result<Vec<DumpConsulted>, DumpError> {
    let mut consulted = Vec::with_capacity(graph.consulted().len());
    for (path, fields) in graph.consulted() {
        let hash = graph
            .reads()
            .hash(path)
            .ok_or_else(|| DumpError::Unread(path.clone()))?;
        consulted.push(DumpConsulted {
            id: ids.path_id(path)?,
            blake3: hash.to_hex().to_string(),
            fields: fields
                .iter()
                .map(|field| match field {
                    PackageField::Exports => DumpField::Exports,
                    PackageField::Imports => DumpField::Imports,
                    PackageField::Keys => DumpField::Keys,
                    PackageField::Name => DumpField::Name,
                    PackageField::Type => DumpField::Type,
                    PackageField::Version => DumpField::Version,
                })
                .collect(),
        });
    }
    // one entry per path, and one path has one id
    consulted.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(consulted)
}

/// `path` as UTF-8.
fn to_utf8(path: &Path) -> Result<&str, DumpError> {
    path.to_str()
        .ok_or_else(|| DumpError::NotUtf8(path.to_owned()))
}

/// The id of the absolute path `path`, relative to the project's real
/// directory `project`: `project:` under it, `linked:` outside it.
fn to_path_id(path: &Path, project: &Path) -> Result<String, DumpError> {
    let (prefix, relative) = path.strip_prefix(project).map_or_else(
        |_| ("linked:", relative_outside(path, project)),
        |below| ("project:", below.to_owned()),
    );
    let relative = to_utf8(&relative).map_err(|_| DumpError::NotUtf8(path.to_owned()))?;
    let mut id = String::with_capacity(prefix.len() + relative.len());
    id.push_str(prefix);
    for char in relative.chars() {
        match char {
            '%' => id.push_str("%25"),
            '?' => id.push_str("%3F"),
            '#' => id.push_str("%23"),
            char => id.push(char),
        }
    }
    Ok(id)
}

/// The path from `project` to `path`, outside it, by components: a `..`
/// for each of `project`'s past what they share, then the rest of `path`.
fn relative_outside(path: &Path, project: &Path) -> PathBuf {
    let shared = path
        .components()
        .zip(project.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = project.components().count() - shared;
    std::iter::repeat_n(Component::ParentDir, up)
        .chain(path.components().skip(shared))
        .collect()
}

#[cfg(test)]
mod tests;
