//! Reading a resolved module: its format, its import's `type` checked
//! against it, the bytes, and its types stripped.

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};

use deno_core::{
    FastString, ModuleSource, ModuleSourceCode, ModuleSpecifier, ModuleType, RequestedModuleType,
    SourceCodeCacheInfo,
};

use super::Refused;
use super::graph::{FailureReason, LoadFailure, Loaded, ModuleTypeMismatch, Recording};
use super::strip::{StripRefusal, strip_module};
use crate::BOM;
use crate::file_id::FileId;
use crate::resolver::{
    self, EmbeddedModule, MAX_MODULE_SIZE, ModuleFormat, NodeGroFix, ReadRefusal, ResolveErrorKind,
};
use crate::stack::shown_url;

/// A module's code, as V8 runs it: a JS or JSON module's bytes as read, less
/// a leading byte order mark, or a TypeScript module's JS, its types stripped.
#[derive(Debug, Clone)]
pub(super) enum Code {
    /// A TypeScript module's JS, or a JS or JSON module's bytes that are
    /// UTF-8, handed to `deno_core` as the string it runs, so it skips the
    /// decode and copy `deno_core` makes of bytes.
    Text(String),
    /// A JS or JSON module's bytes that aren't UTF-8, which `deno_core`
    /// decodes, each invalid sequence read as U+FFFD.
    Bytes(Vec<u8>),
}

impl Code {
    /// A JS or JSON module's code from its `bytes` as read.
    pub(super) fn of_bytes(bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(text) => Self::Text(text),
            Err(error) => Self::Bytes(error.into_bytes()),
        }
    }

    /// The code as text, invalid UTF-8 read as U+FFFD, as `deno_core` decodes
    /// it.
    pub(super) fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Text(text) => Cow::Borrowed(text),
            Self::Bytes(bytes) => String::from_utf8_lossy(bytes),
        }
    }
}

/// Reads the module at `specifier`, a URL the resolver produced for the file
/// `file_id` names, once its import's `requested` type matches its format
/// and `check` allows its path, stripping a TypeScript module's types, and
/// returns it with, when `recording` is full, what was read: its format and
/// the hash of the bytes read.
pub(super) fn load(
    specifier: &ModuleSpecifier,
    requested: &RequestedModuleType,
    file_id: FileId,
    recording: Recording,
    check: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(ModuleSource, Option<Loaded>), Refused> {
    let ModuleFile { path, format } = module_file(specifier)?;
    check_requested(specifier, requested, format)?;
    let ModuleRead { code, hash } = read_module(specifier, &path, file_id, recording, check)?;
    let loaded = hash.map(|hash| Loaded { format, hash });
    let code = match format {
        ModuleFormat::JavaScript | ModuleFormat::Json => Code::of_bytes(code),
        ModuleFormat::TypeScript => {
            Code::Text(strip_module(&decoded(code), specifier).map_err(strip_refused)?)
        }
    };
    Ok((module_source(specifier, code, format), loaded))
}

/// Refuses a module whose import's `requested` type doesn't match its
/// `format`, read from its file's name, so before anything is read: a JSON
/// module loads only from a `.json` file imported `with {type: 'json'}`,
/// and a JS or TypeScript module only imported with no `type`.
pub(super) fn check_requested(
    specifier: &ModuleSpecifier,
    requested: &RequestedModuleType,
    format: ModuleFormat,
) -> Result<(), Refused> {
    let mismatch = match (format, requested) {
        (ModuleFormat::Json, RequestedModuleType::Json)
        | (ModuleFormat::JavaScript | ModuleFormat::TypeScript, RequestedModuleType::None) => {
            return Ok(());
        }
        (ModuleFormat::Json, RequestedModuleType::None) => ModuleTypeMismatch::Untyped,
        (_, RequestedModuleType::Json) => ModuleTypeMismatch::NotJson,
        _ => ModuleTypeMismatch::Unsupported,
    };
    // the URL is shown only on a refusal: every load checks here
    let shown = shown_url(specifier.as_str());
    let message = match mismatch {
        ModuleTypeMismatch::Untyped => format!(
            "cannot load {shown}: a .json file loads only as a JSON module. Fix: import it with \
             {{type: 'json'}}"
        ),
        ModuleTypeMismatch::NotJson => format!(
            "cannot load {shown}: it is imported with {{type: 'json'}}, and only a .json file \
             loads as a JSON module. Fix: drop the type to import it as a module, or rename the \
             data file to .json"
        ),
        ModuleTypeMismatch::Unsupported => format!(
            "cannot load {shown}: the import attribute type '{requested}' is not supported; \
             only 'json' is, for a .json file",
            requested = requested_type(requested),
        ),
    };
    Err(Refused::new(
        FailureReason::Load(LoadFailure::ModuleType(mismatch)),
        message,
    ))
}

/// The text of an import's `type`, as written.
fn requested_type(requested: &RequestedModuleType) -> &str {
    match requested {
        RequestedModuleType::None => "",
        RequestedModuleType::Json => "json",
        RequestedModuleType::Text => "text",
        RequestedModuleType::Bytes => "bytes",
        RequestedModuleType::Other(text) => text,
    }
}

/// A module's file, as its URL names it.
#[derive(Debug)]
pub(super) struct ModuleFile {
    /// Its path.
    pub(super) path: PathBuf,
    /// Its format, by its name.
    pub(super) format: ModuleFormat,
}

/// The file the URL `specifier` names, and its format by its name.
pub(super) fn module_file(specifier: &ModuleSpecifier) -> Result<ModuleFile, Refused> {
    let refused = |failure, message| Refused::new(FailureReason::Load(failure), message);
    let path = specifier.to_file_path().map_err(|()| {
        refused(
            LoadFailure::NoLocalPath,
            format!(
                "cannot load {specifier}: not a local file",
                specifier = shown_url(specifier.as_str())
            ),
        )
    })?;
    // the resolver read the same table by the same real path, so a refusal
    // here means the URL skipped it: the resolver's, made first, is the one
    // that names the importer's Node gro
    let format = resolver::module_format(&path, NodeGroFix::Installed).map_err(|kind| {
        let message = format!(
            "cannot load {specifier}: {kind}",
            specifier = shown_url(specifier.as_str())
        );
        refused(LoadFailure::Format(kind), message)
    })?;
    Ok(ModuleFile { path, format })
}

/// A module's file as read.
#[derive(Debug)]
pub(super) struct ModuleRead {
    /// The bytes read, a leading UTF-8 byte order mark dropped, as Node
    /// drops it, so a `#!` line after one is read as one and line 1's
    /// columns are Node's.
    pub(super) code: Vec<u8>,
    /// The BLAKE3 hash of the bytes read, the mark included, for a graph
    /// recording in full: the file's bytes.
    pub(super) hash: Option<blake3::Hash>,
}

/// Reads the module at `specifier`, the file `file_id` names at `path`,
/// once `check` allows its path, never past [`MAX_MODULE_SIZE`], hashing the
/// bytes read when `recording` is full.
pub(super) fn read_module(
    specifier: &ModuleSpecifier,
    path: &Path,
    file_id: FileId,
    recording: Recording,
    check: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<ModuleRead, Refused> {
    let refused = |failure, message| Refused::new(FailureReason::Load(failure), message);
    let io_error = |error: io::Error| match ReadRefusal::of(&error) {
        Some(ReadRefusal::OutsideBox(..)) => refused(
            LoadFailure::OutsideBox,
            format!(
                "cannot load {specifier}: {error}",
                specifier = shown_url(specifier.as_str())
            ),
        ),
        Some(ReadRefusal::ReplacedSinceLookup) => refused(
            LoadFailure::ReplacedSinceLookup,
            format!(
                "cannot load {specifier}: the file at its path is not the one resolved, so it \
                 isn't loaded",
                specifier = shown_url(specifier.as_str()),
            ),
        ),
        // never a load's: only the record of a run's `package.json` reads
        // refuses the first, and only a read graph's tree the second
        Some(ReadRefusal::ReplacedSinceFirstRead | ReadRefusal::OutsideGraph(_)) | None => refused(
            LoadFailure::Read(error.kind()),
            format!(
                "cannot load {specifier}: {error}",
                specifier = shown_url(specifier.as_str())
            ),
        ),
    };
    check(path).map_err(io_error)?;
    // read from the file checked, never the path again, which can change in
    // between, and never past the cap, so a huge file or a FIFO isn't read whole
    let bytes = resolver::read_checked(path, file_id, Some(MAX_MODULE_SIZE)).map_err(|error| {
        if error.kind() != io::ErrorKind::FileTooLarge {
            return io_error(error);
        }
        refused(
            LoadFailure::TooLarge,
            format!(
                "cannot load {specifier}: the module is larger than {} MiB, the cap on a \
                 module's source",
                MAX_MODULE_SIZE >> 20,
                specifier = shown_url(specifier.as_str()),
            ),
        )
    })?;
    let hash = recording.is_full().then(|| blake3::hash(&bytes));
    let mut code = bytes;
    if code.starts_with(BOM) {
        code.drain(..BOM.len());
    }
    Ok(ModuleRead { code, hash })
}

/// `bytes` as text, invalid UTF-8 read as U+FFFD, as `deno_core` decodes a JS
/// module's bytes.
pub(super) fn decoded(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// The refusal a strip's `refusal` fails the load with.
pub(super) fn strip_refused(refusal: StripRefusal) -> Refused {
    let failure = LoadFailure::Strip {
        failure: refusal.failure,
        at: refusal.at,
    };
    Refused::new(FailureReason::Load(failure), refusal.message)
}

/// The module V8 runs at `specifier` from `code`, of `format`: a JSON
/// module V8's JSON parse makes, its one export the `default`, and any
/// other an ES module.
pub(super) fn module_source(
    specifier: &ModuleSpecifier,
    code: Code,
    format: ModuleFormat,
) -> ModuleSource {
    let code = match code {
        Code::Text(text) => ModuleSourceCode::String(text.into()),
        Code::Bytes(bytes) => ModuleSourceCode::Bytes(bytes.into_boxed_slice().into()),
    };
    let module_type = match format {
        ModuleFormat::JavaScript | ModuleFormat::TypeScript => ModuleType::JavaScript,
        ModuleFormat::Json => ModuleType::Json,
    };
    ModuleSource::new(module_type, code, specifier, None)
}

/// Serves the entry the embedder generated at `specifier` from `source` as
/// it is, JavaScript, never stripped. Imported with a `type`, it's refused
/// as a JS file is, though nothing imports it: its URL's scheme is refused
/// from source.
pub(super) fn load_generated(
    specifier: &ModuleSpecifier,
    requested: &RequestedModuleType,
    source: String,
) -> Result<(ModuleSource, Option<Loaded>), Refused> {
    check_requested(specifier, requested, ModuleFormat::JavaScript)?;
    let code = ModuleSourceCode::String(source.into());
    Ok((
        ModuleSource::new(ModuleType::JavaScript, code, specifier, None),
        None,
    ))
}

/// Serves the embedded `module` at `specifier` from its code as it is: the
/// copy was stripped of its types when it was made, so it's never stripped
/// again, and nothing is read. Imported with a `type`, it's refused as a JS
/// file is; code that isn't UTF-8, which the copy's decode leaves to the
/// load, is refused as the copy failing to load.
///
/// A module with a code cache hands V8 its bytes, borrowed from the
/// binary's read-only data, where the build wrote them (`crate::code_cache`),
/// and one without hands none: a cache info whose data is none would have
/// `deno_core` make a cache at every start, for nothing to keep.
pub(super) fn load_embedded(
    specifier: &ModuleSpecifier,
    requested: &RequestedModuleType,
    module: EmbeddedModule,
) -> Result<(ModuleSource, Option<Loaded>), Refused> {
    check_requested(specifier, requested, ModuleFormat::JavaScript)?;
    let code = module.code().map_err(|error| {
        let kind = ResolveErrorKind::NoGroLibrary(Some(error.to_string().into()));
        let message = format!("cannot load {specifier}: {kind}");
        Refused::new(FailureReason::Resolve(kind), message)
    })?;
    let code = ModuleSourceCode::String(FastString::from_static(code));
    #[cfg(feature = "testing")]
    crate::code_cache::testing::served(specifier.as_str(), module.code_cache.is_some());
    let code_cache = module.code_cache.map(|data| SourceCodeCacheInfo {
        // the key `deno_core` hands back with a cache it made after a
        // rejection, which the loader keeps none of: the cache is held to
        // its module by the build
        hash: 0,
        data: Some(Cow::Borrowed(data)),
    });
    Ok((
        ModuleSource::new(ModuleType::JavaScript, code, specifier, code_cache),
        None,
    ))
}
