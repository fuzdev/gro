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
mod tests {
    use super::*;

    /// Commits in the checkout at `root`, passing `extra` (such as
    /// `--allow-empty`) and the message.
    fn commit(root: &Path, extra: &[&str], message: &str) {
        let mut args = vec!["commit", "--quiet"];
        args.extend(extra);
        args.extend(["-m", message]);
        test_git(root, &args);
    }

    /// A fresh checkout with one commit, at `<temp>/<name>/repo`.
    fn git_checkout(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("{name}_{}", std::process::id()));
        let root = base.join("repo");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "--quiet"]).unwrap();
        commit(&root, &["--allow-empty"], "init");
        (base, root)
    }

    #[test]
    fn the_history_inside_the_checkout_is_not_a_change() {
        let (base, root) = git_checkout("gro_bench_git_inside");
        let history = root.join("sub/history.jsonl");
        fs::create_dir_all(history.parent().unwrap()).unwrap();
        fs::write(&history, "{}\n").unwrap();
        let clean = GitState::read(&root, &history).unwrap().dirty;
        // any other new file is a change
        fs::write(root.join("other.txt"), "x").unwrap();
        let dirty = GitState::read(&root, &history).unwrap().dirty;
        fs::remove_dir_all(&base).unwrap();
        assert!(!clean);
        assert!(dirty);
    }

    #[test]
    fn a_checkout_state_names_its_changes() {
        let (base, root) = git_checkout("gro_bench_git_checkout_state");
        fs::write(root.join("tracked.txt"), "a").unwrap();
        git(&root, &["add", "."]).unwrap();
        commit(&root, &[], "add");
        let found = checkout_root(&root.join("tracked.txt"));
        let canonical = root.canonicalize().unwrap();
        let clean = CheckoutState::read(&root).unwrap();
        fs::write(root.join("tracked.txt"), "b").unwrap();
        let edited = CheckoutState::read(&root).unwrap();
        fs::write(root.join("new.txt"), "c").unwrap();
        let untracked = CheckoutState::read(&root).unwrap();
        // the same untracked file with other contents
        fs::write(root.join("new.txt"), "d").unwrap();
        let rewritten = CheckoutState::read(&root).unwrap();
        let again = CheckoutState::read(&root).unwrap();
        let outside = checkout_root(&base);
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(found, Some(canonical));
        assert_eq!(outside, None);
        assert_eq!(clean.sha.len(), 40);
        assert!(!clean.dirty);
        assert_eq!(clean.changes_blake3, None);
        assert!(edited.dirty);
        let hashes = [&edited, &untracked, &rewritten].map(|state| {
            assert_eq!(state.sha, clean.sha);
            state.changes_blake3.clone().unwrap()
        });
        assert_ne!(hashes[0], hashes[1]);
        assert_ne!(hashes[1], hashes[2]);
        assert_eq!(again, rewritten);
    }

    #[test]
    fn a_checkouts_config_changes_neither_its_dirty_flag_nor_its_hash() {
        let (base, root) = git_checkout("gro_bench_git_config");
        fs::create_dir_all(root.join("collections/c")).unwrap();
        fs::write(root.join("collections/c/x.ts"), "a\n\nb\n").unwrap();
        fs::write(root.join("é.txt"), "a").unwrap();
        git(&root, &["add", "."]).unwrap();
        commit(&root, &[], "add");
        let history = root.join("history.jsonl");
        // only untracked changes first, then edits too
        fs::write(root.join("collections/c/new.ts"), "c").unwrap();
        let untracked_plain = CheckoutState::read(&root).unwrap();
        fs::write(root.join("collections/c/x.ts"), "a\n\nB\n").unwrap();
        fs::write(root.join("é.txt"), "b").unwrap();
        let edited_plain = CheckoutState::read(&root).unwrap();
        for setting in [
            "status.showUntrackedFiles=no",
            "core.quotePath=false",
            "diff.suppressBlankEmpty=true",
            "diff.noprefix=true",
            "diff.algorithm=histogram",
            "diff.context=9",
            "diff.renames=copies",
            // would run a program, and change the output, if it were honored
            "diff.external=false",
        ] {
            let (key, value) = setting.split_once('=').unwrap();
            git(&root, &["config", key, value]).unwrap();
        }
        let edited = CheckoutState::read(&root).unwrap();
        // back to only the untracked file, which `status` now doesn't list
        git(&root, &["checkout", "--quiet", "--", "."]).unwrap();
        let untracked = CheckoutState::read(&root).unwrap();
        let git_dirty = GitState::read(&root, &history).unwrap().dirty;
        let corpora = read_corpora_collection(&root, "c");
        fs::remove_dir_all(&base).unwrap();
        assert!(untracked.dirty);
        assert_eq!(untracked, untracked_plain);
        assert_eq!(edited, edited_plain);
        assert_ne!(edited.changes_blake3, untracked.changes_blake3);
        assert!(git_dirty);
        assert!(matches!(corpora, Err(BenchError::CorporaDirty { .. })));
    }

    /// Writes `files` (relative to `collections/`) in the checkout at `root`
    /// and commits them.
    fn commit_collections(root: &Path, files: &[(&str, &str)], message: &str) {
        for (path, content) in files {
            let path = root.join("collections").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        git(root, &["add", "--all"]).unwrap();
        commit(root, &[], message);
    }

    #[test]
    fn a_corpora_collection_is_read_by_its_own_tree() {
        let (base, root) = git_checkout("gro_bench_git_corpora");
        commit_collections(&root, &[("a/x.ts", "export {};\n"), ("b/y.ts", "")], "add");
        let tree = read_corpora_collection(&root, "a").unwrap();
        let expected = git(&root, &["rev-parse", "HEAD:collections/a"]).unwrap();
        // a commit that adds, edits, and renames other collections leaves it
        fs::rename(root.join("collections/b"), root.join("collections/b2")).unwrap();
        commit_collections(&root, &[("b2/y.ts", "edited"), ("new/z.ts", "")], "others");
        let after_others = read_corpora_collection(&root, "a").unwrap();
        // a commit inside it moves it
        commit_collections(&root, &[("a/x.ts", "export const x = 1;\n")], "edit a");
        let after_edit = read_corpora_collection(&root, "a").unwrap();
        let missing = read_corpora_collection(&root, "nope");
        // a file of the name isn't a collection
        commit_collections(&root, &[("file", "")], "file");
        let not_a_dir = read_corpora_collection(&root, "file");
        let outside = read_corpora_collection(&base, "a");
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(tree, expected.trim());
        assert_eq!(tree.len(), 40);
        assert_eq!(after_others, tree);
        assert_ne!(after_edit, tree);
        assert!(
            matches!(&missing, Err(BenchError::CollectionNotFound { name, .. }) if name == "nope"),
            "{missing:?}"
        );
        assert!(
            matches!(&not_a_dir, Err(BenchError::CollectionNotFound { name, .. }) if name == "file"),
            "{not_a_dir:?}"
        );
        // outside a checkout is git failing, not a missing collection
        assert!(
            matches!(outside, Err(BenchError::CommandFailed { .. })),
            "{outside:?}"
        );
    }

    #[test]
    fn only_local_changes_in_the_collection_read_are_refused() {
        let (base, root) = git_checkout("gro_bench_git_corpora_dirty");
        commit_collections(
            &root,
            &[("a/x.ts", ""), ("ab/y.ts", ""), ("b/z.ts", "")],
            "add",
        );
        let tree = read_corpora_collection(&root, "a").unwrap();
        // changes outside `collections/a/`: the root, another collection, and
        // a sibling sharing its name's prefix, edited and untracked
        fs::write(root.join("README.md"), "x").unwrap();
        fs::write(root.join("collections/b/z.ts"), "edited").unwrap();
        fs::write(root.join("collections/b/new.ts"), "").unwrap();
        fs::write(root.join("collections/ab/y.ts"), "edited").unwrap();
        fs::write(root.join("collections/a.ts"), "").unwrap();
        let elsewhere = read_corpora_collection(&root, "a");
        // an untracked file inside it
        fs::write(root.join("collections/a/new.ts"), "").unwrap();
        let untracked = read_corpora_collection(&root, "a");
        fs::remove_file(root.join("collections/a/new.ts")).unwrap();
        // an edit inside it
        fs::write(root.join("collections/a/x.ts"), "edited").unwrap();
        let edited = read_corpora_collection(&root, "a");
        let other = read_corpora_collection(&root, "ab");
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(elsewhere.unwrap(), tree);
        for dirty in [untracked, edited] {
            assert!(
                matches!(&dirty, Err(BenchError::CorporaDirty { collection, .. }) if collection == "a"),
                "{dirty:?}"
            );
        }
        assert!(
            matches!(&other, Err(BenchError::CorporaDirty { collection, .. }) if collection == "ab"),
            "{other:?}"
        );
    }

    /// A tree inside a checkout that isn't its top level, as one exported
    /// into another repo, reads no commit, whatever the repo's state; the
    /// top level reads its own, through a symlink too.
    #[test]
    fn only_the_top_level_of_a_checkout_reads_its_commit() {
        let (base, root) = git_checkout("gro_bench_git_top_level");
        let export = root.join("vendor/export");
        fs::create_dir_all(&export).unwrap();
        fs::write(export.join("Cargo.toml"), "").unwrap();
        git(&root, &["add", "."]).unwrap();
        commit(&root, &[], "export");
        let history = export.join("history.jsonl");
        let inside = GitState::read(&export, &history);
        let link = base.join("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let through_link = GitState::read(&link, &link.join("history.jsonl"));
        let top = GitState::read(&root, &root.join("history.jsonl"));
        let top_level = root.canonicalize().unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert!(
            matches!(
                &inside,
                Err(error @ BenchError::NotCheckoutRoot { top_level: found, .. })
                    if *found == top_level && error.is_input_error()
            ),
            "{inside:?}"
        );
        let top = top.unwrap();
        assert!(!top.dirty);
        assert_eq!(through_link.unwrap(), top);
    }

    #[test]
    fn a_history_outside_the_checkout_gets_no_exclusion() {
        let (base, root) = git_checkout("gro_bench_git_outside");
        // the shape `std::path::absolute` leaves for `--history ../x.jsonl`
        for history in [root.join("../x.jsonl"), base.join("x.jsonl")] {
            let state = GitState::read(&root, &history).unwrap();
            assert!(!state.dirty, "{}", history.display());
        }
        fs::write(root.join("other.txt"), "x").unwrap();
        let state = GitState::read(&root, &root.join("../x.jsonl")).unwrap();
        fs::remove_dir_all(&base).unwrap();
        assert!(state.dirty);
    }

    /// The variables naming the checkout [`git_reads_in_a_child`] reads and
    /// the commit it expects there, set only by its parent.
    const CHILD_ROOT: &str = "GRO_BENCH_GIT_CHILD_ROOT";
    const CHILD_SHA: &str = "GRO_BENCH_GIT_CHILD_SHA";

    /// A read inherits no `GIT_*` variable: run in a child of this test
    /// binary whose `GIT_DIR` and `GIT_WORK_TREE` name another checkout, it
    /// reads the checkout it names, where a plain `git` reads the other one.
    #[test]
    fn a_read_ignores_the_variables_that_redirect_git() {
        let (base, root) = git_checkout("gro_bench_git_env");
        let (decoy_base, decoy) = git_checkout("gro_bench_git_env_decoy");
        commit(&decoy, &["--allow-empty"], "decoy");
        let sha = git(&root, &["rev-parse", "HEAD"]).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "git::tests::git_reads_in_a_child",
                "--include-ignored",
                "--nocapture",
            ])
            .env(CHILD_ROOT, &root)
            .env(CHILD_SHA, sha.trim())
            .env("GIT_DIR", decoy.join(".git"))
            .env("GIT_WORK_TREE", &decoy)
            .output()
            .unwrap();
        fs::remove_dir_all(&base).unwrap();
        fs::remove_dir_all(&decoy_base).unwrap();
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success(), "{printed}");
        assert!(printed.contains("1 passed"), "{printed}");
    }

    /// [`a_read_ignores_the_variables_that_redirect_git`]'s child.
    #[test]
    #[ignore = "run by a_read_ignores_the_variables_that_redirect_git in a child"]
    fn git_reads_in_a_child() {
        let (Some(root), Some(sha)) = (std::env::var_os(CHILD_ROOT), std::env::var(CHILD_SHA).ok())
        else {
            return;
        };
        let root = PathBuf::from(root);
        // the variables redirect a plain `git`
        let plain = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        assert!(plain.status.success());
        assert_ne!(String::from_utf8_lossy(&plain.stdout).trim(), sha);
        assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap().trim(), sha);
        assert_eq!(CheckoutState::read(&root).unwrap().sha, sha);
    }
}
