//! Running the programs a step names: the result a step returns, and the
//! helpers every step prints and spawns with.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gro_bench::git::git_command;

use crate::error::XtaskError;

/// A step's result: a failure is what `cargo xtask` prints and exits with.
pub type StepResult = Result<(), XtaskError>;

/// A cargo profile the xtask builds `fgro` with: the directory it builds
/// into, beneath cargo's target directory ([`cargo_target_dir`]), and the
/// flags that name it to cargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Cargo's `dev`, the tests' and `check`'s.
    Debug,
    /// The one that ships.
    Release,
    /// The workspace's `profiling`: `release` with symbols and line tables,
    /// for profiling by hand, building into a directory of its own.
    Profiling,
}

impl Profile {
    /// Its directory beneath cargo's target directory.
    pub const fn dir(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
            Self::Profiling => "profiling",
        }
    }

    /// The flags naming it to `cargo build`.
    pub const fn cargo_args(self) -> &'static [&'static str] {
        match self {
            Self::Debug => &[],
            Self::Release => &["--release"],
            Self::Profiling => &["--profile", "profiling"],
        }
    }
}

/// Cargo's target directory, where final artifacts land
/// (`<target>/<profile>/fgro`), as `cargo metadata` in `root` reports it, so
/// `CARGO_TARGET_DIR` or `build.target-dir` is honored. The V8 archive's path
/// doesn't depend on it: `.cargo/config.toml` names it relative to the
/// checkout.
pub fn cargo_target_dir(root: &Path) -> Result<PathBuf, XtaskError> {
    let output = Command::new("cargo")
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
        .map_err(|source| XtaskError::Spawn {
            display: "cargo metadata".to_owned(),
            source,
        })?;
    output
        .status
        .success()
        .then(|| serde_json::from_slice::<serde_json::Value>(&output.stdout).ok())
        .flatten()
        .and_then(|metadata| metadata["target_directory"].as_str().map(PathBuf::from))
        .ok_or_else(|| {
            XtaskError::Failed(format!(
                "cargo metadata reported no target_directory ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        })
}

/// Runs `program` (found on `PATH`) from `root`.
pub fn run(root: &Path, env: &[(&str, &str)], program: &str, args: &[&str]) -> StepResult {
    run_program(root, env, Path::new(program), program, args)
}

/// Runs `git` from `root` as [`run`] does, by [`git_command`].
pub fn run_git(root: &Path, args: &[&str]) -> StepResult {
    let mut command = git_command();
    command.args(args).current_dir(root);
    run_command(&mut command, "git", &[], args)
}

/// Runs `program` from `root`, printing the command (with `display` as the
/// program's name) first, failing with [`XtaskError::StepFailed`] when it
/// exits unsuccessfully.
pub fn run_program(
    root: &Path,
    env: &[(&str, &str)],
    program: &Path,
    display: &str,
    args: &[&str],
) -> StepResult {
    run_program_to(root, env, program, display, args, Stdio::inherit())
}

/// [`run_program`] with the program's stdout sent to `stdout`; its stderr,
/// where failures print, is always inherited.
pub fn run_program_to(
    root: &Path,
    env: &[(&str, &str)],
    program: &Path,
    display: &str,
    args: &[&str],
    stdout: Stdio,
) -> StepResult {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env.iter().copied())
        .current_dir(root)
        .stdout(stdout);
    run_command(&mut command, display, env, args)
}

/// Prints `command` as `display`, after the `env` it sets, with its `args`,
/// then runs it, failing with [`XtaskError::StepFailed`] when it exits
/// unsuccessfully.
fn run_command(
    command: &mut Command,
    display: &str,
    env: &[(&str, &str)],
    args: &[&str],
) -> StepResult {
    print!("\n[xtask] ");
    for (key, value) in env {
        print!("{key}='{value}' ");
    }
    println!("{display} {}", args.join(" "));
    let status = command.status().map_err(|source| XtaskError::Spawn {
        display: display.to_owned(),
        source,
    })?;
    if status.success() {
        return Ok(());
    }
    Err(XtaskError::StepFailed {
        display: display.to_owned(),
        status,
    })
}

/// `path` relative to `root`, for printing and for commands run from `root`.
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_reports_the_target_directory() {
        let target = cargo_target_dir(&crate::root()).unwrap();
        assert!(target.is_absolute(), "{target:?}");
    }
}
