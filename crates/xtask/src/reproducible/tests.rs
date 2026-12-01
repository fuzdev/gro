use gro_bench::git::git_command;
use gro_bench::lock::LOCK_FILE;

use super::*;

/// A minimal ELF64 file: the header, two sections' bytes, the name
/// table, and the section headers (a null one, `.text`, `.data`, and
/// `.shstrtab`), with `.text` and `.data` holding `text` and `data`.
fn elf(text: &[u8], data: &[u8]) -> Vec<u8> {
    let names = b"\0.text\0.data\0.shstrtab\0";
    let mut file = vec![0u8; ELF64_HEADER];
    file[..6].copy_from_slice(b"\x7fELF\x02\x01");
    let text_offset = file.len();
    file.extend_from_slice(text);
    let data_offset = file.len();
    file.extend_from_slice(data);
    let names_offset = file.len();
    file.extend_from_slice(names);
    let table = file.len();
    let mut header = |name: u32, kind: u32, offset: usize, size: usize| {
        let mut entry = [0u8; 64];
        entry[..4].copy_from_slice(&name.to_le_bytes());
        entry[4..8].copy_from_slice(&kind.to_le_bytes());
        entry[24..32].copy_from_slice(&u64::try_from(offset).unwrap().to_le_bytes());
        entry[32..40].copy_from_slice(&u64::try_from(size).unwrap().to_le_bytes());
        file.extend_from_slice(&entry);
    };
    header(0, 0, 0, 0);
    header(1, 1, text_offset, text.len());
    header(7, 1, data_offset, data.len());
    header(13, 3, names_offset, names.len());
    file[0x28..0x30].copy_from_slice(&u64::try_from(table).unwrap().to_le_bytes());
    file[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
    file[0x3c..0x3e].copy_from_slice(&4u16.to_le_bytes());
    file[0x3e..0x40].copy_from_slice(&3u16.to_le_bytes());
    file
}

#[test]
fn reads_the_sections_of_an_elf_file() {
    let file = elf(b"TEXT", b"DATA!");
    let found = sections(&file).unwrap();
    let names: Vec<&str> = found.iter().map(|section| section.name.as_str()).collect();
    assert_eq!(names, ["", ".text", ".data", ".shstrtab"]);
    assert_eq!(found[1].bytes(&file), b"TEXT");
    assert_eq!(found[2].bytes(&file), b"DATA!");
    assert_eq!(sections(b"not an elf file"), None);
    // a section header table past the end
    let mut cut = file.clone();
    cut.truncate(file.len() - 1);
    assert_eq!(sections(&cut), None);
}

/// This test's own executable, a real ELF file, has the sections every
/// linked binary does.
#[test]
fn reads_the_sections_of_this_executable() {
    let file = fs::read(std::env::current_exe().unwrap()).unwrap();
    let found = sections(&file).unwrap();
    for name in [".text", ".rodata", ".data"] {
        assert!(
            found.iter().any(|section| section.name == name),
            "{name} in {found:?}"
        );
    }
}

#[test]
fn names_the_first_differing_section_and_every_one_that_differs() {
    let a = elf(b"TEXT", b"DATA!");
    assert_eq!(describe(&a, &a), "are identical");
    let data = elf(b"TEXT", b"DATA?");
    assert_eq!(
        describe(&a, &data),
        format!(
            "differ first at byte {}, in section .data; the sections that differ: .data",
            ELF64_HEADER + 8
        )
    );
    let both = elf(b"TEXt", b"DATA?");
    assert_eq!(
        describe(&a, &both),
        format!(
            "differ first at byte {}, in section .text; the sections that differ: .text, .data",
            ELF64_HEADER + 3
        )
    );
    // a longer .text moves every later byte, the section header table
    // too, whose offset the ELF header holds: sections are compared by
    // name and content, not offset
    let longer = elf(b"TEXT!", b"DATA!");
    assert_eq!(
        describe(&a, &longer),
        "differ first at byte 40, in the ELF header; the sections that differ: .text"
    );
    let mut header = a.clone();
    header[7] = 1;
    assert_eq!(
        describe(&a, &header),
        "differ first at byte 7, in the ELF header; no section's bytes differ"
    );
    assert_eq!(
        describe(b"not elf", b"not elF"),
        "differ first at byte 6; one isn't a 64-bit little-endian ELF file, so no section \
             is named"
    );
}

#[test]
fn a_prefix_differs_at_its_end() {
    assert_eq!(first_difference(b"abc", b"abc"), None);
    assert_eq!(first_difference(b"abc", b"abd"), Some(2));
    assert_eq!(first_difference(b"ab", b"abc"), Some(2));
    assert_eq!(first_difference(b"abc", b""), Some(0));
}

#[test]
fn the_clone_s_directory_is_kept_apart_from_the_checkout() {
    let root = crate::root();
    let inside = work_dir(&root, Some(root.join("target/reproducible")), &[]).unwrap_err();
    assert_eq!(inside.exit_code(), crate::EXIT_INPUT);
    assert!(
        inside.to_string().starts_with("check-reproducible: "),
        "{inside}"
    );
    let above = root.parent().unwrap().to_owned();
    assert!(work_dir(&root, Some(above), &[]).is_err());
    let apart = std::env::temp_dir().join("gro_reproducible_apart");
    assert_eq!(work_dir(&root, Some(apart.clone()), &[]).unwrap(), apart);
}

/// A `--dir` that climbs with `..` is refused, though it reads as apart:
/// the kernel resolves a missing part's `..` only once the part is made,
/// so `<parent>/missing/../<checkout>` reads as beside the checkout and
/// would be made as the checkout.
#[test]
fn a_dir_that_climbs_is_refused() {
    let root = crate::root();
    let into = root
        .parent()
        .unwrap()
        .join("xtask_reproducible_missing/..")
        .join(root.file_name().unwrap());
    let apart = std::env::temp_dir().join("xtask_reproducible_missing/../apart");
    for dir in [into, apart] {
        let refused = work_dir(&root, Some(dir), &[]).unwrap_err();
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        assert!(
            refused.to_string().contains("climbs with `..`"),
            "{refused}"
        );
    }
}

/// The check takes a directory that's missing, marked, or holding only
/// the lock an earlier run left, and refuses any other, writing nothing
/// in it: not its `src`, and not a lock file of another's.
#[test]
fn only_a_directory_the_check_owns_is_taken() {
    let root = crate::root();
    let base =
        std::env::temp_dir().join(format!("xtask_reproducible_owned_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let foreign = base.join("foreign");
    fs::create_dir_all(foreign.join("src")).unwrap();
    fs::write(foreign.join("src/keep"), "x").unwrap();
    fs::write(foreign.join(LOCK_FILE), "keep me").unwrap();
    let refused = take(&root, &foreign).map(|_| ()).unwrap_err();
    // a lock file that isn't one a run left
    let stranger = base.join("stranger");
    fs::create_dir_all(&stranger).unwrap();
    fs::write(stranger.join(LOCK_FILE), "not a process id").unwrap();
    let stranger_refused = take(&root, &stranger).is_err();
    // a lock as a run leaves it
    let left = base.join("left");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join(LOCK_FILE), "1234\n").unwrap();
    let adopted = take(&root, &left).map(|(dir, _)| dir).unwrap();
    let left_real = left.canonicalize().unwrap();
    let marked = fs::read_to_string(left.join(MARKER)).unwrap();
    // a marked directory with an earlier run's clone kept in it
    fs::create_dir_all(left.join("src/target")).unwrap();
    let again = take(&root, &left).is_ok();
    // a directory named through a symlink is taken as its real path
    let link = base.join("link");
    std::os::unix::fs::symlink(&left, &link).unwrap();
    let through_link = take(&root, &link).map(|(dir, _)| dir).unwrap();
    let fresh = take(&root, &base.join("fresh/dir")).is_ok();
    let fresh_marked = base.join("fresh/dir").join(MARKER).is_file();
    let file = base.join("file");
    fs::write(&file, "").unwrap();
    let not_a_dir = take(&root, &file).map(|_| ()).unwrap_err();
    let kept = (
        foreign.join("src/keep").is_file(),
        fs::read_to_string(foreign.join(LOCK_FILE)).unwrap(),
        foreign.join(MARKER).exists(),
    );
    fs::remove_dir_all(&base).unwrap();
    assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
    assert_eq!(
        refused.to_string(),
        format!(
            "check-reproducible: {} holds files the check didn't make (lock, src) and no \
                 .check-reproducible, so it isn't the check's to clone into; pass another --dir, \
                 or remove the directory if an earlier check-reproducible made it",
            foreign.display()
        )
    );
    assert_eq!(kept, (true, "keep me".to_owned(), false));
    assert!(stranger_refused);
    assert_eq!(adopted, left_real);
    assert_eq!(marked, MARKER_TEXT);
    assert!(again);
    assert_eq!(through_link, left_real);
    assert!(fresh && fresh_marked);
    assert_eq!(not_a_dir.exit_code(), crate::EXIT_INPUT);
    assert!(
        not_a_dir.to_string().contains("isn't a directory"),
        "{not_a_dir}"
    );
}

/// A symlink is neither the lock an earlier run left nor the marker,
/// whatever it points at: a `lock` linked to a file holding a process
/// id would have the check's lock write through it, and a marker linked
/// to a file holding the marker's text would hand it a directory it
/// didn't make. Each is refused and its target left as it was.
#[test]
fn a_symlink_is_neither_a_left_lock_nor_the_marker() {
    let root = crate::root();
    let base =
        std::env::temp_dir().join(format!("xtask_reproducible_links_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let pid_file = base.join("pid");
    fs::write(&pid_file, "42\n").unwrap();
    let linked_lock = base.join("linked_lock");
    fs::create_dir_all(&linked_lock).unwrap();
    std::os::unix::fs::symlink(&pid_file, linked_lock.join(LOCK_FILE)).unwrap();
    let lock_refused = take(&root, &linked_lock).map(|_| ()).unwrap_err();
    let marker_file = base.join("marker");
    fs::write(&marker_file, MARKER_TEXT).unwrap();
    let linked_marker = base.join("linked_marker");
    fs::create_dir_all(linked_marker.join("src")).unwrap();
    fs::write(linked_marker.join("src/keep"), "x").unwrap();
    std::os::unix::fs::symlink(&marker_file, linked_marker.join(MARKER)).unwrap();
    let marker_refused = take(&root, &linked_marker).map(|_| ()).unwrap_err();
    let kept = (
        fs::read_to_string(&pid_file).unwrap(),
        linked_marker.join("src/keep").is_file(),
        linked_lock.join(MARKER).exists(),
    );
    fs::remove_dir_all(&base).unwrap();
    assert_eq!(lock_refused.exit_code(), crate::EXIT_INPUT);
    assert!(
        lock_refused.to_string().contains("(lock)"),
        "{lock_refused}"
    );
    assert_eq!(marker_refused.exit_code(), crate::EXIT_INPUT);
    assert!(
        marker_refused
            .to_string()
            .contains("(.check-reproducible, src)"),
        "{marker_refused}"
    );
    assert_eq!(kept, ("42\n".to_owned(), true, false));
}

/// The clone reads the taken directory again before it removes an
/// earlier `src`: a parent swapped for a symlink since [`take`], or a
/// directory of another's moved into its place, is refused, its `src`
/// left as it was.
#[test]
fn the_clone_reads_its_directory_again_before_it_removes_anything() {
    let root = crate::root();
    let base =
        std::env::temp_dir().join(format!("xtask_reproducible_again_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    // a commit no checkout holds, so a clone that went on would fail
    let sha = "0".repeat(40);
    let (swapped, _held) = take(&root, &base.join("parent/dir")).unwrap();
    fs::create_dir_all(swapped.join("src")).unwrap();
    fs::write(swapped.join("src/keep"), "x").unwrap();
    let parent = swapped.parent().unwrap().to_owned();
    let moved = parent.with_file_name("moved");
    fs::rename(&parent, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &parent).unwrap();
    let through_swap = clone(&root, &swapped, &sha, &[]).map(|_| ()).unwrap_err();
    let (replaced, _held) = take(&root, &base.join("replaced")).unwrap();
    fs::remove_file(replaced.join(MARKER)).unwrap();
    fs::create_dir_all(replaced.join("src")).unwrap();
    fs::write(replaced.join("src/keep"), "x").unwrap();
    let unmarked = clone(&root, &replaced, &sha, &[]).map(|_| ()).unwrap_err();
    let kept = (
        moved.join("dir/src/keep").is_file(),
        replaced.join("src/keep").is_file(),
    );
    fs::remove_dir_all(&base).unwrap();
    assert_eq!(through_swap.exit_code(), crate::EXIT_INPUT);
    assert!(
        through_swap
            .to_string()
            .contains("so nothing in it is removed"),
        "{through_swap}"
    );
    assert_eq!(unmarked.exit_code(), crate::EXIT_INPUT);
    assert!(
        unmarked
            .to_string()
            .contains("(src) and no .check-reproducible"),
        "{unmarked}"
    );
    assert_eq!(kept, (true, true));
}

/// A pass removes its clone only from a directory still taken: a parent
/// swapped for a symlink since [`take`], or a directory of another's
/// moved into its place, is refused, its `src` left as it was.
#[test]
fn a_passed_clone_is_removed_only_from_a_directory_still_taken() {
    let root = crate::root();
    let base =
        std::env::temp_dir().join(format!("xtask_reproducible_remove_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (swapped, _held) = take(&root, &base.join("parent/dir")).unwrap();
    fs::create_dir_all(swapped.join("src")).unwrap();
    fs::write(swapped.join("src/keep"), "x").unwrap();
    let parent = swapped.parent().unwrap().to_owned();
    let moved = parent.with_file_name("moved");
    fs::rename(&parent, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &parent).unwrap();
    let through_swap = remove_clone(&swapped).unwrap_err();
    let (replaced, _held) = take(&root, &base.join("replaced")).unwrap();
    fs::remove_file(replaced.join(MARKER)).unwrap();
    fs::create_dir_all(replaced.join("src")).unwrap();
    fs::write(replaced.join("src/keep"), "x").unwrap();
    let unmarked = remove_clone(&replaced).unwrap_err();
    let (taken, _held) = take(&root, &base.join("taken")).unwrap();
    fs::create_dir_all(taken.join("src")).unwrap();
    fs::write(taken.join("src/clone"), "x").unwrap();
    let removed =
        remove_clone(&taken).is_ok() && !taken.join("src").exists() && taken.join(MARKER).is_file();
    let kept = (
        moved.join("dir/src/keep").is_file(),
        replaced.join("src/keep").is_file(),
    );
    fs::remove_dir_all(&base).unwrap();
    assert!(
        through_swap
            .to_string()
            .contains("so nothing in it is removed"),
        "{through_swap}"
    );
    assert!(
        unmarked
            .to_string()
            .contains("(src) and no .check-reproducible"),
        "{unmarked}"
    );
    assert_eq!(kept, (true, true));
    assert!(removed);
}

/// A variable that configures how cargo compiles is refused first too,
/// `RUSTC` among them, before the `--dir` is read.
#[test]
fn a_codegen_override_in_the_environment_is_refused_first() {
    let root = crate::root();
    let dir = std::env::temp_dir().join("xtask_reproducible_missing/../overridden");
    let env = [(OsString::from("RUSTC"), OsString::from("rustc"))];
    let refused = check_reproducible(&root, Some(dir), &env).unwrap_err();
    assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
    let message = refused.to_string();
    assert!(
        message.contains("would take RUSTC and the clone's wouldn't"),
        "{message}"
    );
}

/// A cargo config only the clone's build would read, above the clone's
/// directory or in it, is refused: by [`work_dir`], before anything is
/// made, and by [`clone`], before anything is removed. One above the
/// checkout too, or cargo's home's, which both builds read, isn't.
#[test]
fn a_cargo_config_only_the_clone_reads_is_refused() {
    let root = crate::root();
    let base =
        std::env::temp_dir().join(format!("xtask_reproducible_config_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let env = |vars: &[(&str, &Path)]| -> Vec<(OsString, OsString)> {
        vars.iter()
            .map(|(name, value)| (OsString::from(name), value.as_os_str().to_owned()))
            .collect()
    };
    let config = |dir: &Path, name: &str| {
        fs::create_dir_all(dir.join(".cargo")).unwrap();
        fs::write(dir.join(".cargo").join(name), "").unwrap();
    };
    config(&base.join("above"), "config.toml");
    let above = work_dir(&root, Some(base.join("above/dir")), &[]).unwrap_err();
    let made = base.join("above/dir").exists();
    // a --dir whose own path passes no config, through a symlink to below one
    fs::create_dir_all(base.join("above/deep")).unwrap();
    std::os::unix::fs::symlink(base.join("above/deep"), base.join("linked")).unwrap();
    let linked = work_dir(&root, Some(base.join("linked/dir")), &[]).unwrap_err();
    let (inside, _held) = take(&root, &base.join("inside")).unwrap();
    fs::create_dir_all(inside.join("src")).unwrap();
    fs::write(inside.join("src/keep"), "x").unwrap();
    config(&inside, "config");
    let in_dir = clone(&root, &inside, &"0".repeat(40), &[])
        .map(|_| ())
        .unwrap_err();
    let kept = inside.join("src/keep").is_file();
    // above the checkout as well as the clone's directory
    config(&base.join("shared"), "config.toml");
    let shared = refuse_clone_configs(&base.join("shared/checkout"), &base.join("shared/dir"), &[]);
    // cargo's home, named by CARGO_HOME, through a symlink, or by HOME,
    // an empty CARGO_HOME as cargo reads it
    let home = base.join("home");
    config(&home, "config.toml");
    std::os::unix::fs::symlink(home.join(".cargo"), base.join("linked_home")).unwrap();
    let homes = [
        env(&[("CARGO_HOME", &home.join(".cargo"))]),
        env(&[("CARGO_HOME", &base.join("linked_home"))]),
        env(&[("HOME", &home)]),
        env(&[("CARGO_HOME", Path::new("")), ("HOME", &home)]),
    ]
    .map(|env| work_dir(&root, Some(home.join("dir")), &env).is_ok());
    let elsewhere = work_dir(
        &root,
        Some(home.join("dir")),
        &env(&[("CARGO_HOME", &base.join("other")), ("HOME", &home)]),
    )
    .unwrap_err();
    fs::remove_dir_all(&base).unwrap();
    for (refused, config) in [
        (above, "above/.cargo/config.toml"),
        (linked, "above/.cargo/config.toml"),
        (in_dir, "inside/.cargo/config"),
        (elsewhere, "home/.cargo/config.toml"),
    ] {
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        let message = refused.to_string();
        assert!(
            message.contains(&format!("{config})"))
                && message.contains(
                    "the clone's build would read a cargo config the checkout's wouldn't"
                ),
            "{message}"
        );
    }
    assert!(!made);
    assert!(kept);
    assert!(shared.is_ok());
    assert_eq!(homes, [true; 4]);
}

/// With no `--dir`, the directory is the cache's, from `XDG_CACHE_HOME`
/// or `HOME`, each taken only when absolute: a relative one would put
/// the clone wherever the check runs.
#[test]
fn the_default_dir_takes_only_an_absolute_cache() {
    let root = crate::root();
    let env = |vars: &[(&str, &str)]| -> Vec<(OsString, OsString)> {
        vars.iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    };
    let default = |vars: &[(&str, &str)]| work_dir(&root, None, &env(vars));
    assert_eq!(
        default(&[("XDG_CACHE_HOME", "/cache"), ("HOME", "/home/someone")]).unwrap(),
        Path::new("/cache/gro/reproducible")
    );
    assert_eq!(
        default(&[("XDG_CACHE_HOME", "cache"), ("HOME", "/home/someone")]).unwrap(),
        Path::new("/home/someone/.cache/gro/reproducible")
    );
    for vars in [
        &[("XDG_CACHE_HOME", "cache"), ("HOME", "home")][..],
        &[("HOME", "")],
        &[],
    ] {
        let refused = default(vars).unwrap_err();
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        assert!(
            refused.to_string().contains("set to an absolute path"),
            "{refused}"
        );
    }
}

/// Once the directory exists, its real path is read whole, through a
/// symlink into the checkout.
#[test]
fn the_taken_directory_is_read_again_through_its_symlinks() {
    let root = crate::root();
    let dir = std::env::temp_dir().join(format!("xtask_reproducible_real_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(root.join("crates"), dir.join("link")).unwrap();
    let through = real_dir(&root, &dir.join("link"));
    let beside = real_dir(&root, &dir);
    let dir_real = dir.canonicalize().unwrap();
    fs::remove_dir_all(&dir).unwrap();
    let refused = through.unwrap_err();
    assert!(
        refused.to_string().contains("must not hold one another"),
        "{refused}"
    );
    assert_eq!(beside.unwrap(), dir_real);
}

/// With [`BUILD_ENV`], cargo runs neither kind of rustc wrapper nor the
/// compiler a config file names, though the config sets each in the
/// forms a line scan misses (an inline table, a quoted key); without it,
/// it runs them. Each is a script that fails, so running any fails the
/// build. The crate has no dependency, so nothing is fetched. The script
/// is committed, not written by the test, since a file just written
/// can't run while another thread's fork holds it open for writing
/// (`ETXTBSY`), which would fail the build without running it.
#[test]
fn the_build_env_turns_off_what_a_cargo_config_sets() {
    let dir = std::env::temp_dir().join(format!(
        "xtask_reproducible_build_env_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join(".cargo")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reproducible/refuse.sh");
    let script = script.display();
    fs::write(
        dir.join(".cargo/config.toml"),
        format!(
            "build = {{ rustc-wrapper = \"{script}\", 'rustc-workspace-wrapper' = \"{script}\", \
                 \"rustc\" = \"{script}\" }}\n"
        ),
    )
    .unwrap();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let build = |env: &[(&str, &str)]| {
        Command::new(&cargo)
            .args(["build", "--offline", "--quiet"])
            .current_dir(&dir)
            .env_remove("RUSTC")
            .env_remove("RUSTC_WRAPPER")
            .env_remove("RUSTC_WORKSPACE_WRAPPER")
            .envs(env.iter().copied())
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .env("REFUSE_SH_RAN", dir.join("ran"))
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let configured = build(&[]);
    let ran = dir.join("ran").exists();
    fs::remove_file(dir.join("ran")).ok();
    let turned_off = build(&BUILD_ENV);
    let ran_turned_off = dir.join("ran").exists();
    fs::remove_dir_all(&dir).unwrap();
    assert!(!configured && ran, "the config's wrapper and compiler ran");
    assert!(turned_off && !ran_turned_off);
}

#[test]
fn the_clone_s_build_takes_the_build_env() {
    let src = Path::new("/nonexistent/src");
    let command = clone_build(src);
    let envs: Vec<(String, Option<String>)> = command
        .get_envs()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect();
    for (key, value) in BUILD_ENV {
        assert!(
            envs.contains(&(key.to_owned(), Some(value.to_owned()))),
            "{key} in {envs:?}"
        );
    }
    assert!(envs.contains(&(
        "CARGO_TARGET_DIR".to_owned(),
        Some("/nonexistent/src/target".to_owned())
    )));
}

/// A rustc wrapper in the check's own environment is refused before
/// anything is built or written, the `--dir` (one that climbs, refused
/// next) never read; an empty one, which turns a wrapper off, isn't.
/// The caller's and one a cargo config's `[env]` sets look alike there.
#[test]
fn a_rustc_wrapper_in_the_environment_is_refused_first() {
    let root = crate::root();
    let dir = std::env::temp_dir().join("xtask_reproducible_missing/../wrapped");
    let check = |vars: &[(&str, &str)]| {
        let env: Vec<(OsString, OsString)> = vars
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        check_reproducible(&root, Some(dir.clone()), &env).unwrap_err()
    };
    for (vars, named) in [
        (
            &[
                ("RUSTC_WRAPPER", "sccache"),
                ("RUSTC_WORKSPACE_WRAPPER", ""),
            ][..],
            "rustc wrapper (RUSTC_WRAPPER)",
        ),
        (
            &[("RUSTC_WORKSPACE_WRAPPER", "/bin/false")],
            "rustc wrapper (RUSTC_WORKSPACE_WRAPPER)",
        ),
        (
            &[
                ("RUSTC_WRAPPER", "sccache"),
                ("RUSTC_WORKSPACE_WRAPPER", "sccache"),
            ],
            "rustc wrapper (RUSTC_WRAPPER and RUSTC_WORKSPACE_WRAPPER)",
        ),
    ] {
        let refused = check(vars);
        assert_eq!(refused.exit_code(), crate::EXIT_INPUT);
        let message = refused.to_string();
        assert!(
            message.contains(named)
                && message.contains("a cargo config's [env], where `force = true`")
                && message.contains("unset it, or remove the config's entry"),
            "{message}"
        );
    }
    let empty = check(&[("RUSTC_WRAPPER", ""), ("RUSTC_WORKSPACE_WRAPPER", "")]);
    assert!(!empty.to_string().contains("rustc wrapper"), "{empty}");
}

/// A `--dir` that doesn't exist yet, reached through a symlink into the
/// checkout, is refused: the nesting is read from the real path of the
/// part that exists.
#[test]
fn a_symlink_into_the_checkout_is_seen_through() {
    let root = crate::root();
    let dir = std::env::temp_dir().join(format!("xtask_reproducible_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&root, dir.join("link")).unwrap();
    let through = work_dir(&root, Some(dir.join("link/target/not_yet")), &[]);
    let beside = work_dir(&root, Some(dir.join("not_yet/either")), &[]);
    fs::remove_dir_all(&dir).unwrap();
    let refused = through.unwrap_err();
    assert!(
        refused.to_string().contains("must not hold one another"),
        "{refused}"
    );
    assert_eq!(beside.unwrap(), dir.join("not_yet/either"));
}

/// The variables the parent of [`clone_in_a_child`] sets, each naming
/// nothing, so a git command inheriting one works elsewhere or fails.
const CLONE_OVERRIDES: [&str; 4] = [
    "GIT_DIR",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_INDEX_FILE",
];

/// The variable naming the scratch directory [`clone_in_a_child`] works
/// in, set only by its parent.
const CLONE_CHILD_DIR: &str = "XTASK_REPRODUCIBLE_CLONE_CHILD";

/// The clone's git commands inherit no `GIT_*` variable: run in a child
/// of this test binary with `GIT_DIR` and its kin naming nothing, the
/// clone is a checkout of its own at `src`, and git writes no trace.
#[test]
fn the_clone_s_git_ignores_the_variables_that_redirect_it() {
    let scratch =
        std::env::temp_dir().join(format!("xtask_reproducible_git_env_{}", std::process::id()));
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
            "reproducible::tests::clone_in_a_child",
            "--include-ignored",
            "--nocapture",
        ])
        .env(CLONE_CHILD_DIR, &scratch);
    for name in CLONE_OVERRIDES {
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
    let (traced, redirected) = (
        scratch.join("trace").exists(),
        scratch.join("nothing").exists(),
    );
    fs::remove_dir_all(&scratch).unwrap();
    assert!(output.status.success(), "{printed}");
    assert!(printed.contains("1 passed"), "{printed}");
    assert_eq!((traced, redirected), (false, false));
}

/// [`the_clone_s_git_ignores_the_variables_that_redirect_it`]'s child.
#[test]
#[ignore = "run by the_clone_s_git_ignores_the_variables_that_redirect_it in a child"]
fn clone_in_a_child() {
    let Some(scratch) = std::env::var_os(CLONE_CHILD_DIR).map(PathBuf::from) else {
        return;
    };
    for name in CLONE_OVERRIDES {
        assert!(std::env::var_os(name).is_some(), "{name}");
    }
    let origin = scratch.join("origin");
    let sha = GitState::read(&origin, &origin.join("history"))
        .unwrap()
        .sha;
    let (dir, _held) = take(&origin, &scratch.join("dir")).unwrap();
    let src = clone(&origin, &dir, &sha, &[]).unwrap();
    assert!(src.join(".git").is_dir());
    assert_eq!(
        fs::read_to_string(src.join("file.txt")).unwrap(),
        "committed\n"
    );
    assert_eq!(GitState::read(&src, &src.join("history")).unwrap().sha, sha);
}
