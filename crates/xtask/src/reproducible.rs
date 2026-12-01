//! `cargo xtask check-reproducible`: the release snapshot `fgro` built twice
//! from one commit, once in the checkout and once in a clone of that commit
//! at another path, compared byte for byte.
//!
//! The claim it holds is the one the checkout's docs make: a clean checkout
//! of one commit, with the same toolchain and cargo home, builds the same
//! release `fgro` from any path. The toolchain is the system's as well as
//! Rust's: the C compiler and C library reach the binary, through its
//! startup objects and the C a dependency's build script compiles, so on CI
//! it's the runner's image. The checkout must be clean, since the build
//! embeds its commit and a dirty tree's `-dirty` alone would differ: an
//! untracked file git doesn't ignore makes it dirty, as a changed one does
//! ([`GitState::read`]). And the check's own environment may not set a
//! variable that configures how cargo compiles, which the clone's cleared
//! environment would drop ([`crate::bench::base::codegen_overrides`];
//! `RUSTFLAGS` passes to both), or a rustc wrapper ([`refuse_environment`]).
//!
//! 1. The checkout's own `build --release`, into its target directory.
//! 2. A fresh clone at `<dir>/src` (by default
//!    `$XDG_CACHE_HOME/gro/reproducible`, else `~/.cache/gro/reproducible`),
//!    outside the checkout, since cargo reads the `.cargo/config.toml` of
//!    every directory above the one it runs in: `git init`, then a fetch of
//!    the one commit at depth 1 from the checkout, so the clone holds that
//!    commit and no other history, checked out detached, by git commands
//!    that inherit no `GIT_*` variable ([`gro_bench::git::git_command`]),
//!    any of which could point them at another repository. The checkout's V8
//!    archives are linked into its `target/rusty_v8/`, so nothing downloads.
//!    The directory is one the check owns ([`take`]): it removes an earlier
//!    clone only from a directory it marked as its own.
//! 3. The clone's `cargo xtask build --release`, from the cleared environment
//!    the perf rule's base build uses ([`crate::bench::base::BASE_BUILD_ENV`]),
//!    so the clone's own toolchain pin decides, into the clone's own target
//!    directory, cold.
//! 4. Both builds' `rustc --version` must agree, then the two binaries and
//!    the snapshot files and the embed each embeds are compared. A
//!    difference fails naming the region of the first differing byte (an
//!    ELF section, or a header), every section whose bytes differ (the first
//!    is often the build-id note, a hash of the rest, so the list says where
//!    the change is), the files that differ, and each binary's `--version`;
//!    the clone is kept for inspection. A pass removes the clone.
//!
//! Both builds, and every cargo that compiles for them (the clone's xtask's
//! included), run with [`BUILD_ENV`]: no rustc wrapper a cargo config's
//! `build` table sets, so no compiler cache serves the second build from the
//! first's compile, and `PATH`'s `rustc`, whatever a config's `build.rustc`
//! names, so the compiler both builds run is the one whose `--version` the
//! check compares. A cargo config's `[env]` with `force = true` gets past
//! it into what cargo starts, the clone's xtask among them and so its
//! builds. So the check refuses a rustc wrapper in its own environment,
//! where a config the checkout's cargo reads puts one as the caller would
//! ([`refuse_environment`]). And it refuses a cargo config only the clone's
//! build would read, in `<dir>` or above it and not above the checkout
//! ([`refuse_clone_configs`]): its forced `[env]` could set a wrapper for
//! the clone's build alone, and its `rustflags` join the tree's, where a
//! `--remap-path-prefix` could write the checkout's path in place of the
//! clone's and hide the very difference the check looks for.
//!
//! What it can't see: a build on another machine, with another toolchain
//! (Rust's, or the system's C compiler and library), or with another cargo
//! home (whose registry paths the binary names), which the claim excludes,
//! so a pass on one image says nothing of another's, and a pass where cargo's
//! home isn't the release's says nothing of a release's own bytes; a dirty
//! tree, one outside git, or one inside a checkout it isn't the top level
//! of, which embeds another commit or none by design and which the check
//! refuses rather than builds; the debug build, since it holds the release
//! one; a cargo config only the checkout's build reads, above the checkout
//! and not above `<dir>`, where a caller keeps one over a directory of
//! checkouts, whose flags could make the two builds differ, or alike where
//! they'd differ; and what both builds read alike on one machine, inside
//! the checkout or out: a directory's listing order on one filesystem, the
//! day's date, a cache they share.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use gro_bench::lock::{DirLock, LockError, LockIoError, try_lock_dir};
use gro_bench::record::GitState;

use crate::bench::base::{
    BASE_BUILD_ENV, clean_command, codegen_overrides, link_v8_archives, rustc_version,
};
use crate::cmd::{Profile, StepResult, run_git};
use crate::error::XtaskError;
use crate::owned_dir::Owner;
use crate::snapshot::{self, EMBED_FILE, Measurement, SNAPSHOT_FILES};

/// Checks that the release `fgro` builds byte for byte from a second clone
/// of the checkout's commit, cloned and built under `dir`; `env` is the
/// check's own environment.
pub fn check_reproducible(
    root: &Path,
    dir: Option<PathBuf>,
    env: &[(OsString, OsString)],
) -> StepResult {
    refuse_environment(env)?;
    let state = GitState::read(root, &root.join(crate::bench::HISTORY)).map_err(|error| {
        XtaskError::reproducible_input(format!(
            "the build embeds the checkout's commit, and git can't read it: {error}"
        ))
    })?;
    if state.dirty {
        return Err(XtaskError::reproducible_input(format!(
            "the checkout differs from its commit {}, so its build embeds `{}-dirty` and a clone's \
             can't match it; check a clean checkout",
            state.sha, state.sha
        )));
    }
    let dir = work_dir(root, dir, env)?;
    let (dir, _lock) = take(root, &dir)?;

    let target_dir = crate::check::fetch_v8(root)?;
    let first = snapshot::build(
        root,
        &target_dir,
        Profile::Release,
        Measurement::None,
        &BUILD_ENV,
    )?;
    if first.commit != state.sha {
        return Err(XtaskError::Failed(format!(
            "the checkout moved during its build: it embeds `{}`, not `{}`",
            first.commit, state.sha
        )));
    }

    let src = clone(root, &dir, &state.sha, env)?;
    println!(
        "\n[xtask] cargo xtask build --release (in {}, at {}, environment cleared but {}, with {})",
        src.display(),
        state.sha,
        BASE_BUILD_ENV.join(", "),
        BUILD_ENV
            .iter()
            .map(|(key, value)| format!("{key}='{value}'"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let status = clone_build(&src)
        .status()
        .map_err(|source| XtaskError::Spawn {
            display: "cargo xtask build --release".to_owned(),
            source,
        })?;
    if !status.success() {
        return Err(XtaskError::StepFailed {
            display: format!("the clone's build at {}", src.display()),
            status,
        });
    }
    let second = src.join("target/gro_snapshot/release/fgro");

    let mut rustc = Command::new("rustc");
    rustc.current_dir(root);
    let (first_rustc, second_rustc) = (
        rustc_version(rustc)?,
        rustc_version(clean_command("rustc", &src))?,
    );
    if first_rustc != second_rustc {
        return Err(XtaskError::reproducible_input(format!(
            "the two builds ran different toolchains, {first_rustc} in the checkout and \
             {second_rustc} in the clone"
        )));
    }

    compare(&first.binary, &second, &src)?;
    // kept on a failure, for inspection; a pass needs nothing of it
    remove_clone(&dir)
}

/// The variables that name a rustc wrapper; an empty one turns its kind off.
const WRAPPER_VARS: [&str; 2] = ["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"];

/// Refuses `env`, the check's own environment, when it sets a variable that
/// configures how cargo compiles ([`codegen_overrides`]), which the clone's
/// cleared environment would drop, or a rustc wrapper ([`WRAPPER_VARS`]).
/// A wrapper there is the caller's or a cargo config's `[env]`'s, the two
/// alike to a process cargo starts; a config's with `force = true` would
/// set it for the clone's xtask too, past the empty value [`BUILD_ENV`]
/// gives it, and a compiler cache it runs could serve the clone's build
/// from the checkout's compile.
fn refuse_environment(env: &[(OsString, OsString)]) -> StepResult {
    let overrides = codegen_overrides(
        env.iter()
            .filter_map(|(name, _)| name.to_str().map(str::to_owned)),
    );
    if !overrides.is_empty() {
        return Err(XtaskError::reproducible_input(format!(
            "the clone builds from a cleared environment, so the checkout's build would take {} \
             and the clone's wouldn't; unset them for the check",
            overrides.join(", ")
        )));
    }
    let wrappers: Vec<&str> = WRAPPER_VARS
        .into_iter()
        .filter(|name| var(env, name).is_some_and(|value| !value.is_empty()))
        .collect();
    if !wrappers.is_empty() {
        return Err(XtaskError::reproducible_input(format!(
            "the check's environment sets a rustc wrapper ({}), which could hand the clone's \
             build what the checkout's compiled, as a compiler cache does; it comes from the \
             caller's environment or a cargo config's [env], where `force = true` can set it for \
             the clone's build too: unset it, or remove the config's entry, for the check",
            wrappers.join(" and ")
        )));
    }
    Ok(())
}

/// The value of the variable `name` in `env`, when it's set.
fn var<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsString> {
    env.iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// What both builds run with, the checkout's cargo and the clone's alike,
/// which a cargo the clone's xtask starts inherits: an empty `RUSTC_WRAPPER`
/// and `RUSTC_WORKSPACE_WRAPPER`, each turning off the wrapper of its kind
/// that a cargo config's `build` table sets, in whatever form, so no
/// compiler cache can serve the clone's build from the checkout's compile;
/// and `RUSTC=rustc`, which overrides a config's `build.rustc`, so both
/// builds run `PATH`'s `rustc` (under rustup, the toolchain the tree pins),
/// the compiler whose `--version` the check compares. A cargo config's
/// `[env]` with `force = true` sets a variable past these for what cargo
/// starts, the clone's xtask among them, so a wrapper or a `RUSTC` in the
/// check's own environment, the caller's or a config's, is refused
/// ([`refuse_environment`]) rather than trusted to be replaced.
const BUILD_ENV: [(&str, &str); 3] = [
    ("RUSTC_WRAPPER", ""),
    ("RUSTC_WORKSPACE_WRAPPER", ""),
    ("RUSTC", "rustc"),
];

/// The clone's `cargo xtask build --release` in `src`: from the cleared
/// environment, with [`BUILD_ENV`], into the clone's own target directory.
fn clone_build(src: &Path) -> Command {
    let mut command = clean_command("cargo", src);
    command
        .args(["xtask", "build", "--release"])
        .envs(BUILD_ENV)
        .env("CARGO_TARGET_DIR", src.join("target"));
    command
}

/// The directory the clone goes in: `given`, or the cache's from `env`
/// (`XDG_CACHE_HOME`, else `HOME`'s `.cache`, each taken only when
/// absolute), absolute; refused when it climbs with `..`, which the kernel
/// resolves only once a directory below it exists, so no reading of the
/// path before then can say where it ends, or when it and the checkout hold
/// one another ([`kept_apart`]), read through the symlinks of the part that
/// exists, or when a cargo config only the clone's build would read is in
/// it or above it ([`refuse_clone_configs`]).
fn work_dir(
    root: &Path,
    given: Option<PathBuf>,
    env: &[(OsString, OsString)],
) -> Result<PathBuf, XtaskError> {
    let dir = if let Some(dir) = given {
        std::path::absolute(&dir).map_err(|error| {
            XtaskError::reproducible_input(format!("invalid --dir {}: {error}", dir.display()))
        })?
    } else {
        let absolute = |name| {
            var(env, name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let cache = absolute("XDG_CACHE_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".cache")))
            .ok_or_else(|| {
                XtaskError::reproducible_input(
                    "neither XDG_CACHE_HOME nor HOME is set to an absolute path; pass --dir",
                )
            })?;
        cache.join("gro").join("reproducible")
    };
    if dir
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(XtaskError::reproducible_input(format!(
            "the clone's directory {} climbs with `..`; name it without",
            dir.display()
        )));
    }
    let real = real_path(&dir);
    kept_apart(root, &dir, &real)?;
    refuse_clone_configs(root, &real, env)?;
    Ok(dir)
}

/// Refuses `real`, the real path of `dir`, when it and the checkout at
/// `root` hold one another: the clone's cargo would read the checkout's
/// config, or the two paths would be one.
fn kept_apart(root: &Path, dir: &Path, real: &Path) -> StepResult {
    if real.starts_with(root) || root.starts_with(real) {
        return Err(XtaskError::reproducible_input(format!(
            "the clone's directory {} and the checkout {} must not hold one another",
            dir.display(),
            root.display()
        )));
    }
    Ok(())
}

/// `path` with the part that exists replaced by its real path, so a symlink
/// can't hide where a directory not yet made would be.
fn real_path(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|existing| {
            let real = existing.canonicalize().ok()?;
            let rest = path.strip_prefix(existing).ok()?;
            Some(real.join(rest))
        })
        .unwrap_or_else(|| path.to_owned())
}

/// The file that marks a directory as this check's own.
const MARKER: &str = ".check-reproducible";

/// What [`MARKER`] holds, for whoever finds it.
const MARKER_TEXT: &str = "This directory is `cargo xtask check-reproducible`'s: each run replaces \
                           its src/ with a fresh clone.\n";

/// The check as a directory's owner ([`crate::owned_dir`]): the one kind
/// of directory whose `src` it removes is one it marked, or one holding
/// nothing to lose. Anything else is another's, or an earlier run's clone
/// with no marker, and is left alone: the refusal names the directory to
/// remove when it's the check's.
const OWNER: Owner = Owner {
    marker: MARKER,
    marker_text: MARKER_TEXT,
    foreign: |dir, others| {
        XtaskError::reproducible_input(format!(
            "{} holds files the check didn't make ({}) and no {MARKER}, so it isn't the check's to \
             clone into; pass another --dir, or remove the directory if an earlier \
             check-reproducible made it",
            dir.display(),
            others.join(", ")
        ))
    },
    not_a_directory: |dir| {
        XtaskError::reproducible_input(format!(
            "the clone's directory {} isn't a directory",
            dir.display()
        ))
    },
};

/// Takes `dir` as the check's own, returning its real path and its lock:
/// refused unless [`OWNER`] says it may be, before the lock is taken (whose
/// file it would otherwise write over) and again once it's held; then its
/// real path is read again, now that every part of it exists, so a symlink
/// made in a missing part since [`work_dir`] read it can't move it into the
/// checkout ([`real_dir`]); then marked.
fn take(root: &Path, dir: &Path) -> Result<(PathBuf, DirLock), XtaskError> {
    OWNER.check(dir)?;
    let held = lock(dir)?;
    let real = real_dir(root, dir)?;
    OWNER.check(&real)?;
    OWNER.mark(&real)?;
    Ok((real, held))
}

/// The real path of `dir`, which exists, refused by [`kept_apart`].
fn real_dir(root: &Path, dir: &Path) -> Result<PathBuf, XtaskError> {
    let real = dir
        .canonicalize()
        .map_err(|error| XtaskError::io("resolve", dir, error))?;
    kept_apart(root, dir, &real)?;
    Ok(real)
}

/// Refuses `dir`, the real path [`take`] returned, when it no longer is
/// one: its real path is read again, so a symlink swapped in for one of its
/// parents can't redirect a removal in it, and [`OWNER`] must still take it,
/// so a directory moved into its place is another's to keep.
fn still_taken(dir: &Path) -> StepResult {
    let real = dir
        .canonicalize()
        .map_err(|error| XtaskError::io("resolve", dir, error))?;
    if real != dir {
        return Err(XtaskError::reproducible_input(format!(
            "the clone's directory {} resolves to {} since the check took it, so nothing in it \
             is removed; see what changed a parent of it, and check again",
            dir.display(),
            real.display()
        )));
    }
    OWNER.check(dir)
}

/// Removes the clone of a pass, `<dir>/src`, once [`still_taken`] holds of
/// `dir` again, since the clone's build ran after [`clone`] read it.
fn remove_clone(dir: &Path) -> StepResult {
    still_taken(dir)?;
    let src = dir.join("src");
    fs::remove_dir_all(&src).map_err(|error| XtaskError::io("remove", &src, error))
}

/// The files cargo reads its config from in a directory's `.cargo`.
const CARGO_CONFIGS: [&str; 2] = ["config.toml", "config"];

/// Refuses a cargo config the clone's build would read and the checkout's
/// wouldn't: one in `dir`, the real path of the clone's directory, or in a
/// parent of it that isn't a parent of the checkout at `root`, since cargo
/// reads the config of every directory above the one it runs in. Such a
/// config changes the clone's build alone: its `[env]` with `force = true`
/// can set a rustc wrapper past [`BUILD_ENV`], and its `rustflags` join the
/// tree's, where a `--remap-path-prefix` could write the checkout's path in
/// place of the clone's and hide the very difference the check looks for.
/// The config of cargo's home, as `env` names it ([`cargo_home`]), is left
/// alone: cargo reads it for every build, the checkout's too, and only once
/// where it's above the clone as well, though there it outranks a config
/// above both trees, which outranks it in the checkout's build.
fn refuse_clone_configs(root: &Path, dir: &Path, env: &[(OsString, OsString)]) -> StepResult {
    let home = cargo_home(env).and_then(|home| home.canonicalize().ok());
    let found: Vec<String> = dir
        .ancestors()
        .filter(|parent| !root.starts_with(parent))
        .map(|parent| parent.join(".cargo"))
        .filter(|configs| home.is_none() || configs.canonicalize().ok() != home)
        .flat_map(|configs| CARGO_CONFIGS.map(|config| configs.join(config)))
        .filter(|config| fs::symlink_metadata(config).is_ok())
        .map(|config| config.display().to_string())
        .collect();
    if found.is_empty() {
        return Ok(());
    }
    Err(XtaskError::reproducible_input(format!(
        "the clone's build would read a cargo config the checkout's wouldn't ({}), which could \
         change the clone's build alone (a flag, or a wrapper its [env] forces); pass a --dir \
         with no such config in it or above it, or remove the config",
        found.join(" and ")
    )))
}

/// Cargo's home as `env` names it: a non-empty `CARGO_HOME`, else `HOME`'s
/// `.cargo`, each taken only when absolute (cargo reads a relative
/// `CARGO_HOME` from the directory it runs in, which the two builds don't
/// share).
fn cargo_home(env: &[(OsString, OsString)]) -> Option<PathBuf> {
    let absolute = |value: &OsString| Some(PathBuf::from(value)).filter(|path| path.is_absolute());
    var(env, "CARGO_HOME")
        .filter(|value| !value.is_empty())
        .map_or_else(
            || {
                var(env, "HOME")
                    .and_then(absolute)
                    .map(|home| home.join(".cargo"))
            },
            absolute,
        )
}

/// Takes `<dir>/lock` without waiting, so two checks can't clone into one
/// directory under each other.
fn lock(dir: &Path) -> Result<DirLock, XtaskError> {
    try_lock_dir(dir).map_err(|error| match error {
        LockError::Held { path, holder } => XtaskError::reproducible_input(format!(
            "{} is in use by process {} (it holds {}); wait for it, or pass another --dir",
            dir.display(),
            holder.as_deref().unwrap_or("unknown"),
            path.display()
        )),
        LockError::Io(LockIoError { source, .. }) => XtaskError::io("lock", dir, source),
    })
}

/// Makes `<dir>/src` a fresh clone holding the one commit `sha` of the
/// checkout at `root`, checked out detached, with the checkout's V8
/// archives linked in, replacing an earlier one, and returns its path.
/// `dir` is the real path [`take`] returned, and the checkout's build ran
/// since, so it's read again first ([`still_taken`]), and the cargo configs
/// in it and above it with it ([`refuse_clone_configs`], `env` the check's
/// own environment). What remains is the moment between that read and the
/// removal's opening `src`, and only for someone who can write a parent of
/// `dir`.
fn clone(
    root: &Path,
    dir: &Path,
    sha: &str,
    env: &[(OsString, OsString)],
) -> Result<PathBuf, XtaskError> {
    still_taken(dir)?;
    refuse_clone_configs(root, dir, env)?;
    let src = dir.join("src");
    match fs::remove_dir_all(&src) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(XtaskError::io("remove the earlier clone", &src, error));
        }
        _ => {}
    }
    fs::create_dir_all(&src).map_err(|error| XtaskError::io("create", &src, error))?;
    let root_arg = root.display().to_string();
    run_git(&src, &["init", "--quiet"])?;
    // a fetch from a path honors --depth, and git serves a commit by its id
    run_git(&src, &["fetch", "--quiet", "--depth", "1", &root_arg, sha])?;
    run_git(&src, &["checkout", "--quiet", "--detach", "FETCH_HEAD"])?;
    link_v8_archives(root, &src)
        .map_err(|error| XtaskError::io("link the V8 archives into", &src, error))?;
    Ok(src)
}

/// Compares the binary `first` with `second`, and the snapshot files and
/// the embed beside each, failing with what [`describe`] finds when they differ, which names
/// `kept`, the clone left for inspection.
fn compare(first: &Path, second: &Path, kept: &Path) -> StepResult {
    let read = |path: &Path| fs::read(path).map_err(|error| XtaskError::io("read", path, error));
    let sha = |path: &Path| crate::v8_archive::sha256(path).map_err(XtaskError::from);
    let (first_sha, second_sha) = (sha(first)?, sha(second)?);
    println!(
        "\n[xtask] {first_sha}  {}\n[xtask] {second_sha}  {}",
        first.display(),
        second.display()
    );
    let (a, b) = (read(first)?, read(second)?);
    let mut differing_files = Vec::new();
    for file in SNAPSHOT_FILES.into_iter().chain([EMBED_FILE]) {
        if read(&first.with_file_name(file))? != read(&second.with_file_name(file))? {
            differing_files.push(file);
        }
    }
    if a == b && differing_files.is_empty() {
        println!("[xtask] the two builds of fgro are identical, byte for byte");
        return Ok(());
    }
    let version = |path: &Path| {
        Command::new(path).arg("--version").output().map_or_else(
            |error| format!("(doesn't run: {error})"),
            |output| String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )
    };
    let snapshot = if differing_files.is_empty() {
        "the snapshot files and the embed are identical".to_owned()
    } else {
        format!(
            "the snapshot files or embed that differ: {}",
            differing_files.join(", ")
        )
    };
    Err(XtaskError::Failed(format!(
        "fgro isn't reproducible: {} ({} bytes, SHA-256 {first_sha}) and {} ({} bytes, SHA-256 \
         {second_sha}) {}; {snapshot}\n  checkout: {}\n  clone:    {}\nThe clone and its build \
         are kept in {}",
        first.display(),
        a.len(),
        second.display(),
        b.len(),
        describe(&a, &b),
        version(first),
        version(second),
        kept.display()
    )))
}

/// Where `a` and `b`, two builds of one ELF binary, differ: the region of
/// the first differing byte in `a`'s layout, and every section by name whose
/// bytes differ or that only one has, in `a`'s file order. Two equal inputs
/// say so.
fn describe(a: &[u8], b: &[u8]) -> String {
    let Some(offset) = first_difference(a, b) else {
        return "are identical".to_owned();
    };
    let (Some(sections_a), Some(sections_b)) = (sections(a), sections(b)) else {
        return format!(
            "differ first at byte {offset}; one isn't a 64-bit little-endian ELF file, so no \
             section is named"
        );
    };
    let mut differing: Vec<&str> = sections_a
        .iter()
        .filter(|section| {
            sections_b
                .iter()
                .find(|other| other.name == section.name)
                .is_none_or(|other| section.bytes(a) != other.bytes(b))
        })
        .map(|section| section.name.as_str())
        .collect();
    differing.extend(
        sections_b
            .iter()
            .filter(|section| sections_a.iter().all(|other| other.name != section.name))
            .map(|section| section.name.as_str()),
    );
    let differing = if differing.is_empty() {
        "no section's bytes differ".to_owned()
    } else {
        format!("the sections that differ: {}", differing.join(", "))
    };
    format!(
        "differ first at byte {offset}, in {}; {differing}",
        region_of(a, &sections_a, offset)
    )
}

/// The first offset where `a` and `b` differ, the shorter's length when one
/// is a prefix of the other, or `None` when they're equal.
fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

/// A section of an ELF file, as its header places it in the file.
#[derive(Debug, PartialEq, Eq)]
struct Section {
    name: String,
    /// Its bytes' range in the file; empty for one that has none
    /// (`SHT_NOBITS`, as `.bss`).
    offset: usize,
    size: usize,
}

impl Section {
    /// Its bytes in `file`, empty where they'd run past its end.
    fn bytes<'a>(&self, file: &'a [u8]) -> &'a [u8] {
        file.get(self.offset..self.offset.saturating_add(self.size))
            .unwrap_or_default()
    }
}

/// `SHT_NOBITS`: a section that occupies no bytes in the file.
const SHT_NOBITS: u32 = 8;

/// The size of an ELF64 file header.
const ELF64_HEADER: usize = 64;

fn read_u16(file: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(file: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?))
}

fn read_offset(file: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(file.get(at..at + 8)?.try_into().ok()?)).ok()
}

/// The sections of `file`, a 64-bit little-endian ELF file, in their
/// headers' order, or `None` when it isn't one or its headers run past its
/// end.
fn sections(file: &[u8]) -> Option<Vec<Section>> {
    // the magic, ELFCLASS64, and ELFDATA2LSB
    if file.get(..6)? != b"\x7fELF\x02\x01" {
        return None;
    }
    let table = read_offset(file, 0x28)?;
    let entry = usize::from(read_u16(file, 0x3a)?);
    let count = usize::from(read_u16(file, 0x3c)?);
    let names_index = usize::from(read_u16(file, 0x3e)?);
    // the whole table in the file, each entry as large as the fields read
    if entry < 40 || table.checked_add(count.checked_mul(entry)?)? > file.len() {
        return None;
    }
    let header = |index: usize| -> Option<(u32, u32, usize, usize)> {
        let at = table.checked_add(index.checked_mul(entry)?)?;
        let (name, kind) = (read_u32(file, at)?, read_u32(file, at + 4)?);
        let (offset, size) = (read_offset(file, at + 24)?, read_offset(file, at + 32)?);
        Some((name, kind, offset, size))
    };
    let (_, _, names_offset, names_size) = header(names_index)?;
    let names = file.get(names_offset..names_offset.checked_add(names_size)?)?;
    (0..count)
        .map(|index| {
            let (name, kind, offset, size) = header(index)?;
            let name = names.get(usize::try_from(name).ok()?..)?;
            let name = &name[..name.iter().position(|byte| *byte == 0)?];
            Some(Section {
                name: String::from_utf8_lossy(name).into_owned(),
                offset,
                size: if kind == SHT_NOBITS { 0 } else { size },
            })
        })
        .collect()
}

/// What holds `offset` in `file`: a section by name, the ELF header, the
/// program or section header table, or none of them.
fn region_of(file: &[u8], sections: &[Section], offset: usize) -> String {
    if offset < ELF64_HEADER {
        return "the ELF header".to_owned();
    }
    let table = |at: usize, entry: usize, count: usize| -> Option<std::ops::Range<usize>> {
        let start = read_offset(file, at)?;
        let size = usize::from(read_u16(file, entry)?) * usize::from(read_u16(file, count)?);
        Some(start..start.checked_add(size)?)
    };
    if table(0x20, 0x36, 0x38).is_some_and(|range| range.contains(&offset)) {
        return "the program headers".to_owned();
    }
    if table(0x28, 0x3a, 0x3c).is_some_and(|range| range.contains(&offset)) {
        return "the section headers".to_owned();
    }
    sections
        .iter()
        .find(|section| (section.offset..section.offset + section.size).contains(&offset))
        .map_or_else(
            || "no section".to_owned(),
            |section| format!("section {}", section.name),
        )
}

#[cfg(test)]
mod tests {
    use gro_bench::git::git_command;
    use gro_bench::lock::LOCK_FILE;

    use super::*;

    /// A minimal ELF64 file: the header, two sections' bytes, the name
    /// table, and the section headers (a null one, `.text`, `.data`, and
    /// `.shstrtab`), with `.text` and `.data` holding `text` and `data`.
    fn elf(text: &[u8], data: &[u8]) -> Vec<u8> {
        let names = b"\0.text\0.data\0.shstrtab\0";
        let mut file = vec![0u8; ELF64_HEADER];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let text_offset = file.len();
        file.extend_from_slice(text);
        let data_offset = file.len();
        file.extend_from_slice(data);
        let names_offset = file.len();
        file.extend_from_slice(names);
        let table = file.len();
        let mut header = |name: u32, kind: u32, offset: usize, size: usize| {
            let mut entry = [0u8; 64];
            entry[..4].copy_from_slice(&name.to_le_bytes());
            entry[4..8].copy_from_slice(&kind.to_le_bytes());
            entry[24..32].copy_from_slice(&u64::try_from(offset).unwrap().to_le_bytes());
            entry[32..40].copy_from_slice(&u64::try_from(size).unwrap().to_le_bytes());
            file.extend_from_slice(&entry);
        };
        header(0, 0, 0, 0);
        header(1, 1, text_offset, text.len());
        header(7, 1, data_offset, data.len());
        header(13, 3, names_offset, names.len());
        file[0x28..0x30].copy_from_slice(&u64::try_from(table).unwrap().to_le_bytes());
        file[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        file[0x3c..0x3e].copy_from_slice(&4u16.to_le_bytes());
        file[0x3e..0x40].copy_from_slice(&3u16.to_le_bytes());
        file
    }

    #[test]
    fn reads_the_sections_of_an_elf_file() {
        let file = elf(b"TEXT", b"DATA!");
        let found = sections(&file).unwrap();
        let names: Vec<&str> = found.iter().map(|section| section.name.as_str()).collect();
        assert_eq!(names, ["", ".text", ".data", ".shstrtab"]);
        assert_eq!(found[1].bytes(&file), b"TEXT");
        assert_eq!(found[2].bytes(&file), b"DATA!");
        assert_eq!(sections(b"not an elf file"), None);
        // a section header table past the end
        let mut cut = file.clone();
        cut.truncate(file.len() - 1);
        assert_eq!(sections(&cut), None);
    }

    /// This test's own executable, a real ELF file, has the sections every
    /// linked binary does.
    #[test]
    fn reads_the_sections_of_this_executable() {
        let file = fs::read(std::env::current_exe().unwrap()).unwrap();
        let found = sections(&file).unwrap();
        for name in [".text", ".rodata", ".data"] {
            assert!(
                found.iter().any(|section| section.name == name),
                "{name} in {found:?}"
            );
        }
    }

    #[test]
    fn names_the_first_differing_section_and_every_one_that_differs() {
        let a = elf(b"TEXT", b"DATA!");
        assert_eq!(describe(&a, &a), "are identical");
        let data = elf(b"TEXT", b"DATA?");
        assert_eq!(
            describe(&a, &data),
            format!(
                "differ first at byte {}, in section .data; the sections that differ: .data",
                ELF64_HEADER + 8
            )
        );
        let both = elf(b"TEXt", b"DATA?");
        assert_eq!(
            describe(&a, &both),
            format!(
                "differ first at byte {}, in section .text; the sections that differ: .text, .data",
                ELF64_HEADER + 3
            )
        );
        // a longer .text moves every later byte, the section header table
        // too, whose offset the ELF header holds: sections are compared by
        // name and content, not offset
        let longer = elf(b"TEXT!", b"DATA!");
        assert_eq!(
            describe(&a, &longer),
            "differ first at byte 40, in the ELF header; the sections that differ: .text"
        );
        let mut header = a.clone();
        header[7] = 1;
        assert_eq!(
            describe(&a, &header),
            "differ first at byte 7, in the ELF header; no section's bytes differ"
        );
        assert_eq!(
            describe(b"not elf", b"not elF"),
            "differ first at byte 6; one isn't a 64-bit little-endian ELF file, so no section \
             is named"
        );
    }

    #[test]
    fn a_prefix_differs_at_its_end() {
        assert_eq!(first_difference(b"abc", b"abc"), None);
        assert_eq!(first_difference(b"abc", b"abd"), Some(2));
        assert_eq!(first_difference(b"ab", b"abc"), Some(2));
        assert_eq!(first_difference(b"abc", b""), Some(0));
    }

    #[test]
    fn the_clone_s_directory_is_kept_apart_from_the_checkout() {
        let root = crate::root();
        let inside = work_dir(&root, Some(root.join("target/reproducible")), &[]).unwrap_err();
        assert_eq!(inside.exit_code(), crate::EXIT_INPUT);
        assert!(
            inside.to_string().starts_with("check-reproducible: "),
            "{inside}"
        );
        let above = root.parent().unwrap().to_owned();
        assert!(work_dir(&root, Some(above), &[]).is_err());
        let apart = std::env::temp_dir().join("gro_reproducible_apart");
        assert_eq!(work_dir(&root, Some(apart.clone()), &[]).unwrap(), apart);
    }

    /// A `--dir` that climbs with `..` is refused, though it reads as apart:
    /// the kernel resolves a missing part's `..` only once the part is made,
    /// so `<parent>/missing/../<checkout>` reads as beside the checkout and
    /// would be made as the checkout.
    #[test]
    fn a_dir_that_climbs_is_refused() {
        let root = crate::root();
        let into = root
            .parent()
            .unwrap()
            .join("xtask_reproducible_missing/..")
            .join(root.file_name().unwrap());
        let apart = std::env::temp_dir().join("xtask_reproducible_missing/../apart");
        for dir in [into, apart] {
            let refused = work_dir(&root, Some(dir), &[]).unwrap_err();
            assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
            assert!(
                refused.to_string().contains("climbs with `..`"),
                "{refused}"
            );
        }
    }

    /// The check takes a directory that's missing, marked, or holding only
    /// the lock an earlier run left, and refuses any other, writing nothing
    /// in it: not its `src`, and not a lock file of another's.
    #[test]
    fn only_a_directory_the_check_owns_is_taken() {
        let root = crate::root();
        let base =
            std::env::temp_dir().join(format!("xtask_reproducible_owned_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let foreign = base.join("foreign");
        fs::create_dir_all(foreign.join("src")).unwrap();
        fs::write(foreign.join("src/keep"), "x").unwrap();
        fs::write(foreign.join(LOCK_FILE), "keep me").unwrap();
        let refused = take(&root, &foreign).map(|_| ()).unwrap_err();
        // a lock file that isn't one a run left
        let stranger = base.join("stranger");
        fs::create_dir_all(&stranger).unwrap();
        fs::write(stranger.join(LOCK_FILE), "not a process id").unwrap();
        let stranger_refused = take(&root, &stranger).is_err();
        // a lock as a run leaves it
        let left = base.join("left");
        fs::create_dir_all(&left).unwrap();
        fs::write(left.join(LOCK_FILE), "1234\n").unwrap();
        let adopted = take(&root, &left).map(|(dir, _)| dir).unwrap();
        let left_real = left.canonicalize().unwrap();
        let marked = fs::read_to_string(left.join(MARKER)).unwrap();
        // a marked directory with an earlier run's clone kept in it
        fs::create_dir_all(left.join("src/target")).unwrap();
        let again = take(&root, &left).is_ok();
        // a directory named through a symlink is taken as its real path
        let link = base.join("link");
        std::os::unix::fs::symlink(&left, &link).unwrap();
        let through_link = take(&root, &link).map(|(dir, _)| dir).unwrap();
        let fresh = take(&root, &base.join("fresh/dir")).is_ok();
        let fresh_marked = base.join("fresh/dir").join(MARKER).is_file();
        let file = base.join("file");
        fs::write(&file, "").unwrap();
        let not_a_dir = take(&root, &file).map(|_| ()).unwrap_err();
        let kept = (
            foreign.join("src/keep").is_file(),
            fs::read_to_string(foreign.join(LOCK_FILE)).unwrap(),
            foreign.join(MARKER).exists(),
        );
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        assert_eq!(
            refused.to_string(),
            format!(
                "check-reproducible: {} holds files the check didn't make (lock, src) and no \
                 .check-reproducible, so it isn't the check's to clone into; pass another --dir, \
                 or remove the directory if an earlier check-reproducible made it",
                foreign.display()
            )
        );
        assert_eq!(kept, (true, "keep me".to_owned(), false));
        assert!(stranger_refused);
        assert_eq!(adopted, left_real);
        assert_eq!(marked, MARKER_TEXT);
        assert!(again);
        assert_eq!(through_link, left_real);
        assert!(fresh && fresh_marked);
        assert_eq!(not_a_dir.exit_code(), crate::EXIT_INPUT);
        assert!(
            not_a_dir.to_string().contains("isn't a directory"),
            "{not_a_dir}"
        );
    }

    /// A symlink is neither the lock an earlier run left nor the marker,
    /// whatever it points at: a `lock` linked to a file holding a process
    /// id would have the check's lock write through it, and a marker linked
    /// to a file holding the marker's text would hand it a directory it
    /// didn't make. Each is refused and its target left as it was.
    #[test]
    fn a_symlink_is_neither_a_left_lock_nor_the_marker() {
        let root = crate::root();
        let base =
            std::env::temp_dir().join(format!("xtask_reproducible_links_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let pid_file = base.join("pid");
        fs::write(&pid_file, "42\n").unwrap();
        let linked_lock = base.join("linked_lock");
        fs::create_dir_all(&linked_lock).unwrap();
        std::os::unix::fs::symlink(&pid_file, linked_lock.join(LOCK_FILE)).unwrap();
        let lock_refused = take(&root, &linked_lock).map(|_| ()).unwrap_err();
        let marker_file = base.join("marker");
        fs::write(&marker_file, MARKER_TEXT).unwrap();
        let linked_marker = base.join("linked_marker");
        fs::create_dir_all(linked_marker.join("src")).unwrap();
        fs::write(linked_marker.join("src/keep"), "x").unwrap();
        std::os::unix::fs::symlink(&marker_file, linked_marker.join(MARKER)).unwrap();
        let marker_refused = take(&root, &linked_marker).map(|_| ()).unwrap_err();
        let kept = (
            fs::read_to_string(&pid_file).unwrap(),
            linked_marker.join("src/keep").is_file(),
            linked_lock.join(MARKER).exists(),
        );
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(lock_refused.exit_code(), crate::EXIT_INPUT);
        assert!(
            lock_refused.to_string().contains("(lock)"),
            "{lock_refused}"
        );
        assert_eq!(marker_refused.exit_code(), crate::EXIT_INPUT);
        assert!(
            marker_refused
                .to_string()
                .contains("(.check-reproducible, src)"),
            "{marker_refused}"
        );
        assert_eq!(kept, ("42\n".to_owned(), true, false));
    }

    /// The clone reads the taken directory again before it removes an
    /// earlier `src`: a parent swapped for a symlink since [`take`], or a
    /// directory of another's moved into its place, is refused, its `src`
    /// left as it was.
    #[test]
    fn the_clone_reads_its_directory_again_before_it_removes_anything() {
        let root = crate::root();
        let base =
            std::env::temp_dir().join(format!("xtask_reproducible_again_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // a commit no checkout holds, so a clone that went on would fail
        let sha = "0".repeat(40);
        let (swapped, _held) = take(&root, &base.join("parent/dir")).unwrap();
        fs::create_dir_all(swapped.join("src")).unwrap();
        fs::write(swapped.join("src/keep"), "x").unwrap();
        let parent = swapped.parent().unwrap().to_owned();
        let moved = parent.with_file_name("moved");
        fs::rename(&parent, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &parent).unwrap();
        let through_swap = clone(&root, &swapped, &sha, &[]).map(|_| ()).unwrap_err();
        let (replaced, _held) = take(&root, &base.join("replaced")).unwrap();
        fs::remove_file(replaced.join(MARKER)).unwrap();
        fs::create_dir_all(replaced.join("src")).unwrap();
        fs::write(replaced.join("src/keep"), "x").unwrap();
        let unmarked = clone(&root, &replaced, &sha, &[]).map(|_| ()).unwrap_err();
        let kept = (
            moved.join("dir/src/keep").is_file(),
            replaced.join("src/keep").is_file(),
        );
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(through_swap.exit_code(), crate::EXIT_INPUT);
        assert!(
            through_swap
                .to_string()
                .contains("so nothing in it is removed"),
            "{through_swap}"
        );
        assert_eq!(unmarked.exit_code(), crate::EXIT_INPUT);
        assert!(
            unmarked
                .to_string()
                .contains("(src) and no .check-reproducible"),
            "{unmarked}"
        );
        assert_eq!(kept, (true, true));
    }

    /// A pass removes its clone only from a directory still taken: a parent
    /// swapped for a symlink since [`take`], or a directory of another's
    /// moved into its place, is refused, its `src` left as it was.
    #[test]
    fn a_passed_clone_is_removed_only_from_a_directory_still_taken() {
        let root = crate::root();
        let base =
            std::env::temp_dir().join(format!("xtask_reproducible_remove_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (swapped, _held) = take(&root, &base.join("parent/dir")).unwrap();
        fs::create_dir_all(swapped.join("src")).unwrap();
        fs::write(swapped.join("src/keep"), "x").unwrap();
        let parent = swapped.parent().unwrap().to_owned();
        let moved = parent.with_file_name("moved");
        fs::rename(&parent, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &parent).unwrap();
        let through_swap = remove_clone(&swapped).unwrap_err();
        let (replaced, _held) = take(&root, &base.join("replaced")).unwrap();
        fs::remove_file(replaced.join(MARKER)).unwrap();
        fs::create_dir_all(replaced.join("src")).unwrap();
        fs::write(replaced.join("src/keep"), "x").unwrap();
        let unmarked = remove_clone(&replaced).unwrap_err();
        let (taken, _held) = take(&root, &base.join("taken")).unwrap();
        fs::create_dir_all(taken.join("src")).unwrap();
        fs::write(taken.join("src/clone"), "x").unwrap();
        let removed = remove_clone(&taken).is_ok()
            && !taken.join("src").exists()
            && taken.join(MARKER).is_file();
        let kept = (
            moved.join("dir/src/keep").is_file(),
            replaced.join("src/keep").is_file(),
        );
        fs::remove_dir_all(&base).unwrap();
        assert!(
            through_swap
                .to_string()
                .contains("so nothing in it is removed"),
            "{through_swap}"
        );
        assert!(
            unmarked
                .to_string()
                .contains("(src) and no .check-reproducible"),
            "{unmarked}"
        );
        assert_eq!(kept, (true, true));
        assert!(removed);
    }

    /// A variable that configures how cargo compiles is refused first too,
    /// `RUSTC` among them, before the `--dir` is read.
    #[test]
    fn a_codegen_override_in_the_environment_is_refused_first() {
        let root = crate::root();
        let dir = std::env::temp_dir().join("xtask_reproducible_missing/../overridden");
        let env = [(OsString::from("RUSTC"), OsString::from("rustc"))];
        let refused = check_reproducible(&root, Some(dir), &env).unwrap_err();
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        let message = refused.to_string();
        assert!(
            message.contains("would take RUSTC and the clone's wouldn't"),
            "{message}"
        );
    }

    /// A cargo config only the clone's build would read, above the clone's
    /// directory or in it, is refused: by [`work_dir`], before anything is
    /// made, and by [`clone`], before anything is removed. One above the
    /// checkout too, or cargo's home's, which both builds read, isn't.
    #[test]
    fn a_cargo_config_only_the_clone_reads_is_refused() {
        let root = crate::root();
        let base =
            std::env::temp_dir().join(format!("xtask_reproducible_config_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let env = |vars: &[(&str, &Path)]| -> Vec<(OsString, OsString)> {
            vars.iter()
                .map(|(name, value)| (OsString::from(name), value.as_os_str().to_owned()))
                .collect()
        };
        let config = |dir: &Path, name: &str| {
            fs::create_dir_all(dir.join(".cargo")).unwrap();
            fs::write(dir.join(".cargo").join(name), "").unwrap();
        };
        config(&base.join("above"), "config.toml");
        let above = work_dir(&root, Some(base.join("above/dir")), &[]).unwrap_err();
        let made = base.join("above/dir").exists();
        // a --dir whose own path passes no config, through a symlink to below one
        fs::create_dir_all(base.join("above/deep")).unwrap();
        std::os::unix::fs::symlink(base.join("above/deep"), base.join("linked")).unwrap();
        let linked = work_dir(&root, Some(base.join("linked/dir")), &[]).unwrap_err();
        let (inside, _held) = take(&root, &base.join("inside")).unwrap();
        fs::create_dir_all(inside.join("src")).unwrap();
        fs::write(inside.join("src/keep"), "x").unwrap();
        config(&inside, "config");
        let in_dir = clone(&root, &inside, &"0".repeat(40), &[])
            .map(|_| ())
            .unwrap_err();
        let kept = inside.join("src/keep").is_file();
        // above the checkout as well as the clone's directory
        config(&base.join("shared"), "config.toml");
        let shared =
            refuse_clone_configs(&base.join("shared/checkout"), &base.join("shared/dir"), &[]);
        // cargo's home, named by CARGO_HOME, through a symlink, or by HOME,
        // an empty CARGO_HOME as cargo reads it
        let home = base.join("home");
        config(&home, "config.toml");
        std::os::unix::fs::symlink(home.join(".cargo"), base.join("linked_home")).unwrap();
        let homes = [
            env(&[("CARGO_HOME", &home.join(".cargo"))]),
            env(&[("CARGO_HOME", &base.join("linked_home"))]),
            env(&[("HOME", &home)]),
            env(&[("CARGO_HOME", Path::new("")), ("HOME", &home)]),
        ]
        .map(|env| work_dir(&root, Some(home.join("dir")), &env).is_ok());
        let elsewhere = work_dir(
            &root,
            Some(home.join("dir")),
            &env(&[("CARGO_HOME", &base.join("other")), ("HOME", &home)]),
        )
        .unwrap_err();
        fs::remove_dir_all(&base).unwrap();
        for (refused, config) in [
            (above, "above/.cargo/config.toml"),
            (linked, "above/.cargo/config.toml"),
            (in_dir, "inside/.cargo/config"),
            (elsewhere, "home/.cargo/config.toml"),
        ] {
            assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
            let message = refused.to_string();
            assert!(
                message.contains(&format!("{config})"))
                    && message.contains(
                        "the clone's build would read a cargo config the checkout's wouldn't"
                    ),
                "{message}"
            );
        }
        assert!(!made);
        assert!(kept);
        assert!(shared.is_ok());
        assert_eq!(homes, [true; 4]);
    }

    /// With no `--dir`, the directory is the cache's, from `XDG_CACHE_HOME`
    /// or `HOME`, each taken only when absolute: a relative one would put
    /// the clone wherever the check runs.
    #[test]
    fn the_default_dir_takes_only_an_absolute_cache() {
        let root = crate::root();
        let env = |vars: &[(&str, &str)]| -> Vec<(OsString, OsString)> {
            vars.iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value)))
                .collect()
        };
        let default = |vars: &[(&str, &str)]| work_dir(&root, None, &env(vars));
        assert_eq!(
            default(&[("XDG_CACHE_HOME", "/cache"), ("HOME", "/home/someone")]).unwrap(),
            Path::new("/cache/gro/reproducible")
        );
        assert_eq!(
            default(&[("XDG_CACHE_HOME", "cache"), ("HOME", "/home/someone")]).unwrap(),
            Path::new("/home/someone/.cache/gro/reproducible")
        );
        for vars in [
            &[("XDG_CACHE_HOME", "cache"), ("HOME", "home")][..],
            &[("HOME", "")],
            &[],
        ] {
            let refused = default(vars).unwrap_err();
            assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
            assert!(
                refused.to_string().contains("set to an absolute path"),
                "{refused}"
            );
        }
    }

    /// Once the directory exists, its real path is read whole, through a
    /// symlink into the checkout.
    #[test]
    fn the_taken_directory_is_read_again_through_its_symlinks() {
        let root = crate::root();
        let dir =
            std::env::temp_dir().join(format!("xtask_reproducible_real_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(root.join("crates"), dir.join("link")).unwrap();
        let through = real_dir(&root, &dir.join("link"));
        let beside = real_dir(&root, &dir);
        let dir_real = dir.canonicalize().unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let refused = through.unwrap_err();
        assert!(
            refused.to_string().contains("must not hold one another"),
            "{refused}"
        );
        assert_eq!(beside.unwrap(), dir_real);
    }

    /// With [`BUILD_ENV`], cargo runs neither kind of rustc wrapper nor the
    /// compiler a config file names, though the config sets each in the
    /// forms a line scan misses (an inline table, a quoted key); without it,
    /// it runs them. Each is a script that fails, so running any fails the
    /// build. The crate has no dependency, so nothing is fetched. The script
    /// is committed, not written by the test, since a file just written
    /// can't run while another thread's fork holds it open for writing
    /// (`ETXTBSY`), which would fail the build without running it.
    #[test]
    fn the_build_env_turns_off_what_a_cargo_config_sets() {
        let dir = std::env::temp_dir().join(format!(
            "xtask_reproducible_build_env_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join(".cargo")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        let script =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reproducible/refuse.sh");
        let script = script.display();
        fs::write(
            dir.join(".cargo/config.toml"),
            format!(
                "build = {{ rustc-wrapper = \"{script}\", 'rustc-workspace-wrapper' = \"{script}\", \
                 \"rustc\" = \"{script}\" }}\n"
            ),
        )
        .unwrap();
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let build = |env: &[(&str, &str)]| {
            Command::new(&cargo)
                .args(["build", "--offline", "--quiet"])
                .current_dir(&dir)
                .env_remove("RUSTC")
                .env_remove("RUSTC_WRAPPER")
                .env_remove("RUSTC_WORKSPACE_WRAPPER")
                .envs(env.iter().copied())
                .env("CARGO_TARGET_DIR", dir.join("target"))
                .env("REFUSE_SH_RAN", dir.join("ran"))
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        };
        let configured = build(&[]);
        let ran = dir.join("ran").exists();
        fs::remove_file(dir.join("ran")).ok();
        let turned_off = build(&BUILD_ENV);
        let ran_turned_off = dir.join("ran").exists();
        fs::remove_dir_all(&dir).unwrap();
        assert!(!configured && ran, "the config's wrapper and compiler ran");
        assert!(turned_off && !ran_turned_off);
    }

    #[test]
    fn the_clone_s_build_takes_the_build_env() {
        let src = Path::new("/nonexistent/src");
        let command = clone_build(src);
        let envs: Vec<(String, Option<String>)> = command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for (key, value) in BUILD_ENV {
            assert!(
                envs.contains(&(key.to_owned(), Some(value.to_owned()))),
                "{key} in {envs:?}"
            );
        }
        assert!(envs.contains(&(
            "CARGO_TARGET_DIR".to_owned(),
            Some("/nonexistent/src/target".to_owned())
        )));
    }

    /// A rustc wrapper in the check's own environment is refused before
    /// anything is built or written, the `--dir` (one that climbs, refused
    /// next) never read; an empty one, which turns a wrapper off, isn't.
    /// The caller's and one a cargo config's `[env]` sets look alike there.
    #[test]
    fn a_rustc_wrapper_in_the_environment_is_refused_first() {
        let root = crate::root();
        let dir = std::env::temp_dir().join("xtask_reproducible_missing/../wrapped");
        let check = |vars: &[(&str, &str)]| {
            let env: Vec<(OsString, OsString)> = vars
                .iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value)))
                .collect();
            check_reproducible(&root, Some(dir.clone()), &env).unwrap_err()
        };
        for (vars, named) in [
            (
                &[
                    ("RUSTC_WRAPPER", "sccache"),
                    ("RUSTC_WORKSPACE_WRAPPER", ""),
                ][..],
                "rustc wrapper (RUSTC_WRAPPER)",
            ),
            (
                &[("RUSTC_WORKSPACE_WRAPPER", "/bin/false")],
                "rustc wrapper (RUSTC_WORKSPACE_WRAPPER)",
            ),
            (
                &[
                    ("RUSTC_WRAPPER", "sccache"),
                    ("RUSTC_WORKSPACE_WRAPPER", "sccache"),
                ],
                "rustc wrapper (RUSTC_WRAPPER and RUSTC_WORKSPACE_WRAPPER)",
            ),
        ] {
            let refused = check(vars);
            assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
            let message = refused.to_string();
            assert!(
                message.contains(named)
                    && message.contains("a cargo config's [env], where `force = true`")
                    && message.contains("unset it, or remove the config's entry"),
                "{message}"
            );
        }
        let empty = check(&[("RUSTC_WRAPPER", ""), ("RUSTC_WORKSPACE_WRAPPER", "")]);
        assert!(!empty.to_string().contains("rustc wrapper"), "{empty}");
    }

    /// A `--dir` that doesn't exist yet, reached through a symlink into the
    /// checkout, is refused: the nesting is read from the real path of the
    /// part that exists.
    #[test]
    fn a_symlink_into_the_checkout_is_seen_through() {
        let root = crate::root();
        let dir = std::env::temp_dir().join(format!("xtask_reproducible_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&root, dir.join("link")).unwrap();
        let through = work_dir(&root, Some(dir.join("link/target/not_yet")), &[]);
        let beside = work_dir(&root, Some(dir.join("not_yet/either")), &[]);
        fs::remove_dir_all(&dir).unwrap();
        let refused = through.unwrap_err();
        assert!(
            refused.to_string().contains("must not hold one another"),
            "{refused}"
        );
        assert_eq!(beside.unwrap(), dir.join("not_yet/either"));
    }

    /// The variables the parent of [`clone_in_a_child`] sets, each naming
    /// nothing, so a git command inheriting one works elsewhere or fails.
    const CLONE_OVERRIDES: [&str; 4] = [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_INDEX_FILE",
    ];

    /// The variable naming the scratch directory [`clone_in_a_child`] works
    /// in, set only by its parent.
    const CLONE_CHILD_DIR: &str = "XTASK_REPRODUCIBLE_CLONE_CHILD";

    /// The clone's git commands inherit no `GIT_*` variable: run in a child
    /// of this test binary with `GIT_DIR` and its kin naming nothing, the
    /// clone is a checkout of its own at `src`, and git writes no trace.
    #[test]
    fn the_clone_s_git_ignores_the_variables_that_redirect_it() {
        let scratch =
            std::env::temp_dir().join(format!("xtask_reproducible_git_env_{}", std::process::id()));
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
                "reproducible::tests::clone_in_a_child",
                "--include-ignored",
                "--nocapture",
            ])
            .env(CLONE_CHILD_DIR, &scratch);
        for name in CLONE_OVERRIDES {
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
        let (traced, redirected) = (
            scratch.join("trace").exists(),
            scratch.join("nothing").exists(),
        );
        fs::remove_dir_all(&scratch).unwrap();
        assert!(output.status.success(), "{printed}");
        assert!(printed.contains("1 passed"), "{printed}");
        assert_eq!((traced, redirected), (false, false));
    }

    /// [`the_clone_s_git_ignores_the_variables_that_redirect_it`]'s child.
    #[test]
    #[ignore = "run by the_clone_s_git_ignores_the_variables_that_redirect_it in a child"]
    fn clone_in_a_child() {
        let Some(scratch) = std::env::var_os(CLONE_CHILD_DIR).map(PathBuf::from) else {
            return;
        };
        for name in CLONE_OVERRIDES {
            assert!(std::env::var_os(name).is_some(), "{name}");
        }
        let origin = scratch.join("origin");
        let sha = GitState::read(&origin, &origin.join("history"))
            .unwrap()
            .sha;
        let (dir, _held) = take(&origin, &scratch.join("dir")).unwrap();
        let src = clone(&origin, &dir, &sha, &[]).unwrap();
        assert!(src.join(".git").is_dir());
        assert_eq!(
            fs::read_to_string(src.join("file.txt")).unwrap(),
            "committed\n"
        );
        assert_eq!(GitState::read(&src, &src.join("history")).unwrap().sha, sha);
    }
}
