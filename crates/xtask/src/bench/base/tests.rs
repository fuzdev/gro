use gro_bench::lock::LOCK_FILE;

use super::*;

/// The checkout's `node_modules` is linked at its real path only into a
/// revision that holds the peer list; a link an earlier build left is
/// replaced, or removed for a revision without the list, and a real
/// directory is left alone.
#[test]
fn node_modules_is_linked_only_for_a_revision_that_reads_it() {
    let scratch =
        std::env::temp_dir().join(format!("xtask_base_node_modules_{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    let (root, src) = (scratch.join("root"), scratch.join("src"));
    // the checkout reached through a link, so its real path differs
    fs::create_dir_all(scratch.join("real/node_modules")).unwrap();
    std::os::unix::fs::symlink(scratch.join("real"), &root).unwrap();
    fs::create_dir_all(src.join("src")).unwrap();
    let link = src.join("node_modules");
    let target = || fs::read_link(&link).ok();
    let installed = root.join("node_modules").canonicalize().unwrap();
    // a revision without the list: nothing linked, a stale link removed
    link_node_modules(&root, &src).unwrap();
    assert!(link.symlink_metadata().is_err());
    std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
    link_node_modules(&root, &src).unwrap();
    assert!(link.symlink_metadata().is_err());
    // with the list: linked at the real path, a stale link replaced
    fs::write(src.join(PEER_LIST), "{}").unwrap();
    link_node_modules(&root, &src).unwrap();
    assert_eq!(target(), Some(installed.clone()));
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
    link_node_modules(&root, &src).unwrap();
    assert_eq!(target(), Some(installed));
    // a real directory, the clone's own, left alone
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    fs::write(link.join("kept"), "").unwrap();
    link_node_modules(&root, &src).unwrap();
    assert!(link.join("kept").is_file());
    fs::remove_dir_all(&scratch).unwrap();
}

/// The variables the parent of [`git_in_a_child`] sets, each naming
/// nothing, so a git command inheriting one fails.
const OVERRIDES_SET: [&str; 4] = [
    "GIT_DIR",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

/// The variable naming the scratch directory [`git_in_a_child`] works
/// in, set only by its parent.
const CHILD_DIR: &str = "XTASK_BENCH_GIT_CHILD";

/// The bench's git commands, resolving a revision, checking a clone for
/// its commit, cloning, and checking out, ignore `GIT_DIR`,
/// `GIT_COMMON_DIR`, and the object directories this process's
/// environment names: run in a child of this test binary with each set to
/// a path naming nothing, they work in the repositories their working
/// directories and flags name.
#[test]
fn the_bench_s_git_ignores_the_variables_that_redirect_it() {
    let scratch = std::env::temp_dir().join(format!("xtask_base_git_env_{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    let origin = scratch.join("origin");
    fs::create_dir_all(&origin).unwrap();
    fs::write(origin.join("file.txt"), "committed\n").unwrap();
    let git = |args: &[&str]| {
        let status = git_command()
            .args([
                "-c",
                "user.name=xtask",
                "-c",
                "user.email=xtask@localhost",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&origin)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "--quiet"]);
    git(&["add", "file.txt"]);
    git(&["commit", "--quiet", "-m", "base"]);
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "bench::base::tests::git_in_a_child",
            "--include-ignored",
            "--nocapture",
        ])
        .env(CHILD_DIR, &scratch);
    for name in OVERRIDES_SET {
        child.env(name, scratch.join("nothing"));
    }
    // a variable no list names, which git writes a file for
    child.env("GIT_TRACE", scratch.join("trace"));
    let output = child.output().unwrap();
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{printed}");
    assert!(printed.contains("1 passed"), "{printed}");
    assert!(!scratch.join("trace").exists());
    fs::remove_dir_all(&scratch).unwrap();
}

/// [`the_bench_s_git_ignores_the_variables_that_redirect_it`]'s child.
#[test]
#[ignore = "run by the_bench_s_git_ignores_the_variables_that_redirect_it in a child"]
fn git_in_a_child() {
    let Some(scratch) = std::env::var_os(CHILD_DIR).map(PathBuf::from) else {
        return;
    };
    for name in OVERRIDES_SET {
        assert!(std::env::var_os(name).is_some(), "{name}");
    }
    let removed: Vec<_> = git_command()
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_owned())
        .collect();
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            assert!(removed.contains(&name), "{name:?}");
        }
    }
    let origin = scratch.join("origin");
    let dir = scratch.join("bench_base");
    let sha = resolve(&origin, "HEAD").unwrap();
    check_clone(&origin, &dir, "HEAD", &sha).unwrap();
    let src = check_out(&origin, &dir, &sha).unwrap();
    assert_eq!(
        fs::read_to_string(src.join("file.txt")).unwrap(),
        "committed\n"
    );
    check_clone(&origin, &dir, "HEAD", &sha).unwrap();
}

#[test]
fn reads_the_pinned_channel() {
    let toml = "[toolchain]\n# a comment\nchannel = \"1.99.1\"\ncomponents = [\"clippy\"]\n";
    assert_eq!(pinned_channel(toml).as_deref(), Some("1.99.1"));
    assert_eq!(pinned_channel("[toolchain]\n"), None);
}

#[test]
fn checks_rustc_against_a_version_pin() {
    let rustc = "rustc 1.99.1 (abcdef012 2026-10-01)";
    assert_eq!(check_pin(rustc, "1.99.1"), Some(true));
    assert_eq!(check_pin(rustc, "1.99"), Some(true));
    assert_eq!(check_pin(rustc, "1.98.0"), Some(false));
    assert_eq!(check_pin(rustc, "1.9"), Some(false));
    assert_eq!(check_pin(rustc, "1.99.10"), Some(false));
    assert_eq!(check_pin(rustc, "stable"), None);
    assert_eq!(check_pin(rustc, "nightly-2026-10-01"), None);
}

#[test]
fn codegen_overrides_are_found_and_the_harmless_ones_left() {
    let names = [
        "PATH",
        "RUSTFLAGS",
        "CARGO_BUILD_JOBS",
        "CARGO_TARGET_DIR",
        "CARGO_PROFILE_RELEASE_LTO",
        "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
        "CARGO_BUILD_RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_INCREMENTAL",
        "RUSTC",
        "CARGO_HOME",
    ]
    .map(str::to_owned);
    assert_eq!(
        codegen_overrides(names),
        [
            "CARGO_BUILD_RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_INCREMENTAL",
            "CARGO_PROFILE_RELEASE_LTO",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
            "RUSTC",
        ]
    );
}

/// The bench takes a base dir that's missing, empty, holding only the
/// lock an earlier run left, or marked, marking each, and refuses any
/// other before it writes anything there: not its marker, and not a
/// lock file over another's.
#[test]
fn only_a_base_dir_the_bench_owns_is_taken() {
    let base = std::env::temp_dir().join(format!("xtask_base_owned_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let taken = |dir: &Path| take(dir).map(drop);
    let marked = |dir: &Path| fs::read_to_string(dir.join(MARKER)).ok();
    // missing, then empty, then holding the lock a run left
    let missing = base.join("missing/dir");
    let missing_taken = taken(&missing).is_ok() && marked(&missing).as_deref() == Some(MARKER_TEXT);
    let empty = base.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let empty_taken = taken(&empty).is_ok() && marked(&empty).as_deref() == Some(MARKER_TEXT);
    let left = base.join("left");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join(LOCK_FILE), "1234\n").unwrap();
    let left_taken = taken(&left).is_ok() && marked(&left).as_deref() == Some(MARKER_TEXT);
    // marked, by an earlier run or by hand, with a run's clone and binaries in it
    let old = base.join("old");
    fs::create_dir_all(old.join("src/.git")).unwrap();
    fs::create_dir_all(old.join("bin")).unwrap();
    fs::write(old.join(MARKER), "").unwrap();
    let old_taken = taken(&old).is_ok() && marked(&old).as_deref() == Some(MARKER_TEXT);
    // a checkout named by mistake, its lock file another's
    let foreign = base.join("foreign");
    fs::create_dir_all(foreign.join("src/.git")).unwrap();
    fs::write(foreign.join("src/keep"), "x").unwrap();
    fs::write(foreign.join(LOCK_FILE), "keep me").unwrap();
    let refused = taken(&foreign).unwrap_err();
    // a lock file no run left, and a marker that is a symlink
    let stranger = base.join("stranger");
    fs::create_dir_all(&stranger).unwrap();
    fs::write(stranger.join(LOCK_FILE), "not a process id").unwrap();
    let stranger_refused = taken(&stranger).is_err();
    let marker_file = base.join("marker");
    fs::write(&marker_file, MARKER_TEXT).unwrap();
    let linked = base.join("linked");
    fs::create_dir_all(linked.join("src")).unwrap();
    std::os::unix::fs::symlink(&marker_file, linked.join(MARKER)).unwrap();
    let linked_refused = taken(&linked).unwrap_err();
    // the other's marker marks nothing for the bench
    let reproducible = base.join("reproducible");
    fs::create_dir_all(reproducible.join("src")).unwrap();
    fs::write(reproducible.join(".check-reproducible"), "").unwrap();
    let reproducible_refused = taken(&reproducible).is_err();
    let file = base.join("file");
    fs::write(&file, "").unwrap();
    let not_a_dir = taken(&file).unwrap_err();
    let kept = (
        fs::read_to_string(foreign.join(LOCK_FILE)).unwrap(),
        foreign.join("src/keep").is_file(),
        foreign.join(MARKER).exists(),
        stranger.join(MARKER).exists(),
        reproducible.join(MARKER).exists(),
        fs::read_to_string(&marker_file).unwrap(),
    );
    fs::remove_dir_all(&base).unwrap();
    assert!(missing_taken && empty_taken && left_taken && old_taken);
    assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
    assert_eq!(
        refused.to_string(),
        format!(
            "bench failed: the base dir {} holds files (lock, src) and no .bench-base, so the \
             bench can't tell it's its own to check out and build in: pass another \
             --base-dir, or, if an earlier bench --base made it, remove it, or mark it as the \
             bench's with an empty .bench-base file in it",
            foreign.display()
        )
    );
    assert!(stranger_refused && reproducible_refused);
    assert!(
        linked_refused
            .to_string()
            .contains("(.bench-base, src) and no .bench-base"),
        "{linked_refused}"
    );
    assert_eq!(not_a_dir.exit_code(), crate::EXIT_INPUT);
    assert_eq!(
        not_a_dir.to_string(),
        format!(
            "bench failed: the base dir {} isn't a directory; pass another --base-dir",
            file.display()
        )
    );
    assert_eq!(
        kept,
        (
            "keep me".to_owned(),
            true,
            false,
            false,
            false,
            MARKER_TEXT.to_owned()
        )
    );
}

#[test]
fn a_held_base_dir_is_refused_as_input() {
    let dir = std::env::temp_dir().join(format!("xtask_base_lock_{}", std::process::id()));
    let held = lock(&dir).unwrap();
    let refused = lock(&dir).unwrap_err();
    drop(held);
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
    let message = refused.to_string();
    assert!(
        message.contains(&format!("in use by process {}", std::process::id())),
        "{message}"
    );
}
