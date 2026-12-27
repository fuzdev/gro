//! Tests for the identity of the file loaded: a swapped, remade, or
//! replaced file is refused.

use super::*;

/// The control: a file left alone between resolving and loading loads,
/// the entry's and an import's alike.
#[test]
fn an_unchanged_file_loads() {
    let fixtures = DiskFixtures::new("unchanged", &[("main.ts", ""), ("a.js", SOURCE)]);
    let loader = fixtures.loader("main.ts");
    let main = fixtures.url("main.ts");
    let url = loader
        .resolve_reached(&DiskTree, "./a.js", main.as_str(), STATIC, false)
        .unwrap();
    assert_eq!(load_disk(&loader, &url).unwrap(), SOURCE);
    assert_eq!(load_disk(&loader, &main).unwrap(), "");
    // resolving it again finds the same file
    loader
        .resolve_reached(&DiskTree, "./a.js", main.as_str(), STATIC, false)
        .unwrap();
    // and a URL never resolved here isn't loaded
    let never = fixtures.url("package.json");
    load_disk(&loader, &never).unwrap_err();
    assert_failed(
        &graph(&loader),
        never.as_str(),
        &FailureReason::Load(LoadFailure::NeverResolved),
    );
}

/// A file replaced by a rename after it was resolved isn't loaded, for an
/// import and the entry, and resolving its URL again keeps the first
/// record, so the load is still refused.
#[test]
fn a_file_renamed_over_is_refused() {
    let fixtures = DiskFixtures::new("renamed", &[("main.ts", ""), ("a.js", SOURCE)]);
    let loader = fixtures.loader("main.ts");
    let main = fixtures.url("main.ts");
    let url = loader
        .resolve_reached(&DiskTree, "./a.js", main.as_str(), STATIC, false)
        .unwrap();
    fixtures.replace("a.js", "export const a = 2;\n");
    assert_replaced(&loader, &url);
    // resolving it again keeps the first file, which the load still checks
    loader
        .resolve_reached(&DiskTree, "./a.js", main.as_str(), STATIC, false)
        .unwrap();
    assert_replaced(&loader, &url);
    fixtures.replace("main.ts", "");
    assert_replaced(&loader, &main);
}

/// A directory on the path swapped for a symlink to a twin directory
/// holding a file of the same name and content: the path now opens
/// another file, refused.
#[test]
fn a_directory_swapped_for_a_link_is_refused() {
    let fixtures = DiskFixtures::new(
        "component",
        &[("main.ts", ""), ("sub/a.js", SOURCE), ("twin/a.js", SOURCE)],
    );
    let loader = fixtures.loader("main.ts");
    let url = loader
        .resolve_reached(
            &DiskTree,
            "./sub/a.js",
            fixtures.url("main.ts").as_str(),
            STATIC,
            false,
        )
        .unwrap();
    std::fs::rename(fixtures.path("sub"), fixtures.path("old_sub")).unwrap();
    fixtures.link("sub", "twin");
    assert_replaced(&loader, &url);
}

/// The file swapped for a symlink to an identical file: the open follows
/// it to a file with another identity, refused.
#[test]
fn a_file_swapped_for_a_link_is_refused() {
    let fixtures = DiskFixtures::new(
        "last_component",
        &[("main.ts", ""), ("a.js", SOURCE), ("copy.js", SOURCE)],
    );
    let loader = fixtures.loader("main.ts");
    let url = loader
        .resolve_reached(
            &DiskTree,
            "./a.js",
            fixtures.url("main.ts").as_str(),
            STATIC,
            false,
        )
        .unwrap();
    fixtures.link("a.js", "copy.js");
    assert_replaced(&loader, &url);
}

/// A file removed and made again after it was resolved isn't loaded,
/// though ext4 hands the new file the old one's freed inode number.
#[test]
fn a_file_removed_and_remade_is_refused() {
    let fixtures = DiskFixtures::new("remade", &[("main.ts", ""), ("a.js", SOURCE)]);
    let loader = fixtures.loader("main.ts");
    let url = loader
        .resolve_reached(
            &DiskTree,
            "./a.js",
            fixtures.url("main.ts").as_str(),
            STATIC,
            false,
        )
        .unwrap();
    // past the filesystem clock's tick, so the birth times differ
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::remove_file(fixtures.path("a.js")).unwrap();
    std::fs::write(fixtures.path("a.js"), "export const a = 2;\n").unwrap();
    assert_replaced(&loader, &url);
}

/// A FIFO put in the file's place after it was resolved is refused
/// without blocking on the open. A thread beside the load releases an open
/// still blocked at its timeout, so one fails the test rather than hanging
/// it.
#[test]
fn a_fifo_swapped_in_is_refused_without_blocking() {
    use std::os::unix::fs::OpenOptionsExt as _;

    let fixtures = DiskFixtures::new("fifo", &[("main.ts", ""), ("a.js", SOURCE)]);
    let loader = fixtures.loader("main.ts");
    let url = loader
        .resolve_reached(
            &DiskTree,
            "./a.js",
            fixtures.url("main.ts").as_str(),
            STATIC,
            false,
        )
        .unwrap();
    let fifo = fixtures.path("a.js.fifo");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    std::fs::rename(fifo, fixtures.path("a.js")).unwrap();
    let (loaded, load_ended) = std::sync::mpsc::channel();
    let blocked_at = fixtures.path("a.js");
    let watch = std::thread::spawn(move || {
        let blocked = load_ended
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_err();
        if blocked {
            // a writer releases the blocked open, so the load ends; it waits
            // for no reader itself, where the load is only slow
            let mut writer = std::fs::OpenOptions::new();
            writer.write(true).custom_flags(libc::O_NONBLOCK);
            drop(writer.open(blocked_at));
        }
        blocked
    });
    let result = load_disk(&loader, &url);
    let _ = loaded.send(());
    assert!(
        !watch.join().unwrap(),
        "opening a FIFO in the file's place blocked"
    );
    result.unwrap_err();
    assert_failed(
        &graph(&loader),
        url.as_str(),
        &FailureReason::Load(LoadFailure::ReplacedSinceLookup),
    );
}

/// A JSON module is held to the file resolved as any module is: one
/// replaced by a rename after it was resolved isn't loaded, and one left
/// alone loads its bytes as read.
#[test]
fn a_json_module_replaced_since_lookup_is_refused() {
    let fixtures = DiskFixtures::new(
        "json_renamed",
        &[("main.ts", ""), ("a.json", "1"), ("b.json", "2")],
    );
    let loader = fixtures.loader("main.ts");
    let main = fixtures.url("main.ts");
    let json = |name: &str| {
        let url = loader
            .resolve_reached(&DiskTree, name, main.as_str(), STATIC, false)
            .unwrap();
        loader
            .load_reached(&url, &RequestedModuleType::Json, Reach::Static, None)
            .map(|source| String::from_utf8(source.code.as_bytes().to_vec()).unwrap())
            .map_err(|error| error.to_string())
    };
    assert_eq!(json("./a.json").as_deref(), Ok("1"));
    let b = loader
        .resolve_reached(&DiskTree, "./b.json", main.as_str(), STATIC, false)
        .unwrap();
    fixtures.replace("b.json", "3");
    loader
        .load_reached(&b, &RequestedModuleType::Json, Reach::Static, None)
        .unwrap_err();
    assert_failed(
        &graph(&loader),
        b.as_str(),
        &FailureReason::Load(LoadFailure::ReplacedSinceLookup),
    );
}

/// A `.json` file's `type` is checked before it's read: one resolved, then
/// removed, and loaded with no `type` fails as the type's refusal, never as
/// a read.
#[test]
fn an_untyped_json_module_is_refused_before_it_is_read() {
    let fixtures = DiskFixtures::new("json_untyped", &[("main.ts", ""), ("a.json", "1")]);
    let loader = fixtures.loader("main.ts");
    let main = fixtures.url("main.ts");
    let a = loader
        .resolve_reached(&DiskTree, "./a.json", main.as_str(), STATIC, false)
        .unwrap();
    std::fs::remove_file(fixtures.path("a.json")).unwrap();
    let error = load_disk(&loader, &a).unwrap_err();
    assert!(
        error.contains("a .json file loads only as a JSON module"),
        "{error}"
    );
    let failures = graph(&loader).failures().clone();
    let reasons: Vec<_> = failures
        .values()
        .flatten()
        .map(|failure| &failure.reason)
        .collect();
    assert_eq!(
        reasons,
        [&FailureReason::Load(LoadFailure::ModuleType(
            graph::ModuleTypeMismatch::Untyped
        ))]
    );
}
