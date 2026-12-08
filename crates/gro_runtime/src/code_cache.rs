//! The code cache: V8's compiled bytecode for each module of the embed.
//!
//! It's made once at build time for the embed ([`crate::embed`]), so a run
//! that loads one of Gro's own modules deserializes its functions instead
//! of parsing and compiling them. The files of Gro's peers that the embed
//! loads get a cache of their own, made by the same runtime and handed by
//! content ([`peers`]).
//!
//! The scripts `deno_core` loads lazily, after a run has started, get a
//! cache of their own per engine ([`scripts`]).
//!
//! [`make_code_cache`] makes it in a process of its own, as the snapshot is
//! made: a runtime started from the startup snapshot the binary embeds,
//! on the engine a run has (`gro run` and a command of Gro's start with
//! [`EngineOptions`]' defaults), compiles each module eagerly, every
//! function in it rather than only those V8 would compile on a first run,
//! and serializes each. V8 accepts a cache only from its own version, with
//! the same flags (beside a few it leaves out of the hash, such as heap
//! sizes and `--predictable`), from an isolate whose read-only heap is the
//! one the snapshot gives, and for a source of the same length: a cache it
//! rejects is no failure, only a module compiled from its source, and
//! `deno_core` then makes a cache the run throws away. So the cache is made
//! from the snapshot the binary starts from, by a runtime the snapshot
//! starts, on the run's engine, and is held to the embed it was made for by
//! its key, the BLAKE3 of the embed's blob: V8 checks only a source's
//! length, and a run checks only that the cache holds as many modules as
//! the embed. `cargo xtask build --verify` checks the key, having the
//! binary remake its cache; a plain `cargo xtask build` is consistent
//! because one `make-embed` makes both blobs and writes them as a pair.
//! The bytes of eager compilation are a function of the sources, the
//! snapshot, and V8, byte for byte, in every process and checkout.
//!
//! **Not a protection.** It carries the binary's own trust, as the
//! snapshot does: V8 reads it unhardened, checking no payload checksum in a
//! release build, so a cache whose bytes were changed can crash the process
//! or run code no source holds. The only bytes a run hands V8 are the ones
//! the binary embeds beside the embed, in its read-only data, which only the
//! build writes; no file, variable, or flag names others.
//!
//! The blob is little-endian, its spans aligned to 8 bytes, so V8 reads each
//! where it lies in the binary's read-only data rather than copying it:
//!
//! - the key: the 32-byte BLAKE3 of the embed's blob it was made for
//! - the count of modules, `n`, the embed's, then four zero bytes
//! - `n` entries, module `i`'s at `i`, in the embed's order: the offset of
//!   its cache from the blob's start, then its length, each a `u32`
//! - the caches, each at an offset that is a multiple of 8, in order, zero
//!   bytes between them
//!
//! [`CodeCache::decode`] checks a blob whole before it reads anything from
//! it: its length, the four zero bytes after the count, and every entry's
//! span inside the blob, aligned, nonempty, and after the one before. The
//! bytes between the caches are never read, so it doesn't check them.

use std::fmt;

use deno_core::{JsRuntime, v8};
use thiserror::Error;

use crate::bootstrap::{self, Ops};
use crate::embed::{Embed, EmbedError};
use crate::engine::{Engine, EngineOptions};
use crate::report::report;
use crate::resolver::EMBEDDED_URL_PREFIX;

/// The name of the blob's file, beside the embed's, which the binary's
/// build includes.
pub const CODE_CACHE_FILE: &str = "code_cache.bin";

/// The length of the key, a BLAKE3 hash.
pub const KEY_LEN: usize = blake3::OUT_LEN;

/// The alignment of the blob, and of each cache in it.
pub const ALIGN: usize = 8;

/// The length of the blob's header: the key, the count, and the zero bytes.
const HEADER: usize = KEY_LEN + 2 * WORD;

/// The length of a `u32`.
const WORD: usize = 4;

/// The length of a module's entry: its offset and its length.
const ENTRY: usize = 2 * WORD;

/// Why the code cache couldn't be made, or a blob doesn't decode.
#[derive(Debug, Error)]
pub enum CodeCacheError {
    /// The embed's blob doesn't decode.
    #[error("the embed the code cache is made for doesn't decode: {0}")]
    Embed(#[source] Box<EmbedError>),
    /// The engine wasn't set up with a run's options, so V8 would reject
    /// every cache it made at a run's start.
    #[error(
        "the code cache is made on the engine a run has, its default options, and this one has \
         {0:?}"
    )]
    EngineOptions(EngineOptions),
    /// The process's engine doesn't set the flags of the engine a lazily
    /// loaded script's cache is made for, so V8 would reject the cache in
    /// that engine's runs.
    #[error(
        "the {engine} engine's script cache is made on that engine's flags, and this process's \
         engine has {options:?}"
    )]
    ScriptEngine {
        /// The engine's name.
        engine: &'static str,
        /// The options the process's engine has.
        options: EngineOptions,
    },
    /// The list of residual scripts couldn't be read.
    #[error(
        "failed to read {}, the residual scripts the script cache is made of: {source}",
        path.display()
    )]
    ResidualList {
        /// The list's file.
        path: std::path::PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// The list of residual scripts names one no web extension declares.
    #[error("the residual script {0} isn't one a web extension declares")]
    ResidualUndeclared(String),
    /// A residual script's source couldn't be read.
    #[error("failed to read the residual script {specifier}: {message}")]
    ResidualRead {
        /// Its specifier.
        specifier: String,
        /// Why.
        message: String,
    },
    /// The runtime didn't start from the snapshot.
    #[error("failed to start a runtime from the snapshot to make the code cache: {0}")]
    Runtime(String),
    /// A module didn't compile.
    #[error("{path} doesn't compile, so it has no code cache: {message}")]
    Compile {
        /// The module's URL.
        path: String,
        /// What V8 threw, or that it threw nothing.
        message: String,
    },
    /// V8 made no cache of a module it compiled.
    #[error("V8 made no code cache of {0}")]
    Uncached(String),
    /// The blob is larger than its `u32` offsets name.
    #[error("the code cache is larger than 4 GiB, the most its offsets name")]
    TooLarge,
    /// The blob isn't in the format the module doc gives.
    #[error("the code cache is malformed: {0}")]
    Malformed(&'static str),
    /// The checkout has no `node_modules`, which the build reads the peer
    /// files from.
    #[error(
        "{} doesn't exist: the build reads the files of Gro's peers there to embed their code \
         cache; install the locked dependencies with `npm ci`",
        dir.display()
    )]
    PeersUninstalled {
        /// The missing directory.
        dir: std::path::PathBuf,
    },
    /// A peer file, or a directory the closure reads, couldn't be read.
    #[error(
        "failed to read {}: {source}; install the locked dependencies with `npm ci`",
        path.display()
    )]
    PeerRead {
        /// The file.
        path: std::path::PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// The list of peer files couldn't be read.
    #[error("failed to read {}: {source}", path.display())]
    PeerListRead {
        /// The list's file.
        path: std::path::PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// The list of peer files isn't its shape.
    #[error("{} isn't the list of peer files: {source}", path.display())]
    PeerList {
        /// The list's file.
        path: std::path::PathBuf,
        /// What the parse found.
        source: serde_json::Error,
    },
    /// A peer file's bytes aren't the ones the list pins.
    #[error(
        "{}'s BLAKE3 is {found}, and src/peer_cache.json pins {pinned}: install the locked \
         dependencies with `npm ci`, or, if they changed, pin the list again to the one \
         `cargo test -p gro_runtime pinned_peer_list` prints",
        path.display()
    )]
    PeerPin {
        /// The file.
        path: std::path::PathBuf,
        /// Its BLAKE3, in hex.
        found: String,
        /// The pin, as the list holds it.
        pinned: String,
    },
    /// A peer file isn't UTF-8, so no load hands it a cache.
    #[error("{} isn't UTF-8, so a run would hand it no code cache", path.display())]
    PeerNotUtf8 {
        /// The file.
        path: std::path::PathBuf,
    },
    /// The blob holds another count of modules than the embed it's paired
    /// with.
    #[error("the code cache holds {cache} modules and the embed {embed}")]
    ModuleCount {
        /// The cache's count.
        cache: usize,
        /// The embed's.
        embed: usize,
    },
}

/// The key of the embed's `blob`: its BLAKE3 hash.
#[must_use]
pub fn embed_key(blob: &[u8]) -> [u8; KEY_LEN] {
    *blake3::hash(blob).as_bytes()
}

/// The blobs [`make_code_cache`] makes.
#[derive(Debug)]
pub struct CodeCaches {
    /// The embed's code cache.
    pub embed: Vec<u8>,
    /// The peers' ([`peers`]).
    pub peers: Vec<u8>,
}

/// Makes the code cache of the embed `embed_blob` holds, and the peers' of
/// `peer_sources`.
///
/// A runtime started from `snapshot` on `engine` compiles each module
/// eagerly and serializes its cache: the embed's in its order, keyed by
/// `embed_blob`, then each peer file's at its `gro:peer/` URL.
///
/// # Errors
///
/// Returns why: the engine has options other than a run's, the embed
/// doesn't decode, the runtime didn't start, a module didn't compile or
/// gave no cache, or a blob would be past its offsets.
pub fn make_code_cache(
    engine: Engine,
    snapshot: &'static [u8],
    embed_blob: &[u8],
    peer_sources: &[peers::PeerSource],
) -> Result<CodeCaches, CodeCacheError> {
    check_engine_options(engine.options())?;
    let embed =
        Embed::decode(embed_blob).map_err(|error| CodeCacheError::Embed(Box::new(error)))?;
    let mut runtime = JsRuntime::try_new(deno_core::RuntimeOptions {
        // the list the snapshot was made from, whose ops' places its
        // functions are written by
        extensions: bootstrap::extensions(Ops::Kept, None),
        startup_snapshot: Some(snapshot),
        // as a run's start: the snapshot holds every op's function
        skip_op_registration: true,
        ..Default::default()
    })
    .map_err(|error| CodeCacheError::Runtime(report(&error).to_string()))?;
    let mut caches = Vec::with_capacity(embed.len());
    deno_core::scope!(scope, runtime);
    for module in embed.iter() {
        let (path, code) = module.map_err(|error| CodeCacheError::Embed(Box::new(error)))?;
        let url = format!("{EMBEDDED_URL_PREFIX}{path}");
        caches.push(compile_eagerly(scope, &url, code)?);
    }
    let mut peer_caches = Vec::with_capacity(peer_sources.len());
    for peer in peer_sources {
        let url = format!("{}{}", peers::PEER_URL_PREFIX, peer.path);
        peer_caches.push(compile_eagerly(scope, &url, &peer.code)?);
    }
    Ok(CodeCaches {
        embed: encode(&embed_key(embed_blob), &caches)?,
        peers: peers::encode_peers(peer_sources, &peer_caches)?,
    })
}

/// Fails unless `options` are a run's, the defaults, whose flags V8
/// checks a cache against at every start.
fn check_engine_options(options: &EngineOptions) -> Result<(), CodeCacheError> {
    if options == &EngineOptions::default() {
        Ok(())
    } else {
        Err(CodeCacheError::EngineOptions(options.clone()))
    }
}

/// The code cache of the module `code` at `url`, compiled eagerly in
/// `scope`.
fn compile_eagerly(
    scope: &mut v8::PinScope<'_, '_>,
    url: &str,
    code: &str,
) -> Result<Vec<u8>, CodeCacheError> {
    let fault = |message: &str| CodeCacheError::Compile {
        path: url.to_owned(),
        message: message.to_owned(),
    };
    v8::tc_scope!(let scope, scope);
    let name = v8::String::new(scope, url).ok_or_else(|| fault("its URL is no V8 string"))?;
    let source = v8::String::new(scope, code).ok_or_else(|| fault("its code is no V8 string"))?;
    // a module's origin, as `deno_core` gives one: V8 keys a cache by the
    // source's length and whether it's a module
    let origin = v8::ScriptOrigin::new(
        scope,
        name.into(),
        0,
        0,
        false,
        0,
        None,
        false,
        false,
        true,
        None,
    );
    let mut source = v8::script_compiler::Source::new(source, Some(&origin));
    let Some(module) = v8::script_compiler::compile_module2(
        scope,
        &mut source,
        v8::script_compiler::CompileOptions::EagerCompile,
        v8::script_compiler::NoCacheReason::NoReason,
    ) else {
        let message = scope.exception().map_or_else(
            || "V8 threw nothing".to_owned(),
            |exception| exception.to_rust_string_lossy(scope),
        );
        return Err(fault(&message));
    };
    let cache = module
        .get_unbound_module_script(scope)
        .create_code_cache()
        .ok_or_else(|| CodeCacheError::Uncached(url.to_owned()))?;
    Ok(cache.to_vec())
}

/// Encodes `caches`, each module's in the embed's order, as the blob the
/// module doc gives, keyed by `key`.
///
/// # Errors
///
/// Returns [`CodeCacheError::Malformed`] for an empty cache, which no
/// module has, and [`CodeCacheError::TooLarge`] for a blob past its
/// offsets.
pub fn encode(key: &[u8; KEY_LEN], caches: &[Vec<u8>]) -> Result<Vec<u8>, CodeCacheError> {
    if caches.iter().any(Vec::is_empty) {
        return Err(CodeCacheError::Malformed("a module's cache is empty"));
    }
    let word = |value: usize| u32::try_from(value).map_err(|_| CodeCacheError::TooLarge);
    let mut blob = Vec::new();
    blob.extend_from_slice(key);
    blob.extend_from_slice(&word(caches.len())?.to_le_bytes());
    blob.extend_from_slice(&[0; WORD]);
    let mut offset = HEADER + caches.len() * ENTRY;
    for cache in caches {
        offset = offset.next_multiple_of(ALIGN);
        blob.extend_from_slice(&word(offset)?.to_le_bytes());
        blob.extend_from_slice(&word(cache.len())?.to_le_bytes());
        offset += cache.len();
    }
    word(offset)?;
    blob.reserve(offset - blob.len());
    for cache in caches {
        blob.resize(blob.len().next_multiple_of(ALIGN), 0);
        blob.extend_from_slice(cache);
    }
    Ok(blob)
}

/// A decoded code cache: each module's cache, found by its index in the
/// embed, read in place from the blob.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CodeCache<'a> {
    /// The blob.
    blob: &'a [u8],
    /// The count of modules.
    modules: usize,
}

impl fmt::Debug for CodeCache<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodeCache")
            .field("modules", &self.modules)
            .field("bytes", &self.blob.len())
            .finish()
    }
}

impl<'a> CodeCache<'a> {
    /// Decodes `blob`, checked whole as the module doc says.
    ///
    /// # Errors
    ///
    /// Returns [`CodeCacheError::Malformed`], naming what's wrong.
    pub fn decode(blob: &'a [u8]) -> Result<Self, CodeCacheError> {
        let header = blob
            .get(..HEADER)
            .ok_or(CodeCacheError::Malformed("it's shorter than its header"))?;
        let modules = read_word(header, KEY_LEN);
        if read_word(header, KEY_LEN + WORD) != 0 {
            return Err(CodeCacheError::Malformed("its header's last word isn't 0"));
        }
        let entries_end = modules
            .checked_mul(ENTRY)
            .and_then(|len| len.checked_add(HEADER))
            .filter(|end| *end <= blob.len())
            .ok_or(CodeCacheError::Malformed("it's shorter than its entries"))?;
        let cache = Self { blob, modules };
        let mut previous = entries_end;
        for index in 0..modules {
            let (offset, len) = cache.entry(index);
            if offset < previous {
                return Err(CodeCacheError::Malformed(
                    "a cache starts before the one before it ends",
                ));
            }
            if offset % ALIGN != 0 {
                return Err(CodeCacheError::Malformed("a cache isn't aligned"));
            }
            if len == 0 {
                return Err(CodeCacheError::Malformed("a module's cache is empty"));
            }
            previous = offset
                .checked_add(len)
                .filter(|end| *end <= blob.len())
                .ok_or(CodeCacheError::Malformed("a cache ends past the blob"))?;
        }
        Ok(cache)
    }

    /// The key of the embed it was made for.
    #[must_use]
    pub fn key(&self) -> &'a [u8] {
        &self.blob[..KEY_LEN]
    }

    /// How many modules it holds a cache of.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.modules
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.modules == 0
    }

    /// The cache of the embed's module `index`, if it holds one.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&'a [u8]> {
        if index >= self.modules {
            return None;
        }
        let (offset, len) = self.entry(index);
        self.blob.get(offset..offset + len)
    }

    /// Module `index`'s offset and length, below the count, which
    /// [`Self::decode`] checked fit the blob.
    fn entry(&self, index: usize) -> (usize, usize) {
        let start = HEADER + index * ENTRY;
        (
            read_word(self.blob, start),
            read_word(self.blob, start + WORD),
        )
    }
}

/// The `u32` at `start` in `bytes`, little-endian, `usize::MAX` past them.
fn read_word(bytes: &[u8], start: usize) -> usize {
    bytes
        .get(start..start + WORD)
        .and_then(|word| <[u8; WORD]>::try_from(word).ok())
        .and_then(|word| usize::try_from(u32::from_le_bytes(word)).ok())
        .unwrap_or(usize::MAX)
}

/// Reads the variables of the `testing` feature's report now, once.
///
/// An embedder calls it before it clears its environment, as eval does
/// before anything else reads a variable, so the report reaches an eval's
/// tests with no variable left for the eval's own code.
#[cfg(feature = "testing")]
pub fn read_testing_env() {
    testing::read_env();
}

/// Reads nothing: the `testing` feature's report variables are read only
/// with that feature, which the binary that ships never has.
#[cfg(not(feature = "testing"))]
pub const fn read_testing_env() {}

/// What the loader reports of the code cache, for the tests.
///
/// The tests hold every embedded module a run loads to the cache it was
/// handed, see each file handed a peer's, and each lazily loaded script
/// handed its engine's cache or none: only with the `testing` feature,
/// which only tests enable, and only when the variable `REPORT_ENV` is set,
/// one line to stderr per event. `ENGINE_ENV` names the engine whose
/// script cache the loader hands in place of the run's own, so a test sees
/// V8 reject another engine's.
#[cfg(feature = "testing")]
pub mod testing {
    use std::sync::OnceLock;

    use super::scripts::ScriptEngine;

    /// The variable that turns the report on.
    pub const REPORT_ENV: &str = "GRO_TESTING_CODE_CACHE";

    /// The variable naming the engine whose script cache a run is handed,
    /// by [`ScriptEngine::name`].
    pub const ENGINE_ENV: &str = "GRO_TESTING_SCRIPT_CACHE_ENGINE";

    /// What each report line starts with.
    pub const REPORT_PREFIX: &str = "[gro testing] code cache";

    /// The variables, read once: whether [`REPORT_ENV`] is set, and the
    /// engine [`ENGINE_ENV`] names.
    fn read() -> &'static (bool, Option<ScriptEngine>) {
        static READ: OnceLock<(bool, Option<ScriptEngine>)> = OnceLock::new();
        READ.get_or_init(|| {
            let engine = std::env::var(ENGINE_ENV)
                .ok()
                .and_then(|name| ScriptEngine::from_name(&name));
            (std::env::var_os(REPORT_ENV).is_some(), engine)
        })
    }

    /// Reads the variables, if nothing has yet.
    pub(crate) fn read_env() {
        read();
    }

    /// Whether [`REPORT_ENV`] is set.
    fn enabled() -> bool {
        read().0
    }

    /// The engine [`ENGINE_ENV`] names, whose script cache the loader hands.
    pub(crate) fn engine() -> Option<ScriptEngine> {
        read().1
    }

    /// A lazily loaded script asked for its cache, `handed` whether its
    /// engine's blob held one.
    pub(crate) fn script(specifier: &str, handed: bool) {
        if enabled() {
            let what = if handed { "script" } else { "unscripted" };
            eprintln!("{REPORT_PREFIX} {what} {specifier}");
        }
    }

    /// An embedded module served, `handed` whether with a cache.
    pub(crate) fn served(specifier: &str, handed: bool) {
        if enabled() {
            let what = if handed { "handed" } else { "none" };
            eprintln!("{REPORT_PREFIX} {what} {specifier}");
        }
    }

    /// A module loaded from disk was handed a peer file's cache
    /// ([`super::peers`]).
    pub(crate) fn peer(specifier: &str) {
        if enabled() {
            eprintln!("{REPORT_PREFIX} peer {specifier}");
        }
    }

    /// V8 rejected the cache a module or a lazily loaded script was
    /// handed, and `deno_core` made another.
    pub(crate) fn rejected(specifier: &str) {
        if enabled() {
            eprintln!("{REPORT_PREFIX} rejected {specifier}");
        }
    }
}

pub mod peers;
pub mod scripts;

#[cfg(test)]
mod tests;
