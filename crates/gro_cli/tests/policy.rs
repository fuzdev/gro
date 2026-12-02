//! End-to-end tests of `gro policy`: the listing a project's tree prints,
//! that it writes nothing and starts no runtime, and its refusals, each with
//! its exit code. It runs in no box and needs no snapshot, so every build
//! runs these.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Output;

use gro_runtime::BINARY_NAME;
use support::{Scratch, fgro_command, spawn};

/// `gro policy` with `args` after it, run in `dir`.
fn policy(dir: &Path, args: &[&str]) -> Output {
    let mut all = vec!["policy"];
    all.extend_from_slice(args);
    let mut command = fgro_command(&all);
    command.current_dir(dir);
    spawn(command, b"")
}

/// The exit code, stdout, and stderr of `output`.
fn parts(output: &Output) -> (i32, String, String) {
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout.clone()).unwrap(),
        String::from_utf8(output.stderr.clone()).unwrap(),
    )
}

/// What `gro policy` says it can't see, its last line.
const SIGNAL: &str = "a review signal: it lists what each package's own files import by name, \
                      and doesn't list what a package is handed, by a call or another's \
                      re-export, what a computed import() or a patched intrinsic reaches, or a \
                      file changed after it ran";

/// Every path beneath `dir`, with each one's modification time, in order.
fn tree(dir: &Path) -> Vec<(String, Option<std::time::SystemTime>)> {
    let mut paths = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(path) = stack.pop() {
        let metadata = std::fs::symlink_metadata(&path).unwrap();
        paths.push((path.display().to_string(), metadata.modified().ok()));
        if metadata.is_dir() {
            for entry in std::fs::read_dir(&path).unwrap() {
                stack.push(entry.unwrap().path());
            }
        }
    }
    paths.sort();
    paths
}

/// A project's packages print against its policy file, exit 0, and the run
/// writes nothing in the tree.
#[test]
fn a_project_s_packages_list_against_its_policy_file() {
    let scratch = Scratch::new(
        "policy_listing",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "gro.policy.json",
                r#"{"packages": {"a": {"stdout": true, "exit": true}, "gone": {"args": true}}}"#,
            ),
            ("src/x.ts", "import {fs} from '@fuzdev/gro/fs.ts';"),
            (
                "node_modules/a/index.js",
                "import {stdout} from '@fuzdev/gro/stdout.ts'; import {args} from '@fuzdev/gro/args.ts';",
            ),
            (
                "node_modules/a/node_modules/b/index.js",
                "export {stderr} from '@fuzdev/gro/stderr.ts';",
            ),
            ("node_modules/c/index.ts", "await import(`./${name}.ts`);"),
            (
                "node_modules/c/types.d.ts",
                "import {env} from '@fuzdev/gro/env.ts';",
            ),
            (
                "node_modules/@fuzdev/gro/fs.js",
                "import {spawn} from '@fuzdev/gro/spawn.ts';",
            ),
            ("node_modules/d/broken.js", "import ((("),
        ],
    );
    let root = &scratch.0;
    // one link into a package read where it is, and one to the project's own file
    symlink(
        root.join("node_modules/a/index.js"),
        root.join("node_modules/a/link.js"),
    )
    .unwrap();
    symlink(root.join("src/x.ts"), root.join("node_modules/a/out.ts")).unwrap();
    let before = tree(root);
    let output = policy(root, &[]);
    assert_eq!(
        parts(&output),
        (
            0,
            format!(
                "accepted and named:
  a: stdout
accepted, named by no file read:
  a: exit
  gone: args (not installed)
named, not accepted:
  a: args
named by a copy no entry can accept:
  b at node_modules/a/node_modules/b: stderr
unknown, an import() of a computed name:
  c
read 3 files of 4 packages in node_modules; not read: 1 link it doesn't follow, to nothing \
                 it read, 1 file that doesn't parse as a module
{SIGNAL}
"
            ),
            String::new()
        )
    );
    assert_eq!(tree(root), before, "gro policy wrote in the tree");
}

/// A project with no `node_modules`, and no policy file, lists nothing and
/// says so; one with an empty `node_modules` reads none.
#[test]
fn a_project_with_nothing_installed_lists_nothing() {
    let scratch = Scratch::new("policy_empty", &[("package.json", r#"{"name": "p"}"#)]);
    let nothing = "gro.policy.json accepts no package, and no package's files name a host \
                   module that needs a grant";
    assert_eq!(
        parts(&policy(&scratch.0, &[])),
        (
            0,
            format!(
                "{nothing}\nthe project has no node_modules, so no package's files were read\n\
                 {SIGNAL}\n"
            ),
            String::new()
        )
    );
    std::fs::create_dir(scratch.0.join("node_modules")).unwrap();
    assert_eq!(
        parts(&policy(&scratch.0, &[])),
        (
            0,
            format!("{nothing}\nread 0 files of 0 packages in node_modules\n{SIGNAL}\n"),
            String::new()
        )
    );
}

/// Anything after the word is a usage error, exit 2, before the project is
/// read, and so is a grant flag before it; `--help` prints its help.
#[test]
fn policy_takes_no_flags_or_arguments() {
    // no project here: a refusal is the argument's, not the project's
    let scratch = Scratch::new("policy_usage", &[]);
    for args in [
        &["x"][..],
        &["--x"],
        &["-A"],
        &["--allow-read=."],
        &["accept"],
    ] {
        let (code, stdout, stderr) = parts(&policy(&scratch.0, args));
        assert_eq!((code, stdout.as_str()), (2, ""), "{args:?}");
        assert!(
            stderr.starts_with(&format!(
                "error: invalid arguments to {BINARY_NAME} policy: "
            )),
            "{args:?}: {stderr}"
        );
    }
    let mut command = fgro_command(&["-A", "policy"]);
    command.current_dir(&scratch.0);
    assert_eq!(
        parts(&spawn(command, b"")),
        (
            2,
            String::new(),
            format!(
                "error: -A comes before the command, and `{BINARY_NAME} policy` takes no grant \
                 flags\n"
            )
        )
    );
    let (code, stdout, stderr) = parts(&policy(&scratch.0, &["--help"]));
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(
        stdout.starts_with(&format!("Usage: {BINARY_NAME} policy\n")),
        "{stdout}"
    );
}

/// No project at the working directory, and a policy file the run refuses,
/// exit 2 with the run's text; a project whose own `node_modules` can't be
/// listed exits 1, and a directory beneath it that can't be is counted.
#[test]
fn a_refusal_exits_2_and_an_unread_tree_1() {
    let none = Scratch::new("policy_no_project", &[]);
    assert_eq!(
        parts(&policy(&none.0, &[])),
        (
            2,
            String::new(),
            format!(
                "error: {BINARY_NAME} policy lists the packages of the project at the working \
                 directory, and {} holds no package.json\n",
                none.0.display()
            )
        )
    );
    let marker = Scratch::new(
        "policy_marker",
        &[("package.json", r#"{"type": "module"}"#)],
    );
    assert_eq!(
        parts(&policy(&marker.0, &[])),
        (
            2,
            String::new(),
            format!(
                "error: {BINARY_NAME} policy lists the packages of the project at the working \
                 directory, and {} only marks a module type, as no project's package.json does\n",
                marker.0.join("package.json").display()
            )
        )
    );
    let bad = Scratch::new(
        "policy_bad_file",
        &[
            ("package.json", r#"{"name": "p"}"#),
            ("gro.policy.json", r#"{"packages": {"a": {"env": true}}}"#),
        ],
    );
    assert_eq!(
        parts(&policy(&bad.0, &[])),
        (
            2,
            String::new(),
            format!(
                "error: {}: packages[\"a\"].env can't be accepted for a package yet, only args, \
                 exit, stdout, stderr, and fs can\n",
                bad.0.join("gro.policy.json").display()
            )
        )
    );
    let unlistable = Scratch::new(
        "policy_unlistable",
        &[
            ("package.json", r#"{"name": "p"}"#),
            ("node_modules/a/lib/x.js", ""),
        ],
    );
    let lib = unlistable.0.join("node_modules/a/lib");
    let modules = unlistable.0.join("node_modules");
    set_mode(&lib, 0o000);
    let inner = policy(&unlistable.0, &[]);
    set_mode(&lib, 0o755);
    set_mode(&modules, 0o000);
    let top = policy(&unlistable.0, &[]);
    set_mode(&modules, 0o755);
    // root lists any directory, so the failure is only seen unprivileged
    if std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .any(|line| line.starts_with("Uid:") && line.split_whitespace().nth(2) == Some("0"))
    {
        return;
    }
    let (code, stdout, stderr) = parts(&inner);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(
        stdout.contains(
            "\nread 0 files of 1 package in node_modules; not read: 1 directory that can't be \
             listed\n"
        ),
        "{stdout}"
    );
    let (code, stdout, stderr) = parts(&top);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert!(
        stderr.starts_with(&format!(
            "error: {BINARY_NAME} policy can't list {}: ",
            modules.display()
        )),
        "{stderr}"
    );
}

/// Sets `path`'s mode, whatever the umask.
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}
