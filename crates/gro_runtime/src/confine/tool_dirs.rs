//! The tool directories a run's box writes: [`ToolDir`], each one, and
//! [`ToolDirs`], a set of them, and the making of them before the box goes
//! up, [`RunHardened::make_tool_dirs`].
//!
//! A rule names what it opened, so a tool directory that isn't there when
//! the box goes up can never be written: each is made first, as a real
//! directory, beneath the project's root (never where a `node_modules`
//! symlink leads, which the plan gives none), every directory on the way
//! opened by its own name with every symlink refused
//! (`gro_sys::beneath::Links::Refused`), a missing one made (`.vite` for
//! `node_modules/.vite/vitest`), and the last made by `mkdirat` in the
//! directory so held.
//! One there already passes only as a directory: a symlink
//! (`node_modules/.vite` linked to the home directory, `.svelte-kit` to
//! `/tmp`) or a file is refused, as is a file on the way to one (`.vite` for
//! `node_modules/.vite/vitest`), and nothing is made where it leads.
//!
//! Kind: part of the box's boundary, the opening without following a
//! symlink, against a symlink planted before the box by code that ran
//! earlier in the tree; its asset is everything outside the tool
//! directory's path, the home directory and `.git` among them.

use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsFd as _, BorrowedFd, OwnedFd};
use std::path::{Component, Path, PathBuf};

use gro_sys::beneath::{self, FileKind, Last, Links, OpenAs};

use super::plan::{Anchor, BoxPlan, Opening};
use super::run::RunHardened;

/// A directory a tool writes on its own.
///
/// It's a write root of each program of the grants table that names it in
/// its `write`, made before the box when the command's closure grants such
/// a program and the project declares the dependency that writes it. One in `node_modules` is made only where that's the project's own
/// directory, never where a linked one leads. Deserialized from its path, as
/// the TS table's `BuiltinToolDir` spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize)]
pub enum ToolDir {
    /// `.svelte-kit`, all of what `svelte-kit sync` writes, which `vite
    /// build` reads.
    #[serde(rename = ".svelte-kit")]
    SvelteKit,
    /// `.svelte-kit/generated/build`, the modules `@sveltejs/kit` generates
    /// for a build, which its plugin writes wherever the Vite config is
    /// resolved for one, as svelte-check resolves it.
    #[serde(rename = ".svelte-kit/generated/build")]
    SvelteKitBuild,
    /// `.svelte-kit/generated/dev`, the modules `@sveltejs/kit` generates
    /// for a dev server, which its plugin writes in any Vite server it's
    /// in.
    #[serde(rename = ".svelte-kit/generated/dev")]
    SvelteKitDev,
    /// `.svelte-kit/types`, the route types `@sveltejs/kit` generates.
    #[serde(rename = ".svelte-kit/types")]
    SvelteKitTypes,
    /// `node_modules/$app`, the tsconfig and types `@sveltejs/kit`
    /// generates.
    #[serde(rename = "node_modules/$app")]
    App,
    /// `node_modules/.vite-temp`, where Vite's config loader writes the
    /// bundled config it imports and removes.
    #[serde(rename = "node_modules/.vite-temp")]
    ViteTemp,
    /// `node_modules/.vite/vitest`, Vitest's own cache, its module cache
    /// among them where the run gives one ([`VITEST_MODULE_CACHE`](super::plan::VITEST_MODULE_CACHE)),
    /// beside the optimized dependencies a later `dev` loads, which are no
    /// tool's.
    #[serde(rename = "node_modules/.vite/vitest")]
    Vitest,
}

impl ToolDir {
    /// Every tool directory, in the order their rules open: one holding
    /// another first.
    pub const ALL: [Self; 7] = [
        Self::SvelteKit,
        Self::SvelteKitBuild,
        Self::SvelteKitDev,
        Self::SvelteKitTypes,
        Self::App,
        Self::ViteTemp,
        Self::Vitest,
    ];

    /// Its path beneath the project's root.
    pub const fn path(self) -> &'static str {
        match self {
            Self::SvelteKit => ".svelte-kit",
            Self::SvelteKitBuild => ".svelte-kit/generated/build",
            Self::SvelteKitDev => ".svelte-kit/generated/dev",
            Self::SvelteKitTypes => ".svelte-kit/types",
            Self::App => "node_modules/$app",
            Self::ViteTemp => "node_modules/.vite-temp",
            Self::Vitest => "node_modules/.vite/vitest",
        }
    }

    /// Whether it sits in `node_modules`.
    pub const fn in_node_modules(self) -> bool {
        matches!(self, Self::App | Self::ViteTemp | Self::Vitest)
    }

    /// Its path beneath `node_modules`, for one that sits there, else
    /// beneath the project's root.
    pub fn path_in_node_modules(self) -> &'static str {
        let path = self.path();
        path.strip_prefix("node_modules/").unwrap_or(path)
    }

    /// The packages any of which, declared, calls for it.
    pub const fn declared_by(self) -> &'static [&'static str] {
        match self {
            Self::SvelteKit
            | Self::SvelteKitBuild
            | Self::SvelteKitDev
            | Self::SvelteKitTypes
            | Self::App => &[SVELTEKIT_PACKAGE],
            Self::ViteTemp => &VITE_PACKAGES,
            Self::Vitest => &[VITEST_PACKAGE],
        }
    }

    /// Its bit in a [`ToolDirs`].
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A set of [`ToolDir`]s: the tool directories a program writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ToolDirs(u8);

impl ToolDirs {
    /// None.
    pub const EMPTY: Self = Self(0);

    /// Whether it holds `dir`.
    pub const fn contains(self, dir: ToolDir) -> bool {
        self.0 & dir.bit() != 0
    }

    /// Whether it holds none.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// It and `other`, joined.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Each it holds, in [`ToolDir::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = ToolDir> {
        ToolDir::ALL
            .into_iter()
            .filter(move |dir| self.contains(*dir))
    }
}

impl FromIterator<ToolDir> for ToolDirs {
    fn from_iter<I: IntoIterator<Item = ToolDir>>(dirs: I) -> Self {
        Self(dirs.into_iter().fold(0, |bits, dir| bits | dir.bit()))
    }
}

/// The package that declares the tool directories of `@sveltejs/kit`.
const SVELTEKIT_PACKAGE: &str = "@sveltejs/kit";

/// The packages that declare `node_modules/.vite-temp`.
const VITE_PACKAGES: [&str; 2] = ["vite", "vitest"];

/// The package that declares `node_modules/.vite/vitest`.
const VITEST_PACKAGE: &str = "vitest";

/// The mode a tool directory is made with, less the process's umask, as a
/// tool's own `mkdir` makes it.
const TOOL_DIR_MODE: u32 = 0o777;

/// Why a tool directory couldn't be made.
#[derive(Debug, thiserror::Error)]
pub enum ToolDirError {
    /// Something other than a directory is at its path or on the way to it
    /// (a file at `node_modules/.vite` for `node_modules/.vite/vitest`).
    #[error(
        "the box's tool directory {} is refused: something other than a directory is there or on \
         the way to it, and a tool directory is made only as a real one",
        path.display()
    )]
    NotADirectory {
        /// Its absolute path.
        path: PathBuf,
    },
    /// A symlink is on its path.
    #[error(
        "the box's tool directory {} is refused: a symlink is on its path, and a tool directory \
         is made only where its own path leads",
        path.display()
    )]
    Symlink {
        /// Its absolute path.
        path: PathBuf,
    },
    /// A call failed otherwise.
    #[error("failed to make the box's tool directory {}", path.display())]
    Make {
        /// Its absolute path.
        path: PathBuf,
        /// The call's error.
        #[source]
        source: io::Error,
    },
}

impl RunHardened {
    /// Makes each tool directory `plan` names, as the [module
    /// doc](self) says, once the process is hardened.
    ///
    /// # Errors
    ///
    /// Returns the first that couldn't be made ([`ToolDirError`]); those
    /// before it stay made.
    pub fn make_tool_dirs(&self, plan: &BoxPlan) -> Result<(), ToolDirError> {
        let mut root: Option<OwnedFd> = None;
        for (_, rule) in plan.tool_dirs() {
            let Opening::Beneath {
                anchor: Anchor::Project,
                path,
                ..
            } = &rule.opening
            else {
                continue;
            };
            let full = plan.root().join(path);
            let fail = |source: io::Error| refused(full.clone(), source);
            let root_fd = match &mut root {
                Some(fd) => fd,
                none => none.insert(beneath::open_root(plan.root()).map_err(fail)?),
            };
            make_beneath(root_fd.as_fd(), path).map_err(|error| match error {
                Made::NotADirectory => ToolDirError::NotADirectory { path: full.clone() },
                Made::Io(source) => fail(source),
            })?;
        }
        Ok(())
    }
}

/// The error for the tool directory at `path` whose call failed with
/// `source`: a symlink's refusal named as one, and a non-directory on the
/// way to it (`ENOTDIR`) as what's planted there.
fn refused(path: PathBuf, source: io::Error) -> ToolDirError {
    match source.raw_os_error() {
        Some(libc::ELOOP) => ToolDirError::Symlink { path },
        Some(libc::ENOTDIR) => ToolDirError::NotADirectory { path },
        _ => ToolDirError::Make { path, source },
    }
}

/// Why [`make_beneath`] made nothing.
enum Made {
    /// Something other than a directory is at the path.
    NotADirectory,
    /// A call failed.
    Io(io::Error),
}

impl From<io::Error> for Made {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Makes the directory at `path` beneath `anchor`, each directory on the
/// way opened by its own name with every symlink refused, a missing one
/// made.
fn make_beneath(anchor: BorrowedFd<'_>, path: &Path) -> Result<(), Made> {
    let names = path
        .components()
        .map(|component| match component {
            Component::Normal(name) => Ok(name),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a tool directory's path is plain names",
            )),
        })
        .collect::<io::Result<Vec<&OsStr>>>()?;
    let Some((last, on_the_way)) = names.split_last() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a tool directory's path is empty",
        )
        .into());
    };
    let mut dir = beneath::open(anchor, Path::new("."), OpenAs::Directory, Links::Refused)?;
    for name in on_the_way {
        let name = Path::new(name);
        dir = match beneath::open(dir.as_fd(), name, OpenAs::Directory, Links::Refused) {
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => {
                make_one(dir.as_fd(), name)?;
                beneath::open(dir.as_fd(), name, OpenAs::Directory, Links::Refused)?
            }
            opened => opened?,
        };
    }
    make_one(dir.as_fd(), Path::new(last))
}

/// Makes the directory `name`, one plain name, in `dir`, by `mkdirat`; one
/// there already passes only as a directory, never followed.
fn make_one(dir: BorrowedFd<'_>, name: &Path) -> Result<(), Made> {
    // a name without a `/`, acted on in `dir` itself
    let last = Last::open(dir, name)?;
    match last.mkdir(TOOL_DIR_MODE) {
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => match last.stat()?.kind {
            FileKind::Directory => Ok(()),
            FileKind::Symlink => Err(io::Error::from_raw_os_error(libc::ELOOP).into()),
            FileKind::File | FileKind::Other => Err(Made::NotADirectory),
        },
        made => Ok(made?),
    }
}
