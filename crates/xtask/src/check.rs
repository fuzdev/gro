//! The checks of the repo: the Rust gates, the V8 archive they start from, and
//! the JS/TS under `crates/`.
//!
//! `cargo xtask check` runs these steps in order, printing each command first
//! and stopping at the first failure with that step's exit code;
//! `check-rust` runs 1 to 3 (CI's rust job), `check-js` only 4 (CI's Node
//! job, which has no V8 build). The steps live here only, and CI's jobs run
//! these commands rather than repeating them:
//!
//! 1. the text the binary carries from the checkout, holding none of the
//!    roots the release's builder-path check refuses
//!    ([`crate::builder_paths`]), the V8 archive, as `fetch-v8`, and the
//!    vendored crates, each its published crate plus its patch
//!    ([`crate::vendor::check`])
//! 2. the Rust gates: `cargo fmt`, `cargo clippy` (again for `gro_runtime`
//!    and `gro_sys` with their `testing` features off, as the release builds
//!    them, which the workspace's run turns on through `gro_cli`'s
//!    dev-dependencies, and again with the `phases` and `prices` features on
//!    `gro_runtime` and `gro_cli`), `cargo test`
//!    (again for `gro_runtime`'s unit tests with the features), and
//!    `cargo doc`, with warnings denied; after clippy, the first build, the
//!    V8 library copy it left is checked before the tests run V8 code
//! 3. the snapshot build, as `build --verify`
//! 4. the JS/TS under `crates/`, which `gro check`'s typecheck and format
//!    don't reach: `tsc` over each `tsconfig.json` under `crates/*/js/`, then
//!    `gro format --check` over every `.ts`, `.mts`, and `.js` file under
//!    `crates/` (it says so when there are none)
//! 5. `gro check`
//!
//! Steps 4 and 5 run Gro on the checkout's own Node gro, `./dist/gro.js`,
//! never a `gro` found on `PATH`, which may be the installed binary running
//! the Gro embedded at its own commit or a global Node gro of another
//! checkout. [`node_gro`] refuses, before `check` runs anything, a build
//! that would run something other than the tree under check: missing, not
//! executable, older than a file under `src/lib`, or deferring to a Gro
//! installed in `node_modules`. It's a guardrail against a stale or
//! missing build, not a boundary: a `dist/` rebuilt from other source, one
//! whose times were moved, and one still holding the build of a source
//! deleted since pass it.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::cmd::{CargoDirs, Profile, StepResult, cargo_dirs, relative, run, run_program};
use crate::error::{InputStage, XtaskError};
use crate::snapshot::{self, Measurement};
use crate::v8_archive;

/// The repo's own TypeScript compiler, relative to the root.
const TSC: &str = "node_modules/.bin/tsc";

/// The checkout's own Node gro, relative to the root, as Gro's docs name
/// it for Gro's own checkout: its build's Node CLI.
const NODE_GRO: &str = "dist/gro.js";

/// The sources the Node gro is built from, relative to the root.
const NODE_GRO_SOURCES: &str = "src/lib";

/// A Gro installed in the checkout's `node_modules`, which `./dist/gro.js`
/// defers to when it exists (`resolve_gro_module_path` in Gro's
/// `internal/node_gro_module_path.ts`).
const INSTALLED_GRO: &str = "node_modules/.bin/gro";

/// What builds the Node gro, as a refusal of [`node_gro`] names it for a
/// checkout with no usable build.
const NODE_GRO_BUILD_HINT: &str = "build it with `npm i` and `npm run bootstrap`";

/// What rebuilds a stale Node gro, as [`node_gro`]'s refusal names it.
const NODE_GRO_REBUILD_HINT: &str = "rebuild it with `npm run bootstrap`";

/// Ensures the pinned V8 archive is in place and verified, and that the next
/// build rewrites any library copy missing from the build directory.
/// Returns cargo's directories, whose build directory it reads to heal.
pub fn fetch_v8(root: &Path) -> Result<CargoDirs, XtaskError> {
    let path = v8_archive::ensure(root)?;
    println!(
        "[xtask] the V8 archive is verified: {}",
        relative(root, &path)
    );
    let dirs = cargo_dirs(root)?;
    v8_archive::heal_missing_copies(root, &dirs.build)?;
    Ok(dirs)
}

/// Checks the V8 library copy the last build of `profile` left under
/// `build_dir` against the pin, before anything runs V8 code.
pub fn verify_linked_step(build_dir: &Path, profile: Profile) -> StepResult {
    v8_archive::verify_linked(build_dir, profile)?;
    println!("[xtask] the V8 library copy matches the pinned archive");
    Ok(())
}

pub fn check(root: &Path) -> StepResult {
    // first, so a build `gro check` would refuse fails before the Rust gates' long run
    node_gro(root)?;
    check_rust(root)?;
    check_crates_js(root)?;
    run_node_gro(root, &["check"])
}

/// The checkout's own Node gro, `./dist/gro.js`, refused unless it runs
/// the tree under check: it must exist and be executable, be no older
/// than any file under `src/lib`, and find no Gro installed in
/// `node_modules`, which it would run instead. A partly built `dist/` is
/// the Node gro's own to refuse, naming the file it lacks.
pub fn node_gro(root: &Path) -> Result<PathBuf, XtaskError> {
    let refused = |message: String, hint: &str| XtaskError::Input {
        stage: InputStage::NodeGro,
        message: format!("{message}; {hint}"),
    };
    let path = root.join(NODE_GRO);
    let built = match fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => {
            return Err(refused(
                format!("./{NODE_GRO} isn't a file"),
                NODE_GRO_BUILD_HINT,
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(refused(
                format!("./{NODE_GRO} is missing, so this checkout's Node gro isn't built"),
                NODE_GRO_BUILD_HINT,
            ));
        }
        Err(error) => return Err(XtaskError::io("read", &path, error)),
    };
    if built.permissions().mode() & 0o111 == 0 {
        return Err(refused(
            format!("./{NODE_GRO} isn't executable"),
            NODE_GRO_BUILD_HINT,
        ));
    }
    let built_at = built
        .modified()
        .map_err(|error| XtaskError::io("read the time of", &path, error))?;
    let sources = root.join(NODE_GRO_SOURCES);
    if let Some(newer) =
        newer_file(&sources, built_at).map_err(|error| XtaskError::io("read", &sources, error))?
    {
        return Err(refused(
            format!(
                "{} is newer than ./{NODE_GRO}, so this checkout's Node gro is stale",
                relative(root, &newer)
            ),
            NODE_GRO_REBUILD_HINT,
        ));
    }
    let installed = root.join(INSTALLED_GRO);
    if fs::symlink_metadata(&installed).is_ok() {
        return Err(XtaskError::Input {
            stage: InputStage::NodeGro,
            message: format!(
                "{INSTALLED_GRO} is in this checkout, and ./{NODE_GRO} runs the Gro beside \
                 the file it resolves to, rather than this checkout's own, whenever it resolves: \
                 remove it"
            ),
        });
    }
    Ok(path)
}

/// Runs `args` on the checkout's own Node gro, refused as [`node_gro`]
/// refuses it.
fn run_node_gro(root: &Path, args: &[&str]) -> StepResult {
    let program = node_gro(root)?;
    run_program(root, &[], &program, &format!("./{NODE_GRO}"), args)
}

/// The first file found under `dir` modified after `time`, skipping
/// nothing: the Node gro is built from all of it.
fn newer_file(dir: &Path, time: SystemTime) -> io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if let Some(newer) = newer_file(&path, time)? {
                return Ok(Some(newer));
            }
        } else if entry.metadata()?.modified()? > time {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// The Rust half of [`check`]: the builder-path scan, the V8 archive, the
/// Rust gates, and the snapshot build with its verification.
pub fn check_rust(root: &Path) -> StepResult {
    // first: it reads only the checkout, so it fails before anything downloads or builds
    crate::builder_paths::check(root)?;
    let dirs = fetch_v8(root)?;
    crate::vendor::check(root)?;
    run(root, &[], "cargo", &["fmt", "--all", "--check"])?;
    run(
        root,
        &[],
        "cargo",
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    // `gro_cli`'s dev-dependencies turn `testing` on for both crates in every `--all-targets`
    // clippy that selects `gro_cli`, so their code without it, as the release builds them,
    // goes unlinted there
    run(
        root,
        &[],
        "cargo",
        &[
            "clippy",
            "--locked",
            "-p",
            "gro_runtime",
            "-p",
            "gro_sys",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    // the workspace clippy builds without them, so the measurement features' code goes unlinted there
    run(
        root,
        &[],
        "cargo",
        &[
            "clippy",
            "--locked",
            "-p",
            "gro_runtime",
            "-p",
            "gro_cli",
            "--features",
            "gro_runtime/phases,gro_runtime/prices,gro_cli/phases,gro_cli/prices",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    // the first build step; check the V8 library copy before the tests run V8 code
    verify_linked_step(&dirs.build, Profile::Debug)?;
    run(
        root,
        &[],
        "cargo",
        &["test", "--locked", "--workspace", "--no-fail-fast"],
    )?;
    // the measurement features' own unit tests, which the workspace's leave out
    run(
        root,
        &[],
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "gro_runtime",
            "--features",
            "phases,prices",
            "--lib",
        ],
    )?;
    // private items too, so the links in their docs are checked
    run(
        root,
        &[("RUSTDOCFLAGS", "-D warnings")],
        "cargo",
        &[
            "doc",
            "--locked",
            "--workspace",
            "--no-deps",
            "--document-private-items",
        ],
    )?;
    let build = snapshot::build(root, &dirs, Profile::Debug, Measurement::None, &[])?;
    snapshot::verify(root, false, &build)
}

/// Typechecks and format-checks the JS/TS under `crates/`, the format
/// check on the checkout's own Node gro ([`node_gro`]).
pub fn check_crates_js(root: &Path) -> StepResult {
    // first, so a refused build fails before the typecheck runs
    node_gro(root)?;
    let crates = root.join("crates");

    let tsconfigs =
        find_tsconfigs(&crates).map_err(|error| XtaskError::io("read", &crates, error))?;
    if tsconfigs.is_empty() {
        println!("[xtask] no tsconfig.json found under crates/*/js/, nothing to typecheck");
    }
    let tsc = root.join(TSC);
    for tsconfig in &tsconfigs {
        let tsconfig = relative(root, tsconfig);
        run_program(root, &[], &tsc, TSC, &["--noEmit", "-p", &tsconfig])?;
    }

    let mut sources = Vec::new();
    find_js_sources(&crates, &mut sources)
        .map_err(|error| XtaskError::io("read", &crates, error))?;
    if sources.is_empty() {
        println!("[xtask] no .ts, .mts, or .js files under crates/, nothing to format-check");
        return Ok(());
    }
    sources.sort();
    let sources: Vec<String> = sources
        .iter()
        .map(|source| relative(root, source))
        .collect();
    // the paths go before `--check`, which would otherwise take the first as its value
    let mut args = vec!["format"];
    args.extend(sources.iter().map(String::as_str));
    args.push("--check");
    run_node_gro(root, &args)
}

/// Finds every `tsconfig.json` under `crates/*/js/`, sorted: a crate's own,
/// and one in a directory under it that is a program of its own.
fn find_tsconfigs(crates: &Path) -> io::Result<Vec<PathBuf>> {
    let mut tsconfigs = Vec::new();
    for entry in fs::read_dir(crates)? {
        let js = entry?.path().join("js");
        if js.is_dir() {
            find_tsconfigs_under(&js, &mut tsconfigs)?;
        }
    }
    tsconfigs.sort();
    Ok(tsconfigs)
}

/// Collects every `tsconfig.json` under `dir`, skipping `node_modules`.
fn find_tsconfigs_under(dir: &Path, tsconfigs: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "node_modules" {
                find_tsconfigs_under(&path, tsconfigs)?;
            }
        } else if entry.file_name() == "tsconfig.json" {
            tsconfigs.push(path);
        }
    }
    Ok(())
}

/// Collects every `.ts`, `.mts`, and `.js` file under `dir`, skipping
/// `node_modules`. `.mjs` stays out: it's the extension for a fixture that
/// must not parse (a syntax-error case), which a format check would reject.
fn find_js_sources(dir: &Path, sources: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "node_modules" {
                find_js_sources(&path, sources)?;
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext == "ts" || ext == "mts" || ext == "js")
        {
            sources.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::EXIT_INPUT;

    /// A checkout in a fresh directory named for `name`: `src/lib` with a
    /// file in a directory of its own, and an executable `dist/gro.js`,
    /// which no test runs, built after the sources.
    fn checkout(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xtask_check_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/lib/sub")).unwrap();
        fs::create_dir_all(root.join("dist")).unwrap();
        fs::write(root.join("src/lib/a.ts"), "").unwrap();
        fs::write(root.join("src/lib/sub/b.ts"), "").unwrap();
        let gro = root.join(NODE_GRO);
        fs::write(&gro, "").unwrap();
        fs::set_permissions(&gro, fs::Permissions::from_mode(0o755)).unwrap();
        let sources_at = SystemTime::now() - Duration::from_secs(60);
        for file in ["src/lib/a.ts", "src/lib/sub/b.ts"] {
            touch(&root.join(file), sources_at);
        }
        touch(&gro, sources_at + Duration::from_secs(10));
        root
    }

    fn touch(path: &Path, time: SystemTime) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    fn refusal(root: &Path) -> String {
        let error = node_gro(root).unwrap_err();
        assert_eq!(error.exit_code(), EXIT_INPUT, "{error}");
        error.to_string()
    }

    #[test]
    fn a_built_checkout_runs_its_own_node_gro() {
        let root = checkout("built");
        assert_eq!(node_gro(&root).unwrap(), root.join(NODE_GRO));
        // a source as old as the build is current
        let built_at = fs::metadata(root.join(NODE_GRO))
            .unwrap()
            .modified()
            .unwrap();
        touch(&root.join("src/lib/a.ts"), built_at);
        assert_eq!(node_gro(&root).unwrap(), root.join(NODE_GRO));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_node_gro_that_would_run_another_tree_is_refused() {
        let hint = "; build it with `npm i` and `npm run bootstrap`";

        let root = checkout("missing");
        fs::remove_file(root.join(NODE_GRO)).unwrap();
        assert_eq!(
            refusal(&root),
            format!(
                "node gro: ./dist/gro.js is missing, so this checkout's Node gro isn't built{hint}"
            )
        );
        fs::create_dir(root.join(NODE_GRO)).unwrap();
        assert_eq!(
            refusal(&root),
            format!("node gro: ./dist/gro.js isn't a file{hint}")
        );
        fs::remove_dir_all(&root).unwrap();

        let root = checkout("unexecutable");
        fs::set_permissions(root.join(NODE_GRO), fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            refusal(&root),
            format!("node gro: ./dist/gro.js isn't executable{hint}")
        );
        fs::remove_dir_all(&root).unwrap();

        // a source in a directory under `src/lib` edited after the build
        let root = checkout("stale");
        touch(
            &root.join("src/lib/sub/b.ts"),
            SystemTime::now() + Duration::from_secs(60),
        );
        assert_eq!(
            refusal(&root),
            "node gro: src/lib/sub/b.ts is newer than ./dist/gro.js, so this checkout's Node gro \
             is stale; rebuild it with `npm run bootstrap`"
        );
        fs::remove_dir_all(&root).unwrap();

        // an installed Gro, which the Node gro defers to, and a dangling link left by one
        for (name, target) in [
            ("installed", "../@fuzdev/gro/dist/gro.js"),
            ("installed_dangling", "../nowhere/gro.js"),
        ] {
            let root = checkout(name);
            fs::create_dir_all(root.join("node_modules/.bin")).unwrap();
            // the installed package's own build, which the first link resolves to
            let installed_dist = root.join("node_modules/@fuzdev/gro/dist");
            fs::create_dir_all(&installed_dist).unwrap();
            fs::write(installed_dist.join("gro.js"), "").unwrap();
            std::os::unix::fs::symlink(target, root.join(INSTALLED_GRO)).unwrap();
            assert_eq!(
                refusal(&root),
                "node gro: node_modules/.bin/gro is in this checkout, and ./dist/gro.js runs the \
                 Gro beside the file it resolves to, rather than this checkout's own, whenever it \
                 resolves: remove it"
            );
            fs::remove_dir_all(&root).unwrap();
        }
    }

    /// `check-js` format-checks on the checkout's Node gro, by its path,
    /// and refuses a missing one before its typecheck runs. Its Node gro
    /// and `tsc` link to committed fixtures, not files the test writes,
    /// since a file just written can't run while another thread's fork
    /// holds it open for writing (`ETXTBSY`).
    #[test]
    fn check_js_runs_the_checkout_s_node_gro() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/node_gro");
        let root = checkout("check_js");
        // the sources older than the fixture the Node gro links to
        for file in ["src/lib/a.ts", "src/lib/sub/b.ts"] {
            touch(&root.join(file), SystemTime::UNIX_EPOCH);
        }
        fs::remove_file(root.join(NODE_GRO)).unwrap();
        std::os::unix::fs::symlink(fixtures.join("gro"), root.join(NODE_GRO)).unwrap();
        fs::create_dir_all(root.join("crates/c/js")).unwrap();
        fs::write(root.join("crates/c/js/tsconfig.json"), "{}").unwrap();
        fs::write(root.join("crates/c/js/a.ts"), "").unwrap();
        fs::create_dir_all(root.join("node_modules/.bin")).unwrap();
        std::os::unix::fs::symlink(fixtures.join("tsc"), root.join(TSC)).unwrap();

        check_crates_js(&root).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("ran")).unwrap(),
            "format\ncrates/c/js/a.ts\n--check\n"
        );

        fs::remove_file(root.join("tsc_ran")).unwrap();
        fs::remove_file(root.join(NODE_GRO)).unwrap();
        let error = check_crates_js(&root).unwrap_err();
        assert!(error.to_string().contains("is missing"), "{error}");
        assert!(!root.join("tsc_ran").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
