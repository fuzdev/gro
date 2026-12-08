//! `fs.open_dir` and `fs.real_path` take an absolute path and walk it as
//! Node's `realpath` does, a `..` after the symlink before it ([`walk`]):
//! the names before a `..` open as a directory beneath the longest root
//! that holds them by their text, the `..` takes a name off that
//! directory's real path, and what's left walks on, so a lookup always
//! starts at a root, and a `..` above one is text. A step that leaves the
//! longest root by a symlink is opened beneath the next longest that holds
//! its names, if one does, so a root granted inside another takes nothing
//! from what the outer one reached. The roots a walk takes, and their
//! scopes, are the caller's view's ([`View`]), never the whole table:
//! `fs.real_path` takes only the entries its view reads, `fs.open_dir` every
//! entry of its view, and a refusal's hint names what its view would let
//! through. A view's entry is the base a step is opened beneath: a root's
//! own directory, the project's, or, a package's, a directory beneath a
//! root, opened beneath the root's descriptor with no symlink on the way and
//! then taken as the base, so nothing outside the directory is looked up
//! for it and what a planted symlink names outside it is never reached,
//! there or not. The entry's real path is always
//! beneath its root, checked by its text before it's looked up, beneath
//! the root: one that left the root while it was opened is `io_error`, its
//! cause naming no path outside. A path no root holds is `not_granted`,
//! refused whether or not anything is there, and so is one through a
//! symlink that leaves every root holding it by its target's text: an
//! absolute symlink, even to a path inside the root, or a relative one
//! whose target climbs above the root, even back into it, both of which
//! Node follows; but for a root at `/`, an unconfined run's or a flag's
//! naming `/`, which resolves an absolute path as the kernel does.
//! Such a refusal is recorded in the run's record of refusals as it's
//! thrown, with what would have allowed it ([`FsNeed`]), which fails
//! the run whatever the program does with the error: a grant to read, for
//! a path no root holds by its text; for one that left every root holding
//! it through a symlink, the link kept within its root or its target
//! opened by its own path, since a grant of the target's directory needn't
//! hold the link's path; and
//! for an op a handle's scope lacks, a handle `fs.open_dir` makes on a root
//! that grants it, since a grant never widens the handle that refused it,
//! or, with no such root, a grant of what the scope lacked. A need names
//! its kind, never a directory: a path a program chose, shown back, can
//! name another directory than the one the refusal needed, through a
//! symlink, and the refusal itself names the path.

use super::roots::{Root, View};
use super::{Access, Failure, FsErrorKind, Scope, beneath_of, join, kind_of, root_fd, sys};
use crate::FsNeed;
use crate::host::native::Holder;

/// What lets through an op on `targets`, absolute paths, that a handle
/// refused for want of `access`: a handle `fs.open_dir` makes on a root of
/// `view` doing it that holds every target by its text, when one does,
/// since a grant wouldn't widen the handle that refused it; else the grant
/// of it.
pub(super) fn scope_needed(
    roots: &[Root],
    view: &View,
    targets: &[&str],
    access: Access,
) -> FsNeed {
    let ends: Vec<(&str, Access)> = targets.iter().map(|target| (*target, access)).collect();
    if one_root_holds(roots, view, &ends) {
        FsNeed::OpenDir
    } else {
        access.grant()
    }
}

/// Whether one entry of `view` holds each of `ends`, an absolute path and
/// what an op does there, by its text, its scope doing that.
pub(super) fn one_root_holds(roots: &[Root], view: &View, ends: &[(&str, Access)]) -> bool {
    // each end's entries doing its access
    let mut held = ends.iter().map(|(target, access)| {
        let names: Vec<String> = target
            .split('/')
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        find_roots(roots, view, &names, false, access.scope())
            .into_iter()
            .map(|found| found.entry)
            .collect::<Vec<_>>()
    });
    let first = held.next().unwrap_or_default();
    let rest: Vec<Vec<usize>> = held.collect();
    first
        .iter()
        .any(|index| rest.iter().all(|other| other.contains(index)))
}

/// The entry at `path`, an absolute path inside an entry of `view` whose
/// scope meets `need`, opened as `opened`, as [`walk`] reaches it, each
/// step opened beneath its view entry's directory by `openat2`: its root's
/// place, the root, its real path beneath the root, and the scope of the
/// view entry it was reached through; a refusal `holder`'s, the view's.
pub(super) fn reach<'r>(
    roots: &'r [Root],
    view: &View,
    holder: Holder,
    path: &str,
    what: &str,
    opened: sys::Opened,
    need: Scope,
) -> Result<Reached<'r>, Failure> {
    walk(
        roots,
        view,
        holder,
        path,
        what,
        opened,
        need,
        |root, base, rel, step| {
            let fd = root_fd(root, path)?;
            let entry = sys::open_in_root(
                fd,
                root.handle_base().to_owned(),
                base.to_owned(),
                rel,
                step,
                root.whole(),
            );
            let found = entry.map_err(|error| match error {
                // the view entry's directory, which a symlink stands at
                sys::InRootError::Base(error)
                    if sys::is_symlink_refused(&error) || sys::is_escape(&error) =>
                {
                    Failure::left_by_link(path, holder)
                }
                sys::InRootError::Target(error) if sys::is_escape(&error) => {
                    Failure::left_by_link(path, holder)
                }
                sys::InRootError::Target(error)
                    if matches!(step, sys::Opened::Directory)
                        && error.kind() == std::io::ErrorKind::NotADirectory =>
                {
                    // the Node module names no cause for a path that is no
                    // directory
                    Failure::Fs {
                        kind: FsErrorKind::NotADirectory,
                        path: path.to_owned(),
                        cause: None,
                    }
                }
                sys::InRootError::Base(error) | sys::InRootError::Target(error) => {
                    Failure::of(kind_of(&error), path, &error)
                }
            })?;
            beneath_of(root.handle_base(), found).map_err(|why| Failure::Fs {
                kind: FsErrorKind::IoError,
                path: path.to_owned(),
                cause: Some(why),
            })
        },
    )
}

/// The entry at `path`, an absolute path, reached as Node's `realpath`
/// reaches it, `..` after the symlink before it: the names up to each `..`
/// that follows a name are opened as a directory beneath the root that
/// holds them by their text, each `..` takes a name off that directory's
/// real path, and the names after it walk on from what's left, until the
/// whole is opened as `opened`. `open` opens a path beneath a root as it's
/// told and answers its real path beneath the root. So a name before a `..`
/// must be a directory, a `..` above a root is taken off the text of a real
/// path, never looked up, and every lookup starts at a root that holds its
/// names by their text. Each step costs the depth of the path it opens,
/// never the length of what's left of the path.
///
/// Only the roots of `view` whose scope there meets `need` hold a path. A
/// step is opened
/// beneath the longest root that holds its names, and, when that open is
/// `not_granted` (it left the root by a symlink), beneath the next longest,
/// and so on, so a root granted inside another refuses nothing the other
/// reaches.
///
/// The root's place, the root, the entry's real path beneath it, and the
/// scope of the view entry it was reached through; a `TypeError` naming
/// `what` for a path that isn't absolute, and `not_granted` for one whose
/// names no entry holds at any step, or that left every entry holding them,
/// `open`'s refusal of the last, each `holder`'s, the view's. `open` is
/// given the root, the view entry's directory beneath it, and the path
/// beneath that.
#[expect(
    clippy::too_many_arguments,
    reason = "each is one part of the walk, and a struct of them would be built at one call"
)]
fn walk<'r>(
    roots: &'r [Root],
    view: &View,
    holder: Holder,
    path: &str,
    what: &str,
    opened: sys::Opened,
    need: Scope,
    mut open: impl FnMut(&'r Root, &str, String, sys::Opened) -> Result<String, Failure>,
) -> Result<Reached<'r>, Failure> {
    if !path.starts_with('/') {
        return Err(Failure::Type(format!(
            "{what} takes an absolute path: {path}"
        )));
    }
    let mut step = |names: &[String], dir: bool, step: sys::Opened| {
        let mut left = None;
        for found in find_roots(roots, view, names, dir, need) {
            match open(found.root, found.base, found.rel, step) {
                Ok(beneath) => {
                    return Ok(Reached {
                        place: found.place,
                        root: found.root,
                        beneath,
                        scope: found.scope,
                    });
                }
                // it left this root by a symlink, so the next may hold it
                Err(failure @ Failure::NotGranted { .. }) => left = Some(failure),
                Err(failure) => return Err(failure),
            }
        }
        Err(left.unwrap_or_else(|| Failure::unreached(path, holder)))
    };
    // a trailing `/` or `/.` asks for a directory, as the kernel reads it
    let dir = path.ends_with('/') || path.ends_with("/.");
    // the names left to walk, the next one last
    let mut left: Vec<&str> = path
        .split('/')
        .rev()
        .filter(|name| !name.is_empty() && *name != ".")
        .collect();
    // the names walked: a real path's, then those after it, none a `..`
    let mut names: Vec<String> = Vec::new();
    while let Some(name) = left.pop() {
        if name != ".." {
            names.push(name.to_owned());
            continue;
        }
        // `/..` is `/`, as the kernel reads it
        if !names.is_empty() {
            let reached = step(&names, false, sys::Opened::Directory)?;
            names = join(reached.root.handle_base(), &reached.beneath)
                .split('/')
                .filter(|name| !name.is_empty())
                .map(ToOwned::to_owned)
                .collect();
        }
        names.pop();
        while left.last() == Some(&"..") {
            left.pop();
            names.pop();
        }
    }
    step(&names, dir, opened)
}

/// What a walk reached: its root's place, the root, its real path beneath
/// the root, and the scope of the view entry it was reached through.
pub(super) struct Reached<'r> {
    /// The root's place in the table.
    pub(super) place: usize,
    /// The root.
    pub(super) root: &'r Root,
    /// Its real path beneath the root.
    pub(super) beneath: String,
    /// The scope of the view entry it was reached through.
    pub(super) scope: Scope,
}

/// A view entry holding a path, as [`find_roots`] finds it.
struct Found<'r, 'v> {
    /// The entry's position in its view.
    entry: usize,
    /// Its root's place in the table.
    place: usize,
    /// The root.
    root: &'r Root,
    /// The entry's directory beneath the root, `""` for the root's own.
    base: &'v str,
    /// The entry's scope.
    scope: Scope,
    /// The path beneath the entry's directory for the kernel to open.
    rel: String,
}

/// The entries of `view` whose scope meets `need` that hold the path of
/// `names`, none of them `.` or `..`, by their text, by their real path, or,
/// in a view that matches them so ([`View::spellings`]), a path their root
/// was granted as, the longest first, each with the path beneath its
/// directory for the kernel to open: `.` for the directory itself, and a
/// trailing `/` when `dir` asks for a directory, but for the directory
/// itself, as a handle's isn't asked for.
fn find_roots<'r, 'v>(
    roots: &'r [Root],
    view: &'v View,
    names: &[String],
    dir: bool,
    need: Scope,
) -> Vec<Found<'r, 'v>> {
    let mut found: Vec<(Found<'r, 'v>, usize)> = Vec::new();
    for (position, entry) in view.entries().enumerate() {
        let Some(root) = roots.get(entry.place).filter(|_| entry.scope.meets(need)) else {
            continue;
        };
        let base: Vec<&str> = entry
            .beneath
            .split('/')
            .filter(|name| !name.is_empty())
            .collect();
        let spellings: Vec<Vec<&str>> = if view.spellings() {
            root.spellings().collect()
        } else {
            root.path()
                .into_iter()
                .map(|path| path.split('/').filter(|name| !name.is_empty()).collect())
                .collect()
        };
        let depth = spellings
            .into_iter()
            .map(|mut held| {
                held.extend(&base);
                held
            })
            .filter(|held| {
                names.len() >= held.len()
                    && names
                        .iter()
                        .zip(held)
                        .all(|(name, root_name)| name == root_name)
            })
            .map(|held| held.len())
            .max();
        if let Some(depth) = depth {
            found.push((
                Found {
                    entry: position,
                    place: entry.place,
                    root,
                    base: &entry.beneath,
                    scope: entry.scope,
                    rel: String::new(),
                },
                depth,
            ));
        }
    }
    // stable, so of two the same length the earlier entry comes first
    found.sort_by(|(_, a), (_, b)| b.cmp(a));
    found
        .into_iter()
        .map(|(found, depth)| {
            let beneath = names[depth..].join("/");
            let rel = if beneath.is_empty() {
                ".".to_owned()
            } else if dir {
                format!("{beneath}/")
            } else {
                beneath
            };
            Found { rel, ..found }
        })
        .collect()
}

#[cfg(test)]
mod tests;
