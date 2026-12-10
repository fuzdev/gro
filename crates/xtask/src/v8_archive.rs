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
//! ([`SHA256`]), which the build script checks the file against before every
//! copy, failing the build on a mismatch, so plain cargo links no other
//! archive unless the environment overrides the pin or sets
//! `RUSTY_V8_SKIP_DOWNLOAD` or `V8_FROM_SOURCE`. The build script reruns only
//! when one of the two values changes, not when the file does, and what it
//! copied last matched the pin in force then, so a build links the pinned
//! library until the pin changes, which reruns it.
//!
//! [`ensure`] refuses a path or hash other than the pin's and either switch
//! ([`UNCHECKED_SWITCHES`]), then verifies the archive before the xtask's
//! cargo runs, holding an exclusive lock on its directory
//! (`target/rusty_v8/lock`), so concurrent xtasks check and fetch it one at a
//! time. A file at the path that doesn't match is deleted, the `v8` crate's
//! build outputs are cleaned (`cargo clean -p v8`, every profile), and the
//! archive is fetched again.
//!
//! The path names the version, so a version change is a new value and
//! recopies. A fresh checkout runs `cargo xtask fetch-v8` (or any xtask that
//! builds) before plain cargo, which otherwise fails on the missing file.
//!
//! [`SHA256`] is of the `.gz` release asset, what `RUSTY_V8_ARCHIVE_SHA256`
//! names. Upstream publishes no checksum, so it is what the asset hashed to
//! when first fetched, cross-checked by a second download. A `v8` version in
//! `Cargo.lock` other than the pin's fails before anything builds against a
//! stale archive.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_bench::lock::{LockIoError, lock_dir_blocking};

/// The `v8` crate version the archive belongs to.
pub const VERSION: &str = "158.1.0";

/// The release asset: every profile links the release build, without pointer
/// compression or the sandbox, the only features that name an asset.
pub const FILE_NAME: &str = "librusty_v8_release_x86_64-unknown-linux-gnu.a.gz";

/// The SHA-256 of the `.gz` asset.
pub const SHA256: &str = "c5182b69b5530da17d086a99deb595509af439cc26cc3612713087ebd75b7894";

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
    /// A variable under which the `v8` build script links a library it
    /// doesn't check against the pin is set ([`UNCHECKED_SWITCHES`]).
    #[error(
        "{name} is {value:?}, under which the v8 build script links a V8 library it doesn't \
         check against the pinned archive. Fix: unset {name}, then rerun the xtask"
    )]
    UncheckedSwitch {
        /// The variable.
        name: &'static str,
        /// Its value.
        value: String,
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
/// cargo config disagrees with the pin, either of [`UNCHECKED_SWITCHES`] is
/// set, or the archive can't be fetched and verified.
pub fn ensure(root: &Path) -> Result<PathBuf, ArchiveError> {
    ensure_with(root, |name| std::env::var(name).ok())
}

/// [`ensure`], reading each variable through `read`.
fn ensure_with(
    root: &Path,
    read: impl Fn(&str) -> Option<String>,
) -> Result<PathBuf, ArchiveError> {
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
    let actual = read("RUSTY_V8_ARCHIVE");
    if actual.as_deref().map(Path::new) != Some(path.as_path()) {
        return Err(ArchiveError::PathMismatch {
            actual,
            expected: path,
        });
    }
    // the hash the `v8` build script checks the file against, from the same
    // config
    let pinned = read("RUSTY_V8_ARCHIVE_SHA256");
    if pinned.as_deref() != Some(SHA256) {
        return Err(ArchiveError::HashPinMismatch { actual: pinned });
    }
    refuse_unchecked(&read)?;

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

/// The variables under which the `v8` build script links a V8 library it
/// doesn't check against [`SHA256`]: `RUSTY_V8_SKIP_DOWNLOAD` links whatever
/// copy a previous build left, which may be another version's, and
/// `V8_FROM_SOURCE` compiles V8.
const UNCHECKED_SWITCHES: [&str; 2] = ["RUSTY_V8_SKIP_DOWNLOAD", "V8_FROM_SOURCE"];

/// Refuses each of [`UNCHECKED_SWITCHES`] that `read` gives a value the `v8`
/// build script reads as set: exactly `true`, `1`, or `yes`, as its
/// `env_bool` reads them, so any other value, or none, builds from the pin.
fn refuse_unchecked(read: impl Fn(&str) -> Option<String>) -> Result<(), ArchiveError> {
    for name in UNCHECKED_SWITCHES {
        if let Some(value) = read(name)
            && matches!(value.as_str(), "true" | "1" | "yes")
        {
            return Err(ArchiveError::UncheckedSwitch { name, value });
        }
    }
    Ok(())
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
    fn a_switch_the_build_script_reads_as_set_is_refused() {
        let only = |set: &'static str, value: &'static str| {
            move |name: &str| (name == set).then(|| value.to_owned())
        };
        for name in UNCHECKED_SWITCHES {
            for value in ["true", "1", "yes"] {
                let error = refuse_unchecked(only(name, value)).unwrap_err();
                assert!(
                    matches!(error, ArchiveError::UncheckedSwitch { name: refused, .. } if refused == name),
                    "{name}={value}: {error}"
                );
                assert!(
                    error.to_string().contains(&format!("Fix: unset {name}")),
                    "{error}"
                );
            }
            // values the build script doesn't read as set build from the pin
            for value in ["", "0", "false", "TRUE", "Yes", " 1", "1 "] {
                assert!(
                    refuse_unchecked(only(name, value)).is_ok(),
                    "{name}={value:?}"
                );
            }
        }
        assert!(refuse_unchecked(|_| None).is_ok());
        assert_eq!(
            UNCHECKED_SWITCHES,
            ["RUSTY_V8_SKIP_DOWNLOAD", "V8_FROM_SOURCE"]
        );
    }

    #[test]
    fn ensure_refuses_either_switch_before_it_touches_the_archive() {
        let root = crate::root();
        let path = root.join(relative_path()).display().to_string();
        for switch in UNCHECKED_SWITCHES {
            // the pinned path and hash, as cargo's config sets them, and the switch
            let read = |name: &str| match name {
                "RUSTY_V8_ARCHIVE" => Some(path.clone()),
                "RUSTY_V8_ARCHIVE_SHA256" => Some(SHA256.to_owned()),
                _ => (name == switch).then(|| "1".to_owned()),
            };
            let error = ensure_with(&root, read).unwrap_err();
            assert!(
                matches!(error, ArchiveError::UncheckedSwitch { name, .. } if name == switch),
                "{switch}: {error}"
            );
        }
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
