//! The calls confined beneath a descriptor, each on a scratch tree of its
//! own under the temporary directory: what `RESOLVE_BENEATH` refuses and
//! allows, each call's success and the errors a caller maps, and a rename
//! racing the opens.

#![expect(clippy::unwrap_used, reason = "a test's setup and its failures panic")]
#![expect(clippy::panic, reason = "a test fails by panicking")]

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::fd::{AsFd as _, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gro_sys::beneath::{
    self, Create, DirEntry, FileKind, FinalLink, Last, Links, OpenAs, Reading, Stat,
};

/// A scratch tree, `root/` and `outside/` beside it, removed when dropped;
/// its base is the owner's alone (`0700`), so no other user opens a FIFO in
/// it.
struct Scratch {
    base: PathBuf,
}

impl Scratch {
    /// A fresh tree for the test `name`.
    fn new(name: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("gro_sys_beneath_{}_{name}", std::process::id()));
        if base.exists() {
            fs::remove_dir_all(&base).unwrap();
        }
        fs::DirBuilder::new().mode(0o700).create(&base).unwrap();
        fs::create_dir(base.join("root")).unwrap();
        fs::create_dir(base.join("outside")).unwrap();
        fs::write(base.join("outside/f"), "outside").unwrap();
        Self { base }
    }

    /// The path of `rel` under `root/`.
    fn root(&self, rel: &str) -> PathBuf {
        self.base.join("root").join(rel)
    }

    /// The path of `rel` under `outside/`.
    fn outside(&self, rel: &str) -> PathBuf {
        self.base.join("outside").join(rel)
    }

    /// A descriptor on `root/`.
    fn root_fd(&self) -> OwnedFd {
        File::open(self.root("")).unwrap().into()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // the directory a test made unwritable is writable again, so its
        // entries can go
        let _ = fs::set_permissions(self.root("locked"), fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Panics, naming why, unless this user's permissions are bound by the
/// modes: a fresh directory given mode `0o000` must refuse a listing. The
/// test `test` checks what a mode refuses, so it fails here rather than
/// skip, since a skip would report it green. A probe rather than a uid
/// check, so a capability that reads past modes, as root's or a
/// container's `CAP_DAC_OVERRIDE` does, fails it too.
fn require_modes_bind(test: &str) {
    let probe = Scratch::new(&format!("{test}_modes"));
    let shut = probe.root("shut");
    fs::create_dir(&shut).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    let listed = fs::read_dir(&shut).map(drop);
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    match listed {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
        Err(error) => panic!(
            "{test}: listing {} with mode 0o000 failed otherwise than refused: {error}",
            shut.display()
        ),
        Ok(()) => panic!(
            "{test}: {} was listed with mode 0o000, so this user's permissions aren't bound by \
             the modes (root, or `CAP_DAC_OVERRIDE`), and the test checks what a mode refuses. \
             Run it as a user the modes bind",
            shut.display()
        ),
    }
}

/// An open to write a file, made with `mode` when missing and emptied when
/// there.
const fn write_as(mode: u32) -> OpenAs {
    OpenAs::Write {
        create: Create::IfMissing,
        append: false,
        mode,
    }
}

fn p(path: &str) -> &Path {
    Path::new(path)
}

/// The OS code of `result`'s error, panicking on success.
fn code<T: std::fmt::Debug>(result: io::Result<T>) -> i32 {
    let error = result.unwrap_err();
    error
        .raw_os_error()
        .unwrap_or_else(|| panic!("no OS code: {error:?}"))
}

/// Whether `fd` is the entry at `path`, by device and inode.
fn is_entry(fd: BorrowedFd<'_>, path: &Path) -> bool {
    let opened = File::from(fd.try_clone_to_owned().unwrap())
        .metadata()
        .unwrap();
    let there = fs::symlink_metadata(path).unwrap();
    (opened.dev(), opened.ino()) == (there.dev(), there.ino())
}

fn read_all(fd: OwnedFd) -> String {
    let mut text = String::new();
    File::from(fd).read_to_string(&mut text).unwrap();
    text
}

// --- what `RESOLVE_BENEATH` refuses and allows (probe P14)

/// A `..` that climbs above the descriptor is refused even when the path
/// lands back inside it.
#[test]
fn a_dot_dot_climbing_out_is_refused_though_it_lands_back_inside() {
    let scratch = Scratch::new("climb");
    fs::create_dir(scratch.root("sub")).unwrap();
    fs::write(scratch.root("f"), "inside").unwrap();
    let root = scratch.root_fd();
    for path in ["../root/f", "sub/../../root/f", "..", "../outside/f"] {
        let result = beneath::open(root.as_fd(), p(path), OpenAs::Read, Links::Beneath);
        assert_eq!(code(result), libc::EXDEV, "{path}");
        let result = beneath::stat(root.as_fd(), p(path), FinalLink::Keep);
        assert_eq!(code(result), libc::EXDEV, "{path}");
    }
}

/// An absolute path is refused, one naming an entry inside included.
#[test]
fn an_absolute_path_is_refused() {
    let scratch = Scratch::new("absolute");
    fs::write(scratch.root("f"), "inside").unwrap();
    let root = scratch.root_fd();
    let inside = scratch.root("f");
    for path in [inside.as_path(), p("/"), p("/etc")] {
        for how in [OpenAs::Read, OpenAs::Directory] {
            let result = beneath::open(root.as_fd(), path, how, Links::Beneath);
            assert_eq!(code(result), libc::EXDEV, "{path:?}");
        }
    }
}

/// A symlink whose target leaves the tree is refused, relative or absolute,
/// at the path's end or on its way, and what it points at is untouched.
#[test]
fn a_symlink_pointing_out_is_refused() {
    let scratch = Scratch::new("link_out");
    symlink("../outside/f", scratch.root("relative")).unwrap();
    symlink(scratch.outside("f"), scratch.root("absolute")).unwrap();
    symlink("../outside", scratch.root("dir")).unwrap();
    let root = scratch.root_fd();
    for path in ["relative", "absolute", "dir/f", "dir/new"] {
        let opened = beneath::open(root.as_fd(), p(path), OpenAs::Read, Links::Beneath);
        assert_eq!(code(opened), libc::EXDEV, "{path}");
        let written = beneath::open(root.as_fd(), p(path), write_as(0o644), Links::Beneath);
        assert_eq!(code(written), libc::EXDEV, "{path}");
        let stat = beneath::stat(root.as_fd(), p(path), FinalLink::Follow);
        assert_eq!(code(stat), libc::EXDEV, "{path}");
    }
    assert_eq!(fs::read_to_string(scratch.outside("f")).unwrap(), "outside");
    assert!(!scratch.outside("new").exists());
}

/// A relative symlink whose target stays inside is followed with
/// `Links::Beneath` and refused with `Links::Refused`, at the end or on the
/// way; an absolute one is refused even when it names an entry inside.
#[test]
fn a_symlink_pointing_in_is_followed_or_refused_by_flag() {
    let scratch = Scratch::new("link_in");
    fs::create_dir(scratch.root("sub")).unwrap();
    fs::write(scratch.root("sub/f"), "inside").unwrap();
    symlink("sub", scratch.root("in")).unwrap();
    symlink(scratch.root("sub"), scratch.root("absolute")).unwrap();
    let root = scratch.root_fd();

    let dir = beneath::open(root.as_fd(), p("in"), OpenAs::Directory, Links::Beneath).unwrap();
    assert!(is_entry(dir.as_fd(), &scratch.root("sub")));
    let file = beneath::open(root.as_fd(), p("in/f"), OpenAs::Read, Links::Beneath).unwrap();
    assert_eq!(read_all(file), "inside");

    for path in ["in", "in/f", "sub/../in"] {
        let how = if path == "in/f" {
            OpenAs::Read
        } else {
            OpenAs::Directory
        };
        let result = beneath::open(root.as_fd(), p(path), how, Links::Refused);
        assert_eq!(code(result), libc::ELOOP, "{path}");
    }
    let plain = beneath::open(root.as_fd(), p("sub"), OpenAs::Directory, Links::Refused);
    assert!(plain.is_ok());

    for path in ["absolute", "absolute/f"] {
        let result = beneath::open(root.as_fd(), p(path), OpenAs::Read, Links::Beneath);
        assert_eq!(code(result), libc::EXDEV, "{path}");
    }
}

/// A magic link is refused, at the path's end or on its way, though it
/// lies beneath the descriptor; `stat` keeping the final link reports the
/// link itself.
#[test]
fn a_magic_link_is_refused() {
    let scratch = Scratch::new("magic");
    fs::write(scratch.root("f"), "inside").unwrap();
    let held = File::open(scratch.root("f")).unwrap();
    let held_fd = std::os::fd::AsRawFd::as_raw_fd(&held).to_string();
    let proc_fds = File::open("/proc/self/fd").unwrap();
    let result = beneath::open(proc_fds.as_fd(), p(&held_fd), OpenAs::Read, Links::Beneath);
    assert_eq!(code(result), libc::ELOOP);
    let result = beneath::stat(proc_fds.as_fd(), p(&held_fd), FinalLink::Follow);
    assert_eq!(code(result), libc::ELOOP);
    let kept = beneath::stat(proc_fds.as_fd(), p(&held_fd), FinalLink::Keep).unwrap();
    assert_eq!(kept.kind, FileKind::Symlink);

    let proc_self = File::open("/proc/self").unwrap();
    for path in [
        format!("fd/{held_fd}"),
        "cwd/.".to_owned(),
        "root/etc".to_owned(),
    ] {
        let how = if path.starts_with("fd/") {
            OpenAs::Read
        } else {
            OpenAs::Directory
        };
        let result = beneath::open(proc_self.as_fd(), p(&path), how, Links::Beneath);
        assert_eq!(code(result), libc::ELOOP, "{path}");
    }
}

/// `.` and `..` that stay beneath the descriptor resolve as they would
/// anywhere.
#[test]
fn dots_that_stay_inside_resolve() {
    let scratch = Scratch::new("dots");
    fs::create_dir_all(scratch.root("a/b")).unwrap();
    fs::write(scratch.root("f"), "inside").unwrap();
    let root = scratch.root_fd();
    for path in ["f", "./f", "a/../f", "a/b/../.././f", "a/./b/../../f"] {
        let fd = beneath::open(root.as_fd(), p(path), OpenAs::Read, Links::Beneath).unwrap();
        assert!(is_entry(fd.as_fd(), &scratch.root("f")), "{path}");
    }
    for path in [".", "a/..", "./a/b/../.."] {
        let fd = beneath::open(root.as_fd(), p(path), OpenAs::Directory, Links::Beneath).unwrap();
        assert!(is_entry(fd.as_fd(), &scratch.root("")), "{path}");
    }
}

/// While another thread moves a directory on the path out of the tree and
/// back, no open returns a descriptor on anything but the entry inside: an
/// open fails (`ENOENT` while the directory is out, `EXDEV` when the walk
/// is caught climbing out at every try, `EAGAIN` once the retries run out)
/// or opens the inside entry. The path descends far below the moved
/// directory and climbs back past it, so a move lands mid-walk often.
#[test]
fn a_rename_racing_the_opens_never_opens_outside() {
    const DEPTH: usize = 24;
    let scratch = Scratch::new("race");
    let deep: String =
        (0..DEPTH).fold(String::new(), |deep, level| deep + "/" + &level.to_string());
    fs::create_dir_all(scratch.root(&format!("a/b{deep}"))).unwrap();
    fs::write(scratch.root("a/x"), "inside").unwrap();
    // the path is `a/x` with `b` inside, and `outside/x` with `b` moved there
    fs::write(scratch.outside("x"), "outside").unwrap();
    let path = format!("a/b{deep}/{}x", "../".repeat(DEPTH + 1));
    let root = scratch.root_fd();
    let inside = fs::metadata(scratch.root("a/x")).unwrap().ino();

    let stop = Arc::new(AtomicBool::new(false));
    let mover = {
        let stop = Arc::clone(&stop);
        let (inside, out) = (scratch.root("a/b"), scratch.outside("b"));
        std::thread::spawn(move || {
            let mut moves = 0u64;
            while !stop.load(Ordering::Relaxed) {
                fs::rename(&inside, &out).unwrap();
                fs::rename(&out, &inside).unwrap();
                moves += 2;
            }
            moves
        })
    };
    let (mut opened, mut outside, mut missing, mut climbing, mut raced) = (0u64, 0, 0, 0, 0);
    let mut unexpected = None;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        match beneath::open(root.as_fd(), p(&path), OpenAs::Read, Links::Beneath) {
            Ok(fd) => {
                // counted, not asserted here, so the mover stops before a failure
                if File::from(fd).metadata().unwrap().ino() == inside {
                    opened += 1;
                } else {
                    outside += 1;
                }
            }
            Err(error) => match error.raw_os_error() {
                Some(libc::ENOENT) => missing += 1,
                Some(libc::EXDEV) => climbing += 1,
                Some(libc::EAGAIN) => raced += 1,
                _ => {
                    unexpected = Some(error);
                    break;
                }
            },
        }
    }
    stop.store(true, Ordering::Relaxed);
    let moves = mover.join().unwrap();
    eprintln!(
        "race: {moves} moves; {opened} opened inside, {outside} outside, {missing} ENOENT, \
         {climbing} EXDEV, {raced} EAGAIN"
    );
    assert!(unexpected.is_none(), "{unexpected:?}");
    assert_eq!(outside, 0, "an open reached outside the tree");
    assert!(opened > 0 && moves > 0);
}

/// Runs `check` over and over for a second, or until it answers, while another
/// thread runs `change` over and over: what it answered.
///
/// Where the two share a CPU `check` may never meet a `change` half way, so a
/// test takes no answer as its pass, never as proof that they met. The retry
/// itself is held without a race by `beneath`'s unit test of it.
fn while_changing<T>(change: impl Fn() + Sync, mut check: impl FnMut() -> Option<T>) -> Option<T> {
    let is_done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !is_done.load(Ordering::Relaxed) {
                change();
            }
        });
        let started = Instant::now();
        let mut answer = None;
        while answer.is_none() && started.elapsed() < Duration::from_secs(1) {
            answer = check();
        }
        is_done.store(true, Ordering::Relaxed);
        answer
    })
}

/// A directory moved out of the tree and back as a path through it is walked is
/// there or missing, never a path that leaves the tree, whatever the call and
/// however it treats symlinks.
#[test]
fn a_directory_moved_out_as_it_s_walked_is_no_escape() {
    let scratch = Scratch::new("moved_out");
    fs::create_dir_all(scratch.root("a/b")).unwrap();
    fs::write(scratch.root("a/b/f"), "inside").unwrap();
    let root = scratch.root_fd();
    let root = root.as_fd();
    let (inside, out) = (scratch.root("a"), scratch.outside("a"));
    let open = |path, how, links| beneath::open(root, p(path), how, links).map(drop);
    let calls: [(&str, &dyn Fn() -> io::Result<()>); 8] = [
        ("read", &|| open("a/b/f", OpenAs::Read, Links::Beneath)),
        ("write", &|| open("a/b/f", write_as(0o644), Links::Beneath)),
        ("directory", &|| {
            open("a/b", OpenAs::Directory, Links::Refused)
        }),
        ("in root", &|| open("a/b/f", OpenAs::Path, Links::InRoot)),
        ("not final", &|| {
            open("a/b/f", OpenAs::Path, Links::NotFinal)
        }),
        ("stat", &|| {
            beneath::stat(root, p("a/b/f"), FinalLink::Follow).map(drop)
        }),
        ("list", &|| beneath::read_dir(root, p("a/b")).map(drop)),
        ("last", &|| Last::open(root, p("a/b/f")).map(drop)),
    ];
    let failed = while_changing(
        || {
            fs::rename(&inside, &out).unwrap();
            fs::rename(&out, &inside).unwrap();
        },
        || {
            calls.iter().find_map(|(name, call)| {
                let error = call().err()?;
                (error.raw_os_error() != Some(libc::ENOENT)).then_some((*name, error))
            })
        },
    );
    assert!(failed.is_none(), "{failed:?}");
}

/// A symlink out of the tree swapped with one inside it as a path is opened gets
/// the open nothing outside: it opens what's inside, or fails as leaving.
#[test]
fn a_symlink_swapped_between_tries_never_opens_outside() {
    let scratch = Scratch::new("swapped");
    fs::create_dir(scratch.root("in")).unwrap();
    fs::write(scratch.root("in/f"), "inside").unwrap();
    let root = scratch.root_fd();
    let link = scratch.root("link");
    symlink("in", &link).unwrap();
    let wrong = while_changing(
        || {
            for target in [p("../outside"), p("in"), &scratch.outside(""), p("in")] {
                symlink(target, scratch.root("next")).unwrap();
                fs::rename(scratch.root("next"), &link).unwrap();
            }
        },
        || match beneath::open(root.as_fd(), p("link/f"), OpenAs::Read, Links::Beneath) {
            Ok(fd) => Some(read_all(fd)).filter(|text| text != "inside"),
            Err(error) => (error.raw_os_error() != Some(libc::EXDEV)).then(|| error.to_string()),
        },
    );
    assert_eq!(wrong, None);
}

// --- each call

/// `open` reads a file, writes one with its mode, replaces one, and writes
/// through a final symlink inside to its target, a dangling one making it.
#[test]
fn open_reads_and_writes_beneath() {
    let scratch = Scratch::new("open");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "old contents").unwrap();
    symlink("f", scratch.root("to_f")).unwrap();
    symlink("made", scratch.root("dangling")).unwrap();
    let root = scratch.root_fd();

    let fd = beneath::open(root.as_fd(), p("f"), OpenAs::Read, Links::Beneath).unwrap();
    assert_eq!(read_all(fd), "old contents");

    let write = write_as(0o600);
    let fd = beneath::open(root.as_fd(), p("new"), write, Links::Beneath).unwrap();
    io::Write::write_all(&mut File::from(fd), b"new").unwrap();
    assert_eq!(fs::read_to_string(scratch.root("new")).unwrap(), "new");
    let mode = fs::metadata(scratch.root("new")).unwrap().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let fd = beneath::open(root.as_fd(), p("to_f"), write, Links::Beneath).unwrap();
    io::Write::write_all(&mut File::from(fd), b"x").unwrap();
    assert_eq!(fs::read_to_string(scratch.root("f")).unwrap(), "x");
    assert!(
        fs::symlink_metadata(scratch.root("to_f"))
            .unwrap()
            .is_symlink()
    );

    let fd = beneath::open(root.as_fd(), p("dangling"), write, Links::Beneath).unwrap();
    drop(fd);
    assert!(scratch.root("made").is_file());

    assert_eq!(
        code(beneath::open(root.as_fd(), p("d"), write, Links::Beneath)),
        libc::EISDIR
    );
    assert_eq!(
        code(beneath::open(
            root.as_fd(),
            p("missing/f"),
            write,
            Links::Beneath
        )),
        libc::ENOENT
    );
    assert_eq!(
        code(beneath::open(
            root.as_fd(),
            p("f/x"),
            OpenAs::Read,
            Links::Beneath
        )),
        libc::ENOTDIR
    );
    let too_wide = write_as(0o10000);
    assert_eq!(
        code(beneath::open(
            root.as_fd(),
            p("wide"),
            too_wide,
            Links::Beneath
        )),
        libc::EINVAL
    );
}

/// `Create::New` makes only a new file: any entry there, a dangling symlink
/// included, fails with `EEXIST` and is left as it was.
#[test]
fn create_new_refuses_any_entry_there() {
    let scratch = Scratch::new("create_new");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "kept").unwrap();
    symlink("f", scratch.root("to_f")).unwrap();
    symlink("made", scratch.root("dangling")).unwrap();
    let root = scratch.root_fd();
    let create_new = OpenAs::Write {
        create: Create::New,
        append: false,
        mode: 0o644,
    };

    let fd = beneath::open(root.as_fd(), p("new"), create_new, Links::Beneath).unwrap();
    drop(fd);
    assert!(scratch.root("new").is_file());

    for path in ["new", "f", "to_f", "dangling", "d"] {
        let result = beneath::open(root.as_fd(), p(path), create_new, Links::Beneath);
        assert_eq!(code(result), libc::EEXIST, "{path}");
    }
    assert_eq!(fs::read_to_string(scratch.root("f")).unwrap(), "kept");
    assert!(!scratch.root("made").exists());
}

/// `Create::Never` opens only a file there, emptied as it opens, and
/// `append` keeps what a file holds, each write landing at its end, made or
/// not as `create` says.
#[test]
fn a_write_opens_as_create_and_append_say() {
    let scratch = Scratch::new("write_as");
    fs::write(scratch.root("f"), "kept").unwrap();
    let root = scratch.root_fd();
    let never = |append| OpenAs::Write {
        create: Create::Never,
        append,
        mode: 0o644,
    };
    assert_eq!(
        code(beneath::open(
            root.as_fd(),
            p("missing"),
            never(false),
            Links::Beneath
        )),
        libc::ENOENT
    );
    assert_eq!(
        code(beneath::open(
            root.as_fd(),
            p("missing"),
            never(true),
            Links::Beneath
        )),
        libc::ENOENT
    );
    let fd = beneath::open(root.as_fd(), p("f"), never(true), Links::Beneath).unwrap();
    io::Write::write_all(&mut File::from(fd), b"+more").unwrap();
    assert_eq!(fs::read_to_string(scratch.root("f")).unwrap(), "kept+more");
    let appended = OpenAs::Write {
        create: Create::IfMissing,
        append: true,
        mode: 0o600,
    };
    for _ in 0..2 {
        let fd = beneath::open(root.as_fd(), p("log"), appended, Links::Beneath).unwrap();
        io::Write::write_all(&mut File::from(fd), b"line\n").unwrap();
    }
    assert_eq!(
        fs::read_to_string(scratch.root("log")).unwrap(),
        "line\nline\n"
    );
    assert_eq!(
        fs::metadata(scratch.root("log")).unwrap().mode() & 0o777,
        0o600
    );
    let fd = beneath::open(root.as_fd(), p("f"), never(false), Links::Beneath).unwrap();
    drop(fd);
    assert_eq!(fs::read_to_string(scratch.root("f")).unwrap(), "");
}

/// `Links::NotFinal` refuses a symlink at the path's end, for a read and a
/// write alike, and follows one on the way, beneath.
#[test]
fn not_final_refuses_only_the_final_link() {
    let scratch = Scratch::new("not_final");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("d/f"), "inside").unwrap();
    symlink("d/f", scratch.root("to_f")).unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    let root = scratch.root_fd();
    for how in [OpenAs::Read, write_as(0o644)] {
        let opened = beneath::open(root.as_fd(), p("to_f"), how, Links::NotFinal);
        assert_eq!(code(opened), libc::ELOOP, "{how:?}");
    }
    let fd = beneath::open(root.as_fd(), p("to_d/f"), OpenAs::Read, Links::NotFinal).unwrap();
    assert_eq!(read_all(fd), "inside");
    assert_eq!(fs::read_to_string(scratch.root("d/f")).unwrap(), "inside");
}

/// `stat_file` reports the open file, wherever its name went, and
/// `Reading::from_here` reads its rest from where it is, refused at once
/// when that's past its limit.
#[test]
fn an_open_file_stats_and_reads_from_where_it_is() {
    use std::io::Read as _;

    let scratch = Scratch::new("open_file");
    fs::write(scratch.root("f"), "0123456789").unwrap();
    let root = scratch.root_fd();
    let fd = beneath::open(root.as_fd(), p("f"), OpenAs::Read, Links::Beneath).unwrap();
    let mut file = File::from(fd);
    fs::rename(scratch.root("f"), scratch.root("g")).unwrap();
    let stat = beneath::stat_file(&file).unwrap();
    assert_eq!((stat.kind, stat.size, stat.nlink), (FileKind::File, 10, 1));
    let mut head = [0; 4];
    file.read_exact(&mut head).unwrap();
    let too_small = Reading::from_here(file.try_clone().unwrap(), 5).unwrap_err();
    assert_eq!(too_small.kind(), io::ErrorKind::FileTooLarge);
    let rest = Reading::from_here(file, 6).unwrap().to_end().unwrap();
    assert_eq!(rest, b"456789");
}

/// No open waits on a FIFO: a read with no writer fails at once as no
/// regular file, a write with no reader with `ENXIO`, and a regular file's
/// descriptor reads and writes as any other.
#[test]
fn no_open_waits_on_a_fifo() {
    let scratch = Scratch::new("fifo");
    let made = std::process::Command::new("mkfifo")
        .arg(scratch.root("pipe"))
        .status()
        .unwrap();
    assert!(made.success());
    fs::write(scratch.root("f"), "inside").unwrap();
    let root = scratch.root_fd();
    // on a thread, so an open that waits fails the test rather than hanging it
    let opened = {
        let root = root.try_clone().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // the write opens before any read of the FIFO, so no descriptor
            // on its read end exists: one a read opened and closed could
            // still be held by a child another test spawns, from its fork
            // until its exec, and the write would find a reader
            let write = write_as(0o644);
            let written = beneath::open(root.as_fd(), p("pipe"), write, Links::Beneath).map(drop);
            let read =
                beneath::open(root.as_fd(), p("pipe"), OpenAs::Read, Links::Beneath).map(drop);
            send.send((read, written)).unwrap();
        });
        receive.recv_timeout(Duration::from_secs(5))
    };
    let (read, written) = opened.unwrap_or_else(|_| panic!("an open of a FIFO waited"));
    assert!(beneath::is_not_regular(&read.unwrap_err()));
    assert_eq!(code(written), libc::ENXIO);

    let fd = beneath::open(root.as_fd(), p("f"), OpenAs::Read, Links::Beneath).unwrap();
    assert_eq!(read_all(fd), "inside");
}

/// Makes a FIFO at `path`.
fn mkfifo(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success());
}

/// How an open of contents ended, as data: opened, refused as no regular
/// file, or the OS code.
fn opened(result: io::Result<OwnedFd>) -> String {
    match result {
        Ok(_) => "opened".to_owned(),
        Err(error) if beneath::is_not_regular(&error) => "not regular".to_owned(),
        Err(error) => format!("os {}", code(Err::<(), _>(error))),
    }
}

/// Only a regular file opens for its contents, to read or to write, and
/// nothing waits: a FIFO with no writer, which would read as an empty
/// file, and one a writer holds, whose read would fail with `EAGAIN`, are
/// refused as no regular file, a directory with `EISDIR`, and a unix socket
/// fails the open (`ENXIO`); a symlink to each is what it reaches; a
/// regular file and one reached through a symlink open.
#[test]
fn only_a_regular_file_opens_for_its_contents() {
    let scratch = Scratch::new("only_regular");
    fs::write(scratch.root("f"), "inside").unwrap();
    fs::create_dir(scratch.root("d")).unwrap();
    mkfifo(&scratch.root("fifo"));
    mkfifo(&scratch.root("held_fifo"));
    let _socket = std::os::unix::net::UnixListener::bind(scratch.root("sock")).unwrap();
    for name in ["f", "d", "fifo", "held_fifo", "sock"] {
        symlink(name, scratch.root(&format!("to_{name}"))).unwrap();
    }
    // a writer, and a reader, on the held FIFO: `O_RDWR` opens a FIFO at once
    let _held = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(scratch.root("held_fifo"))
        .unwrap();
    let root = scratch.root_fd();
    let not_regular = "not regular".to_owned();
    let eisdir = format!("os {}", libc::EISDIR);
    let enxio = format!("os {}", libc::ENXIO);
    // on a thread, so an open or a read that waits fails the test rather
    // than hanging it
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let paths = ["f", "d", "fifo", "held_fifo", "sock"]
            .into_iter()
            .flat_map(|name| [name.to_owned(), format!("to_{name}")]);
        // every write opens before any read, so the FIFO with no reader has
        // none: a descriptor a read opened and closed could still be held by
        // a child another test spawns, from its fork until its exec
        let mut written = Vec::new();
        for path in paths {
            let write = write_as(0o644);
            let opening = beneath::open(root.as_fd(), p(&path), write, Links::Beneath);
            written.push((path, opened(opening)));
        }
        let mut ended = Vec::new();
        for (path, written) in written {
            let read = beneath::open(root.as_fd(), p(&path), OpenAs::Read, Links::Beneath);
            let whole = read_whole(root.as_fd(), p(&path)).map(|_| ());
            let whole = whole.map_or_else(|error| opened(Err(error)), |()| "opened".to_owned());
            ended.push((path, opened(read), written, whole));
        }
        send.send(ended).unwrap();
    });
    let ended = receive
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or_else(|_| panic!("an open or a read waited"));
    let ok = "opened".to_owned();
    let expected = |name: &str| match name {
        "f" => [ok.clone(), ok.clone(), ok.clone()],
        "d" => [eisdir.clone(), eisdir.clone(), eisdir.clone()],
        // the write finds the FIFO with no reader, so the kernel refuses it
        "fifo" => [not_regular.clone(), enxio.clone(), not_regular.clone()],
        "held_fifo" => [
            not_regular.clone(),
            not_regular.clone(),
            not_regular.clone(),
        ],
        "sock" => [enxio.clone(), enxio.clone(), enxio.clone()],
        _ => unreachable!(),
    };
    assert_eq!(ended.len(), 10);
    for (path, read, written, whole) in ended {
        assert_eq!(
            [read, written, whole],
            expected(path.trim_start_matches("to_")),
            "{path}"
        );
    }
    // the write through the regular file emptied it, and nothing else
    assert_eq!(fs::read(scratch.root("f")).unwrap(), b"");
}

/// A device opens for its contents no more than a FIFO does: `/dev/null`,
/// which reads as empty, and `/dev/zero`, which never ends, are refused at
/// once as no regular file.
#[test]
fn a_device_is_refused_as_no_regular_file() {
    let dev = File::open("/dev").unwrap();
    for name in ["null", "zero"] {
        let read = beneath::open(dev.as_fd(), p(name), OpenAs::Read, Links::Beneath);
        assert_eq!(opened(read), "not regular", "{name}");
        let error = beneath::open_read(dev.as_fd(), p(name)).unwrap_err();
        assert!(beneath::is_not_regular(&error), "{name}: {error}");
    }
}

/// The whole regular file at `path` beneath `dir`, as a [`beneath::Reading`]
/// reads it at once.
fn read_whole(dir: BorrowedFd<'_>, path: &Path) -> io::Result<Vec<u8>> {
    beneath::open_read(dir, path).and_then(Reading::to_end)
}

/// The whole regular file at `path` beneath `dir`, as a [`beneath::Reading`]
/// reads it into a buffer of the size it reported, then the rest, `change`
/// called on the file's path between the open and the reads; with how many
/// bytes the size and the fill took.
fn read_in_parts(
    dir: BorrowedFd<'_>,
    path: &Path,
    change: impl FnOnce(),
) -> io::Result<(Vec<u8>, usize, usize)> {
    let mut reading = beneath::open_read(dir, path)?;
    change();
    let mut bytes = vec![0; reading.size()];
    let filled = reading.fill(&mut bytes)?;
    let size = bytes.len();
    bytes.truncate(filled);
    bytes.extend(reading.rest()?);
    Ok((bytes, size, filled))
}

/// A whole file's read, at once or in parts, reads an empty one, one
/// through a symlink beneath, and a `/proc` file that reports a size of 0,
/// to its end, never trusting the size; and fails as an open of contents
/// fails.
#[test]
fn read_reads_a_whole_file_to_its_end() {
    let scratch = Scratch::new("read");
    let large: Vec<u8> = (0..200_000u32).flat_map(u32::to_le_bytes).collect();
    fs::write(scratch.root("large"), &large).unwrap();
    fs::write(scratch.root("empty"), "").unwrap();
    symlink("large", scratch.root("to_large")).unwrap();
    fs::create_dir(scratch.root("d")).unwrap();
    let root = scratch.root_fd();
    assert_eq!(read_whole(root.as_fd(), p("large")).unwrap(), large);
    assert_eq!(read_whole(root.as_fd(), p("to_large")).unwrap(), large);
    assert_eq!(read_whole(root.as_fd(), p("empty")).unwrap(), b"");

    let proc_self = File::open("/proc/self").unwrap();
    let size = beneath::stat(proc_self.as_fd(), p("status"), FinalLink::Follow)
        .unwrap()
        .size;
    assert_eq!(size, 0, "a /proc file reports no size");
    let status = read_whole(proc_self.as_fd(), p("status")).unwrap();
    assert!(
        status.starts_with(b"Name:"),
        "{}",
        String::from_utf8_lossy(&status)
    );
    let (status, size, filled) = read_in_parts(proc_self.as_fd(), p("status"), || {}).unwrap();
    assert_eq!((size, filled), (0, 0));
    assert!(
        status.starts_with(b"Name:"),
        "{}",
        String::from_utf8_lossy(&status)
    );
    for path in ["large", "to_large", "empty"] {
        let (bytes, size, filled) = read_in_parts(root.as_fd(), p(path), || {}).unwrap();
        assert_eq!((size, filled), (bytes.len(), bytes.len()), "{path}");
        assert_eq!(bytes, fs::read(scratch.root(path)).unwrap(), "{path}");
    }

    for (path, expected) in [
        ("missing", libc::ENOENT),
        ("d", libc::EISDIR),
        ("large/", libc::ENOTDIR),
        ("../outside/f", libc::EXDEV),
    ] {
        assert_eq!(code(read_whole(root.as_fd(), p(path))), expected, "{path}");
    }
}

/// A file that grows or shrinks after it reported its size is read to the
/// end it has when read: a grown one's size filled, the rest read after;
/// a shrunk one's filled short, with no rest.
#[test]
fn a_read_reads_the_size_the_file_has_when_read() {
    use std::io::Write as _;
    let scratch = Scratch::new("read_changing");
    fs::write(scratch.root("grows"), "12345").unwrap();
    fs::write(scratch.root("shrinks"), "12345").unwrap();
    let root = scratch.root_fd();
    let grown = read_in_parts(root.as_fd(), p("grows"), || {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(scratch.root("grows"))
            .unwrap();
        file.write_all(b"6789").unwrap();
    });
    assert_eq!(grown.unwrap(), (b"123456789".to_vec(), 5, 5));
    let shrunk = read_in_parts(root.as_fd(), p("shrinks"), || {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(scratch.root("shrinks"))
            .unwrap();
        file.set_len(2).unwrap();
    });
    assert_eq!(shrunk.unwrap(), (b"12".to_vec(), 5, 2));
}

/// `read_link` reads a symlink's target as stored, whatever it points at,
/// out of the tree, absolute, or nowhere, and its bytes when they aren't
/// UTF-8; the final symlink followed, or any other entry, is `EINVAL`, and a
/// path out of the tree is refused as any other.
#[test]
fn read_link_reads_a_target_as_stored() {
    let scratch = Scratch::new("read_link");
    fs::write(scratch.root("f"), "").unwrap();
    fs::create_dir(scratch.root("d")).unwrap();
    symlink("../outside/f", scratch.root("out")).unwrap();
    symlink("/etc/hostname", scratch.root("absolute")).unwrap();
    symlink("missing", scratch.root("dangling")).unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    symlink(OsStr::from_bytes(b"not\xffutf8"), scratch.root("bytes")).unwrap();
    // the longest target Linux stores, `PATH_MAX` less its NUL
    let long = format!("{}x", "x/".repeat(2047));
    symlink(&long, scratch.root("long")).unwrap();
    let root = scratch.root_fd();
    for (path, target) in [
        ("out", &b"../outside/f"[..]),
        ("absolute", b"/etc/hostname"),
        ("dangling", b"missing"),
        ("d/../to_d", b"d"),
        ("bytes", b"not\xffutf8"),
        ("long", long.as_bytes()),
    ] {
        let read = beneath::read_link(root.as_fd(), p(path), FinalLink::Keep).unwrap();
        assert_eq!(read.as_bytes(), target, "{path}");
    }
    for (path, final_link, expected) in [
        ("f", FinalLink::Keep, libc::EINVAL),
        ("d", FinalLink::Keep, libc::EINVAL),
        (".", FinalLink::Keep, libc::EINVAL),
        ("to_d", FinalLink::Follow, libc::EINVAL),
        ("to_d/", FinalLink::Follow, libc::EINVAL),
        ("missing", FinalLink::Keep, libc::ENOENT),
        ("out", FinalLink::Follow, libc::EXDEV),
        ("../outside/f", FinalLink::Keep, libc::EXDEV),
    ] {
        let result = beneath::read_link(root.as_fd(), p(path), final_link);
        assert_eq!(code(result), expected, "{path} {final_link:?}");
    }
}

/// `OpenAs::Directory` opens a directory only, and `Links::Refused` opens
/// one reached by its own name only.
#[test]
fn open_as_a_directory() {
    let scratch = Scratch::new("directory");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "").unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    let root = scratch.root_fd();
    for links in [Links::Beneath, Links::Refused] {
        let fd = beneath::open(root.as_fd(), p("d"), OpenAs::Directory, links).unwrap();
        assert!(is_entry(fd.as_fd(), &scratch.root("d")));
        let result = beneath::open(root.as_fd(), p("f"), OpenAs::Directory, links);
        assert_eq!(code(result), libc::ENOTDIR);
    }
    let result = beneath::open(root.as_fd(), p("to_d"), OpenAs::Directory, Links::Refused);
    assert_eq!(code(result), libc::ELOOP);
    let result = beneath::open(root.as_fd(), p(""), OpenAs::Directory, Links::Beneath);
    assert_eq!(code(result), libc::ENOENT);
    let error =
        beneath::open(root.as_fd(), p("d\0"), OpenAs::Directory, Links::Beneath).unwrap_err();
    assert_eq!(
        (error.kind(), error.raw_os_error()),
        (io::ErrorKind::InvalidInput, None)
    );
}

/// `stat` reports a file's, a directory's, and a symlink's kind, size,
/// mode, modification time, and link count, the link kept or followed.
#[test]
fn stat_reports_each_kind() {
    let scratch = Scratch::new("stat");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "12345").unwrap();
    fs::set_permissions(scratch.root("f"), fs::Permissions::from_mode(0o640)).unwrap();
    symlink("f", scratch.root("to_f")).unwrap();
    symlink("gone", scratch.root("dangling")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(scratch.root("sock")).unwrap();
    let root = scratch.root_fd();

    let f = beneath::stat(root.as_fd(), p("f"), FinalLink::Keep).unwrap();
    let there = fs::metadata(scratch.root("f")).unwrap();
    assert_eq!(
        f,
        Stat {
            kind: FileKind::File,
            size: 5,
            mode: 0o640,
            mtime_sec: there.mtime(),
            mtime_nsec: u32::try_from(there.mtime_nsec()).unwrap(),
            nlink: 1,
        }
    );
    fs::hard_link(scratch.root("f"), scratch.root("f2")).unwrap();
    let linked = beneath::stat(root.as_fd(), p("f"), FinalLink::Keep).unwrap();
    assert_eq!(linked.nlink, 2);
    fs::remove_file(scratch.root("f2")).unwrap();
    let followed = beneath::stat(root.as_fd(), p("to_f"), FinalLink::Follow).unwrap();
    assert_eq!(followed, f);
    let kept = beneath::stat(root.as_fd(), p("to_f"), FinalLink::Keep).unwrap();
    assert_eq!((kept.kind, kept.size), (FileKind::Symlink, 1));
    let dangling = beneath::stat(root.as_fd(), p("dangling"), FinalLink::Keep).unwrap();
    assert_eq!(dangling.kind, FileKind::Symlink);
    let d = beneath::stat(root.as_fd(), p("d"), FinalLink::Follow).unwrap();
    assert_eq!(d.kind, FileKind::Directory);
    let sock = beneath::stat(root.as_fd(), p("sock"), FinalLink::Follow).unwrap();
    assert_eq!(sock.kind, FileKind::Other);

    for (path, final_link, expected) in [
        ("dangling", FinalLink::Follow, libc::ENOENT),
        ("missing", FinalLink::Keep, libc::ENOENT),
        ("f/", FinalLink::Keep, libc::ENOTDIR),
        ("f/x", FinalLink::Keep, libc::ENOTDIR),
    ] {
        let result = beneath::stat(root.as_fd(), p(path), final_link);
        assert_eq!(code(result), expected, "{path}");
    }
}

/// `sync_dir` syncs a directory beneath, its own included, and refuses a
/// file and any symlink, even to a directory beneath.
#[test]
fn sync_dir_syncs_only_a_directory() {
    let scratch = Scratch::new("sync_dir");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "").unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    let root = scratch.root_fd();
    beneath::sync_dir(root.as_fd(), p(".")).unwrap();
    beneath::sync_dir(root.as_fd(), p("d")).unwrap();
    for (path, expected) in [
        ("f", libc::ENOTDIR),
        ("to_d", libc::ELOOP),
        ("missing", libc::ENOENT),
        ("..", libc::EXDEV),
    ] {
        assert_eq!(
            code(beneath::sync_dir(root.as_fd(), p(path))),
            expected,
            "{path}"
        );
    }
}

/// `mtime_ms` is the double Node's `mtimeMs` is, each value here printed by
/// Node 26 for a file with that time.
#[test]
fn mtime_ms_is_node_s_double() {
    for (sec, nsec, node) in [
        (1_700_000_000, 123_456_789, "1700000000123.4568"),
        (1, 1, "1000.000001"),
        (1_763_200_000, 999_999_999, "1763200001000"),
        (0, 1000, "0.001"),
        (-2, 500_000_000, "-1500"),
        (-1, 999_999_999, "-9.999999974752427e-7"),
    ] {
        let node: f64 = node.parse().unwrap();
        let stat = Stat {
            kind: FileKind::File,
            size: 0,
            mode: 0,
            mtime_sec: sec,
            mtime_nsec: nsec,
            nlink: 1,
        };
        assert_eq!(
            stat.mtime_ms().to_bits(),
            f64::to_bits(node),
            "{sec} {nsec}"
        );
    }
}

/// `read_dir` lists every entry but `.` and `..`, with its kind, names as
/// bytes, across as many reads as the directory takes.
#[test]
fn read_dir_lists_names_as_bytes() {
    let scratch = Scratch::new("read_dir");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::create_dir(scratch.root("d/sub")).unwrap();
    fs::write(scratch.root("d/f"), "").unwrap();
    symlink("sub", scratch.root("d/link")).unwrap();
    fs::write(
        scratch.root("d").join(OsStr::from_bytes(b"not\xffutf8")),
        "",
    )
    .unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    fs::create_dir(scratch.root("many")).unwrap();
    let long = "n".repeat(60);
    for i in 0..600 {
        fs::write(scratch.root("many").join(format!("{long}{i}")), "").unwrap();
    }
    let root = scratch.root_fd();

    for path in ["d", "to_d"] {
        let mut entries = beneath::read_dir(root.as_fd(), p(path)).unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let expected = [
            (&b"f"[..], FileKind::File),
            (b"link", FileKind::Symlink),
            (b"not\xffutf8", FileKind::File),
            (b"sub", FileKind::Directory),
        ];
        let expected = expected.map(|(name, kind)| DirEntry {
            name: OsStr::from_bytes(name).to_owned(),
            kind: Some(kind),
        });
        assert_eq!(entries, expected, "{path}");
    }

    let many = beneath::read_dir(root.as_fd(), p("many")).unwrap();
    assert_eq!(many.len(), 600);
    let mut names: Vec<_> = many.into_iter().map(|entry| entry.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 600);

    let empty = beneath::read_dir(root.as_fd(), p("d/sub")).unwrap();
    assert!(empty.is_empty());

    for (path, expected) in [
        ("d/f", libc::ENOTDIR),
        ("missing", libc::ENOENT),
        ("../outside", libc::EXDEV),
    ] {
        assert_eq!(
            code(beneath::read_dir(root.as_fd(), p(path))),
            expected,
            "{path}"
        );
    }
}

/// [`Last::mkdir`] of `path`'s last component beneath `dir`.
fn mkdir(dir: BorrowedFd<'_>, path: &Path, mode: u32) -> io::Result<()> {
    Last::open(dir, path)?.mkdir(mode)
}

/// [`Last::remove_file`] of `path`'s last component beneath `dir`.
fn remove_file(dir: BorrowedFd<'_>, path: &Path) -> io::Result<()> {
    Last::open(dir, path)?.remove_file()
}

/// [`Last::remove_dir`] of `path`'s last component beneath `dir`.
fn remove_dir(dir: BorrowedFd<'_>, path: &Path) -> io::Result<()> {
    Last::open(dir, path)?.remove_dir()
}

/// [`Last::remove_tree`] of `path`'s last component beneath `dir`.
fn remove_tree(dir: BorrowedFd<'_>, path: &Path) -> io::Result<()> {
    Last::open(dir, path)?.remove_tree()
}

/// [`Last::rename_to`] of `from` beneath `from_dir` to `to` beneath `to_dir`.
fn rename(
    from_dir: BorrowedFd<'_>,
    from: &Path,
    to_dir: BorrowedFd<'_>,
    to: &Path,
) -> io::Result<()> {
    Last::open(from_dir, from)?.rename_to(&Last::open(to_dir, to)?)
}

/// `mkdir` makes a directory beneath, and fails on any entry there, a
/// missing or non-directory parent, and a parent that leaves the tree.
#[test]
fn mkdir_beneath() {
    let scratch = Scratch::new("mkdir");
    fs::write(scratch.root("f"), "").unwrap();
    symlink("gone", scratch.root("dangling")).unwrap();
    symlink("../outside", scratch.root("out")).unwrap();
    let root = scratch.root_fd();

    mkdir(root.as_fd(), p("d"), 0o755).unwrap();
    mkdir(root.as_fd(), p("d/e/"), 0o700).unwrap();
    assert!(scratch.root("d/e").is_dir());
    let mode = fs::metadata(scratch.root("d/e")).unwrap().mode() & 0o777;
    assert_eq!(mode, 0o700);

    for (path, expected) in [
        ("d", libc::EEXIST),
        ("f", libc::EEXIST),
        ("dangling", libc::EEXIST),
        ("missing/d", libc::ENOENT),
        ("f/d", libc::ENOTDIR),
        ("../d", libc::EXDEV),
        ("out/d", libc::EXDEV),
        ("/d", libc::EXDEV),
    ] {
        assert_eq!(
            code(mkdir(root.as_fd(), p(path), 0o755)),
            expected,
            "{path}"
        );
    }
    assert!(!scratch.root("gone").exists());
    assert!(!scratch.outside("d").exists());
}

/// `mkdir` in a directory the process may not write fails with `EACCES`.
#[test]
fn mkdir_without_permission() {
    require_modes_bind("mkdir_without_permission");
    let scratch = Scratch::new("mkdir_denied");
    fs::create_dir(scratch.root("locked")).unwrap();
    fs::set_permissions(scratch.root("locked"), fs::Permissions::from_mode(0o500)).unwrap();
    let root = scratch.root_fd();
    assert_eq!(
        code(mkdir(root.as_fd(), p("locked/d"), 0o755)),
        libc::EACCES
    );
}

/// `remove_file` removes a file or a symlink, never its target, and fails
/// on a directory, a missing entry, a trailing `/`, and a path that leaves
/// the tree.
#[test]
fn remove_file_beneath() {
    let scratch = Scratch::new("remove_file");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("d/f"), "").unwrap();
    fs::write(scratch.root("f"), "").unwrap();
    symlink("f", scratch.root("to_f")).unwrap();
    symlink("../outside", scratch.root("out")).unwrap();
    symlink("../outside/f", scratch.root("to_out")).unwrap();
    let root = scratch.root_fd();

    remove_file(root.as_fd(), p("d/f")).unwrap();
    assert!(!scratch.root("d/f").exists());
    remove_file(root.as_fd(), p("to_f")).unwrap();
    assert!(scratch.root("f").is_file());
    // a link pointing out is removed itself, its target untouched
    remove_file(root.as_fd(), p("to_out")).unwrap();
    assert!(scratch.outside("f").is_file());

    for (path, expected) in [
        ("d", libc::EISDIR),
        ("missing", libc::ENOENT),
        ("f/", libc::ENOTDIR),
        ("out/f", libc::EXDEV),
        ("../outside/f", libc::EXDEV),
    ] {
        assert_eq!(code(remove_file(root.as_fd(), p(path))), expected, "{path}");
    }
    assert!(scratch.outside("f").is_file());
}

/// `remove_dir` removes an empty directory, and fails on one with entries,
/// on a file, on a symlink to a directory (with a trailing `/` or not), and
/// on a path that leaves the tree.
#[test]
fn remove_dir_beneath() {
    let scratch = Scratch::new("remove_dir");
    fs::create_dir_all(scratch.root("full/sub")).unwrap();
    fs::create_dir(scratch.root("empty")).unwrap();
    fs::create_dir(scratch.root("target")).unwrap();
    fs::write(scratch.root("f"), "").unwrap();
    symlink("target", scratch.root("link")).unwrap();
    fs::create_dir(scratch.outside("empty")).unwrap();
    symlink("../outside", scratch.root("out")).unwrap();
    let root = scratch.root_fd();

    remove_dir(root.as_fd(), p("empty/")).unwrap();
    assert!(!scratch.root("empty").exists());
    remove_dir(root.as_fd(), p("full/sub")).unwrap();

    fs::create_dir(scratch.root("full/sub")).unwrap();
    for (path, expected) in [
        ("full", libc::ENOTEMPTY),
        ("f", libc::ENOTDIR),
        ("link", libc::ENOTDIR),
        ("link/", libc::ENOTDIR),
        ("missing", libc::ENOENT),
        ("out/empty", libc::EXDEV),
    ] {
        assert_eq!(code(remove_dir(root.as_fd(), p(path))), expected, "{path}");
    }
    assert!(scratch.root("target").is_dir());
    assert!(scratch.outside("empty").is_dir());
}

/// `remove_tree` removes a file, a symlink, never its target, and a
/// directory with everything in it, a symlink inside to a directory or
/// out of the tree removed as a link, and fails on a missing entry, a
/// symlink named with a trailing `/`, a parent that leaves the tree, and a
/// directory inside it the process may not change, which it leaves with
/// what it couldn't remove.
#[test]
fn remove_tree_beneath() {
    require_modes_bind("remove_tree_beneath");
    let scratch = Scratch::new("remove_tree");
    for dir in ["t/sub/deep", "t/empty", "kept/locked/in"] {
        fs::create_dir_all(scratch.root(dir)).unwrap();
    }
    for file in ["t/f", "t/sub/g", "t/sub/deep/h", "f", "kept/locked/in/x"] {
        fs::write(scratch.root(file), "").unwrap();
    }
    symlink("../../outside", scratch.root("t/out")).unwrap();
    symlink("f", scratch.root("t/to_f")).unwrap();
    symlink("../f", scratch.root("t/sub/up")).unwrap();
    symlink("t", scratch.root("l")).unwrap();
    symlink("../outside", scratch.root("out")).unwrap();
    let root = scratch.root_fd();

    remove_tree(root.as_fd(), p("l")).unwrap();
    assert!(scratch.root("t/sub/deep/h").is_file());
    symlink("t", scratch.root("l")).unwrap();
    assert_eq!(code(remove_tree(root.as_fd(), p("l/"))), libc::ENOTDIR);
    remove_tree(root.as_fd(), p("t/")).unwrap();
    assert!(!scratch.root("t").exists());
    assert!(scratch.root("f").is_file());
    assert!(scratch.outside("f").is_file());
    remove_tree(root.as_fd(), p("f")).unwrap();
    assert!(!scratch.root("f").exists());
    for (path, expected) in [
        ("missing", libc::ENOENT),
        ("out/f", libc::EXDEV),
        ("../outside", libc::EXDEV),
    ] {
        assert_eq!(code(remove_tree(root.as_fd(), p(path))), expected, "{path}");
    }
    assert!(scratch.outside("f").is_file());

    fs::set_permissions(
        scratch.root("kept/locked"),
        fs::Permissions::from_mode(0o500),
    )
    .unwrap();
    let result = remove_tree(root.as_fd(), p("kept"));
    fs::set_permissions(
        scratch.root("kept/locked"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert_eq!(code(result), libc::EACCES);
    // `in` was emptied, but `locked` can't lose it
    assert!(scratch.root("kept/locked/in").is_dir());
    assert!(!scratch.root("kept/locked/in/x").exists());
}

/// A `Last` names its component as given, slashes after it kept, and its
/// parent when it opened one; its `stat` is `lstat`'s: a symlink not
/// followed, but for one a slash follows.
#[test]
fn a_last_component_is_held_in_its_parent() {
    let scratch = Scratch::new("last");
    fs::create_dir_all(scratch.root("d/e")).unwrap();
    symlink("d", scratch.root("l")).unwrap();
    let root = scratch.root_fd();
    let held = Last::open(root.as_fd(), p("d/e/")).unwrap();
    assert_eq!(held.name(), OsStr::new("e/"));
    assert!(is_entry(held.parent().unwrap(), &scratch.root("d")));
    let own = Last::open(root.as_fd(), p("l")).unwrap();
    assert!(own.parent().is_none());
    assert_eq!(own.stat().unwrap().kind, FileKind::Symlink);
    let followed = Last::open(root.as_fd(), p("l/")).unwrap();
    assert_eq!(followed.stat().unwrap().kind, FileKind::Directory);
}

/// `rename` moves an entry within a tree and between two, replacing a file
/// at the target, moving a symlink itself, and fails as the kernel does on
/// a missing source, a kind mismatch, a directory with entries, and a side
/// that leaves its tree.
#[test]
fn rename_beneath() {
    let scratch = Scratch::new("rename");
    fs::create_dir_all(scratch.root("a")).unwrap();
    fs::create_dir_all(scratch.root("b")).unwrap();
    fs::create_dir_all(scratch.root("full/sub")).unwrap();
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("a/f"), "f").unwrap();
    fs::write(scratch.root("b/g"), "g").unwrap();
    symlink("../outside/f", scratch.root("to_out")).unwrap();
    symlink("../outside", scratch.root("out")).unwrap();
    let root = scratch.root_fd();
    let a = File::open(scratch.root("a")).unwrap();
    let b = File::open(scratch.root("b")).unwrap();

    rename(root.as_fd(), p("a/f"), root.as_fd(), p("a/f2")).unwrap();
    assert_eq!(fs::read_to_string(scratch.root("a/f2")).unwrap(), "f");
    // between two descriptors, replacing the file there
    rename(a.as_fd(), p("f2"), b.as_fd(), p("g")).unwrap();
    assert_eq!(fs::read_to_string(scratch.root("b/g")).unwrap(), "f");
    assert!(!scratch.root("a/f2").exists());
    rename(root.as_fd(), p("to_out"), root.as_fd(), p("a/moved")).unwrap();
    assert!(
        fs::symlink_metadata(scratch.root("a/moved"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(scratch.outside("f")).unwrap(), "outside");

    fs::write(scratch.root("f"), "").unwrap();
    for (from, to, expected) in [
        ("missing", "x", libc::ENOENT),
        ("f", "d", libc::EISDIR),
        ("d", "f", libc::ENOTDIR),
        ("d", "full", libc::ENOTEMPTY),
        ("f/", "x", libc::ENOTDIR),
        ("out/f", "x", libc::EXDEV),
        ("f", "out/f", libc::EXDEV),
        ("f", "../outside/f", libc::EXDEV),
    ] {
        let result = rename(root.as_fd(), p(from), root.as_fd(), p(to));
        assert_eq!(code(result), expected, "{from} {to}");
    }
    assert!(scratch.root("f").is_file());
    assert_eq!(fs::read_to_string(scratch.outside("f")).unwrap(), "outside");
}

/// A rename between two mounts fails without the raw `EXDEV` that means a
/// path leaving its tree, so `is_escape` tells the two apart. Skipped where
/// `/dev/shm` isn't another mount than the temporary directory.
#[test]
fn rename_across_mounts_is_no_escape() {
    let scratch = Scratch::new("cross_device");
    let shm = PathBuf::from(format!("/dev/shm/gro_sys_beneath_{}", std::process::id()));
    let Ok(()) = fs::create_dir(&shm) else {
        eprintln!("rename_across_mounts_is_no_escape: no /dev/shm, nothing to check");
        return;
    };
    let other_device =
        fs::metadata(&shm).unwrap().dev() != fs::metadata(scratch.root("")).unwrap().dev();
    fs::write(scratch.root("f"), "").unwrap();
    let root = scratch.root_fd();
    let shm_fd = File::open(&shm).unwrap();
    let result = rename(root.as_fd(), p("f"), shm_fd.as_fd(), p("f"));
    let _ = fs::remove_file(shm.join("f"));
    fs::remove_dir(&shm).unwrap();
    if !other_device {
        eprintln!("rename_across_mounts_is_no_escape: one mount, nothing to check");
        return;
    }
    let error = result.unwrap_err();
    assert_eq!(
        (error.kind(), error.raw_os_error()),
        (io::ErrorKind::CrossesDevices, None)
    );
    assert!(!beneath::is_escape(&error));
}

/// One of the calls on a last component, by the path it's given.
type Call<'a> = dyn Fn(&Path) -> io::Result<()> + 'a;

/// A last component that is empty, `.`, or `..`, or a path holding a NUL,
/// is refused before any call: with no OS code, though the parent named is
/// missing, and with nothing changed.
#[test]
fn a_bad_last_component_is_refused_before_any_call() {
    let scratch = Scratch::new("components");
    fs::create_dir(scratch.root("a")).unwrap();
    fs::write(scratch.root("a/f"), "").unwrap();
    let root = scratch.root_fd();
    let calls: [(&str, &Call); 6] = [
        ("mkdir", &|path| mkdir(root.as_fd(), path, 0o755)),
        ("remove_file", &|path| remove_file(root.as_fd(), path)),
        ("remove_dir", &|path| remove_dir(root.as_fd(), path)),
        ("remove_tree", &|path| remove_tree(root.as_fd(), path)),
        ("rename from", &|path| {
            rename(root.as_fd(), path, root.as_fd(), p("x"))
        }),
        ("rename to", &|path| {
            rename(root.as_fd(), p("a/f"), root.as_fd(), path)
        }),
    ];
    for (name, call) in calls {
        for path in [
            "",
            "/",
            "//",
            ".",
            "..",
            "./",
            "../",
            "a/.",
            "a/..",
            "a/../",
            "a//.",
            "missing/..",
            "missing/.",
            "a/f\0",
            "a\0/f",
        ] {
            let error = call(p(path)).unwrap_err();
            assert_eq!(
                (error.kind(), error.raw_os_error()),
                (io::ErrorKind::InvalidInput, None),
                "{name} {path:?}: {error}"
            );
        }
    }
    assert!(scratch.root("a/f").is_file());
    assert!(!scratch.root("x").exists());
}

// --- a root's descriptor, an entry named, and the path the kernel holds

/// `open_root` opens a directory by its absolute path, and refuses a
/// relative one, a symlink anywhere on the path, and anything but a
/// directory.
#[test]
fn open_root_opens_a_real_path_only() {
    let scratch = Scratch::new("open_root");
    fs::create_dir(scratch.root("d")).unwrap();
    fs::write(scratch.root("f"), "").unwrap();
    symlink("d", scratch.root("to_d")).unwrap();
    let fd = beneath::open_root(&scratch.root("d")).unwrap();
    assert!(is_entry(fd.as_fd(), &scratch.root("d")));
    assert_eq!(code(beneath::open_root(&scratch.root("to_d"))), libc::ELOOP);
    assert_eq!(
        code(beneath::open_root(&scratch.root("to_d").join("."))),
        libc::ELOOP
    );
    assert_eq!(code(beneath::open_root(&scratch.root("f"))), libc::ENOTDIR);
    assert_eq!(
        code(beneath::open_root(&scratch.root("missing"))),
        libc::ENOENT
    );
    let error = beneath::open_root(p("relative")).unwrap_err();
    assert_eq!(
        (error.kind(), error.raw_os_error()),
        (io::ErrorKind::InvalidInput, None)
    );
}

/// `OpenAs::Path` opens an entry of any kind to name, a FIFO without a
/// writer and a file nobody may read among them, following a final
/// symlink beneath.
#[test]
fn open_as_a_path_names_any_entry() {
    let scratch = Scratch::new("as_path");
    fs::write(scratch.root("f"), "").unwrap();
    fs::set_permissions(scratch.root("f"), fs::Permissions::from_mode(0o000)).unwrap();
    symlink("f", scratch.root("to_f")).unwrap();
    let status = std::process::Command::new("mkfifo")
        .arg(scratch.root("fifo"))
        .status()
        .unwrap();
    assert!(status.success());
    let root = scratch.root_fd();
    for (path, entry) in [("f", "f"), ("to_f", "f"), ("fifo", "fifo")] {
        let fd = beneath::open(root.as_fd(), p(path), OpenAs::Path, Links::Beneath).unwrap();
        assert!(is_entry(fd.as_fd(), &scratch.root(entry)), "{path}");
    }
    let result = beneath::open(root.as_fd(), p("to_f"), OpenAs::Path, Links::Refused);
    assert_eq!(code(result), libc::ELOOP);
}

/// `path_beneath` is the path the kernel holds for an open entry beneath a
/// root, through the symlinks it was opened by, after a rename of its
/// directory, and empty for the root's own; `None` once a rename moves it
/// out of the root's path, and `ENOENT` once the entry is removed, or when
/// the kernel's path now names another entry.
#[test]
fn path_beneath_is_the_kernel_s_and_never_a_stale_name() {
    let scratch = Scratch::new("path_beneath");
    fs::create_dir_all(scratch.root("r/d")).unwrap();
    symlink("d", scratch.root("r/to_d")).unwrap();
    let real_root = fs::canonicalize(scratch.root("r")).unwrap();
    let root = beneath::open_root(&real_root).unwrap();
    let beneath_root = |fd: BorrowedFd<'_>| beneath::path_beneath(root.as_fd(), &real_root, fd);
    let fd = beneath::open(root.as_fd(), p("to_d"), OpenAs::Directory, Links::Beneath).unwrap();
    assert_eq!(beneath_root(fd.as_fd()).unwrap(), Some("d".into()));
    assert_eq!(beneath_root(root.as_fd()).unwrap(), Some("".into()));
    fs::rename(scratch.root("r/d"), scratch.root("r/moved")).unwrap();
    assert_eq!(beneath_root(fd.as_fd()).unwrap(), Some("moved".into()));
    // a rename out of the root's path is no path beneath it, looked up nowhere
    fs::rename(scratch.root("r/moved"), scratch.root("out")).unwrap();
    assert_eq!(beneath_root(fd.as_fd()).unwrap(), None);
    fs::rename(scratch.root("out"), scratch.root("r/moved")).unwrap();
    // the kernel names a renamed entry where it is, never a symlink put where
    // it was
    fs::rename(scratch.root("r/moved"), scratch.root("r/elsewhere")).unwrap();
    symlink("elsewhere", scratch.root("r/moved")).unwrap();
    assert_eq!(
        beneath_root(fd.as_fd()).unwrap(),
        Some("elsewhere".into()),
        "the kernel names the directory where it is"
    );
    fs::remove_file(scratch.root("r/moved")).unwrap();
    fs::remove_dir(scratch.root("r/elsewhere")).unwrap();
    assert_eq!(code(beneath_root(fd.as_fd())), libc::ENOENT);
    // the kernel's name for a removed entry, made a directory of its own,
    // is another entry
    fs::create_dir(scratch.root("r/elsewhere (deleted)")).unwrap();
    assert_eq!(code(beneath_root(fd.as_fd())), libc::ENOENT);
}

/// A path is beneath a root by its text: the root itself, or the root and a
/// `/` then more, never a sibling sharing its prefix.
#[test]
fn strip_root_reads_a_path_beneath_a_root_by_its_text() {
    let strip = |root: &str, path: &'static str| {
        beneath::strip_root(OsStr::new(root), OsStr::new(path)).map(OsStr::to_os_string)
    };
    assert_eq!(strip("/p", "/p"), Some("".into()));
    assert_eq!(strip("/p", "/p/a/b"), Some("a/b".into()));
    assert_eq!(strip("/", "/a"), Some("a".into()));
    assert_eq!(strip("/", "/"), Some("".into()));
    for outside in ["/pq/a", "/pq", "/", "/q/p", "p/a"] {
        assert_eq!(strip("/p", outside), None, "{outside}");
    }
}

/// `Links::InRoot` beneath a directory resolves an absolute symlink from
/// the directory, as a chroot would, and holds a `..` at the directory there.
#[test]
fn in_root_resolves_absolute_links_from_the_descriptor() {
    let scratch = Scratch::new("in_root");
    fs::create_dir_all(scratch.root("r/a")).unwrap();
    symlink("/a", scratch.root("r/abs")).unwrap();
    let real_root = fs::canonicalize(scratch.root("r")).unwrap();
    let root = beneath::open_root(&real_root).unwrap();
    for path in ["abs", "../../a", "/a"] {
        let fd = beneath::open(root.as_fd(), p(path), OpenAs::Directory, Links::InRoot).unwrap();
        assert_eq!(
            beneath::path_beneath(root.as_fd(), &real_root, fd.as_fd()).unwrap(),
            Some("a".into()),
            "{path}"
        );
    }
    let result = beneath::open(root.as_fd(), p("abs"), OpenAs::Directory, Links::Beneath);
    assert_eq!(code(result), libc::EXDEV);
}
