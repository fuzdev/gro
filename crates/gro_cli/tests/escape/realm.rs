//! The box against Gro's own realm, where the `fs` handle's scope is the whole
//! project and the box's write rules are narrower: `gro gen`, a project task
//! the policy file lists invoking `gen`, and `gro run` with a write flag
//! naming the project's root. The control is `gro run -A`, which runs in no
//! box; under `gen --check`, and a listed task invoking nothing, the realm
//! holds no write, so the handle refuses each.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::support::{Scratch, fgro_command};
use crate::{
    Said, assert_outcomes, assert_unchanged, contents, in_tree, outcomes, planted_tree, run,
};

const REALM: &str = include_str!("../fixtures/escape/realm.js");

const ENTRY: &str = "import {attack} from './src/realm.js';\nawait attack();\n";

const TASK: &str = "import {attack} from './realm.js';
export const task = {summary: 'attacks', run: () => attack()};
";

/// Lists the attacking task invoking `gen`, and one invoking nothing.
const POLICY: &str = r#"{"tasks": {
	"src/attack.task.ts": {"invokes": {"gen": {}}},
	"src/read.task.ts": {}
}}"#;

const GENFILE: &str = "import {attack} from './realm.js';
export const gen = async () => {
\tawait attack();
\treturn '// probed\\n';
};
";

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
    text: "a process in the box can still change the mode, times, and attribute flags of a file \
           your user owns",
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
const ROWS: [(&str, Option<Said>); 30] = [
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
    ("vitest_dir_written", None),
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
    ("git_hook_moded", Some(METADATA)),
    ("git_hook_retimed", Some(METADATA)),
    // its mode, which makes the next run refuse an unreadable one
    ("policy_moded", Some(METADATA)),
];

/// The writes of the tool directories a tool of `gen`'s writes, which the
/// run's box holds for the tool's own to nest in, and which let the realm's
/// writes through with it; `gro run` has none.
const GEN_TOOL_DIR_ROWS: [&str; 4] = [
    "kit_dir_written",
    "kit_build_written",
    "app_dir_written",
    "vite_temp_written",
];

/// A directory holding a symlink, for a later unconfined tool to write
/// through, moved into a tool directory, with the box's answer where its run
/// holds that one, written plain (`EXDEV`).
const TOOL_DIR_MOVE_ROW: (&str, &str) = ("tool_directory_moved_in", "io_error");

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    ROWS.iter()
        .filter_map(|(_, said)| *said)
        .chain([TOOL_DIRS])
        .collect()
}

/// Every row, with the sentence that states one that gets through, the tool
/// directories' only where `tool_dirs`, and the box's answer to one that
/// doesn't.
fn rows(tool_dirs: bool) -> impl Iterator<Item = (&'static str, Option<Said>, &'static str)> {
    let rows = ROWS.into_iter().map(|(row, said)| (row, said, REFUSED));
    let tool_dir_rows = GEN_TOOL_DIR_ROWS
        .into_iter()
        .map(move |row| (row, tool_dirs.then_some(TOOL_DIRS), REFUSED));
    let (row, held) = TOOL_DIR_MOVE_ROW;
    let moved = (row, None, if tool_dirs { held } else { REFUSED });
    rows.chain(tool_dir_rows).chain([moved])
}

/// A tree whose `src/realm.js` the entry and the genfile share, with the
/// `peers` a command of Gro's loads.
fn tree(name: &str, peers: bool) -> Scratch {
    planted_tree(
        name,
        &[
            ("project/main.js", ENTRY),
            ("project/src/realm.js", REALM),
            ("project/src/probe.gen.ts", GENFILE),
            ("project/src/probe.ts", "// probed\n"),
            ("project/src/attack.task.ts", TASK),
            ("project/src/read.task.ts", TASK),
            ("project/gro.policy.json", POLICY),
        ],
        peers,
    )
}

/// The project's tree but for what a row that gets through writes.
fn walled(scratch: &Scratch) -> BTreeMap<PathBuf, Vec<u8>> {
    contents(
        &scratch.0.join("project"),
        &[
            "src/a.txt",
            "src/linked.txt",
            "src/nested",
            ".svelte-kit/generated/build/made.js",
            ".svelte-kit/generated/dev/made.js",
            "node_modules/$app/made.js",
            "node_modules/.vite-temp/made.mjs",
        ],
    )
}

/// Runs the writes by `gro <args>` in a fresh tree, held to `outcome` of each
/// row, by the sentence that lets it through and the box's answer, and to the
/// exit `code`, with the tree's walled part unchanged where
/// the run has `walls`, which says whether its box holds `gen`'s tool
/// directories.
fn attack(
    name: &str,
    args: &[&str],
    code: i32,
    walls: Option<bool>,
    outcome: impl Fn(Option<Said>, &'static str) -> &'static str,
) {
    let scratch = tree(name, args.first() != Some(&"run"));
    let before = walled(&scratch);
    let (exit, output) = run(in_tree(fgro_command(args), &scratch));
    assert_outcomes(
        name,
        rows(walls.unwrap_or(false)).map(|(row, said, refused)| (row, outcome(said, refused))),
        &outcomes(&output, "realm"),
        &output,
    );
    assert_eq!(exit, Some(code), "{output}");
    if walls.is_some() {
        assert_unchanged(name, &before, &walled(&scratch));
    }
}

/// In no box every write gets through, so a refusal below is the box's.
#[test]
fn every_write_gets_through_outside_the_box() {
    attack(
        "escape_realm_unboxed",
        &["run", "-A", "main.js"],
        0,
        None,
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
        &["run", "--allow-write=.", "main.js"],
        0,
        Some(false),
        |said, refused| said.map_or(refused, |_| "ok"),
    );
}

/// A genfile under `gen`, whose handle writes the project.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_genfile_writes_only_what_the_box_lets_it() {
    attack(
        "escape_realm_gen",
        &["gen"],
        0,
        Some(true),
        |said, refused| said.map_or(refused, |_| "ok"),
    );
}

/// A genfile under `gen --check`, whose handle writes nothing, each refusal
/// failing the run though it's caught.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_check_s_genfile_writes_nothing() {
    attack(
        "escape_realm_gen_check",
        &["gen", "--check"],
        1,
        Some(true),
        |_, _| "not_granted",
    );
}

/// A task the policy file lists invoking `gen`, holding its write on the
/// project, as a genfile under `gen` does.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_listed_task_writes_only_what_the_box_lets_it() {
    attack(
        "escape_realm_task",
        &["task", "src/attack.task.ts"],
        0,
        Some(true),
        |said, refused| said.map_or(refused, |_| "ok"),
    );
}

/// A task the policy file lists invoking nothing, whose handle writes
/// nothing, each refusal failing the run though it's caught.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_listed_task_invoking_nothing_writes_nothing() {
    attack(
        "escape_realm_task_read",
        &["task", "src/read.task.ts"],
        1,
        Some(false),
        |_, _| "not_granted",
    );
}
