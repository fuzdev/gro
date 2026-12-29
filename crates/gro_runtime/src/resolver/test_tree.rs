//! A source tree in memory, for the resolver's and the loader's tests, and
//! one that logs what a test asked of it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::file_id::FileId;
use crate::resolver::{Entry, MAX_PACKAGE_JSON_SIZE, ReadRefusal, SourceTree, Stamp};

/// An in-memory tree: files by path with their contents, symlinks as a
/// map to their target, symlink loops, which fail with `ELOOP`, and the
/// world-writable directories. A directory is any path a file, a listed
/// directory, a symlink, or a loop is under. A file's identity is its place
/// in `files`: device 1, inode its index plus one.
///
/// A lookup finds the real path as the disk's does, a component at a time,
/// with no permissions, so every directory can be searched: a symlink at
/// any component, the last or one before it, is replaced
/// by its target, read from the symlink's directory when relative, and `..`
/// steps up from the real path found so far, not from the path as written.
/// So a symlink's key is a real path: one under a linked directory is never
/// reached, as on disk, where it would be inside the link's target.
#[derive(Default, Clone)]
pub struct MemoryTree {
    pub files: BTreeMap<&'static str, &'static str>,
    pub dirs: Vec<&'static str>,
    pub links: BTreeMap<&'static str, &'static str>,
    pub loops: Vec<&'static str>,
    pub world_writable: Vec<&'static str>,
}

/// The most symlinks one lookup follows before it fails with `ELOOP`, Linux's
/// `MAXSYMLINKS`.
const MAX_SYMLINKS: usize = 40;

impl SourceTree for MemoryTree {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        let Some(real_path) = self.real_path(path)? else {
            return Ok(None);
        };
        let path = real_path.to_str().unwrap();
        if let Some(id) = self.id(path) {
            let len = self.files[path].len() as u64;
            return Ok(Some(Entry::File {
                path: real_path,
                id,
                stamp: Stamp {
                    changed_secs: 0,
                    changed_nanos: 0,
                    len,
                },
            }));
        }
        Ok(self.is_dir(path).then_some(Entry::Dir(real_path)))
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        let path = path.to_str().unwrap();
        let content = self
            .files
            .get(path)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        if self.id(path) != Some(id) {
            return Err(ReadRefusal::ReplacedSinceLookup.into());
        }
        if content.len() as u64 > MAX_PACKAGE_JSON_SIZE {
            return Err(io::Error::from(io::ErrorKind::FileTooLarge));
        }
        Ok(content.as_bytes().to_vec())
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        Ok(self.world_writable.contains(&dir.to_str().unwrap()))
    }

    fn check_read(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
}

impl MemoryTree {
    /// The identity of the file at `path`, a real path, if one is there.
    pub fn id(&self, path: &str) -> Option<FileId> {
        let index = self.files.keys().position(|file| *file == path)?;
        Some(FileId {
            dev: 1,
            ino: u64::try_from(index).unwrap() + 1,
            born: None,
        })
    }

    /// Whether a directory is at `path`, a real path.
    fn is_dir(&self, path: &str) -> bool {
        let is_under = |entry: &&str| {
            entry
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/'))
                || (path == "/" && entry.starts_with('/'))
        };
        self.dirs.contains(&path)
            || self.files.keys().any(is_under)
            || self.dirs.iter().any(is_under)
            || self.links.keys().any(is_under)
            || self.loops.iter().any(is_under)
    }

    /// The real path of `path`, an absolute path, or `None` when nothing is
    /// there: when a component is missing, or a file has a component, a
    /// trailing `/`, or a trailing `/.` after it. Fails with `ELOOP` on a
    /// listed loop or past [`MAX_SYMLINKS`].
    fn real_path(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        let eloop = || io::Error::from_raw_os_error(libc::ELOOP);
        let mut real = PathBuf::from("/");
        // the components still to walk, the next last
        let mut rest: Vec<Component<'_>> = path.components().rev().collect();
        let mut followed = 0;
        while let Some(component) = rest.pop() {
            match component {
                Component::RootDir => real = PathBuf::from("/"),
                Component::CurDir => {}
                Component::ParentDir => {
                    real.pop();
                }
                Component::Normal(name) => {
                    let next = real.join(name);
                    let next_str = next.to_str().unwrap();
                    if self.loops.contains(&next_str) {
                        return Err(eloop());
                    }
                    if let Some(target) = self.links.get(next_str) {
                        followed += 1;
                        if followed > MAX_SYMLINKS {
                            return Err(eloop());
                        }
                        // read from the symlink's directory, `real` as it is
                        rest.extend(Path::new(target).components().rev());
                    } else if self.id(next_str).is_some() {
                        // a file has no components below it, not even `.`
                        if !rest.is_empty() {
                            return Ok(None);
                        }
                        real = next;
                    } else if self.is_dir(next_str) {
                        real = next;
                    } else {
                        return Ok(None);
                    }
                }
                Component::Prefix(_) => return Ok(None),
            }
        }
        // `components` drops a trailing `/` and `/.`, which still need a directory
        let raw = path.as_os_str().as_encoded_bytes();
        if (raw.ends_with(b"/") || raw.ends_with(b"/."))
            && self.id(real.to_str().unwrap()).is_some()
        {
            return Ok(None);
        }
        Ok(Some(real))
    }
}

/// What a [`LoggingTree`] was asked.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Call {
    Lookup(PathBuf),
    Read(PathBuf),
    WorldWritable(PathBuf),
}

impl Call {
    /// The path the call named.
    pub fn path(&self) -> &Path {
        match self {
            Self::Lookup(path) | Self::Read(path) | Self::WorldWritable(path) => path,
        }
    }
}

/// A [`MemoryTree`] that logs every call made of it, in order, so a test
/// can count or compare what a resolution or a load asked. A directory
/// [`LoggingTree::set_world_writable`] names is world-writable beside the
/// inner tree's, settable between resolutions.
pub struct LoggingTree {
    pub tree: MemoryTree,
    calls: RefCell<Vec<Call>>,
    world_writable: Cell<Option<&'static str>>,
}

impl LoggingTree {
    pub fn new(tree: MemoryTree) -> Self {
        Self {
            tree,
            calls: RefCell::default(),
            world_writable: Cell::new(None),
        }
    }

    /// The calls since the last take, clearing the log.
    pub fn take(&self) -> Vec<Call> {
        self.calls.take()
    }

    /// The path of each call logged, of any kind.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.calls
            .borrow()
            .iter()
            .map(|call| call.path().to_owned())
            .collect()
    }

    /// The path of each read logged.
    pub fn reads(&self) -> Vec<PathBuf> {
        self.calls
            .borrow()
            .iter()
            .filter_map(|call| match call {
                Call::Read(path) => Some(path.clone()),
                Call::Lookup(_) | Call::WorldWritable(_) => None,
            })
            .collect()
    }

    /// Makes `dir` world-writable beside the inner tree's directories, or
    /// none with `None`.
    pub fn set_world_writable(&self, dir: Option<&'static str>) {
        self.world_writable.set(dir);
    }
}

impl SourceTree for LoggingTree {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        self.calls.borrow_mut().push(Call::Lookup(path.to_owned()));
        self.tree.lookup(path)
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        self.calls.borrow_mut().push(Call::Read(path.to_owned()));
        self.tree.read(path, id)
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        self.calls
            .borrow_mut()
            .push(Call::WorldWritable(dir.to_owned()));
        Ok(self
            .world_writable
            .get()
            .is_some_and(|extra| dir == Path::new(extra))
            || self.tree.is_world_writable(dir)?)
    }

    fn check_read(&self, path: &Path) -> io::Result<()> {
        self.tree.check_read(path)
    }
}
