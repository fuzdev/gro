//! Gro's own library as this binary embeds it, when built with the
//! `snapshot` feature (`gro_runtime::embed`), with the code cache of its
//! modules (`gro_runtime::code_cache`) and of the peer files they load
//! (`gro_runtime::code_cache::peers`), the copy a run is handed
//! ([`load_embed`]), and `make-embed`, the internal subcommand that writes
//! all three.

use std::path::Path;

use gro_runtime::code_cache::peers::{PEER_CACHE_FILE, PeerCache, read_peer_sources};
use gro_runtime::code_cache::{CODE_CACHE_FILE, CodeCache, CodeCaches, embed_key, make_code_cache};
use gro_runtime::confine::Confinement;
#[cfg(test)]
use gro_runtime::embed::EmbedContents;
use gro_runtime::embed::{EMBED_FILE, Embed, EmbedError, make_embed as make_blob};
use gro_runtime::engine::{EngineOptions, init_engine};
use gro_runtime::snapshot::SNAPSHOT_FILE;

use crate::error::CliError;
use crate::snapshot::STARTUP_SNAPSHOT;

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

/// The blob this binary was built with, undecoded: none without the
/// `snapshot` feature.
#[cfg(feature = "snapshot")]
pub const EMBEDDED_LIB: Option<&[u8]> = Some(&embedded::EMBED);

#[cfg(not(feature = "snapshot"))]
pub const EMBEDDED_LIB: Option<&[u8]> = None;

/// The code cache of [`EMBEDDED_LIB`]'s modules this binary was built
/// with, undecoded: none without the `snapshot` feature.
#[cfg(feature = "snapshot")]
pub const EMBEDDED_CODE_CACHE: Option<&[u8]> = Some(&embedded::CODE_CACHE.0);

#[cfg(not(feature = "snapshot"))]
pub const EMBEDDED_CODE_CACHE: Option<&[u8]> = None;

/// The code cache of the peer files [`EMBEDDED_LIB`]'s modules load this
/// binary was built with, undecoded: none without the `snapshot` feature.
#[cfg(feature = "snapshot")]
pub const EMBEDDED_PEER_CACHE: Option<&[u8]> = Some(&embedded::PEER_CACHE.0);

#[cfg(not(feature = "snapshot"))]
pub const EMBEDDED_PEER_CACHE: Option<&[u8]> = None;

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
/// Neither cache's key is checked here, at every start, but by
/// `make-embed` ([`check_own_code_caches`]).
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
    let blob = make_blob(Path::new(BUILD_SRC))?;
    // held for the rest of the process, as the embedded blob is: a run
    // loads it once
    Embed::decode(Box::leak(blob.into_boxed_slice()))
}

/// Writes the blob of the modules `<src>/embed.json` embeds, read from
/// `<src>/lib`, into `dir` as `embed.bin`, creating `dir` first, with the
/// code cache of its modules as `code_cache.bin` and of the peer files
/// `<src>/peer_cache.json` pins, read from the `node_modules` beside `src`,
/// as `peer_cache.bin`, both made from the startup snapshot this binary
/// embeds or, for a binary that embeds none, from the `snapshot.bin`
/// `make-snapshot` wrote into `dir`
/// (`gro_runtime::code_cache::make_code_cache`). All are made before any is
/// written, and written together ([`write_files`]), so a failure leaves no
/// new embed beside an old cache for a build to include.
///
/// A binary that embeds a blob ([`EMBEDDED_LIB`]) then holds its own to the
/// one it made, module by module, decoding both: one that differs was built
/// from other sources than `src` holds now, and fails naming the first
/// module that differs. Its own code caches must each be keyed by what
/// they were made for, and be the ones it made, byte for byte
/// ([`check_own_code_caches`]).
///
/// # Errors
///
/// Returns why the directory, the blob, the peer files' read, the
/// snapshot's read, the engine, a code cache, or a file failed, or the
/// embedded blob's or a code cache's difference.
pub fn make_embed(src: &Path, dir: &Path) -> Result<(), CliError> {
    let made = make_blob(src)?;
    let peers = read_peer_sources(src)?;
    std::fs::create_dir_all(dir).map_err(|source| CliError::OutputDir {
        path: dir.to_owned(),
        source,
    })?;
    let snapshot = if let Some(snapshot) = STARTUP_SNAPSHOT {
        snapshot.bytes
    } else {
        let path = dir.join(SNAPSHOT_FILE);
        let bytes =
            std::fs::read(&path).map_err(|source| CliError::CodeCacheSnapshot { path, source })?;
        // held for the rest of the process, as an embedded one is
        Box::leak(bytes.into_boxed_slice())
    };
    // the engine a run has, whose flags V8 checks a cache against
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default())?;
    let caches = make_code_cache(engine, snapshot, &made, &peers)?;
    write_files(dir, &made, &caches)?;
    if let Some(embedded) = EMBEDDED_LIB {
        compare(&Embed::decode(embedded)?, &Embed::decode(&made)?)?;
    }
    if let (Some(lib), Some(code_cache), Some(peer_cache)) =
        (EMBEDDED_LIB, EMBEDDED_CODE_CACHE, EMBEDDED_PEER_CACHE)
    {
        check_own_code_caches(
            lib,
            &CodeCaches {
                embed: code_cache.to_vec(),
                peers: peer_cache.to_vec(),
            },
            &caches,
        )?;
    }
    Ok(())
}

/// Writes `embed` and its `caches` into `dir`, each file left as it is
/// when it holds its bytes already, so its unchanged modification time
/// doesn't rebuild what includes it. A cache that changes is removed before
/// the embed is written, so a write that fails leaves no cache beside an
/// embed it wasn't made for: the next build that includes them fails to
/// find it rather than pairing them.
fn write_files(dir: &Path, embed: &[u8], caches: &CodeCaches) -> Result<(), CliError> {
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |source| CliError::EmbedWrite { path, source }
    };
    let caches = [
        (dir.join(CODE_CACHE_FILE), &caches.embed[..]),
        (dir.join(PEER_CACHE_FILE), &caches.peers[..]),
    ];
    for (file, cache) in &caches {
        if std::fs::read(file).ok().as_deref() != Some(*cache) {
            match std::fs::remove_file(file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(failed(file)(error));
                }
                _ => {}
            }
        }
    }
    let embed_file = dir.join(EMBED_FILE);
    if std::fs::read(&embed_file).ok().as_deref() != Some(embed) {
        std::fs::write(&embed_file, embed).map_err(failed(&embed_file))?;
    }
    for (file, cache) in &caches {
        if std::fs::read(file).ok().as_deref() != Some(*cache) {
            std::fs::write(file, cache).map_err(failed(file))?;
        }
    }
    Ok(())
}

/// Fails unless this binary's own code caches, `embedded`, are each keyed
/// by what they were made for, the embed's by its own embed's blob, `lib`,
/// and the peers' by its own entries, and are the caches `made` now from
/// its snapshot, the sources, and the pinned peer files, byte for byte.
fn check_own_code_caches(
    lib: &[u8],
    embedded: &CodeCaches,
    made: &CodeCaches,
) -> Result<(), CliError> {
    if CodeCache::decode(&embedded.embed)?.key() != embed_key(lib)
        || !PeerCache::decode(&embedded.peers)?.is_keyed()
    {
        return Err(CliError::CodeCacheUnkeyed);
    }
    if embedded.embed != made.embed || embedded.peers != made.peers {
        return Err(CliError::CodeCacheStale);
    }
    Ok(())
}

/// Fails unless `embedded` holds what `made` holds, naming the first
/// difference: the first path whose module differs or is in one and not the
/// other, else the first whose import lines differ, else the first path
/// left out of one and not the other, else `../package.json` when the
/// peers differ.
fn compare(embedded: &Embed<'_>, made: &Embed<'_>) -> Result<(), CliError> {
    fn modules<'a>(embed: &Embed<'a>) -> Result<Vec<(&'a str, &'a str)>, EmbedError> {
        embed.iter().collect()
    }
    fn imports<'a>(embed: &Embed<'a>) -> Vec<(&'a str, &'a str)> {
        embed
            .iter()
            .filter_map(|module| {
                let (path, _) = module.ok()?;
                embed.module(path).map(|module| (path, module.imports))
            })
            .collect()
    }
    fn left_out<'a>(embed: &Embed<'a>) -> Vec<(&'a str, &'a str)> {
        embed.left_out().map(|path| (path, "")).collect()
    }
    let difference = first_difference(&modules(embedded)?, &modules(made)?)
        .or_else(|| first_difference(&imports(embedded), &imports(made)))
        .or_else(|| first_difference(&left_out(embedded), &left_out(made)))
        .or_else(|| {
            embedded
                .peers()
                .ne(made.peers())
                .then_some("../package.json")
        });
    difference.map_or(Ok(()), |path| {
        Err(CliError::EmbedStale {
            path: path.to_owned(),
        })
    })
}

/// The first key, in two lists of `(key, value)` each in its keys' order,
/// whose value differs or that one list holds and the other doesn't.
fn first_difference<'a>(a: &[(&'a str, &'a str)], b: &[(&'a str, &'a str)]) -> Option<&'a str> {
    a.iter()
        .zip(b)
        .find(|(a, b)| a != b)
        .map(|((a, _), (b, _))| *a.min(b))
        .or_else(|| {
            let (longer, shorter) = if a.len() > b.len() { (a, b) } else { (b, a) };
            longer.get(shorter.len()).map(|(key, _)| *key)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The embed of the plain build `cargo test` runs: none, whatever the
    /// shell sets.
    #[test]
    fn a_plain_build_embeds_no_blob() {
        assert_eq!(EMBEDDED_LIB.is_some(), cfg!(feature = "snapshot"));
    }

    /// The files `embedded::EMBED`, `embedded::CODE_CACHE`, and
    /// `embedded::PEER_CACHE` include, literals `concat!` requires: the
    /// ones `make-embed` writes.
    #[test]
    fn the_included_files_are_the_ones_make_embed_writes() {
        assert_eq!(EMBED_FILE, "embed.bin");
        assert_eq!(CODE_CACHE_FILE, "code_cache.bin");
        assert_eq!(PEER_CACHE_FILE, "peer_cache.bin");
        assert_eq!(EMBEDDED_CODE_CACHE.is_some(), cfg!(feature = "snapshot"));
        assert_eq!(EMBEDDED_PEER_CACHE.is_some(), cfg!(feature = "snapshot"));
    }

    /// The caches made of `embed_cache` and one peer's `peer_cache`, the
    /// embed's keyed by `lib`.
    fn caches(lib: &[u8], embed_cache: u8, peer_cache: u8) -> CodeCaches {
        use gro_runtime::code_cache::encode;
        use gro_runtime::code_cache::peers::{PeerSource, encode_peers};
        let peer = PeerSource {
            path: "p/a.js".to_owned(),
            code: "export {};\n".to_owned(),
        };
        CodeCaches {
            embed: encode(&embed_key(lib), &[vec![embed_cache; 3]]).unwrap(),
            peers: encode_peers(&[peer], &[vec![peer_cache; 5]]).unwrap(),
        }
    }

    /// A binary's own code caches pass only keyed by what they were made
    /// for and equal to the ones made now: the embed's keyed by another
    /// embed, or the peers' entries changed under their key, is unkeyed,
    /// and keyed right but other bytes, of either, is stale.
    #[test]
    fn check_own_code_caches_refuses_another_key_and_other_bytes() {
        let lib = b"the embed";
        let own = caches(lib, 1, 1);
        assert!(check_own_code_caches(lib, &own, &own).is_ok());
        let other_key = caches(b"another embed", 1, 1);
        assert!(matches!(
            check_own_code_caches(lib, &other_key, &other_key),
            Err(CliError::CodeCacheUnkeyed)
        ));
        let mut peers_unkeyed = caches(lib, 1, 1);
        // a byte of the first entry's hash
        peers_unkeyed.peers[8] ^= 1;
        assert!(matches!(
            check_own_code_caches(lib, &peers_unkeyed, &peers_unkeyed),
            Err(CliError::CodeCacheUnkeyed)
        ));
        for made in [caches(lib, 2, 1), caches(lib, 1, 2)] {
            assert!(matches!(
                check_own_code_caches(lib, &own, &made),
                Err(CliError::CodeCacheStale)
            ));
        }
        let short = CodeCaches {
            embed: b"short".to_vec(),
            peers: own.peers.clone(),
        };
        assert!(matches!(
            check_own_code_caches(lib, &short, &own),
            Err(CliError::CodeCache(_))
        ));
        let short = CodeCaches {
            embed: own.embed.clone(),
            peers: b"short".to_vec(),
        };
        assert!(matches!(
            check_own_code_caches(lib, &short, &own),
            Err(CliError::CodeCache(_))
        ));
    }

    /// The files are written whole, files holding their bytes left alone,
    /// and an embed that fails to write leaves no old cache beside it.
    #[test]
    fn write_files_leaves_no_cache_beside_an_embed_it_wasn_t_made_for() {
        let dir = std::env::temp_dir().join(format!("gro_cli_write_files_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (embed_file, cache_file, peer_file) = (
            dir.join(EMBED_FILE),
            dir.join(CODE_CACHE_FILE),
            dir.join(PEER_CACHE_FILE),
        );
        let files = |cache: &[u8], peers: &[u8]| CodeCaches {
            embed: cache.to_vec(),
            peers: peers.to_vec(),
        };
        write_files(&dir, b"embed 1", &files(b"cache 1", b"peers 1")).unwrap();
        assert_eq!(std::fs::read(&embed_file).unwrap(), b"embed 1");
        assert_eq!(std::fs::read(&cache_file).unwrap(), b"cache 1");
        assert_eq!(std::fs::read(&peer_file).unwrap(), b"peers 1");
        let modified = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
        let times = [
            modified(&embed_file),
            modified(&cache_file),
            modified(&peer_file),
        ];
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_files(&dir, b"embed 1", &files(b"cache 1", b"peers 1")).unwrap();
        assert_eq!(
            [
                modified(&embed_file),
                modified(&cache_file),
                modified(&peer_file)
            ],
            times
        );
        // an embed that can't be written: a directory in its place
        std::fs::remove_file(&embed_file).unwrap();
        std::fs::create_dir(&embed_file).unwrap();
        assert!(matches!(
            write_files(&dir, b"embed 2", &files(b"cache 2", b"peers 2")),
            Err(CliError::EmbedWrite { path, .. }) if path == embed_file
        ));
        assert!(!cache_file.exists());
        assert!(!peer_file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The path [`compare`] names: the first whose module differs, or that
    /// one blob holds and the other doesn't.
    #[test]
    fn compare_names_the_first_module_that_differs() {
        let blob = |modules: &[(&str, &str)]| {
            let modules: Vec<(String, String)> = modules
                .iter()
                .map(|(path, code)| ((*path).to_owned(), (*code).to_owned()))
                .collect();
            gro_runtime::embed::encode(&EmbedContents {
                modules,
                ..EmbedContents::default()
            })
            .unwrap()
        };
        let made = blob(&[("a.ts", "a"), ("b.ts", "b"), ("c.ts", "c")]);
        let made = Embed::decode(&made).unwrap();
        let stale = |modules: &[(&str, &str)]| {
            let embedded = blob(modules);
            match compare(&Embed::decode(&embedded).unwrap(), &made) {
                Ok(()) => None,
                Err(CliError::EmbedStale { path }) => Some(path),
                Err(error) => panic!("{error}"),
            }
        };
        assert_eq!(stale(&[("a.ts", "a"), ("b.ts", "b"), ("c.ts", "c")]), None);
        assert_eq!(
            stale(&[("a.ts", "a"), ("b.ts", "B"), ("c.ts", "c")]).as_deref(),
            Some("b.ts")
        );
        assert_eq!(
            stale(&[("a.ts", "a"), ("c.ts", "c")]).as_deref(),
            Some("b.ts")
        );
        assert_eq!(
            stale(&[("a.ts", "a"), ("b.ts", "b")]).as_deref(),
            Some("c.ts")
        );
        assert_eq!(
            stale(&[("a.ts", "a"), ("b.ts", "b"), ("c.ts", "c"), ("d.ts", "d")]).as_deref(),
            Some("d.ts")
        );
        assert_eq!(stale(&[]).as_deref(), Some("a.ts"));
    }

    /// [`compare`] names a module whose import lines differ though its code
    /// doesn't: lines forged in place, which the decode checks no key of.
    #[test]
    fn compare_names_a_module_whose_import_lines_differ() {
        let contents = EmbedContents {
            modules: vec![
                ("a.ts".to_owned(), "import './x.ts';\n".to_owned()),
                ("b.ts".to_owned(), "import './y.ts';\n".to_owned()),
            ],
            ..EmbedContents::default()
        };
        let made = gro_runtime::embed::encode(&contents).unwrap();
        let mut forged = made.clone();
        let at = forged
            .windows(8)
            .position(|window| window == b"s./y.ts\n")
            .unwrap();
        forged[at + 3] = b'z';
        let embedded = Embed::decode(&forged).unwrap();
        assert_eq!(embedded.module("b.ts").unwrap().imports, "s./z.ts\n");
        match compare(&embedded, &Embed::decode(&made).unwrap()) {
            Err(CliError::EmbedStale { path }) => assert_eq!(path, "b.ts"),
            other => panic!("{other:?}"),
        }
    }

    /// Past the modules, [`compare`] names the first path left out of one
    /// and not the other, then the peers' `package.json`.
    #[test]
    fn compare_names_a_left_out_path_or_the_peers_that_differ() {
        let contents = |left_out: &[&str], peers: &[(&str, &str)]| EmbedContents {
            modules: vec![("a.ts".to_owned(), "a".to_owned())],
            left_out: left_out.iter().map(|path| (*path).to_owned()).collect(),
            peers: peers
                .iter()
                .map(|(name, range)| ((*name).to_owned(), (*range).to_owned()))
                .collect(),
        };
        let made =
            gro_runtime::embed::encode(&contents(&["b.ts", "c.ts"], &[("p", "^1")])).unwrap();
        let made = Embed::decode(&made).unwrap();
        let stale = |left_out: &[&str], peers: &[(&str, &str)]| {
            let embedded = gro_runtime::embed::encode(&contents(left_out, peers)).unwrap();
            match compare(&Embed::decode(&embedded).unwrap(), &made) {
                Ok(()) => None,
                Err(CliError::EmbedStale { path }) => Some(path),
                Err(error) => panic!("{error}"),
            }
        };
        assert_eq!(stale(&["b.ts", "c.ts"], &[("p", "^1")]), None);
        assert_eq!(stale(&["b.ts"], &[("p", "^1")]).as_deref(), Some("c.ts"));
        assert_eq!(stale(&["c.ts"], &[("p", "^1")]).as_deref(), Some("b.ts"));
        assert_eq!(
            stale(&["b.ts", "c.ts", "d.ts"], &[("p", "^1")]).as_deref(),
            Some("d.ts")
        );
        for peers in [&[("p", "^2")][..], &[], &[("p", "^1"), ("q", "^1")]] {
            assert_eq!(
                stale(&["b.ts", "c.ts"], peers).as_deref(),
                Some("../package.json"),
                "{peers:?}"
            );
        }
    }
}
