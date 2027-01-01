//! `cargo xtask`: dev automation for the gro repo. Every step runs from the
//! workspace root, so `cargo xtask` works the same from any directory in the
//! checkout.
//!
//! - `fetch-v8` downloads the pinned V8 archive and verifies its SHA-256
//!   ([`v8_archive`]); every cargo build links it through `RUSTY_V8_ARCHIVE`
//!   in `.cargo/config.toml`, so a fresh checkout runs this (or any xtask
//!   that builds) first
//! - `build [--release | --profiling] [--verify]` builds `fgro` with an
//!   embedded startup snapshot and embed of Gro's own library, and
//!   `package.json`'s version, at `<target>/gro_snapshot/<profile>/fgro`
//!   ([`snapshot`]); `--profiling` builds the workspace's `profiling`
//!   profile, for profiling by hand, which `--verify` doesn't check
//! - `check`, `check-rust`, `check-js`: the repo's gates ([`check`])
//! - `check-reproducible [--dir <dir>]` builds the release `fgro` again in a
//!   clone of the checkout's commit at another path and fails unless the two
//!   are identical, byte for byte ([`reproducible`]); CI runs it as a job of
//!   its own, and `check` doesn't
//! - `fetch-wpt [--from <dir>]` puts the pinned web-platform-tests files in
//!   `target/wpt/` ([`wpt`]), which `gro_cli`'s `wpt` and `net_helper` tests
//!   run, from `../wpt` or the clone at `<dir>` when it holds them, else from
//!   upstream
//! - `vendor-patch <name>` regenerates `vendor/<name>.patch` from the
//!   vendored tree ([`vendor`])
//! - `faults [NAME...]` plants each of the escape suite's kept faults, or
//!   those named by fault, promise, or file, in a copy of the checkout, and
//!   fails unless each one's test fails ([`faults`]); too slow for `check`,
//!   so CI's `faults` job runs it, while the census holds the table to the
//!   tree in the gate
//! - `bench <suite.json>` and `bench report`: the measurement harness
//!   ([`bench`](mod@bench))
//!
//! Exit codes are the xtask's contract: `0` success; `2` the caller must
//! change something before re-running, since unchanged it fails the same way
//! (a usage error, a checkout whose path isn't UTF-8, flags that don't
//! combine, a wrong or failed `fgro` build, a crossed budget, a bench's
//! input, which `gro_bench::error::BenchError::is_input_error` lists, and a
//! vendored crate
//! that isn't its published crate plus its patch, or that `vendor/README.md`
//! doesn't describe, a web-platform-tests pin that isn't one or names what
//! its commit lacks, a checkout or environment `check-reproducible` can't
//! hold to its claim, a builder path in the text the binary carries, and
//! a kept fault that no longer applies, or whose test doesn't pass on the
//! clean tree);
//! `1` anything else
//! (an artifact or linked checkout changing mid-run, a failed read or write,
//! a failed fetch, two builds that differ, a kept fault that doesn't build
//! or that its test didn't catch). A program a step ran exits with
//! its own code. Each failure ([`error::XtaskError`], whose `exit_code` is the full mapping)
//! prints once, to stderr; `--help` prints to stdout and exits `0`. A failed
//! bench run records nothing.

mod bench;
mod builder_paths;
mod check;
mod cmd;
mod error;
mod faults;
#[cfg(test)]
mod lints;
mod owned_dir;
mod reproducible;
mod snapshot;
mod v8_archive;
mod vendor;
mod wpt;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use argh::{EarlyExit, FromArgs};

use cmd::Profile;
use error::XtaskError;
use snapshot::Measurement;

/// The workspace root, two levels above this crate's manifest, canonicalized
/// like the history path, so a root reached through a symlink still contains
/// the history and the dirty check excludes it.
fn root() -> PathBuf {
    // `cargo run` sets it at runtime; the compile-time path goes stale when the checkout moves
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    let root = manifest
        .ancestors()
        .nth(2)
        .unwrap_or(&manifest)
        .to_path_buf();
    root.canonicalize().unwrap_or(root)
}

/// Refuses a `root` that isn't UTF-8, naming it: cargo, which the xtask
/// runs from the root, refuses such a workspace itself, and the paths the
/// xtask hands a program as text from the root or from `cargo metadata`'s
/// JSON (`make-snapshot`'s arguments, the `GRO_SNAPSHOT_DIR` that `gro_cli`
/// reads with `env!`) are then the path itself.
fn utf8_root(root: PathBuf) -> Result<PathBuf, String> {
    if root.to_str().is_some() {
        Ok(root)
    } else {
        Err(format!(
            "[xtask] the checkout's path is not valid UTF-8, which cargo and the snapshot \
             build need: {}",
            root.display()
        ))
    }
}

/// The caller must change the suite (or a program it names) before re-running.
const EXIT_INPUT: u8 = 2;

/// dev automation for the gro repo
#[derive(FromArgs)]
struct Xtask {
    #[argh(subcommand)]
    command: Subcommand,
}

#[derive(FromArgs)]
#[argh(subcommand)]
enum Subcommand {
    Check(Check),
    CheckRust(CheckRust),
    CheckJs(CheckJs),
    CheckReproducible(CheckReproducible),
    FetchV8(FetchV8),
    FetchWpt(FetchWpt),
    VendorPatch(VendorPatch),
    Build(Build),
    Bench(Bench),
    Faults(Faults),
}

/// plant each kept fault of the escape suite in turn, run the test it
/// names, and fail unless that test fails
#[derive(FromArgs)]
#[argh(subcommand, name = "faults")]
struct Faults {
    /// faults to plant, by name, by the promise they break, or by the file
    /// they edit or their test is in, from the root (default: all)
    #[argh(positional)]
    names: Vec<String>,
}

/// scan for builder paths, fetch V8, run the Rust gates, and build and verify
/// the snapshot fgro, the steps of `check` that need no Node
#[derive(FromArgs)]
#[argh(subcommand, name = "check-rust")]
struct CheckRust {}

/// typecheck and format-check the JS/TS under crates/, the step of `check`
/// that needs Node and no Rust build, the format check on the checkout's
/// built ./dist/src/gro.js
#[derive(FromArgs)]
#[argh(subcommand, name = "check-js")]
struct CheckJs {}

/// build the release fgro again from a clone of the checkout's commit at
/// another path, and fail unless the two builds are identical
#[derive(FromArgs)]
#[argh(subcommand, name = "check-reproducible")]
struct CheckReproducible {
    /// where the clone goes and builds (default:
    /// `$XDG_CACHE_HOME/gro/reproducible`), outside the checkout
    #[argh(option)]
    dir: Option<PathBuf>,
}

/// download the pinned V8 archive if it's missing, and verify its SHA-256
#[derive(FromArgs)]
#[argh(subcommand, name = "fetch-v8")]
struct FetchV8 {}

/// put the pinned web-platform-tests files in target/wpt/, from a clone of
/// web-platform-tests that holds the pinned commit or else from upstream
#[derive(FromArgs)]
#[argh(subcommand, name = "fetch-wpt")]
struct FetchWpt {
    /// the clone to read first (default: ../wpt)
    #[argh(option)]
    from: Option<PathBuf>,
}

/// regenerate a vendored crate's patch, vendor/NAME.patch: its tree's diff
/// against its published crate
#[derive(FromArgs)]
#[argh(subcommand, name = "vendor-patch")]
struct VendorPatch {
    /// the vendored crate, a directory under vendor/
    #[argh(positional)]
    name: String,
}

/// build fgro with an embedded startup snapshot, in two stages
#[derive(FromArgs)]
#[argh(subcommand, name = "build")]
struct Build {
    /// build the release profile
    #[argh(switch)]
    release: bool,
    /// build the profiling profile: release with symbols and line tables,
    /// for perf by hand (not with --release or --verify)
    #[argh(switch)]
    profiling: bool,
    /// run the integration tests, built with the snapshot and the
    /// dev-dependencies' testing features, and check that the result runs
    /// with its build tree hidden
    #[argh(switch)]
    verify: bool,
}

impl Build {
    /// The profile the flags name, refusing those that don't combine:
    /// `--release` and `--profiling` each name one, and `--verify` checks
    /// the debug or the release build ([`snapshot::verify`]).
    fn profile(&self) -> Result<Profile, XtaskError> {
        match (self.release, self.profiling) {
            (true, true) => Err(XtaskError::build_usage(
                "--release and --profiling each name the profile to build: give one",
            )),
            (false, true) if self.verify => Err(XtaskError::build_usage(
                "--verify checks the debug or the release build, not --profiling's, which keeps \
                 its symbols for a profiler and ships nowhere: build --profiling without \
                 --verify",
            )),
            (false, true) => Ok(Profile::Profiling),
            (true, false) => Ok(Profile::Release),
            (false, false) => Ok(Profile::Debug),
        }
    }
}

/// run the Rust gates, check the JS/TS under crates/, then run `gro check` on
/// the checkout's own Node gro, ./dist/src/gro.js
#[derive(FromArgs)]
#[argh(subcommand, name = "check")]
struct Check {}

/// run a measurement suite and append its record to the history, or, given
/// `report`, report on the history
#[derive(FromArgs)]
#[argh(subcommand, name = "bench")]
struct Bench {
    /// the suite file (JSON), or `report` to report on the history (a suite
    /// file named `report` is `./report`)
    #[argh(positional)]
    suite: PathBuf,
    /// the history file to append to or report on (default:
    /// `crates/gro_bench/history.jsonl`)
    #[argh(option)]
    history: Option<PathBuf>,
    /// attest that the machine was quieted by hand, per the machine protocol
    #[argh(switch)]
    attest_quiet: bool,
    /// time fgro's phases: run a build with the `phases` feature in place of
    /// each fgro runtime and record each sample's phase durations
    #[argh(switch)]
    phases: bool,
    /// run each sample under `perf stat`, recording user-space instructions
    /// and cycles
    #[argh(switch)]
    counters: bool,
    /// with --counters, build fgro at this git revision too, run each fgro
    /// row against it interleaved, and print the instruction moves, recording
    /// nothing
    #[argh(option)]
    base: Option<String>,
    /// where --base clones and builds (default: `$XDG_CACHE_HOME/gro/bench_base`)
    #[argh(option)]
    base_dir: Option<PathBuf>,
    /// the timed samples per row, in place of the suite's (even)
    #[argh(option)]
    samples: Option<u32>,
}

/// The `bench` positional that reports on the history instead of running a
/// suite.
const REPORT: &str = "report";

/// Parses the process's arguments. Unlike `argh::from_env`, a usage error
/// exits `2` (the caller must change the command line), and `--help` prints to
/// stdout and exits `0`.
fn parse_args(args: &[String]) -> Result<Xtask, ExitCode> {
    let Some((command, args)) = args.split_first() else {
        eprintln!("[xtask] no program name, argv is empty");
        return Err(ExitCode::from(EXIT_INPUT));
    };
    // the program's file name, as `argh::from_env` names it
    let command = Path::new(command)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(command);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    Xtask::from_args(&[command], &args).map_err(|EarlyExit { output, status }| {
        if status.is_ok() {
            println!("{output}");
            ExitCode::SUCCESS
        } else {
            eprintln!("{output}\nRun {command} --help for more information.");
            ExitCode::from(EXIT_INPUT)
        }
    })
}

fn main() -> ExitCode {
    let args: Result<Vec<String>, _> = std::env::args_os().map(OsString::into_string).collect();
    let args = match args {
        Ok(args) => args,
        Err(arg) => {
            eprintln!(
                "[xtask] invalid utf8 in an argument: {}",
                arg.to_string_lossy()
            );
            return ExitCode::from(EXIT_INPUT);
        }
    };
    let xtask = match parse_args(&args) {
        Ok(xtask) => xtask,
        Err(code) => return code,
    };
    let root = match utf8_root(root()) {
        Ok(root) => root,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_INPUT);
        }
    };
    let result = match xtask.command {
        Subcommand::Check(Check {}) => check::check(&root),
        Subcommand::CheckRust(CheckRust {}) => check::check_rust(&root),
        Subcommand::CheckJs(CheckJs {}) => check::check_crates_js(&root),
        Subcommand::CheckReproducible(CheckReproducible { dir }) => {
            let env: Vec<_> = std::env::vars_os().collect();
            reproducible::check_reproducible(&root, dir, &env)
        }
        Subcommand::FetchV8(FetchV8 {}) => check::fetch_v8(&root),
        Subcommand::FetchWpt(FetchWpt { from }) => wpt::ensure(&root, from.as_deref()),
        Subcommand::VendorPatch(VendorPatch { name }) => vendor::write_patch(&root, &name),
        Subcommand::Build(build) => build.profile().and_then(|profile| {
            check::fetch_v8(&root)?;
            let target = cmd::cargo_target_dir(&root)?;
            let built = snapshot::build(&root, &target, profile, Measurement::None, &[])?;
            if build.verify {
                snapshot::verify(&root, profile == Profile::Release, &built)?;
            }
            Ok(())
        }),
        Subcommand::Bench(bench_args) => bench::bench(&root, bench_args),
        Subcommand::Faults(Faults { names }) => faults::faults(&root, &names),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error.print();
            ExitCode::from(error.exit_code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_is_canonical() {
        let root = root();
        assert_eq!(root, root.canonicalize().unwrap());
        assert!(root.join("Cargo.toml").is_file());
    }

    /// A root that isn't UTF-8 is refused naming it, before any path
    /// derived from it reaches a program as text.
    #[test]
    fn a_root_that_isnt_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt as _;
        let root = PathBuf::from(std::ffi::OsStr::from_bytes(b"/home/a\xffb/gro"));
        assert_eq!(
            utf8_root(root),
            Err(
                "[xtask] the checkout's path is not valid UTF-8, which cargo and the snapshot \
                 build need: /home/a\u{fffd}b/gro"
                    .to_owned()
            )
        );
        let root = PathBuf::from("/home/\u{e9}/gro");
        assert_eq!(utf8_root(root.clone()), Ok(root));
    }

    #[test]
    fn usage_errors_exit_2_and_help_exits_0() {
        let args = |args: &[&str]| -> Vec<String> {
            let mut all = vec!["xtask".to_owned()];
            all.extend(args.iter().map(|arg| (*arg).to_owned()));
            all
        };
        assert!(parse_args(&args(&["bench", "suite.json"])).is_ok());
        assert!(parse_args(&args(&["bench", "report"])).is_ok());
        assert!(
            parse_args(&args(&[
                "bench",
                "s.json",
                "--counters",
                "--base",
                "HEAD",
                "--samples",
                "20"
            ]))
            .is_ok()
        );
        assert!(parse_args(&args(&["bench", "s.json", "--phases"])).is_ok());
        assert!(parse_args(&args(&["build", "--release", "--verify"])).is_ok());
        assert!(parse_args(&args(&["build", "--profiling"])).is_ok());
        assert!(parse_args(&args(&["fetch-v8"])).is_ok());
        assert!(parse_args(&args(&["fetch-wpt"])).is_ok());
        assert!(parse_args(&args(&["fetch-wpt", "--from", "d"])).is_ok());
        assert!(parse_args(&args(&["check-js"])).is_ok());
        assert!(parse_args(&args(&["check-rust"])).is_ok());
        assert!(parse_args(&args(&["check-reproducible"])).is_ok());
        assert!(parse_args(&args(&["check-reproducible", "--dir", "d"])).is_ok());
        assert!(parse_args(&args(&["faults"])).is_ok());
        assert!(parse_args(&args(&["faults", "P3", "P9_git_home_unlisted"])).is_ok());
        for bad in [
            &["nope"][..],
            &["bench"],
            &["bench", "s.json", "--nope"],
            &[],
        ] {
            let code = parse_args(&args(bad)).err().expect("a usage error");
            assert_eq!(code, ExitCode::from(EXIT_INPUT), "{bad:?}");
        }
        let code = parse_args(&args(&["--help"]))
            .err()
            .expect("help exits early");
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(parse_args(&[]).is_err());
    }

    /// The build's flags name one profile, `--verify` only the debug or
    /// the release one, and a refusal exits 2 before anything builds.
    #[test]
    fn the_build_s_flags_name_one_profile() {
        let profile = |args: &[&str]| {
            let mut all = vec!["build"];
            all.extend(args);
            let Subcommand::Build(build) = Xtask::from_args(&["xtask"], &all).unwrap().command
            else {
                panic!("{all:?} isn't the build");
            };
            build.profile()
        };
        for (args, expected) in [
            (&[][..], Profile::Debug),
            (&["--verify"], Profile::Debug),
            (&["--release"], Profile::Release),
            (&["--release", "--verify"], Profile::Release),
            (&["--profiling"], Profile::Profiling),
        ] {
            assert_eq!(profile(args).unwrap(), expected, "{args:?}");
        }
        for (args, refusal) in [
            (
                &["--release", "--profiling"][..],
                "build: --release and --profiling each name the profile to build: give one",
            ),
            (
                &["--release", "--profiling", "--verify"],
                "build: --release and --profiling each name the profile to build: give one",
            ),
            (
                &["--profiling", "--verify"],
                "build: --verify checks the debug or the release build, not --profiling's, \
                 which keeps its symbols for a profiler and ships nowhere: build --profiling \
                 without --verify",
            ),
        ] {
            let error = profile(args).unwrap_err();
            assert_eq!(error.to_string(), refusal, "{args:?}");
            assert_eq!(error.exit_code(), EXIT_INPUT, "{args:?}");
        }
    }
}
