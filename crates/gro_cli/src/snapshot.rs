//! The startup snapshot this binary embeds, when built with the `snapshot`
//! feature, with the code cache of its residual web scripts per engine
//! (`gro_runtime::code_cache::scripts`), `make-snapshot`, the internal
//! subcommand that writes the snapshot, and `make-script-cache`, the one
//! that writes an engine's cache.

use std::path::Path;

use gro_runtime::code_cache::scripts::{
    ScriptCache, ScriptEngine, ScriptSource, gro_scripts, is_cached,
    make_script_cache as make_blob, read_listed_scripts,
};
use gro_runtime::confine::Confinement;
use gro_runtime::engine::{EngineOptions, init_engine};
use gro_runtime::snapshot::{SNAPSHOT_FILE, StartupSnapshot, WebScripts};

use crate::error::CliError;

/// The snapshot this binary was built with: `snapshot.bin` and `residual.rs`
/// from `fgro make-snapshot`, and each engine's script cache from `fgro
/// make-script-cache`, in the directory `GRO_SNAPSHOT_DIR` names.
#[cfg(feature = "snapshot")]
mod embedded {
    use crate::embed::Aligned;

    pub static SNAPSHOT: &[u8] = include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/snapshot.bin"));
    include!(concat!(env!("GRO_SNAPSHOT_DIR"), "/residual.rs"));

    /// Each engine's script cache, which only the build writes, aligned as
    /// the code caches are: V8 reads it unhardened
    /// (`gro_runtime::code_cache::scripts`).
    pub static SCRIPT_CACHE_RUN: Aligned<
        [u8; include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/script_cache_run.bin")).len()],
    > = Aligned(*include_bytes!(concat!(
        env!("GRO_SNAPSHOT_DIR"),
        "/script_cache_run.bin"
    )));

    pub static SCRIPT_CACHE_EVAL: Aligned<
        [u8; include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/script_cache_eval.bin")).len()],
    > = Aligned(*include_bytes!(concat!(
        env!("GRO_SNAPSHOT_DIR"),
        "/script_cache_eval.bin"
    )));

    pub static SCRIPT_CACHE_EVAL_JIT: Aligned<
        [u8; include_bytes!(concat!(
            env!("GRO_SNAPSHOT_DIR"),
            "/script_cache_eval_jit.bin"
        ))
        .len()],
    > = Aligned(*include_bytes!(concat!(
        env!("GRO_SNAPSHOT_DIR"),
        "/script_cache_eval_jit.bin"
    )));
}

#[cfg(feature = "snapshot")]
pub const STARTUP_SNAPSHOT: Option<StartupSnapshot> = Some(StartupSnapshot {
    bytes: embedded::SNAPSHOT,
    residual_lazy_js: embedded::RESIDUAL_LAZY_JS,
    script_caches: gro_runtime::code_cache::scripts::ScriptCaches {
        run: &embedded::SCRIPT_CACHE_RUN.0,
        eval: &embedded::SCRIPT_CACHE_EVAL.0,
        eval_jit: &embedded::SCRIPT_CACHE_EVAL_JIT.0,
    },
});

#[cfg(not(feature = "snapshot"))]
pub const STARTUP_SNAPSHOT: Option<StartupSnapshot> = None;

/// Where this binary reads `deno_web`'s scripts when it starts without a
/// snapshot: the vendored crate in the checkout it was built from, for a
/// build that embeds no snapshot; never in a snapshot build, which reads
/// none, so the build tree's path isn't baked into the binary that ships.
#[cfg(not(feature = "snapshot"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the snapshot build's form, the same signature, returns none"
)]
pub fn build_web_scripts() -> Option<WebScripts> {
    static SCRIPTS: std::sync::OnceLock<WebScripts> = std::sync::OnceLock::new();
    Some(*SCRIPTS.get_or_init(|| {
        WebScripts::in_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/deno_web"
        ))
    }))
}

/// Where this binary reads `deno_web`'s scripts when it starts without a
/// snapshot: nowhere, since a snapshot build always starts from its own.
#[cfg(feature = "snapshot")]
pub const fn build_web_scripts() -> Option<WebScripts> {
    None
}

/// Writes `snapshot.bin` and `residual.rs` into `dir`, creating it first so an
/// unwritable directory fails before the snapshot is built, reading
/// `deno_web`'s scripts from `web_scripts`, the vendored crate's directory.
///
/// # Errors
///
/// Returns why the directory, the engine, or the snapshot failed.
pub fn make_snapshot(web_scripts: &str, dir: &Path) -> Result<(), CliError> {
    std::fs::create_dir_all(dir).map_err(|source| CliError::OutputDir {
        path: dir.to_owned(),
        source,
    })?;
    // the engine `gro run` sets up
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default())?;
    // the xtask's stamp decides when to rerun
    gro_runtime::snapshot::make_snapshot(engine, WebScripts::in_dir(web_scripts))?.write_to(dir)?;
    Ok(())
}

/// Writes `engine`'s code cache of the snapshot's residual web scripts, and
/// for a run's engine gro's own scripts, the fetch classes' and the builtins'
/// backing templates, into `dir`, creating it first: made on that engine's
/// flags, set up here, by a runtime started from the startup snapshot this
/// binary embeds or, for a binary that embeds none, from the `snapshot.bin`
/// `make-snapshot` wrote into `dir`, its scripts the ones its table holds or
/// `residual.txt` there names, read from the build tree as such a binary reads
/// them, and gro's own scripts, which its own table or a source start's holds
/// (`gro_runtime::code_cache::scripts`). The file is left as it is when it
/// holds the bytes already.
///
/// A binary that embeds a snapshot then holds its own cache for `engine`
/// to the one it made: keyed by its entries, and the same bytes.
///
/// # Errors
///
/// Returns why the directory, the snapshot's or the list's read, a
/// script's source, the engine, the cache, or the file failed, or the
/// embedded cache's difference.
pub fn make_script_cache(engine: ScriptEngine, dir: &Path) -> Result<(), CliError> {
    std::fs::create_dir_all(dir).map_err(|source| CliError::OutputDir {
        path: dir.to_owned(),
        source,
    })?;
    let set_up = init_engine(Confinement::Unconfined, &engine.options())?;
    let (snapshot, scripts) = if let Some(snapshot) = STARTUP_SNAPSHOT {
        let table = snapshot.residual_lazy_js;
        let mut scripts: Vec<ScriptSource> = table
            .iter()
            .filter(|(specifier, _)| is_cached(specifier))
            .map(|(specifier, code)| ScriptSource {
                specifier: (*specifier).to_owned(),
                code: (*code).to_owned(),
            })
            .collect();
        scripts.extend(gro_scripts(engine, Some(table)));
        (snapshot.bytes, scripts)
    } else {
        let path = dir.join(SNAPSHOT_FILE);
        let bytes =
            std::fs::read(&path).map_err(|source| CliError::CodeCacheSnapshot { path, source })?;
        // held for the rest of the process, as an embedded one is
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let mut scripts = read_listed_scripts(dir, build_web_scripts())?;
        scripts.extend(gro_scripts(engine, None));
        (bytes, scripts)
    };
    let made = make_blob(set_up, engine, snapshot, &scripts)?;
    let file = dir.join(engine.file());
    if std::fs::read(&file).ok().as_deref() != Some(&made[..]) {
        std::fs::write(&file, &made).map_err(|source| CliError::EmbedWrite {
            path: file.clone(),
            source,
        })?;
    }
    if let Some(snapshot) = STARTUP_SNAPSHOT {
        let own = snapshot.script_caches.get(engine);
        if !ScriptCache::decode(own)?.is_keyed() {
            return Err(CliError::CodeCacheUnkeyed);
        }
        if own != &made[..] {
            return Err(CliError::CodeCacheStale);
        }
    }
    Ok(())
}
