//! A directory a command takes as its own, to replace what it holds: one
//! it made, marked by a file of the command's own name, or one holding
//! nothing to lose. `check-reproducible` takes its clone's directory this
//! way and `bench --base` its base dir, each by its own [`Owner`], so
//! neither takes the other's, and a path given by mistake (a checkout, a
//! home) is refused before anything in it is written, checked out, or
//! removed. A guardrail against a mistyped path, not a boundary: whoever
//! can write the directory can write its marker.

use std::fs;
use std::io;
use std::path::Path;

use gro_bench::lock::LOCK_FILE;

use crate::cmd::StepResult;
use crate::error::XtaskError;

/// A command that takes directories as its own: the marker it writes in
/// each, and how it words a refusal.
pub struct Owner {
    /// The file that marks a directory as the command's.
    pub marker: &'static str,
    /// What the marker holds, for whoever finds it.
    pub marker_text: &'static str,
    /// The refusal of a directory holding the entries named, sorted, and no
    /// marker.
    pub foreign: fn(&Path, &[String]) -> XtaskError,
    /// The refusal of a path that isn't a directory.
    pub not_a_directory: fn(&Path) -> XtaskError,
}

impl Owner {
    /// Refuses `dir` unless the command may take it as its own: it's
    /// missing or empty, it holds the marker an earlier run wrote, or it
    /// holds nothing but a lock file as `gro_bench::lock::try_lock_dir`
    /// leaves one ([`is_left_lock`]), which holds nothing to lose. Anything
    /// else is another's, or an earlier run's with no marker, and is left
    /// alone. A marker that is a symlink marks nothing.
    ///
    /// # Errors
    ///
    /// Returns the owner's refusal, or why `dir` couldn't be read.
    pub fn check(&self, dir: &Path) -> StepResult {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
                return Err((self.not_a_directory)(dir));
            }
            Err(error) => return Err(XtaskError::io("read", dir, error)),
        };
        let entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| XtaskError::io("read", dir, error))?;
        // the listing is read whole before the marker is stat'd: a marker the
        // listing holds was written before the stat, which then sees it, so
        // a run that marks the directory while this one lists it is seen as
        // marked, never as a stranger's file beside no marker
        if fs::symlink_metadata(dir.join(self.marker)).is_ok_and(|meta| meta.is_file()) {
            return Ok(());
        }
        let mut others = Vec::new();
        for entry in entries {
            if !(entry.file_name() == LOCK_FILE && is_left_lock(&entry.path())) {
                others.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        if others.is_empty() {
            return Ok(());
        }
        others.sort();
        Err((self.foreign)(dir, &others))
    }

    /// Writes the marker in `dir`, which the caller has taken.
    ///
    /// # Errors
    ///
    /// Returns why the marker couldn't be written.
    pub fn mark(&self, dir: &Path) -> StepResult {
        let marker = dir.join(self.marker);
        fs::write(&marker, self.marker_text)
            .map_err(|error| XtaskError::io("write", &marker, error))
    }
}

/// Whether `path` is a lock file as `gro_bench::lock::try_lock_dir` leaves
/// it: a regular file holding a process id, or nothing.
fn is_left_lock(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= 32)
        && fs::read_to_string(path)
            .is_ok_and(|text| text.trim().bytes().all(|byte| byte.is_ascii_digit()))
}
