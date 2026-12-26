//! The load of a web script after a run has started: a script of
//! `deno_web`'s that no snapshot holds, or the fetch classes'
//! (`js/fetch_classes.js`), compiled and run once for the bootstrap's `load`
//! (`js/bootstrap.js`), which keeps what it returns.
//!
//! A script is the body of a function of one parameter, `__bootstrap`,
//! called with the bootstrap object, whose value is the script's exports.
//! [`compile`] is the one way gro compiles one, here and where the build
//! makes the scripts' code cache (`crate::code_cache::scripts`), so the
//! cache fits what a run compiles.
//!
//! **What stops a load goes on as it is.** The script's top level runs on the
//! stack of the program's use, and can reach the program's code (a setter on
//! `Object.prototype` it assigns through). [`op_gro_load_script`] catches
//! nothing, so what that code throws reaches the program's `catch` as thrown,
//! read by nobody, and a termination (eval's limits, the report of an
//! uncaught error) goes on stopping the run. Nothing is kept of a load that
//! ends early, and the next one runs the script from its start.
//!
//! `deno_core` still loads the scripts the bootstrap runs, since a snapshot
//! keeps the source of the ones `deno_core` ran and its maker embeds the rest
//! (`crate::snapshot`), and the builtins' backing scripts
//! (`crate::bootstrap`). Its loader also makes every op with a fast call
//! again at a run's first load, which this one doesn't: a script loaded here
//! calls the ops as the snapshot holds them, as the scripts in the snapshot
//! do.
//!
//! It carries no authority: it runs only the binary's own scripts, found by
//! name in [`WebScriptSources`], for a caller no program's code reaches.

use std::borrow::Cow;

use deno_core::error::ModuleLoaderError as JsErrorBox;
use deno_core::{op2, v8};

use crate::bootstrap::template::WRAP_OPEN;
use crate::code_cache::scripts::ScriptCache;
use crate::host::native::op_state;
use crate::snapshot::WebScripts;

/// The parameter a script's body is compiled with.
const BOOTSTRAP_PARAMETER: &str = "__bootstrap";

/// Where a run finds the scripts it loads, put in the runtime's `OpState`
/// before the bootstrap's start.
#[derive(Debug, Clone, Copy)]
pub struct WebScriptSources {
    /// The scripts the binary embeds, `(specifier, source)`, sorted by
    /// specifier.
    pub table: &'static [(&'static str, &'static str)],
    /// `deno_web`'s on disk, for a start without a snapshot, whose table
    /// holds none of them.
    pub files: Option<WebScripts>,
    /// The scripts' code cache for the run's engine, undecoded, empty for
    /// none.
    pub cache: &'static [u8],
}

impl WebScriptSources {
    /// The source of the script `specifier`, or `None` for one the run has
    /// none of.
    fn source(&self, specifier: &str) -> Option<Cow<'static, str>> {
        let embedded = self
            .table
            .binary_search_by(|(name, _)| (*name).cmp(specifier))
            .ok()
            .and_then(|index| self.table.get(index));
        match embedded {
            Some((_, source)) => Some(Cow::Borrowed(*source)),
            None => self.files?.read(specifier).map(Cow::Owned),
        }
    }
}

/// How [`compile`] compiles a script.
#[derive(Debug, Clone, Copy)]
pub enum Compile<'a> {
    /// Each function as it's first called, but for those V8 compiles with
    /// what's around them.
    Lazily,
    /// Every function at once.
    Eagerly,
    /// From a code cache, or lazily when V8 rejects it.
    Cached(&'a [u8]),
}

/// A script [`compile`] compiled.
#[derive(Debug)]
pub struct Compiled<'s> {
    /// The function whose body the script is.
    pub function: v8::Local<'s, v8::Function>,
    /// Whether V8 rejected the code cache it was handed.
    #[cfg(any(test, feature = "testing"))]
    pub is_cache_rejected: bool,
}

/// Compiles the script `specifier` with `source`, wrapped as a function's body
/// unless it is one, or returns `None` with V8's error thrown.
///
/// A borrowed source that is a function's body already is V8's to read where
/// it is, so V8's heap holds no copy.
pub fn compile<'s>(
    scope: &v8::PinScope<'s, '_>,
    specifier: &str,
    source: Cow<'static, str>,
    how: Compile<'_>,
) -> Option<Compiled<'s>> {
    let body = if source.starts_with(WRAP_OPEN) {
        match source {
            Cow::Borrowed(source) if source.is_ascii() => {
                v8::String::new_external_onebyte_static(scope, source.as_bytes())
            }
            source => v8::String::new(scope, &source),
        }
    } else {
        v8::String::new(scope, &deno_core::wrap_lazy_ext_script(&source))
    }?;
    let name = v8::String::new(scope, specifier)?;
    let parameter = v8::String::new(scope, BOOTSTRAP_PARAMETER)?;
    // a classic script's: V8 keys a code cache by the source's length and the
    // origin's options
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
    let (mut source, options) = match how {
        Compile::Lazily => (
            v8::script_compiler::Source::new(body, Some(&origin)),
            v8::script_compiler::CompileOptions::NoCompileOptions,
        ),
        Compile::Eagerly => (
            v8::script_compiler::Source::new(body, Some(&origin)),
            v8::script_compiler::CompileOptions::EagerCompile,
        ),
        Compile::Cached(cache) => (
            v8::script_compiler::Source::new_with_cached_data(
                body,
                Some(&origin),
                v8::CachedData::new(cache),
            ),
            v8::script_compiler::CompileOptions::ConsumeCodeCache,
        ),
    };
    let function = v8::script_compiler::compile_function(
        scope,
        &mut source,
        &[parameter],
        &[],
        options,
        v8::script_compiler::NoCacheReason::NoReason,
    )?;
    #[cfg(any(test, feature = "testing"))]
    let is_cache_rejected = source
        .get_cached_data()
        .is_some_and(v8::CachedData::rejected);
    Some(Compiled {
        function,
        #[cfg(any(test, feature = "testing"))]
        is_cache_rejected,
    })
}

/// Runs the web script `specifier` with `bootstrap`, the bootstrap object, and
/// returns its exports. What stops it, its own throw or a termination, is
/// left as it is for the caller.
///
/// Each call runs the script: the bootstrap's `load` keeps its exports, and
/// refuses a script's load inside its own.
///
/// # Errors
///
/// An `Error` for a script the run has no source of, which no script names.
// reentrant: the script calls ops, this one among them
#[op2(reentrant)]
pub fn op_gro_load_script<'s>(
    scope: &v8::PinScope<'s, '_>,
    specifier: v8::Local<'s, v8::String>,
    bootstrap: v8::Local<'s, v8::Object>,
) -> Result<v8::Local<'s, v8::Value>, JsErrorBox> {
    // owned: an op's borrowed string is a buffer in its frame, which would hold
    // 8 KiB of the stack while the script runs
    let specifier = specifier.to_rust_string_lossy(scope);
    let sources = op_state(scope)
        .borrow()
        .try_borrow::<WebScriptSources>()
        .copied();
    let source = sources
        .and_then(|sources| sources.source(&specifier))
        .ok_or_else(|| JsErrorBox::generic(format!("the binary holds no script {specifier}")))?;
    let cache = sources
        .and_then(|sources| ScriptCache::decode(sources.cache).ok())
        .and_then(|cache| cache.find(&specifier, &source));
    #[cfg(feature = "testing")]
    crate::code_cache::testing::script(&specifier, cache.is_some());
    let how = cache.map_or(Compile::Lazily, Compile::Cached);
    let exports = compile(scope, &specifier, source, how).and_then(|compiled| {
        #[cfg(feature = "testing")]
        if compiled.is_cache_rejected {
            crate::code_cache::testing::rejected(&specifier);
        }
        let undefined = v8::undefined(scope).into();
        compiled
            .function
            .call(scope, undefined, &[bootstrap.into()])
    });
    // with none, what's returned is dropped for the pending throw or stop
    Ok(exports.unwrap_or_else(|| v8::undefined(scope).into()))
}
