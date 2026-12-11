//! `cargo xtask bench --counters --base <rev>`'s other side: the release
//! snapshot `fgro` built at a git revision, in a clone of its own.
//!
//! The clone sits in `<base-dir>/src` (by default
//! `$XDG_CACHE_HOME/gro/bench_base`, else `~/.cache/gro/bench_base`), made
//! once with `git clone --shared --no-checkout` from the checkout, so it reads
//! the checkout's objects and never writes to it. Each build checks out the
//! revision there (detached, forced), links the checkout's V8 archives into
//! the clone's `target/rusty_v8/` so nothing downloads, and an install of
//! the revision's locked packages into the clone, where the build reads
//! Gro's peers ([`link_node_modules`], [`BaseInstall`]), and runs that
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
//! `CARGO_*`, `RUSTY_V8_ARCHIVE` and `RUSTY_V8_ARCHIVE_SHA256`, and
//! `LD_LIBRARY_PATH` naming the checkout, its archive, and its toolchain.
//! After the build, the revision's `rustc --version`, run the same way in
//! the clone, must match its pin when the pin is a version number
//! ([`check_pin`]).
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
//! The base is built from, and runs on, its own revision's locked
//! packages: those whose files its build reads (the peers its
//! `src/peer_cache.json` pins) and those the suite copies from the
//! checkout's `node_modules` into the projects its rows run in. When its
//! `package-lock.json` locks each of them as the checkout's does, it reads
//! the checkout's install, linked; otherwise it reads an install of its
//! own lockfile, made in `<base-dir>/install` by `npm ci --offline
//! --ignore-scripts` from npm's cache, which fetches nothing and runs no
//! package's scripts, and kept until a base locks its packages otherwise
//! again ([`install`]). A cache that can't make that install fails the A/B,
//! naming the fix, before anything is built. The suite's base rows copy their
//! packages from that install ([`gro_bench::suite::Runtime::packages_from`]),
//! so an A/B across a change to the locked packages times each binary on
//! the packages its own build embeds the code cache of, which counts the
//! changed packages' own code against the head, as a project upgrading
//! them would pay it. A package the base's install lacks, one the head's
//! suite copies and its lockfile doesn't lock, is copied from the
//! checkout's for both, named in a note ([`missing_from_install`]).

use std::collections::BTreeSet;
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

/// A base build: the copy of the binary, the `rustc --version` line of
/// the toolchain that built it, and the install it reads its packages
/// from.
#[derive(Debug)]
pub struct BaseBuild {
    pub binary: PathBuf,
    pub rustc: String,
    pub install: BaseInstall,
}

/// Where a base reads its packages from.
#[derive(Debug, PartialEq, Eq)]
pub enum BaseInstall {
    /// The checkout's `node_modules`: the base locks every package the A/B
    /// reads as the checkout does.
    Checkout,
    /// An install of the base's own lockfile, its `node_modules`, canonical,
    /// for `differing`, the packages the A/B reads that the base locks
    /// otherwise, each by its path inside `node_modules`.
    Own {
        node_modules: PathBuf,
        differing: Vec<String>,
    },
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
/// the revision's pin, and the install it reads its packages from:
/// `suite_packages`, the packages the suite copies from the checkout's
/// `node_modules`, each by its path inside it, and the peers its build
/// reads, each locked as the checkout locks it, or else an install of its
/// own ([`BaseInstall`]).
pub fn build(
    root: &Path,
    dir: &Path,
    sha: &str,
    suite_packages: &BTreeSet<String>,
    _lock: &DirLock,
) -> Result<BaseBuild, XtaskError> {
    let failed = |what: &str, error: &dyn std::fmt::Display| {
        XtaskError::Failed(format!("the base build failed to {what}: {error}"))
    };
    let src = check_out(root, dir, sha)?;
    let src_arg = src.display().to_string();
    link_v8_archives(root, &src).map_err(|error| failed("link the V8 archives", &error))?;
    let install = base_install(root, dir, &src, sha, suite_packages, NPM)?;
    let node_modules = match &install {
        BaseInstall::Checkout => root.join("node_modules"),
        BaseInstall::Own { node_modules, .. } => node_modules.clone(),
    };
    link_node_modules(&node_modules, &src).map_err(|error| failed("link node_modules", &error))?;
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
        install,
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

/// Links `installed`, a `node_modules`, into the clone at `src`, at its
/// real path, where the build of a revision holding [`PEER_LIST`] reads the
/// files of Gro's peers whose code cache it embeds
/// (`gro_runtime::code_cache::peers`). A link an earlier build left there
/// is removed first, so it never names an install that moved or is gone,
/// and a revision without the list gets none, since its `.gitignore`
/// ignores `node_modules` only as a directory and a link would make its
/// tree dirty; a real directory at that name is the clone's own, left
/// alone. The link is the build's only reach into the install, which it
/// reads and never writes.
pub fn link_node_modules(installed: &Path, src: &Path) -> io::Result<()> {
    let link = src.join("node_modules");
    match link.symlink_metadata() {
        Ok(metadata) if !metadata.file_type().is_symlink() => return Ok(()),
        Ok(_) => fs::remove_file(&link)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if !installed.is_dir() || !src.join(PEER_LIST).is_file() {
        return Ok(());
    }
    std::os::unix::fs::symlink(installed.canonicalize()?, link)
}

/// The packages of `copied`, each a path inside `node_modules`, that the
/// install `node_modules` has nothing at, which the base's rows copy from
/// the checkout's install ([`gro_bench::suite::Runtime::packages_from`]).
pub fn missing_from_install(copied: &BTreeSet<String>, node_modules: &Path) -> Vec<String> {
    copied
        .iter()
        .filter(|package| {
            fs::symlink_metadata(node_modules.join(package.as_str()))
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        })
        .cloned()
        .collect()
}

/// The lockfile a revision's packages are installed from, in its checkout.
const LOCKFILE: &str = "package-lock.json";

/// The manifest `npm ci` installs beside [`LOCKFILE`], in its checkout.
const MANIFEST: &str = "package.json";

/// The program [`install`] runs.
const NPM: &str = "npm";

/// Where the base at `sha`, checked out at `src`, reads its packages from
/// ([`BaseInstall`]): `suite_packages` and the packages of its own
/// [`PEER_LIST`] ([`peer_packages`]), compared between its [`LOCKFILE`]
/// and the checkout's at `root` ([`differing_packages`]), any that differ
/// installed under `dir` by `npm` ([`install`]).
fn base_install(
    root: &Path,
    dir: &Path,
    src: &Path,
    sha: &str,
    suite_packages: &BTreeSet<String>,
    npm: &str,
) -> Result<BaseInstall, XtaskError> {
    let mut read = suite_packages.clone();
    let peer_list = src.join(PEER_LIST);
    if let Some(text) = read_if_present(&peer_list)? {
        read.extend(peer_packages(&text).map_err(|error| {
            XtaskError::Failed(format!(
                "the base at {sha} has a {PEER_LIST} that doesn't read: {error}"
            ))
        })?);
    }
    let lock = |checkout: &Path, whose: &str| -> Result<serde_json::Value, XtaskError> {
        let path = checkout.join(LOCKFILE);
        let Some(text) = read_if_present(&path)? else {
            return Ok(serde_json::Value::Null);
        };
        serde_json::from_str(&text).map_err(|error| {
            XtaskError::Failed(format!("{whose} {} doesn't parse: {error}", path.display()))
        })
    };
    let differing = differing_packages(
        &lock(src, &format!("the base at {sha}'s"))?,
        &lock(root, "the checkout's")?,
        &read,
    );
    if differing.is_empty() {
        return Ok(BaseInstall::Checkout);
    }
    let node_modules = install(dir, src, sha, &differing, npm)?;
    Ok(BaseInstall::Own {
        node_modules,
        differing,
    })
}

/// The text of the file at `path`, or `None` when there's none.
fn read_if_present(path: &Path) -> Result<Option<String>, XtaskError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(XtaskError::io("read", path, error)),
    }
}

/// The packages whose files a [`PEER_LIST`]'s text pins, each by its path
/// inside `node_modules`: a pinned path's first segment, or its first two
/// for a scoped package.
pub fn peer_packages(text: &str) -> Result<BTreeSet<String>, String> {
    let list: serde_json::Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let Some(peers) = list.get("peers").and_then(serde_json::Value::as_object) else {
        return Err("it has no `peers` object".to_owned());
    };
    peers
        .keys()
        .map(|path| {
            let segments = if path.starts_with('@') { 2 } else { 1 };
            let package: Vec<&str> = path.splitn(segments + 1, '/').take(segments).collect();
            if package.len() < segments || package.iter().any(|segment| segment.is_empty()) {
                return Err(format!("the pinned path `{path}` names no package"));
            }
            Ok(package.join("/"))
        })
        .collect()
}

/// The packages of `names`, each a path inside `node_modules`, that the
/// lockfiles `base` and `head` lock otherwise: whose `packages` entries
/// (`node_modules/<name>`, the version, the tarball, and its integrity)
/// differ, either lacking one among them, as either lacking a lockfile
/// (`null`) lacks every entry.
pub fn differing_packages(
    base: &serde_json::Value,
    head: &serde_json::Value,
    names: &BTreeSet<String>,
) -> Vec<String> {
    let entry = |lock: &'_ serde_json::Value, name: &str| {
        lock.get("packages")
            .and_then(|packages| packages.get(format!("node_modules/{name}")))
            .cloned()
    };
    names
        .iter()
        .filter(|name| entry(base, name) != entry(head, name))
        .cloned()
        .collect()
}

/// The directory under the base dir an install is made in.
const INSTALL_DIR: &str = "install";

/// The file in [`INSTALL_DIR`] naming the lockfile and manifest its
/// `node_modules` installs, written once the install is whole.
const INSTALL_STAMP: &str = ".bench-install";

/// The `node_modules`, canonical, of an install of the base at `sha`'s
/// [`LOCKFILE`] and [`MANIFEST`], checked out at `src`, in
/// `<dir>/install`, made there by `npm` (`npm ci --offline
/// --ignore-scripts`) from a copy of the two files, unless the install
/// there is already theirs, as its stamp says: the BLAKE3 of the two
/// files, written once `npm ci` has succeeded, and removed before it runs,
/// so an install cut off midway is made again. `npm ci` replaces the
/// `node_modules` there, the base dir's own and never the clone's, which
/// may link the checkout's. It fetches nothing, so one npm's cache can't
/// make fails, naming the packages the base locks otherwise
/// (`differing`) and the fix.
fn install(
    dir: &Path,
    src: &Path,
    sha: &str,
    differing: &[String],
    npm: &str,
) -> Result<PathBuf, XtaskError> {
    let read = |name: &str| {
        let path = src.join(name);
        fs::read(&path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                XtaskError::bench_input(format!(
                    "the base at {sha} locks {} otherwise than this checkout, and has no {name} \
                     to install them from; pass a --base that has one",
                    differing.join(", ")
                ))
            } else {
                XtaskError::io("read", &path, error)
            }
        })
    };
    let (lockfile, manifest) = (read(LOCKFILE)?, read(MANIFEST)?);
    let mut hasher = blake3::Hasher::new();
    for bytes in [&lockfile, &manifest] {
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let key = hasher.finalize().to_hex().to_string();
    let target = dir.join(INSTALL_DIR);
    let stamp = target.join(INSTALL_STAMP);
    let node_modules = target.join("node_modules");
    let installed = fs::read_to_string(&stamp).is_ok_and(|found| found == key);
    if !installed || !node_modules.is_dir() {
        match fs::remove_file(&stamp) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(XtaskError::io("remove", &stamp, error));
            }
            _ => {}
        }
        fs::create_dir_all(&target).map_err(|error| XtaskError::io("create", &target, error))?;
        for (name, bytes) in [(LOCKFILE, &lockfile), (MANIFEST, &manifest)] {
            let path = target.join(name);
            fs::write(&path, bytes).map_err(|error| XtaskError::io("write", &path, error))?;
        }
        println!(
            "\n[xtask] the base at {sha} locks {} otherwise than this checkout: installing its \
             lockfile from npm's cache in {}",
            differing.join(", "),
            target.display()
        );
        let status = clean_command(npm, &target)
            .args(NPM_CI_ARGS)
            .status()
            .map_err(|source| XtaskError::Spawn {
                display: format!("{npm} ci"),
                source,
            })?;
        if !status.success() {
            return Err(XtaskError::bench_input(format!(
                "the base at {sha} locks {} otherwise than this checkout, so it runs on an \
                 install of its own lockfile, and `{npm} {}` in {} couldn't make one from npm's \
                 cache ({status}); npm's output above names what it lacks: run `{npm} {}` there \
                 once with the network to fill the cache, then run the A/B again",
                differing.join(", "),
                NPM_CI_ARGS.join(" "),
                target.display(),
                NPM_FILL_ARGS.join(" ")
            )));
        }
        fs::write(&stamp, &key).map_err(|error| XtaskError::io("write", &stamp, error))?;
    }
    node_modules
        .canonicalize()
        .map_err(|error| XtaskError::io("read", &node_modules, error))
}

/// What [`install`]'s refusal tells the user to run with the network, to
/// fill npm's cache: the same install, fetching what the cache lacks, still
/// running no package's scripts.
const NPM_FILL_ARGS: [&str; 4] = ["ci", "--ignore-scripts", "--no-audit", "--no-fund"];

/// What [`install`] runs: a clean install of the lockfile from npm's cache
/// alone, running no package's scripts, asking the registry nothing.
const NPM_CI_ARGS: [&str; 6] = [
    "ci",
    "--offline",
    "--ignore-scripts",
    "--no-audit",
    "--no-fund",
    "--no-update-notifier",
];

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
mod tests;
