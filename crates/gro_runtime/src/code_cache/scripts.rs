//! The lazily loaded scripts' code cache: V8's bytecode of each script
//! `deno_core` loads after a run has started, made at build time beside the
//! embed's ([`super`]), one blob per engine.
//!
//! The scripts are the snapshot's residual web scripts, the ones of
//! `deno_webidl` and `deno_web` it doesn't carry ([`is_cached`]), each one
//! a run can load, since the runtime declares no other
//! (`crate::snapshot::DENO_WEB_SCRIPTS`), which a run's first
//! `core.loadExtScript` of each compiles (`deno_core`'s `load_ext_script`):
//! the source wrapped as the body of a function of one parameter,
//! `__bootstrap`, compiled by `compile_function` at an origin named by its
//! specifier. Before it compiles, `deno_core` asks the loader for a cache
//! (`ModuleLoader::get_code_cache`), and the loader hands one only when the
//! run's engine has a blob and an entry of the blob matches the script by
//! its specifier and the BLAKE3 of its source ([`ScriptCache::find`]):
//! anything unmatched compiles from its source.
//!
//! A builtin's backing script loads through the same path. Every row's
//! script is one of two templates (`bootstrap/template.rs`), so a run's
//! blob holds a cache of each template once, compiled under
//! `bootstrap::BACKING_PREFIX`, the start of every backing script's name and no
//! script's whole name, and the loader hands a script named with that
//! prefix, a row's or an instance's, the cache of its source
//! ([`ScriptCache::find`]). The cache carries no name a run reads: V8 gives
//! the script it deserializes the name of the origin it's compiled at, the
//! row's or the instance's, which is how the namespace op knows the row
//! (`host/native.rs`), so no row's script is served another's namespace,
//! and were the name kept it would be no row's, and the op would refuse
//! it. Only a run's blob holds them, and the cache of the fetch classes'
//! script, which is found by its own name: an eval imports no builtin and has
//! no `Response` ([`ScriptEngine::caches_gro_scripts`]).
//!
//! [`make_script_cache`] makes a blob in a process of its own, set up with
//! the flags of the engine it is for ([`ScriptEngine`]): V8 rejects a cache
//! made under other flags, and a run (`gro run` and a command of Gro's),
//! eval, and eval with `--jit` each set others. A runtime started from the
//! startup snapshot the binary embeds compiles each script as
//! `load_ext_script` does, lazily, so the cache holds the functions V8
//! compiles before the first call and none it would compile later, and
//! serializes it. A cache compiled eagerly would hold every function and
//! cost several times the bytes, past the binary's size budgets. The fetch
//! classes' script alone is small enough, and is compiled eagerly: a run that
//! makes a `Response` calls much of it, and compiling that as it is called
//! costs more than reading it all. A run that only looks at `Response` pays
//! for the reading. The bytes are a function of the sources, the snapshot,
//! V8, and the engine's flags.
//!
//! **Not a protection.** As the embed's cache, the blobs carry the binary's
//! own trust: only the build writes them, and V8 reads them unhardened. The
//! match by specifier and hash keeps a cache beside the source it was made
//! from, so a blob made for other sources is never deserialized; the
//! sources are the binary's own as well.
//!
//! A blob is in the peers' format ([`super::peers`]), each entry's hash the
//! BLAKE3 of the script's specifier, a NUL, and its source as `deno_core`
//! hands it to the loader ([`script_hash`]), its length the source's.

use std::path::Path;

use deno_core::{JsRuntime, v8};

use super::CodeCacheError;
use super::peers::{HashedEntry, PeerCache, encode_hashed};
use crate::bootstrap::{self, BACKING_PREFIX, FETCH_CLASSES_SPECIFIER, Ops};
use crate::confine::Jit;
use crate::engine::{Engine, EngineOptions};
use crate::report::report;
use crate::snapshot::{RESIDUAL_LIST_FILE, WebScripts};

/// The parameter `deno_core` compiles a lazily loaded script's body with,
/// which it calls with its bootstrap object.
const BOOTSTRAP_PARAMETER: &str = "__bootstrap";

/// The prefix of a script's source `deno_core` compiles as it is, wrapped
/// already; any other it wraps first (`deno_core::wrap_lazy_ext_script`).
const WRAPPED_PREFIX: &str = "\"use strict\"; return (";

/// The engines a run or an eval sets up, each of which a blob is made for:
/// V8 hashes its flags into a cache and rejects one made under others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptEngine {
    /// `gro run`'s and a command of Gro's: the JIT on.
    Run,
    /// Eval's by default: jitless, code generation from strings off.
    Eval,
    /// Eval's with `--jit`: the JIT on, code generation from strings off.
    EvalJit,
}

impl ScriptEngine {
    /// Every engine, in the order the build makes their blobs.
    pub const ALL: [Self; 3] = [Self::Run, Self::Eval, Self::EvalJit];

    /// Its name, as `make-script-cache` takes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Eval => "eval",
            Self::EvalJit => "eval-jit",
        }
    }

    /// The engine `name` names, if one does.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|engine| engine.name() == name)
    }

    /// The name of its blob's file, beside the embed's.
    #[must_use]
    pub const fn file(self) -> &'static str {
        match self {
            Self::Run => "script_cache_run.bin",
            Self::Eval => "script_cache_eval.bin",
            Self::EvalJit => "script_cache_eval_jit.bin",
        }
    }

    /// Whether its blob holds gro's own scripts ([`gro_scripts`]): a run's
    /// alone, since an eval imports no builtin and has no fetch classes.
    #[must_use]
    pub const fn caches_gro_scripts(self) -> bool {
        matches!(self, Self::Run)
    }

    /// The options its engine is set up with.
    #[must_use]
    pub fn options(self) -> EngineOptions {
        match self {
            Self::Run => EngineOptions::default(),
            Self::Eval => crate::eval::engine_options(Jit::Off),
            Self::EvalJit => crate::eval::engine_options(Jit::On),
        }
    }

    /// The engine whose V8 flags `options` set, if one's are: the flags
    /// alone decide, since V8 hashes nothing else of the options into a
    /// cache (a locale is ICU's).
    #[must_use]
    pub fn of(options: &EngineOptions) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|engine| engine.options().v8_flags() == options.v8_flags())
    }
}

/// Each engine's blob as a binary embeds it, undecoded: empty for an
/// engine it has none for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptCaches {
    /// [`ScriptEngine::Run`]'s.
    pub run: &'static [u8],
    /// [`ScriptEngine::Eval`]'s.
    pub eval: &'static [u8],
    /// [`ScriptEngine::EvalJit`]'s.
    pub eval_jit: &'static [u8],
}

impl ScriptCaches {
    /// No blob for any engine.
    pub const NONE: Self = Self {
        run: &[],
        eval: &[],
        eval_jit: &[],
    };

    /// `engine`'s blob, empty for none.
    #[must_use]
    pub const fn get(self, engine: ScriptEngine) -> &'static [u8] {
        match engine {
            ScriptEngine::Run => self.run,
            ScriptEngine::Eval => self.eval,
            ScriptEngine::EvalJit => self.eval_jit,
        }
    }
}

/// A script as `deno_core` hands its source to the loader: its specifier,
/// and its source, wrapped or not.
#[derive(Debug)]
pub struct ScriptSource {
    /// Its specifier, such as `ext:deno_web/06_streams.js`.
    pub specifier: String,
    /// Its source.
    pub code: String,
}

/// The prefixes of the web extensions' scripts, `deno_webidl`'s and
/// `deno_web`'s.
const WEB_SCRIPT_PREFIXES: [&str; 2] = ["ext:deno_webidl/", "ext:deno_web/"];

/// Whether the build caches the residual script `specifier` by its own
/// source: a web extension's.
///
/// A run can load each of those, since the runtime declares no other
/// (`crate::snapshot::DENO_WEB_SCRIPTS`). Gro's own scripts are cached
/// apart ([`gro_scripts`]).
#[must_use]
pub fn is_cached(specifier: &str) -> bool {
    WEB_SCRIPT_PREFIXES
        .iter()
        .any(|prefix| specifier.starts_with(prefix))
}

/// The residual web scripts `<dir>/residual.txt` names that the build
/// caches ([`is_cached`]), each read from its file on the build machine.
///
/// `deno_web`'s are read in `web_scripts`: with none, `deno_web` declares
/// no script, and each it lists is undeclared.
///
/// That's where a runtime with no snapshot reads the web extensions'
/// sources, so it's what a binary that embeds no snapshot makes its script
/// caches of (`crate::snapshot::RESIDUAL_LIST_FILE`).
///
/// # Errors
///
/// Returns why the list or a script couldn't be read, or names a script no
/// web extension declares.
pub fn read_listed_scripts(
    dir: &Path,
    web_scripts: Option<WebScripts>,
) -> Result<Vec<ScriptSource>, CodeCacheError> {
    let path = dir.join(RESIDUAL_LIST_FILE);
    let list = std::fs::read_to_string(&path)
        .map_err(|source| CodeCacheError::ResidualList { path, source })?;
    let extensions = bootstrap::extensions(Ops::Kept, web_scripts);
    let mut scripts = Vec::new();
    for specifier in list.lines().filter(|specifier| is_cached(specifier)) {
        let file = extensions
            .iter()
            .flat_map(|extension| extension.lazy_loaded_js_files.iter())
            .find(|file| file.specifier == specifier)
            .ok_or_else(|| CodeCacheError::ResidualUndeclared(specifier.to_owned()))?;
        let code = file.load().map_err(|error| CodeCacheError::ResidualRead {
            specifier: specifier.to_owned(),
            message: error.to_string(),
        })?;
        scripts.push(ScriptSource {
            specifier: specifier.to_owned(),
            code: code.as_str().to_owned(),
        });
    }
    Ok(scripts)
}

/// Gro's own lazily loaded scripts that `engine`'s blob caches.
///
/// They are the builtins' backing templates, each named
/// `bootstrap::BACKING_PREFIX`, under which the build compiles it, and the
/// fetch classes' script, under its own name.
///
/// None for an engine that loads none of them
/// ([`ScriptEngine::caches_gro_scripts`]), and otherwise each distinct text
/// among the backing scripts of `table`, in its order, then the fetch
/// classes'.
///
/// `table` is a snapshot's table of residual lazy scripts, a binary's own;
/// with none, the table a runtime that starts without a snapshot makes,
/// which holds the same texts.
#[must_use]
pub fn gro_scripts(engine: ScriptEngine, table: Option<&[(&str, &str)]>) -> Vec<ScriptSource> {
    if !engine.caches_gro_scripts() {
        return Vec::new();
    }
    let table = table.unwrap_or_else(|| bootstrap::source_residual_scripts());
    let mut scripts: Vec<ScriptSource> = Vec::new();
    for (_, code) in table
        .iter()
        .filter(|(specifier, _)| specifier.starts_with(BACKING_PREFIX))
    {
        if !scripts.iter().any(|template| template.code == *code) {
            scripts.push(ScriptSource {
                specifier: BACKING_PREFIX.to_owned(),
                code: (*code).to_owned(),
            });
        }
    }
    scripts.extend(
        table
            .iter()
            .filter(|(specifier, _)| *specifier == FETCH_CLASSES_SPECIFIER)
            .map(|(specifier, code)| ScriptSource {
                specifier: (*specifier).to_owned(),
                code: (*code).to_owned(),
            }),
    );
    scripts
}

/// The hash a blob's entry holds of the script `specifier` with `source`:
/// the BLAKE3 of the specifier, a NUL, which no specifier holds, and the
/// source.
#[must_use]
pub fn script_hash(specifier: &str, source: &str) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(specifier.as_bytes());
    hasher.update(&[0]);
    hasher.update(source.as_bytes());
    hasher.finalize()
}

/// A decoded blob, read in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptCache<'a>(PeerCache<'a>);

impl<'a> ScriptCache<'a> {
    /// Decodes `blob`, its shape checked whole, its key not, as the peers'
    /// ([`PeerCache::decode`]).
    ///
    /// # Errors
    ///
    /// Returns [`CodeCacheError::Malformed`], naming what's wrong.
    pub fn decode(blob: &'a [u8]) -> Result<Self, CodeCacheError> {
        PeerCache::decode(blob).map(Self)
    }

    /// Whether its caches are keyed by its entries, which
    /// `make-script-cache` checks of the blob a binary embeds.
    #[must_use]
    pub fn is_keyed(&self) -> bool {
        self.0.is_keyed()
    }

    /// The cache of the script `specifier` whose source is `source`, byte
    /// for byte, if the build compiled one: hashed only when an entry has
    /// the source's length. A backing script, named with
    /// `bootstrap::BACKING_PREFIX`, is found by its source alone, as the prefix's,
    /// the name its template's cache was compiled under
    /// ([`gro_scripts`]).
    #[must_use]
    pub fn find(&self, specifier: &str, source: &str) -> Option<&'a [u8]> {
        let specifier = if specifier.starts_with(BACKING_PREFIX) {
            BACKING_PREFIX
        } else {
            specifier
        };
        self.0
            .find_hashed(source.len(), || script_hash(specifier, source))
    }

    /// How many scripts it holds a cache of.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Makes `engine`'s blob of `scripts`, each compiled by a runtime started
/// from `snapshot` on `set_up`, the process's engine, which must set
/// `engine`'s flags.
///
/// # Errors
///
/// Returns why: the process's engine sets other flags, the runtime didn't
/// start, a script didn't compile or gave no cache, or the blob would be
/// past its offsets.
pub fn make_script_cache(
    set_up: Engine,
    engine: ScriptEngine,
    snapshot: &'static [u8],
    scripts: &[ScriptSource],
) -> Result<Vec<u8>, CodeCacheError> {
    if ScriptEngine::of(set_up.options()) != Some(engine) {
        return Err(CodeCacheError::ScriptEngine {
            engine: engine.name(),
            options: set_up.options().clone(),
        });
    }
    let mut runtime = JsRuntime::try_new(deno_core::RuntimeOptions {
        // the list the snapshot was made from, as a run's start
        extensions: bootstrap::extensions(Ops::Kept, None),
        startup_snapshot: Some(snapshot),
        skip_op_registration: true,
        ..Default::default()
    })
    .map_err(|error| CodeCacheError::Runtime(report(&error).to_string()))?;
    let mut caches = Vec::with_capacity(scripts.len());
    let mut entries: Vec<HashedEntry> = Vec::with_capacity(scripts.len());
    deno_core::scope!(scope, runtime);
    for script in scripts {
        caches.push(compile(scope, &script.specifier, &script.code)?);
        entries.push(HashedEntry {
            hash: *script_hash(&script.specifier, &script.code).as_bytes(),
            len: script.code.len(),
            text: String::new(),
        });
    }
    encode_hashed(&entries, &caches)
}

/// The code cache of the script `specifier` with `code`, compiled in
/// `scope` as `deno_core`'s `load_ext_script` compiles it: wrapped unless it
/// is already, the body of a function of [`BOOTSTRAP_PARAMETER`], at a
/// classic script's origin named by the specifier, lazily, but for the fetch
/// classes', whose every function the cache holds.
fn compile(
    scope: &mut v8::PinScope<'_, '_>,
    specifier: &str,
    code: &str,
) -> Result<Vec<u8>, CodeCacheError> {
    let fault = |message: &str| CodeCacheError::Compile {
        path: specifier.to_owned(),
        message: message.to_owned(),
    };
    let wrapped;
    let body = if code.starts_with(WRAPPED_PREFIX) {
        code
    } else {
        wrapped = deno_core::wrap_lazy_ext_script(code);
        &wrapped
    };
    let options = if specifier == FETCH_CLASSES_SPECIFIER {
        v8::script_compiler::CompileOptions::EagerCompile
    } else {
        v8::script_compiler::CompileOptions::NoCompileOptions
    };
    v8::tc_scope!(let scope, scope);
    let name =
        v8::String::new(scope, specifier).ok_or_else(|| fault("its specifier is no V8 string"))?;
    let source = v8::String::new(scope, body).ok_or_else(|| fault("its code is no V8 string"))?;
    let parameter = v8::String::new(scope, BOOTSTRAP_PARAMETER)
        .ok_or_else(|| fault("the parameter's name is no V8 string"))?;
    // the origin `load_ext_script` gives: V8 keys a cache by the source's
    // length and the origin's options
    let origin = v8::ScriptOrigin::new(
        scope,
        name.into(),
        0,
        0,
        false,
        -1,
        None,
        false,
        false,
        false,
        None,
    );
    let mut source = v8::script_compiler::Source::new(source, Some(&origin));
    let Some(function) = v8::script_compiler::compile_function(
        scope,
        &mut source,
        &[parameter],
        &[],
        options,
        v8::script_compiler::NoCacheReason::NoReason,
    ) else {
        let message = scope.exception().map_or_else(
            || "V8 threw nothing".to_owned(),
            |exception| exception.to_rust_string_lossy(scope),
        );
        return Err(fault(&message));
    };
    let cache = function
        .create_code_cache()
        .ok_or_else(|| CodeCacheError::Uncached(specifier.to_owned()))?;
    Ok(cache.to_vec())
}

#[cfg(test)]
mod tests;
