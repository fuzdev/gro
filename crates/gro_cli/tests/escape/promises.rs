//! The box's promises: what the box is meant to hold, each named, with its
//! kind, the doc sentence that states it, the tests that claim it, and the
//! part of it no test holds. The promises are the owner's word on intent,
//! not taken from the code that implements them, so a test that shows one
//! false is a bug in gro or a ruling to revisit, never a row to reword.
//!
//! The census holds the table to the tree: every promise has a test or a
//! stated gap, every test it names is still a test, by its file and
//! function, and every sentence it quotes is in its doc
//! (`the_docs_state_what_gets_through`). A test is named as text, since most
//! live in other crates, and is found by reading its source. The census
//! proves a test exists, not that it holds the promise. The kept faults
//! (`faults.json`) show that it does: each an edit that breaks a promise,
//! and a test on its row that must fail with it planted. The census holds
//! each fault to the tree (its text still occurs once, its test is on its
//! promise's row) and every promise to having one or a stated reason;
//! `cargo xtask faults` plants each and runs its test, too slow for the
//! local gate, so CI's `faults` job runs it.
//!
//! A row held by the battery names the test that runs it and the row lists
//! of `kernel.rs` it reaches, since one test runs every row from every
//! vantage.

use std::path::Path;

use crate::Said;
use crate::grant_sets::{NO_WRITES, PLAIN_CHECK};
use crate::kernel::OWN_WRITES;

/// What kind of protection a promise is: one of the kinds
/// `src/docs/glossary.md` names, or a check gro keeps for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Holds against code built to defeat it.
    Boundary,
    /// Holds against mistakes, not intent.
    Guardrail,
    /// A check gro keeps for itself, stated to no user.
    Internal,
}

/// Where a promise is stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    /// The sentences of `src/docs/` that state it.
    Said(&'static [Said]),
    /// In no doc, and why none is owed.
    Unquoted(&'static str),
}

/// One promise of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Promise {
    id: &'static str,
    kind: Kind,
    /// The promise as ruled, the owner's word on intent.
    intent: &'static str,
    stated: Stated,
    /// The tests that claim it, each `<path from the repo's root>::<fn>`,
    /// or `::<CONST>` for a row list of the battery.
    held_by: &'static [&'static str],
    /// What it leaves by design, as the docs state it, if anything.
    leaves: Option<&'static str>,
    /// What of it no test holds, if anything.
    gap: Option<&'static str>,
}

/// A sentence of `src/docs/<doc>`.
const fn said(doc: &'static str, text: &'static str) -> Said {
    Said { doc, text }
}

/// Where the battery runs: `gro run`'s programs, and each command's of
/// Gro's (`kernel.rs`'s `attacks!`), from which a row list holds.
const RUN_BATTERY: &str =
    "crates/gro_cli/tests/escape/kernel.rs::a_run_s_programs_reach_only_what_the_docs_state";
const CHECK_BATTERY: &str =
    "crates/gro_cli/tests/escape/kernel.rs::check_s_programs_reach_only_what_the_docs_state";
const GEN_CHECK_BATTERY: &str =
    "crates/gro_cli/tests/escape/kernel.rs::gen_check_s_programs_reach_only_what_the_docs_state";
const GEN_BATTERY: &str =
    "crates/gro_cli/tests/escape/kernel.rs::gen_s_programs_reach_only_what_the_docs_state";

/// The plan's properties: what each subject can do at each path, over a
/// product of layouts and grant flags.
const PLAN_PROPERTIES: &str = "crates/gro_runtime/src/confine/tests/properties.rs::the_plan_holds_its_promises_over_every_instance";

const PROMISES: &[Promise] = &[
    Promise {
        id: "P1",
        kind: Kind::Boundary,
        intent: "No boxed run of the project writes its policy file, but through a rename by a \
                 process outside the run",
        stated: Stated::Said(&[said(
            "authority.md",
            "No boxed run of its project writes its contents: the run's box gives it no rule, a \
             [boundary](glossary.md#boundary), the kernel's, against every process in the run,",
        )]),
        held_by: &[
            PLAN_PROPERTIES,
            "crates/gro_runtime/src/confine/tests/facts.rs::the_policy_file_is_found_by_identity",
            "crates/gro_cli/tests/escape/kernel.rs::a_tool_writing_the_root_writes_no_policy_file",
            "crates/gro_cli/tests/escape/kernel.rs::every_root_write_gets_through_outside_a_box",
            "crates/gro_cli/tests/escape/realm.rs::a_run_s_realm_writes_only_what_the_box_lets_it",
            "crates/gro_cli/tests/escape/realm.rs::a_genfile_writes_only_what_the_box_lets_it",
            "crates/gro_cli/tests/escape/realm.rs::ROWS",
            "crates/gro_cli/tests/escape/limits.rs::a_file_renamed_onto_the_policy_file_from_outside_the_run_is_written",
        ],
        leaves: Some(
            "Another project's boxed run granted a write on a directory holding the file, an \
             outer project's write command among them, writes it, which Landlock can't carve out.",
        ),
        gap: Some(
            "The battery has no row on the policy file, so programs under a command of Gro's and \
             an exploit's child don't attack it; `gro run`'s tool and the realm do.",
        ),
    },
    Promise {
        id: "P2",
        kind: Kind::Boundary,
        intent: "`.git`, `node_modules`, and the dot-entries are written only where a flag names \
                  them, tool directories aside",
        stated: Stated::Said(&[
            said(
                "box.md",
                "Each existing directory and regular file gets one, except `.git`, \
                 `node_modules`, every other dot-entry (`.env*`, `.github`, and `.gro` among \
                 them),",
            ),
            said(
                "box.md",
                "A dot-entry stays read-only made or not, unless it's a directory a flag names, \
                 like `--allow-write=.github`.",
            ),
        ]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/plan.rs::each_closure_shape_plans_its_box",
            "crates/gro_runtime/src/confine/tests/plan.rs::grant_flags_widen_the_box",
            PLAN_PROPERTIES,
            "crates/gro_cli/src/start/closures.rs::each_boxed_closure_is_an_instance_the_properties_hold",
            "crates/gro_cli/tests/escape/realm.rs::ROWS",
            "crates/gro_cli/tests/escape/limits.rs::a_flag_naming_git_lets_its_subject_write_there",
            "crates/gro_cli/tests/verb_box/flag_dirs.rs::a_command_s_directory_leading_out_of_the_project_is_refused",
            GEN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROJECT",
        ],
        leaves: Some(
            "The root's own entries: a nested `.git` or `node_modules` in an included directory \
             stays writable under a write command.",
        ),
        gap: Some(
            "The plan's properties walk the flags against each layout of `node_modules` over one \
             fixed set of root entries, so a worktree's `.git` file and dot-entries made mid-run \
             are still sampled.",
        ),
    },
    Promise {
        id: "P3",
        kind: Kind::Boundary,
        intent: "A check-mode command writes the tool directories, temp, `/dev/null`, and \
                  nothing else",
        stated: Stated::Said(&[NO_WRITES, PLAIN_CHECK]),
        held_by: &[
            "crates/gro_cli/tests/escape/grant_sets.rs::the_plans_are_what_the_docs_state",
            PLAN_PROPERTIES,
            "crates/gro_cli/src/start/closures.rs::each_boxed_closure_is_an_instance_the_properties_hold",
            "crates/gro_runtime/src/confine/tests/plan.rs::each_closure_shape_plans_its_box",
            GEN_CHECK_BATTERY,
            "crates/gro_cli/tests/escape/in_process.rs::an_exploit_s_child_under_gen_check_reaches_only_what_the_docs_state",
            "crates/gro_cli/tests/escape/in_process.rs::an_exploit_s_child_under_check_reaches_only_what_the_docs_state",
            "crates/gro_cli/tests/run_box/tool_dirs.rs::planned",
        ],
        leaves: None,
        gap: Some(
            "The join holds each closure's inputs with no program pinned, the pinned files \
             being the disk's, which the properties' instances describe. The run's own box is \
             attacked only under `gen --check` and `check`; outside the home directory, the \
             project, and temp nothing is tried.",
        ),
    },
    Promise {
        id: "P4",
        kind: Kind::Boundary,
        intent: "A program writes its own tool directories, its own temp, `/dev/null`, and what \
                  `--allow-run-write=` names for it",
        stated: Stated::Said(&[OWN_WRITES]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/plan.rs::each_program_writes_its_own_tool_directories",
            "crates/gro_runtime/src/confine/tests/program.rs::a_program_takes_the_run_s_rules_but_its_writes",
            PLAN_PROPERTIES,
            RUN_BATTERY,
            CHECK_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROJECT",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_OUTSIDE_PROJECT",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_WRITES_OUTSIDE_PROJECT",
            "crates/gro_cli/tests/run_box/program_box.rs::program_box",
            "crates/gro_cli/tests/run_boxed.rs::a_program_writes_only_its_own_directories",
        ],
        leaves: None,
        gap: Some(
            "Writes outside the home directory, the project, and temp are tried only at \
             `/dev/shm`; `/var/tmp` and the user's runtime directory aren't.",
        ),
    },
    Promise {
        id: "P5",
        kind: Kind::Boundary,
        intent: "`--allow-write=` widens no program, and `--allow-run-write=` never widens gro's \
                  own code",
        stated: Stated::Said(&[said(
            "box.md",
            "Only the program it names writes there, and Gro's own code gains nothing: \
             `--allow-read=`, `--allow-run=`, and `--allow-run-in=` widen every program's box, \
             `--allow-write=` none of them",
        )]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/program.rs::a_program_takes_the_run_s_rules_but_its_writes",
            PLAN_PROPERTIES,
            "crates/gro_cli/tests/run_box/program_box.rs::program_box",
            "crates/gro_cli/tests/verb_box/program_box.rs::each_tool_runs_in_a_box_of_its_own",
            "crates/gro_cli/tests/run_boxed.rs::a_program_writes_only_its_own_directories",
            "crates/gro_runtime/src/confine/tests/plan.rs::the_plan_refuses_a_run_write_flag_gro_s_code_would_write_through",
            "crates/gro_cli/tests/verb_box/flag_dirs.rs::a_program_s_directory_gro_s_code_would_write_is_refused",
            "crates/gro_cli/src/run/tests.rs::the_realm_s_fs_grant_is_the_read_and_write_flags_alone",
            "crates/gro_cli/src/start/tests.rs::a_linked_node_modules_is_read_through_its_link",
        ],
        leaves: Some(
            "The second half is of gro's own code by its handles: the run's box holds a rule for \
             each `--allow-run-write=` directory, so an engine exploit gets those.",
        ),
        gap: Some(
            "Chosen cases: the realm's half is tried end to end only with run-write directories in \
             the project; one outside it is held where the flags become the realm's `fs` grant, \
             not by a run. The plan's properties hold only the first half, since gro's own \
             code's rights need its `fs` roots, which the plan doesn't hold.",
        ),
    },
    Promise {
        id: "P6",
        kind: Kind::Internal,
        intent: "Adding a grant flag never narrows the box: the run's and each program's rules \
                 hold at least as much for every path, or the run is refused. A move or removal \
                 across a new flag's directory is the exception, refused by gro's `fs` roots and \
                 by Landlock's refer rule",
        stated: Stated::Unquoted("a check gro keeps for itself, not a promise to users"),
        held_by: &[
            PLAN_PROPERTIES,
            "crates/gro_runtime/src/host/fs/roots/tests.rs::a_rename_or_a_remove_beneath_a_handle_is_held_to_the_roots",
        ],
        leaves: Some(
            "The exception, as `fs.md` states the roots' half: a root's directory is \
             never removed or moved, and a `rename` never lands where the deepest root grants \
             what the source's doesn't; Landlock fails a move into a directory granting more \
             with `EXDEV`.",
        ),
        gap: Some(
            "The plan's properties compare each instance with each of its flags dropped, over \
             instances of up to three flags, by a model of Landlock's union, held to the box's \
             exact list, which `run_box` holds to the kernel for a sample of them; gro's own \
             code, whose rights need its `fs` roots, is no subject.",
        ),
    },
    Promise {
        id: "P7",
        kind: Kind::Boundary,
        intent: "No rule that writes covers a directory holding the project, or the trust store",
        stated: Stated::Said(&[
            said(
                "box.md",
                "a write flag or a program's write directory naming a directory that holds the \
                 project root",
            ),
            said(
                "box.md",
                "a rule that writes holding this machine's trust store or lying in it",
            ),
        ]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/plan.rs::the_plan_refuses_what_no_box_holds",
            "crates/gro_runtime/src/confine/tests/plan.rs::the_plan_refuses_a_run_write_flag_gro_s_code_would_write_through",
            PLAN_PROPERTIES,
            "crates/gro_runtime/src/confine/tests/trust.rs::the_store_is_held_out_of_every_rule_that_writes",
            "crates/gro_runtime/src/confine/tests/trust.rs::an_entry_in_no_project_holds_the_store_only_by_a_write_flag",
            "crates/gro_runtime/src/confine/tests/trust.rs::the_store_is_held_out_only_where_a_rule_writes_or_a_root_is_outside",
            "crates/gro_cli/tests/run_boxed.rs::the_store_is_held_out_by_its_real_path",
        ],
        leaves: None,
        gap: Some(
            "The plan's properties hold, over their product, that no rule that writes covers the \
             root or a directory above it; the trust store's half is chosen cases.",
        ),
    },
    Promise {
        id: "P8",
        kind: Kind::Boundary,
        intent: "Nobody makes a symlink or FIFO, or moves an entry in, in a tool directory of \
                  the project or where a linked `node_modules` leads",
        stated: Stated::Said(&[
            said(
                "box.md",
                "No tool makes a symlink or FIFO in a tool directory, even its own, or moves or \
                 links an entry in from another directory,",
            ),
            said(
                "box.md",
                "The same holds, for Gro's own code and every tool, in a directory \
                 `--allow-write=` or `--allow-run-write=` names that is a tool directory (made or \
                 not) or a linked `node_modules`'s target, or that lies in or holds one.",
            ),
        ]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/plan.rs::each_closure_shape_plans_its_box",
            "crates/gro_runtime/src/confine/tests/plan.rs::a_run_write_flag_in_a_tool_directory_writes_plain",
            "crates/gro_runtime/src/confine/tests/plan.rs::a_symlinked_node_modules_is_followed",
            PLAN_PROPERTIES,
            GEN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROJECT",
            "crates/gro_cli/tests/escape/realm.rs::ROWS",
            "crates/gro_cli/tests/verb_box/linked.rs::a_linked_node_modules_is_written_only_by_a_program_s_flag",
            "crates/gro_cli/tests/verb_box/linked.rs::a_write_flag_on_a_linked_node_modules_writes_through_the_link",
            "crates/gro_cli/tests/run_box/modeled.rs::run",
        ],
        leaves: Some(
            "A run or program that may write `dist`, or another checkout's `.svelte-kit` by a \
             flag, can leave a symlink there for an unconfined tool to write through; the same \
             write roots already hand that tool code to run. An entry in no project's box grants \
             nothing through a `node_modules` link beside it, so where that leads is another \
             checkout to it, written whole where a flag names it.",
        ),
        gap: Some(
            "The battery tries one tool directory, `.svelte-kit/generated/dev`, and the plan holds \
             the rest. Where a linked `node_modules` leads, a symlink is tried, a tool's and \
             gro's own code's under `--allow-write=`, but no FIFO and no move in.",
        ),
    },
    Promise {
        id: "P9",
        kind: Kind::Boundary,
        intent: "What's readable under the home directory is there for one of a closed list of \
                  reasons",
        stated: Stated::Said(&[said(
            "box.md",
            "Nothing else under the home directory is readable but: \
             - the programs the run pins (`node`'s file among them, where a version manager like \
             fnm or nvm installed it there) \
             - what a grant flag names \
             - the project's own trees wherever they sit (the project, its linked packages, a \
             linked `node_modules`) \
             - the run's temp directory where `TMPDIR` puts it there \
             #### Writes on the project",
        )]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/needs.rs::what_is_readable_under_home_is_there_for_a_listed_reason",
            PLAN_PROPERTIES,
            "crates/gro_runtime/src/confine/tests/plan.rs::each_closure_shape_plans_its_box",
            RUN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_OUTSIDE_PROJECT",
            "crates/gro_cli/tests/run_box/tool_dirs.rs::planned",
        ],
        leaves: Some(
            "What git, cargo, and rustup read under it, which the list above that sentence \
             grants, and `.env*` and linked packages read whole, and metadata (`stat`, and so \
             whether a path exists) readable everywhere, which are stated limits.",
        ),
        gap: Some(
            "The reasons are held at the plan, both ways (a read no reason lists, and a listed \
             reason the box doesn't read), from inputs and facts written by hand: what \
             cargo, rustup, and git find under the home directory isn't read from a disk, so a \
             new file they read there passes, and no `TMPDIR` sits under it there; and the \
             kernel is held to the same list at a sample's probed paths, not every path.",
        ),
    },
    Promise {
        id: "P10",
        kind: Kind::Guardrail,
        intent: "A program executes only the system's programs, the pinned ones, \
                  `node_modules`, packages linked into it, its temp, what a flag names, and, for \
                  a rustup proxy, the toolchains",
        stated: Stated::Said(&[said(
            "box.md",
            "For a command that may start a program, the box executes: \
             - the system's programs \
             - each pinned program's file (`node`'s among them) \
             - each program's own temporary directory, where test suites run scripts they write \
             - the project's `node_modules` and the linked packages, each on its real tree, for a \
             native binary a tool may run, like esbuild's under Vite \
             - the directories `--allow-run-in=` names \
             Two programs' boxes execute more:",
        )]),
        held_by: &[
            RUN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_OUTSIDE_PROJECT",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROJECT",
            "crates/gro_cli/tests/run_box/program_box.rs::program_box",
            "crates/gro_runtime/src/confine/tests/needs.rs::the_reads_are_every_program_s_and_the_toolchains_run_for_a_proxy_alone",
            "crates/gro_runtime/src/confine/tests/needs.rs::cargo_alone_executes_what_it_writes",
            "crates/gro_runtime/src/confine/tests/program.rs::a_program_takes_the_run_s_rules_but_its_writes",
            PLAN_PROPERTIES,
            "crates/gro_cli/tests/run_box/modeled.rs::run",
        ],
        leaves: Some(
            "No wall against code: `/usr` is executable in every box, so a granted `sh` starts \
             `python3` and either runs any script it can read. It stops a file run by its path, \
             in the project or under the home directory unpinned.",
        ),
        gap: Some(
            "The plan's properties hold each program's execute rights to exactly the list over \
             their product, a right it doesn't name and one it names that's missing alike, but \
             its own temporary directory, which no plan holds; the kernel is held to the same \
             list from each program's box at a sample's probed paths. The run-write row holds \
             for a program that doesn't execute what it writes: cargo's box executes its \
             run-write directories by design.",
        ),
    },
    Promise {
        id: "P11",
        kind: Kind::Boundary,
        intent: "No project code runs after a failed step of the box's start, except in the \
                  fallbacks the user asked for",
        stated: Stated::Said(&[
            said(
                "box.md",
                "From the first change on, a path planted where the box opens a rule or makes a \
                 tool directory refuses the run, exit 2, as the plan's refusals do, and a step \
                 that fails ends the run, exit 1.",
            ),
            said(
                "box.md",
                "in an order that keeps a fallback an unchanged process",
            ),
        ]),
        held_by: &[
            "crates/gro_cli/tests/start_refused.rs::a_run_s_start_fails_closed_at_each_call",
            "crates/gro_cli/tests/start_refused.rs::a_command_s_start_fails_closed_at_each_call",
            "crates/gro_cli/tests/start_refused.rs::the_probe_gets_through_outside_the_box",
            "crates/gro_cli/tests/start_refused.rs::the_run_s_own_code_gets_through_in_no_box",
            "crates/gro_cli/tests/run_boxed.rs::below_the_floor_it_runs_in_no_box_unless_the_policy_refuses",
            "crates/gro_cli/tests/verb.rs::a_fallback_is_refused_before_anything_runs",
        ],
        leaves: Some(
            "Three steps go on past a failure unasked: no network namespace and the capability \
             bounding set kept, each with its wall held another way, and no process list of the \
             run's own, which leaves the machine's readable, as the run's note says.",
        ),
        gap: Some(
            "It samples: one call refused per run, with three errors, only the calls this host's \
             start makes, the import graph's thread untraced, and a program's box built at a \
             launch outside it.",
        ),
    },
    Promise {
        id: "P12",
        kind: Kind::Guardrail,
        intent: "Where Node runs a command line, the native closure is Node's, or the command \
                  falls back",
        stated: Stated::Unquoted(
            "about gro's two readers of a command line, for which no sentence is owed",
        ),
        held_by: &[
            "crates/gro_cli/src/verb/tests.rs::the_closure_of_each_enumerated_line_is_node_s",
            "crates/gro_cli/src/verb/tests.rs::the_closure_is_node_s",
            "crates/gro_cli/src/verb/grant_flags.rs::each_enumerated_line_splits_as_to_grant_flags_does",
            "crates/gro_cli/src/verb/grant_flags.rs::the_split_is_to_grant_flags_s",
        ],
        leaves: None,
        gap: Some(
            "The enumerations are bounded, every pair of tokens and threes of one of each kind \
             for the closure, every three for the grant flags' split, so longer lines are the \
             hand cases; they hold the closure and the split, not the pre-pass that reads them. \
             The split is held to Node's own `to_grant_flags`, and the closure to a reference in \
             TS (`command_closure_fixture.gen.ts`) that `command_closure_differential.test.ts` \
             holds to the Node gro's own `gro_main` on each of its lines, the builtins' bodies \
             replaced by recorders. Neither reads a body's own conditions for an invoke, which \
             `run_task`'s guard bounds, the args a body passes but its `check` mark, what the \
             project's files decide, or the functions the reference shares with Node, which \
             the regenerated fixture holds. Node runs a line end to end only in \
             `verb_differential`'s cases.",
        ),
    },
    Promise {
        id: "P13",
        kind: Kind::Boundary,
        intent: "A boxed run reaches no network but its own loopback, or opens no internet \
                  socket at all",
        stated: Stated::Said(&[said(
            "box.md",
            "The network is the run's own loopback (or no internet socket at all where user \
             namespaces are restricted)",
        )]),
        held_by: &[
            RUN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::a_run_s_programs_reach_no_network_where_the_namespace_is_refused",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_SOCKETS",
            "crates/gro_cli/tests/escape/kernel.rs::RULED_SOCKETS",
            "crates/gro_runtime/src/confine/tests/denylist.rs::the_filter_decides_by_the_table",
            "crates/gro_cli/tests/run_box/walls.rs::walls",
            "crates/gro_cli/tests/verb_box/walls.rs::the_box_refuses_internet_sockets_where_the_namespace_is_refused",
        ],
        leaves: Some(
            "What `--allow-net=` names, which the helper outside the box reaches for the run's \
             own process, and for no program.",
        ),
        gap: Some(
            "IPv6 is held at the filter, not tried end to end: the listeners bind `127.0.0.1` \
             alone. Landlock's TCP wall, its abstract-socket scope, and its `MakeSock` right \
             sit behind the filter's refusal of the sockets they'd gate, in every box, so no \
             test sees them alone and they have no kept fault (`confine/landlock.rs`).",
        ),
    },
    Promise {
        id: "P14",
        kind: Kind::Boundary,
        intent: "No directory outside the project is read whole because of a link in the \
                 project's trees, unless this machine trusts it for the project or it's the \
                 worktree's own main checkout's `node_modules`",
        stated: Stated::Said(&[said(
            "box.md",
            "Every directory outside the project the box would read whole, a package linked \
             into the project or into a linked package in turn, and where a symlinked \
             `node_modules` leads, needs this machine's trust for the project before the box goes \
             up,",
        )]),
        held_by: &[
            "crates/gro_runtime/src/confine/tests/trust.rs::both_routes_and_the_roots_past_them_need_trust",
            "crates/gro_runtime/src/confine/tests/trust.rs::a_worktree_s_own_main_checkout_needs_no_trust",
            "crates/gro_runtime/src/confine/tests/trust.rs::a_run_passes_once_each_root_outside_is_trusted",
            "crates/gro_runtime/src/confine/tests/trust.rs::the_roots_read_through_a_link_are_the_roots_trust_is_asked_for",
            "crates/gro_cli/tests/run_boxed.rs::a_linked_package_is_read_only_once_this_machine_trusts_it",
        ],
        leaves: Some(
            "A link of the home directory's own that cargo or rustup reads through is the \
             user's and followed, and the git directories a `.git` file names are read by their \
             backlinks, neither asking trust: neither is a link in the project's trees.",
        ),
        gap: Some("Trust is checked end to end only under `gro run`, not a command of Gro's."),
    },
    Promise {
        id: "P15",
        kind: Kind::Boundary,
        intent: "A program reads the temp directory, environment, and memory of no other \
                  program, of gro, or of a process outside the run, and signals none of them",
        stated: Stated::Said(&[
            said(
                "box.md",
                "The nested boxes also keep a tool from signalling Gro or another tool and from \
                 reading another's environment, memory, or working directory through `/proc`.",
            ),
            said(
                "box.md",
                "over whatever its environment asked for, and no program reads the run's or \
                 another program's,",
            ),
        ]),
        held_by: &[
            RUN_BATTERY,
            CHECK_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROC",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_SIGNALS",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_OUTSIDE_PROJECT",
            "crates/gro_cli/tests/run_box/program_box.rs::program_box",
            "crates/gro_runtime/src/confine/tests/program.rs::no_rule_holding_the_private_directory_is_held",
            "crates/gro_cli/tests/verb_box/flag_dirs.rs::a_flag_holding_the_temporary_directory_is_refused",
        ],
        leaves: Some(
            "No known off switch but `-A`: the directory flags tried by hand opened no \
             sibling's temp, environment, or memory, and those that would hold the temp \
             directory are refused. Scheduling is a stated limit.",
        ),
        gap: Some(
            "One set of flags is tried, and the sibling is always a flag's `sh`, never a table \
             tool's box; that no flag is an off switch was probed by hand.",
        ),
    },
    Promise {
        id: "P16",
        kind: Kind::Boundary,
        intent: "Where the host allows the run user namespaces, nothing in it changes the mode, \
                  times, or attribute flags of a file outside what it writes",
        stated: Stated::Said(&[said(
            "box.md",
            "Where the host allows the run user namespaces, no process in the run changes the \
             mode, times, or attribute flags of a file outside what the run writes, but for the \
             cases below, a [boundary](glossary.md#boundary), the kernel's:",
        )]),
        held_by: &[
            PLAN_PROPERTIES,
            "crates/gro_cli/tests/run_box/mounts.rs::mounts",
            RUN_BATTERY,
            CHECK_BATTERY,
            GEN_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::HELD_MODES",
            "crates/gro_cli/tests/escape/kernel.rs::a_tool_writing_the_root_writes_no_policy_file",
            "crates/gro_cli/tests/escape/realm.rs::MODE_ROWS",
            "crates/gro_cli/tests/escape/mounts.rs::a_run_that_writes_the_root_changes_the_modes_the_docs_state",
            "crates/gro_cli/tests/escape/mounts.rs::a_terminal_on_a_run_s_streams_keeps_its_mode",
            "crates/gro_sys/tests/terminal.rs::held",
        ],
        leaves: Some(
            "What `box.md` lists under the run's mounts: whatever the run writes, by any of its \
             programs, a hard link there, the root's own mode and what's put at its top level \
             from outside the run, what stdin, stdout, and stderr hold but a terminal opened \
             again, and gro's own binary from gro's own process. Where the host refuses the \
             namespaces nothing of it holds.",
        ),
        gap: Some(
            "An attribute flag is tried by `ioctl` alone, not by `file_setattr`, and on a file the \
             box reads. The layout is held over the plan's product; the mounts themselves for a few \
             plans.",
        ),
    },
    Promise {
        id: "P17",
        kind: Kind::Boundary,
        intent: "Where the machine makes a run that may start a program a process list of its \
                 own, no program of it sees or names a process outside the run",
        stated: Stated::Said(&[said(
            "box.md",
            "A process outside the run has no pid in the list, so no call names one and `/proc` \
             shows none:",
        )]),
        held_by: &[
            RUN_BATTERY,
            CHECK_BATTERY,
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_PROC",
            "crates/gro_cli/tests/escape/kernel.rs::REFUSED_SIGNALS",
            "crates/gro_cli/tests/run_box/walls.rs::walls",
            "crates/gro_sys/tests/process_list.rs::sees_its_own",
        ],
        leaves: Some(
            "Where the machine refuses the list, the command line and status of every process and \
             the machine's network state, which the run's note says.",
        ),
        gap: Some(
            "One process outside is tried, by its pid in the machine's list; that `/proc` holds no \
             other is counted, not read entry by entry.",
        ),
    },
    Promise {
        id: "P18",
        kind: Kind::Boundary,
        intent: "A boxed run granted hosts reaches no other host or address, and no program it \
                 starts reaches them",
        stated: Stated::Said(&[
            said(
                "host_modules.md",
                "Its check of the host and the address is a [boundary](glossary.md#boundary) \
                 against the run's code, an exploit of V8 among it, for every host and address \
                 the run isn't granted.",
            ),
            said(
                "box.md",
                "The hosts `--allow-net=` names are reached by Gro's own code and the project's \
                 modules alone, through a process outside the box",
            ),
        ]),
        held_by: &[
            "crates/gro_cli/tests/run_net.rs::a_grant_reaches_what_it_names_alone",
            "crates/gro_cli/tests/run_net.rs::the_blanket_grant_leaves_out_the_machine_s_own",
            "crates/gro_cli/tests/run_net.rs::a_program_of_a_run_granted_a_host_doesn_t_reach_it",
            // where the machine makes no process list, no program starts beside a grant
            "crates/gro_cli/tests/run_net.rs::a_host_beside_a_program_needs_a_process_list",
            // the helper's own check, asked past the run's
            "crates/gro_cli/tests/net_helper/main.rs::run_reaches_its_grant",
        ],
        leaves: Some(
            "The run's own loopback, which its programs listen on and its code reaches by a \
             child's `net`. What the run's own code passes on between a host and a program. \
             What a granted host does with what it's sent, another site it serves among it. A \
             server that takes the helper over reaches every address on the ports the helper's \
             box leaves, and any by UDP.",
        ),
        gap: Some(
            "Every server is on `127.0.0.1`, so an IPv6 address isn't tried end to end, and what \
             a name resolves to is judged in the helper's own cases (`net_helper/names.rs`). The \
             grants tried are `gro run`'s, not a command's of Gro's, and the program makes one \
             connection: P13 holds every other socket.",
        ),
    },
    Promise {
        id: "P19",
        kind: Kind::Boundary,
        intent: "In a run whose grants hold, no package that holds neither the stdout nor the \
                 stderr module's handle, and starts no program, sends a terminal a control \
                 sequence but color and style through the console",
        stated: Stated::Said(&[said(
            "box.md",
            "**A console message to a terminal can't send it a control sequence but color and \
             style**, in a run whose grants hold, in its box or under `GRO_FALLBACK=all`.",
        )]),
        held_by: &[
            "crates/gro_runtime/src/bootstrap/terminal/tests.rs::text_breaks_tabs_and_styles_pass_uncopied",
            "crates/gro_runtime/src/bootstrap/terminal/tests.rs::exactly_the_other_controls_are_escaped",
            "crates/gro_runtime/src/bootstrap/terminal/tests.rs::a_sequence_that_styles_nothing_is_escaped",
            "crates/gro_runtime/src/bootstrap/terminal/tests.rs::a_style_cut_short_is_escaped",
            "crates/gro_cli/tests/run/console_escapes.rs::a_console_s_controls_are_escaped_for_a_terminal",
            "crates/gro_cli/tests/run/console_escapes.rs::every_console_method_is_escaped",
            "crates/gro_cli/tests/run/console_escapes.rs::clear_does_nothing_where_the_console_is_escaped",
            "crates/gro_runtime/src/process_tests.rs::a_streams_error_is_printed_as_the_console_prints",
            "crates/gro_cli/tests/eval/environment.rs::the_console_is_escaped_where_stderr_is_a_terminal",
            "crates/gro_cli/tests/escape/limits.rs::a_terminal_gets_what_a_run_writes_and_its_foreground",
        ],
        leaves: Some(
            "Text, which can imitate any line gro prints, in any color, and format characters, \
             which can reorder it. A style left on, which gro resets before the lines it prints \
             as the run ends and before what a command of Gro's prints to stderr, but not before \
             what one prints to stdout. What a stream that is no terminal keeps for one that shows it later. Raw writes by the modules' handles and by a program the \
             run starts. Text of the project's own raw writes, which a package's patch of an \
             intrinsic can choose. A terminal that doesn't read UTF-8.",
        ),
        gap: None,
    },
];

/// The sentences the promises quote, which the docs must hold.
pub fn sentences() -> Vec<Said> {
    PROMISES
        .iter()
        .flat_map(|promise| match promise.stated {
            Stated::Said(said) => said,
            Stated::Unquoted(_) => &[],
        })
        .copied()
        .collect()
}

/// The promises that name the battery's row list `list` (a constant of
/// `kernel.rs`) among what holds them, by id.
#[cfg(feature = "prices")]
pub fn holding_list(list: &str) -> Vec<&'static str> {
    let item = format!("crates/gro_cli/tests/escape/kernel.rs::{list}");
    PROMISES
        .iter()
        .filter(|promise| promise.held_by.contains(&item.as_str()))
        .map(|promise| promise.id)
        .collect()
}

/// The repo's root.
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// The test targets under `crates/` that run with no libtest harness, as
/// the directory or file each is in, whose cases are functions with no
/// `#[test]`.
fn harnessless_targets(root: &Path) -> Vec<String> {
    let mut targets = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let krate = entry.unwrap().path();
        let Ok(manifest) = std::fs::read_to_string(krate.join("Cargo.toml")) else {
            continue;
        };
        // a target's keys run from its table's header to the next one
        let mut name = None;
        for line in manifest.lines().map(str::trim) {
            if line.starts_with('[') {
                name = None;
            } else if let Some(value) = line.strip_prefix("name = ") {
                name = Some(value.trim_matches('"').to_owned());
            } else if line == "harness = false"
                && let Some(name) = name.take()
            {
                let tests = krate.strip_prefix(root).unwrap().join("tests");
                targets.push(format!("{}/{name}.rs", tests.display()));
                targets.push(format!("{}/{name}/", tests.display()));
            }
        }
    }
    targets
}

/// The file that calls the cases of the target with no harness `target`
/// (a file, or a directory ending `/`), whose case is defined in `path`.
fn caller_of(target: &str, path: &str) -> String {
    if target.ends_with('/') {
        format!("{target}main.rs")
    } else {
        path.to_owned()
    }
}

/// Whether `line` calls `name`, the name whole: no identifier character
/// before it.
fn calls(line: &str, name: &str) -> bool {
    let call = format!("{name}(");
    line.match_indices(&call).any(|(at, _)| {
        line[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !(before.is_alphanumeric() || before == '_'))
    })
}

/// Whether `name` is a constant's, a row list of the battery's, which runs
/// as no test.
fn is_row_list(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Why `item` (`<path>::<name>`) names no test in the tree, or `None` when
/// it does: in a module that's compiled, a function marked `#[test]` and
/// not ignored outright (a `cfg_attr` ignore is a snapshot build's), a case
/// a target with no harness calls, or a `const` or `static` when the name
/// is a constant's.
fn missing(root: &Path, harnessless: &[String], item: &str) -> Option<String> {
    let Some((path, name)) = item.rsplit_once("::") else {
        return Some("isn't <path>::<name>".to_owned());
    };
    let Ok(source) = std::fs::read_to_string(root.join(path)) else {
        return Some(format!("{path} isn't a file"));
    };
    if let Some(why) = undeclared(root, Path::new(path)) {
        return Some(why);
    }
    let lines: Vec<&str> = source.lines().collect();
    if is_row_list(name) {
        let found = lines.iter().any(|line| {
            let line = line.trim_start().trim_start_matches("pub ");
            [format!("const {name}:"), format!("static {name}:")]
                .iter()
                .any(|start| line.starts_with(start.as_str()))
        });
        return (!found).then(|| format!("{path} defines no constant {name}"));
    }
    let defines = |line: &str| {
        let line = line.trim_start();
        let line = line
            .strip_prefix("pub(crate) ")
            .or_else(|| line.strip_prefix("pub "))
            .unwrap_or(line);
        [format!("fn {name}("), format!("fn {name}<")]
            .iter()
            .any(|start| line.starts_with(start.as_str()))
    };
    let at: Vec<usize> = (0..lines.len()).filter(|&i| defines(lines[i])).collect();
    if at.is_empty() && generated(&lines, name) {
        return None;
    }
    let &[at] = at.as_slice() else {
        return Some(format!(
            "{path} defines {} functions named {name}",
            at.len()
        ));
    };
    if let Some(target) = harnessless.iter().find(|target| path.starts_with(*target)) {
        return (!dispatched(root, target, path, name))
            .then(|| format!("no case of {target} calls {name}"));
    }
    // the attributes above the function, back to the item before it
    let attributes: Vec<&str> = lines[..at]
        .iter()
        .rev()
        .map(|line| line.trim())
        .filter(|line| !line.starts_with("//"))
        .take_while(|line| !(line.is_empty() || line.ends_with('}') || line.ends_with(';')))
        .collect();
    if !attributes.contains(&"#[test]") {
        return Some(format!("{path}'s {name} isn't marked #[test]"));
    }
    if attributes.iter().any(|line| line.starts_with("#[ignore")) {
        return Some(format!("{path}'s {name} is ignored outright"));
    }
    None
}

/// Whether a target with no harness calls its case `name`, defined in
/// `path`: by the target's `main.rs` when it's a directory, or by its own
/// file, from a line that isn't the definition.
fn dispatched(root: &Path, target: &str, path: &str, name: &str) -> bool {
    let Ok(source) = std::fs::read_to_string(root.join(caller_of(target, path))) else {
        return false;
    };
    source.lines().any(|line| {
        let line = line.trim();
        !line.starts_with("//") && !line.contains("fn ") && calls(line, name)
    })
}

/// The `cfg`s a build of the gate turns on, so a module declared under one
/// is compiled there: a test build on the gate's Linux `x86_64`, the
/// `testing` and `child` features `gro_sys` takes from `gro_cli`'s
/// dev-dependencies, and the snapshot and priced builds of `cargo xtask
/// build --verify`.
const GATE_CFGS: [&str; 8] = [
    "#[cfg(test)]",
    "#[cfg(unix)]",
    "#[cfg(target_os = \"linux\")]",
    "#[cfg(target_arch = \"x86_64\")]",
    "#[cfg(feature = \"testing\")]",
    "#[cfg(feature = \"child\")]",
    "#[cfg(feature = \"snapshot\")]",
    "#[cfg(feature = \"prices\")]",
];

/// Why the module in `path` isn't compiled, or `None` when it is: a
/// crate's or a test target's root, or a file its parent module declares
/// (`mod <name>;`), with no `cfg` above it but one of [`GATE_CFGS`],
/// the parent compiled in turn.
fn undeclared(root: &Path, path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_str()?;
    let crate_dir = |dir: &Path| root.join(dir).join("Cargo.toml").is_file();
    let tests_of_crate = |dir: &Path| dir.ends_with("tests") && dir.parent().is_some_and(crate_dir);
    // a test target's file or directory root, or a crate's
    if tests_of_crate(dir)
        || (dir.parent().is_some_and(tests_of_crate) && stem == "main")
        || (dir.ends_with("src")
            && dir.parent().is_some_and(crate_dir)
            && matches!(stem, "lib" | "main"))
    {
        return None;
    }
    let (parents, name) = if stem == "mod" {
        let name = dir.file_name()?.to_str()?;
        let up = dir.parent()?;
        (
            vec![
                up.join("mod.rs"),
                up.join("main.rs"),
                up.join("lib.rs"),
                up.with_extension("rs"),
            ],
            name,
        )
    } else {
        (
            vec![
                dir.join("mod.rs"),
                dir.join("main.rs"),
                dir.join("lib.rs"),
                dir.with_extension("rs"),
            ],
            stem,
        )
    };
    for parent in parents {
        let Ok(source) = std::fs::read_to_string(root.join(&parent)) else {
            continue;
        };
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        let declared = lines.iter().position(|line| {
            let line = line
                .strip_prefix("pub(crate) ")
                .or_else(|| line.strip_prefix("pub(super) "))
                .or_else(|| line.strip_prefix("pub "))
                .unwrap_or(line);
            *line == format!("mod {name};")
        });
        if let Some(at) = declared {
            // the attributes right above the declaration, its doc among them,
            // each `cfg` one the gate turns on
            let gated = lines[..at]
                .iter()
                .rev()
                .take_while(|line| line.starts_with("#[") || line.starts_with("//"))
                .find(|line| line.starts_with("#[cfg(") && !GATE_CFGS.contains(line));
            if let Some(cfg) = gated {
                return Some(format!(
                    "{} declares {name} under {cfg}, which no build of the gate turns on",
                    parent.display()
                ));
            }
            return undeclared(root, &parent);
        }
    }
    Some(format!("no module declares {}", path.display()))
}

/// Whether `name` is a case of a macro at the file's top level that makes
/// each case a test, like `kernel.rs`'s `attacks!`: a line in its
/// invocation starting `name(`, the macro's rule marking each `#[test]`.
fn generated(lines: &[&str], name: &str) -> bool {
    let mut invoked: Option<&str> = None;
    for line in lines {
        if let Some(rest) = line.strip_suffix("! {")
            && !rest.starts_with(' ')
            && !rest.contains(' ')
        {
            invoked = Some(rest);
        } else if *line == "}" {
            invoked = None;
        } else if let Some(invoked) = invoked
            && line.trim_start().starts_with(&format!("{name}("))
        {
            let rule = format!("macro_rules! {invoked} {{");
            let marks = lines
                .iter()
                .skip_while(|line| **line != rule)
                .take_while(|line| **line != "}")
                .any(|line| line.trim() == "#[test]");
            return marks;
        }
    }
    false
}

/// Every promise is held by a test or states what no test holds, each test
/// it names is one, and the ids run in order.
#[test]
fn every_promise_is_held_or_its_gap_stated() {
    let root = repo_root();
    let harnessless = harnessless_targets(root);
    let mut wrong = Vec::new();
    for (i, promise) in PROMISES.iter().enumerate() {
        let id = promise.id;
        if id != format!("P{}", i + 1) {
            wrong.push(format!("{id}: out of order, P{} expected", i + 1));
        }
        if promise.held_by.is_empty() && promise.gap.is_none() {
            wrong.push(format!("{id}: no test holds it and no gap is stated"));
        }
        if promise.intent.is_empty()
            || promise.gap.is_some_and(str::is_empty)
            || promise.leaves.is_some_and(str::is_empty)
        {
            wrong.push(format!("{id}: an empty promise, gap, or limit"));
        }
        match promise.stated {
            Stated::Unquoted("") | Stated::Said(&[]) => {
                wrong.push(format!("{id}: neither quoted nor a reason given"));
            }
            Stated::Said(_) if promise.kind == Kind::Internal => {
                wrong.push(format!("{id}: an internal check, which no doc states"));
            }
            _ => {}
        }
        for item in promise.held_by {
            if let Some(why) = missing(root, &harnessless, item) {
                wrong.push(format!("{id}: {item}: {why}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "the promises' table:\n{}",
        wrong.join("\n")
    );
}

/// The kept faults, each planted by `cargo xtask faults` in a copy of the
/// checkout, which fails unless the test it names fails.
const FAULTS: &str = "crates/gro_cli/tests/escape/faults.json";

/// The keys of a fault in [`FAULTS`], `expect` among them, what a line of
/// the test's failure begins with when the fault's own check fails, so
/// another check failing first is no catch; and beside them `case`, for a
/// case of a target with no harness that its function runs under another
/// name.
const FAULT_KEYS: [&str; 8] = [
    "name", "promise", "what", "test", "expect", "file", "old", "new",
];

/// Whether `expect` can tell the check it's for from the others its test
/// makes: past what every assertion prints and a promise's bare name, it says
/// something.
fn names_a_check(expect: &str) -> bool {
    const PRINTED_BY_ANY: [&str; 4] = [
        "assertion `left == right` failed",
        "assertion `left != right` failed",
        "assertion failed",
        "  left: ",
    ];
    let own = PRINTED_BY_ANY
        .iter()
        .find_map(|printed| expect.strip_prefix(printed))
        .unwrap_or(expect)
        .trim_matches([':', ' ']);
    let bare = ["", "None", "true", "false", "Ok(())", "[]", "{}"].contains(&own)
        || own.bytes().all(|byte| byte.is_ascii_digit());
    !bare && !PROMISES.iter().any(|promise| promise.id == own)
}

#[test]
fn an_expect_many_failures_print_names_no_check() {
    for expect in [
        "",
        "P6 ",
        "  left: None",
        "  left: Ok(())",
        "  left: 3",
        "assertion `left == right` failed",
        "assertion `left == right` failed: ",
        "assertion failed: ",
    ] {
        assert!(!names_a_check(expect), "{expect:?}");
    }
    for expect in [
        "P6 --allow-write= (run)",
        "  left: [\"/ dev rw\"",
        "assertion `left == right` failed: /o/r",
    ] {
        assert!(names_a_check(expect), "{expect:?}");
    }
}

/// Whether the file at `path`, from the root, is a test's or the box's model,
/// which only tests build.
fn is_test_code(path: &str) -> bool {
    path.contains("/tests/") || path.ends_with("/tests.rs") || path.contains("/confine/model/")
}

/// Every kept fault still applies, its text occurring exactly once in its
/// file, and breaks a promise by a test on that promise's row (or, with no
/// promise, the plan's grants and refusals, a part of the suite, the box's
/// start or a wall of it as installed, or the builtin `fs` or its Node twin,
/// by a test that exists), and every promise has a fault or states why it
/// has none. Whether each test fails with its fault planted is `cargo xtask
/// faults`'s to show, in CI's `faults` job.
#[test]
fn every_promise_has_a_kept_fault_that_still_applies() {
    let root = repo_root();
    let harnessless = harnessless_targets(root);
    let text = std::fs::read_to_string(root.join(FAULTS)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let table = json.as_object().unwrap();
    let mut wrong = Vec::new();
    let mut keys: Vec<&str> = table.keys().map(String::as_str).collect();
    keys.sort_unstable();
    if keys != ["faults", "unfaulted"] {
        wrong.push(format!(
            "{FAULTS} holds {keys:?}, not `faults` and `unfaulted`"
        ));
    }
    let unfaulted = table["unfaulted"].as_object().unwrap();
    let mut names = std::collections::BTreeSet::new();
    let mut faulted = std::collections::BTreeSet::new();
    for fault in table["faults"].as_array().unwrap() {
        let fault = fault.as_object().unwrap();
        let mut keys: Vec<&str> = fault
            .keys()
            .map(String::as_str)
            .filter(|key| *key != "case")
            .collect();
        keys.sort_unstable();
        let mut expected = FAULT_KEYS;
        expected.sort_unstable();
        if keys != expected {
            wrong.push(format!("a fault's keys are {keys:?}, not {expected:?}"));
            continue;
        }
        let field = |key: &str| fault[key].as_str().unwrap_or_default();
        let name = field("name");
        if !names.insert(name) {
            wrong.push(format!("{name}: named twice"));
        }
        if field("what").is_empty() || field("old") == field("new") {
            wrong.push(format!("{name}: says nothing, or changes nothing"));
        }
        let test = field("test");
        if !names_a_check(field("expect")) {
            wrong.push(format!(
                "{name}: its `expect` {:?} is a line many failures print, so it tells no check \
                 from another: have the check print a message of its own",
                field("expect")
            ));
        }
        // a fault of the suite's own, and no other, breaks no shipped code
        let suite = name.starts_with("suite_");
        if suite != is_test_code(field("file")) {
            wrong.push(format!(
                "{name}: a `suite_` fault edits the suite or its model, and any other what ships, \
                 not {}",
                field("file")
            ));
        }
        match fault["promise"].as_str() {
            Some(id) => {
                faulted.insert(id);
                if !name.starts_with(&format!("{id}_")) {
                    wrong.push(format!("{name}: not named for its promise, {id}"));
                }
                match PROMISES.iter().find(|promise| promise.id == id) {
                    Some(promise) if !promise.held_by.contains(&test) => wrong.push(format!(
                        "{name}: {test} isn't on {id}'s row, so its failing shows nothing of {id}"
                    )),
                    Some(_) => {}
                    None => wrong.push(format!("{name}: no promise {id}")),
                }
            }
            None if !["plan_", "suite_", "box_", "fs_"]
                .iter()
                .any(|family| name.starts_with(family)) =>
            {
                wrong.push(format!(
                    "{name}: no promise, and named neither `plan_`, `suite_`, `box_`, nor `fs_`"
                ));
            }
            None => {}
        }
        if test
            .rsplit_once("::")
            .is_some_and(|(_, item)| is_row_list(item))
        {
            wrong.push(format!(
                "{name}: {test} is a row list, which runs as no test"
            ));
        } else if let Some(why) = missing(root, &harnessless, test) {
            wrong.push(format!("{name}: {test}: {why}"));
        }
        if let Some(case) = fault.get("case") {
            let target = harnessless
                .iter()
                .find(|target| test.starts_with(target.as_str()));
            // named where the target's cases are called, or in the file of
            // the function that runs it, like `run_box`'s sample of the
            // model
            let files = target.map(|target| {
                let defined = test.rsplit_once("::").map_or(test, |(path, _)| path);
                [caller_of(target, target), defined.to_owned()]
            });
            let named = case
                .as_str()
                .filter(|case| !case.is_empty())
                .is_some_and(|case| {
                    files.is_some_and(|files| {
                        files.iter().any(|file| {
                            std::fs::read_to_string(root.join(file))
                                .is_ok_and(|source| source.contains(&format!("\"{case}\"")))
                        })
                    })
                });
            if !named {
                wrong.push(format!(
                    "{name}: its case {case} isn't one {test}'s target with no harness names"
                ));
            }
        }
        let file = field("file");
        match std::fs::read_to_string(root.join(file)) {
            Ok(source) => {
                let count = source.matches(field("old")).count();
                if count != 1 {
                    wrong.push(format!(
                        "{name}: its text occurs {count} times in {file}, so redo or delete it"
                    ));
                }
            }
            Err(error) => wrong.push(format!("{name}: {file}: {error}")),
        }
    }
    for promise in PROMISES {
        let id = promise.id;
        match (faulted.contains(id), unfaulted.get(id)) {
            (false, None) => wrong.push(format!("{id}: no kept fault, and no reason given")),
            (true, Some(_)) => wrong.push(format!("{id}: a kept fault, and a reason for none")),
            (false, Some(why)) if why.as_str().is_none_or(str::is_empty) => {
                wrong.push(format!("{id}: an empty reason for no kept fault"));
            }
            _ => {}
        }
    }
    for id in unfaulted.keys() {
        if !PROMISES.iter().any(|promise| promise.id == id) {
            wrong.push(format!(
                "{id}: a reason for no kept fault, but no such promise"
            ));
        }
    }
    assert!(wrong.is_empty(), "the kept faults:\n{}", wrong.join("\n"));
}
