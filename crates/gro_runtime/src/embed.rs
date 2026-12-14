//! The embed: Gro's own library as the binary carries it.
//!
//! It's the modules of `src/lib` that `src/embed.json` lists as `embedded`,
//! each stripped of its types, in one blob the binary includes and hands a
//! run ([`LoadEmbed`]), whose loader serves them as they are when a
//! specifier of Gro's package names one (`resolver/embedded.rs`); a build
//! that includes none makes the blob from its build tree the first time a
//! run needs it. Beside the modules the blob names the ones `embed.json`
//! leaves out but the host modules, the ones that run only on Node, so a
//! specifier naming one is refused as that rather than as a module Gro
//! doesn't have, and carries the `peerDependencies` of Gro's
//! `package.json`, the packages the embedded modules import from the
//! project and the versions they need. Each module carries its imports too,
//! read from its code when the blob is made ([`encode`]), by the records a
//! run loads (`loader::prepass::loading_records`), so a walk of Gro's
//! library (`gro policy`'s and `gro check`'s diff, `policy::inference`)
//! parses none of its modules at run time: they're constant per binary.
//!
//! [`make_embed`] makes the blob from a checkout's `src/` directory, which
//! holds `embed.json` and `lib/`, with the checkout's `package.json` beside
//! it. It refuses a peer whose range isn't one the resolver reads
//! (`resolver::semver`), so no range ships that a run couldn't
//! check, and an `embed.json` whose lists
//! aren't sorted, whose `embedded` list names something other than a `.ts`
//! file inside `lib/` or names a host module's file, or whose
//! `host_modules` group isn't exactly the runtime's host modules: the
//! builtin table's rows and the ones it reserves unbuilt
//! ([`crate::resolver::BUILTINS`], [`crate::resolver::UNBUILT_HOST_MODULES`]).
//! So a builtin that lands, or a host module added to Gro, fails the build
//! until the data names it, and the embed never holds a host module's Node
//! file, which the runtime serves as its builtin: a host module's file is
//! the builtin table's ([`crate::resolver::HostModule::file`]), the one
//! mapping the resolver reads too. Each module is stripped by
//! the loader's own strip, which blanks the types in place, every line
//! keeping its length in UTF-16 units, so a frame's line and column point
//! into the source as written; a module the strip refuses fails the build
//! rather than the first command that loads it. The same sources make the
//! same blob, byte for byte: the order is the sorted list's, never a
//! directory's, and the blob holds no path but the modules' own, relative to
//! `lib/`.
//!
//! The blob is a table of `u32` offsets before the text it indexes, never a
//! table of string references, which a binary would hold as pointers its
//! loader relocates at every start, embed used or not. Little-endian
//! throughout:
//!
//! - the count of modules, `n`, of modules left out, `m`, and of peers, `p`
//! - `3n + m + 2p + 1` offsets into the text, each span's start, the last
//!   offset the text's length: module `i`'s path at `3i`, its code at
//!   `3i + 1`, and its imports at `3i + 2`, left-out module `j`'s path at
//!   `3n + j`, and peer `k`'s name at `3n + m + 2k` and its range at
//!   `3n + m + 2k + 1`
//! - the text: each module's path, its code, then its imports, in the
//!   paths' byte order; each left-out module's path, in byte order; each
//!   peer's name then its range, in the names' byte order
//!
//! A module's imports are its import lines (`loader::prepass::import_lines`);
//! a specifier holding a line break is refused when the blob is made.
//!
//! [`Embed::decode`] checks a blob before it reads anything from it: the
//! offsets in order from 0 and within the text, every span but a module's
//! code UTF-8 (its imports included), the module paths, the left-out paths, and the peers' names
//! each strictly ascending, and no path both embedded and left out. A
//! module's code is checked as UTF-8 where it's read as text, a run's at
//! the module's load (`EmbeddedModule::code`), so a run pays only for the
//! modules it loads, and a span that isn't is refused there. A module, a
//! left-out path, or a peer is found by a binary search.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;
use url::Url;

use crate::code_cache::peers::PeerCache;
use crate::code_cache::{CodeCache, CodeCacheError};
use crate::loader::prepass::import_lines;
use crate::loader::strip::{js_module_imports, strip_module};
use crate::resolver::semver::VersionRange;
use crate::resolver::{EMBEDDED_URL_PREFIX, GroLibrary, host_modules};

/// The name of the blob's file, which the binary's build includes.
pub const EMBED_FILE: &str = "embed.bin";

/// The data file in the `src/` directory [`make_embed`] reads.
const SORT_FILE: &str = "embed.json";

/// The directory of Gro's library in the `src/` directory [`make_embed`]
/// reads, which the paths in [`SORT_FILE`] are relative to.
const LIB_DIR: &str = "lib";

/// The checkout's `package.json`, beside the `src/` directory
/// [`make_embed`] reads, whose `peerDependencies` the blob carries.
const PACKAGE_JSON: &str = "package.json";

/// Why the embed couldn't be made, or a blob doesn't decode.
#[derive(Debug, Error)]
pub enum EmbedError {
    /// A file couldn't be read.
    #[error("failed to read {}: {source}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// `embed.json` isn't the data the build reads: not JSON, or a shape
    /// with a field missing or one it doesn't know.
    #[error("{} isn't the embed's data: {source}", path.display())]
    Json {
        /// `embed.json`.
        path: PathBuf,
        /// What the parse found.
        source: serde_json::Error,
    },
    /// A list of `embed.json` isn't sorted, or names a path twice.
    #[error(
        "{} lists {list} out of order: {path:?} after {previous:?}, where each list is sorted \
         and names a path once",
        file.display()
    )]
    Unsorted {
        /// `embed.json`.
        file: PathBuf,
        /// The list.
        list: &'static str,
        /// The path before.
        previous: String,
        /// The path out of order.
        path: String,
    },
    /// The `embedded` list, or a group it leaves out to run on Node, names
    /// something other than a `.ts` file inside `lib/`.
    #[error(
        "{} lists {path:?}, which isn't the relative path of a `.ts` file inside src/lib",
        file.display()
    )]
    Path {
        /// `embed.json`.
        file: PathBuf,
        /// The path.
        path: String,
    },
    /// The `host_modules` group isn't the runtime's host modules.
    #[error(
        "{}'s host_modules must be the runtime's host modules, its builtins and the ones it \
         reserves unbuilt: {}",
        file.display(),
        host_modules_difference(missing, extra)
    )]
    HostModules {
        /// `embed.json`.
        file: PathBuf,
        /// The runtime's host modules the group doesn't list.
        missing: Vec<String>,
        /// What the group lists that is no host module of the runtime's.
        extra: Vec<String>,
    },
    /// A path both embedded and left out to run on Node.
    #[error("{} lists {path:?} as embedded and as left out", file.display())]
    ListedTwice {
        /// `embed.json`.
        file: PathBuf,
        /// The path.
        path: String,
    },
    /// The `embedded` list names a host module's file, which the runtime
    /// serves itself.
    #[error(
        "{} embeds {path:?}, a host module's file, which the runtime serves as its builtin",
        file.display()
    )]
    EmbedsHostModule {
        /// `embed.json`.
        file: PathBuf,
        /// The path.
        path: String,
    },
    /// The checkout's `package.json` isn't JSON, or its `peerDependencies`
    /// aren't an object of strings.
    #[error("{}'s peerDependencies aren't an object of version ranges: {reason}", path.display())]
    Peers {
        /// The `package.json`.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// A peer's range isn't one the resolver reads, so a run couldn't check
    /// it.
    #[error(
        "{}'s peer dependency {name:?} has the range {range:?}, which the runtime doesn't \
         read: {}",
        path.display(),
        crate::resolver::semver::UnreadRange
    )]
    PeerRange {
        /// The `package.json`.
        path: PathBuf,
        /// The peer's name.
        name: String,
        /// Its range.
        range: String,
    },
    /// A module's source isn't UTF-8.
    #[error("{} isn't UTF-8", path.display())]
    NotUtf8 {
        /// The module's file.
        path: PathBuf,
    },
    /// The strip refused a module, with the loader's message, which names
    /// its file and the position.
    #[error("{0}")]
    Strip(String),
    /// The text is past what a `u32` offset names.
    #[error("the embed's modules are larger than 4 GiB, the most its offsets name")]
    TooLarge,
    /// A blob that isn't one [`make_embed`] makes.
    #[error("the embed is malformed: {0}")]
    Malformed(&'static str),
    /// The code cache paired with the embed doesn't decode, or holds
    /// another count of modules.
    #[error(transparent)]
    CodeCache(#[from] CodeCacheError),
}

/// The missing and extra host modules, as [`EmbedError::HostModules`]
/// names them.
fn host_modules_difference(missing: &[String], extra: &[String]) -> String {
    let list = |paths: &[String]| paths.join(", ");
    match (missing.is_empty(), extra.is_empty()) {
        (false, false) => format!(
            "it lacks {} and lists {}, which aren't",
            list(missing),
            list(extra)
        ),
        (false, true) => format!("it lacks {}", list(missing)),
        _ => format!("it lists {}, which aren't", list(extra)),
    }
}

/// `embed.json` as the build reads it: its shape is checked whole, and the
/// groups' reasons are left to `src/test/package_module_closure.test.ts`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SortJson {
    #[serde(rename = "description")]
    _description: String,
    embedded: Vec<String>,
    excluded: ExcludedJson,
}

/// The groups `embed.json` leaves out: the host modules, which the runtime
/// serves, and the others, which run only on Node.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExcludedJson {
    host_modules: GroupJson,
    node_roots: GroupJson,
    node_loader: GroupJson,
    node_only: GroupJson,
    node_builtin_task_bodies: GroupJson,
    genfiles: GroupJson,
    reaches_node: GroupJson,
}

impl ExcludedJson {
    /// The groups of modules that run only on Node, every group but the
    /// host modules.
    const fn node_groups(&self) -> [&GroupJson; 6] {
        [
            &self.node_roots,
            &self.node_loader,
            &self.node_only,
            &self.node_builtin_task_bodies,
            &self.genfiles,
            &self.reaches_node,
        ]
    }
}

/// A group `embed.json` leaves out, with its reason.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupJson {
    #[serde(rename = "reason")]
    _reason: String,
    modules: Vec<String>,
}

/// Makes the blob of a checkout's `src/` directory, `src`.
///
/// It holds the modules `src/embed.json` lists as `embedded`, each read
/// from `src/lib` and stripped, the modules it leaves out to run on Node,
/// and the peers of the `package.json` beside `src`.
///
/// The strip recurses with the source's nesting, on the caller's stack,
/// which must hold tsv's contract (`tsv_ts::STACK_SIZE`), as a load's does.
///
/// # Errors
///
/// Returns the first refusal of `embed.json` the module doc lists, or why
/// a module couldn't be read or stripped, or the peers read.
pub fn make_embed(src: &Path) -> Result<Vec<u8>, EmbedError> {
    // absolute, so each module's URL names its file in a refusal
    let src = std::path::absolute(src).map_err(|source| EmbedError::Read {
        path: src.to_owned(),
        source,
    })?;
    let file = src.join(SORT_FILE);
    let Sorted { embedded, left_out } = read_sort(&file)?;
    let peers = read_peers(&src.parent().unwrap_or(&src).join(PACKAGE_JSON))?;
    let lib = src.join(LIB_DIR);
    let mut modules = Vec::with_capacity(embedded.len());
    for path in embedded {
        let module_file = lib.join(&path);
        let bytes = std::fs::read(&module_file).map_err(|source| EmbedError::Read {
            path: module_file.clone(),
            source,
        })?;
        let source = String::from_utf8(bytes).map_err(|_| EmbedError::NotUtf8 {
            path: module_file.clone(),
        })?;
        // as a load's would, the refusal names the file's URL
        let url = Url::from_file_path(&module_file).map_err(|()| EmbedError::Path {
            file: file.clone(),
            path: path.clone(),
        })?;
        let code =
            strip_module(&source, &url).map_err(|refusal| EmbedError::Strip(refusal.message))?;
        modules.push((path, code));
    }
    encode(&EmbedContents {
        modules,
        left_out,
        peers,
    })
}

/// The paths `embed.json` sorts: the modules embedded, and those left out
/// to run on Node, each list in order.
struct Sorted {
    embedded: Vec<String>,
    left_out: Vec<String>,
}

/// Reads `embed.json` at `file`, returning its `embedded` list and the
/// modules it leaves out to run on Node once it's checked as [`make_embed`]
/// says.
fn read_sort(file: &Path) -> Result<Sorted, EmbedError> {
    let text = std::fs::read_to_string(file).map_err(|source| EmbedError::Read {
        path: file.to_owned(),
        source,
    })?;
    let sort: SortJson = serde_json::from_str(&text).map_err(|source| EmbedError::Json {
        path: file.to_owned(),
        source,
    })?;
    check_sort(file, &sort)?;
    let left_out: BTreeSet<String> = sort
        .excluded
        .node_groups()
        .into_iter()
        .flat_map(|group| group.modules.iter().cloned())
        .collect();
    Ok(Sorted {
        embedded: sort.embedded,
        left_out: left_out.into_iter().collect(),
    })
}

/// Reads the `peerDependencies` of the `package.json` at `path`, in their
/// names' order, refusing a range the resolver doesn't read.
fn read_peers(path: &Path) -> Result<Vec<(String, String)>, EmbedError> {
    let text = std::fs::read_to_string(path).map_err(|source| EmbedError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse_peers(path, &text)
}

/// The `peerDependencies` of `text`, the `package.json` at `path`, as
/// [`read_peers`] reads them.
fn parse_peers(path: &Path, text: &str) -> Result<Vec<(String, String)>, EmbedError> {
    let fault = |reason: String| EmbedError::Peers {
        path: path.to_owned(),
        reason,
    };
    let package: serde_json::Value =
        serde_json::from_str(text).map_err(|error| fault(error.to_string()))?;
    let peers = match package.get("peerDependencies") {
        None => return Ok(Vec::new()),
        Some(serde_json::Value::Object(peers)) => peers,
        Some(_) => return Err(fault("not an object".to_owned())),
    };
    let mut read = Vec::with_capacity(peers.len());
    for (name, range) in peers {
        let Some(range) = range.as_str() else {
            return Err(fault(format!("{name:?}'s range isn't a string")));
        };
        if VersionRange::parse(range).is_err() {
            return Err(EmbedError::PeerRange {
                path: path.to_owned(),
                name: name.clone(),
                range: range.to_owned(),
            });
        }
        read.push((name.clone(), range.to_owned()));
    }
    read.sort();
    Ok(read)
}

/// Checks `sort`, read from `file`, as [`make_embed`] says.
fn check_sort(file: &Path, sort: &SortJson) -> Result<(), EmbedError> {
    let host_modules = &sort.excluded.host_modules.modules;
    for (list, paths) in [("embedded", &sort.embedded), ("host_modules", host_modules)] {
        if let Some(pair) = paths.windows(2).find(|pair| pair[0] >= pair[1]) {
            return Err(EmbedError::Unsorted {
                file: file.to_owned(),
                list,
                previous: pair[0].clone(),
                path: pair[1].clone(),
            });
        }
    }
    let left_out = sort
        .excluded
        .node_groups()
        .into_iter()
        .flat_map(|group| &group.modules);
    if let Some(path) = sort
        .embedded
        .iter()
        .chain(left_out)
        .find(|path| !is_lib_module_path(path))
    {
        return Err(EmbedError::Path {
            file: file.to_owned(),
            path: path.clone(),
        });
    }
    let expected = host_module_paths();
    let listed: BTreeSet<String> = host_modules.iter().cloned().collect();
    let missing: Vec<String> = expected.difference(&listed).cloned().collect();
    let extra: Vec<String> = listed.difference(&expected).cloned().collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(EmbedError::HostModules {
            file: file.to_owned(),
            missing,
            extra,
        });
    }
    if let Some(path) = sort.embedded.iter().find(|path| {
        sort.excluded
            .node_groups()
            .into_iter()
            .any(|group| group.modules.contains(path))
    }) {
        return Err(EmbedError::ListedTwice {
            file: file.to_owned(),
            path: path.clone(),
        });
    }
    if let Some(path) = sort.embedded.iter().find(|path| expected.contains(*path)) {
        return Err(EmbedError::EmbedsHostModule {
            file: file.to_owned(),
            path: path.clone(),
        });
    }
    Ok(())
}

/// The runtime's host modules, each by its file's path in `lib/`: every
/// row of the builtin table, and each module it reserves unbuilt. A
/// specifier outside Gro's package, which no row has, stays whole, so it
/// can't match a path and fails the check naming itself.
fn host_module_paths() -> BTreeSet<String> {
    host_modules()
        .map(|module| module.file().into_owned())
        .collect()
}

/// Whether `path` is the relative path of a `.ts` file inside `lib/`: its
/// segments, split at `/`, none empty, `.`, or `..`, nor holding a `\`.
fn is_lib_module_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "ts")
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | "..") && !segment.contains('\\'))
}

/// What a blob holds, as [`encode`] takes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbedContents {
    /// Each embedded module, `(path, code)`, in its paths' order.
    pub modules: Vec<(String, String)>,
    /// The modules of `src/lib` left out to run only on Node, by path, in
    /// order.
    pub left_out: Vec<String>,
    /// Gro's peer dependencies, `(name, range)`, in their names' order.
    pub peers: Vec<(String, String)>,
}

/// The blob of `contents`, each module's imports read from its code.
///
/// # Errors
///
/// Returns [`EmbedError::Malformed`] when a list isn't strictly ascending,
/// a path is both embedded and left out, a module's code doesn't parse for
/// its imports, or a specifier holds a line break, and
/// [`EmbedError::TooLarge`] past what an offset names.
pub fn encode(contents: &EmbedContents) -> Result<Vec<u8>, EmbedError> {
    let EmbedContents {
        modules,
        left_out,
        peers,
    } = contents;
    if modules.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(EmbedError::Malformed("the paths aren't strictly ascending"));
    }
    if left_out.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(EmbedError::Malformed(
            "the left-out paths aren't strictly ascending",
        ));
    }
    if peers.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(EmbedError::Malformed(
            "the peers' names aren't strictly ascending",
        ));
    }
    if left_out.iter().any(|path| {
        modules
            .binary_search_by(|(module, _)| module.cmp(path))
            .is_ok()
    }) {
        return Err(EmbedError::Malformed(
            "a path is both embedded and left out",
        ));
    }
    let offset = |value: usize| u32::try_from(value).map_err(|_| EmbedError::TooLarge);
    let imports = modules
        .iter()
        .map(|(path, code)| imports_text(path, code))
        .collect::<Result<Vec<_>, _>>()?;
    let spans: Vec<&str> = modules
        .iter()
        .zip(&imports)
        .flat_map(|((path, code), imports)| [path.as_str(), code.as_str(), imports.as_str()])
        .chain(left_out.iter().map(String::as_str))
        .chain(
            peers
                .iter()
                .flat_map(|(name, range)| [name.as_str(), range.as_str()]),
        )
        .collect();
    let mut blob = Vec::new();
    for count in [modules.len(), left_out.len(), peers.len()] {
        blob.extend_from_slice(&offset(count)?.to_le_bytes());
    }
    let mut text = String::new();
    let mut offsets = Vec::with_capacity(spans.len() + 1);
    for span in spans {
        offsets.push(offset(text.len())?);
        text.push_str(span);
    }
    offsets.push(offset(text.len())?);
    blob.reserve(offsets.len() * WORD + text.len());
    for value in offsets {
        blob.extend_from_slice(&value.to_le_bytes());
    }
    blob.extend_from_slice(text.as_bytes());
    Ok(blob)
}

/// The imports of the module at `path` whose code is `code`, as the blob
/// holds them ([`import_lines`]).
///
/// # Errors
///
/// Returns [`EmbedError::Malformed`] when the code doesn't parse for its
/// imports or a specifier holds a line break.
fn imports_text(path: &str, code: &str) -> Result<String, EmbedError> {
    let url = Url::parse(&format!("{EMBEDDED_URL_PREFIX}{path}"))
        .map_err(|_| EmbedError::Malformed("a module's path isn't a URL's"))?;
    let imports = js_module_imports(code, &url)
        .map_err(|_| EmbedError::Malformed("a module's code doesn't parse for its imports"))?;
    import_lines(&imports, code).ok_or(EmbedError::Malformed("a specifier holds a line break"))
}

/// A module of an embed, as [`Embed::module`] finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleEntry<'a> {
    /// Its index, in its paths' order.
    pub index: usize,
    /// Its path, the blob's own.
    pub path: &'a str,
    /// Its code's bytes, not yet checked as UTF-8 ([`code_text`]).
    pub code: &'a [u8],
    /// Its imports, its import lines (`loader::prepass::read_import_lines`).
    pub imports: &'a str,
    /// Its code cache, when the embed is paired with one.
    pub code_cache: Option<&'a [u8]>,
}

/// A decoded blob: the embedded modules, found by path, the modules left
/// out, and the peers.
///
/// The embedder may pair it with the code cache of its modules and the
/// peer files' ([`Embed::with_code_cache`], [`Embed::with_peer_cache`]).
#[derive(Clone, Copy)]
pub struct Embed<'a> {
    /// The offsets, `3n + m + 2p + 1` little-endian `u32`s.
    offsets: &'a [u8],
    /// The text the offsets index, UTF-8 in every span [`Self::decode`]
    /// checked, and in a module's code where [`Self::code`] checks it.
    text: &'a [u8],
    /// The count of modules, `n`.
    modules: usize,
    /// The count of modules left out, `m`.
    left_out: usize,
    /// The count of peers, `p`.
    peers: usize,
    /// The code cache of its modules, one for each, if paired with one.
    code_cache: Option<CodeCache<'a>>,
    /// The code cache of the peer files its modules load, if paired with
    /// one.
    peer_cache: Option<PeerCache<'a>>,
}

impl fmt::Debug for Embed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Embed")
            .field("modules", &self.modules)
            .field("left_out", &self.left_out)
            .field("peers", &self.peers)
            .field("text", &self.text.len())
            .field("code_cache", &self.code_cache)
            .field("peer_cache", &self.peer_cache.map(|cache| cache.len()))
            .finish()
    }
}

/// How a run gets Gro's library: a function its embedder gives
/// ([`crate::RuntimeOptions::embed`]), called the first time the run needs
/// the library, so a run that never names it decodes nothing.
///
/// # Errors
///
/// Returns why the embedder's copy couldn't be had or decoded.
pub type LoadEmbed = fn() -> Result<Embed<'static>, EmbedError>;

/// Gro's library as a run holds it: the embedder's [`LoadEmbed`], called
/// at most once, when a resolution first needs the library.
#[derive(Debug, Clone, Default)]
pub(crate) struct RunEmbed {
    /// The embedder's function, none when it handed the run no library.
    load: Option<LoadEmbed>,
    /// What it returned, once called: the embed, or why it failed.
    loaded: OnceCell<Result<Embed<'static>, Box<str>>>,
}

impl RunEmbed {
    /// The library `load` gives, not loaded yet.
    pub(crate) const fn new(load: Option<LoadEmbed>) -> Self {
        Self {
            load,
            loaded: OnceCell::new(),
        }
    }

    /// The run's library, loaded the first time it's asked for. `Err(None)`
    /// when the run holds none, and `Err` with the reason when it failed to
    /// load, every time it's asked for.
    pub(crate) fn get(&self) -> GroLibrary<'_> {
        let load = self.load.ok_or(None)?;
        match self
            .loaded
            .get_or_init(|| load().map_err(|error| error.to_string().into()))
        {
            Ok(embed) => Ok(*embed),
            Err(reason) => Err(Some(reason)),
        }
    }

    /// The run's library if a resolution has loaded it, never loading it.
    pub(crate) fn loaded(&self) -> Option<Embed<'static>> {
        self.loaded
            .get()
            .and_then(|loaded| loaded.as_ref().ok())
            .copied()
    }
}

/// The size of an offset, and of a count.
const WORD: usize = 4;

/// The counts that lead a blob.
const COUNTS: usize = 3;

/// The spans of each module: its path, its code, and its imports.
const SPANS: usize = 3;

impl<'a> Embed<'a> {
    /// Decodes `blob`, checking it whole first, as the module doc says.
    ///
    /// # Errors
    ///
    /// Returns [`EmbedError::Malformed`] naming what the check found.
    pub fn decode(blob: &'a [u8]) -> Result<Self, EmbedError> {
        let (counts, rest) = blob
            .split_first_chunk::<{ COUNTS * WORD }>()
            .ok_or(EmbedError::Malformed("it has no counts"))?;
        let count = |index: usize| {
            counts
                .get(index * WORD..(index + 1) * WORD)
                .and_then(|word| <[u8; WORD]>::try_from(word).ok())
                .and_then(|word| usize::try_from(u32::from_le_bytes(word)).ok())
        };
        let too_many = EmbedError::Malformed("its counts are past what it can hold");
        let (Some(modules), Some(left_out), Some(peers)) = (count(0), count(1), count(2)) else {
            return Err(too_many);
        };
        let words = modules
            .checked_mul(SPANS)
            .and_then(|words| words.checked_add(left_out))
            .and_then(|words| words.checked_add(peers.checked_mul(2)?))
            .and_then(|words| words.checked_add(1))
            .ok_or(too_many)?;
        let offsets_len = words
            .checked_mul(WORD)
            .filter(|len| *len <= rest.len())
            .ok_or(EmbedError::Malformed("it's shorter than its offsets"))?;
        let (offsets, text) = rest.split_at(offsets_len);
        let embed = Self {
            offsets,
            text,
            modules,
            left_out,
            peers,
            code_cache: None,
            peer_cache: None,
        };
        // the first span starts the text, so no byte goes unread
        if embed.offset(0) != 0 {
            return Err(EmbedError::Malformed("its first offset isn't 0"));
        }
        let mut previous = 0;
        for index in 0..words {
            let offset = embed.offset(index);
            if offset < previous {
                return Err(EmbedError::Malformed("its offsets aren't in order"));
            }
            if offset > text.len() {
                return Err(EmbedError::Malformed("an offset is past its text"));
            }
            previous = offset;
        }
        if previous != text.len() {
            return Err(EmbedError::Malformed(
                "its last offset isn't its text's length",
            ));
        }
        // a module's code is checked where it's read ([`Self::code`]); a
        // span UTF-8 on its own starts and ends on a character's boundary
        let is_code = |index: usize| index < modules * SPANS && index % SPANS == 1;
        if (0..words - 1)
            .filter(|index| !is_code(*index))
            .any(|index| std::str::from_utf8(embed.bytes(index)).is_err())
        {
            return Err(EmbedError::Malformed("its text isn't UTF-8"));
        }
        let ascending = |len: usize, key: &dyn Fn(usize) -> &'a [u8]| {
            (1..len).all(|index| key(index - 1) < key(index))
        };
        if !ascending(modules, &|index| embed.bytes(index * SPANS)) {
            return Err(EmbedError::Malformed("its paths aren't strictly ascending"));
        }
        if !ascending(left_out, &|index| embed.bytes(modules * SPANS + index)) {
            return Err(EmbedError::Malformed(
                "its left-out paths aren't strictly ascending",
            ));
        }
        if !ascending(peers, &|index| embed.bytes(embed.peer_start(index))) {
            return Err(EmbedError::Malformed(
                "its peers' names aren't strictly ascending",
            ));
        }
        if embed.left_out().any(|path| embed.find(path).is_some()) {
            return Err(EmbedError::Malformed(
                "a path is both embedded and left out",
            ));
        }
        Ok(embed)
    }

    /// The embed paired with `code_cache`, the code cache of its modules,
    /// which the module at index `i` in path order is handed the `i`th
    /// cache of. Nothing checks the cache was made for this embed: the
    /// build holds the pair to each other by the cache's key, and V8
    /// checks only each source's length.
    ///
    /// # Errors
    ///
    /// Returns [`EmbedError::CodeCache`] when the cache holds another count
    /// of modules.
    pub const fn with_code_cache(self, code_cache: CodeCache<'a>) -> Result<Self, EmbedError> {
        if code_cache.len() != self.modules {
            return Err(EmbedError::CodeCache(CodeCacheError::ModuleCount {
                cache: code_cache.len(),
                embed: self.modules,
            }));
        }
        Ok(Self {
            code_cache: Some(code_cache),
            ..self
        })
    }

    /// The embed paired with `peer_cache`, the code cache of the peer files
    /// its modules load, which the loader hands a module loaded from disk
    /// whose code is one of them byte for byte (`code_cache::peers`).
    #[must_use]
    pub const fn with_peer_cache(self, peer_cache: PeerCache<'a>) -> Self {
        Self {
            peer_cache: Some(peer_cache),
            ..self
        }
    }

    /// The code cache of the peer files its modules load, if paired with
    /// one.
    pub const fn peer_cache(&self) -> Option<PeerCache<'a>> {
        self.peer_cache
    }

    /// How many modules it holds.
    pub const fn len(&self) -> usize {
        self.modules
    }

    /// Whether it holds no module.
    pub const fn is_empty(&self) -> bool {
        self.modules == 0
    }

    /// Whether it holds a module at `path`, relative to `lib/`, reading
    /// none of its code.
    pub fn contains(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    /// The code of the module at `path`, relative to `lib/`, if it holds
    /// one.
    ///
    /// # Errors
    ///
    /// Returns [`EmbedError::Malformed`] when its code isn't UTF-8.
    #[cfg(test)]
    pub fn get(&self, path: &str) -> Result<Option<&'a str>, EmbedError> {
        self.find(path).map(|index| self.code(index)).transpose()
    }

    /// The module at `path`, relative to `lib/`, if it holds one.
    pub fn module(&self, path: &str) -> Option<ModuleEntry<'a>> {
        self.find(path).map(|index| ModuleEntry {
            index,
            path: self.path(index),
            code: self.bytes(index * SPANS + 1),
            imports: self.span(index * SPANS + 2),
            code_cache: self.code_cache.and_then(|cache| cache.get(index)),
        })
    }

    /// Each module, `(path, code)`, in its paths' order, or the
    /// [`EmbedError::Malformed`] of one whose code isn't UTF-8.
    pub fn iter(&self) -> impl Iterator<Item = Result<(&'a str, &'a str), EmbedError>> + '_ {
        (0..self.modules).map(|index| Ok((self.path(index), self.code(index)?)))
    }

    /// Whether `path`, relative to `lib/`, is a module left out to run only
    /// on Node.
    pub fn is_left_out(&self, path: &str) -> bool {
        search(
            self.left_out,
            |index| self.bytes(self.modules * SPANS + index),
            path,
        )
        .is_some()
    }

    /// The index of the module at `path`, if it holds one.
    fn find(&self, path: &str) -> Option<usize> {
        search(self.modules, |index| self.bytes(index * SPANS), path)
    }

    /// Each module left out to run only on Node, by path, in order.
    pub fn left_out(&self) -> impl Iterator<Item = &'a str> + '_ {
        (0..self.left_out).map(|index| self.left_out_path(index))
    }

    /// The range of Gro's peer dependency `name`, if it has one.
    pub fn peer_range(&self, name: &str) -> Option<&'a str> {
        search(self.peers, |index| self.bytes(self.peer_start(index)), name)
            .map(|index| self.span(self.peer_start(index) + 1))
    }

    /// Each peer dependency, `(name, range)`, in its names' order.
    pub fn peers(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        (0..self.peers).map(|index| (self.peer_name(index), self.span(self.peer_start(index) + 1)))
    }

    /// The offset at `index`, below the count of offsets, which
    /// [`Self::decode`] checked.
    fn offset(&self, index: usize) -> usize {
        let start = index * WORD;
        self.offsets
            .get(start..start + WORD)
            .and_then(|word| <[u8; WORD]>::try_from(word).ok())
            .and_then(|word| usize::try_from(u32::from_le_bytes(word)).ok())
            .unwrap_or(usize::MAX)
    }

    /// The bytes from the offset at `start` to the next, which
    /// [`Self::decode`] checked are in order and within the text.
    fn bytes(&self, start: usize) -> &'a [u8] {
        self.text
            .get(self.offset(start)..self.offset(start + 1))
            .unwrap_or_default()
    }

    /// The text from the offset at `start` to the next, a span
    /// [`Self::decode`] checked is UTF-8: a path, a module's imports, a
    /// left-out path, or a peer's name or range, each short, so checked
    /// again here rather than trusted, with no `unsafe`.
    fn span(&self, start: usize) -> &'a str {
        std::str::from_utf8(self.bytes(start)).unwrap_or_default()
    }

    /// The path of module `index`.
    fn path(&self, index: usize) -> &'a str {
        self.span(index * SPANS)
    }

    /// The code of module `index`, checked as UTF-8 now.
    fn code(&self, index: usize) -> Result<&'a str, EmbedError> {
        code_text(self.bytes(index * SPANS + 1))
    }

    /// The path of left-out module `index`.
    fn left_out_path(&self, index: usize) -> &'a str {
        self.span(self.modules * SPANS + index)
    }

    /// The offset index of peer `index`'s name.
    const fn peer_start(&self, index: usize) -> usize {
        self.modules * SPANS + self.left_out + index * 2
    }

    /// The name of peer `index`.
    fn peer_name(&self, index: usize) -> &'a str {
        self.span(self.peer_start(index))
    }
}

/// A module's code, `code`, as text: checked as UTF-8 now.
///
/// # Errors
///
/// Returns [`EmbedError::Malformed`] when it isn't UTF-8.
pub fn code_text(code: &[u8]) -> Result<&str, EmbedError> {
    std::str::from_utf8(code).map_err(|_| EmbedError::Malformed("a module's code isn't UTF-8"))
}

/// The index below `len` whose key is `target`, by a binary search over
/// keys in strictly ascending byte order, the order of their text.
fn search<'a>(len: usize, key: impl Fn(usize) -> &'a [u8], target: &str) -> Option<usize> {
    let target = target.as_bytes();
    let mut low = 0;
    let mut high = len;
    while low < high {
        let middle = low + (high - low) / 2;
        match key(middle).cmp(target) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => return Some(middle),
        }
    }
    None
}

#[cfg(test)]
mod tests;
