//! The git reads behind the run record: each checkout's state.
//!
//! They cover the gro checkout, the other checkouts a workload reads, and the
//! corpora collections a suite pins, beside the `git` calls they and the
//! collections' copies are made of.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::BenchError;
use crate::record::{CheckoutState, GitState};

impl GitState {
    /// Reads the state of the checkout at `root`, which must be its top
    /// level: a tree inside another checkout, as a copy exported into another
    /// repo, would read that repo's commit, so it's refused as outside git.
    /// The history file, when it's inside the checkout, doesn't count as a
    /// change: every run appends to it. A `history` that climbs out with `..`
    /// can't be named to git as an exclusion, so it gets none (callers pass a
    /// normalized path).
    ///
    /// # Errors
    ///
    /// Fails with [`BenchError::NotCheckoutRoot`] when `root` is inside a
    /// checkout but isn't its top level, and otherwise when `git` can't run
    /// or fails, as outside a checkout.
    pub fn read(root: &Path, history: &Path) -> Result<Self, BenchError> {
        if let Some(top_level) = checkout_root(root)
            && root.canonicalize().ok().as_ref() != Some(&top_level)
        {
            return Err(BenchError::NotCheckoutRoot {
                root: root.to_owned(),
                top_level,
            });
        }
        let sha = git(root, &["rev-parse", "HEAD"])?.trim().to_owned();
        // untracked files listed whatever `status.showUntrackedFiles` says
        let mut status_args = vec![
            "status".to_owned(),
            "--porcelain".to_owned(),
            "--untracked-files=normal".to_owned(),
        ];
        if let Some(relative) = history.strip_prefix(root).ok().filter(|relative| {
            relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        }) {
            status_args.push("--".to_owned());
            status_args.push(".".to_owned());
            status_args.push(format!(":(exclude){}", relative.display()));
        }
        let status_args: Vec<&str> = status_args.iter().map(String::as_str).collect();
        // raw bytes, since `core.quotePath=false` prints names that aren't UTF-8
        let dirty = !git_output(root, &status_args)?.trim_ascii().is_empty();
        Ok(Self { sha, dirty })
    }
}

/// The root of the git checkout holding `path` (a file or directory),
/// canonical, or `None` when it's in none or git can't say.
pub fn checkout_root(path: &Path) -> Option<PathBuf> {
    let dir = if path.is_dir() { path } else { path.parent()? };
    // quiet: outside a checkout is an answer here, not a failure
    let output = read_command(dir, &["rev-parse", "--show-toplevel"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let root = String::from_utf8(output.stdout).ok()?;
    PathBuf::from(root.trim_end_matches('\n'))
        .canonicalize()
        .ok()
}

impl CheckoutState {
    /// Reads the state of the checkout whose root is `root`.
    ///
    /// # Errors
    ///
    /// Fails when `git` can't run or fails, as outside a checkout, or an
    /// untracked file can't be read.
    pub fn read(root: &Path) -> Result<Self, BenchError> {
        let sha = git(root, &["rev-parse", "HEAD"])?.trim().to_owned();
        // the options a flag can pin set to git's default, so a user's diff
        // settings change neither the bytes nor what runs (no external diff,
        // textconv, or color)
        let diff = git_output(
            root,
            &[
                "-c",
                "core.quotePath=true",
                "-c",
                "diff.suppressBlankEmpty=false",
                "diff",
                "HEAD",
                "--binary",
                "--full-index",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--diff-algorithm=myers",
                "--indent-heuristic",
                "--unified=3",
                "--inter-hunk-context=0",
                "-O/dev/null",
            ],
        )?;
        // listed by `ls-files`, not `status`, which `status.showUntrackedFiles`
        // could make blind to them
        let untracked = git_output(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
        if diff.is_empty() && untracked.is_empty() {
            return Ok(Self {
                sha,
                dirty: false,
                changes_blake3: None,
            });
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(&diff);
        for name in untracked
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
        {
            let name_error = || BenchError::Read {
                path: root.to_owned(),
                source: io::Error::new(
                    io::ErrorKind::InvalidData,
                    "an untracked file's name isn't UTF-8",
                ),
            };
            let path = root.join(std::str::from_utf8(name).map_err(|_| name_error())?);
            let read_error = |source| BenchError::Read {
                path: path.clone(),
                source,
            };
            let meta = fs::symlink_metadata(&path).map_err(read_error)?;
            let contents = if meta.is_symlink() {
                fs::read_link(&path)
                    .map_err(read_error)?
                    .into_os_string()
                    .into_encoded_bytes()
            } else if meta.is_file() {
                fs::read(&path).map_err(read_error)?
            } else {
                // a nested checkout, listed as a directory, which its own
                // state would name
                Vec::new()
            };
            // each part length-prefixed, so no two lists hash alike
            for part in [name, &contents[..]] {
                hasher.update(&(part.len() as u64).to_le_bytes());
                hasher.update(part);
            }
        }
        Ok(Self {
            sha,
            dirty: true,
            changes_blake3: Some(hasher.finalize().to_hex().to_string()),
        })
    }
}

/// Reads the tree id of the corpora collection `name` (`collections/<name>`
/// at `HEAD`) of the checkout at `path`, refusing local changes under it.
///
/// The tree id wouldn't name a local change. Changes elsewhere in the
/// checkout, other collections included, don't count: no workload reads
/// them.
///
/// # Errors
///
/// Fails with [`BenchError::CollectionNotFound`] when `HEAD` has no directory
/// `collections/<name>`, [`BenchError::CorporaDirty`] on a local change under
/// it, and otherwise when `git` can't run or fails, as outside a checkout.
pub fn read_corpora_collection(path: &Path, name: &str) -> Result<String, BenchError> {
    let dir = format!("collections/{name}");
    let not_found = || BenchError::CollectionNotFound {
        corpora: path.to_owned(),
        name: name.to_owned(),
    };
    // `HEAD` itself must resolve, so a path outside a checkout fails as one
    git(path, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
    let tree = git(
        path,
        &["rev-parse", "--verify", "--quiet", &format!("HEAD:{dir}")],
    )
    .map_err(|error| match error {
        BenchError::CommandFailed { .. } => not_found(),
        other => other,
    })?
    .trim()
    .to_owned();
    // a file of that name isn't a collection
    if git(path, &["cat-file", "-t", &tree])?.trim() != "tree" {
        return Err(not_found());
    }
    // untracked files count too: the copy is written from the pinned tree, so
    // a local change of any kind would go unmeasured (listed whatever
    // `status.showUntrackedFiles` says); the pathspec is literal, so the name
    // never globs, and it matches the directory only, not a sibling sharing
    // its prefix
    let status = git_output(
        path,
        &[
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--",
            &format!(":(literal){dir}/"),
        ],
    )?;
    if !status.trim_ascii().is_empty() {
        return Err(BenchError::CorporaDirty {
            path: path.to_owned(),
            collection: name.to_owned(),
        });
    }
    Ok(tree)
}

/// Runs `git -C root` with `args` and returns its stdout as UTF-8, failing
/// when it can't run, exits unsuccessfully, or prints anything else, so no
/// name is ever read as another.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String, BenchError> {
    String::from_utf8(git_output(root, args)?).map_err(|error| BenchError::Spawn {
        command: git_command_line(root, args),
        source: io::Error::new(io::ErrorKind::InvalidData, error),
    })
}

/// Runs `git -C root` with `args` and returns its stdout's bytes, failing
/// when it can't run or exits unsuccessfully.
pub(crate) fn git_output(root: &Path, args: &[&str]) -> Result<Vec<u8>, BenchError> {
    let command = git_command_line(root, args);
    let output = read_command(root, args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| BenchError::Spawn {
            command: command.clone(),
            source,
        })?;
    if !output.status.success() {
        return Err(BenchError::CommandFailed {
            command,
            status: output.status,
        });
    }
    Ok(output.stdout)
}

/// A `git` command (found on `PATH`) inheriting no `GIT_*` variable.
///
/// It inherits no variable of this process's environment whose name starts
/// with `GIT_`, so it works in the repository its working directory or its
/// own flags name: `GIT_DIR`, `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY`,
/// `GIT_INDEX_FILE`, and the config variables, among others, would each
/// point it at another repository or change what it does there. A caller
/// sets what its command needs after.
pub fn git_command() -> Command {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    command
}

/// A `git` read of the checkout at `root`, by [`git_command`], stdin on the
/// null device, set up so the read is of the objects and writes nothing.
pub(crate) fn read_command(root: &Path, args: &[&str]) -> Command {
    let mut command = git_command();
    command
        .arg("-C")
        .arg(root)
        .args(args)
        // a local `git replace` would change the objects behind a matching id
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        // a read never writes the index: the checkout may be another's, in use
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null());
    command
}

/// The command line a git read names in its errors.
pub(crate) fn git_command_line(root: &Path, args: &[&str]) -> String {
    format!("git -C {} {}", root.display(), args.join(" "))
}

/// [`git`] for a test's throwaway checkout: a made-up identity, no signing,
/// and no line-ending conversions, ahead of `args`.
#[cfg(test)]
pub(crate) fn test_git(root: &Path, args: &[&str]) -> String {
    let mut full = vec![
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.autocrlf=false",
    ];
    full.extend(args);
    git(root, &full).unwrap()
}

#[cfg(test)]
mod tests;
