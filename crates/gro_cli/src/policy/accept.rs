//! `gro policy accept` and `gro policy revoke`: this machine's acceptance
//! of the directories outside a project that its boxed runs read whole
//! (`gro_runtime::confine::acceptance`), and `gro policy`'s section
//! listing them.
//!
//! `accept` takes the project at the working directory, as `gro policy`
//! does, finds the roots outside it its boxed runs read, as a run's box
//! plans them, and accepts each not yet accepted in this machine's
//! acceptance store (`gro_runtime::accepted`), printing each on stdout, or
//! one line saying there's nothing to accept. `revoke` drops the store's
//! entry for the project at the working directory, a `package.json` there
//! or not. Each runs natively, no JS and no V8, in no box, and asks for no
//! terminal: whoever runs it speaks for the machine's owner.
//!
//! Exit codes: `0` for what was accepted or revoked, and for nothing to
//! do; `2` for no store (neither `XDG_STATE_HOME` nor `HOME` an absolute
//! path) and a store refused as it's read, and for `accept`, no project
//! there, a box the project's `node_modules` refuses, a store that lies in
//! the project or in a root its runs read, a root that holds the home
//! directory or whose path isn't UTF-8, and a filesystem that makes no file
//! handle; `1` for what fails to read or write.
//!
//! Kind: the store's writer, so it decides what the acceptance check, a
//! boundary, lets through; it holds nothing itself. It can't tell an agent
//! from a person, so a harness that drives an agent can deny it the
//! command, a guardrail, which an agent with a shell can step around by
//! writing the store.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use gro_runtime::BINARY_NAME;
use gro_runtime::accepted::{read_store, real_store_dir, store_dir};
use gro_runtime::confine::acceptance::{
    AcceptError, OutsideRoot, OutsideRootsError, accept_roots, holding_home, project_outside_roots,
    revoke_project,
};
use thiserror::Error;

use super::{ProjectUse, project_at_working_dir};
use crate::acceptance::{root_line, store_in_root_message};
use crate::cli::POLICY;
use crate::error::CliError;
use crate::print::{escape_controls, stdout_line};
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// Why `gro policy accept` or `revoke` can't.
#[derive(Debug, Error)]
pub enum AcceptCliError {
    /// Neither `XDG_STATE_HOME` nor `HOME` is an absolute path.
    #[error(
        "{BINARY_NAME} {POLICY} {command} works on this machine's acceptance store, and there's \
         none: neither XDG_STATE_HOME nor HOME is an absolute path"
    )]
    NoStore {
        /// `accept` or `revoke`.
        command: &'static str,
    },
    /// The store lies in the project or in a root its runs read.
    #[error("{}", store_in_root_message(store, root))]
    StoreInRoot {
        /// The store's directory, its real path.
        store: PathBuf,
        /// The root it lies in.
        root: PathBuf,
    },
    /// The roots outside the project can't be found.
    #[error("{}", escape_controls(&.0.to_string()))]
    Roots(OutsideRootsError),
    /// The roots can't be accepted.
    #[error("{}", accept_error_message(error, root))]
    Accept {
        /// Why.
        error: AcceptError,
        /// The project's root.
        root: PathBuf,
    },
    /// The store can't be read or written.
    #[error("{}", escape_controls(&.0.to_string()))]
    Store(gro_runtime::accepted::StoreError),
}

impl AcceptCliError {
    /// The exit code: [`EXIT_USAGE`] for what the caller changes, else
    /// [`EXIT_FAILURE`], a failure to read or write.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::NoStore { .. }
            | Self::StoreInRoot { .. }
            | Self::Roots(OutsideRootsError::Plan(_)) => EXIT_USAGE,
            Self::Accept { error, .. } if error.is_refusal() => EXIT_USAGE,
            Self::Store(error) if error.is_refusal() => EXIT_USAGE,
            Self::Roots(_) | Self::Accept { .. } | Self::Store(_) => EXIT_FAILURE,
        }
    }
}

/// [`AcceptCliError::Accept`]'s message, for the project at `project`.
fn accept_error_message(error: &AcceptError, project: &Path) -> String {
    match error {
        AcceptError::HoldsHome { root, home } => format!(
            "{BINARY_NAME} {POLICY} accept never accepts a directory holding the home directory, \
             {}, and the project's boxed runs would read one:\n{}",
            escape_controls(&home.to_string_lossy()),
            root_line(root, project)
        ),
        AcceptError::NotUtf8 { root } => format!(
            "{BINARY_NAME} {POLICY} accept can't keep a path that isn't UTF-8 in this machine's \
             acceptance store, and the project's boxed runs would read one:\n{}",
            root_line(root, project)
        ),
        AcceptError::Key { root, error } => format!(
            "this machine accepts directories for a project by its directory's file handle, which \
             can't be read for {}: {}",
            escape_controls(&root.to_string_lossy()),
            escape_controls(&error.to_string())
        ),
        AcceptError::Store(error) => escape_controls(&error.to_string()).into_owned(),
    }
}

/// The store's directory as `HOME` and `XDG_STATE_HOME` name it, with
/// `HOME`, for `command`.
fn store(command: &'static str) -> Result<(PathBuf, Option<std::ffi::OsString>), AcceptCliError> {
    let home = std::env::var_os("HOME");
    let dir = store_dir(
        home.as_deref(),
        std::env::var_os("XDG_STATE_HOME").as_deref(),
    )
    .ok_or(AcceptCliError::NoStore { command })?;
    Ok((dir, home))
}

/// `gro policy accept` in the working directory, printing to stdout.
///
/// # Errors
///
/// Returns why it can't, as the [module doc](self) says.
pub fn accept_policy() -> Result<(), CliError> {
    let (root, _) = project_at_working_dir(ProjectUse::Accept)?;
    let roots = project_outside_roots(&root).map_err(AcceptCliError::Roots)?;
    let shown = escape_controls(&root.to_string_lossy()).into_owned();
    if roots.is_empty() {
        return stdout_line(format_args!(
            "nothing to accept: no boxed run of the project at {shown} reads a directory outside it"
        ))
        .map_err(CliError::Stdout);
    }
    // a root holding the home directory is named before the default store
    // beneath it, which no move of the store would let it accept
    if let Some((held, home)) = holding_home(&roots, std::env::var_os("HOME").as_deref()) {
        return Err(AcceptCliError::Accept {
            error: AcceptError::HoldsHome {
                root: held.clone(),
                home,
            },
            root,
        }
        .into());
    }
    let (dir, home) = store("accept")?;
    let real = real_store_dir(&dir);
    if let Some(holder) = std::iter::once(root.as_path())
        .chain(roots.iter().map(|outside| outside.real.as_path()))
        .find(|holder| real.starts_with(holder))
    {
        return Err(AcceptCliError::StoreInRoot {
            store: real,
            root: holder.to_owned(),
        }
        .into());
    }
    let accepted = accept_roots(&root, roots, home.as_deref(), &dir).map_err(|error| {
        AcceptCliError::Accept {
            error,
            root: root.clone(),
        }
    })?;
    if accepted.is_empty() {
        return stdout_line(format_args!(
            "nothing to accept: this machine already accepts every directory outside the project \
             at {shown} that its boxed runs read"
        ))
        .map_err(CliError::Stdout);
    }
    let mut out = format!("accepted on this machine for the project at {shown}:\n");
    for outside in &accepted {
        let _ = writeln!(out, "{}", root_line(outside, &root));
    }
    let _ = write!(
        out,
        "every boxed run in this project now reads each whole, .env* and .git included; \
         `{BINARY_NAME} {POLICY} revoke` takes them back"
    );
    stdout_line(out).map_err(CliError::Stdout)
}

/// `gro policy revoke` in the working directory, printing to stdout.
///
/// # Errors
///
/// Returns why it can't, as the [module doc](self) says.
pub fn revoke_policy() -> Result<(), CliError> {
    // a real path, as a command of Gro's takes it
    let root = std::env::current_dir().map_err(CliError::Cwd)?;
    let (dir, _) = store("revoke")?;
    let revoked = revoke_project(&root, &dir).map_err(AcceptCliError::Store)?;
    let shown = escape_controls(&root.to_string_lossy()).into_owned();
    let line = if revoked {
        format!("revoked every directory this machine accepted for the project at {shown}")
    } else {
        format!("nothing to revoke: this machine accepts no directory for the project at {shown}")
    };
    stdout_line(line).map_err(CliError::Stdout)
}

/// The first line of `gro policy`'s section on the directories outside the
/// project.
const OUTSIDE_HEADER: &str = "directories outside the project that boxed runs read whole, .env* \
                              and .git included, each needing this machine's acceptance:\n";

/// `gro policy`'s section on the directories outside the project at `root`
/// that its boxed runs read whole, each with whether this machine accepts
/// it, and why none can be where the store or the project's key can't be
/// read; empty where there are none; and where a boxed run of the project
/// is refused for its `node_modules` link, one line saying so, so the
/// listing goes on.
///
/// # Errors
///
/// Returns why the project can't be read.
pub fn outside_section(root: &Path) -> Result<String, CliError> {
    let roots = match project_outside_roots(root) {
        Ok(roots) => roots,
        // what a boxed run of the project refuses, the listing names, and
        // lists on
        Err(OutsideRootsError::Plan(refusal)) => {
            return Ok(format!(
                "{OUTSIDE_HEADER}  (none: the kernel box refuses the project as it is: {})\n",
                escape_controls(&refusal.to_string())
            ));
        }
        Err(error) => return Err(AcceptCliError::Roots(error).into()),
    };
    if roots.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from(OUTSIDE_HEADER);
    let accepted = accepted_of(root, &roots);
    for (outside, accepted) in roots.iter().zip(&accepted.flags) {
        let status = if *accepted {
            "accepted on this machine"
        } else {
            "not accepted, so a boxed run is refused"
        };
        let _ = writeln!(out, "{}: {status}", root_line(outside, root));
    }
    if let Some(why) = accepted.why_none {
        let _ = writeln!(
            out,
            "  (none can be accepted here: {})",
            escape_controls(&why)
        );
    }
    Ok(out)
}

/// Which of the roots this machine accepts, and why none can be when
/// that's so.
struct AcceptedRoots {
    /// Whether each is accepted, in the roots' order.
    flags: Vec<bool>,
    /// Why none can be: no store, a store refused, no key.
    why_none: Option<String>,
}

/// Which of `roots`, outside the project at `root`, this machine accepts.
fn accepted_of(root: &Path, roots: &[OutsideRoot]) -> AcceptedRoots {
    let none = |why: String| AcceptedRoots {
        flags: vec![false; roots.len()],
        why_none: Some(why),
    };
    let Ok((dir, _)) = store("accept") else {
        return none(
            "there's no acceptance store, since neither XDG_STATE_HOME nor HOME is an absolute path"
                .to_owned(),
        );
    };
    let key = match gro_runtime::accepted::project_key(root) {
        Ok(key) => key,
        Err(error) => return none(format!("the project's file handle: {error}")),
    };
    match read_store(&dir) {
        Ok(store) => AcceptedRoots {
            flags: roots
                .iter()
                .map(|outside| store.accepts_read(&key, &outside.real))
                .collect(),
            why_none: None,
        },
        Err(error) => none(error.to_string()),
    }
}
