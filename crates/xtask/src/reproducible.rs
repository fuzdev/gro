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
//!    archives are linked into its `target/rusty_v8/`, so nothing downloads,
//!    and its `node_modules` into the clone, where the build reads the files
//!    of Gro's peers whose code cache it embeds, each held to the BLAKE3
//!    `src/peer_cache.json` pins, so the link adds nothing the commit
//!    doesn't name; the commit's `.gitignore` ignores the link, so the
//!    clone's tree stays clean.
//!    The directory is one the check owns ([`take`]): it removes an earlier
//!    clone only from a directory it marked as its own.
//! 3. The clone's `cargo xtask build --release`, from the cleared environment
//!    the perf rule's base build uses ([`crate::bench::base::BASE_BUILD_ENV`]),
//!    so the clone's own toolchain pin decides, into the clone's own target
//!    directory, cold.
//! 4. Both builds' `rustc --version` must agree, then the two binaries and
//!    the snapshot files, the embed, and the code caches each embeds are
//!    compared. A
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
    BASE_BUILD_ENV, clean_command, codegen_overrides, link_node_modules, link_v8_archives,
    rustc_version,
};
use crate::cmd::{Profile, StepResult, run_git};
use crate::error::XtaskError;
use crate::owned_dir::Owner;
use crate::snapshot::{self, EMBED_FILES, Measurement, SNAPSHOT_FILES};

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

    crate::check::fetch_v8(root)?;
    let target_dir = crate::cmd::cargo_target_dir(root)?;
    let first = snapshot::build(
        root,
        &target_dir,
        Profile::Release,
        Measurement::None,
        &BUILD_ENV,
    )?;
    if first.snapshot.commit != state.sha {
        return Err(XtaskError::Failed(format!(
            "the checkout moved during its build: it embeds `{}`, not `{}`",
            first.snapshot.commit, state.sha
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
/// archives and `node_modules` linked in, replacing an earlier one, and
/// returns its path.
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
    link_node_modules(&root.join("node_modules"), &src)
        .map_err(|error| XtaskError::io("link node_modules into", &src, error))?;
    Ok(src)
}

/// Compares the binary `first` with `second`, and the snapshot files, the
/// embed, and its code caches beside each, failing with what [`describe`] finds when they differ, which names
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
    for file in SNAPSHOT_FILES.into_iter().chain(EMBED_FILES) {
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
        "the snapshot files, the embed, and its code cache are identical".to_owned()
    } else {
        format!(
            "the snapshot files, embed, or code cache that differ: {}",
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
mod tests;
