//! The machine's acceptance store: what the owner of this machine accepted
//! for each project, which no file of a project can grant itself.
//!
//! One file, [`STORE_FILE`], in the store's directory ([`store_dir`]):
//! `$XDG_STATE_HOME/gro`, where that variable is an absolute path, else
//! `$HOME/.local/state/gro`, `HOME` taken from the environment as the
//! embedder passes it, so a test points it at a fixture. Its shape, unknown
//! fields refused at every level:
//!
//! ```json
//! {"projects": [{"root": "/real/path", "handle": "1:…", "read": ["/real/root"]}]}
//! ```
//!
//! A project is keyed by its root's real path and its root directory's file
//! handle ([`ProjectKey`], `gro_sys::file_handle`), both matched: the
//! handle changes when the directory is removed and made again at that
//! path (a fresh clone), so a re-made project is asked again, and stays
//! when it moves, while its path doesn't, so a moved one is asked again
//! too. `read` lists the directories outside the project the run's box may
//! read, each by its real path, matched exactly (`confine::acceptance`).
//!
//! **Reading** ([`read_store`]) takes the policy file's care: opened without
//! following a symlink at its name and without blocking, read only where
//! that finds a regular file with one link, owned by the process's
//! effective user, writable by no group or other user, of at most
//! [`MAX_STORE_SIZE`], in a directory that isn't world-writable; no file
//! there is an empty store. Reading takes no lock: a write replaces the
//! file whole, by rename, and a read whose file was replaced as it read it
//! (its link count 0) opens the store again.
//!
//! **Writing** ([`update_store`]) makes the directory where it's missing,
//! mode `0700`, refuses one another user owns or a group or other user can
//! write, then under an exclusive `flock` on [`LOCK_FILE`] beside the store
//! (a file that stays, so every writer locks the same one) reads the store,
//! changes it, and writes it to [`TEMP_FILE`] (mode `0600`, made fresh),
//! syncs it, renames it over the store, and syncs the directory.
//!
//! Kind: the store is the input of a boundary, the acceptance check before
//! the run's box (`confine::acceptance`), whose adversary is a project's
//! committed links and each linked package's own. It is defeated by
//! whoever writes it: whoever accepts, and a command that runs unconfined
//! (an install, `gro dev`, `-A`, a run on the Node gro, an editor or a
//! shell), whose write persists across projects; no boxed run writes it,
//! since a run whose box would let it is refused (`confine::acceptance`'s
//! hold-out). Reading it tells only which paths are accepted.

use std::ffi::OsStr;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::fd::AsFd as _;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use gro_sys::file_handle::{FileHandleError, file_handle};
use serde::{Deserialize, Serialize};

/// The store's directory's name, in the state directory.
pub const STORE_DIR_NAME: &str = "gro";

/// The store's file, in its directory.
pub const STORE_FILE: &str = "accepted.json";

/// The file every write locks, beside the store.
pub const LOCK_FILE: &str = "accepted.lock";

/// The file a write writes before renaming it over the store.
pub const TEMP_FILE: &str = "accepted.json.tmp";

/// The most bytes the store may hold.
pub const MAX_STORE_SIZE: u64 = 4 * 1024 * 1024;

/// The store's directory: `xdg_state_home`'s `gro` where it's an absolute
/// path, else `home`'s `.local/state/gro` where that is; none where
/// neither is.
pub fn store_dir(home: Option<&OsStr>, xdg_state_home: Option<&OsStr>) -> Option<PathBuf> {
    let absolute =
        |value: Option<&OsStr>| value.map(PathBuf::from).filter(|path| path.is_absolute());
    absolute(xdg_state_home)
        .or_else(|| absolute(home).map(|home| home.join(".local/state")))
        .map(|state| state.join(STORE_DIR_NAME))
}

/// `dir`, an absolute path, as a real path: its nearest ancestor that
/// exists resolved, the rest joined beneath it as written, so a directory
/// not made yet compares with real paths where it would be made.
pub fn real_store_dir(dir: &Path) -> PathBuf {
    let mut rest = Vec::new();
    for ancestor in dir.ancestors() {
        if let Ok(real) = std::fs::canonicalize(ancestor) {
            return rest
                .iter()
                .rev()
                .fold(real, |path: PathBuf, name: &&OsStr| path.join(name));
        }
        if let Some(name) = ancestor.file_name() {
            rest.push(name);
        }
    }
    dir.to_owned()
}

/// The store: each project's acceptances.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    /// The projects, each once by its key.
    pub projects: Vec<AcceptedProject>,
}

/// What the store accepts for one project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptedProject {
    /// The project's root, its real path.
    pub root: String,
    /// Its root directory's file handle, as [`gro_sys::file_handle::FileHandle`]
    /// prints it.
    pub handle: String,
    /// The directories outside it its run's box may read, each by its real
    /// path.
    pub read: Vec<String>,
}

/// A project as the store keys it: its root's real path and its root
/// directory's file handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectKey {
    /// The root's real path.
    pub root: String,
    /// The root directory's file handle, printed.
    pub handle: String,
}

/// Why a project's key can't be read.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// Its root's path isn't UTF-8, which the store can't hold.
    #[error("its path isn't UTF-8, which the store can't hold")]
    NotUtf8,
    /// Its root couldn't be opened.
    #[error("it can't be opened: {0}")]
    Open(io::Error),
    /// Its root's file handle couldn't be read.
    #[error("{0}")]
    Handle(FileHandleError),
}

impl KeyError {
    /// Whether it's the caller's to change, not a failure: a path that
    /// isn't UTF-8, a filesystem that makes no handle.
    pub const fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::NotUtf8 | Self::Handle(FileHandleError::Unsupported(_))
        )
    }
}

/// The key of the project whose root is `root`, a real path.
///
/// # Errors
///
/// Returns why it can't be read: the path isn't UTF-8, the root can't be
/// opened as a directory, or its filesystem makes no handle.
pub fn project_key(root: &Path) -> Result<ProjectKey, KeyError> {
    let path = root.to_str().ok_or(KeyError::NotUtf8)?;
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)
        .map_err(KeyError::Open)?;
    let handle = file_handle(dir.as_fd()).map_err(KeyError::Handle)?;
    Ok(ProjectKey {
        root: path.to_owned(),
        handle: handle.to_string(),
    })
}

impl Store {
    /// The acceptances of the project `key` names, by its path and handle
    /// both.
    pub fn project(&self, key: &ProjectKey) -> Option<&AcceptedProject> {
        self.projects
            .iter()
            .find(|project| project.root == key.root && project.handle == key.handle)
    }

    /// Whether the project `key` names may read `dir`, a real path: it's in
    /// the project's `read`, exactly.
    pub fn accepts_read(&self, key: &ProjectKey, dir: &Path) -> bool {
        dir.to_str().is_some_and(|dir| {
            self.project(key)
                .is_some_and(|project| project.read.iter().any(|read| read == dir))
        })
    }

    /// Accepts `dirs`, real paths, for the project `key` names, adding each
    /// not there to its `read`; an entry for its path with another handle,
    /// a project made again since, is dropped first, its acceptances with
    /// it.
    pub fn accept_read(&mut self, key: &ProjectKey, dirs: &[String]) {
        self.projects
            .retain(|project| project.root != key.root || project.handle == key.handle);
        let index = if let Some(index) = self
            .projects
            .iter()
            .position(|project| project.handle == key.handle && project.root == key.root)
        {
            index
        } else {
            self.projects.push(AcceptedProject {
                root: key.root.clone(),
                handle: key.handle.clone(),
                read: Vec::new(),
            });
            self.projects.len() - 1
        };
        let project = &mut self.projects[index];
        for dir in dirs {
            if !project.read.contains(dir) {
                project.read.push(dir.clone());
            }
        }
    }

    /// Drops every entry for the project at `root`, a real path, whatever
    /// its handle, returning whether there was one.
    pub fn revoke(&mut self, root: &str) -> bool {
        let before = self.projects.len();
        self.projects.retain(|project| project.root != root);
        self.projects.len() != before
    }
}

/// Why the store can't be read or written.
#[derive(Debug, thiserror::Error)]
#[error("this machine's acceptance store, {}: {fault}", path.display())]
pub struct StoreError {
    /// The file or directory it's about.
    pub path: PathBuf,
    /// What's wrong.
    pub fault: StoreFault,
}

impl StoreError {
    /// Whether it's the caller's to change, not a failure to read or write:
    /// a file with no link left after a read's retries is one, since writes
    /// kept replacing it.
    pub const fn is_refusal(&self) -> bool {
        !matches!(
            self.fault,
            StoreFault::Unreadable(_) | StoreFault::Write(_) | StoreFault::ZeroLinks
        )
    }
}

/// What's wrong with the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreFault {
    /// It's a symlink.
    #[error("it's a symlink, which the store can't be")]
    Symlink,
    /// It isn't a regular file.
    #[error("it isn't a regular file")]
    NotAFile,
    /// It has more than one link, so another name may write it.
    #[error("it has more than one link")]
    Linked,
    /// It has no link left, each time it was opened: writes kept replacing
    /// it as it was read.
    #[error("it has no link")]
    ZeroLinks,
    /// Another user owns it.
    #[error("another user owns it")]
    NotOwned,
    /// A group or other user can write it.
    #[error("a group or other user can write it")]
    Writable,
    /// The directory holding it is world-writable.
    #[error("the directory holding it is world-writable")]
    WorldWritableDir,
    /// It's over [`MAX_STORE_SIZE`].
    #[error("it's larger than {} MiB, the most the store may be", MAX_STORE_SIZE / (1024 * 1024))]
    TooLarge,
    /// It isn't the store's JSON.
    #[error("it isn't the store's JSON: {0}")]
    Parse(serde_json::Error),
    /// It couldn't be read.
    #[error("it can't be read: {0}")]
    Unreadable(io::Error),
    /// It couldn't be written.
    #[error("it can't be written: {0}")]
    Write(io::Error),
}

/// Reads the store in `dir`, as the [module doc](self) says: an empty one
/// where there's no file.
///
/// # Errors
///
/// Returns why a file that's there isn't one the store reads
/// ([`StoreFault`]).
pub fn read_store(dir: &Path) -> Result<Store, StoreError> {
    let path = dir.join(STORE_FILE);
    let fail = |fault| StoreError {
        path: path.clone(),
        fault,
    };
    let Some(bytes) = read_file(&path, dir).map_err(fail)? else {
        return Ok(Store::default());
    };
    serde_json::from_slice(&bytes).map_err(|error| fail(StoreFault::Parse(error)))
}

/// How many times a read opens the store again when the file it opened
/// was replaced as it was read.
const REPLACED_RETRIES: usize = 8;

/// The store's bytes at `path`, in the directory `dir`, `None` where
/// there's no file: opened again where the file it opened has no link left,
/// a write having renamed a new store over it meanwhile, at most
/// [`REPLACED_RETRIES`] times.
fn read_file(path: &Path, dir: &Path) -> Result<Option<Vec<u8>>, StoreFault> {
    let mut retries = 0;
    loop {
        match read_file_once(path, dir) {
            Err(StoreFault::ZeroLinks) if retries < REPLACED_RETRIES => retries += 1,
            read => return read,
        }
    }
}

/// [`read_file`]'s one open and read.
fn read_file_once(path: &Path, dir: &Path) -> Result<Option<Vec<u8>>, StoreFault> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return Err(StoreFault::Symlink);
        }
        // a socket, or a device with no driver
        Err(error) if error.raw_os_error() == Some(libc::ENXIO) => {
            return Err(StoreFault::NotAFile);
        }
        Err(error) => return Err(StoreFault::Unreadable(error)),
    };
    let metadata = file.metadata().map_err(StoreFault::Unreadable)?;
    if !metadata.is_file() {
        return Err(StoreFault::NotAFile);
    }
    match metadata.nlink() {
        1 => {}
        0 => return Err(StoreFault::ZeroLinks),
        _ => return Err(StoreFault::Linked),
    }
    if metadata.uid() != gro_sys::effective_uid() {
        return Err(StoreFault::NotOwned);
    }
    if metadata.mode() & 0o022 != 0 {
        return Err(StoreFault::Writable);
    }
    let holder = std::fs::metadata(dir).map_err(StoreFault::Unreadable)?;
    if holder.mode() & 0o002 != 0 {
        return Err(StoreFault::WorldWritableDir);
    }
    let mut bytes = Vec::new();
    file.take(MAX_STORE_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(StoreFault::Unreadable)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_STORE_SIZE {
        return Err(StoreFault::TooLarge);
    }
    Ok(Some(bytes))
}

/// The mode the store's directory is made with: its owner's alone.
const DIR_MODE: u32 = 0o700;

/// The mode the store's file is written with.
const FILE_MODE: u32 = 0o600;

/// Changes the store in `dir` by `change`, as the [module doc](self) says,
/// returning what `change` returns; the store is written only when
/// `change` says it changed it.
///
/// # Errors
///
/// Returns why the directory is refused, the store can't be read, or it
/// can't be written.
pub fn update_store<T>(
    dir: &Path,
    change: impl FnOnce(&mut Store) -> (T, bool),
) -> Result<T, StoreError> {
    let at = |path: &Path| {
        let path = path.to_owned();
        move |fault| StoreError { path, fault }
    };
    DirBuilder::new()
        .recursive(true)
        .mode(DIR_MODE)
        .create(dir)
        .map_err(|error| at(dir)(StoreFault::Write(error)))?;
    let metadata =
        std::fs::metadata(dir).map_err(|error| at(dir)(StoreFault::Unreadable(error)))?;
    if metadata.uid() != gro_sys::effective_uid() {
        return Err(at(dir)(StoreFault::NotOwned));
    }
    if metadata.mode() & 0o022 != 0 {
        return Err(at(dir)(StoreFault::Writable));
    }
    let lock_path = dir.join(LOCK_FILE);
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(&lock_path)
        .map_err(|error| at(&lock_path)(StoreFault::Write(error)))?;
    lock.lock()
        .map_err(|error| at(&lock_path)(StoreFault::Write(error)))?;
    let mut store = read_store(dir)?;
    let (returned, changed) = change(&mut store);
    if changed {
        write_store(dir, &store)?;
    }
    drop(lock);
    Ok(returned)
}

/// Writes `store` into `dir` by [`TEMP_FILE`], synced, renamed over
/// [`STORE_FILE`], and the directory synced, under the caller's lock.
fn write_store(dir: &Path, store: &Store) -> Result<(), StoreError> {
    let temp = dir.join(TEMP_FILE);
    let failed = |path: &Path| {
        let path = path.to_owned();
        move |error| StoreError {
            path,
            fault: StoreFault::Write(error),
        }
    };
    let mut bytes = serde_json::to_vec_pretty(store).map_err(|error| StoreError {
        path: dir.join(STORE_FILE),
        fault: StoreFault::Write(error.into()),
    })?;
    bytes.push(b'\n');
    // one a write that stopped left, which the lock says no writer holds
    match std::fs::remove_file(&temp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(&temp)(error)),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&temp)
        .map_err(failed(&temp))?;
    file.write_all(&bytes).map_err(failed(&temp))?;
    file.sync_all().map_err(failed(&temp))?;
    drop(file);
    let path = dir.join(STORE_FILE);
    std::fs::rename(&temp, &path).map_err(failed(&path))?;
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(failed(dir))
}

#[cfg(test)]
mod tests;
