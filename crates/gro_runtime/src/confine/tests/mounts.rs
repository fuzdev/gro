//! Tests for the run's mounts that hold without making one: the layout a few
//! boxes' rules give, whole, and each failure's text. The properties
//! (`properties.rs`) hold the layout of every instance to the box's list, and
//! `gro_cli`'s `tests/run_box/` the mounts themselves, from inside a run's box.

use std::io::Error;
use std::path::{Path, PathBuf};

use crate::confine::mounts::{MountError, layout};
use crate::confine::plan::{DirFlag, RuleSource};
use crate::confine::rules::Rights;
use crate::confine::tool_dirs::ToolDir;
use crate::error_chain::with_causes;

/// A rule that writes, as [`layout`] takes it.
fn writing(path: &str, source: RuleSource) -> (&Path, RuleSource, Rights) {
    (Path::new(path), source, Rights::READ | Rights::WRITE)
}

/// The layout of `rules` at `/p`, a line each: `rw` or `ro`, the path, and
/// the path of the mount that holds it.
fn laid_out(left_out: &[&str], rules: &[(&Path, RuleSource, Rights)]) -> Vec<String> {
    let left_out: Vec<PathBuf> = left_out.iter().map(PathBuf::from).collect();
    let mounts = layout(Path::new("/p"), &left_out, rules.iter().copied());
    mounts
        .iter()
        .map(|mount| {
            format!(
                "{} {} in {}",
                if mount.writes { "rw" } else { "ro" },
                mount.path.display(),
                mount
                    .within
                    .map_or_else(|| "/".into(), |at| mounts[at].path.display().to_string())
            )
        })
        .collect()
}

/// A run that writes the root's entries gets one writable clone of the root,
/// each entry it leaves out read-only over it, and a clone of its own for
/// each other path it writes only where a read-only one holds it.
#[test]
fn a_run_writing_its_root_gets_one_clone_and_its_left_out_entries() {
    assert_eq!(
        laid_out(
            &[
                "/p/.env",
                "/p/.git",
                "/p/.svelte-kit",
                "/p/gro.policy.json",
                "/p/node_modules"
            ],
            &[
                (Path::new("/p"), RuleSource::Project, Rights::READ),
                // a rule writes it whole, so the root's clone does
                writing("/p/.svelte-kit", RuleSource::ToolDir(ToolDir::SvelteKit)),
                writing(
                    "/p/node_modules/.vite-temp",
                    RuleSource::ToolDir(ToolDir::ViteTemp)
                ),
                writing("/p/src", RuleSource::Entry),
                writing("/p/package.json", RuleSource::Entry),
                writing("/p/src/out", RuleSource::RunWrite(0)),
                writing("/o/x", RuleSource::Flag(DirFlag::Write)),
                writing("/dev/null", RuleSource::Device),
                writing("/tmp/run/.", RuleSource::PrivateTemp),
            ]
        ),
        [
            "rw /p in /",
            "ro /p/.env in /p",
            "ro /p/.git in /p",
            "ro /p/gro.policy.json in /p",
            "ro /p/node_modules in /p",
            "rw /o/x in /",
            "rw /tmp/run in /",
            "rw /p/node_modules/.vite-temp in /p/node_modules",
        ]
    );
}

/// A run that writes no entry of its root gets no clone of it: each path a
/// rule writes is mounted over the read-only `/`, the outermost first
/// whatever the rules' order, one beneath another only once, and a rule
/// that only reads makes none.
#[test]
fn a_run_writing_no_entry_mounts_the_paths_its_rules_write() {
    assert_eq!(
        laid_out(
            &[],
            &[
                (Path::new("/p"), RuleSource::Project, Rights::READ),
                writing("/o/a/b", RuleSource::RunWrite(0)),
                writing("/o/a", RuleSource::Flag(DirFlag::Write)),
                // no directory holds one its name only begins
                writing("/o/ab", RuleSource::Flag(DirFlag::Write)),
                writing("/o/a", RuleSource::RunWrite(1)),
            ]
        ),
        ["rw /o/a in /", "rw /o/ab in /"]
    );
    assert_eq!(
        laid_out(&[], &[writing("/dev/null", RuleSource::Device)]),
        [""; 0]
    );
}

/// Each failure as the binary prints it, naming the path, the call, and the
/// kernel's error once.
#[test]
fn a_failed_mount_names_its_path_and_call() {
    let path = || PathBuf::from("/p/data");
    let os = Error::from_raw_os_error;
    for (error, expected) in [
        (
            MountError::Private(os(libc::EPERM)),
            "the kernel box can't set the run's mounts private from / down (mount_setattr): \
             Operation not permitted (os error 1)",
        ),
        (
            MountError::Clone {
                path: path(),
                source: os(libc::EPERM),
            },
            "the kernel box can't clone the mounts at /p/data for the run (open_tree): Operation \
             not permitted (os error 1)",
        ),
        (
            MountError::Open {
                path: path(),
                source: os(libc::ELOOP),
            },
            "the kernel box can't open /p/data to mount it for the run: Too many levels of \
             symbolic links (os error 40)",
        ),
        (
            MountError::Changed { path: path() },
            "/p/data was replaced while the kernel box made the run's mounts, so it isn't what \
             the box opened there: run again",
        ),
        (
            MountError::ReadOnly {
                path: path(),
                source: os(libc::EBUSY),
            },
            "the kernel box can't set its mount of /p/data read-only (mount_setattr): Device or \
             resource busy (os error 16)",
        ),
        (
            MountError::Root(os(libc::EPERM)),
            "the kernel box can't set the run's mounts read-only from / down (mount_setattr): \
             Operation not permitted (os error 1)",
        ),
        (
            MountError::Move {
                path: path(),
                source: os(libc::EINVAL),
            },
            "the kernel box can't mount its clone over /p/data (move_mount): Invalid argument \
             (os error 22)",
        ),
        (
            MountError::WorkingDir(os(libc::ENOENT)),
            "the kernel box can't enter the working directory again on the run's mounts: No \
             such file or directory (os error 2)",
        ),
    ] {
        assert_eq!(with_causes(&error), expected);
    }
}
