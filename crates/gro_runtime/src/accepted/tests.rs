//! The acceptance store: where it is, how it's read and written, and what
//! a key matches.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use super::*;
use crate::test_support::TestDir;

/// A key for a project at `root` with `handle`.
fn key(root: &str, handle: &str) -> ProjectKey {
    ProjectKey {
        root: root.to_owned(),
        handle: handle.to_owned(),
    }
}

#[test]
fn the_store_is_in_xdg_state_home_where_absolute_else_in_home() {
    let os = |value: &'static str| Some(OsStr::new(value));
    assert_eq!(store_dir(os("/h"), os("/state")), Some("/state/gro".into()));
    assert_eq!(
        store_dir(os("/h"), os("state")),
        Some("/h/.local/state/gro".into())
    );
    assert_eq!(
        store_dir(os("/h"), None),
        Some("/h/.local/state/gro".into())
    );
    assert_eq!(store_dir(os("h"), None), None);
    assert_eq!(store_dir(None, os("state")), None);
    assert_eq!(store_dir(None, None), None);
}

#[test]
fn a_store_dir_not_made_yet_resolves_where_it_would_be_made() {
    let dir = TestDir::in_system_temp("accepted_real_dir");
    let real = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir(dir.path().join("real")).unwrap();
    std::os::unix::fs::symlink("real", dir.path().join("link")).unwrap();
    assert_eq!(
        real_store_dir(&dir.path().join("link/state/gro")),
        real.join("real/state/gro")
    );
}

#[test]
fn no_store_is_an_empty_one_and_a_write_reads_back() {
    let dir = TestDir::in_system_temp("accepted_round_trip");
    let store = dir.path().join("state/gro");
    assert_eq!(read_store(&store).unwrap(), Store::default());
    let project = key("/p", "1:aa");
    update_store(&store, |store| {
        store.accept_read(&project, &["/o".to_owned()]);
        ((), true)
    })
    .unwrap();
    let read = read_store(&store).unwrap();
    assert!(read.accepts_read(&project, Path::new("/o")));
    assert!(!read.accepts_read(&project, Path::new("/o/inner")));
    assert!(!read.accepts_read(&project, Path::new("/")));
    // the directory its owner's alone, the file its owner's to write, and
    // the temporary file gone
    let mode = |path: &Path| std::fs::metadata(path).unwrap().mode() & 0o777;
    assert_eq!(mode(&store), 0o700);
    assert_eq!(mode(&store.join(STORE_FILE)), 0o600);
    assert!(!store.join(TEMP_FILE).exists());
    assert!(store.join(LOCK_FILE).is_file());
}

#[test]
fn a_key_matches_by_its_path_and_its_handle_both() {
    let mut store = Store::default();
    store.accept_read(&key("/p", "1:aa"), &["/o".to_owned()]);
    // the project made again at its path, and one moved to another path
    assert!(!store.accepts_read(&key("/p", "1:bb"), Path::new("/o")));
    assert!(!store.accepts_read(&key("/q", "1:aa"), Path::new("/o")));
    assert!(store.accepts_read(&key("/p", "1:aa"), Path::new("/o")));
}

#[test]
fn accepting_for_a_project_made_again_drops_what_its_path_held() {
    let mut store = Store::default();
    store.accept_read(&key("/p", "1:aa"), &["/o".to_owned()]);
    store.accept_read(&key("/q", "1:aa"), &["/o".to_owned()]);
    store.accept_read(&key("/p", "1:bb"), &["/n".to_owned()]);
    assert_eq!(
        store.projects,
        [
            AcceptedProject {
                root: "/q".into(),
                handle: "1:aa".into(),
                read: vec!["/o".into()],
            },
            AcceptedProject {
                root: "/p".into(),
                handle: "1:bb".into(),
                read: vec!["/n".into()],
            },
        ]
    );
    // accepting again adds only what's new
    store.accept_read(&key("/p", "1:bb"), &["/n".to_owned(), "/m".to_owned()]);
    assert_eq!(store.projects[1].read, ["/n", "/m"]);
}

#[test]
fn revoking_drops_every_entry_for_the_path() {
    let mut store = Store::default();
    store.accept_read(&key("/p", "1:aa"), &["/o".to_owned()]);
    store.accept_read(&key("/q", "1:aa"), &["/o".to_owned()]);
    assert!(store.revoke("/p"));
    assert!(!store.revoke("/p"));
    assert_eq!(store.projects.len(), 1);
}

#[test]
fn a_project_key_is_its_path_and_its_handle() {
    let dir = TestDir::in_system_temp("accepted_key");
    let project = std::fs::canonicalize(dir.path()).unwrap().join("project");
    std::fs::create_dir(&project).unwrap();
    let first = project_key(&project).unwrap();
    assert_eq!(first.root, project.to_str().unwrap());
    assert_eq!(project_key(&project).unwrap(), first);
    std::fs::remove_dir(&project).unwrap();
    std::fs::create_dir(&project).unwrap();
    let remade = project_key(&project).unwrap();
    assert_eq!(remade.root, first.root);
    assert_ne!(remade.handle, first.handle);
}

/// Writes `bytes` as the store in a fresh directory named for `name`,
/// returning the directory.
fn planted(name: &str, bytes: &[u8]) -> (TestDir, PathBuf) {
    let dir = TestDir::in_system_temp(name);
    let store = dir.path().join("gro");
    std::fs::create_dir(&store).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(store.join(STORE_FILE), bytes).unwrap();
    std::fs::set_permissions(
        store.join(STORE_FILE),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    (dir, store)
}

/// The fault reading the store in `store` returns.
fn fault(store: &Path) -> StoreFault {
    read_store(store).unwrap_err().fault
}

#[test]
fn unknown_fields_and_other_json_are_refused() {
    let (_dir, store) = planted(
        "accepted_unknown",
        br#"{"projects":[{"root":"/p","handle":"1:aa","read":[],"write":[]}]}"#,
    );
    assert!(matches!(fault(&store), StoreFault::Parse(_)));
    let (_dir, store) = planted("accepted_top", br#"{"projects":[],"more":1}"#);
    assert!(matches!(fault(&store), StoreFault::Parse(_)));
    let (_dir, store) = planted("accepted_text", b"not json");
    assert!(matches!(fault(&store), StoreFault::Parse(_)));
    let (_dir, store) = planted(
        "accepted_shape",
        br#"{"projects":[{"root":"/p","handle":"1:aa","read":["/o"]}]}"#,
    );
    assert!(read_store(&store).is_ok());
}

#[test]
fn a_store_another_name_or_another_user_could_write_is_refused() {
    let (_dir, store) = planted("accepted_writable", br#"{"projects":[]}"#);
    let file = store.join(STORE_FILE);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o620)).unwrap();
    assert!(matches!(fault(&store), StoreFault::Writable));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o602)).unwrap();
    assert!(matches!(fault(&store), StoreFault::Writable));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read_store(&store).is_ok());
    std::fs::hard_link(&file, store.join("other")).unwrap();
    assert!(matches!(fault(&store), StoreFault::Linked));
    std::fs::remove_file(store.join("other")).unwrap();
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(matches!(fault(&store), StoreFault::WorldWritableDir));
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::rename(&file, store.join("real.json")).unwrap();
    std::os::unix::fs::symlink("real.json", &file).unwrap();
    assert!(matches!(fault(&store), StoreFault::Symlink));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(matches!(fault(&store), StoreFault::NotAFile));
}

#[test]
fn a_store_past_its_bound_is_refused() {
    let mut bytes = br#"{"projects":[]}"#.to_vec();
    bytes.resize(usize::try_from(MAX_STORE_SIZE).unwrap() + 1, b' ');
    let (_dir, store) = planted("accepted_large", &bytes);
    assert!(matches!(fault(&store), StoreFault::TooLarge));
}

#[test]
fn a_write_refuses_a_directory_others_can_write() {
    let (_dir, store) = planted("accepted_open_dir", br#"{"projects":[]}"#);
    std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o770)).unwrap();
    let error = update_store(&store, |_| ((), true)).unwrap_err();
    assert!(matches!(error.fault, StoreFault::Writable));
    assert!(error.is_refusal());
}

#[test]
fn a_change_that_changes_nothing_writes_nothing() {
    let (_dir, store) = planted("accepted_unchanged", br#"{"projects": []}"#);
    update_store(&store, |_| ((), false)).unwrap();
    assert_eq!(
        std::fs::read(store.join(STORE_FILE)).unwrap(),
        br#"{"projects": []}"#
    );
}

/// A store a write replaces once a read opened it is read as it was, its
/// link count 0; the next read opens what its path names then.
#[test]
fn a_store_replaced_once_opened_is_read_as_it_was() {
    let old: &[u8] = br#"{"projects":[]}"#;
    let (_dir, store) = planted("accepted_replaced", old);
    let path = store.join(STORE_FILE);
    let file = File::open(&path).unwrap();
    update_store(&store, |store| {
        store.accept_read(&key("/p", "1:aa"), &["/o".to_owned()]);
        ((), true)
    })
    .unwrap();
    assert_eq!(file.metadata().unwrap().nlink(), 0);
    assert_eq!(read_open_file(file, &store).unwrap(), old);
    assert!(
        read_store(&store)
            .unwrap()
            .accepts_read(&key("/p", "1:aa"), Path::new("/o"))
    );
}

/// A read racing writes reads a whole store each time: the file it opened,
/// replaced by a write's rename, is still the whole store it was.
#[test]
fn a_read_racing_writes_reads_a_whole_store() {
    let dir = TestDir::in_system_temp("accepted_race");
    let store = dir.path().join("gro");
    update_store(&store, |store| {
        store.accept_read(&key("/p", "1:aa"), &["/o".to_owned()]);
        ((), true)
    })
    .unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            for round in 0..500 {
                update_store(&store, |store| {
                    store.accept_read(&key("/p", "1:aa"), &[format!("/r{round}")]);
                    ((), true)
                })
                .unwrap();
            }
        });
        while !writer.is_finished() {
            let read = read_store(&store).unwrap();
            assert!(read.accepts_read(&key("/p", "1:aa"), Path::new("/o")));
        }
    });
}

/// A read or a write that fails isn't the caller's to change; a store
/// planted wrong is.
#[test]
fn only_a_store_planted_wrong_is_the_caller_s_to_change() {
    let error = |fault| StoreError {
        path: PathBuf::from("/s/accepted.json"),
        fault,
    };
    assert!(!error(StoreFault::Unreadable(io::Error::other("x"))).is_refusal());
    assert!(!error(StoreFault::Write(io::Error::other("x"))).is_refusal());
    assert!(error(StoreFault::Linked).is_refusal());
    assert!(error(StoreFault::Writable).is_refusal());
}
