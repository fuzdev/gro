//! The commands a build without the `snapshot` feature has for
//! `cargo xtask build`: each makes what a build with the feature embeds, a
//! file or more in the directory it's given.
//!
//! - `make-snapshot <web-scripts> <dir>`: the startup snapshot, and the
//!   table of the scripts it leaves out (`gro_runtime::snapshot`)
//! - `make-embed <src> <dir>`: Gro's own library (`gro_runtime::embed`), with
//!   the code caches of its modules and of the peer files they load
//!   (`gro_runtime::code_cache`), from the snapshot there
//! - `make-script-cache <engine> <dir>`: an engine's code cache of the
//!   scripts in that table (`gro_runtime::code_cache::scripts`), from the
//!   snapshot there
//!
//! The binary that ships embeds their work and holds none of this module:
//! there each name is a command of Gro's that doesn't exist. They're read
//! before argh, so `--help` names none of them.

use std::path::{Path, PathBuf};

use gro_runtime::BINARY_NAME;
use gro_runtime::code_cache::peers::{PEER_CACHE_FILE, read_peer_sources};
use gro_runtime::code_cache::scripts::{
    ScriptEngine, gro_scripts, make_script_cache as make_script_blob, read_listed_scripts,
};
use gro_runtime::code_cache::{CODE_CACHE_FILE, CodeCacheError, CodeCaches, make_code_cache};
use gro_runtime::confine::Confinement;
use gro_runtime::embed::{EMBED_FILE, EmbedError, make_embed as make_blob};
use gro_runtime::engine::{EngineError, EngineOptions, init_engine};
use gro_runtime::snapshot::{SNAPSHOT_FILE, SnapshotError, WebScripts};
use thiserror::Error;

use crate::snapshot::source_web_scripts;
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// The command that writes the snapshot.
pub const MAKE_SNAPSHOT: &str = "make-snapshot";

/// The command that writes the embed and its code caches.
pub const MAKE_EMBED: &str = "make-embed";

/// The command that writes an engine's script cache.
pub const MAKE_SCRIPT_CACHE: &str = "make-script-cache";

/// One of the commands, its arguments checked.
#[derive(Debug, PartialEq, Eq)]
pub enum Make {
    /// `make-snapshot <web-scripts> <dir>`: the vendored `deno_web`'s
    /// directory, whose scripts the snapshot runs, and the directory to
    /// write into.
    Snapshot(String, PathBuf),
    /// `make-embed <src> <dir>`: the checkout's `src/` and the directory
    /// to write into.
    Embed(PathBuf, PathBuf),
    /// `make-script-cache <engine> <dir>`: the engine whose script cache to
    /// make, and the directory to write into.
    ScriptCache(ScriptEngine, PathBuf),
}

/// Why one of the commands failed.
#[derive(Debug, Error)]
pub enum MakeError {
    /// A command without the arguments it takes: its name and their usage.
    #[error("usage: {BINARY_NAME} {} {}", .0, .1)]
    Usage(&'static str, &'static str),
    /// A command with a flag, so `--help` can't become a directory's name:
    /// its name and its arguments' usage.
    #[error("usage: {BINARY_NAME} {} {} (it takes no flags)", .0, .1)]
    Flag(&'static str, &'static str),
    /// The directory to write into couldn't be created.
    #[error("failed to create the directory {}: {source}", path.display())]
    OutputDir {
        /// The directory.
        path: PathBuf,
        /// The failure creating it.
        source: std::io::Error,
    },
    /// The engine couldn't be set up.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The snapshot couldn't be made or written.
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    /// The embed couldn't be made.
    #[error(transparent)]
    Embed(#[from] EmbedError),
    /// A code cache couldn't be made, or the peer files or scripts it's of
    /// read.
    #[error(transparent)]
    CodeCache(#[from] CodeCacheError),
    /// The directory to write into holds no snapshot to make a code cache
    /// from.
    #[error(
        "failed to read the snapshot {}, which the code cache is made from: {source}",
        path.display()
    )]
    ReadSnapshot {
        /// The snapshot's file.
        path: PathBuf,
        /// The failure reading it.
        source: std::io::Error,
    },
    /// The embed or a code cache couldn't be written, or a code cache
    /// removed before the embed's write.
    #[error("failed to write {}: {source}", path.display())]
    Write {
        /// The file.
        path: PathBuf,
        /// The failure writing it.
        source: std::io::Error,
    },
}

impl MakeError {
    /// Whether it's of the arguments, whose message is a usage line, printed
    /// with no `error:` label.
    pub const fn is_usage(&self) -> bool {
        matches!(self, Self::Usage(..) | Self::Flag(..))
    }

    /// The exit code: a usage error's for the arguments, else a failure's.
    pub const fn exit_code(&self) -> u8 {
        if self.is_usage() {
            EXIT_USAGE
        } else {
            EXIT_FAILURE
        }
    }
}

impl Make {
    /// The command `args` names, or `None` when their first is no name of
    /// one.
    ///
    /// # Errors
    ///
    /// Returns the command's usage without exactly its arguments, for a flag
    /// among them, or for an engine of no such name.
    pub fn parse(args: &[&str]) -> Result<Option<Self>, MakeError> {
        const ENGINE_USAGE: &str = "<run|eval|eval-jit> <dir>";
        Ok(Some(match args.first() {
            Some(&MAKE_SNAPSHOT) => {
                let [web_scripts, dir] = two_args(args, MAKE_SNAPSHOT, "<web-scripts> <dir>")?;
                Self::Snapshot(web_scripts.to_owned(), PathBuf::from(dir))
            }
            Some(&MAKE_EMBED) => {
                let [src, dir] = two_args(args, MAKE_EMBED, "<src> <dir>")?;
                Self::Embed(PathBuf::from(src), PathBuf::from(dir))
            }
            Some(&MAKE_SCRIPT_CACHE) => {
                let [engine, dir] = two_args(args, MAKE_SCRIPT_CACHE, ENGINE_USAGE)?;
                let engine = ScriptEngine::from_name(engine)
                    .ok_or(MakeError::Usage(MAKE_SCRIPT_CACHE, ENGINE_USAGE))?;
                Self::ScriptCache(engine, PathBuf::from(dir))
            }
            _ => return Ok(None),
        }))
    }

    /// Runs it.
    ///
    /// # Errors
    ///
    /// Returns why it made nothing, or what it couldn't write.
    pub fn run(&self) -> Result<(), MakeError> {
        match self {
            Self::Snapshot(web_scripts, dir) => make_snapshot(web_scripts, dir),
            Self::Embed(src, dir) => make_embed(src, dir),
            Self::ScriptCache(engine, dir) => make_script_cache(*engine, dir),
        }
    }
}

/// The two arguments each command takes, `args` its name and them, `usage`
/// naming them.
fn two_args<'a>(
    args: &[&'a str],
    name: &'static str,
    usage: &'static str,
) -> Result<[&'a str; 2], MakeError> {
    let &[_, first, second] = args else {
        return Err(MakeError::Usage(name, usage));
    };
    if first.starts_with('-') || second.starts_with('-') {
        return Err(MakeError::Flag(name, usage));
    }
    Ok([first, second])
}

/// Writes `snapshot.bin`, `residual.rs`, and `residual.txt` into `dir`,
/// created first so an unwritable directory fails before the snapshot is
/// built, reading `deno_web`'s scripts from `web_scripts`, the vendored
/// crate's directory.
fn make_snapshot(web_scripts: &str, dir: &Path) -> Result<(), MakeError> {
    create_dir(dir)?;
    // the engine `gro run` sets up
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default())?;
    // the xtask's stamp decides when to rerun
    gro_runtime::snapshot::make_snapshot(engine, WebScripts::in_dir(web_scripts))?.write_to(dir)?;
    Ok(())
}

/// Writes the blob of the modules `<src>/embed.json` embeds, read from
/// `<src>/lib`, into `dir` as `embed.bin`, with the code cache of its modules
/// as `code_cache.bin` and of the peer files `<src>/peer_cache.json` pins,
/// read from the `node_modules` beside `src`, as `peer_cache.bin`, both made
/// from the `snapshot.bin` `make-snapshot` wrote into `dir`
/// (`gro_runtime::code_cache::make_code_cache`). All are made before any is
/// written, and written together ([`write_files`]), so a failure leaves no
/// new embed beside an old cache for a build to include.
fn make_embed(src: &Path, dir: &Path) -> Result<(), MakeError> {
    let made = make_blob(src)?;
    let peers = read_peer_sources(src)?;
    create_dir(dir)?;
    let snapshot = read_snapshot(dir)?;
    // the engine a run has, whose flags V8 checks a cache against
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default())?;
    let caches = make_code_cache(engine, snapshot, &made, &peers)?;
    write_files(dir, &made, &caches)
}

/// Writes `engine`'s code cache of the residual web scripts `residual.txt` in
/// `dir` names, read from the build tree as a start without a snapshot reads
/// them, and for a run's engine of gro's own scripts, the class scripts and
/// the builtins' backing templates: made on that engine's flags, set up here,
/// by a runtime started from the `snapshot.bin` `make-snapshot` wrote there.
/// The file is left as it is when it holds the bytes already.
fn make_script_cache(engine: ScriptEngine, dir: &Path) -> Result<(), MakeError> {
    create_dir(dir)?;
    let set_up = init_engine(Confinement::Unconfined, &engine.options())?;
    let snapshot = read_snapshot(dir)?;
    let web_scripts = source_web_scripts();
    let mut scripts = read_listed_scripts(dir, web_scripts)?;
    scripts.extend(gro_scripts(engine, web_scripts));
    let made = make_script_blob(set_up, engine, snapshot, &scripts)?;
    let file = dir.join(engine.file());
    if std::fs::read(&file).ok().as_deref() == Some(&made[..]) {
        return Ok(());
    }
    std::fs::write(&file, &made).map_err(|source| MakeError::Write { path: file, source })
}

/// Creates `dir`, and what it's in.
fn create_dir(dir: &Path) -> Result<(), MakeError> {
    std::fs::create_dir_all(dir).map_err(|source| MakeError::OutputDir {
        path: dir.to_owned(),
        source,
    })
}

/// The snapshot in `dir`, held for the rest of the process, as an embedded
/// one is.
fn read_snapshot(dir: &Path) -> Result<&'static [u8], MakeError> {
    let path = dir.join(SNAPSHOT_FILE);
    let bytes = std::fs::read(&path).map_err(|source| MakeError::ReadSnapshot { path, source })?;
    Ok(Box::leak(bytes.into_boxed_slice()))
}

/// Writes `embed` and its `caches` into `dir`, each file left as it is
/// when it holds its bytes already, so its unchanged modification time
/// doesn't rebuild what includes it. A cache that changes is removed before
/// the embed is written, so a write that fails leaves no cache beside an
/// embed it wasn't made for: the next build that includes them fails to
/// find it rather than pairing them.
fn write_files(dir: &Path, embed: &[u8], caches: &CodeCaches) -> Result<(), MakeError> {
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |source| MakeError::Write { path, source }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Each command takes its two arguments as written, and `make-script-cache`
    /// an engine by its name; any other first argument is none of them.
    #[test]
    fn each_command_takes_two_arguments() {
        assert_eq!(
            Make::parse(&["make-snapshot", "web", "dir"]).unwrap(),
            Some(Make::Snapshot("web".to_owned(), "dir".into()))
        );
        assert_eq!(
            Make::parse(&["make-embed", "src", "dir"]).unwrap(),
            Some(Make::Embed("src".into(), "dir".into()))
        );
        for engine in ScriptEngine::ALL {
            assert_eq!(
                Make::parse(&["make-script-cache", engine.name(), "dir"]).unwrap(),
                Some(Make::ScriptCache(engine, "dir".into()))
            );
        }
        for args in [&[][..], &["run", "a.js"], &["make", "src", "dir"]] {
            assert_eq!(Make::parse(args).unwrap(), None, "{args:?}");
        }
    }

    /// Another count of arguments, a flag among them, and an engine of no
    /// such name are refused with the command's usage, exit 2.
    #[test]
    fn other_arguments_are_refused_with_the_usage() {
        let snapshot = "make-snapshot <web-scripts> <dir>";
        let embed = "make-embed <src> <dir>";
        let script_cache = "make-script-cache <run|eval|eval-jit> <dir>";
        for (args, usage, flag) in [
            (&["make-snapshot"][..], snapshot, false),
            (&["make-snapshot", "web"], snapshot, false),
            (&["make-snapshot", "web", "a", "b"], snapshot, false),
            (&["make-snapshot", "web", "--help"], snapshot, true),
            (&["make-snapshot", "-x", "dir"], snapshot, true),
            (&["make-embed"], embed, false),
            (&["make-embed", "src"], embed, false),
            (&["make-embed", "src", "a", "b"], embed, false),
            (&["make-embed", "src", "--help"], embed, true),
            (&["make-script-cache", "run"], script_cache, false),
            (&["make-script-cache", "run", "a", "b"], script_cache, false),
            (
                &["make-script-cache", "eval_jit", "dir"],
                script_cache,
                false,
            ),
            (&["make-script-cache", "jit", "dir"], script_cache, false),
            (&["make-script-cache", "run", "--help"], script_cache, true),
        ] {
            let error = Make::parse(args).unwrap_err();
            let suffix = if flag { " (it takes no flags)" } else { "" };
            assert_eq!(
                (error.to_string(), error.exit_code(), error.is_usage()),
                (
                    format!("usage: {BINARY_NAME} {usage}{suffix}"),
                    EXIT_USAGE,
                    true
                ),
                "{args:?}"
            );
        }
    }

    /// The files a build with the `snapshot` feature includes, literals
    /// `concat!` requires (`snapshot::embedded`, `embed::embedded`), are the
    /// ones the commands write.
    #[test]
    fn the_files_are_the_ones_a_snapshot_build_includes() {
        assert_eq!(SNAPSHOT_FILE, "snapshot.bin");
        assert_eq!(EMBED_FILE, "embed.bin");
        assert_eq!(CODE_CACHE_FILE, "code_cache.bin");
        assert_eq!(PEER_CACHE_FILE, "peer_cache.bin");
        assert_eq!(
            ScriptEngine::ALL.map(ScriptEngine::file),
            [
                "script_cache_run.bin",
                "script_cache_eval.bin",
                "script_cache_eval_jit.bin"
            ]
        );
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
            Err(MakeError::Write { path, .. }) if path == embed_file
        ));
        assert!(!cache_file.exists());
        assert!(!peer_file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
