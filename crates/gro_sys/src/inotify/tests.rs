//! Tests of the events' parsing, and of what the kernel reports of a directory
//! watched through its descriptor.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;

/// An event as the kernel writes it, `name` padded with NULs to `padded`.
fn written(watch: i32, mask: u32, name: &[u8], padded: usize) -> Vec<u8> {
    let mut bytes = watch.to_ne_bytes().to_vec();
    bytes.extend(mask.to_ne_bytes());
    bytes.extend(7_u32.to_ne_bytes());
    bytes.extend(u32::try_from(padded).unwrap().to_ne_bytes());
    bytes.extend(name);
    bytes.resize(HEAD + padded, 0);
    bytes
}

/// The event of entry `name` of watch 3.
fn entry(change: Change, moved: bool, name: &[u8], is_directory: bool) -> Event {
    Event::Entry {
        watch: 3,
        change,
        moved,
        name: OsString::from_vec(name.to_vec()),
        is_directory,
    }
}

#[test]
fn each_event_is_read_from_its_bytes() {
    let directory = libc::IN_ISDIR;
    let cases = [
        (
            libc::IN_CREATE,
            &b"a"[..],
            Some(entry(Change::Added, false, b"a", false)),
        ),
        (
            libc::IN_CREATE | directory,
            b"a",
            Some(entry(Change::Added, false, b"a", true)),
        ),
        (
            libc::IN_MOVED_TO,
            b"a",
            Some(entry(Change::Added, true, b"a", false)),
        ),
        (
            libc::IN_MODIFY,
            b"a",
            Some(entry(Change::Updated, false, b"a", false)),
        ),
        (
            libc::IN_ATTRIB,
            b"\xff",
            Some(entry(Change::Updated, false, b"\xff", false)),
        ),
        (
            libc::IN_DELETE,
            b"a\\b",
            Some(entry(Change::Removed, false, b"a\\b", false)),
        ),
        (
            libc::IN_MOVED_FROM,
            b"a",
            Some(entry(Change::Removed, true, b"a", false)),
        ),
        // of the directory itself, no entry
        (libc::IN_ATTRIB | directory, b"", None),
        (libc::IN_DELETE_SELF, b"", Some(Event::SelfGone(3))),
        (libc::IN_MOVE_SELF, b"", Some(Event::SelfGone(3))),
        (libc::IN_IGNORED, b"", Some(Event::Ended(3))),
        (libc::IN_UNMOUNT, b"", Some(Event::Unmounted(3))),
        (libc::IN_Q_OVERFLOW, b"", Some(Event::Overflow)),
    ];
    let mut all = Vec::new();
    for (mask, name, expected) in &cases {
        let bytes = written(3, *mask, name, if name.is_empty() { 0 } else { 16 });
        assert_eq!(
            parse(&bytes),
            expected.iter().cloned().collect::<Vec<_>>(),
            "{mask:#x}"
        );
        all.extend(bytes);
    }
    let expected: Vec<Event> = cases
        .into_iter()
        .filter_map(|(_, _, event)| event)
        .collect();
    assert_eq!(parse(&all), expected);
    // an event cut short is none, and neither is one whose name is
    let whole = written(3, libc::IN_CREATE, b"a", 16);
    assert_eq!(parse(&whole[..HEAD - 1]), []);
    assert_eq!(parse(&whole[..HEAD + 15]), []);
    assert_eq!(parse(&[]), []);
}

/// A directory of this test's own, removed as it's dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("gro_sys_inotify_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(path: &Path) -> OwnedFd {
    fs::File::open(path).unwrap().into()
}

/// Runs `work` on a runtime with the reactor the queue needs.
fn on_runtime<R>(work: impl Future<Output = R>) -> R {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

/// The next events, or a failure where none comes.
async fn next(inotify: &Inotify) -> Vec<Event> {
    tokio::time::timeout(Duration::from_secs(60), inotify.read(&mut [0; 4096]))
        .await
        .unwrap()
        .unwrap()
}

/// A watch is on the directory its descriptor is open on, whatever its path
/// names since, and the same directory gives the same number.
#[test]
fn a_watch_is_the_descriptor_s_directory() {
    let dir = Dir::new("descriptor");
    let (made, moved) = (dir.0.join("made"), dir.0.join("moved"));
    fs::create_dir(&made).unwrap();
    let fd = open(&made);
    fs::rename(&made, &moved).unwrap();
    fs::create_dir(&made).unwrap();
    on_runtime(async {
        let inotify = Inotify::new().unwrap();
        let watch = inotify.add(fd.as_fd()).unwrap();
        assert_eq!(inotify.add(open(&moved).as_fd()).unwrap(), watch);
        assert_ne!(inotify.add(open(&made).as_fd()).unwrap(), watch);
        fs::write(moved.join("a"), "").unwrap();
        assert_eq!(
            next(&inotify).await[0],
            Event::Entry {
                watch,
                change: Change::Added,
                moved: false,
                name: "a".into(),
                is_directory: false,
            }
        );
    });
}

/// What's told by now is read whole, more than one read of a small buffer gives, and
/// nothing is waited for.
#[test]
fn what_s_waiting_is_read_whole() {
    let dir = Dir::new("waiting");
    on_runtime(async {
        let inotify = Inotify::new().unwrap();
        inotify.add(open(&dir.0).as_fd()).unwrap();
        assert_eq!(inotify.waiting().unwrap(), []);
        let names: Vec<OsString> = (0..500).map(|at| format!("made_{at}").into()).collect();
        for name in &names {
            fs::create_dir(dir.0.join(name)).unwrap();
        }
        let told: Vec<OsString> = inotify
            .waiting()
            .unwrap()
            .into_iter()
            .map(|event| match event {
                Event::Entry { name, .. } => name,
                event => panic!("{event:?}"),
            })
            .collect();
        assert_eq!(told, names);
        assert_eq!(inotify.waiting().unwrap(), []);
    });
}

/// A file's descriptor is no directory's to watch.
#[test]
fn only_a_directory_is_watched() {
    let dir = Dir::new("file");
    let file = dir.0.join("file");
    fs::write(&file, "").unwrap();
    on_runtime(async {
        let error = Inotify::new()
            .unwrap()
            .add(open(&file).as_fd())
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::ENOTDIR));
    });
}

/// A held directory's removal is told by its parent's watch, and by its own only
/// once it's let go.
#[test]
fn a_held_directory_s_removal_is_its_parent_s_to_tell() {
    let dir = Dir::new("held");
    let held = dir.0.join("held");
    fs::create_dir(&held).unwrap();
    let fd = open(&held);
    on_runtime(async {
        let inotify = Inotify::new().unwrap();
        let parent = inotify.add_parent(fd.as_fd()).unwrap();
        let own = inotify.add(fd.as_fd()).unwrap();
        fs::remove_dir(&held).unwrap();
        let removed = Event::Entry {
            watch: parent,
            change: Change::Removed,
            moved: false,
            name: "held".into(),
            is_directory: true,
        };
        assert_eq!(next(&inotify).await, [removed]);
        drop(fd);
        assert_eq!(
            next(&inotify).await,
            [Event::SelfGone(own), Event::Ended(own)]
        );
    });
}

/// A watch that's removed tells only that it ended, and removing it again is
/// nothing.
#[test]
fn a_removed_watch_tells_nothing_more() {
    let dir = Dir::new("removed");
    on_runtime(async {
        let inotify = Inotify::new().unwrap();
        let watch = inotify.add(open(&dir.0).as_fd()).unwrap();
        inotify.remove(watch);
        inotify.remove(watch);
        fs::write(dir.0.join("a"), "").unwrap();
        assert_eq!(next(&inotify).await, [Event::Ended(watch)]);
    });
}

/// It's an error outside a runtime, never a panic.
#[test]
fn a_queue_needs_a_runtime() {
    assert!(Inotify::new().is_err());
}
