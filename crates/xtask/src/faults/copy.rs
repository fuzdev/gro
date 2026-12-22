//! The copy of the checkout `cargo xtask faults` plants in: the files git
//! tracks and the ones it doesn't ignore, as they are in the working tree,
//! under cargo's target directory, where git and every tool that skips
//! ignored files leave it alone. The checkout is only read, so it can be
//! edited and built while a run goes on, and a run that was killed leaves
//! nothing in it.
//!
//! A run starts by syncing the copy: a file is written only when its bytes
//! differ, so cargo rebuilds what changed since the last run, and a fault a
//! killed run left is overwritten. The checkout's `node_modules` and its V8
//! archive, which git ignores and the build reads, are links to the
//! checkout's own.
//!
//! The copy builds into a target directory of its own, since cargo keys a
//! package's artifacts by its path in the workspace, not the workspace's, and
//! would take the checkout's for the copy's. It builds with no debug
//! information, which no fault's test reads and which is most of what a
//! rebuild writes, and incrementally, whatever the environment says
//! (`rust-cache` turns it off in CI), since a run rebuilds one crate again
//! and again.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

use gro_bench::git::git_command;
use gro_bench::lock::{DirLock, LockError, LockIoError, try_lock_dir};

use crate::cmd::CargoDirs;
use crate::error::XtaskError;

/// What the copy takes from the checkout by a link, from the root: the
/// packages the snapshot build and the tests read, and the pinned V8
/// archive's directory, which `.cargo/config.toml` names from the root.
const LINKED: [&str; 2] = ["node_modules", "target/rusty_v8"];

/// The copy, locked for as long as it lives.
#[derive(Debug)]
pub struct Copy {
    /// Its root, laid out as the checkout's.
    pub root: PathBuf,
    /// Its cargo target directory.
    pub target: PathBuf,
    /// Its cargo build directory, beneath the checkout's own.
    build: PathBuf,
    _lock: DirLock,
}

impl Copy {
    /// Locks the copy of the checkout at `root`, refusing while another run
    /// holds it, and syncs it.
    pub fn sync(root: &Path, cargo: &CargoDirs) -> Result<Self, XtaskError> {
        let dir = cargo.target.join("xtask_faults");
        let lock = try_lock_dir(&dir).map_err(|error| match error {
            LockError::Held { path, holder } => XtaskError::faults_input(format!(
                "another run, process {}, holds {}: wait for it",
                holder.as_deref().unwrap_or("unknown"),
                path.display()
            )),
            LockError::Io(LockIoError { path, source }) => {
                XtaskError::io("take the lock", &path, source)
            }
        })?;
        let copy = Self {
            root: dir.join("tree"),
            // beside the lock's directory, never in it: `rust-cache` keeps a
            // nested target directory by the tag cargo writes in one it makes
            target: cargo.target.join("xtask_faults_target"),
            build: cargo.build.join("xtask_faults_target"),
            _lock: lock,
        };
        sync_files(root, &copy.root, &listed(root)?)?;
        for path in LINKED {
            link(&root.join(path), &copy.root.join(path))?;
        }
        Ok(copy)
    }

    /// What each cargo run in the copy takes beside the environment.
    pub fn cargo_env(&self) -> Vec<(&'static str, String)> {
        vec![
            ("CARGO_TARGET_DIR", self.target.display().to_string()),
            ("CARGO_BUILD_BUILD_DIR", self.build.display().to_string()),
            ("CARGO_INCREMENTAL", "1".to_owned()),
            ("CARGO_PROFILE_DEV_DEBUG", "0".to_owned()),
        ]
    }
}

/// The files of the checkout at `root` git tracks or doesn't ignore, from
/// the root, those deleted from the working tree left out.
fn listed(root: &Path) -> Result<BTreeSet<PathBuf>, XtaskError> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
    let output = git_command()
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|source| XtaskError::Spawn {
            display: "git ls-files".to_owned(),
            source,
        })?;
    if !output.status.success() {
        return Err(XtaskError::Failed(format!(
            "git ls-files failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let text = String::from_utf8(output.stdout)
        .map_err(|error| XtaskError::Failed(format!("git listed a path not UTF-8: {error}")))?;
    Ok(text
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .filter(|path| root.join(path).symlink_metadata().is_ok())
        .collect())
}

/// Makes the files beneath `to` those of `from` that `files` lists, by
/// bytes, mode, and link, writing only what differs, and removes any other
/// but what [`LINKED`] names.
fn sync_files(from: &Path, to: &Path, files: &BTreeSet<PathBuf>) -> Result<(), XtaskError> {
    fs::create_dir_all(to).map_err(|error| XtaskError::io("create", to, error))?;
    remove_unlisted(to, Path::new(""), files)?;
    for file in files {
        let (source, copy) = (from.join(file), to.join(file));
        if let Some(parent) = copy.parent() {
            fs::create_dir_all(parent).map_err(|error| XtaskError::io("create", parent, error))?;
        }
        let read = |error| XtaskError::io("read", &source, error);
        let metadata = source.symlink_metadata().map_err(read)?;
        if metadata.is_symlink() {
            link(&fs::read_link(&source).map_err(read)?, &copy)?;
            continue;
        }
        let bytes = fs::read(&source).map_err(read)?;
        if copy.is_symlink() {
            fs::remove_file(&copy).map_err(|error| XtaskError::io("remove", &copy, error))?;
        }
        if fs::read(&copy).ok().as_ref() != Some(&bytes) {
            fs::write(&copy, &bytes).map_err(|error| XtaskError::io("write", &copy, error))?;
        }
        let mode = metadata.permissions().mode();
        let has = fs::metadata(&copy).map_err(|error| XtaskError::io("read", &copy, error))?;
        if has.permissions().mode() != mode {
            fs::set_permissions(&copy, fs::Permissions::from_mode(mode))
                .map_err(|error| XtaskError::io("set the mode of", &copy, error))?;
        }
    }
    Ok(())
}

/// Removes each file beneath `to` at `within` that `files` doesn't list,
/// and each directory that leaves empty, but for what [`LINKED`] names.
fn remove_unlisted(to: &Path, within: &Path, files: &BTreeSet<PathBuf>) -> Result<(), XtaskError> {
    let dir = to.join(within);
    let read = |error| XtaskError::io("read", &dir, error);
    for entry in fs::read_dir(&dir).map_err(read)? {
        let entry = entry.map_err(read)?;
        let path = within.join(entry.file_name());
        if LINKED.iter().any(|linked| path == Path::new(linked)) || files.contains(&path) {
            continue;
        }
        let at = entry.path();
        if entry.file_type().map_err(read)?.is_dir() {
            remove_unlisted(to, &path, files)?;
            match fs::remove_dir(&at) {
                Err(error) if error.kind() != ErrorKind::DirectoryNotEmpty => {
                    return Err(XtaskError::io("remove", &at, error));
                }
                _ => {}
            }
        } else {
            fs::remove_file(&at).map_err(|error| XtaskError::io("remove", &at, error))?;
        }
    }
    Ok(())
}

/// Makes `at` a link to `to`, leaving one that already is.
fn link(to: &Path, at: &Path) -> Result<(), XtaskError> {
    match fs::read_link(at) {
        Ok(target) if target == to => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if let Some(parent) = at.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| XtaskError::io("create", parent, error))?;
            }
        }
        _ => fs::remove_file(at).map_err(|error| XtaskError::io("remove", at, error))?,
    }
    symlink(to, at).map_err(|error| XtaskError::io("link", at, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory under cargo's own for tests, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask_faults_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_sync_writes_what_differs_and_removes_what_is_gone() {
        let dir = scratch("sync");
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir_all(from.join("a/b")).unwrap();
        for (file, text) in [("same", "1"), ("a/b/changed", "2"), ("a/unlisted", "3")] {
            fs::write(from.join(file), text).unwrap();
        }
        symlink("same", from.join("linked")).unwrap();
        fs::set_permissions(from.join("same"), fs::Permissions::from_mode(0o755)).unwrap();
        let files: BTreeSet<PathBuf> = ["same", "a/b/changed", "linked"].map(PathBuf::from).into();
        sync_files(&from, &to, &files).unwrap();
        assert!(!to.join("a/unlisted").exists());
        assert_eq!(fs::read_link(to.join("linked")).unwrap(), Path::new("same"));
        assert_eq!(
            fs::metadata(to.join("same")).unwrap().permissions().mode() & 0o777,
            0o755
        );

        // a fault left planted, a file and a directory gone from the
        // checkout, and what the copy links
        let written = fs::metadata(to.join("same")).unwrap().modified().unwrap();
        fs::write(to.join("a/b/changed"), "planted").unwrap();
        fs::create_dir_all(to.join("gone/deep")).unwrap();
        fs::write(to.join("gone/deep/file"), "").unwrap();
        fs::write(to.join("gone_too"), "").unwrap();
        link(&from, &to.join(LINKED[0])).unwrap();
        link(&from, &to.join(LINKED[1])).unwrap();
        sync_files(&from, &to, &files).unwrap();
        assert_eq!(fs::read(to.join("a/b/changed")).unwrap(), b"2");
        assert!(!to.join("gone").exists() && !to.join("gone_too").exists());
        assert!(to.join(LINKED[0]).is_symlink() && to.join(LINKED[1]).is_symlink());
        // untouched, so cargo doesn't rebuild it
        let kept = fs::metadata(to.join("same")).unwrap().modified().unwrap();
        assert_eq!(kept, written);
        // the links are followed for no removal
        assert!(from.join("a/unlisted").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_checkout_s_files_are_listed_and_its_ignored_ones_are_not() {
        let files = listed(&crate::root()).unwrap();
        assert!(files.contains(Path::new("crates/xtask/src/faults/copy.rs")));
        assert!(files.contains(Path::new("Cargo.lock")));
        assert!(!files.iter().any(|file| file.starts_with("target")));
        assert!(!files.iter().any(|file| file.starts_with("node_modules")));
    }
}
