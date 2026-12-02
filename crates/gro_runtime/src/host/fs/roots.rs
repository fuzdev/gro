//! The roots are the directories the run reads or writes, each opened once,
//! as a path only (`O_PATH | O_DIRECTORY`), by its real path with no
//! symlink on it, the first time a run makes the fs namespace
//! ([`FsState`]): the project's root, the entry's, first, read and never
//! written but by a grant; then each directory the run's fs grant reads or
//! writes ([`FsGrant`]), one root per real path, its scopes joined; or,
//! unconfined, one more at `/`, read and written. A root matches a path by
//! its real path and by each path it was granted as, so a directory
//! granted by a path through a symlink is held by that path too, while
//! every lookup resolves beneath its descriptor.
//!
//! The roots are one run table ([`Table`]), only ever appended to, so a
//! handle's place in it stays its root's: each root's descriptor, its real
//! path and the paths it was granted as, and the roots holding its
//! directory as the table was made. What a root reads and writes is a
//! view's ([`View`]): a list of places in the table, each with the scope
//! its grants give it there, joined with the scope of each root of the
//! same view that holds its directory, so a directory written inside a
//! read one is read too, and write never implies read. Scopes join within
//! a view only. A run has one view today, the project's, holding every
//! root, so its join is the run's; a view per origin would join only its
//! own grants, since a join across two would hand one origin's scope to
//! another's root. An op that reaches outside a handle (`fs.open_dir`,
//! `fs.real_path`) and every refusal's hint read the view; whether a path
//! is or holds a root reads the table, whoever's root it is.
//!
//! No `remove` or `rename` removes or moves a root's directory, or a
//! directory holding one, and no `rename` moves an entry where the deepest
//! root holding it grants what the source's doesn't, in any view
//! ([`Held`]): a rule the roots keep whatever the run grants, `-A`
//! included, not a grant, and the one place an op reads the run's roots to
//! decide, only ever to refuse; beside it, a refusal's hint reads them, to
//! name what would let the op through ([`super::walk::scope_needed`]).
//!
//! A granted directory is the one its path named as the run started
//! ([`FsGrant`]): the embedder reads its real path then, and the identity
//! of the directory there, and its root opens by that real path, never by
//! where the granted path leads at the first import. Its descriptor's
//! identity, read once it opens (one `statx`, only for a root a granted
//! path is held to), must be that one, or the path is a root of its own
//! held as why, replaced since, as one gone from its real path is, whose
//! grants join no other root's. So a directory swapped in at a granted
//! directory's real path between the start and the first import is never
//! a root, a granted symlink pointed elsewhere since still names the
//! directory it named, and a directory moved away since is gone. The
//! identity is the device, the inode, and the birth time where the
//! filesystem records one: a directory removed and another made at its
//! path can take the inode number, and passes where the filesystem records
//! no birth time or stamps both within one tick of its clock. The check
//! holds the root as it opens and nothing after: the root's descriptor is
//! the directory from then on. The project's own read is held to none (a
//! flag naming its directory is): the loader finds it by its path and
//! loads every module from it by its path, so a directory swapped in there
//! is the run's project for the loader too.
//!
//! A root holds another's directory when the other's real path, the
//! start's, lies beneath its own and, both open, the directory at that path
//! beneath its descriptor, no symlink on the way, is the other's by its
//! identity, as the table is made. So the nesting the scopes join by is
//! the one the run started with, each pair of it still in place at the
//! first import: a flag's directory moved beneath a root in between, its
//! symlink pointed along, is gone from its real path and joins nothing, a
//! directory moved between the opens takes nothing of a root's scope, and
//! a root that isn't open lends its scope to none. Nothing is read again
//! once the table is made: a root's directory moved out from beneath
//! another after that keeps the scope it joined, for every handle on it,
//! and one moved beneath another takes none of its scope.
//!
//! A root `fs.temp_dir` makes joins the table and the project's view as
//! the run goes ([`Table::append`]), read and written; it's fresh, so it
//! holds no other root and takes no other's scope. Disposing of its
//! handle removes its directory and retires it ([`Table::retire`]).

use std::cell::Ref;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{FsState, Scope, sys};
use crate::file_id::FileId;
use crate::host::HostData;
use crate::{Authority, FsGrant};

/// Why the root table's one root isn't open in a runtime given no
/// project, which only a runtime made outside a run's start is.
const NO_PROJECT: &str = "this runtime was started without a project";

/// A root of the run: a directory whose tree it reads or writes.
#[derive(Debug)]
pub(super) struct Root {
    /// Its absolute real path, which the paths of its handles extend; lossy
    /// only when its path isn't UTF-8, when it isn't open; none for a
    /// granted path refused as replaced, which only the path it was granted
    /// as matches, and for a runtime given no project, which no path
    /// matches.
    path: Option<String>,
    /// The other absolute paths it was granted as, each by its text with no
    /// `.`, `..`, or empty name, which match a path as its real path does.
    granted: Vec<String>,
    /// The places of the roots holding its directory as the table was
    /// made ([`holds_beneath`]), whose scopes a view joins to its own.
    holders: Vec<usize>,
    /// Its descriptor, a path only, shared with any op under way, or why it
    /// isn't open, which every op through it reports.
    pub(super) fd: Result<Arc<OwnedFd>, String>,
    /// For a root `fs.temp_dir` made, the directory it was made in, by its
    /// descriptor, and its name there, which disposing of it removes it
    /// from, until it's retired ([`Table::retire`]); none for every other
    /// root.
    made_in: Option<(Arc<OwnedFd>, String)>,
    /// Whether it was retired: removed when its temporary directory's
    /// handle was disposed of, so no path matches it, in any view.
    retired: bool,
}

impl Root {
    /// A root at `path`, never opened, granted as `granted` too, with the
    /// scope a test's view gives it.
    #[cfg(test)]
    pub(super) fn unopened(path: &str, granted: &[&str], scope: Scope) -> (Self, Scope) {
        let (root, scope) = Self::unplaced(granted, scope);
        (
            Self {
                path: Some(path.to_owned()),
                ..root
            },
            scope,
        )
    }

    /// A root with no real path, never opened, granted as `granted`, with
    /// the scope a test's view gives it.
    #[cfg(test)]
    pub(super) fn unplaced(granted: &[&str], scope: Scope) -> (Self, Scope) {
        (
            Self {
                path: None,
                granted: granted.iter().map(|&path| path.to_owned()).collect(),
                holders: Vec::new(),
                fd: Err("not opened".to_owned()),
                made_in: None,
                retired: false,
            },
            scope,
        )
    }

    /// The root `fs.temp_dir` made at `path`, its real path, opened as
    /// `fd`, made in `parent` by the name `name`. It's fresh, so it holds
    /// no other root and no root's scope joins its own.
    pub(super) fn made(path: String, fd: OwnedFd, parent: Arc<OwnedFd>, name: String) -> Self {
        Self {
            path: Some(path),
            granted: Vec::new(),
            holders: Vec::new(),
            fd: Ok(Arc::new(fd)),
            made_in: Some((parent, name)),
            retired: false,
        }
    }

    /// The directory a temporary root was made in and its name there, while
    /// it isn't retired; none for any other root.
    pub(super) fn made_in(&self) -> Option<(Arc<OwnedFd>, String)> {
        self.made_in.clone()
    }

    /// Its absolute real path, none for a root no path matches as its own,
    /// a retired one among them.
    pub(super) fn path(&self) -> Option<&str> {
        self.path.as_deref().filter(|_| !self.retired)
    }

    /// The path a path beneath it extends: its real path, a retired root's
    /// included, or empty with none, which only the project's handle in a
    /// runtime given no project extends, since a root with no real path
    /// never opens, and a handle on any other root is made through its open
    /// descriptor.
    pub(super) fn handle_base(&self) -> &str {
        self.path.as_deref().unwrap_or_default()
    }

    /// Whether it's `/`, which resolves an absolute symlink and a `..` as
    /// the kernel resolves a path (`gro_sys`'s `Links::InRoot`).
    pub(super) fn whole(&self) -> bool {
        self.path() == Some("/")
    }

    /// Each absolute path it matches as, its real path first, as its names.
    pub(super) fn spellings(&self) -> impl Iterator<Item = Vec<&str>> {
        self.path()
            .into_iter()
            .chain(self.granted.iter().map(String::as_str))
            .map(|path| path.split('/').filter(|name| !name.is_empty()).collect())
    }
}

/// The run's roots: the run table, which handles index, and the project's
/// view of it, the one view a run has.
#[derive(Debug)]
pub(super) struct Table {
    /// Every root of the run, by its place, only ever appended to.
    roots: Vec<Root>,
    /// What the project reads and writes of the roots.
    project: View,
    /// Whether the project's root, the first, is the entry's own directory
    /// with no project's `package.json` at or above it, which grants
    /// nothing on its own (`HostData::project_unbounded`).
    unbounded: bool,
}

/// What one origin reads and writes of the run's roots: places in the
/// table, each with its scope, its own grants' joined with each root's of
/// this view that holds its directory, and no other view's.
#[derive(Debug, Default)]
pub(super) struct View {
    /// Each root of the view, by its place in the table, with its scope.
    entries: Vec<(usize, Scope)>,
}

impl View {
    /// The view of `granted`, places in `roots` with the scope each one's
    /// grants give it, each scope joined with every one of `granted`'s
    /// whose root holds its root's directory ([`Root::holders`]).
    fn joined(roots: &[Root], granted: &[(usize, Scope)]) -> Self {
        let entries = granted
            .iter()
            .map(|&(place, scope)| {
                let holders = roots.get(place).map_or(&[][..], |root| &root.holders);
                let joined = granted
                    .iter()
                    .filter(|(outer, _)| holders.contains(outer))
                    .fold(scope, |scope, &(_, outer)| scope.join(outer));
                (place, joined)
            })
            .collect();
        Self { entries }
    }

    /// Each root of the view, its place and scope, in the table's order.
    pub(super) fn entries(&self) -> impl Iterator<Item = (usize, Scope)> + '_ {
        self.entries.iter().copied()
    }

    /// The scope the view gives the root at `place`, none when it holds no
    /// such root.
    pub(super) fn scope_of(&self, place: usize) -> Scope {
        self.entries
            .iter()
            .find(|&&(held, _)| held == place)
            .map_or_else(Scope::default, |&(_, scope)| scope)
    }
}

impl Table {
    /// The roots, by their places.
    pub(super) fn roots(&self) -> &[Root] {
        &self.roots
    }

    /// The project's view, the one a run has.
    pub(super) const fn project(&self) -> &View {
        &self.project
    }

    /// Whether each of `targets`, absolute paths, lies in the project's
    /// root by its text, where that root is the entry's own directory with
    /// no project's `package.json` at or above it, which grants nothing on
    /// its own: a refusal there needs a flag naming that directory, which
    /// the embedder that resolved it names (`FsNeed::EntryDirRead`,
    /// `FsNeed::EntryDirWrite`).
    pub(super) fn in_unbounded_root(&self, targets: &[&str]) -> bool {
        let Some(root) = self.roots.first().filter(|_| self.unbounded) else {
            return false;
        };
        let base = root.handle_base();
        !targets.is_empty()
            && targets.iter().all(|target| {
                target.strip_prefix(base).is_some_and(|rest| {
                    rest.is_empty() || rest.starts_with('/') || base.ends_with('/')
                })
            })
    }

    /// Every view of the run, which the rule's scope gain is checked in
    /// ([`Held`]): the project's alone.
    pub(super) fn views(&self) -> impl Iterator<Item = &View> {
        std::iter::once(&self.project)
    }

    /// Appends `root`, made as the run goes, to the table and to the
    /// project's view, which made it, with `scope`: its place.
    pub(super) fn append(&mut self, root: Root, scope: Scope) -> usize {
        let place = self.roots.len();
        self.roots.push(root);
        self.project.entries.push((place, scope));
        place
    }

    /// Retires the root at `place`, its directory removed: it stays in its
    /// place, and in each view's entries, so a handle on it still names its
    /// path, but holds no descriptor, neither its own nor the directory it
    /// was made in, every op through it failing as `why` says, and no path
    /// matches it ([`Root::path`]), in any view.
    pub(super) fn retire(&mut self, place: usize, why: String) {
        if let Some(root) = self.roots.get_mut(place) {
            root.fd = Err(why);
            root.made_in = None;
            root.retired = true;
        }
    }

    /// A table of `roots`, each given its scope as a test's view gives it,
    /// joined already.
    #[cfg(test)]
    pub(super) fn of(roots: impl IntoIterator<Item = (Root, Scope)>) -> Self {
        let (roots, scopes): (Vec<Root>, Vec<Scope>) = roots.into_iter().unzip();
        Self {
            roots,
            project: View {
                entries: scopes.into_iter().enumerate().collect(),
            },
            unbounded: false,
        }
    }
}

impl FsState {
    /// The run's roots, opened now if they weren't, from the run's data
    /// and authority ([`root_table`]).
    pub(super) fn roots(&self, data: &HostData, authority: Option<&Authority>) -> Ref<'_, Table> {
        if self.roots.borrow().is_none() {
            let table = root_table(data.project.as_deref(), data.project_unbounded, authority);
            *self.roots.borrow_mut() = Some(table);
        }
        Ref::map(self.roots.borrow(), |roots| {
            roots.as_ref().unwrap_or(&EMPTY_TABLE)
        })
    }
}

/// The table a runtime given no state reads, never one a run makes.
static EMPTY_TABLE: Table = Table {
    roots: Vec::new(),
    project: View {
        entries: Vec::new(),
    },
    unbounded: false,
};

/// Whether `path`, an absolute path, is a root's directory or holds one,
/// by its text against each root's real path as the run started, whoever's
/// root it is.
pub(super) fn holds_a_root(roots: &[Root], path: &str) -> bool {
    roots
        .iter()
        .any(|root| root.path().is_some_and(|dir| at_or_beneath(dir, path)))
}

/// Whether `path` is `dir` or lies beneath it, both absolute, by their
/// text.
fn at_or_beneath(path: &str, dir: &str) -> bool {
    dir == "/"
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Why the rule refuses a remove, or either end of a rename: the entry is a
/// root's directory or holds one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HoldsARoot;

/// An end of a rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RenameEnd {
    /// The entry moved, the source.
    From,
    /// Where it moves, the destination.
    To,
}

/// Why the rule refuses a rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MoveRefusal {
    /// This end is a root's directory or holds one.
    HoldsARoot(RenameEnd),
    /// The destination's deepest root grants what the source's doesn't.
    GainsScope,
}

/// The roots a rename or a remove beneath one handle's directory can
/// reach, owned, so the op's I/O can check its ends in the directories it
/// acts in on whatever thread it runs: the real path of each root of the
/// table beneath the directory's, and, for each view, the scope it gives
/// each of those it holds and the deepest root holding the directory.
///
/// An entry beneath a handle's directory is a root's directory or holds
/// one only when a root lies beneath that directory, and its deepest root
/// in a view is either such a root or the directory's own, so a handle's
/// directory with no root beneath it needs no check at all ([`Held::of`]).
/// An end's path is its real path, read through the directory the op acts
/// in, and the roots' are their real paths as the run started: the rule
/// holds each root's directory where it was, which nothing in the run can
/// move (`authority.md`'s threat model leaves out a process outside the
/// run that moves what a flag names). Only a directory can be or hold one,
/// and an entry at a root's path as the run started is that directory, so
/// the text alone decides, and nothing is looked up for it. It compares
/// paths, not directories: a root's directory a bind mount shows at a
/// second path is no root at that path, and through it the rule neither
/// keeps the directory nor holds what moves into it.
#[derive(Debug)]
pub(super) struct Held {
    /// The real path of each root beneath the handle's directory.
    beneath: Vec<String>,
    /// For each view, what it gives there ([`Gains`]).
    views: Vec<Gains>,
}

/// What one view gives beneath a handle's directory: the scope of its
/// deepest root holding the directory, and each of its roots beneath the
/// directory, by real path, with its scope.
#[derive(Debug)]
struct Gains {
    scope: Scope,
    beneath: Vec<(String, Scope)>,
}

impl Gains {
    /// The scope the view gives `path`, a real path beneath the handle's
    /// directory: its deepest root holding it.
    fn scope_at(&self, path: &str) -> Scope {
        self.beneath
            .iter()
            .filter(|(root, _)| at_or_beneath(path, root))
            .max_by_key(|(root, _)| root.len())
            .map_or(self.scope, |(_, scope)| *scope)
    }
}

impl Held {
    /// The roots beneath `dir`, a handle's directory's absolute path, of
    /// `table` and of each of its views, or none when no root lies beneath
    /// it.
    pub(super) fn of(table: &Table, dir: &str) -> Option<Self> {
        let roots = table.roots();
        let below = |path: &str| path != dir && at_or_beneath(path, dir);
        let beneath: Vec<String> = roots
            .iter()
            .filter_map(Root::path)
            .filter(|path| below(path))
            .map(ToOwned::to_owned)
            .collect();
        if beneath.is_empty() {
            return None;
        }
        let views = table
            .views()
            .map(|view| {
                let placed = || {
                    view.entries()
                        .filter_map(|(place, scope)| Some((roots.get(place)?.path()?, scope)))
                };
                let scope = placed()
                    .filter(|&(path, _)| at_or_beneath(dir, path))
                    .max_by_key(|&(path, _)| path.len())
                    .map_or_else(Scope::default, |(_, scope)| scope);
                let beneath = placed()
                    .filter(|&(path, _)| below(path))
                    .map(|(path, scope)| (path.to_owned(), scope))
                    .collect();
                Gains { scope, beneath }
            })
            .collect();
        Some(Self { beneath, views })
    }

    /// That the entry at `path`, a real path beneath the handle's
    /// directory, may be removed, or moved: it's no root's directory and
    /// holds none.
    pub(super) fn removable(&self, path: &str) -> Result<(), HoldsARoot> {
        if self.beneath.iter().any(|root| at_or_beneath(root, path)) {
            return Err(HoldsARoot);
        }
        Ok(())
    }

    /// That the entry at `from` may be moved to `to`, both real paths
    /// beneath the handle's directory: neither is a root's directory or
    /// holds one, the destination checked though nothing is there, as a
    /// rename over an empty directory replaces it; and in no view does the
    /// deepest root holding the destination grant what the source's
    /// doesn't, as Landlock's `REFER` holds a rename, so no write moves a
    /// file into a root that reads it. A refusal of a root's directory
    /// names its end.
    pub(super) fn movable(&self, from: &str, to: &str) -> Result<(), MoveRefusal> {
        self.removable(from)
            .map_err(|HoldsARoot| MoveRefusal::HoldsARoot(RenameEnd::From))?;
        self.removable(to)
            .map_err(|HoldsARoot| MoveRefusal::HoldsARoot(RenameEnd::To))?;
        for view in &self.views {
            let (source, destination) = (view.scope_at(from), view.scope_at(to));
            if (destination.read && !source.read) || (destination.write && !source.write) {
                return Err(MoveRefusal::GainsScope);
            }
        }
        Ok(())
    }
}

/// A root the table wants, in the order it wants them: its real path, read
/// as the run started, none for a runtime given no project; what it reads
/// and writes; and the path it was granted as, with the identity its
/// directory had when the embedder checked it, none for the project's root
/// and `/` unconfined.
struct Wanted<'g> {
    real: Option<PathBuf>,
    scope: Scope,
    granted: Option<(&'g Path, &'g FileId)>,
}

/// A root of the table being made: its real path, none for a granted path
/// refused as replaced or a runtime given no project; its scope, before it
/// joins the scopes of the roots holding it; each path it was granted as;
/// and its descriptor with the identity of its directory, read when a
/// granted path is held to one, or why it isn't open.
struct Joined<'g> {
    real: Option<PathBuf>,
    scope: Scope,
    granted: Vec<&'g Path>,
    fd: Result<(OwnedFd, Option<FileId>), String>,
}

impl<'g> Joined<'g> {
    /// The root `want` names, opened ([`opened`]), the identity of its
    /// directory read when `identify` says a granted path is held to it.
    fn open(project: bool, want: &Wanted<'g>, identify: bool) -> Self {
        let granted: Vec<&Path> = want.granted.iter().map(|(path, _)| *path).collect();
        Self {
            fd: opened(project, want.real.as_deref(), &granted, identify),
            real: want.real.clone(),
            scope: want.scope,
            granted,
        }
    }

    /// A root of its own for `path`, held as `why`: what a granted path
    /// whose directory isn't the one it was checked as is, as one gone is.
    fn refused(path: &'g Path, scope: Scope, why: String) -> Self {
        Self {
            real: None,
            scope,
            granted: vec![path],
            fd: Err(why),
        }
    }

    /// That the directory this root opened is the one `path` named when it
    /// was granted, `expected`, else why not. A root that didn't open holds
    /// every path granted as it to its own failure.
    fn holds(&self, path: &Path, expected: &FileId) -> Result<(), String> {
        match &self.fd {
            Ok((_, found)) if found.as_ref() != Some(expected) => Err(format!(
                "the directory granted as {} was replaced since the run started",
                path.display()
            )),
            _ => Ok(()),
        }
    }
}

/// The run's roots: the project's, `project`, a real path, read unless
/// it's `unbounded`, the entry's own directory with no project's
/// `package.json` at or above it, which grants nothing on its own; then the
/// directories `authority`'s fs grant reads and writes ([`FsGrant`]), or,
/// unconfined, `/`, read and written. Each granted path's root is the real
/// path the embedder read as the run started, never read again here, and
/// a granted path is held to the identity its directory had then: one
/// whose directory has another, replaced since, is a root of its own, held
/// as why, as one gone from its real path by now is. Each real path is
/// opened once ([`opened`]), and again by the next path granted as it when
/// the path that opened it was refused. The paths of one real path are one
/// root, the first's place, its scopes joined and each path it was granted
/// as kept; then each root records the roots that hold its directory
/// ([`holds_beneath`]), by these real paths, the start's, and the
/// descriptors now, and the project's view, holding every root, joins
/// each one's scope with theirs ([`View::joined`]).
fn root_table(project: Option<&Path>, unbounded: bool, authority: Option<&Authority>) -> Table {
    let mut wanted = vec![Wanted {
        real: project.map(Path::to_path_buf),
        scope: if unbounded {
            Scope::default()
        } else {
            Scope::READ
        },
        granted: None,
    }];
    match authority {
        Some(Authority::Unconfined) => wanted.push(Wanted {
            real: Some(PathBuf::from("/")),
            scope: Scope::ALL,
            granted: None,
        }),
        Some(Authority::Confined { project, .. }) => {
            if let Some(FsGrant { read, write, .. }) = &project.fs {
                for (dirs, scope) in [(read, Scope::READ), (write, Scope::WRITE)] {
                    for (dir, at_start) in dirs {
                        wanted.push(Wanted {
                            real: Some(at_start.real.clone()),
                            scope,
                            granted: Some((dir.as_path(), &at_start.id)),
                        });
                    }
                }
            }
        }
        None => {}
    }
    let mut table: Vec<Joined<'_>> = Vec::new();
    for (index, want) in wanted.iter().enumerate() {
        let held = want.real.as_ref().and_then(|real| {
            table
                .iter_mut()
                .find(|joined| joined.real.as_ref() == Some(real))
        });
        if let Some(joined) = held {
            match want
                .granted
                .map(|(path, id)| (path, joined.holds(path, id)))
            {
                Some((path, Err(why))) => table.push(Joined::refused(path, want.scope, why)),
                granted => {
                    joined.scope = joined.scope.join(want.scope);
                    joined.granted.extend(granted.map(|(path, _)| path));
                }
            }
            continue;
        }
        // a directory's identity is read only when a granted path is held
        // to it
        let identify = want.real.is_some()
            && wanted
                .iter()
                .any(|other| other.real == want.real && other.granted.is_some());
        let joined = Joined::open(index == 0, want, identify);
        table.push(
            match want
                .granted
                .map(|(path, id)| (path, joined.holds(path, id)))
            {
                Some((path, Err(why))) => Joined::refused(path, want.scope, why),
                _ => joined,
            },
        );
    }
    let holders: Vec<Vec<usize>> = table
        .iter()
        .enumerate()
        .map(|(place, joined)| {
            (0..table.len())
                .filter(|&outer| outer != place && holds_beneath(&table[outer], joined))
                .collect()
        })
        .collect();
    let granted: Vec<(usize, Scope)> = table
        .iter()
        .map(|joined| joined.scope)
        .enumerate()
        .collect();
    let roots: Vec<Root> = table.into_iter().zip(holders).map(root).collect();
    let project = View::joined(&roots, &granted);
    Table {
        roots,
        project,
        unbounded,
    }
}

/// Whether `outer` holds `inner`'s directory: `inner` itself, or a root
/// whose real path lies beneath `outer`'s by its text and, both open,
/// whose directory is, by its identity, the one at that path beneath
/// `outer`'s descriptor, no symlink on the way ([`sys::dir_metadata`]).
/// The real paths are the start's, so the text says where the directories
/// were as the run started, and a directory moved since, or between the
/// opens, can lie beneath a root's text and not its directory: the
/// descriptors say where it is as the table is made, and both must nest. A
/// root that isn't open holds no other; one that isn't open, which reaches
/// nothing, is held by the text alone.
fn holds_beneath(outer: &Joined<'_>, inner: &Joined<'_>) -> bool {
    let (Some(outer_real), Some(real)) = (&outer.real, &inner.real) else {
        return false;
    };
    let Ok(rel) = real.strip_prefix(outer_real) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return true;
    }
    match (&outer.fd, &inner.fd) {
        (Ok((outer_fd, _)), Ok((inner_fd, id))) => {
            let found = sys::dir_metadata(outer_fd, rel).map(|metadata| FileId::of(&metadata));
            // the identity read as it opened, else read now from its
            // descriptor, which holds the directory either way
            let inner = id.map_or_else(|| identity(inner_fd), Ok);
            matches!((found, inner), (Ok(found), Ok(inner)) if found == inner)
        }
        (Err(_), _) => false,
        (Ok(_), Err(_)) => true,
    }
}

/// The identity of the directory `fd` holds.
fn identity(fd: &OwnedFd) -> std::io::Result<FileId> {
    std::fs::File::from(fd.try_clone()?)
        .metadata()
        .map(|metadata| FileId::of(&metadata))
}

/// The root `joined` makes, held by the roots at `holders`.
fn root((joined, holders): (Joined<'_>, Vec<usize>)) -> Root {
    let path = joined
        .real
        .as_deref()
        .map(|real| real.to_string_lossy().into_owned());
    let names: Vec<String> = joined
        .granted
        .iter()
        .filter_map(|path| spelled(path))
        .filter(|spelling| joined.real.as_deref().and_then(Path::to_str) != Some(spelling))
        .fold(Vec::new(), |mut names, spelling| {
            if !names.contains(&spelling) {
                names.push(spelling);
            }
            names
        });
    Root {
        path,
        granted: names,
        holders,
        fd: joined.fd.map(|(fd, _)| Arc::new(fd)),
        made_in: None,
        retired: false,
    }
}

/// The descriptor of the directory at `real`, a real path, granted as
/// `granted`, with its identity when `identify` says so (read from the
/// descriptor, so it's the directory opened), or why it isn't open: none
/// given (no project), a path that isn't UTF-8, nothing there or no
/// directory (gone), or a failed open or identity. `project` says it's the
/// project's, which its reasons name.
fn opened(
    project: bool,
    real: Option<&Path>,
    granted: &[&Path],
    identify: bool,
) -> Result<(OwnedFd, Option<FileId>), String> {
    let what = if project {
        "the project's directory".to_owned()
    } else {
        format!("the directory granted as {}", granted_text(granted))
    };
    let Some(dir) = real else {
        return Err(NO_PROJECT.to_owned());
    };
    let path = dir.to_string_lossy();
    // the real path, unless it's the path the root was granted as
    let what = if !project && granted_text(granted) == path {
        what
    } else {
        format!("{what}, {path},")
    };
    if dir.to_str().is_none() {
        return Err(format!("{what} isn't UTF-8, so no string names it"));
    }
    let fd = sys::open_root(dir).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
            format!("{what} is gone, or no longer a directory")
        }
        _ => format!("{what} can't be opened: {error}"),
    })?;
    if !identify {
        return Ok((fd, None));
    }
    // read from the descriptor, through a `File` that hands it back
    let file = std::fs::File::from(fd);
    let id = file
        .metadata()
        .map(|metadata| FileId::of(&metadata))
        .map_err(|error| format!("{what} can't be identified: {error}"))?;
    Ok((OwnedFd::from(file), Some(id)))
}

/// The paths a root was granted as, for a reason to name it by.
fn granted_text(granted: &[&Path]) -> String {
    granted
        .first()
        .map_or_else(String::new, |path| path.to_string_lossy().into_owned())
}

/// `path`, an absolute path as granted, as a root's spelling: its names
/// joined, none `.` or empty, or none when it holds a `..`, which the
/// kernel resolves after the symlink before it, so its text names no
/// directory, or isn't UTF-8.
fn spelled(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let mut names = Vec::new();
    for name in text.split('/') {
        match name {
            "" | "." => {}
            ".." => return None,
            name => names.push(name),
        }
    }
    Some(format!("/{}", names.join("/")))
}

#[cfg(test)]
mod tests;
