//! Exec roots: the directories a scope's `program_in` and `find_in` find a
//! program beneath, and the resolution of a name beneath one.
//!
//! Each exec root is opened by its real path as the run starts, beside the
//! pins, refusing any symlink on it, and held to the identity the embedder
//! read for it ([`ExecRootGrant`](crate::ExecRootGrant)): a directory
//! replaced between, gone, or no longer a directory is held as why, and
//! every call that would find a program beneath it fails with that as its
//! cause, `not_executable`: a replaced exec root refuses what it holds
//! rather than yield to an exec root holding it, whose grant may be wider
//! than its own. One whose real path isn't UTF-8 holds nothing, since no
//! directory's path a string names lies beneath it. An unconfined run's
//! scope holds one, `/`.
//!
//! `program_in(dir, name)` takes the directory of `dir`, an fs handle, by
//! its real path, read from the handle's state through the fs row
//! (`fs::handle_dir_path`), and finds the exec root of the root's scope
//! that holds that path by its text, the deepest one. No exec root holding
//! it is `not_granted`, needing an exec root. Then everything opens beneath
//! the exec root's own descriptor by `openat2` (`gro_sys::beneath`):
//!
//! - the handle's directory, by its real path beneath the exec root, with
//!   no symlink allowed on the way, so a directory moved away and a symlink
//!   left at its path is refused (`not_granted`), never followed;
//! - then `name` beneath that directory with `RESOLVE_BENEATH`, its final
//!   symlink followed, as the Node module's `program_in` resolves it by
//!   the handle's rules: an absolute name, or a `..` above the directory,
//!   refused by its text before anything is looked up, and an absolute
//!   symlink or a relative one that climbs out of the directory refused by
//!   the kernel, each `not_granted`; nothing there, or a path through a
//!   file, is no program (`find_in`'s `null`); any other failure is
//!   `not_executable`, a magic link among them, which the kernel refuses
//!   as a loop. `RESOLVE_BENEATH` rather than `RESOLVE_IN_ROOT`,
//!   since the Node module refuses a symlink that leaves the directory,
//!   where `RESOLVE_IN_ROOT` would read its target as a path beneath it,
//!   another file than the one it names.
//!
//! A failure to resolve is the `FsError` an op of the handle's throws for it
//! ([`FsFault`]), the cause of the thrown error's cause, as on Node.
//!
//! What's opened is a path-only descriptor of the file found, judged
//! through that descriptor (a regular file, which this user may execute),
//! and pinned from it ([`pins::pin_held`]): its identity, its change time,
//! its first bytes, and, for a native binary, the descriptor it's launched
//! by, so the file judged is the file that runs, as a program `program`
//! pins does. Its `argv[0]`, and a script's path, is the path it was found
//! at, the directory's real path joined with the name resolved by its
//! text, absolute, as the Node module's.

use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, OwnedFd};
use std::path::Path;

use gro_sys::beneath::{self, Links, OpenAs};

use super::pins::{self, Fault, Pin, ScriptRun};
use crate::file_id::FileId;
use crate::host::fs::{self, FsFault};
use crate::{EnvPattern, GrantedDir};

/// Why a name beneath a handle's directory pins nothing, though it isn't
/// missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::host) enum ResolveFault {
    /// It didn't resolve by the handle's rules, as an op of the handle's
    /// would fail.
    Handle(FsFault),
    /// What it resolved to can't be run.
    Pin(Fault),
}

impl From<FsFault> for ResolveFault {
    fn from(fault: FsFault) -> Self {
        Self::Handle(fault)
    }
}

impl From<Fault> for ResolveFault {
    fn from(fault: Fault) -> Self {
        Self::Pin(fault)
    }
}

/// An exec root of a scope.
#[derive(Debug)]
pub struct ExecRoot {
    /// Its absolute real path, which a directory's real path is matched
    /// against by its text; none when it isn't UTF-8, so it holds nothing.
    path: Option<String>,
    /// Its descriptor, opened as the run started, or why it isn't open.
    fd: Result<OwnedFd, String>,
    /// What a program found beneath it may be passed of the environment,
    /// `None` in an unconfined scope, which passes anything.
    pub forward: Option<Vec<EnvPattern>>,
}

impl ExecRoot {
    /// The exec root granted as `granted`, named `dir` as the run started,
    /// opened now by its real path, no symlink allowed on it, and held to
    /// `dir`'s identity; `forward` what a program found beneath it may be
    /// passed.
    pub fn open(granted: &Path, dir: &GrantedDir, forward: Vec<EnvPattern>) -> Self {
        let what = format!("the exec root granted as {}", granted.display());
        let path = dir.real.to_str().map(ToOwned::to_owned);
        let fd = path
            .as_ref()
            .ok_or_else(|| format!("{what} isn't UTF-8, so no string names it"))
            .and_then(|_| held(&what, &dir.real, Some(&dir.id)));
        Self {
            path,
            fd,
            forward: Some(forward),
        }
    }

    /// An unconfined scope's one exec root, `/`, which holds every
    /// directory and passes anything.
    pub fn whole() -> Self {
        Self {
            path: Some("/".to_owned()),
            fd: held("the filesystem's root", Path::new("/"), None),
            forward: None,
        }
    }

    /// An exec root of the real path `path` that couldn't be opened, as
    /// `why` says, for a test of what it refuses.
    #[cfg(test)]
    pub fn unopened(path: &str, why: &str, forward: &[&str]) -> Self {
        Self {
            path: Some(path.to_owned()),
            fd: Err(why.to_owned()),
            forward: Some(
                forward
                    .iter()
                    .map(|pattern| EnvPattern::parse(pattern).unwrap())
                    .collect(),
            ),
        }
    }

    /// An exec root of the real path `path`, opened now, for a test.
    #[cfg(test)]
    pub fn opened(path: &str, forward: &[&str]) -> Self {
        Self {
            path: Some(path.to_owned()),
            fd: held("a test's exec root", Path::new(path), None),
            forward: Some(
                forward
                    .iter()
                    .map(|pattern| EnvPattern::parse(pattern).unwrap())
                    .collect(),
            ),
        }
    }

    /// The path `dir`, a directory's absolute real path, has beneath it,
    /// empty for its own, or `None` when it isn't beneath it, as no path is
    /// beneath one with no path.
    fn beneath<'d>(&self, dir: &'d str) -> Option<&'d str> {
        let path = self.path.as_deref()?;
        beneath::strip_root(path.as_ref(), dir.as_ref()).and_then(|rel| rel.to_str())
    }

    /// `name` resolved beneath the directory whose real path is `dir`,
    /// which this exec root holds, and pinned: `None` when nothing
    /// runnable is there.
    ///
    /// # Errors
    ///
    /// Returns the [`ResolveFault`] a call asking for `name` meets: the
    /// handle's, `outside_root` for a name or a directory that leads out of
    /// the directory and another kind for an exec root that isn't open or a
    /// lookup that failed another way; or the pin's, for what can't be run.
    pub(in crate::host) fn resolve(
        &self,
        name: &str,
        dir: &str,
    ) -> Result<Option<Pin>, ResolveFault> {
        if pins::is_refused_extension(name) {
            return Err(pins::refused_extension(name, name).into());
        }
        // the handle's refusals by text, before anything is looked up, as
        // the Node module's come
        let (rel, found) = fs::resolve_beneath(name, dir)?;
        let root = self
            .fd
            .as_ref()
            .map_err(|why| FsFault::io(&found, why.clone()))?;
        let rel_dir = self
            .beneath(dir)
            .ok_or_else(|| FsFault::io(&found, format!("{dir} isn't beneath its exec root")))?;
        // the handle's own directory, by its real path, no symlink on it
        let opened_dir = if rel_dir.is_empty() {
            None
        } else {
            match beneath::open(
                root.as_fd(),
                Path::new(rel_dir),
                OpenAs::Directory,
                Links::Refused,
            ) {
                Ok(fd) => Some(fd),
                Err(error) => {
                    return none_if_missing(FsFault::reaching_handle(&error, name, dir, &found));
                }
            }
        };
        let dir_fd: BorrowedFd<'_> = opened_dir
            .as_ref()
            .map_or_else(|| root.as_fd(), |fd| fd.as_fd());
        // a trailing `/` or `/.` passes through its last component, which
        // only a directory can be, and an emptied name is the directory
        if rel.is_empty() || name.ends_with('/') || name.ends_with("/.") {
            return Ok(None);
        }
        let held = match beneath::open(dir_fd, Path::new(&rel), OpenAs::Path, Links::Beneath) {
            Ok(fd) => fd,
            Err(error) => {
                return none_if_missing(FsFault::opening(&error, name, dir, &found));
            }
        };
        let through = format!("/proc/self/fd/{}", held.as_raw_fd());
        let metadata = std::fs::metadata(&through).map_err(|error| FsFault::os(&found, &error))?;
        if !metadata.is_file() {
            return Ok(None);
        }
        match gro_sys::may_execute(Path::new(&through)) {
            Ok(true) => {}
            Ok(false) | Err(_) => {
                return Err(Fault::NotExecutable(format!("{found} isn't executable")).into());
            }
        }
        let real = std::fs::read_link(&through)
            .map_err(|error| FsFault::os(&found, &error))?
            .into_os_string()
            .into_string()
            .map_err(|real| {
                let real = real.to_string_lossy();
                FsFault::io(&found, format!("the real path {real} isn't UTF-8"))
            })?;
        if pins::is_refused_extension(&real) {
            return Err(pins::refused_extension(name, &real).into());
        }
        let pin = pins::pin_held(name, held, real, &found, &found, ScriptRun::ByPath)?;
        Ok(Some(pin))
    }
}

/// Opens `path`, an absolute real path, as a directory to resolve beneath,
/// no symlink allowed on it, and, given `expected`, holds it to that
/// identity, read from the descriptor; or why it isn't open, `what` naming
/// it.
fn held(what: &str, path: &Path, expected: Option<&FileId>) -> Result<OwnedFd, String> {
    let fd = beneath::open_root(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
            format!("{what} is gone, or no longer a directory")
        }
        _ => format!("{what} can't be opened: {error}"),
    })?;
    let Some(expected) = expected else {
        return Ok(fd);
    };
    let file = std::fs::File::from(fd);
    let found = file
        .metadata()
        .map(|metadata| FileId::of(&metadata))
        .map_err(|error| format!("{what} can't be identified: {error}"))?;
    if &found != expected {
        return Err(format!("{what} was replaced since the run was granted it"));
    }
    Ok(OwnedFd::from(file))
}

/// What a lookup that met `fault` found: nothing runnable, for nothing at
/// the path or a path through a file.
fn none_if_missing(fault: FsFault) -> Result<Option<Pin>, ResolveFault> {
    if fault.is_missing() {
        Ok(None)
    } else {
        Err(fault.into())
    }
}

/// The exec root of `roots` holding `dir`, a directory's absolute real
/// path, by its text: the deepest one, or `None` when none holds it.
pub fn holding<'r>(roots: &'r [ExecRoot], dir: &str) -> Option<&'r ExecRoot> {
    roots
        .iter()
        .filter(|root| root.beneath(dir).is_some())
        .max_by_key(|root| root.path.as_ref().map_or(0, String::len))
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;

    use super::{ExecRoot, ResolveFault, holding};
    use crate::GrantedDir;
    use crate::file_id::FileId;
    use crate::host::fs::FsFault;
    use crate::host::spawn::pins::Pin;
    use crate::test_support::TestDir;

    /// Writes an executable `#!` script at `path`.
    fn script(path: &Path) {
        std::fs::write(path, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Whether a name resolved as leading out of its handle.
    fn is_outside(resolved: &Result<Option<Pin>, ResolveFault>) -> bool {
        matches!(resolved, Err(ResolveFault::Handle(fault)) if fault.is_outside())
    }

    /// The directory at `path` as the embedder grants it now.
    fn granted(path: &Path) -> GrantedDir {
        GrantedDir {
            real: path.to_owned(),
            id: FileId::of(&std::fs::metadata(path).unwrap()),
        }
    }

    /// An exec root replaced since it was granted, by another directory at
    /// its path, holds that as why, and every name beneath it fails naming
    /// it, `not_executable`; the directory still there resolves.
    #[test]
    fn a_replaced_exec_root_is_refused() {
        let dir = TestDir::on_disk("spawn_exec_root_replaced");
        let root = dir.path().join("root");
        std::fs::create_dir(&root).unwrap();
        script(&root.join("tool"));
        let held = granted(&root);
        let text = root.to_str().unwrap();
        let open = ExecRoot::open(&root, &held, Vec::new());
        assert!(matches!(open.resolve("tool", text), Ok(Some(_))));
        std::fs::rename(&root, dir.path().join("moved")).unwrap();
        std::fs::create_dir(&root).unwrap();
        script(&root.join("tool"));
        let replaced = ExecRoot::open(&root, &held, Vec::new());
        match replaced.resolve("tool", text) {
            Err(ResolveFault::Handle(fault)) => assert_eq!(
                fault,
                FsFault::io(
                    &format!("{text}/tool"),
                    format!(
                        "the exec root granted as {text} was replaced since the run was granted it"
                    )
                )
            ),
            other => panic!("a replaced exec root resolved {other:?}"),
        }
    }

    /// A handle's directory moved away, a symlink left at its path, is
    /// reached through a symlink now, which leads out of the handle:
    /// `not_granted`, never followed; one gone is no program.
    #[test]
    fn a_directory_moved_and_linked_back_is_refused() {
        let dir = TestDir::on_disk("spawn_exec_root_moved");
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        script(&sub.join("tool"));
        let root = ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new());
        let sub_text = sub.to_str().unwrap();
        assert!(matches!(root.resolve("tool", sub_text), Ok(Some(_))));
        std::fs::rename(&sub, dir.path().join("elsewhere")).unwrap();
        assert!(matches!(root.resolve("tool", sub_text), Ok(None)));
        std::os::unix::fs::symlink("elsewhere", &sub).unwrap();
        assert!(is_outside(&root.resolve("tool", sub_text)));
    }

    /// An exec root nested in another and replaced since it was granted
    /// still holds what's beneath it, refusing it with the replacement as
    /// why, `not_executable`, never yielding it to the exec root holding
    /// it, which would resolve it.
    #[test]
    fn a_replaced_nested_exec_root_refuses_what_it_holds() {
        let dir = TestDir::on_disk("spawn_exec_root_replaced_nested");
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let held_sub = granted(&sub);
        std::fs::rename(&sub, dir.path().join("moved")).unwrap();
        std::fs::create_dir(&sub).unwrap();
        script(&sub.join("tool"));
        let roots = [
            ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new()),
            ExecRoot::open(&sub, &held_sub, Vec::new()),
        ];
        let sub_text = sub.to_str().unwrap();
        assert!(matches!(roots[0].resolve("tool", sub_text), Ok(Some(_))));
        let holder = holding(&roots, sub_text).unwrap();
        assert_eq!(holder.path.as_deref(), Some(sub_text));
        match holder.resolve("tool", sub_text) {
            Err(ResolveFault::Handle(fault)) => assert_eq!(
                fault,
                FsFault::io(
                    &format!("{sub_text}/tool"),
                    format!(
                        "the exec root granted as {sub_text} was replaced since the run was \
                         granted it"
                    )
                )
            ),
            other => panic!("a replaced nested exec root resolved {other:?}"),
        }
    }

    /// A name's refusals by its text come before anything is looked up:
    /// an absolute name and a climb are `not_granted` beneath a directory
    /// gone since, and beneath an exec root that isn't open, as the Node
    /// module refuses them first.
    #[test]
    fn a_name_is_refused_by_its_text_first() {
        let dir = TestDir::on_disk("spawn_exec_root_text_first");
        let root = ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new());
        let here = dir.path().to_str().unwrap();
        let gone = dir.path().join("gone");
        let gone = gone.to_str().unwrap();
        let unopened = ExecRoot::unopened(here, "test", &[]);
        for name in ["/bin/sh", "../x", "a/../../x"] {
            assert!(is_outside(&root.resolve(name, gone)), "{name}");
            assert!(is_outside(&unopened.resolve(name, here)), "{name}");
        }
    }

    /// A relative symlink in the handle's directory that climbs out of it
    /// leads outside the handle, `not_granted`, though its target is
    /// beneath the exec root, as the Node module's handle refuses it.
    #[test]
    fn a_link_climbing_out_of_the_handle_is_refused_within_the_exec_root() {
        let dir = TestDir::on_disk("spawn_exec_root_link_up");
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        script(&dir.path().join("tool"));
        std::os::unix::fs::symlink("../tool", sub.join("up")).unwrap();
        let root = ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new());
        assert!(matches!(
            root.resolve("tool", dir.path().to_str().unwrap()),
            Ok(Some(_))
        ));
        assert!(is_outside(&root.resolve("up", sub.to_str().unwrap())));
    }

    /// A lookup that fails another way fails as the handle's own op does, about
    /// the absolute path, with what the OS said.
    #[test]
    fn a_loop_fails_with_what_the_os_said() {
        let dir = TestDir::on_disk("spawn_exec_root_loop");
        std::os::unix::fs::symlink("loop", dir.path().join("loop")).unwrap();
        let root = ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new());
        let text = dir.path().to_str().unwrap();
        assert_eq!(
            root.resolve("loop", text).unwrap_err(),
            ResolveFault::Handle(FsFault::io(
                &format!("{text}/loop"),
                std::io::Error::from_raw_os_error(libc::ELOOP).to_string()
            ))
        );
    }

    /// A program whose real path isn't UTF-8, reached by a link that is,
    /// fails as the handle's own op does.
    #[test]
    fn a_program_at_a_real_path_no_string_names_is_the_handle_s_failure() {
        use std::os::unix::ffi::OsStrExt as _;
        let dir = TestDir::on_disk("spawn_exec_root_unnamed");
        let unnamed = std::ffi::OsStr::from_bytes(b"\xff");
        script(&dir.path().join(unnamed));
        std::os::unix::fs::symlink(unnamed, dir.path().join("link")).unwrap();
        let root = ExecRoot::open(dir.path(), &granted(dir.path()), Vec::new());
        let text = dir.path().to_str().unwrap();
        assert_eq!(
            root.resolve("link", text).unwrap_err(),
            ResolveFault::Handle(FsFault::io(
                &format!("{text}/link"),
                format!("the real path {text}/\u{fffd} isn't UTF-8")
            ))
        );
    }

    /// An exec root whose real path isn't UTF-8 holds no directory, so one
    /// beneath no other exec root is held by none, and `not_granted`,
    /// never failed through it.
    #[test]
    fn an_exec_root_no_string_names_holds_nothing() {
        let real = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b"/nu\xff"));
        let unnamed = ExecRoot::open(
            &real,
            &GrantedDir {
                real: real.clone(),
                id: FileId::of(&std::fs::metadata("/").unwrap()),
            },
            Vec::new(),
        );
        assert!(unnamed.path.is_none());
        let roots = [unnamed, ExecRoot::unopened("/a", "test", &[])];
        assert!(holding(&roots, "/x").is_none());
        assert!(holding(&roots, "/").is_none());
        assert_eq!(
            holding(&roots, "/a/b").and_then(|root| root.path.as_deref()),
            Some("/a")
        );
    }

    /// The exec root holding a directory is the deepest one whose path it
    /// lies beneath, by whole names: none holds a sibling sharing a prefix
    /// of its text.
    #[test]
    fn the_deepest_exec_root_holds_a_directory() {
        let roots = [
            ExecRoot::unopened("/a", "test", &[]),
            ExecRoot::unopened("/a/b", "test", &[]),
            ExecRoot::unopened("/", "test", &[]),
        ];
        let held = |dir: &str| holding(&roots, dir).and_then(|root| root.path.as_deref());
        assert_eq!(held("/a/b/c"), Some("/a/b"));
        assert_eq!(held("/a/b"), Some("/a/b"));
        assert_eq!(held("/a/bc"), Some("/a"));
        assert_eq!(held("/x"), Some("/"));
        assert!(holding(&roots[..2], "/ab").is_none());
        assert!(holding(&roots[..2], "/x").is_none());
    }
}
