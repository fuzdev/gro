//! The pinned V8 archive: the prebuilt static library the `v8` crate links,
//! fetched once and verified by its SHA-256.
//!
//! The pin protects the download's integrity, the supply chain. Local writes
//! to the target directory are out of scope: anyone who can write there can
//! alter any build output (rlibs, binaries) already.
//!
//! `.cargo/config.toml` points every cargo invocation at the file through
//! `RUSTY_V8_ARCHIVE`, so the `v8` build script copies it instead of
//! downloading one, and pins its hash through `RUSTY_V8_ARCHIVE_SHA256`
//! ([`SHA256`]), which the build script checks the file against before it
//! copies, failing the build on a mismatch, so plain cargo links no other
//! archive unless the environment overrides the pin or sets
//! `RUSTY_V8_SKIP_DOWNLOAD`. The build script reruns only when one of the two values
//! changes, not when the file does. So:
//!
//! - [`ensure`] verifies the archive before the xtask's cargo runs, holding
//!   an exclusive lock on its directory (`target/rusty_v8/lock`), so
//!   concurrent xtasks check and fetch it one at a time. A file at
//!   the path that doesn't match is deleted, the `v8` crate's build outputs
//!   are cleaned (`cargo clean -p v8`, every profile) so the next build
//!   recopies and relinks, and the archive is fetched again.
//! - [`verify_linked`] is a stale-copy check: it hashes the library copy the
//!   `v8` build script last wrote, which other build units of `v8` share, so
//!   it can't tell which copy a given binary linked. The copy is
//!   `<build>/<profile>/build/gn_out/obj/librusty_v8.a` under cargo's build
//!   directory ([`linked_path`] says how the build script arrives there).
//! - [`heal_missing_copies`] runs before the xtask's first build. The `v8` rlib
//!   bundles the library, so binaries link without the copy, but a build
//!   directory can hold a finished run of `v8`'s build script without the
//!   copy: a manual prune, or a CI cache that restores the build units but
//!   not the copy beside them. Since nothing reruns the build script then,
//!   for each profile the workspace builds whose copy is missing beside a
//!   finished run, it cleans that profile's `v8` outputs
//!   (`cargo clean -p v8 --profile <profile>`), at the cost of rebuilding
//!   `v8` and what depends on it, so the next build recopies and relinks. A
//!   profile with no finished run is left alone, and a copy still missing
//!   after the build fails [`verify_linked`].
//!
//! The path names the version, so a version change is a new value and
//! recopies. A fresh checkout runs `cargo xtask fetch-v8` (or any xtask that
//! builds) before plain cargo, which otherwise fails on the missing file.
//!
//! [`SHA256`] is of the `.gz` release asset, what `RUSTY_V8_ARCHIVE_SHA256`
//! names; [`INFLATED_SHA256`] is of the library inflated from it, as the
//! build script writes it. Upstream publishes no checksum, so both are what
//! the asset hashed to when first fetched, cross-checked by a second download
//! and by the library the `v8` build script inflated from it. A `v8` version
//! in `Cargo.lock` other than the pin's fails before anything builds against
//! a stale archive.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_bench::lock::{LockIoError, lock_dir_blocking};

use crate::cmd::Profile;

/// The `v8` crate version the archive belongs to.
pub const VERSION: &str = "158.1.0";

/// The release asset: every profile links the release build, without pointer
/// compression or the sandbox, the only features that name an asset.
pub const FILE_NAME: &str = "librusty_v8_release_x86_64-unknown-linux-gnu.a.gz";

/// The SHA-256 of the `.gz` asset.
pub const SHA256: &str = "c5182b69b5530da17d086a99deb595509af439cc26cc3612713087ebd75b7894";

/// The SHA-256 of the static library inflated from it, as the `v8` build
/// script writes it ([`linked_path`]).
pub const INFLATED_SHA256: &str =
    "5ca01bfadbdfe887340ce138c97ec59b2f1efa2c554509e8027c990086dd7c97";

/// Where the archive lives, relative to the workspace root, as
/// `.cargo/config.toml` names it.
pub fn relative_path() -> String {
    format!("target/rusty_v8/v{VERSION}/{FILE_NAME}")
}

fn url() -> String {
    format!("https://github.com/denoland/rusty_v8/releases/download/v{VERSION}/{FILE_NAME}")
}

/// Why the archive isn't ready.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// Only Linux x86-64 has a pin.
    #[error("no V8 archive is pinned for this platform (only x86_64 Linux)")]
    UnsupportedPlatform,
    /// `Cargo.lock` doesn't lock exactly the pinned `v8`.
    #[error(
        "Cargo.lock locks {locked}, but the pinned archive is for v8 {VERSION}: \
         update the pin in crates/xtask/src/v8_archive.rs and .cargo/config.toml"
    )]
    VersionMismatch {
        /// What it locks, described: `no v8`, `v8 X`, or several versions.
        locked: String,
    },
    /// The library copy the `v8` build script last wrote isn't the one
    /// inflated from the pinned archive.
    #[error(
        "{path} has SHA-256 {actual}, not the pinned {INFLATED_SHA256}: the v8 build script \
         copied another archive, and cargo won't recopy it on its own. Fix: \
         `cargo clean -p v8{clean_flags}`, then rerun the xtask"
    )]
    LinkedMismatch {
        /// The library copy.
        path: PathBuf,
        /// Its hash.
        actual: String,
        /// The flags `cargo clean` needs for this profile, each after a
        /// space.
        clean_flags: String,
    },
    /// cargo didn't hand the xtask the pinned path.
    #[error(
        "RUSTY_V8_ARCHIVE is {actual:?}, not the pinned {expected}: \
         .cargo/config.toml and crates/xtask/src/v8_archive.rs disagree"
    )]
    PathMismatch {
        /// What the environment says.
        actual: Option<String>,
        /// The pinned absolute path.
        expected: PathBuf,
    },
    /// cargo didn't hand the build script the pinned hash.
    #[error(
        "RUSTY_V8_ARCHIVE_SHA256 is {actual:?}, not the pinned {SHA256}: \
         .cargo/config.toml and crates/xtask/src/v8_archive.rs disagree"
    )]
    HashPinMismatch {
        /// What the environment says.
        actual: Option<String>,
    },
    /// A download's hash didn't match the pin; the file was deleted.
    #[error("{url} downloaded with SHA-256 {actual}, not the pinned {expected}; deleted it")]
    HashMismatch {
        /// What was downloaded.
        url: String,
        /// The hash of what was downloaded.
        actual: String,
        /// The pinned hash.
        expected: String,
    },
    /// A command failed.
    #[error("{0}")]
    Command(String),
    /// A filesystem operation failed.
    #[error("{path}: {source}")]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The failure.
        source: io::Error,
    },
}

/// Makes sure the pinned archive is in place and verified, downloading it if
/// it's missing or doesn't match.
///
/// # Errors
///
/// Returns an [`ArchiveError`] if the platform has no pin, the lockfile or
/// cargo config disagrees with the pin, or the archive can't be fetched and
/// verified.
pub fn ensure(root: &Path) -> Result<PathBuf, ArchiveError> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(ArchiveError::UnsupportedPlatform);
    }
    let lockfile = root.join("Cargo.lock");
    let lock = fs::read_to_string(&lockfile).map_err(|source| ArchiveError::Io {
        path: lockfile,
        source,
    })?;
    let locked = locked_versions(&lock, "v8");
    if locked != [VERSION] {
        return Err(ArchiveError::VersionMismatch {
            locked: match locked.as_slice() {
                [] => "no v8".to_owned(),
                [version] => format!("v8 {version}"),
                versions => format!("several v8 versions ({})", versions.join(", ")),
            },
        });
    }
    let path = root.join(relative_path());
    // cargo sets it from `.cargo/config.toml` for every process it runs, this one included
    let actual = std::env::var("RUSTY_V8_ARCHIVE").ok();
    if actual.as_deref().map(Path::new) != Some(path.as_path()) {
        return Err(ArchiveError::PathMismatch {
            actual,
            expected: path,
        });
    }
    // the hash the `v8` build script checks the file against, from the same
    // config
    let pinned = std::env::var("RUSTY_V8_ARCHIVE_SHA256").ok();
    if pinned.as_deref() != Some(SHA256) {
        return Err(ArchiveError::HashPinMismatch { actual: pinned });
    }

    // one process checks, deletes, and downloads at a time, so none removes
    // another's download or reads a file mid-replace; the lock is on
    // `target/rusty_v8/`, above each version's directory, whose files an A/B
    // links into its clone
    let dir = root.join("target/rusty_v8");
    let _lock = lock_dir_blocking(&dir)
        .map_err(|LockIoError { path, source }| ArchiveError::Io { path, source })?;
    if path.is_file() {
        let hash = sha256(&path)?;
        if hash == SHA256 {
            return Ok(path);
        }
        println!(
            "[xtask] {} has SHA-256 {hash}, not the pinned {SHA256}; deleting it, cleaning \
             what cargo built from it, and fetching it again",
            path.display()
        );
        fs::remove_file(&path).map_err(|source| ArchiveError::Io {
            path: path.clone(),
            source,
        })?;
        clean_v8(root)?;
    }
    download(&url(), &path, SHA256)?;
    Ok(path)
}

/// Removes the `v8` crate's build outputs for every profile the workspace
/// builds, so the next build reruns its build script (which recopies the
/// archive) and relinks everything downstream of it. Run when the file at the
/// path was wrong, since a build may already have copied it.
fn clean_v8(root: &Path) -> Result<(), ArchiveError> {
    for (_, profile) in workspace_profiles(root)? {
        clean_v8_profile(root, &profile)?;
    }
    Ok(())
}

/// Every profile the workspace builds, each as its directory under the
/// target directory and the name `cargo clean --profile` takes for it: the
/// built-in `dev` and `release`, plus each custom `[profile.<name>]` in the
/// root `Cargo.toml`.
fn workspace_profiles(root: &Path) -> Result<Vec<(String, String)>, ArchiveError> {
    let manifest = root.join("Cargo.toml");
    let text = fs::read_to_string(&manifest).map_err(|source| ArchiveError::Io {
        path: manifest,
        source,
    })?;
    Ok(profiles_in(&text))
}

/// The profiles [`workspace_profiles`] reads from the manifest `text`.
fn profiles_in(text: &str) -> Vec<(String, String)> {
    let mut profiles = vec![
        ("debug".to_owned(), "dev".to_owned()),
        ("release".to_owned(), "release".to_owned()),
    ];
    for line in text.lines() {
        let Some(name) = line
            .trim()
            .strip_prefix("[profile.")
            .and_then(|rest| rest.strip_suffix(']'))
        else {
            continue;
        };
        // `[profile.<name>.package.<crate>]` overrides a profile, naming none
        if name.contains('.') || profiles.iter().any(|(_, known)| known == name) {
            continue;
        }
        profiles.push((name.to_owned(), name.to_owned()));
    }
    profiles
}

/// Removes the `v8` crate's build outputs for one cargo `profile`.
fn clean_v8_profile(root: &Path, profile: &str) -> Result<(), ArchiveError> {
    crate::cmd::run(
        root,
        &[],
        "cargo",
        &["clean", "--locked", "-p", "v8", "--profile", profile],
    )
    .map_err(|error| {
        ArchiveError::Command(format!(
            "cargo clean -p v8 --profile {profile} failed ({error}); see the output above"
        ))
    })
}

/// Cleans the `v8` build outputs of each profile the workspace builds
/// ([`workspace_profiles`]) whose library copy is missing under `build_dir` though the `v8` build
/// script has run there ([`copy_is_missing`]), so the next build reruns it,
/// which recopies the library. Run before the xtask's first build.
///
/// # Errors
///
/// Returns an [`ArchiveError`] if `cargo clean` fails.
pub fn heal_missing_copies(root: &Path, build_dir: &Path) -> Result<(), ArchiveError> {
    for (dir, profile) in workspace_profiles(root)? {
        let dir = dir.as_str();
        if copy_is_missing(build_dir, dir) {
            println!(
                "[xtask] {} is missing but v8 was built for {dir}; cleaning v8's {dir} \
                 build outputs so the next build recopies it",
                linked_path(build_dir, dir).display()
            );
            clean_v8_profile(root, &profile)?;
        }
    }
    Ok(())
}

/// Whether the library copy for the profile directory `dir` is missing while
/// a finished run of the `v8` build script is recorded there
/// (`<dir>/build/v8/<hash>/run/stdout`, the output cargo replays): cargo
/// counts that run as done and won't rerun it to write the copy.
fn copy_is_missing(build_dir: &Path, dir: &str) -> bool {
    if linked_path(build_dir, dir).is_file() {
        return false;
    }
    let Ok(units) = fs::read_dir(build_dir.join(dir).join("build/v8")) else {
        return false;
    };
    units
        .flatten()
        .any(|unit| unit.path().join("run/stdout").is_file())
}

/// The library copy the `v8` build script writes for the profile directory
/// `dir`. The script's `build_dir()` is three parents above its `OUT_DIR`,
/// which cargo makes `<dir>/build/v8/<hash>/out`, and it copies the archive
/// to `gn_out/obj/librusty_v8.a` there. Cargo also records each run's
/// `OUT_DIR` (`run/root-output`), but as an absolute path it doesn't rewrite
/// when a build directory is moved or copied, so it would name the original's
/// copy.
fn linked_path(build_dir: &Path, dir: &str) -> PathBuf {
    build_dir.join(dir).join("build/gn_out/obj/librusty_v8.a")
}

/// Checks the library copy the `v8` build script last wrote for `profile`
/// under `build_dir`, cargo's build directory, against [`INFLATED_SHA256`], after a build of that
/// profile and before anything runs V8 code. A stale-copy check: the copy is
/// shared by every build unit of `v8`, so it doesn't prove which one a binary
/// linked.
///
/// # Errors
///
/// Returns [`ArchiveError::LinkedMismatch`] with the remedy when it differs,
/// and an I/O error when it's missing.
pub fn verify_linked(build_dir: &Path, profile: Profile) -> Result<(), ArchiveError> {
    let path = linked_path(build_dir, profile.dir());
    if !path.is_file() {
        return Err(ArchiveError::Io {
            path,
            source: io::Error::new(
                io::ErrorKind::NotFound,
                "the v8 build script wrote no library here",
            ),
        });
    }
    let actual = sha256(&path)?;
    if actual == INFLATED_SHA256 {
        return Ok(());
    }
    Err(ArchiveError::LinkedMismatch {
        path,
        actual,
        clean_flags: profile
            .cargo_args()
            .iter()
            .fold(String::new(), |flags, arg| flags + " " + arg),
    })
}

/// Downloads `url` to a temporary name beside `path`, verifies its SHA-256
/// against `expected`, and renames it into place, deleting it on a mismatch.
/// Leftovers of an earlier download of the same file that died before
/// cleaning up are removed first: the caller holds the directory's lock, so
/// no other download is live.
pub fn download(url: &str, path: &Path, expected: &str) -> Result<(), ArchiveError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |source| ArchiveError::Io { path, source }
    };
    let dir = path.parent().unwrap_or(path);
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    remove_partials(dir, &partial_prefix(path))?;
    let partial = path.with_extension(format!("partial-{}", std::process::id()));
    println!("[xtask] downloading {url}");
    let status = Command::new("curl")
        .args([
            "-fL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--retry",
            "3",
            "-sS",
            "-o",
        ])
        .arg(&partial)
        .arg(url)
        .status()
        .map_err(|error| ArchiveError::Command(format!("failed to run curl: {error}")))?;
    if !status.success() {
        let _ = fs::remove_file(&partial);
        return Err(ArchiveError::Command(format!(
            "curl {url} failed ({status})"
        )));
    }
    let hash = sha256(&partial)?;
    if hash != expected {
        fs::remove_file(&partial).map_err(io_error(&partial))?;
        return Err(ArchiveError::HashMismatch {
            url: url.to_owned(),
            actual: hash,
            expected: expected.to_owned(),
        });
    }
    fs::rename(&partial, path).map_err(io_error(path))?;
    println!("[xtask] verified and saved {}", path.display());
    Ok(())
}

/// The start of a temporary download's file name: `download` names it after
/// `path` with its extension replaced by `.partial-<pid>`.
fn partial_prefix(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}.partial-")
}

/// Removes the temporary files of earlier downloads, named from `prefix`,
/// from `dir`.
fn remove_partials(dir: &Path, prefix: &str) -> Result<(), ArchiveError> {
    let io_error = |source| ArchiveError::Io {
        path: dir.to_path_buf(),
        source,
    };
    for entry in fs::read_dir(dir).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            fs::remove_file(entry.path()).map_err(io_error)?;
        }
    }
    Ok(())
}

/// The file's SHA-256 as lowercase hex, by `sha256sum`.
pub fn sha256(path: &Path) -> Result<String, ArchiveError> {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|error| ArchiveError::Command(format!("failed to run sha256sum: {error}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match stdout.split_whitespace().next() {
        Some(hash) if output.status.success() && hash.len() == 64 => Ok(hash.to_owned()),
        _ => Err(ArchiveError::Command(format!(
            "sha256sum {} failed ({}): {}",
            path.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
    }
}

/// Every version `Cargo.lock` locks the package `name` at.
fn locked_versions<'a>(lock: &'a str, name: &str) -> Vec<&'a str> {
    let name_line = format!("name = \"{name}\"");
    lock.split("[[package]]")
        .filter(|package| package.lines().any(|line| line == name_line))
        .filter_map(|package| {
            package
                .lines()
                .find_map(|line| line.strip_prefix("version = \""))
                .and_then(|version| version.strip_suffix('"'))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_versions_reads_every_package_of_the_name() {
        let lock = "[[package]]\nname = \"v8\"\nversion = \"150.4.0\"\n\n\
                    [[package]]\nname = \"deno_v8\"\nversion = \"0.4.0\"\n";
        assert_eq!(locked_versions(lock, "v8"), ["150.4.0"]);
        assert!(locked_versions(lock, "nope").is_empty());
        let two = format!("{lock}\n[[package]]\nname = \"v8\"\nversion = \"152.2.0\"\n");
        assert_eq!(locked_versions(&two, "v8"), ["150.4.0", "152.2.0"]);
    }

    #[test]
    fn the_profiles_are_the_built_ins_and_each_custom_one() {
        let manifest = "[profile.release]\nlto = true\n\n[profile.profiling]\n\
                        inherits = \"release\"\n\n[profile.dev.package.v8]\nopt-level = 3\n";
        let names: Vec<String> = profiles_in(manifest)
            .into_iter()
            .map(|(dir, profile)| format!("{dir}:{profile}"))
            .collect();
        assert_eq!(
            names,
            ["debug:dev", "release:release", "profiling:profiling"]
        );
        // the workspace's own manifest reads too
        assert!(workspace_profiles(&crate::root()).unwrap().len() >= 2);
    }

    #[test]
    fn the_pin_matches_the_lockfile_and_the_cargo_config() {
        let root = crate::root();
        let lock = fs::read_to_string(root.join("Cargo.lock")).unwrap();
        assert_eq!(locked_versions(&lock, "v8"), [VERSION]);
        let config = fs::read_to_string(root.join(".cargo/config.toml")).unwrap();
        assert!(
            config.contains(&format!("value = \"{}\"", relative_path())),
            "{config}"
        );
        assert!(
            config.contains(&format!("RUSTY_V8_ARCHIVE_SHA256 = \"{SHA256}\"")),
            "{config}"
        );
    }

    #[test]
    fn a_linked_library_off_the_pin_fails_with_the_remedy() {
        let dir = std::env::temp_dir().join(format!("xtask_verify_linked_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // a profile the build script never wrote is an error too, not a pass
        let error = verify_linked(&dir, Profile::Debug).unwrap_err();
        assert!(matches!(error, ArchiveError::Io { .. }), "{error}");
        // each profile's remedy cleans that profile's copy
        for (profile, remedy) in [
            (Profile::Debug, "Fix: `cargo clean -p v8`, then"),
            (Profile::Release, "Fix: `cargo clean -p v8 --release`, then"),
            (
                Profile::Profiling,
                "Fix: `cargo clean -p v8 --profile profiling`, then",
            ),
        ] {
            let lib = dir.join(profile.dir()).join("build/gn_out/obj");
            fs::create_dir_all(&lib).unwrap();
            fs::write(lib.join("librusty_v8.a"), b"tampered").unwrap();
            let error = verify_linked(&dir, profile).unwrap_err();
            assert!(
                matches!(error, ArchiveError::LinkedMismatch { .. }),
                "{error}"
            );
            assert!(error.to_string().contains(remedy), "{profile:?}: {error}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_copy_needs_healing_only_after_a_v8_build() {
        let dir = std::env::temp_dir().join(format!("xtask_copy_missing_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // a fresh build directory: nothing to heal, the first build writes the copy
        assert!(!copy_is_missing(&dir, "debug"));
        let build = dir.join("debug/build");
        // the build script's own compile, and its run not yet finished
        fs::create_dir_all(build.join("v8/0123/out")).unwrap();
        fs::create_dir_all(build.join("v8/4567/run")).unwrap();
        // the lock cargo keeps beside the units, no unit of its own
        fs::write(build.join("v8/v8.fslock"), b"").unwrap();
        // another package's finished run
        fs::create_dir_all(build.join("other/0123/run")).unwrap();
        fs::write(build.join("other/0123/run/stdout"), b"").unwrap();
        assert!(!copy_is_missing(&dir, "debug"));
        fs::write(build.join("v8/4567/run/stdout"), b"").unwrap();
        assert!(copy_is_missing(&dir, "debug"));
        assert!(!copy_is_missing(&dir, "release"));
        let lib = build.join("gn_out/obj");
        fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("librusty_v8.a"), b"").unwrap();
        assert!(!copy_is_missing(&dir, "debug"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_partial_download_is_named_for_cleanup() {
        // `download` names its temporary file this way, and `remove_partials` matches it
        let partial = Path::new(FILE_NAME).with_extension("partial-1");
        let prefix = partial_prefix(Path::new(FILE_NAME));
        assert!(
            partial.to_string_lossy().starts_with(&prefix),
            "{partial:?}"
        );
    }
}
