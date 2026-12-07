//! The memo a walk resolves through when no code runs until it ends:
//! `gro policy`'s and `gro check`'s walk of a command's modules
//! ([`super::walk::ImportWalk`]) and the read of a confined run's graph
//! before its engine starts ([`super::prepass::read_graph`]).
//!
//! A performance memo, protecting nothing. A walk resolves each package
//! afresh from every directory that imports it ([`crate::resolver::PackageSearches`]
//! replays a search only from the directory that made it), so the same
//! directories' modes and the same paths' lookups are asked again and again:
//! each importer's walk up to its package scope and its project root, each
//! `node_modules` on the way, and each directory holding the package. Here
//! the first answer to each is kept for the rest of the walk, and a
//! `node_modules` found absent answers every lookup beneath it but one
//! too long for the kernel to walk ([`PATH_MAX`]).
//!
//! **Who can write while it holds.** Nothing of the run: the walk is native
//! and ends before any JS runs or any program starts, so no project code
//! can install, remove, or relink a package between two of its lookups. A
//! process outside the run can (an editor, a package manager run beside it):
//! that is outside the threat model, the staleness `PackageSearches` already
//! states for a search replayed from one directory, here for a lookup
//! replayed from another.
//!
//! **Why never in a run's resolver.** Granted code runs between a run's
//! resolutions and can write `node_modules`: a lookup kept as absent would
//! hide a package the code installs later from every importer that asks
//! after. The memo is reachable only through [`WalkMemo::resolve_into`],
//! which grants no builtin (it resolves with no authority) and builds no
//! refusal's message ([`Unshown`]), so its answers can't stand in for a
//! run loader's, which checks each builtin against its authority and
//! rethrows each refusal's message to JS (`Loader::resolve_reached`), so
//! a run's loader can't use it without changing its types. That holds by
//! the method's type, a guardrail against reusing it by mistake: any
//! module under `loader` can make a `WalkMemo`.
//!
//! **The holder check.** It keeps answers, never a whole search: each
//! resolution still runs its own walks and its own `check_holders`, whose
//! skip set is its importer's directories up to its project root. Every
//! directory that check skips was checked by that importer's own walk, in
//! the same walk's window, through the memo or not. Replaying another
//! importer's search would not hold: a package root linked beside one
//! importer's project is held by directories that importer's walk checked
//! and another's never did.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use url::Url;

use super::graph::{Graph, Reach, Reached};
use super::resolve::{Granting, resolve_into};
use super::{Refused, Unshown};
use crate::bootstrap::Instances;
use crate::file_id::FileId;
use crate::resolver::{Entry, ParsedPackages, SourceTree};

/// Linux's `PATH_MAX`, which counts the terminating NUL: a lookup of a path
/// this many bytes long or longer fails with `ENAMETOOLONG` before the
/// kernel walks any of it, so it fails beneath a `node_modules` known
/// absent too. A component longer than `NAME_MAX` beneath one is no such
/// case: the walk stops at the missing entry first, with `ENOENT`, or
/// `ENOTDIR` at a file.
const PATH_MAX: usize = 4096;

/// The lookups and directory modes one walk's resolutions asked for, each
/// first answer kept for the rest of the walk, as the [module doc](self)
/// says.
#[derive(Default)]
pub(super) struct WalkMemo {
    /// Each path's lookup, by the path as asked, its bytes the key, which
    /// hash in one pass where a `Path` hashes by component.
    lookups: RefCell<HashMap<OsString, Option<Entry>>>,
    /// Each directory's world-writable bit, keyed so too.
    modes: RefCell<HashMap<OsString, bool>>,
}

impl std::fmt::Debug for WalkMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WalkMemo")
            .field("lookups", &self.lookups.borrow().len())
            .field("modes", &self.modes.borrow().len())
            .finish()
    }
}

impl WalkMemo {
    /// Resolves `specifier`, imported by the module at `referrer` and
    /// reached by `reach`, into `graph`, reading `tree` through the memo:
    /// with no authority, so an import of a builtin is refused naming it,
    /// and with no refusal's message.
    pub(super) fn resolve_into(
        &self,
        graph: &mut Graph,
        tree: &impl SourceTree,
        specifier: &str,
        referrer: &str,
        reach: Reach,
    ) -> Result<Url, Refused<Unshown>> {
        resolve_into::<Unshown>(
            graph,
            Granting {
                authority: None,
                instances: Instances::default(),
            },
            &Memoized { tree, memo: self },
            specifier,
            referrer,
            Reached::Import(reach),
            false,
        )
    }

    /// Whether the lookup of `dir` was kept as finding no directory, so
    /// nothing beneath it is found: a path through a missing entry fails
    /// with `ENOENT`, and one through anything but a directory with
    /// `ENOTDIR`, each no entry.
    fn holds_nothing(&self, dir: &Path) -> bool {
        matches!(
            self.lookups.borrow().get(dir.as_os_str()),
            Some(None | Some(Entry::File { .. } | Entry::Other))
        )
    }
}

/// `tree`, its lookups and modes answered once per walk by `memo`, a
/// failure never kept, so it is asked again.
///
/// The rule beneath a `node_modules` known absent is a filesystem's: every
/// tree a walk reads through is the disk's (`DiskTree`, through `Parsing`,
/// `Boxed`, `Recorder`), where nothing beneath a missing or non-directory
/// entry is found or fails but for a path too long to walk.
struct Memoized<'a, T> {
    tree: &'a T,
    memo: &'a WalkMemo,
}

impl<T: SourceTree> SourceTree for Memoized<'_, T> {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        let node_modules = nearest_node_modules(path);
        if path.as_os_str().len() < PATH_MAX
            && node_modules.is_some_and(|dir| self.memo.holds_nothing(dir))
        {
            return Ok(None);
        }
        if let Some(entry) = self.memo.lookups.borrow().get(path.as_os_str()) {
            return Ok(entry.clone());
        }
        let entry = self.tree.lookup(path)?;
        let mut lookups = self.memo.lookups.borrow_mut();
        lookups.insert(path.as_os_str().to_owned(), entry.clone());
        // a package missing from a `node_modules`: one lookup of the
        // `node_modules` itself answers every other package's there, the
        // rule of a directory that holds no `node_modules`
        if entry.is_none()
            && let Some(dir) = node_modules
            && !lookups.contains_key(dir.as_os_str())
            && let Ok(found) = self.tree.lookup(dir)
        {
            lookups.insert(dir.as_os_str().to_owned(), found);
        }
        Ok(entry)
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        self.tree.read(path, id)
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        if let Some(writable) = self.memo.modes.borrow().get(dir.as_os_str()) {
            return Ok(*writable);
        }
        let writable = self.tree.is_world_writable(dir)?;
        self.memo
            .modes
            .borrow_mut()
            .insert(dir.as_os_str().to_owned(), writable);
        Ok(writable)
    }

    fn note_absent(&self, path: &Path) {
        self.tree.note_absent(path);
    }

    fn check_read(&self, path: &Path) -> io::Result<()> {
        self.tree.check_read(path)
    }

    fn parsed(&self) -> Option<&ParsedPackages> {
        self.tree.parsed()
    }
}

/// The nearest `node_modules` directory `path` lies beneath, if any, found
/// by its bytes, since every lookup asks.
fn nearest_node_modules(path: &Path) -> Option<&Path> {
    const SEGMENT: &[u8] = b"/node_modules/";
    let bytes = path.as_os_str().as_bytes();
    let start = bytes
        .windows(SEGMENT.len())
        .rposition(|window| window == SEGMENT)?;
    Some(Path::new(OsStr::from_bytes(
        &bytes[..start + SEGMENT.len() - 1],
    )))
}
