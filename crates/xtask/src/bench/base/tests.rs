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
    link_node_modules(&root.join("node_modules"), &src).unwrap();
    assert!(link.symlink_metadata().is_err());
    std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
    link_node_modules(&root.join("node_modules"), &src).unwrap();
    assert!(link.symlink_metadata().is_err());
    // with the list: linked at the real path, a stale link replaced
    fs::write(src.join(PEER_LIST), "{}").unwrap();
    link_node_modules(&root.join("node_modules"), &src).unwrap();
    assert_eq!(target(), Some(installed.clone()));
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(scratch.join("gone"), &link).unwrap();
    link_node_modules(&root.join("node_modules"), &src).unwrap();
    assert_eq!(target(), Some(installed));
    // a real directory, the clone's own, left alone
    fs::remove_file(&link).unwrap();
    fs::create_dir(&link).unwrap();
    fs::write(link.join("kept"), "").unwrap();
    link_node_modules(&root.join("node_modules"), &src).unwrap();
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

#[test]
fn a_peer_list_names_the_packages_of_its_files() {
    let list = r#"{"description": "d", "peers": {
        "@s/a/dist/x.js": "0", "@s/a/dist/y.js": "0", "@s/b/z.js": "0", "plain/index.js": "0"}}"#;
    assert_eq!(
        peer_packages(list),
        Ok(BTreeSet::from([
            "@s/a".to_owned(),
            "@s/b".to_owned(),
            "plain".to_owned()
        ]))
    );
    assert_eq!(peer_packages(r#"{"peers": {}}"#), Ok(BTreeSet::new()));
    // a scope alone, or an empty segment, names no package
    for path in ["@s", "@s/", "/a.js"] {
        let list = format!(r#"{{"peers": {{"{path}": "0"}}}}"#);
        assert_eq!(
            peer_packages(&list),
            Err(format!("the pinned path `{path}` names no package")),
            "{path}"
        );
    }
    assert!(peer_packages(r#"{"files": {}}"#).is_err());
    assert!(peer_packages("not json").is_err());
}

/// A lockfile's `packages` holding `entries`, each `(name, version)` locked
/// under `node_modules/<name>`.
fn lockfile(entries: &[(&str, &str)]) -> serde_json::Value {
    let packages: serde_json::Map<String, serde_json::Value> = entries
        .iter()
        .map(|(name, version)| {
            (
                format!("node_modules/{name}"),
                serde_json::json!({"version": version, "integrity": format!("sha512-{version}")}),
            )
        })
        .chain([(String::new(), serde_json::json!({"version": "1.0.0"}))])
        .collect();
    serde_json::json!({"lockfileVersion": 3, "packages": packages})
}

/// Only the packages the A/B reads are compared, an entry either lockfile
/// lacks differing, and a missing lockfile lacking every entry.
#[test]
fn the_packages_read_differ_by_their_locked_entries() {
    let names = BTreeSet::from(["@s/a".to_owned(), "b".to_owned(), "c".to_owned()]);
    let head = lockfile(&[("@s/a", "1"), ("b", "1"), ("c", "1"), ("unread", "1")]);
    let same = lockfile(&[("@s/a", "1"), ("b", "1"), ("c", "1"), ("unread", "2")]);
    assert_eq!(
        differing_packages(&same, &head, &names),
        Vec::<String>::new()
    );
    let moved = lockfile(&[("@s/a", "0"), ("b", "1"), ("unread", "1")]);
    assert_eq!(differing_packages(&moved, &head, &names), ["@s/a", "c"]);
    assert_eq!(differing_packages(&head, &moved, &names), ["@s/a", "c"]);
    // the integrity alone moved
    let mut repacked = head.clone();
    repacked["packages"]["node_modules/b"]["integrity"] = serde_json::json!("sha512-other");
    assert_eq!(differing_packages(&repacked, &head, &names), ["b"]);
    assert_eq!(
        differing_packages(&serde_json::Value::Null, &head, &names),
        ["@s/a", "b", "c"]
    );
    assert_eq!(
        differing_packages(&serde_json::Value::Null, &serde_json::Value::Null, &names),
        Vec::<String>::new()
    );
}

/// A scratch checkout and base clone for [`base_install`], with a fake
/// `npm` that records each call's arguments and directory, then makes a
/// `node_modules` there, or fails when `fail` exists beside it.
struct InstallScratch {
    scratch: PathBuf,
    root: PathBuf,
    dir: PathBuf,
    src: PathBuf,
    npm: PathBuf,
}

impl InstallScratch {
    fn new(test: &str) -> Self {
        let scratch =
            std::env::temp_dir().join(format!("xtask_base_{test}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let (root, dir) = (scratch.join("root"), scratch.join("bench_base"));
        let src = dir.join("src");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::create_dir_all(&root).unwrap();
        let npm = scratch.join("npm");
        fs::write(
            &npm,
            "#!/bin/sh\necho \"$* in $(pwd)\" >> \"$(dirname \"$0\")/calls\"\n\
             test -e \"$(dirname \"$0\")/fail\" && exit 3\nmkdir -p node_modules/a\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&npm).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        fs::set_permissions(&npm, permissions).unwrap();
        Self {
            scratch,
            root,
            dir,
            src,
            npm,
        }
    }

    /// Writes the lockfile `lock` into `checkout`, with a manifest.
    fn lock(checkout: &Path, lock: &serde_json::Value) {
        fs::write(checkout.join(LOCKFILE), lock.to_string()).unwrap();
        fs::write(checkout.join(MANIFEST), "{}").unwrap();
    }

    fn install(&self, suite_packages: &[&str]) -> Result<BaseInstall, XtaskError> {
        let read = suite_packages
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        base_install(
            &self.root,
            &self.dir,
            &self.src,
            "base",
            &read,
            self.npm.to_str().unwrap(),
        )
    }

    /// Each call the fake `npm` recorded.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.scratch.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for InstallScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

/// A base locking the packages the A/B reads, its peers and the suite's,
/// as the checkout does reads the checkout's install, running no `npm`;
/// one locking any otherwise gets an install of its own lockfile, made
/// once by `npm ci --offline --ignore-scripts` in the base dir and kept
/// until its lockfile moves.
#[test]
fn a_base_locking_its_packages_otherwise_gets_its_own_install() {
    let scratch = InstallScratch::new("install");
    let head = lockfile(&[("@s/peer", "2"), ("copied", "1"), ("unread", "1")]);
    InstallScratch::lock(&scratch.root, &head);
    fs::write(
        scratch.src.join(PEER_LIST),
        r#"{"peers": {"@s/peer/dist/a.js": "0"}}"#,
    )
    .unwrap();
    // the same entries but one the A/B doesn't read
    InstallScratch::lock(
        &scratch.src,
        &lockfile(&[("@s/peer", "2"), ("copied", "1"), ("unread", "0")]),
    );
    let same = scratch.install(&["copied"]).unwrap();
    let calls_after_same = scratch.calls();
    // the peer its build reads, locked otherwise
    let base = lockfile(&[("@s/peer", "1"), ("copied", "1"), ("unread", "1")]);
    InstallScratch::lock(&scratch.src, &base);
    let peer = scratch.install(&["copied"]).unwrap();
    let again = scratch.install(&["copied"]).unwrap();
    let calls_after_again = scratch.calls();
    // a package only the suite copies, locked otherwise, and the install
    // made again for the lockfile that moved
    InstallScratch::lock(
        &scratch.src,
        &lockfile(&[("@s/peer", "2"), ("copied", "0"), ("unread", "1")]),
    );
    let copied = scratch.install(&["copied"]).unwrap();
    let calls_after_copied = scratch.calls();
    let install = scratch.dir.join(INSTALL_DIR);
    let node_modules = install.join("node_modules").canonicalize().unwrap();
    let stamp = fs::read_to_string(install.join(INSTALL_STAMP)).unwrap();
    let copied_lock = fs::read_to_string(install.join(LOCKFILE)).unwrap();

    assert_eq!(same, BaseInstall::Checkout);
    assert!(calls_after_same.is_empty(), "{calls_after_same:?}");
    assert_eq!(
        peer,
        BaseInstall::Own {
            node_modules: node_modules.clone(),
            differing: vec!["@s/peer".to_owned()],
        }
    );
    assert_eq!(peer, again);
    assert_eq!(
        calls_after_again,
        [format!(
            "ci --offline --ignore-scripts --no-audit --no-fund --no-update-notifier in {}",
            install.display()
        )]
    );
    assert_eq!(
        copied,
        BaseInstall::Own {
            node_modules,
            differing: vec!["copied".to_owned()],
        }
    );
    assert_eq!(calls_after_copied.len(), 2, "{calls_after_copied:?}");
    assert_eq!(stamp.len(), 64);
    assert_eq!(
        copied_lock,
        fs::read_to_string(scratch.src.join(LOCKFILE)).unwrap()
    );
}

/// An install npm's cache can't make fails as input, naming the packages
/// locked otherwise and the fix, and leaves no stamp, so the next A/B makes
/// it again; a base with no lockfile to install is refused before npm runs.
#[test]
fn an_install_npm_can_t_make_offline_is_refused_with_the_fix() {
    let scratch = InstallScratch::new("install_refused");
    InstallScratch::lock(&scratch.root, &lockfile(&[("copied", "1")]));
    InstallScratch::lock(&scratch.src, &lockfile(&[("copied", "0")]));
    fs::write(scratch.scratch.join("fail"), "").unwrap();
    let refused = scratch.install(&["copied"]).unwrap_err();
    let stamped = scratch.dir.join(INSTALL_DIR).join(INSTALL_STAMP).exists();
    // made whole once npm can, then refused again with a stamp from before
    fs::remove_file(scratch.scratch.join("fail")).unwrap();
    scratch.install(&["copied"]).unwrap();
    InstallScratch::lock(&scratch.src, &lockfile(&[("copied", "2")]));
    fs::write(scratch.scratch.join("fail"), "").unwrap();
    let refused_again = scratch.install(&["copied"]).unwrap_err();
    let stale_stamp = scratch.dir.join(INSTALL_DIR).join(INSTALL_STAMP).exists();
    fs::remove_file(scratch.src.join(LOCKFILE)).unwrap();
    let calls_before = scratch.calls().len();
    let unlocked = scratch.install(&["copied"]).unwrap_err();
    let calls_after = scratch.calls().len();

    assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
    let message = refused.to_string();
    for part in [
        "the base at base locks copied otherwise than this checkout",
        "ci --offline --ignore-scripts",
        "couldn't make one from npm's cache",
        "ci --ignore-scripts --no-audit --no-fund` there once with the network",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    assert!(!stamped);
    assert_eq!(refused_again.exit_code(), crate::EXIT_INPUT);
    assert!(!stale_stamp);
    assert_eq!(unlocked.exit_code(), crate::EXIT_INPUT);
    assert!(
        unlocked.to_string().contains("has no package-lock.json"),
        "{unlocked}"
    );
    assert_eq!(calls_before, calls_after);
}

/// A package the suite copies that the base's install has nothing at is
/// named, and one it holds, even as a file, isn't.
#[test]
fn the_packages_the_base_s_install_lacks_are_named() {
    let scratch = std::env::temp_dir().join(format!("xtask_base_missing_{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(scratch.join("@s/held")).unwrap();
    fs::write(scratch.join("file"), "").unwrap();
    let copied = ["@s/held", "@s/gone", "file", "gone"]
        .map(str::to_owned)
        .into_iter()
        .collect();
    let missing = missing_from_install(&copied, &scratch);
    fs::remove_dir_all(&scratch).unwrap();
    assert_eq!(missing, ["@s/gone", "gone"]);
}
