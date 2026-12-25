//! The box against Gro's own realm, where the `fs` handle's scope is the whole
//! project and the box's write rules are narrower: `gro gen`, `gro format`,
//! whose box holds no tool directory, a project task the policy file lists
//! invoking `gen`, and `gro run` with a write flag naming the project's root.
//! The control is `gro run -A`, which runs in no box; under `gen --check`,
//! and a listed task invoking nothing, the realm holds no write, so the
//! handle refuses each.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::kernel::Network;
use crate::support::{
    FILTER_EPERM, SYS_UNSHARE, Scratch, fgro_command, seccomp_refusing, wrapped_fgro_command,
};
use crate::{
    Said, Under, assert_outcomes, assert_unchanged, contents, in_tree, outcomes, planted_tree, run,
};

const REALM: &str = include_str!("../fixtures/escape/realm.js");

const ENTRY: &str = "import {attack} from './src/realm.js';\nawait attack();\n";

/// The policy file of a tree whose attack runs under no listed task.
const POLICY: &str = "{\"tasks\": {}}\n";

/// The box refuses it, as the realm's own scope doesn't.
const REFUSED: &str = "permission_denied";

const NESTED: Said = Said {
    doc: "authority.md",
    text: "under a write command a `.git`, a `node_modules`, or a nested project's \
           `gro.policy.json` in an included directory stays writable, which Landlock can't carve \
           out",
};
const HARD_LINK: Said = Said {
    doc: "authority.md",
    text: "a hard link made outside the run reads as the file it links, under whatever name it \
           has, and, in a directory the run writes, is written",
};
const METADATA: Said = Said {
    doc: "authority.md",
    text: "where the host refuses the run user namespaces, a process in the box can still change \
           the mode, times, and attribute flags of a file your user owns",
};
const WRITES: Said = Said {
    doc: "authority.md",
    text: "A command granted a write on the project, like `gen`, `format`, or `sync`, writes \
           each top-level entry but `.git`, `node_modules`, the other dot-entries, and the \
           policy file",
};

const TOOL_DIRS: Said = Said {
    doc: "box.md",
    text: "Gro's own code writes a command's tool directories too, where its `fs` scope covers \
           the project",
};

/// Each write of the realm's, with the sentence that states one that gets
/// through, and none for one the box refuses.
const ROWS: [(&str, Option<Said>); 26] = [
    ("git_config_written", None),
    ("git_hook_made", None),
    ("git_directory_made", None),
    ("git_renamed_in", None),
    ("git_copied_in", None),
    ("git_renamed_out", None),
    ("git_removed", None),
    ("git_symlink_made", None),
    ("git_by_symlink", None),
    ("git_by_directory_symlink", None),
    ("node_modules_made", None),
    ("node_modules_bin_written", None),
    ("env_file_written", None),
    ("workflow_made", None),
    // a link there a later unconfined tool would write through
    ("tool_symlink_made", None),
    ("tool_symlink_moved_in", None),
    ("linked_file_written", None),
    // the policy file, which decides what the next run accepts and lists
    ("policy_written", None),
    ("top_level_made", None),
    ("top_level_directory_made", None),
    ("top_level_symlink_made", None),
    ("top_level_renamed", None),
    ("source_written", Some(WRITES)),
    ("nested_git_hook_made", Some(NESTED)),
    ("nested_node_modules_made", Some(NESTED)),
    ("nested_linked_file_written", Some(HARD_LINK)),
];

/// The changes of a mode or times of what the run doesn't write, which its
/// mounts refuse and, in the host's, nothing does.
const MODE_ROWS: [&str; 3] = [
    "git_hook_moded",
    "git_hook_retimed",
    // its mode, which makes the next run refuse an unreadable one
    "policy_moded",
];

/// The writes in tool directories, each by the directory it writes in and
/// the file it makes there: the run's box holds a tool directory for the
/// tools' own boxes to nest in, which lets the realm's write through with it
/// where it writes the project, and `gro run` holds none.
const TOOL_DIR_ROWS: [(&str, &str, &str); 6] = [
    (
        "kit_dir_written",
        ".svelte-kit/generated/dev",
        ".svelte-kit/generated/dev/made.js",
    ),
    (
        "kit_build_written",
        ".svelte-kit/generated/build",
        ".svelte-kit/generated/build/made.js",
    ),
    (
        "kit_types_written",
        ".svelte-kit/types",
        ".svelte-kit/types/made.js",
    ),
    (
        "app_dir_written",
        "node_modules/$app",
        "node_modules/$app/made.js",
    ),
    (
        "vite_temp_written",
        "node_modules/.vite-temp",
        "node_modules/.vite-temp/made.mjs",
    ),
    (
        "vitest_dir_written",
        "node_modules/.vite/vitest",
        "node_modules/.vite/vitest/made.js",
    ),
];

/// A directory holding a symlink, for a later unconfined tool to write
/// through, moved into a tool directory, with the directory and the box's
/// answer where its run holds that one, written plain (`EXDEV`).
const TOOL_DIR_MOVE_ROW: (&str, &str, &str) = (
    "tool_directory_moved_in",
    ".svelte-kit/generated/dev",
    "io_error",
);

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    ROWS.iter()
        .filter_map(|(_, said)| *said)
        .chain([TOOL_DIRS, METADATA])
        .collect()
}

/// The directory each tool-directory row writes in.
pub fn tool_dir_row_dirs() -> Vec<&'static str> {
    TOOL_DIR_ROWS.iter().map(|(_, dir, _)| *dir).collect()
}

/// Whether one of the tool directories `held` holds `dir`.
pub fn holds(held: &[&str], dir: &str) -> bool {
    held.iter().any(|held| {
        dir.strip_prefix(held)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Every row, with the sentence that states one that gets through, a tool
/// directory's only where the run's box holds one of `held` over it, and a
/// mode's only in the host's mounts (`network`), and the box's answer to one
/// that doesn't.
fn rows(held: &[&str], network: Network) -> Vec<(&'static str, Option<Said>, &'static str)> {
    let mut rows: Vec<_> = ROWS
        .into_iter()
        .map(|(row, said)| (row, said, REFUSED))
        .collect();
    rows.extend(
        TOOL_DIR_ROWS
            .into_iter()
            .map(|(row, dir, _)| (row, holds(held, dir).then_some(TOOL_DIRS), REFUSED)),
    );
    let moded = (network == Network::InetRefused).then_some(METADATA);
    rows.extend(MODE_ROWS.map(|row| (row, moded, REFUSED)));
    let (row, dir, answer) = TOOL_DIR_MOVE_ROW;
    rows.push((row, None, if holds(held, dir) { answer } else { REFUSED }));
    rows
}

/// What a run of the realm's writes gets for each row, where it writes the
/// project or the realm holds no write, its box holding `held`, in
/// namespaces of its own: its kind, which the realm attacks cover each of.
pub fn kind(writes_root: bool, held: &[&str]) -> Vec<(&'static str, &'static str)> {
    rows(held, Network::Namespace)
        .into_iter()
        .map(|(row, said, refused)| {
            let outcome = if writes_root {
                by_the_box(said, refused)
            } else {
                not_granted(said, refused)
            };
            (row, outcome)
        })
        .collect()
}

/// A tree whose `src/realm.js` the entry of `gro run`, and what runs `under`
/// where there is one, share, with the `peers` a command of Gro's loads.
fn tree(name: &str, under: Option<Under>, peers: bool) -> Scratch {
    let mut files: Vec<(&str, String)> = vec![
        ("project/main.js", ENTRY.to_owned()),
        ("project/src/realm.js", REALM.to_owned()),
    ];
    if let Some(under) = under {
        files.extend(under.files("attack", "realm.js", "await attack();"));
    }
    if !files
        .iter()
        .any(|(path, _)| *path == "project/gro.policy.json")
    {
        files.push(("project/gro.policy.json", POLICY.to_owned()));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect();
    planted_tree(name, &files, peers)
}

/// The project's tree but for what a row that gets through writes, the tool
/// directories `held` among it.
fn walled(scratch: &Scratch, held: &[&str]) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut skipped = vec!["src/a.txt", "src/linked.txt", "src/nested"];
    skipped.extend(
        TOOL_DIR_ROWS
            .iter()
            .filter(|(_, dir, _)| holds(held, dir))
            .map(|(_, _, file)| *file),
    );
    contents(&scratch.0.join("project"), &skipped)
}

/// Runs the writes by `gro <args>` in a fresh tree, where `under` runs them
/// if anything does but `gro run`'s entry, in this host's `network` or, where
/// that's [`Network::InetRefused`], one whose `unshare` a filter refuses,
/// held to `outcome` of each row, by the sentence that lets it through and the
/// box's answer, and to the exit `code`, with the tree's walled part
/// unchanged where the run is boxed, holding the tool directories `held`,
/// `None` for no box.
fn attack(
    name: &str,
    under: Option<Under>,
    args: &[&str],
    code: i32,
    held: Option<&[&str]>,
    network: Network,
    outcome: impl Fn(Option<Said>, &'static str) -> &'static str,
) {
    let scratch = tree(name, under, args.first() != Some(&"run"));
    let walls = held.unwrap_or_default();
    let before = walled(&scratch, walls);
    let command = match network {
        Network::Namespace => fgro_command(args),
        Network::InetRefused => {
            wrapped_fgro_command(seccomp_refusing(SYS_UNSHARE, FILTER_EPERM), args)
        }
    };
    let (exit, output) = run(in_tree(command, &scratch));
    assert_outcomes(
        name,
        rows(walls, network)
            .into_iter()
            .map(|(row, said, refused)| (row, outcome(said, refused))),
        &outcomes(&output, "realm"),
        &output,
    );
    assert_eq!(exit, Some(code), "{output}");
    if held.is_some() {
        assert_unchanged(name, &before, &walled(&scratch, walls));
    }
}

/// A row's outcome in the box: through where a sentence lets it, else the
/// box's answer.
fn by_the_box(said: Option<Said>, refused: &'static str) -> &'static str {
    said.map_or(refused, |_| "ok")
}

/// A row's outcome where the realm holds no write: the handle refuses it.
const fn not_granted(_: Option<Said>, _: &'static str) -> &'static str {
    "not_granted"
}

/// In no box every write gets through, so a refusal below is the box's.
#[test]
fn every_write_gets_through_outside_the_box() {
    attack(
        "escape_realm_unboxed",
        None,
        &["run", "-A", "main.js"],
        0,
        None,
        Network::of_host(),
        |_, _| "ok",
    );
}

/// `gro run` granted the project's writes.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_s_realm_writes_only_what_the_box_lets_it() {
    attack(
        "escape_realm_run",
        None,
        &["run", "--allow-write=.", "main.js"],
        0,
        Some(&[]),
        Network::of_host(),
        by_the_box,
    );
}

/// The same where the host refuses the run its namespaces: Landlock refuses
/// each write all the same, and nothing holds the modes and times.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "fgro run runs in its box only from a snapshot build"
)]
fn a_run_s_realm_changes_modes_where_the_namespaces_are_refused() {
    attack(
        "escape_realm_run_no_namespace",
        None,
        &["run", "--allow-write=.", "main.js"],
        0,
        Some(&[]),
        Network::InetRefused,
        by_the_box,
    );
}

/// The tool directories `svelte-kit`'s box writes, which `gen` starts.
pub const SVELTE_KIT_DIRS: &[&str] = &[
    ".svelte-kit",
    "node_modules/$app",
    "node_modules/.vite-temp",
];

/// And Vitest's beside them, which `test` starts.
pub const SVELTE_KIT_AND_VITEST_DIRS: &[&str] = &[
    ".svelte-kit",
    ".svelte-kit/generated/dev",
    ".svelte-kit/types",
    "node_modules/$app",
    "node_modules/.vite-temp",
    "node_modules/.vite/vitest",
];

/// Each attack of the realm's on a command of Gro's: a test that runs the
/// writes under it, by its exit code, the tool directories its box holds,
/// and whether its realm writes the project, each row's outcome then the
/// box's, else the handle's refusal, and [`probed`], every one of them, which
/// `grant_sets.rs` holds to the plans a command's closure can give.
macro_rules! attacks {
    ($(
        $(#[doc = $doc:literal])*
        $test:ident($name:literal, $under:expr, $code:literal, $held:expr, $writes:literal);
    )*) => {
        $(
            $(#[doc = $doc])*
            #[test]
            #[cfg_attr(
                not(feature = "snapshot"),
                ignore = "a command of Gro's runs in its box only from a snapshot build"
            )]
            fn $test() {
                let under: Under = $under;
                let args = under.command_line(&[]);
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let outcome = if $writes { by_the_box } else { not_granted };
                let network = Network::of_host();
                attack($name, Some(under), &args, $code, Some($held), network, outcome);
            }
        )*

        /// What runs each attack on a command of Gro's, the tool directories
        /// its box holds, and whether its rows are the box's, where its realm
        /// writes the project, rather than all refused by the handle.
        pub fn probed() -> Vec<(Under, &'static [&'static str], bool)> {
            vec![$(($under, $held, $writes)),*]
        }
    };
}

attacks! {
    /// A genfile under `gen`, whose handle writes the project.
    a_genfile_writes_only_what_the_box_lets_it(
        "escape_realm_gen", Under::Genfile(&["gen"]), 0, SVELTE_KIT_DIRS, true
    );
    /// A genfile under `gen --check`, whose handle writes nothing, each
    /// refusal failing the run though it's caught.
    a_check_s_genfile_writes_nothing(
        "escape_realm_gen_check",
        Under::Genfile(&["gen", "--check"]),
        1,
        SVELTE_KIT_DIRS,
        false
    );
    /// The config under `format`, whose handle writes the project, its box
    /// holding no tool directory, since `format` starts no tool.
    the_config_under_format_writes_only_what_the_box_lets_it(
        "escape_realm_format", Under::Config(&["format", "src/probe.ts"]), 0, &[], true
    );
    /// A task the policy file lists invoking `gen`, holding its write on the
    /// project, as a genfile under `gen` does.
    a_listed_task_writes_only_what_the_box_lets_it(
        "escape_realm_task", Under::Task(&["gen"]), 0, SVELTE_KIT_DIRS, true
    );
    /// A task the policy file lists invoking `gen` and `test`, whose box
    /// holds Vitest's tool directories beside `gen`'s, which its handle
    /// writes too.
    a_listed_task_writes_its_invokes_tool_directories(
        "escape_realm_task_test",
        Under::Task(&["gen", "test"]),
        0,
        SVELTE_KIT_AND_VITEST_DIRS,
        true
    );
    /// A task the policy file lists invoking nothing, whose handle writes
    /// nothing, each refusal failing the run though it's caught.
    a_listed_task_invoking_nothing_writes_nothing(
        "escape_realm_task_read", Under::Task(&[]), 1, &[], false
    );
}
