//! `cargo xtask bench --counters --base <rev>`'s other side: the release
//! snapshot `fgro` built at a git revision, in a clone of its own.
//!
//! The clone sits in `<base-dir>/src` (by default
//! `$XDG_CACHE_HOME/gro/bench_base`, else `~/.cache/gro/bench_base`), made
//! once with `git clone --shared --no-checkout` from the checkout, so it reads
//! the checkout's objects and never writes to it. Each build checks out the
//! revision there (detached, forced), links the checkout's V8 archives into
//! the clone's `target/rusty_v8/` so nothing downloads, and the checkout's
//! `node_modules` into the clone, where the build reads Gro's peers
//! ([`link_node_modules`]), and runs that
//! revision's own `cargo xtask build --release` with the clone's own target
//! directory, which stays between builds, so a later revision rebuilds only
//! what changed. The binary is copied out to `<base-dir>/bin/<sha>/fgro`,
//! where the next build can't replace it mid-run. The clone is outside the
//! checkout because cargo reads the `.cargo/config.toml` of every directory
//! above the one it runs in: inside the checkout, the checkout's config would
//! fill in whatever the revision's lacks.
//!
//! The revision's build starts from a cleared environment holding only
//! [`BASE_BUILD_ENV`], so it builds with the toolchain its own
//! `rust-toolchain.toml` pins: `cargo xtask` runs with rustup's
//! `RUSTUP_TOOLCHAIN` set to the checkout's pin, and cargo's `CARGO`,
//! `CARGO_*`, `RUSTY_V8_ARCHIVE`, and `LD_LIBRARY_PATH` naming the checkout
//! and its toolchain. After the build, the revision's `rustc --version`, run
//! the same way in the clone, must match its pin when the pin is a version
//! number ([`check_pin`]).
//!
//! The base dir is the bench's only when it's missing, empty, holding
//! nothing but a lock file an earlier run left, or marked by an earlier
//! run's `.bench-base` ([`take`], by `check-reproducible`'s rule,
//! [`crate::owned_dir`]); any other, a checkout named by mistake among
//! them, is refused before anything in it is checked out, removed, or
//! written, and so is a clone lacking the revision's commit, as one made
//! from another checkout lacks it, or a clone that is a symlink or whose
//! `.git` is no directory, whose forced checkout would write the tree it
//! links to or the repository its `.git` names ([`check_clone`]). Its git
//! commands inherit no `GIT_*` variable, any of which could point git at
//! another repository or its objects ([`git_command`]). An A/B
//! holds an exclusive `flock` on `<base-dir>/lock` from the build to the end
//! of its run, so two A/Bs on one base dir can't check out under each other
//! or replace a binary mid-run.
//!
//! The clone is made under a temporary name beside `src` and renamed into
//! place once it's complete, so a clone cut off midway is never taken for
//! one.
//!
//! The base reads the checkout's installed peers, held to the BLAKE3 its
//! own `src/peer_cache.json` pins, so an A/B can't span a change to the
//! locked peers: the base's build fails on the pin, naming the file. Such
//! a change is measured against a base that pins the same install.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_bench::git::git_command;
use gro_bench::lock::{DirLock, LockError, LockIoError, try_lock_dir};

use crate::cmd::{StepResult, run_git};
use crate::error::XtaskError;
use crate::owned_dir::Owner;

/// The variables the base build keeps from this process's environment; every
/// other is cleared.
///
/// - `PATH`: finds `cargo` and `rustc` (rustup's proxies, which then read the
///   revision's pin), `git`, and the linker
/// - `HOME`: rustup's and cargo's default homes, and git's config
/// - `RUSTUP_HOME`, `CARGO_HOME`: the homes, when set elsewhere, so the
///   installed toolchains and the registry cache are found
/// - `CARGO_BUILD_JOBS`: the caller's cap on the build's load
/// - `TMPDIR`: where rustc and the linker write temporary files, when moved
/// - `RUSTFLAGS`: the caller's flags, which the head's build takes too, so the
///   A/B builds both sides alike
pub const BASE_BUILD_ENV: [&str; 7] = [
    "PATH",
    "HOME",
    "RUSTUP_HOME",
    "CARGO_HOME",
    "CARGO_BUILD_JOBS",
    "TMPDIR",
    "RUSTFLAGS",
];

/// The caller's variables that configure how cargo compiles, which the
/// head's build takes and the base's cleared environment would drop, so an
/// A/B with any set would compare two configurations: `RUSTC`,
/// `CARGO_ENCODED_RUSTFLAGS`, `CARGO_INCREMENTAL`, and every `CARGO_BUILD_*`
/// (but `CARGO_BUILD_JOBS`, which changes no output), `CARGO_PROFILE_*`, and
/// `CARGO_TARGET_*` (but `CARGO_TARGET_DIR`, which only places it). The A/B
/// refuses them rather than mirror them: cargo's set of variables grows, and
/// a refusal can't miss one silently the way a list passed through can, only
/// loudly. `RUSTFLAGS`, the common one, passes through ([`BASE_BUILD_ENV`]).
pub fn codegen_overrides(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut found: Vec<String> = names
        .into_iter()
        .filter(|name| {
            matches!(
                name.as_str(),
                "RUSTC" | "CARGO_ENCODED_RUSTFLAGS" | "CARGO_INCREMENTAL"
            ) || (name.starts_with("CARGO_BUILD_") && name != "CARGO_BUILD_JOBS")
                || name.starts_with("CARGO_PROFILE_")
                || (name.starts_with("CARGO_TARGET_") && name != "CARGO_TARGET_DIR")
        })
        .collect();
    found.sort();
    found
}

/// A base build: the copy of the binary and the `rustc --version` line of
/// the toolchain that built it.
#[derive(Debug)]
pub struct BaseBuild {
    pub binary: PathBuf,
    pub rustc: String,
}

/// A command for `program` in `dir` with the cleared environment of
/// [`BASE_BUILD_ENV`].
pub fn clean_command(program: &str, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().current_dir(dir);
    for key in BASE_BUILD_ENV {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command
}

/// What `rustc --version` prints to stdout from `command`, a `rustc`
/// command set up as the caller wants it, trimmed; failing when it exits
/// unsuccessfully or prints nothing.
pub fn rustc_version(mut command: Command) -> Result<String, XtaskError> {
    let output = super::probe_version(&mut command).map_err(|source| XtaskError::Spawn {
        display: "rustc --version".to_owned(),
        source,
    })?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(XtaskError::Failed(format!(
            "rustc --version failed ({}): {}",
            output.status, output.stderr
        )));
    }
    Ok(output.stdout)
}

/// The `channel` a `rust-toolchain.toml`'s text pins, when it names one.
fn pinned_channel(toml: &str) -> Option<String> {
    toml.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "channel").then(|| value.trim().trim_matches('"').to_owned())
    })
}

/// Whether `rustc`, a `rustc --version` line, is the toolchain `channel`
/// pins, or `None` when the channel isn't a version number (`stable`, a
/// dated nightly) and so can't be checked from the line.
fn check_pin(rustc: &str, channel: &str) -> Option<bool> {
    let parts: Vec<&str> = channel.split('.').collect();
    let numeric = (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !numeric {
        return None;
    }
    let version = rustc.strip_prefix("rustc ")?.split(' ').next()?;
    Some(if parts.len() == 3 {
        version == channel
    } else {
        version.strip_prefix(channel)?.starts_with('.')
    })
}

/// The file that marks a directory as the bench's base dir.
const MARKER: &str = ".bench-base";

/// What [`MARKER`] holds, for whoever finds it.
const MARKER_TEXT: &str = "This directory is `cargo xtask bench --base`'s: each run checks out a \
                           revision in its src/ by force and replaces the binaries in its bin/.\n";

/// The bench as its base dir's owner ([`crate::owned_dir`]).
const OWNER: Owner = Owner {
    marker: MARKER,
    marker_text: MARKER_TEXT,
    foreign: |dir, others| {
        XtaskError::bench_input(format!(
            "the base dir {} holds files ({}) and no {MARKER}, so the bench can't tell it's its \
             own to check out and build in: pass another --base-dir, or, if an earlier bench \
             --base made it, remove it, or mark it as the bench's with an empty {MARKER} file in \
             it",
            dir.display(),
            others.join(", ")
        ))
    },
    not_a_directory: |dir| {
        XtaskError::bench_input(format!(
            "the base dir {} isn't a directory; pass another --base-dir",
            dir.display()
        ))
    },
};

/// Refuses `dir` unless it's one the bench may take as its base dir
/// ([`OWNER`]), reading it and writing nothing: the check [`take`] makes
/// first, for a caller to make before work that would be wasted on a dir
/// it can't take.
pub fn check(dir: &Path) -> StepResult {
    OWNER.check(dir)
}

/// Takes `dir` as the bench's base dir, returning its [`lock`]: refused
/// unless [`OWNER`] says it may be, before the lock is taken, whose file it
/// would otherwise write, and again once it's held; then marked, so the
/// next run takes it as its own.
pub fn take(dir: &Path) -> Result<DirLock, XtaskError> {
    OWNER.check(dir)?;
    let held = lock(dir)?;
    OWNER.check(dir)?;
    OWNER.mark(dir)?;
    Ok(held)
}

/// Takes `<dir>/lock` without waiting, the lock an A/B holds on its base dir
/// ([`gro_bench::lock`]), released when dropped or on any exit, writing this
/// process's id into it for another's refusal to name. A lock another process
/// holds is refused, naming the id it wrote.
fn lock(dir: &Path) -> Result<DirLock, XtaskError> {
    try_lock_dir(dir).map_err(|error| match error {
        LockError::Held { path, holder } => XtaskError::bench_input(format!(
            "the base dir {} is in use by process {} (it holds {}); wait for it, \
             or pass another --base-dir",
            dir.display(),
            holder.as_deref().unwrap_or("unknown"),
            path.display()
        )),
        LockError::Io(LockIoError { source, .. }) => {
            XtaskError::io("lock the base dir", dir, source)
        }
    })
}

/// The base build's directory: `--base-dir`, or the cache's.
pub fn base_dir(given: Option<PathBuf>) -> Result<PathBuf, XtaskError> {
    if let Some(dir) = given {
        return std::path::absolute(&dir).map_err(|error| {
            XtaskError::bench_usage(format!("invalid --base-dir {}: {error}", dir.display()))
        });
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .ok_or_else(|| {
            XtaskError::bench_usage("neither XDG_CACHE_HOME nor HOME is set; pass --base-dir")
        })?;
    Ok(cache.join("gro").join("bench_base"))
}

/// The commit `rev` names in the checkout at `root`.
pub fn resolve(root: &Path, rev: &str) -> Result<String, XtaskError> {
    let output = git_command()
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
        .arg(format!("{rev}^{{commit}}"))
        .output()
        .map_err(|source| XtaskError::Spawn {
            display: "git".to_owned(),
            source,
        })?;
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || sha.is_empty() {
        return Err(XtaskError::bench_usage(format!(
            "--base {rev} names no commit in {}",
            root.display()
        )));
    }
    Ok(sha)
}

/// Refuses `dir`'s clone, when it has one, unless it holds the commit
/// `sha` that `--base <rev>` names in the checkout at `root`, reading it and
/// writing nothing. The clone reads the objects of the checkout it was made
/// from, so one made from another checkout lacks this one's commits, and
/// [`build`] would fail at its checkout. The clone is named by its own
/// `.git`, so one that is no repository is refused, never passed by a
/// repository git would find above it. A clone that is a symlink, or whose
/// `.git` exists but is no directory (a symlink, or a `gitdir:` file), is
/// refused before git runs there, since the forced checkout [`build`] runs
/// in it would write the tree it links to or the repository its `.git`
/// names, a checkout of gro's among them; `git clone` makes `.git` a
/// directory, so no clone the bench made is refused. A dir without a clone
/// passes: [`build`] makes one from `root`.
pub fn check_clone(root: &Path, dir: &Path, rev: &str, sha: &str) -> StepResult {
    let src = dir.join("src");
    if fs::symlink_metadata(&src).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(XtaskError::bench_input(format!(
            "the base dir's clone {} is a symlink, and the bench's forced checkout there would \
             write the tree it links to: remove the link for the bench to clone {} again, or \
             pass another --base-dir",
            src.display(),
            root.display()
        )));
    }
    let git_dir = src.join(".git");
    if fs::symlink_metadata(&git_dir).is_ok_and(|metadata| !metadata.is_dir()) {
        return Err(XtaskError::bench_input(format!(
            "the base dir's clone's .git {} is no directory, and the bench's forced checkout \
             there would write the repository it names: remove the clone for the bench to \
             clone {} again, or pass another --base-dir",
            git_dir.display(),
            root.display()
        )));
    }
    if !git_dir.exists() {
        return Ok(());
    }
    let status = git_command()
        .arg("--git-dir")
        .arg(&git_dir)
        .args(["cat-file", "-e", "--end-of-options"])
        .arg(format!("{sha}^{{commit}}"))
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|source| XtaskError::Spawn {
            display: "git".to_owned(),
            source,
        })?;
    if !status.success() {
        return Err(XtaskError::bench_input(format!(
            "the base dir's clone {} has no commit {sha} (--base {rev}): remove it for the bench \
             to clone {} again, or pass another --base-dir",
            src.display(),
            root.display()
        )));
    }
    Ok(())
}

/// Builds the release snapshot `fgro` at `sha` in `dir`'s clone, the caller
/// having taken `dir` ([`take`]), and returns the copy of it under
/// `dir/bin/<sha>/fgro` with the toolchain that built it, refusing one off
/// the revision's pin.
pub fn build(root: &Path, dir: &Path, sha: &str, _lock: &DirLock) -> Result<BaseBuild, XtaskError> {
    let failed = |what: &str, error: &dyn std::fmt::Display| {
        XtaskError::Failed(format!("the base build failed to {what}: {error}"))
    };
    let src = check_out(root, dir, sha)?;
    let src_arg = src.display().to_string();
    link_v8_archives(root, &src).map_err(|error| failed("link the V8 archives", &error))?;
    link_node_modules(root, &src).map_err(|error| failed("link node_modules", &error))?;
    // from a cleared environment, so the revision's own toolchain pin and
    // cargo config decide the build
    println!(
        "\n[xtask] cargo xtask build --release (in {src_arg}, at {sha}, environment cleared but {})",
        BASE_BUILD_ENV.join(", ")
    );
    let status = clean_command("cargo", &src)
        .args(["xtask", "build", "--release"])
        .env("CARGO_TARGET_DIR", src.join("target"))
        .status()
        .map_err(|error| failed("run cargo", &error))?;
    if !status.success() {
        // the revision's own compile: unchanged, it fails the same way
        return Err(XtaskError::BuildFailed(Box::new(XtaskError::StepFailed {
            display: format!("the base build at {sha}"),
            status,
        })));
    }
    let built = src.join("target/gro_snapshot/release/fgro");
    let copy = dir.join("bin").join(sha).join("fgro");
    let parent = copy.parent().unwrap_or(dir);
    fs::create_dir_all(parent).map_err(|error| failed("create the binary's directory", &error))?;
    // copied, not linked: the next build replaces the file it built
    let _ = fs::remove_file(&copy);
    fs::copy(&built, &copy).map_err(|error| failed("copy the binary", &error))?;
    println!("\n[xtask] the base fgro at {sha}: {}", copy.display());
    let rustc = rustc_version(clean_command("rustc", &src))?;
    let pin = fs::read_to_string(src.join("rust-toolchain.toml"))
        .ok()
        .and_then(|toml| pinned_channel(&toml));
    match pin
        .as_deref()
        .map(|channel| (channel, check_pin(&rustc, channel)))
    {
        Some((channel, Some(false))) => {
            return Err(XtaskError::Failed(format!(
                "the base at {sha} pins the toolchain {channel}, but its build ran {rustc}"
            )));
        }
        Some((channel, Some(true))) => {
            println!("[xtask] the base built with {rustc}, its pin {channel}");
        }
        Some((channel, None)) => {
            println!(
                "[xtask] the base built with {rustc}; its pin {channel} names no version to check"
            );
        }
        None => println!("[xtask] the base built with {rustc}; it pins no toolchain"),
    }
    Ok(BaseBuild {
        binary: copy,
        rustc,
    })
}

/// Checks out `sha` in `dir`'s clone, `dir/src`, cloning the checkout at
/// `root` there first when it has none, and returns the clone's path.
fn check_out(root: &Path, dir: &Path, sha: &str) -> Result<PathBuf, XtaskError> {
    let failed = |what: &str, error: &dyn std::fmt::Display| {
        XtaskError::Failed(format!("the base build failed to {what}: {error}"))
    };
    let src = dir.join("src");
    if !src.join(".git").exists() {
        // cloned under another name and renamed whole, so `src` is never a
        // clone cut off midway
        let partial = dir.join("src.partial");
        match fs::remove_dir_all(&partial) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(failed("remove an earlier partial clone", &error));
            }
            _ => {}
        }
        fs::create_dir_all(dir).map_err(|error| failed("create its directory", &error))?;
        run_git(
            dir,
            &[
                "clone",
                "--quiet",
                "--shared",
                "--no-checkout",
                &root.display().to_string(),
                &partial.display().to_string(),
            ],
        )?;
        fs::rename(&partial, &src).map_err(|error| failed("move its clone into place", &error))?;
    }
    // the shared clone reads the checkout's objects, so any commit of it checks out
    run_git(&src, &["checkout", "--quiet", "--force", "--detach", sha])?;
    Ok(src)
}

/// The list of peer files a revision's build embeds the code cache of, in
/// its checkout (`gro_runtime::code_cache::peers::PEER_LIST_FILE`, in
/// `src/`): a revision without it reads no `node_modules`.
const PEER_LIST: &str = "src/peer_cache.json";

/// Links the checkout's `node_modules` into the clone at `src`, at its real
/// path, where the build of a revision holding [`PEER_LIST`] reads the
/// files of Gro's peers whose code cache it embeds
/// (`gro_runtime::code_cache::peers`). A link an earlier build left there
/// is removed first, so it never names an install that moved or is gone,
/// and a revision without the list gets none, since its `.gitignore`
/// ignores `node_modules` only as a directory and a link would make its
/// tree dirty; a real directory at that name is the clone's own, left
/// alone. The link is the build's only reach into the checkout's install,
/// which it reads and never writes.
pub fn link_node_modules(root: &Path, src: &Path) -> io::Result<()> {
    let link = src.join("node_modules");
    match link.symlink_metadata() {
        Ok(metadata) if !metadata.file_type().is_symlink() => return Ok(()),
        Ok(_) => fs::remove_file(&link)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let installed = root.join("node_modules");
    if !installed.is_dir() || !src.join(PEER_LIST).is_file() {
        return Ok(());
    }
    std::os::unix::fs::symlink(installed.canonicalize()?, link)
}

/// Links each V8 archive under the checkout's `target/rusty_v8/` into the
/// clone's, where its `.cargo/config.toml` looks, when the clone lacks it, so
/// its build reuses the archive (the revision's own `fetch-v8` verifies it,
/// and downloads only a version the checkout doesn't have).
pub fn link_v8_archives(root: &Path, src: &Path) -> io::Result<()> {
    let archives = root.join("target/rusty_v8");
    let Ok(versions) = fs::read_dir(&archives) else {
        return Ok(());
    };
    for version in versions {
        let version = version?;
        if !version.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(version.path())? {
            let file = file?;
            let to = src
                .join("target/rusty_v8")
                .join(version.file_name())
                .join(file.file_name());
            if to.exists() {
                continue;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            if fs::hard_link(file.path(), &to).is_err() {
                fs::copy(file.path(), &to)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use gro_bench::lock::LOCK_FILE;

    use super::*;

    /// The checkout's `node_modules` is linked at its real path only into a
    /// revision that holds the peer list; a link an earlier build left is
    /// replaced, or removed for a revision without the list, and a real
    /// directory is left alone.
    #[test]
    fn node_modules_is_linked_only_for_a_revision_that_reads_it() {
        let scratch =
            std::env::temp_dir().join(format!("xtask_base_node_modules_{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let (root, src) = (scratch.join("root"), scratch.join("src"));
        // the checkout reached through a link, so its real path differs
        fs::create_dir_all(scratch.join("real/node_modules")).unwrap();
        std::os::unix::fs::symlink(scratch.join("real"), &root).unwrap();
        fs::create_dir_all(src.join("src")).unwrap();
        let link = src.join("node_modules");
        let target = || fs::read_link(&link).ok();
        let installed = root.join("node_modules").canonicalize().unwrap();
        // a revision without the list: nothing linked, a stale link removed
        link_node_modules(&root, &src).unwrap();
        assert!(link.symlink_metadata().is_err());
        std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
        link_node_modules(&root, &src).unwrap();
        assert!(link.symlink_metadata().is_err());
        // with the list: linked at the real path, a stale link replaced
        fs::write(src.join(PEER_LIST), "{}").unwrap();
        link_node_modules(&root, &src).unwrap();
        assert_eq!(target(), Some(installed.clone()));
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
        link_node_modules(&root, &src).unwrap();
        assert_eq!(target(), Some(installed));
        // a real directory, the clone's own, left alone
        fs::remove_file(&link).unwrap();
        fs::create_dir(&link).unwrap();
        fs::write(link.join("kept"), "").unwrap();
        link_node_modules(&root, &src).unwrap();
        assert!(link.join("kept").is_file());
        fs::remove_dir_all(&scratch).unwrap();
    }

    /// The variables the parent of [`git_in_a_child`] sets, each naming
    /// nothing, so a git command inheriting one fails.
    const OVERRIDES_SET: [&str; 4] = [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ];

    /// The variable naming the scratch directory [`git_in_a_child`] works
    /// in, set only by its parent.
    const CHILD_DIR: &str = "XTASK_BENCH_GIT_CHILD";

    /// The bench's git commands, resolving a revision, checking a clone for
    /// its commit, cloning, and checking out, ignore `GIT_DIR`,
    /// `GIT_COMMON_DIR`, and the object directories this process's
    /// environment names: run in a child of this test binary with each set to
    /// a path naming nothing, they work in the repositories their working
    /// directories and flags name.
    #[test]
    fn the_bench_s_git_ignores_the_variables_that_redirect_it() {
        let scratch =
            std::env::temp_dir().join(format!("xtask_base_git_env_{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let origin = scratch.join("origin");
        fs::create_dir_all(&origin).unwrap();
        fs::write(origin.join("file.txt"), "committed\n").unwrap();
        let git = |args: &[&str]| {
            let status = git_command()
                .args([
                    "-c",
                    "user.name=xtask",
                    "-c",
                    "user.email=xtask@localhost",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(&origin)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "--quiet"]);
        git(&["add", "file.txt"]);
        git(&["commit", "--quiet", "-m", "base"]);
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "bench::base::tests::git_in_a_child",
                "--include-ignored",
                "--nocapture",
            ])
            .env(CHILD_DIR, &scratch);
        for name in OVERRIDES_SET {
            child.env(name, scratch.join("nothing"));
        }
        // a variable no list names, which git writes a file for
        child.env("GIT_TRACE", scratch.join("trace"));
        let output = child.output().unwrap();
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success(), "{printed}");
        assert!(printed.contains("1 passed"), "{printed}");
        assert!(!scratch.join("trace").exists());
        fs::remove_dir_all(&scratch).unwrap();
    }

    /// [`the_bench_s_git_ignores_the_variables_that_redirect_it`]'s child.
    #[test]
    #[ignore = "run by the_bench_s_git_ignores_the_variables_that_redirect_it in a child"]
    fn git_in_a_child() {
        let Some(scratch) = std::env::var_os(CHILD_DIR).map(PathBuf::from) else {
            return;
        };
        for name in OVERRIDES_SET {
            assert!(std::env::var_os(name).is_some(), "{name}");
        }
        let removed: Vec<_> = git_command()
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_owned())
            .collect();
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"GIT_") {
                assert!(removed.contains(&name), "{name:?}");
            }
        }
        let origin = scratch.join("origin");
        let dir = scratch.join("bench_base");
        let sha = resolve(&origin, "HEAD").unwrap();
        check_clone(&origin, &dir, "HEAD", &sha).unwrap();
        let src = check_out(&origin, &dir, &sha).unwrap();
        assert_eq!(
            fs::read_to_string(src.join("file.txt")).unwrap(),
            "committed\n"
        );
        check_clone(&origin, &dir, "HEAD", &sha).unwrap();
    }

    #[test]
    fn reads_the_pinned_channel() {
        let toml = "[toolchain]\n# a comment\nchannel = \"1.99.1\"\ncomponents = [\"clippy\"]\n";
        assert_eq!(pinned_channel(toml).as_deref(), Some("1.99.1"));
        assert_eq!(pinned_channel("[toolchain]\n"), None);
    }

    #[test]
    fn checks_rustc_against_a_version_pin() {
        let rustc = "rustc 1.99.1 (abcdef012 2026-10-01)";
        assert_eq!(check_pin(rustc, "1.99.1"), Some(true));
        assert_eq!(check_pin(rustc, "1.99"), Some(true));
        assert_eq!(check_pin(rustc, "1.98.0"), Some(false));
        assert_eq!(check_pin(rustc, "1.9"), Some(false));
        assert_eq!(check_pin(rustc, "1.99.10"), Some(false));
        assert_eq!(check_pin(rustc, "stable"), None);
        assert_eq!(check_pin(rustc, "nightly-2026-10-01"), None);
    }

    #[test]
    fn codegen_overrides_are_found_and_the_harmless_ones_left() {
        let names = [
            "PATH",
            "RUSTFLAGS",
            "CARGO_BUILD_JOBS",
            "CARGO_TARGET_DIR",
            "CARGO_PROFILE_RELEASE_LTO",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
            "CARGO_BUILD_RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_INCREMENTAL",
            "RUSTC",
            "CARGO_HOME",
        ]
        .map(str::to_owned);
        assert_eq!(
            codegen_overrides(names),
            [
                "CARGO_BUILD_RUSTFLAGS",
                "CARGO_ENCODED_RUSTFLAGS",
                "CARGO_INCREMENTAL",
                "CARGO_PROFILE_RELEASE_LTO",
                "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
                "RUSTC",
            ]
        );
    }

    /// The bench takes a base dir that's missing, empty, holding only the
    /// lock an earlier run left, or marked, marking each, and refuses any
    /// other before it writes anything there: not its marker, and not a
    /// lock file over another's.
    #[test]
    fn only_a_base_dir_the_bench_owns_is_taken() {
        let base = std::env::temp_dir().join(format!("xtask_base_owned_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let taken = |dir: &Path| take(dir).map(drop);
        let marked = |dir: &Path| fs::read_to_string(dir.join(MARKER)).ok();
        // missing, then empty, then holding the lock a run left
        let missing = base.join("missing/dir");
        let missing_taken =
            taken(&missing).is_ok() && marked(&missing).as_deref() == Some(MARKER_TEXT);
        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let empty_taken = taken(&empty).is_ok() && marked(&empty).as_deref() == Some(MARKER_TEXT);
        let left = base.join("left");
        fs::create_dir_all(&left).unwrap();
        fs::write(left.join(LOCK_FILE), "1234\n").unwrap();
        let left_taken = taken(&left).is_ok() && marked(&left).as_deref() == Some(MARKER_TEXT);
        // marked, by an earlier run or by hand, with a run's clone and binaries in it
        let old = base.join("old");
        fs::create_dir_all(old.join("src/.git")).unwrap();
        fs::create_dir_all(old.join("bin")).unwrap();
        fs::write(old.join(MARKER), "").unwrap();
        let old_taken = taken(&old).is_ok() && marked(&old).as_deref() == Some(MARKER_TEXT);
        // a checkout named by mistake, its lock file another's
        let foreign = base.join("foreign");
        fs::create_dir_all(foreign.join("src/.git")).unwrap();
        fs::write(foreign.join("src/keep"), "x").unwrap();
        fs::write(foreign.join(LOCK_FILE), "keep me").unwrap();
        let refused = taken(&foreign).unwrap_err();
        // a lock file no run left, and a marker that is a symlink
        let stranger = base.join("stranger");
        fs::create_dir_all(&stranger).unwrap();
        fs::write(stranger.join(LOCK_FILE), "not a process id").unwrap();
        let stranger_refused = taken(&stranger).is_err();
        let marker_file = base.join("marker");
        fs::write(&marker_file, MARKER_TEXT).unwrap();
        let linked = base.join("linked");
        fs::create_dir_all(linked.join("src")).unwrap();
        std::os::unix::fs::symlink(&marker_file, linked.join(MARKER)).unwrap();
        let linked_refused = taken(&linked).unwrap_err();
        // the other's marker marks nothing for the bench
        let reproducible = base.join("reproducible");
        fs::create_dir_all(reproducible.join("src")).unwrap();
        fs::write(reproducible.join(".check-reproducible"), "").unwrap();
        let reproducible_refused = taken(&reproducible).is_err();
        let file = base.join("file");
        fs::write(&file, "").unwrap();
        let not_a_dir = taken(&file).unwrap_err();
        let kept = (
            fs::read_to_string(foreign.join(LOCK_FILE)).unwrap(),
            foreign.join("src/keep").is_file(),
            foreign.join(MARKER).exists(),
            stranger.join(MARKER).exists(),
            reproducible.join(MARKER).exists(),
            fs::read_to_string(&marker_file).unwrap(),
        );
        fs::remove_dir_all(&base).unwrap();
        assert!(missing_taken && empty_taken && left_taken && old_taken);
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        assert_eq!(
            refused.to_string(),
            format!(
                "bench failed: the base dir {} holds files (lock, src) and no .bench-base, so the \
                 bench can't tell it's its own to check out and build in: pass another \
                 --base-dir, or, if an earlier bench --base made it, remove it, or mark it as the \
                 bench's with an empty .bench-base file in it",
                foreign.display()
            )
        );
        assert!(stranger_refused && reproducible_refused);
        assert!(
            linked_refused
                .to_string()
                .contains("(.bench-base, src) and no .bench-base"),
            "{linked_refused}"
        );
        assert_eq!(not_a_dir.exit_code(), crate::EXIT_INPUT);
        assert_eq!(
            not_a_dir.to_string(),
            format!(
                "bench failed: the base dir {} isn't a directory; pass another --base-dir",
                file.display()
            )
        );
        assert_eq!(
            kept,
            (
                "keep me".to_owned(),
                true,
                false,
                false,
                false,
                MARKER_TEXT.to_owned()
            )
        );
    }

    #[test]
    fn a_held_base_dir_is_refused_as_input() {
        let dir = std::env::temp_dir().join(format!("xtask_base_lock_{}", std::process::id()));
        let held = lock(&dir).unwrap();
        let refused = lock(&dir).unwrap_err();
        drop(held);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        let message = refused.to_string();
        assert!(
            message.contains(&format!("in use by process {}", std::process::id())),
            "{message}"
        );
    }
}
