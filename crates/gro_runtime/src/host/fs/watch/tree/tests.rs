//! What a tree makes of a change that came between its steps, which a run's
//! timing can't be made to show.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::process_tests::run_test_in_child;
use crate::test_support::TestDir;

/// Runs `step` with the directory `root`, which holds `w`, and a handle on it,
/// where a queue of the kernel's can be made.
fn with_root(name: &str, step: impl FnOnce(&Path, &OwnedFd)) {
    let dir = TestDir::on_disk(name);
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("w")).unwrap();
    let handle = fs::File::open(&root).unwrap().into();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_io()
        .build()
        .unwrap();
    let _entered = runtime.enter();
    step(&root, &handle);
}

fn open(root: &Path, handle: &OwnedFd, beneath: &str) -> Tree {
    let path = root.join(beneath);
    let path = path.to_str().unwrap().trim_end_matches('/');
    Tree::open(handle, beneath, path, true).unwrap()
}

/// One moved after it was opened and before its holder was watched, which no
/// event tells, is gone.
#[test]
fn a_directory_moved_before_its_watch_is_gone() {
    with_root("watch_moved", |root, handle| {
        let mut tree = open(root, handle, "w");
        fs::rename(root.join("w"), root.join("moved")).unwrap();
        assert!(matches!(tree.begin(&mut Vec::new()), Err(Ended::Gone)));
    });
}

/// A handle's root moved since it was opened is watched where it is, as the
/// handle reads it there.
#[test]
fn a_root_moved_before_is_watched() {
    with_root("watch_root_moved", |root, handle| {
        fs::rename(root, root.with_file_name("moved")).unwrap();
        for beneath in ["", "w"] {
            let mut tree = open(root, handle, beneath);
            assert!(tree.begin(&mut Vec::new()).is_ok(), "{beneath}");
        }
    });
}

/// An entry a listing found is told once, the event of its making, which comes
/// after, telling nothing more.
#[test]
fn an_entry_listed_before_its_event_is_told_once() {
    with_root("watch_listed", |root, handle| {
        fs::create_dir(root.join("w/a")).unwrap();
        let mut tree = open(root, handle, "w");
        let inotify = tree.begin(&mut Vec::new()).unwrap();
        let mut events = Vec::new();
        for moved in [false, true] {
            let event = Event::Entry {
                watch: tree.root,
                change: Change::Added,
                moved,
                name: "a".into(),
                is_directory: true,
            };
            tree.take(&inotify, event, &mut events).unwrap();
            // one moved in over it is another
            assert_eq!(events.len(), if moved { 2 } else { 0 });
        }
    });
}

/// A line for each of `events`, a directory not watched with the reason.
fn lines(events: Vec<WatchEvent>) -> Vec<String> {
    let line = |event| match event {
        WatchEvent::Change { change, path, .. } => format!("{change:?} {path}"),
        WatchEvent::Rescan {
            path,
            unwatched: None,
        } => format!("Rescan {path}"),
        WatchEvent::Rescan {
            path,
            unwatched: Some(unwatched),
        } => format!("Rescan {path}: {}", unwatched.cause),
    };
    events.into_iter().map(line).collect()
}

/// What a recursive tree on `w` tells of `act`, all of it done before any of its
/// events is taken, as it is while a program holds the event loop.
fn told_of(name: &str, before: impl FnOnce(&Path), act: impl FnOnce(&Path)) -> Vec<String> {
    let mut told = Vec::new();
    with_root(name, |root, handle| {
        before(root);
        let mut tree = open(root, handle, "w");
        let inotify = tree.begin(&mut Vec::new()).unwrap();
        act(root);
        let mut buffer = vec![0; READ_BYTES];
        let runtime = tokio::runtime::Handle::current();
        let read = std::thread::scope(|scope| {
            let read = scope.spawn(|| runtime.block_on(inotify.read(&mut buffer)));
            read.join().unwrap().unwrap()
        });
        let mut events = Vec::new();
        for event in read {
            tree.take(&inotify, event, &mut events).unwrap();
        }
        told = lines(events);
    });
    told
}

/// An exchange of two entries, which the kernel tells as a move of each over the
/// other in turn, leaves both there and watched, while two moves that do leave
/// nothing where the first came in tell of nothing there.
#[test]
fn exchanged_entries_are_both_there() {
    with_root("watch_exchanged", |root, handle| {
        for name in ["a", "b"] {
            fs::create_dir(root.join("w").join(name)).unwrap();
        }
        let mut tree = open(root, handle, "w");
        let inotify = tree.begin(&mut Vec::new()).unwrap();
        let moves = [
            (Change::Removed, "a"),
            (Change::Added, "b"),
            (Change::Removed, "b"),
            (Change::Added, "a"),
        ];
        let told = |tree: &mut Tree| {
            let mut events = Vec::new();
            for (change, name) in moves {
                let event = Event::Entry {
                    watch: tree.root,
                    change,
                    moved: true,
                    name: name.into(),
                    is_directory: true,
                };
                tree.take(&inotify, event, &mut events).unwrap();
            }
            lines(events)
        };
        let both = [
            "Removed a",
            "Removed b",
            "Added b",
            "Removed b",
            "Added b",
            "Added a",
        ];
        assert_eq!(told(&mut tree), both);
        assert!(
            ["a", "b"]
                .iter()
                .all(|name| tree.watches.contains_key(*name))
        );
        // neither there by the time it looks, as each moved on
        for name in ["a", "b"] {
            fs::remove_dir(root.join("w").join(name)).unwrap();
        }
        let gone = ["Removed a", "Removed b", "Added b", "Removed b", "Added a"];
        assert_eq!(told(&mut tree), gone);
    });
}

/// An entry moved in, and out again once another was made or removed, is gone: one at its
/// path by then was made since, and its own event, still to come, tells of it.
#[test]
fn an_entry_made_where_one_left_is_told_in_its_turn() {
    with_root("watch_left", |root, handle| {
        fs::create_dir(root.join("w/a")).unwrap();
        let mut tree = open(root, handle, "w");
        let inotify = tree.begin(&mut Vec::new()).unwrap();
        let mut events = Vec::new();
        for (change, moved, name) in [
            (Change::Added, true, "a"),
            (Change::Added, false, "b"),
            (Change::Removed, true, "a"),
            (Change::Added, true, "c"),
            (Change::Added, false, "a"),
            // and once another was removed
            (Change::Added, true, "a"),
            (Change::Removed, false, "b"),
            (Change::Removed, true, "a"),
        ] {
            let event = Event::Entry {
                watch: tree.root,
                change,
                moved,
                name: name.into(),
                is_directory: true,
            };
            tree.take(&inotify, event, &mut events).unwrap();
        }
        let told = [
            "Removed a",
            "Added a",
            "Added b",
            "Removed a",
            "Added c",
            "Added a",
            "Removed a",
            "Added a",
            "Removed b",
            "Removed a",
        ];
        assert_eq!(lines(events), told);
    });
}

/// The watched directory swapped for another between the two times its path is
/// opened, which no event tells, is gone rather than watched in its place.
#[test]
fn a_directory_swapped_as_it_s_opened_is_gone() {
    with_root("watch_swapped", |root, handle| {
        fs::create_dir(root.join("other")).unwrap();
        let mut tree = open(root, handle, "w");
        tree.dir = fs::File::open(root.join("other")).unwrap().into();
        assert!(matches!(tree.begin(&mut Vec::new()), Err(Ended::Gone)));
    });
}

/// One swapped so, where the directory holding it then can't be read, isn't
/// watched either: that it's the same one can't be told.
#[test]
fn a_directory_that_can_t_be_looked_at_again_isn_t_watched() {
    with_root("watch_unreadable", |root, handle| {
        fs::create_dir(root.join("other")).unwrap();
        let mut tree = open(root, handle, "w");
        tree.dir = fs::File::open(root.join("other")).unwrap().into();
        fs::set_permissions(root, fs::Permissions::from_mode(0o000)).unwrap();
        let began = tree.begin(&mut Vec::new());
        fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
        let Err(Ended::Failed(error)) = began else {
            panic!("{began:?}");
        };
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    });
}

/// The variable set in the child [`a_directory_not_listed_isn_t_watched`] runs.
const UNLISTED: &str = "GRO_RUNTIME_TEST_WATCH_UNLISTED";

/// A directory watched and then not listed, for want of a descriptor, isn't left
/// watched beside the error that says it isn't. In a process of its own, since it
/// takes every descriptor there is.
#[test]
fn a_directory_not_listed_isn_t_watched() {
    if std::env::var_os(UNLISTED).is_none() {
        let test = "host::fs::watch::tree::tests::a_directory_not_listed_isn_t_watched";
        run_test_in_child(test, &[(UNLISTED, OsStr::new("1"))]);
        return;
    }
    with_root("watch_unlisted", |root, handle| {
        let mut tree = open(root, handle, "w");
        let inotify = tree.begin(&mut Vec::new()).unwrap();
        fs::create_dir(root.join("w/d")).unwrap();
        let mut taken: Vec<fs::File> = std::iter::from_fn(|| fs::File::open("/").ok()).collect();
        // one, for the directory itself
        drop(taken.pop());
        let mut events = Vec::new();
        tree.scan(&inotify, vec!["d".to_owned()], false, &mut events);
        drop(taken);
        assert_eq!(
            lines(events),
            ["Rescan d: Too many open files (os error 24)"]
        );
        assert!(!tree.watches.contains_key("d"));
        assert_eq!(tree.dirs.len(), 1);
    });
}

/// Nothing made in a directory while it's outside is told of, wherever the one
/// that held it, or it, is by the time its events are read.
#[test]
fn what_s_made_outside_is_never_told() {
    let before = |root: &Path| {
        fs::create_dir_all(root.join("w/a/x/c")).unwrap();
        fs::create_dir(root.join("out")).unwrap();
    };
    // a child moved out of a directory then moved to a new one
    let child = told_of("watch_outside_child", before, |root| {
        fs::create_dir(root.join("w/b")).unwrap();
        fs::rename(root.join("w/a/x/c"), root.join("out/c")).unwrap();
        fs::write(root.join("out/c/secret"), "").unwrap();
        fs::rename(root.join("w/a/x"), root.join("w/b/x")).unwrap();
    });
    // one moved out, then into a new one
    let itself = told_of("watch_outside_itself", before, |root| {
        fs::create_dir(root.join("w/b")).unwrap();
        fs::rename(root.join("w/a/x"), root.join("out/x")).unwrap();
        fs::write(root.join("out/x/secret"), "").unwrap();
        fs::remove_file(root.join("out/x/secret")).unwrap();
        fs::rename(root.join("out/x"), root.join("w/b/x")).unwrap();
    });
    for told in [child, itself] {
        assert!(told.contains(&"Added b/x".to_owned()), "{told:?}");
        assert!(!told.iter().any(|line| line.contains("secret")), "{told:?}");
    }
}
