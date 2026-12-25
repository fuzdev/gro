//! The mount namespace's calls and the capability they take, from inside a
//! child process: each case runs this binary again, the child, which enters
//! the namespaces, keeps the one capability, makes the mounts, and reports
//! what each write then meets; the parent reads its output. The namespaces
//! and the mounts are the whole process's, for good, so none is made in this
//! one, nor under libtest's harness, whose threads would refuse the
//! `unshare`.
//!
//! They need unprivileged user and mount namespaces, as `tests/namespace.rs`
//! does: a kernel that refuses them fails a case, naming the setting, never
//! skips it.

#![expect(clippy::unwrap_used, reason = "a test's setup and its failures panic")]

mod support;

use std::fs::File;
use std::os::fd::{AsFd as _, AsRawFd as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use gro_sys::capabilities::{self, BoundingSet, CapabilityError};
use gro_sys::namespace;

/// `CAP_SYS_ADMIN`'s bit in a capability set.
const SYS_ADMIN: u64 = 1 << 21;

fn main() {
    support::dispatch(parent, child);
}

/// Runs each case in a child and checks what it reports.
fn parent() {
    let exe = std::env::current_exe().unwrap();
    for (case, expected) in [
        // every write outside the clone meets the read-only mounts, by path
        // and through a handle opened before them, and the clone writes
        (
            "mounts",
            "kept: Dropped\nheld: 0 200000 200000 0 0\nmounts shared with the host: \
             0\nmounts that write: 1\noutside, a mode: 30\noutside, a time: 30\noutside, a \
             new file: 30\noutside, a removal: 30\ninside, a mode: ok\ninside, a time: \
             ok\ninside, a new file: ok\ninside, a rename between its directories: ok\nby \
             the handle from before the mounts: 30\nby the clone's handle: ok\nlast dropped: \
             ok\nheld: 0 0 0 0 0\na clone after: 1\n",
        ),
        // a clone set read-only over part of a writable one, a mount beneath
        // it too
        (
            "left_out",
            "the clone, a mode: ok\nthe part left out, a mode: 30\nthe part left out, a new \
             file: 30\na mount beneath the part, a mode: 30\nbeside it, a new file: ok\n",
        ),
        // the root's setting reaches a mount beside the root's own, and a
        // clone takes the mounts beneath it
        (
            "beneath",
            "a mount beside the root's, a mode: 30\nthe mount beneath came with the clone: \
             true\nthe mount beneath the clone, a new file: ok\n",
        ),
        // the one capability kept reaches no program the process starts
        (
            "kept",
            "kept: Dropped\nheld: 0 200000 200000 0 0\nits child: 0 0 0 0 0\n",
        ),
        // a process holding none has none to keep
        ("outside", "refused: failed to set the capability sets: 1\n"),
        // with the capabilities dropped, no mount is made
        ("dropped", "a clone: 1\nthe root read-only: 1\n"),
    ] {
        let mut command = Command::new(&exe);
        command.args(["child", case]);
        support::run_case(case, command, expected);
    }
}

/// Runs `case` in this process, the child.
fn child(case: &str) {
    match case {
        "mounts" => {
            let dir = scratch(case);
            let mounts = support::or_chain(namespace::enter_user_mount_namespace());
            mounts.refuse_nested_user_namespaces().unwrap();
            let bounding = support::or_chain(capabilities::drop_capabilities_but_sys_admin());
            println!("kept: {bounding:?}");
            println!("held: {}", shown());
            mounts.make_private().unwrap();
            let before = File::open(dir.join("w")).unwrap();
            let clone = mounts.clone_tree(before.as_fd()).unwrap();
            mounts.make_root_read_only().unwrap();
            let moved = clone.move_onto(before.as_fd()).unwrap();
            let (shared, writing) = mount_census();
            println!("mounts shared with the host: {shared}");
            println!("mounts that write: {writing}");
            report("outside, a mode", set_mode(&dir.join("out/f.txt")));
            report("outside, a time", set_time(&dir.join("out/f.txt")));
            report(
                "outside, a new file",
                File::create(dir.join("out/new")).map(drop),
            );
            report(
                "outside, a removal",
                std::fs::remove_file(dir.join("out/f.txt")),
            );
            report("inside, a mode", set_mode(&dir.join("w/a.txt")));
            report("inside, a time", set_time(&dir.join("w/a.txt")));
            report(
                "inside, a new file",
                File::create(dir.join("w/new")).map(drop),
            );
            report(
                "inside, a rename between its directories",
                std::fs::rename(dir.join("w/a.txt"), dir.join("w/sub/a.txt")),
            );
            report(
                "by the handle from before the mounts",
                set_mode(&through(before.as_raw_fd(), "sub/a.txt")),
            );
            report(
                "by the clone's handle",
                set_mode(&through(moved.as_raw_fd(), "sub/a.txt")),
            );
            report(
                "last dropped",
                capabilities::drop_last_capability().map_err(std::io::Error::other),
            );
            println!("held: {}", shown());
            report("a clone after", cloned(mounts.clone_tree(before.as_fd())));
        }
        "beneath" => {
            let dir = scratch(case);
            let mounts = support::or_chain(namespace::enter_user_mount_namespace());
            let out = File::open(dir.join("out")).unwrap();
            // two mounts of the namespace's own, `out` again at each place
            for place in ["other", "w/sub"] {
                let at = File::open(dir.join(place)).unwrap();
                let again = mounts.clone_tree(out.as_fd()).unwrap();
                drop(again.move_onto(at.as_fd()).unwrap());
            }
            let whole = File::open(dir.join("w")).unwrap();
            let clone = mounts.clone_tree(whole.as_fd()).unwrap();
            mounts.make_root_read_only().unwrap();
            drop(clone.move_onto(whole.as_fd()).unwrap());
            report(
                "a mount beside the root's, a mode",
                set_mode(&dir.join("other/f.txt")),
            );
            println!(
                "the mount beneath came with the clone: {}",
                dir.join("w/sub/f.txt").exists()
            );
            report(
                "the mount beneath the clone, a new file",
                File::create(dir.join("w/sub/new")).map(drop),
            );
        }
        "left_out" => {
            let dir = scratch(case);
            let mounts = support::or_chain(namespace::enter_user_mount_namespace());
            let whole = File::open(dir.join("w")).unwrap();
            let part = File::open(dir.join("w/sub")).unwrap();
            // a mount beneath the part, `out` again
            let out = File::open(dir.join("out")).unwrap();
            std::fs::create_dir(dir.join("w/sub/disk")).unwrap();
            let disk = File::open(dir.join("w/sub/disk")).unwrap();
            let again = mounts.clone_tree(out.as_fd()).unwrap();
            drop(again.move_onto(disk.as_fd()).unwrap());
            let clone = mounts.clone_tree(whole.as_fd()).unwrap();
            let left_out = mounts.clone_tree(part.as_fd()).unwrap();
            left_out.set_read_only().unwrap();
            mounts.make_root_read_only().unwrap();
            let moved = clone.move_onto(whole.as_fd()).unwrap();
            // the part's place on the clone now mounted, reached through it
            let place = File::open(through(moved.as_raw_fd(), "sub")).unwrap();
            drop(left_out.move_onto(place.as_fd()).unwrap());
            report("the clone, a mode", set_mode(&dir.join("w/a.txt")));
            report(
                "the part left out, a mode",
                set_mode(&dir.join("w/sub/b.txt")),
            );
            report(
                "the part left out, a new file",
                File::create(dir.join("w/sub/new")).map(drop),
            );
            report(
                "a mount beneath the part, a mode",
                set_mode(&dir.join("w/sub/disk/f.txt")),
            );
            report(
                "beside it, a new file",
                File::create(dir.join("w/new")).map(drop),
            );
        }
        "kept" => {
            let (_net, _mounts) = support::or_chain(namespace::enter_user_net_mount_namespace());
            let bounding = support::or_chain(capabilities::drop_capabilities_but_sys_admin());
            println!("kept: {bounding:?}");
            assert_eq!(bounding, BoundingSet::Dropped);
            println!("held: {}", shown());
            let status = Command::new("cat")
                .arg("/proc/self/status")
                .output()
                .unwrap()
                .stdout;
            println!(
                "its child: {}",
                shown_of(&String::from_utf8(status).unwrap())
            );
        }
        "outside" => {
            let error = capabilities::drop_capabilities_but_sys_admin().unwrap_err();
            let CapabilityError::Set(source) = &error else {
                unreachable!("{error:?}");
            };
            println!("refused: {error}: {}", source.raw_os_error().unwrap());
        }
        "dropped" => {
            let dir = scratch(case);
            let mounts = support::or_chain(namespace::enter_user_mount_namespace());
            support::or_chain(capabilities::drop_capabilities());
            let at = File::open(dir.join("w")).unwrap();
            report("a clone", cloned(mounts.clone_tree(at.as_fd())));
            report("the root read-only", mounts.make_root_read_only());
        }
        _ => unreachable!("no case {case}"),
    }
}

/// A directory of the case's own, made anew: `w/a.txt`, `w/sub/b.txt`,
/// `out/f.txt`, and an empty `other`.
fn scratch(case: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gro_sys_mounts_{case}"));
    // nothing there is the first run
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("w/sub")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::create_dir_all(dir.join("other")).unwrap();
    for file in ["w/a.txt", "w/sub/b.txt", "out/f.txt"] {
        std::fs::write(dir.join(file), "x").unwrap();
    }
    dir
}

/// The path of `rest` beneath the directory `fd` names, through the
/// process's own descriptor, so the lookup starts on the mount the
/// descriptor was opened in.
fn through(fd: i32, rest: &str) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{fd}/{rest}"))
}

/// How a clone ended, by the error of the call that failed.
fn cloned(result: std::io::Result<gro_sys::mounts::Tree>) -> std::io::Result<()> {
    result.map(drop)
}

/// The namespace's mounts, from `/proc/self/mountinfo`: how many are shared
/// with another namespace or receive its mounts (a `shared:` or `master:`
/// field), and how many aren't read-only.
fn mount_census() -> (usize, usize) {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    let mut shared = 0;
    let mut writing = 0;
    for line in mounts.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let end = fields.iter().position(|field| *field == "-").unwrap();
        if fields[6..end]
            .iter()
            .any(|field| field.starts_with("shared:") || field.starts_with("master:"))
        {
            shared += 1;
        }
        if !fields[5].split(',').any(|option| option == "ro") {
            writing += 1;
        }
    }
    (shared, writing)
}

/// Sets `path`'s modification time, through a descriptor that reads it.
fn set_time(path: &Path) -> std::io::Result<()> {
    File::open(path)?.set_modified(std::time::SystemTime::now())
}

/// Sets `path`'s mode.
fn set_mode(path: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// Prints how `what` ended: `ok`, or its error's number.
fn report(what: &str, result: std::io::Result<()>) {
    match result {
        Ok(()) => println!("{what}: ok"),
        Err(error) => match error.raw_os_error() {
            Some(code) => println!("{what}: {code}"),
            None => println!("{what}: {error}"),
        },
    }
}

/// The calling process's five capability sets, in hex.
fn shown() -> String {
    shown_of(&std::fs::read_to_string("/proc/self/status").unwrap())
}

/// The five sets of a `/proc/<pid>/status` text, in hex, in its order:
/// `CapInh`, `CapPrm`, `CapEff`, `CapBnd`, `CapAmb`.
fn shown_of(status: &str) -> String {
    let sets = ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"].map(|name| {
        let value = status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap();
        u64::from_str_radix(value.trim(), 16).unwrap()
    });
    assert!(sets[1] == 0 || sets[1] == SYS_ADMIN);
    sets.map(|set| format!("{set:x}")).join(" ")
}
