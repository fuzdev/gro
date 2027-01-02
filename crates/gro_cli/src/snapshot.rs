//! The startup snapshot this binary embeds, when built with the `snapshot`
//! feature, with the code cache of its residual web scripts per engine
//! (`gro_runtime::code_cache::scripts`). A build without the feature makes
//! both (`make`).

use gro_runtime::snapshot::{StartupSnapshot, WebScripts};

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

/// Where a build that embeds no snapshot reads `deno_web`'s scripts: the
/// vendored crate in the checkout it was built from.
#[cfg(not(feature = "snapshot"))]
pub fn source_web_scripts() -> WebScripts {
    static SCRIPTS: std::sync::OnceLock<WebScripts> = std::sync::OnceLock::new();
    *SCRIPTS.get_or_init(|| {
        WebScripts::in_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vendor/deno_web"
        ))
    })
}

/// Where this binary reads `deno_web`'s scripts when it starts without a
/// snapshot: [`source_web_scripts`].
#[cfg(not(feature = "snapshot"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the snapshot build's form, the same signature, returns none"
)]
pub fn build_web_scripts() -> Option<WebScripts> {
    Some(source_web_scripts())
}

/// Where this binary reads `deno_web`'s scripts when it starts without a
/// snapshot: nowhere, since a snapshot build always starts from its own. So
/// it makes no [`WebScripts`], and the binary that ships names no path of its
/// build tree and carries no second copy of gro's own JS.
#[cfg(feature = "snapshot")]
pub const fn build_web_scripts() -> Option<WebScripts> {
    None
}
