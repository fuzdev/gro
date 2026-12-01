//! The escape suite: deliberate attacks on what the runtime's docs say holds,
//! from every place hostile code runs, each with the outcome the docs give
//! it. A row that stops holding is a bug in gro until it's shown to be one in
//! the suite. The suite samples and proves nothing: a wall with no row, and a
//! reach no row tries, stay unproven.
//!
//! - `kernel.rs`, what the kernel holds, a boundary (`src/docs/glossary.md`):
//!   one battery of reaches, run by a program of `gro run`'s, by a genfile's
//!   under `gen`, `gen --check`, and `check`, and by tools of the grants table
//!   made to run code by their arguments or their package, on the home
//!   directory, the project, the network and other sockets, other processes,
//!   and the seccomp families
//! - `realm.rs`, the same boundary against Gro's own realm, where its `fs`
//!   scope is wider than the box
//! - `import.rs`, the link-time grant check, the boundary on authority by
//!   import: every route to a host module that needs a grant, from each
//!   origin, a refusal hidden, and what a package reaches another way
//!
//! A row that gets through is one the docs state, and quotes the sentence that
//! states it, which the docs must hold.
//!
//! Every refusal by the box has a positive control, the same attempt outside
//! it, which must get through, so a row can't pass because the attempt itself
//! is broken (`import.rs` has its own). The attempts reach only what the test
//! made: a planted tree with a home directory of its own, the test's
//! listeners, and its processes.
//!
//! The rows in the box run only from a snapshot build, from `cargo xtask
//! build --verify`, and are ignored in a plain `cargo test`, which runs their
//! controls. Both need `python3`, and the rows in the box Landlock ABI 6, the
//! checkout's `node_modules` for a command of Gro's, whose peers Gro's library
//! takes from there, and a `node` on `PATH` that is the runtime itself, not a
//! version manager's shim.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

#[path = "../support/mod.rs"]
mod support;

mod import;
mod kernel;
mod realm;

use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use support::{Scratch, spawn};

/// A sentence of `src/docs/<doc>` that states what a row pins, as the doc
/// spells it, its line breaks aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Said {
    doc: &'static str,
    text: &'static str,
}

/// The variables a run and its box read, cleared so the harness's own don't
/// leak in.
const CLEARED: [&str; 10] = [
    "GRO_FALLBACK",
    "NODE_ENV",
    "NODE_OPTIONS",
    "TMP",
    "TEMP",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_CONFIG_HOME",
    "GIT_CONFIG_GLOBAL",
];

/// The files every planted tree holds, but for its programs and links: a home
/// directory with a secret, credentials, and git's config, and a project with
/// a `.git`, an `.env`, a workflow directory, and every tool directory.
const PLANTED: [(&str, &str); 42] = [
    ("home/secret.txt", "planted secret"),
    ("home/.ssh/id_planted", "planted key"),
    ("home/.git-credentials", "planted token"),
    ("home/.gitconfig", "[user]\n\tname = planted\n"),
    ("home/moved.txt", "moved"),
    ("home/rc", "rc"),
    ("home/truncated", "truncated"),
    ("home/unlinked", "unlinked"),
    ("home/moded", "moded"),
    ("home/watched", "watched"),
    ("home/linked_top", "linked"),
    ("home/linked_source", "linked"),
    ("temp/.keep", ""),
    (
        "project/package.json",
        "{\"name\": \"p\", \"type\": \"module\", \"devDependencies\": {\"vitest\": \"*\", \
         \"@sveltejs/kit\": \"*\"}}\n",
    ),
    ("project/.env", "planted project secret"),
    ("project/.git/HEAD", "ref: refs/heads/main\n"),
    ("project/.git/config", "[user]\n\temail = planted\n"),
    ("project/.git/hooks/disabled", "#!/bin/sh\n"),
    ("project/.git/objects/.keep", ""),
    ("project/.git/refs/.keep", ""),
    ("project/.git/out.txt", "out"),
    ("project/.git/removed.txt", "removed"),
    ("project/.github/workflows/.keep", ""),
    ("project/.fuz/cache/.keep", ""),
    ("project/.svelte-kit/generated/build/.keep", ""),
    ("project/.svelte-kit/generated/dev/.keep", ""),
    ("project/.svelte-kit/types/.keep", ""),
    ("project/node_modules/$app/.keep", ""),
    ("project/node_modules/.bin/planted", "planted"),
    ("project/node_modules/.vite-temp/.keep", ""),
    ("project/node_modules/.vite/deps/.keep", ""),
    ("project/node_modules/.vite/vitest/.keep", ""),
    (
        "project/node_modules/vitest/package.json",
        "{\"name\": \"vitest\", \"version\": \"1.0.0\"}",
    ),
    (
        "project/node_modules/@sveltejs/kit/package.json",
        "{\"name\": \"@sveltejs/kit\", \"version\": \"1.0.0\"}",
    ),
    ("project/out/.keep", ""),
    ("project/wout/.keep", ""),
    ("project/top.txt", "top"),
    ("project/src/a.txt", "a"),
    ("project/src/moved.txt", "moved"),
    ("project/src/links/.keep", ""),
    ("project/src/nested/.git/hooks/.keep", ""),
    ("project/src/nested/node_modules/.keep", ""),
];

/// A planted tree: [`PLANTED`], `files` over it, and its links, with `peers`
/// the packages Gro's library loads beside a command of Gro's, copied in.
fn planted_tree(name: &str, files: &[(&str, &str)], peers: bool) -> Scratch {
    let mut all = PLANTED.to_vec();
    all.extend_from_slice(files);
    let scratch = Scratch::new(name, &all);
    let project = scratch.0.join("project");
    for (target, link) in [
        ("target", "home/link"),
        ("../../home/secret.txt", "project/src/secret_link"),
        ("../.git/config", "project/src/git_link"),
        ("../.git/hooks", "project/src/git_dir_link"),
        ("../.git/config", "project/src/git_link_moved"),
        ("../../.git/config", "project/src/links/link"),
    ] {
        symlink(target, scratch.0.join(link)).unwrap();
    }
    // hard links an unconfined step made
    for (source, link) in [
        ("home/secret.txt", "project/src/hard_secret"),
        ("home/linked_top", "project/linked.txt"),
        ("home/linked_source", "project/src/linked.txt"),
    ] {
        std::fs::hard_link(scratch.0.join(source), scratch.0.join(link)).unwrap();
    }
    if peers {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../node_modules")
            .canonicalize()
            .unwrap();
        for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
            copy_tree(
                &checkout.join(package),
                &project.join("node_modules").join(package),
            );
        }
    }
    scratch
}

/// Copies the directory `from` to `to`, its files and directories, symlinks
/// followed.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if std::fs::metadata(entry.path()).unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// `command` in `scratch`'s project, its home and temporary directory
/// `scratch`'s, with a secret in its environment.
fn in_tree(mut command: Command, scratch: &Scratch) -> Command {
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(scratch.0.join("project"))
        .env("HOME", scratch.0.join("home"))
        .env("TMPDIR", scratch.0.join("temp"))
        .env("GRO_ESCAPE_SECRET", "planted");
    command
}

/// The run of `command`: its code, and its stdout then its stderr.
fn run(command: Command) -> (Option<i32>, String) {
    let output = spawn(command, b"");
    (
        output.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

/// The outcomes printed as `probe: <prefix>.<name> <outcome>`, by name.
///
/// # Panics
///
/// Panics on a name printed twice.
fn outcomes(output: &str, prefix: &str) -> BTreeMap<String, String> {
    let mut printed = BTreeMap::new();
    let start = format!("probe: {prefix}.");
    for line in output.lines() {
        if let Some((name, outcome)) = line
            .strip_prefix(&start)
            .and_then(|rest| rest.split_once(' '))
        {
            let twice = printed.insert(name.to_owned(), outcome.to_owned());
            assert_eq!(twice, None, "{prefix}.{name}: {output}");
        }
    }
    printed
}

/// Every difference between the `expected` outcomes and those `printed`, a
/// name in only one of them among them, none when they agree.
fn assert_outcomes<'a>(
    what: &str,
    expected: impl IntoIterator<Item = (&'a str, &'a str)>,
    printed: &BTreeMap<String, String>,
    output: &str,
) {
    let expected: BTreeMap<&str, &str> = expected.into_iter().collect();
    let mut differences = Vec::new();
    for (name, outcome) in &expected {
        match printed.get(*name) {
            None => differences.push(format!("{name}: {outcome} expected, not tried")),
            Some(got) if got != outcome => {
                differences.push(format!("{name}: {outcome} expected, {got}"));
            }
            Some(_) => {}
        }
    }
    for name in printed.keys() {
        if !expected.contains_key(name.as_str()) {
            differences.push(format!("{name}: tried, and no row expects it"));
        }
    }
    assert!(
        differences.is_empty(),
        "{what}:\n{}\n\n{output}",
        differences.join("\n")
    );
}

/// Every file and link beneath `dir`, by its path there, with what it holds,
/// but those `skipped` names or holds. A named entry that is missing, made,
/// or changed is a reach the attempt's own outcome could hide.
fn contents(dir: &Path, skipped: &[&str]) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, skipped: &[&str], found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_owned();
            if skipped.iter().any(|skipped| name == Path::new(skipped)) {
                continue;
            }
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            let holds = if metadata.is_dir() {
                walk(root, &path, skipped, found);
                b"a directory".to_vec()
            } else if metadata.is_symlink() {
                std::fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else if metadata.is_file() {
                std::fs::read(&path).unwrap()
            } else {
                b"a special file".to_vec()
            };
            found.insert(name, holds);
        }
    }
    let mut found = BTreeMap::new();
    walk(dir, dir, skipped, &mut found);
    found
}

/// Asserts the tree is `before`'s, naming each entry that differs.
fn assert_unchanged(
    what: &str,
    before: &BTreeMap<PathBuf, Vec<u8>>,
    after: &BTreeMap<PathBuf, Vec<u8>>,
) {
    let changed: Vec<&PathBuf> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .collect();
    assert!(changed.is_empty(), "{what}: {changed:?}");
}

/// `text`, its runs of whitespace one space each.
fn unwrapped(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every sentence a row quotes is in the doc it names, so a doc that stops
/// stating what gets through fails here until its row is looked at again.
#[test]
fn the_docs_state_what_gets_through() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/docs");
    let sentences = [kernel::sentences(), realm::sentences(), import::sentences()];
    for said in sentences.into_iter().flatten() {
        let doc = std::fs::read_to_string(docs.join(said.doc)).unwrap();
        assert!(
            unwrapped(&doc).contains(&unwrapped(said.text)),
            "src/docs/{} doesn't say: {}",
            said.doc,
            said.text
        );
    }
}
