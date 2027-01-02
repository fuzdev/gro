use std::os::fd::AsFd as _;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{CopyCall, InRootError, OpError, Opened, make_parents, open_in_root, open_root};

/// `make_parents` beneath a fresh directory holding a file, a directory,
/// and symlinks to each, to nothing, to themselves, and out of it: a
/// parent there passes only as a directory, a final symlink followed
/// beneath, else fails at the destination as the parent's lookup does,
/// whatever its callers would find after it.
#[test]
fn a_copy_s_parents_there_pass_only_as_a_directory() {
    let base = std::env::temp_dir().join(format!("gro_make_parents_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("root");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir(base.join("out")).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    for (name, target) in [
        ("to_sub", "sub"),
        ("to_file", "a.txt"),
        ("dangling", "missing"),
        ("loop", "loop"),
        ("escape", "../out"),
    ] {
        std::os::unix::fs::symlink(target, dir.join(name)).unwrap();
    }
    let root = open_root(&dir).unwrap();
    let parents = |to: &str| make_parents(root.as_fd(), Path::new(to));
    let errno = |to: &str| match parents(to) {
        Err((CopyCall::Destination, error)) => error.raw_os_error(),
        other => panic!("{to}: {other:?}"),
    };
    for passing in ["x", "sub/x", "sub/x/", "to_sub/x", "made/deep/x"] {
        assert!(parents(passing).is_ok(), "{passing}");
    }
    assert!(dir.join("made/deep").is_dir());
    assert_eq!(errno("a.txt/x"), Some(libc::ENOTDIR));
    assert_eq!(errno("to_file/x"), Some(libc::ENOTDIR));
    assert_eq!(errno("dangling/x"), Some(libc::ENOENT));
    assert_eq!(errno("loop/x"), Some(libc::ELOOP));
    assert_eq!(errno("escape/x"), Some(libc::EXDEV));
    std::fs::remove_dir_all(&base).unwrap();
}

/// A directory moved out of a root and back as an op walks through it is there
/// or missing, never a path that leaves, which the op would throw as
/// `outside_root` and a run's open by an absolute path record as refused:
/// whether it's on the way to the handle's directory or to what's beneath it.
///
/// Where the two threads share a CPU no op may meet a move, so none failing is
/// the pass, never proof that one met.
#[test]
fn a_directory_moved_out_as_an_op_walks_it_is_no_escape() {
    let base = std::env::temp_dir().join(format!("gro_moved_as_walked_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (inside, out) = (base.join("root/a"), base.join("out"));
    std::fs::create_dir_all(inside.join("b")).unwrap();
    std::fs::write(inside.join("b/f"), "inside").unwrap();
    let path = base.join("root");
    let root = Arc::new(open_root(&path).unwrap());
    let path = path.to_str().unwrap();
    let stat = |beneath: &str, rel: &str| {
        super::stat(Arc::clone(&root), beneath.to_owned(), rel.to_owned(), true)
            .err()
            .and_then(|error| match error {
                OpError::Handle(error) | OpError::Target(error) => Some(error),
                OpError::Refused(_) => None,
            })
    };
    let reach = |base: &str, rel: &str, whole: bool| {
        let (root, step) = (Arc::clone(&root), Opened::Entry);
        open_in_root(
            root,
            path.to_owned(),
            base.to_owned(),
            rel.to_owned(),
            step,
            whole,
        )
        .err()
        .map(|(InRootError::Base(error) | InRootError::Target(error))| error)
    };
    let is_done = AtomicBool::new(false);
    let mut escaped = None;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !is_done.load(Ordering::Relaxed) {
                std::fs::rename(&inside, &out).unwrap();
                std::fs::rename(&out, &inside).unwrap();
            }
        });
        let started = Instant::now();
        while escaped.is_none() && started.elapsed() < Duration::from_secs(1) {
            escaped = [
                ("the target", stat("", "a/b/f")),
                ("the handle", stat("a/b", "f")),
                ("a reach", reach("", "a/b/f", false)),
                ("a reach's base", reach("a/b", "f", false)),
                ("a reach from `/`", reach("", "a/b/f", true)),
            ]
            .into_iter()
            .find(|(_, error)| error.as_ref().is_some_and(super::is_escape));
        }
        is_done.store(true, Ordering::Relaxed);
    });
    assert!(escaped.is_none(), "{escaped:?}");
    std::fs::remove_dir_all(&base).unwrap();
}
