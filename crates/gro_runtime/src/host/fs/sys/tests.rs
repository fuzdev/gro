use std::os::fd::AsFd as _;
use std::path::Path;

use super::{make_parents, open_root};
use crate::host::fs::roots::RenameEnd;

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
        Err((RenameEnd::To, error)) => error.raw_os_error(),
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
