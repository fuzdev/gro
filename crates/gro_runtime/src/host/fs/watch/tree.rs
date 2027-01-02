//! The directories a watch covers, each with the kernel's watch on it, and what
//! the kernel's events tell of them.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use gro_sys::beneath::{self, FileKind, FinalLink, Links, OpenAs};
use gro_sys::inotify::{Change, Event, Inotify, WatchId};

use super::super::reads::escaped;
use super::super::{join, sys};
use super::queue::{Queue, WatchEvent};

/// What one read takes of the kernel's queue.
const READ_BYTES: usize = 64 * 1024;

/// How many of the kernel's events are held not yet taken, as many as its own queue
/// holds by default (`fs.inotify.max_queued_events`).
const MAX_UNTAKEN: usize = 16_384;

/// How many times a directory is opened again when something on its path left as it
/// was walked.
const LEFT_RETRIES: usize = 8;

/// What a failure says past the user's limits, where the OS's own text reads as a
/// full disk, or as the process's limit of open files.
const NO_WATCH_LEFT: &str =
    "the user's limit of inotify watches, `fs.inotify.max_user_watches`, is reached";
const NO_INSTANCE_LEFT: &str =
    "the user's limit of inotify instances, `fs.inotify.max_user_instances`, is reached";
/// What a `rescan` of the watched directory's own mount beneath it says.
const MOUNTED_BENEATH: &str = "the watched directory is mounted here too, and watched once";

/// What a `rescan` of a directory holding the watched one says, mounted beneath it.
const HOLDER_BENEATH: &str =
    "a directory holding the watched one is mounted here too, and isn't watched here";

/// What a `rescan` of a directory mounted at two paths of the tree says, at the
/// second.
const MOUNTED_TWICE: &str = "the directory here is mounted at another path too, and watched there";

/// Why a watch ended on its own.
#[derive(Debug)]
pub enum Ended {
    /// The directory is gone from its path.
    Gone,
    /// It couldn't be watched, or the kernel's events couldn't be read.
    Failed(io::Error),
}

/// A directory whose going from where it is takes the watched one from its path:
/// the watched one, or one holding it.
#[derive(Debug)]
struct Link {
    dir: OwnedFd,
    /// Its name in the directory holding it.
    name: String,
}

impl Link {
    /// Whether the entry of its name beside it is it, and so too where what's
    /// there can't be read.
    fn is_in_place(&self) -> bool {
        let fd = self.dir.as_raw_fd();
        let Ok(held) = std::fs::metadata(format!("/proc/self/fd/{fd}")) else {
            return true;
        };
        match std::fs::symlink_metadata(format!("/proc/self/fd/{fd}/../{}", self.name)) {
            Ok(there) => (there.dev(), there.ino()) == (held.dev(), held.ino()),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        }
    }
}

/// A directory watched.
#[derive(Debug)]
struct Watched {
    /// Its path beneath the watched one's.
    path: String,
    /// The entries the program could know of, each with whether it's a directory:
    /// what tells an entry found by a listing from one made since, and a file
    /// replaced from one made.
    known: HashMap<Box<str>, bool>,
    arrived: Arrived,
}

/// The entry last moved into a directory, which an exchange tells of before it tells
/// that the other left. Both are told while its directories are locked, so nothing
/// comes between them in either.
#[derive(Debug)]
enum Arrived {
    /// Nothing of its entries is told yet. Its watch can have come between an
    /// exchange's two moves, so one that left first may have another in its place.
    Untold,
    Entry(Box<str>),
    /// Another was moved, made, or removed since.
    Nothing,
}

/// The directories watched.
#[derive(Debug)]
pub struct Tree {
    /// The watched directory itself.
    dir: OwnedFd,
    /// Its handle's root, and its path beneath it.
    handle: (OwnedFd, String),
    /// It and the directories holding it, up to its handle's root.
    links: Vec<Link>,
    recursive: bool,
    /// The watch of `dir`.
    root: WatchId,
    /// The watch of the directory holding each of `links`, by its place there.
    holders: Vec<(WatchId, usize)>,
    dirs: HashMap<WatchId, Watched>,
    /// Each of `dirs`' watches by its path, in order, so those beneath one are
    /// found.
    watches: BTreeMap<String, WatchId>,
    /// The kernel's events read and not yet taken, in order.
    untaken: VecDeque<Event>,
}

impl Tree {
    /// The tree on the directory at `beneath` the handle's root `root`, its
    /// absolute path `path`, none of it watched yet.
    pub fn open(root: &OwnedFd, beneath: &str, path: &str, recursive: bool) -> io::Result<Self> {
        let dir = sys::open_handle_dir(root, beneath)?;
        let mut links = Vec::new();
        let (mut at, mut named) = (beneath, path);
        loop {
            let (holder, name) = named.rsplit_once('/').unwrap_or(("", named));
            let link = Link {
                dir: sys::open_handle_dir(root, at)?,
                name: name.to_owned(),
            };
            if at.is_empty() {
                // a root moved since the run opened it keeps its handles, and no
                // entry where it was says anything of it
                if link.is_in_place() {
                    links.push(link);
                }
                break;
            }
            links.push(link);
            at = at.rsplit_once('/').map_or("", |(holder, _)| holder);
            named = holder;
        }
        Ok(Self {
            dir,
            handle: (root.try_clone()?, beneath.to_owned()),
            links,
            recursive,
            root: 0,
            holders: Vec::new(),
            dirs: HashMap::new(),
            watches: BTreeMap::new(),
            untaken: VecDeque::new(),
        })
    }

    /// An empty queue, its failure naming the limit when it's the user's.
    fn queue(&self) -> io::Result<Inotify> {
        Inotify::new().map_err(|error| match error.raw_os_error() {
            // the process's own limit refuses any other descriptor too
            Some(libc::EMFILE) if self.dir.try_clone().is_ok() => {
                io::Error::other(NO_INSTANCE_LEFT)
            }
            _ => error,
        })
    }

    /// Watches it whole on a queue of its own, telling `events` of each directory
    /// it can't. What it watched before is forgotten.
    pub fn begin(&mut self, events: &mut Vec<WatchEvent>) -> Result<Inotify, Ended> {
        let inotify = self.queue().map_err(Ended::Failed)?;
        self.dirs.clear();
        self.watches.clear();
        self.untaken.clear();
        self.holders = self
            .links
            .iter()
            .enumerate()
            // one the user can't read tells nothing
            .filter_map(|(at, link)| Some((inotify.add_parent(link.dir.as_fd()).ok()?, at)))
            .collect();
        // one gone before its holder's watch was there told nothing of it
        if !self.links.iter().all(Link::is_in_place) || !self.is_reached().map_err(Ended::Failed)? {
            return Err(Ended::Gone);
        }
        self.root = add(&inotify, self.dir.as_fd()).map_err(Ended::Failed)?;
        let dirs = self
            .scan_one(&inotify, "", false, events)
            .map_err(|error| match error.kind() {
                // it's held open, and only one that's removed can't be listed for this
                io::ErrorKind::NotFound => Ended::Gone,
                _ => Ended::Failed(error),
            })?;
        self.scan(&inotify, dirs, false, events);
        Ok(inotify)
    }

    /// Whether the handle's path leads to it. Its links were each opened by a path
    /// of their own, so one swapped in between is in its place while the watched one
    /// isn't.
    ///
    /// A path that can't be read fails rather than passing for its own: the links
    /// beneath what can't be read pass too, so nothing else would tell a swap.
    fn is_reached(&self) -> io::Result<bool> {
        let (root, beneath) = &self.handle;
        match sys::open_handle_dir(root, beneath) {
            Ok(there) => Ok(is_same(there.as_fd(), self.dir.as_fd())),
            Err(error) if is_elsewhere(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Whether the directory at `path` is the one `dir` is open on.
    fn is_at(&self, path: &str, dir: BorrowedFd<'_>) -> bool {
        let at = Path::new(path);
        beneath::open(self.dir.as_fd(), at, OpenAs::Directory, Links::Refused)
            .is_ok_and(|there| is_same(there.as_fd(), dir))
    }

    /// Whether the directory that was at `path`, beneath the watched one, may have
    /// left since it was opened there, by the kernel's events not yet taken, those
    /// waiting now among them.
    ///
    /// Each directory on the way to it was watched before it was opened, so a move
    /// that took it away before this was called is told by one of them. One the
    /// kernel is still making isn't told yet.
    fn may_have_left(&mut self, inotify: &Inotify, path: &str) -> io::Result<bool> {
        if !self.untaken.contains(&Event::Overflow) {
            self.untaken.extend(inotify.waiting()?);
            if self.untaken.len() > MAX_UNTAKEN {
                // as the kernel's own queue drops what's past its length
                self.untaken.clear();
                self.untaken.push_back(Event::Overflow);
            }
        }
        let is_held = path
            .match_indices('/')
            .all(|(at, _)| self.watches.contains_key(&path[..at]));
        Ok(!is_held
            || self
                .untaken
                .iter()
                .any(|event| self.takes_away(event, path)))
    }

    /// Whether `event` is of what was at `path`, beneath the watched directory,
    /// leaving it, or another being put there, or can't be told from one.
    fn takes_away(&self, event: &Event, path: &str) -> bool {
        match event {
            Event::Overflow => true,
            Event::Entry {
                watch,
                change,
                moved,
                name,
                ..
            } => {
                let leads_there = |held: &Watched| {
                    let beneath = if held.path.is_empty() {
                        Some(path)
                    } else {
                        path.strip_prefix(&*held.path)
                            .and_then(|rest| rest.strip_prefix('/'))
                    };
                    beneath.is_some_and(|rest| {
                        rest.as_bytes()
                            .strip_prefix(name.as_bytes())
                            .is_some_and(|rest| matches!(rest, [] | [b'/', ..]))
                    })
                };
                (*change == Change::Removed || *moved)
                    && (self.is_holder(*watch, name)
                        || self.dirs.get(watch).is_some_and(leads_there))
            }
            Event::Ended(_) | Event::Unmounted(_) | Event::SelfGone(_) => false,
        }
    }

    /// Whether the entry `name` of `watch`'s directory is the watched one, or one
    /// holding it.
    fn is_holder(&self, watch: WatchId, name: &OsStr) -> bool {
        self.holders.iter().any(|&(holder, at)| {
            holder == watch && self.links.get(at).is_some_and(|link| name == &*link.name)
        })
    }

    /// Watches the directories at `paths`, then those beneath them, telling
    /// `events` of each entry found when `is_new` says the program knows of none,
    /// and of each directory it can't watch.
    fn scan(
        &mut self,
        inotify: &Inotify,
        mut paths: Vec<String>,
        is_new: bool,
        events: &mut Vec<WatchEvent>,
    ) {
        while let Some(path) = paths.pop() {
            match self.scan_one(inotify, &path, is_new, events) {
                Ok(dirs) => paths.extend(dirs),
                // gone or replaced since it was found, which the events of the
                // directory holding it tell
                Err(error) if is_elsewhere(&error) => {}
                Err(error) => events.push(WatchEvent::unwatched(path, &error)),
            }
        }
    }

    /// [`Tree::scan`] of the one directory at `path`: the directories in it to go
    /// on to.
    ///
    /// One that left as its path was walked is opened again: a directory moved is
    /// gone, which the directory holding it tells, and a filesystem unmounted, which
    /// nothing may tell, leaves another directory there to watch.
    fn scan_one(
        &mut self,
        inotify: &Inotify,
        path: &str,
        is_new: bool,
        events: &mut Vec<WatchEvent>,
    ) -> io::Result<Vec<String>> {
        let at = Path::new(if path.is_empty() { "." } else { path });
        let open = || beneath::open(self.dir.as_fd(), at, OpenAs::Directory, Links::Refused);
        let mut dir = open();
        for _ in 0..LEFT_RETRIES {
            if !dir.as_ref().is_err_and(sys::is_escape) {
                break;
            }
            dir = open();
        }
        let dir = dir?;
        self.scan_opened(inotify, path, &dir, is_new, events)
    }

    /// [`Tree::scan_one`] of `dir`, opened at `path`, which may have moved since.
    ///
    /// It's watched before it's listed, so what's made in it meanwhile is found
    /// one way or the other.
    ///
    /// A live watch never takes another path. The kernel's queue is in order, so a
    /// watch added here is let go by the event of its directory leaving before any
    /// event of what's made in it outside is taken, but for what's made between the
    /// move and the kernel's telling of it. One the scan finds at another
    /// path than its own was moved since, by events not yet taken, and may have been
    /// outside the handle on the way: under the new path, what was made in it there
    /// would be told as if it were inside. So it's ended with those beneath it, its
    /// queued events naming no watch held, and the directory gets a new one.
    ///
    /// What a listing finds is told only of a directory still there, since one that
    /// left holds what was made in it outside. One that left is as one gone before:
    /// the events of its leaving, and of its coming back, tell of it.
    fn scan_opened(
        &mut self,
        inotify: &Inotify,
        path: &str,
        dir: &OwnedFd,
        is_new: bool,
        events: &mut Vec<WatchEvent>,
    ) -> io::Result<Vec<String>> {
        let mut watch = add(inotify, dir.as_fd())?;
        if watch == self.root && !path.is_empty() {
            // the watched directory mounted beneath itself, whose one watch names
            // its entries by its own path
            return Err(io::Error::other(MOUNTED_BENEATH));
        }
        if !path.is_empty() && self.holders.iter().any(|&(holder, _)| holder == watch) {
            // its one watch is what tells that the watched one left, so it's never
            // one to end with a path beneath
            return Err(io::Error::other(HOLDER_BENEATH));
        }
        let before = self.dirs.get(&watch).map(|held| held.path.clone());
        if let Some(before) = before.filter(|before| before != path) {
            if self.is_at(&before, dir.as_fd()) {
                // or it was moved back there since it was opened here
                return if self.may_have_left(inotify, path)? {
                    Ok(Vec::new())
                } else {
                    Err(io::Error::other(MOUNTED_TWICE))
                };
            }
            self.release(inotify, &before);
            watch = add(inotify, dir.as_fd())?;
        }
        if !self.hold(inotify, watch, path) {
            return Ok(Vec::new());
        }
        let mut dirs = Vec::new();
        let mut found = Vec::new();
        let mut known = HashMap::new();
        let mut has_unnamed = false;
        let mut unnamed_dir = None;
        let entries = match beneath::read_dir(dir.as_fd(), Path::new(".")) {
            Ok(entries) => entries,
            Err(error) => {
                // told of as unwatched, so nothing of it is told after
                self.release(inotify, path);
                return Err(error);
            }
        };
        for entry in entries {
            let is_directory = is_directory(dir.as_fd(), Path::new(&entry.name), entry.kind);
            let name = match entry.name.into_string() {
                Ok(name) => name,
                Err(name) => {
                    // one the program can't be told of, and a directory that can't be
                    // watched for it
                    has_unnamed |= is_new;
                    if is_directory && self.recursive {
                        unnamed_dir.get_or_insert(name);
                    }
                    continue;
                }
            };
            let path = join_relative(path, &name);
            known.insert(name.into_boxed_str(), is_directory);
            if is_directory && self.recursive {
                dirs.push(path.clone());
            }
            if is_new {
                found.push(WatchEvent::Change {
                    change: Change::Added,
                    path,
                    is_directory,
                });
            }
        }
        if let Some(name) = unnamed_dir {
            found.push(unnamed(path.to_owned(), &name));
        } else if has_unnamed {
            found.push(WatchEvent::missed(path.to_owned()));
        }
        // one with nothing to tell of is left to the events to come
        if !found.is_empty() {
            let has_left = self.may_have_left(inotify, path);
            if !matches!(has_left, Ok(false)) {
                self.release(inotify, path);
                return has_left.map(|_| Vec::new());
            }
            events.append(&mut found);
        }
        if let Some(watched) = self.dirs.get_mut(&watch) {
            watched.known = known;
        }
        Ok(dirs)
    }

    /// Holds `watch`, which has no other path, as the one on the directory at
    /// `path`, `false` when it is already, and so was scanned. Any other at `path`
    /// is let go.
    fn hold(&mut self, inotify: &Inotify, watch: WatchId, path: &str) -> bool {
        if self.dirs.get(&watch).is_some_and(|held| held.path == path) {
            return false;
        }
        if !path.is_empty() {
            self.release(inotify, path);
        }
        let watched = Watched {
            path: path.to_owned(),
            known: HashMap::new(),
            arrived: Arrived::Untold,
        };
        self.dirs.insert(watch, watched);
        self.watches.insert(path.to_owned(), watch);
        true
    }

    /// Ends the watches of the directory at `path` and those beneath it.
    fn release(&mut self, inotify: &Inotify, path: &str) {
        let beneath = format!("{path}/");
        let mut ended: Vec<String> = self
            .watches
            .range(beneath.clone()..)
            .map(|(held, _)| held)
            .take_while(|held| held.starts_with(&beneath))
            .cloned()
            .collect();
        ended.push(path.to_owned());
        for path in ended {
            if let Some(watch) = self.watches.remove(&path) {
                self.dirs.remove(&watch);
                inotify.remove(watch);
            }
        }
    }

    /// Takes `event`, its directories watched or let go, telling `events` of what
    /// the program didn't know. An event older than a listing that saw past it
    /// changes what's known as it did the directory, so the last one leaves it
    /// right.
    fn take(
        &mut self,
        inotify: &Inotify,
        event: Event,
        events: &mut Vec<WatchEvent>,
    ) -> Result<(), Ended> {
        match event {
            Event::Ended(watch) | Event::Unmounted(watch) | Event::SelfGone(watch)
                if watch == self.root =>
            {
                Err(Ended::Gone)
            }
            // the directory holding one that left tells where it went, and the
            // reader of a queue that overflowed begins again
            Event::SelfGone(_) | Event::Overflow => Ok(()),
            Event::Ended(watch) => {
                if let Some(watched) = self.dirs.remove(&watch) {
                    self.watches.remove(&watched.path);
                }
                Ok(())
            }
            Event::Unmounted(watch) => {
                // what's at its path now is another directory, which no event tells
                if let Some(watched) = self.dirs.get(&watch) {
                    let path = watched.path.clone();
                    self.release(inotify, &path);
                    let before = events.len();
                    self.scan(inotify, vec![path.clone()], false, events);
                    // told once, with why it isn't watched when it isn't
                    let is_told = events.iter().skip(before).any(
                        |event| matches!(event, WatchEvent::Rescan { path: at, .. } if *at == path),
                    );
                    if !is_told {
                        events.insert(before, WatchEvent::missed(path));
                    }
                }
                Ok(())
            }
            Event::Entry {
                watch,
                change,
                moved,
                name,
                is_directory,
            } => {
                if (change == Change::Removed || moved) && self.is_holder(watch, &name) {
                    return Err(Ended::Gone);
                }
                let Some(watched) = self.dirs.get_mut(&watch) else {
                    return Ok(());
                };
                let name = match name.into_string() {
                    Ok(name) => name,
                    Err(name) => {
                        let path = watched.path.clone();
                        let is_unwatched =
                            is_directory && self.recursive && change == Change::Added;
                        events.push(if is_unwatched {
                            unnamed(path, &name)
                        } else {
                            WatchEvent::missed(path)
                        });
                        return Ok(());
                    }
                };
                let path = join_relative(&watched.path, &name);
                let tell = |change, path, is_directory| WatchEvent::Change {
                    change,
                    path,
                    is_directory,
                };
                match change {
                    Change::Updated => {
                        // a directory's own changes are its entries'
                        if !is_directory && watched.known.get(name.as_str()) == Some(&false) {
                            events.push(tell(Change::Updated, path, false));
                        }
                    }
                    Change::Removed => {
                        let arrived = std::mem::replace(&mut watched.arrived, Arrived::Nothing);
                        let has_arrived = match arrived {
                            Arrived::Untold => true,
                            Arrived::Entry(entry) => *entry == *name,
                            Arrived::Nothing => false,
                        };
                        if let Some(was_directory) = watched.known.remove(name.as_str()) {
                            let holder = watched.path.clone();
                            self.release(inotify, &path);
                            events.push(tell(Change::Removed, path.clone(), was_directory));
                            // an exchange tells of what left after what came in its place,
                            // as two moves in turn do, which leave nothing there
                            if moved
                                && has_arrived
                                && let Some(is_directory) = self.kind_at(&holder, &name)
                            {
                                if let Some(watched) = self.dirs.get_mut(&watch) {
                                    watched.known.insert(name.into_boxed_str(), is_directory);
                                }
                                events.push(tell(Change::Added, path.clone(), is_directory));
                                if is_directory && self.recursive {
                                    self.scan(inotify, vec![path], true, events);
                                }
                            }
                        }
                    }
                    Change::Added => {
                        watched.arrived = if moved {
                            Arrived::Entry(name.as_str().into())
                        } else {
                            Arrived::Nothing
                        };
                        match watched.known.insert(name.into_boxed_str(), is_directory) {
                            // a listing found it before its event came
                            Some(was_directory) if was_directory == is_directory && !moved => {
                                return Ok(());
                            }
                            // a rename over a file, as an atomic save is
                            Some(false) if !is_directory => {
                                events.push(tell(Change::Updated, path, false));
                                return Ok(());
                            }
                            Some(was_directory) => {
                                self.release(inotify, &path);
                                events.push(tell(Change::Removed, path.clone(), was_directory));
                            }
                            None => {}
                        }
                        events.push(tell(Change::Added, path.clone(), is_directory));
                        if is_directory && self.recursive {
                            self.scan(inotify, vec![path], true, events);
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// Whether the entry `name` of the directory at `holder` is a directory, none
    /// where there's no such entry.
    fn kind_at(&self, holder: &str, name: &str) -> Option<bool> {
        let at = Path::new(if holder.is_empty() { "." } else { holder });
        let dir = beneath::open(self.dir.as_fd(), at, OpenAs::Directory, Links::Refused).ok()?;
        let stat = beneath::stat(dir.as_fd(), Path::new(name), FinalLink::Keep).ok()?;
        Some(stat.kind == FileKind::Directory)
    }

    /// The watch's work, on the queue [`Tree::begin`] made, until it ends on its
    /// own: each of the kernel's events told to `queue`.
    pub async fn run(mut self, inotify: &mut Option<Inotify>, queue: &Queue) -> Ended {
        let mut buffer = vec![0; READ_BYTES];
        loop {
            if let Some(inotify) = inotify
                && let Err(ended) = self.read(inotify, &mut buffer, queue).await
            {
                return ended;
            }
            // the directories made in what was lost have no watch, so all begin
            // again, on a new queue: each watch ended on the old would be one more
            // event there
            drop(inotify.take());
            let mut events = vec![WatchEvent::missed(String::new())];
            match self.begin(&mut events) {
                Ok(begun) => *inotify = Some(begun),
                Err(ended) => return ended,
            }
            for event in events {
                queue.push(event);
            }
        }
    }

    /// [`Tree::run`] of one of the kernel's queues, until it overflows.
    async fn read(
        &mut self,
        inotify: &Inotify,
        buffer: &mut [u8],
        queue: &Queue,
    ) -> Result<(), Ended> {
        loop {
            // those held as it begins, since a scan reads more of them
            for _ in 0..self.untaken.len() {
                let Some(event) = self.untaken.pop_front() else {
                    break;
                };
                if event == Event::Overflow {
                    return Ok(());
                }
                let mut events = Vec::new();
                let taken = self.take(inotify, event, &mut events);
                for event in events {
                    queue.push(event);
                }
                taken?;
            }
            // a stream of events leaves the program its turns
            tokio::task::yield_now().await;
            if self.untaken.is_empty() {
                let read = inotify.read(buffer).await.map_err(Ended::Failed)?;
                self.untaken.extend(read);
            }
        }
    }
}

/// Watches `dir`, its failure naming the limit when it's the user's.
fn add(inotify: &Inotify, dir: BorrowedFd<'_>) -> io::Result<WatchId> {
    inotify
        .add(dir)
        .map_err(|error| match error.raw_os_error() {
            Some(libc::ENOSPC) => io::Error::other(NO_WATCH_LEFT),
            _ => error,
        })
}

/// Whether `error` is of a directory that isn't at the path it was opened by: gone,
/// replaced, or moved or unmounted from beneath as its path was walked, which the
/// kernel calls an escape, and which nothing else here is, no path holding a `..`
/// and every symlink refused.
fn is_elsewhere(error: &io::Error) -> bool {
    sys::is_escape(error)
        || matches!(
            error.raw_os_error(),
            Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP)
        )
}

/// Whether `a` and `b` are open on one directory.
fn is_same(a: BorrowedFd<'_>, b: BorrowedFd<'_>) -> bool {
    let of = |fd: BorrowedFd<'_>| {
        std::fs::metadata(format!("/proc/self/fd/{}", fd.as_raw_fd()))
            .map(|stat| (stat.dev(), stat.ino()))
    };
    matches!((of(a), of(b)), (Ok(a), Ok(b)) if a == b)
}

/// The `rescan` of the directory at `path`, which holds one that can't be watched
/// for its `name`, not UTF-8.
fn unnamed(path: String, name: &OsStr) -> WatchEvent {
    let name = escaped(name.as_bytes());
    let why = format!("it holds a directory named {name}, which isn't UTF-8 and so isn't watched");
    WatchEvent::unwatched(path, &io::Error::other(why))
}

/// Whether the entry `name` of `dir`, which lists it as `listed`, is a directory,
/// asked of a filesystem that doesn't list kinds.
fn is_directory(dir: BorrowedFd<'_>, name: &Path, listed: Option<FileKind>) -> bool {
    let kind = listed.or_else(|| {
        beneath::stat(dir, name, FinalLink::Keep)
            .ok()
            .map(|stat| stat.kind)
    });
    kind == Some(FileKind::Directory)
}

/// The path of the entry `name` of the directory at `dir`, each beneath the
/// watched one.
fn join_relative(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        join(dir, name)
    }
}

#[cfg(test)]
mod tests;
