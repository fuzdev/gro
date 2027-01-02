//! Gro's own library as this binary embeds it, when built with the
//! `snapshot` feature (`gro_runtime::embed`), with the code cache of its
//! modules (`gro_runtime::code_cache`) and of the peer files they load
//! (`gro_runtime::code_cache::peers`), and the copy a run is handed
//! ([`load_embed`]). A build without the feature makes all three (`make`).

#[cfg(feature = "snapshot")]
use gro_runtime::code_cache::CodeCache;
#[cfg(feature = "snapshot")]
use gro_runtime::code_cache::peers::PeerCache;
use gro_runtime::embed::{Embed, EmbedError};

/// Its contents aligned as the code cache's spans are
/// (`gro_runtime::code_cache::ALIGN`), so V8 reads each cache where it lies
/// rather than copying it.
#[cfg(feature = "snapshot")]
#[repr(C, align(8))]
pub struct Aligned<T>(pub T);

#[cfg(feature = "snapshot")]
const _: () = assert!(align_of::<Aligned<u8>>() == gro_runtime::code_cache::ALIGN);

/// The blobs `fgro make-embed` wrote, in the directory `GRO_SNAPSHOT_DIR`
/// names: arrays, not references to them, so the binary holds no pointer
/// to either for its loader to relocate at every start.
#[cfg(feature = "snapshot")]
mod embedded {
    use super::Aligned;

    pub static EMBED: [u8; include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/embed.bin")).len()] =
        *include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/embed.bin"));

    /// The code cache, which only the build writes: V8 reads it unhardened,
    /// so no other bytes reach it (`gro_runtime::code_cache`).
    pub static CODE_CACHE: Aligned<
        [u8; include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/code_cache.bin")).len()],
    > = Aligned(*include_bytes!(concat!(
        env!("GRO_SNAPSHOT_DIR"),
        "/code_cache.bin"
    )));

    /// The peer files' code cache, which only the build writes, as the
    /// embed's (`gro_runtime::code_cache::peers`).
    pub static PEER_CACHE: Aligned<
        [u8; include_bytes!(concat!(env!("GRO_SNAPSHOT_DIR"), "/peer_cache.bin")).len()],
    > = Aligned(*include_bytes!(concat!(
        env!("GRO_SNAPSHOT_DIR"),
        "/peer_cache.bin"
    )));
}

/// The checkout's `src/` directory this binary was built from, which a
/// build that embeds no blob makes its copy from: never in a snapshot
/// build, so the build tree's path isn't baked into the binary that ships.
#[cfg(not(feature = "snapshot"))]
const BUILD_SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src");

/// Gro's library for a run, the `gro_runtime::embed::LoadEmbed` `gro`
/// hands the runtime, which calls it the first time the run names the
/// library: the blob this binary embeds, decoded, paired with its code
/// cache and the peer files'; or, for a build that embeds none, the one
/// the checkout's `src/` it was built from makes now, with no code cache,
/// as such a build reads `deno_web`'s sources from its build tree too.
/// Neither cache's key is checked here, at every start: the build made the
/// three as a set, and `cargo xtask build --verify` finds in the binary the
/// ones it makes again.
///
/// # Errors
///
/// Returns why the blob or a code cache doesn't decode, or the build
/// tree's copy couldn't be made.
#[cfg(feature = "snapshot")]
pub fn load_embed() -> Result<Embed<'static>, EmbedError> {
    Ok(Embed::decode(&embedded::EMBED)?
        .with_code_cache(CodeCache::decode(&embedded::CODE_CACHE.0)?)?
        .with_peer_cache(PeerCache::decode(&embedded::PEER_CACHE.0)?))
}

/// See the snapshot build's `load_embed`.
///
/// # Errors
///
/// Returns why the build tree's copy couldn't be made or decoded.
#[cfg(not(feature = "snapshot"))]
pub fn load_embed() -> Result<Embed<'static>, EmbedError> {
    let blob = gro_runtime::embed::make_embed(std::path::Path::new(BUILD_SRC))?;
    // held for the rest of the process, as the embedded blob is: a run
    // loads it once
    Embed::decode(Box::leak(blob.into_boxed_slice()))
}
