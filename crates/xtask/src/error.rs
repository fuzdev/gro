//! The xtask's errors, each printed once, by `main`, with the exit code it
//! maps to ([`XtaskError::exit_code`]).

use std::error::Error as _;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use gro_bench::error::BenchError;

use crate::EXIT_INPUT;
use crate::v8_archive::ArchiveError;

/// Why a step failed.
#[derive(Debug, thiserror::Error)]
pub enum XtaskError {
    /// A bench run failed, by the harness's taxonomy.
    #[error("bench failed: {0}")]
    Bench(BenchError),
    /// `build --verify`'s check of the baseline suite's `fgro` budgets
    /// failed, by the harness's taxonomy.
    #[error("budget check failed: {0}")]
    Budget(BenchError),
    /// The V8 archive isn't ready.
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    /// A program a step ran exited unsuccessfully; its own output says why.
    #[error("{display} failed ({status})")]
    StepFailed { display: String, status: ExitStatus },
    /// A program a step runs couldn't start.
    #[error("failed to run {display}: {source}")]
    Spawn {
        display: String,
        #[source]
        source: io::Error,
    },
    /// A filesystem call failed: `action` names it, as the verb and words
    /// that come before `path` in the message.
    #[error("failed to {action} {path}: {source}")]
    Io {
        /// What was being done to `path` (`read`, `remove the earlier clone`).
        action: &'static str,
        /// The path it was done to.
        path: PathBuf,
        /// The failure.
        #[source]
        source: io::Error,
    },
    /// A build the bench needs before it runs failed, so the run can't go
    /// ahead until it's fixed.
    #[error(transparent)]
    BuildFailed(Box<Self>),
    /// Anything else the caller must change before re-running: unchanged, it
    /// fails the same way. Prefixed by the stage that refused it.
    #[error("{}{message}", .stage.prefix())]
    Input {
        /// Where it was refused.
        stage: InputStage,
        /// What must change.
        message: String,
    },
    /// Anything else, such as two builds that differ.
    #[error("{0}")]
    Failed(String),
}

/// Where an [`XtaskError::Input`] was refused, which its message's prefix
/// names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputStage {
    /// The build's command line: flags that don't combine (`build: `).
    BuildUsage,
    /// The bench's command line: flags that don't combine, or a flag's
    /// value (`bench: `).
    BenchUsage,
    /// A bench run, past its command line (`bench failed: `).
    BenchRun,
    /// `bench report` (`bench report: `).
    BenchReport,
    /// The vendored crates: a tree that isn't its crate plus its patch, or
    /// an index that doesn't describe it (`vendor: `).
    Vendor,
    /// `check-reproducible`: a checkout or an environment the check can't
    /// hold to its claim (`check-reproducible: `).
    Reproducible,
    /// The text the binary carries, holding a root the release refuses
    /// (`builder paths: `).
    BuilderPaths,
    /// The checkout's own Node gro, which `check` and `check-js` run Gro
    /// on: missing, stale, or deferring to another Gro (`node gro: `).
    NodeGro,
    /// The escape suite's kept faults: one that no longer applies, a
    /// test that doesn't pass clean, a name no fault has, or a copy another
    /// run holds (`faults: `).
    Faults,
    /// The web-platform-tests' pin: one that isn't a pin, or that names what
    /// its commit lacks (`wpt: `).
    Wpt,
}

impl InputStage {
    /// The prefix a message refused here takes.
    const fn prefix(self) -> &'static str {
        match self {
            Self::BuildUsage => "build: ",
            Self::BenchUsage => "bench: ",
            Self::BenchRun => "bench failed: ",
            Self::BenchReport => "bench report: ",
            Self::Vendor => "vendor: ",
            Self::Reproducible => "check-reproducible: ",
            Self::BuilderPaths => "builder paths: ",
            Self::NodeGro => "node gro: ",
            Self::Faults => "faults: ",
            Self::Wpt => "wpt: ",
        }
    }
}

impl XtaskError {
    /// A failure to `action` `path`.
    pub fn io(action: &'static str, path: &Path, source: io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_owned(),
            source,
        }
    }

    /// A build command line refused with `message`.
    pub fn build_usage(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::BuildUsage,
            message: message.into(),
        }
    }

    /// A bench command line refused with `message`.
    pub fn bench_usage(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::BenchUsage,
            message: message.into(),
        }
    }

    /// A bench run's input refused with `message`.
    pub fn bench_input(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::BenchRun,
            message: message.into(),
        }
    }

    /// A vendored crate, or its entry in `vendor/README.md`, refused with
    /// `message`.
    pub fn vendor_input(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::Vendor,
            message: message.into(),
        }
    }

    /// `check-reproducible`'s checkout or environment refused with
    /// `message`.
    pub fn reproducible_input(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::Reproducible,
            message: message.into(),
        }
    }

    /// The text the binary carries, refused with `message` for the builder
    /// paths it holds.
    pub fn builder_paths(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::BuilderPaths,
            message: message.into(),
        }
    }

    /// The kept faults, or the tests they name, refused with `message`.
    pub fn faults_input(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::Faults,
            message: message.into(),
        }
    }

    /// `bench report`'s input refused with `message`.
    pub fn report_input(message: impl Into<String>) -> Self {
        Self::Input {
            stage: InputStage::BenchReport,
            message: message.into(),
        }
    }

    /// The exit code the xtask returns: a failed step's own code (1 when a
    /// signal ended it), `2` ([`EXIT_INPUT`]) when the caller must change
    /// something first, else 1.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::BuildFailed(_) | Self::Input { .. } => EXIT_INPUT,
            Self::Bench(error) | Self::Budget(error) if error.is_input_error() => EXIT_INPUT,
            Self::StepFailed { status, .. } => status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .filter(|code| *code != 0)
                .unwrap_or(1),
            Self::Bench(_)
            | Self::Budget(_)
            | Self::Archive(_)
            | Self::Spawn { .. }
            | Self::Io { .. }
            | Self::Failed(_) => 1,
        }
    }

    /// A failure of a build the bench runs first: a compile or a step that
    /// exits unsuccessfully is the run's input to fix (exit `2`), while a
    /// failure to read, write, or spawn keeps its own code.
    pub fn in_bench_build(self) -> Self {
        match self {
            Self::StepFailed { .. } => Self::BuildFailed(Box::new(self)),
            other => other,
        }
    }

    /// Prints the error to stderr, each cause of a bench or budget failure on a
    /// line of its own.
    pub fn print(&self) {
        eprintln!("[xtask] {self}");
        if let Self::Bench(error) | Self::Budget(error) = self {
            let mut source = error.source();
            while let Some(cause) = source {
                eprintln!("  caused by: {cause}");
                source = cause.source();
            }
        }
    }
}

impl From<BenchError> for XtaskError {
    fn from(error: BenchError) -> Self {
        Self::Bench(error)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;

    use super::*;

    #[test]
    fn steps_exit_with_their_code_and_bench_builds_as_input() {
        let failed = |raw| XtaskError::StepFailed {
            display: "cargo".to_owned(),
            status: ExitStatus::from_raw(raw),
        };
        // an exit code is the high byte of a raw wait status
        assert_eq!(failed(101 << 8).exit_code(), 101);
        // killed by a signal
        assert_eq!(failed(9).exit_code(), 1);
        assert_eq!(failed(101 << 8).in_bench_build().exit_code(), EXIT_INPUT);
        assert_eq!(
            failed(101 << 8).in_bench_build().to_string(),
            "cargo failed (exit status: 101)"
        );
        let io_failure = XtaskError::io("write", Path::new("x"), io::Error::other("test"));
        assert_eq!(io_failure.to_string(), "failed to write x: test");
        assert_eq!(
            io_failure.source().map(ToString::to_string).as_deref(),
            Some("test")
        );
        assert_eq!(io_failure.in_bench_build().exit_code(), 1);
        let spawn = XtaskError::Spawn {
            display: "cargo metadata".to_owned(),
            source: io::Error::other("test"),
        };
        assert_eq!(spawn.in_bench_build().exit_code(), 1);
        assert_eq!(XtaskError::bench_usage("x").to_string(), "bench: x");
        assert_eq!(XtaskError::bench_input("x").to_string(), "bench failed: x");
        assert_eq!(XtaskError::report_input("x").to_string(), "bench report: x");
        assert_eq!(XtaskError::bench_input("x").exit_code(), EXIT_INPUT);
    }
}
