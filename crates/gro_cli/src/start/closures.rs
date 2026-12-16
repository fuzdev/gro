//! The enumerated closures joined to the box's plan: every command line the
//! closure fixture enumerates (`tests/fixtures/verb/command_closure.json`),
//! and a project task the policy file lists invoking each set of the
//! builtins it may list, planned by the pre-pass in a project at the model's
//! root, and each that runs boxed taken to its box's inputs as a run takes
//! them ([`RunStart::needs`], [`box_inputs`]).
//!
//! Each distinct inputs is an instance of the product the plan's
//! properties hold (`gro_runtime`'s `confine::model::instance`), naming no
//! flag, which the plan plans, so every promise the properties hold of that
//! instance holds of the closure; a closure whose inputs the product lacks
//! fails here, naming its command line. The program files a run pins are
//! the disk's, so the join pins none: a pinned file adds only read and
//! execute rules, which the properties hold of their own instances.
//!
//! Kind: a review signal, like the properties: it holds the pre-pass and the
//! start's inputs to the instances asserted over, and bounds nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::PathBuf;

use gro_runtime::RunPins;
use gro_runtime::confine::model::instance::{HOME, Instance, Places, ROOT, ToolSet, instances};
use gro_runtime::confine::plan::{BoxInputs, BoxPlan};
use gro_runtime::policy::LISTABLE;
use gro_runtime::resolver::ProjectPackage;
use gro_runtime::verb::closure::{TASK_VERB, asks_help};
use gro_runtime::verb::table::BuiltinGrantsTable;

use super::tests::TestEnvironment;
use super::{RunStart, box_inputs};
use crate::cli::{FlagDirs, RunGrant};
use crate::verb::prepass::{CommandStart, VerbInputs, VerbPlan, command_of, plan};
use crate::verb::tests::{Project, VERSION, gro_at, read_fixture, walk_enumerated};

/// The project task a policy file lists, a path the fixture's lines name.
const LISTED_TASK: &str = "src/lib/x.task.ts";

/// A closure's shape, as the product's instances tell them apart: whether
/// it writes the root, the tools it grants that write, and whether it grants
/// git.
type Shape = (bool, ToolSet, bool);

/// The shape of the CLI's row alone, which a builtin's help runs under
/// where its command would fall back for reasons moot for help.
const CLI_ROW: Shape = (false, ToolSet::None, false);

/// The shapes of each command's boxed lines but its help, by its command
/// word, none for a line with none. A listed task's are under [`TASK_VERB`].
const SHAPES: &[(Option<&str>, &[Shape])] = &[
    (None, &[CLI_ROW]),
    (
        Some("check"),
        &[
            (false, ToolSet::SvelteKit, true),
            (false, ToolSet::Typecheck, true),
            (false, ToolSet::Test, true),
            (false, ToolSet::Check, true),
        ],
    ),
    (
        Some("format"),
        &[(false, ToolSet::None, false), (true, ToolSet::None, false)],
    ),
    (
        Some("gen"),
        &[
            (false, ToolSet::SvelteKit, false),
            (true, ToolSet::SvelteKit, false),
        ],
    ),
    (Some("lint"), &[(false, ToolSet::SvelteKit, false)]),
    // a word naming no builtin, which Gro's CLI refuses in its box
    (Some("nope"), &[CLI_ROW]),
    (Some("sync"), &[(true, ToolSet::SvelteKit, false)]),
    (
        Some(TASK_VERB),
        &[
            (false, ToolSet::None, false),
            (false, ToolSet::SvelteKit, false),
            (false, ToolSet::Typecheck, false),
            (false, ToolSet::Test, false),
            (false, ToolSet::Check, false),
            (true, ToolSet::None, false),
            (true, ToolSet::SvelteKit, false),
            (true, ToolSet::Typecheck, false),
            (true, ToolSet::Test, false),
            (true, ToolSet::Check, false),
        ],
    ),
    (Some("test"), &[(false, ToolSet::Test, false)]),
    (Some("typecheck"), &[(false, ToolSet::Typecheck, false)]),
];

/// The shapes [`SHAPES`] lists for `command`, none where it lists none.
fn own_shapes(command: Option<&str>) -> &'static [Shape] {
    SHAPES
        .iter()
        .find(|(word, _)| *word == command)
        .map_or(&[], |(_, each)| each)
}

/// The instances' places, the layout at `/`, as the properties read them.
fn places() -> Places {
    Places {
        base: PathBuf::from("/"),
        private: PathBuf::from("/tmp/run"),
    }
}

/// The project at the instances' root, its `package.json` declaring what a
/// project's instance declares, Gro installed at [`VERSION`], and the policy
/// file `policy`, if any.
fn project(declared: &BTreeSet<String>, policy: Option<String>) -> Project {
    Project {
        package: Ok(Some(ProjectPackage {
            path: PathBuf::from(ROOT).join("package.json"),
            declared: declared.clone(),
            type_marker: false,
            gro_checkout: false,
        })),
        installed: Ok(Some(gro_at(VERSION))),
        policy,
    }
}

/// A policy file listing [`LISTED_TASK`], invoking `invokes`, its entry
/// `{}` where that's none.
fn listing(invokes: &[&str]) -> String {
    let entry = if invokes.is_empty() {
        "{}".to_owned()
    } else {
        let invokes: Vec<String> = invokes
            .iter()
            .map(|name| format!("\"{name}\": {{}}"))
            .collect();
        format!(r#"{{"invokes": {{{}}}}}"#, invokes.join(", "))
    };
    format!(r#"{{"tasks": {{"{LISTED_TASK}": {entry}}}}}"#)
}

/// The box's inputs of `run`, as its start takes them with no grant flag:
/// its program-needs rows with no program pinned, and `HOME` the instances'.
fn inputs_of(run: RunStart<CommandStart>) -> BoxInputs {
    let run = RunStart::from(run);
    let RunGrant::Named(grant) = &run.grant else {
        panic!("{:?}: a command of Gro's with -A", run.cli_args);
    };
    let pins = RunPins::default();
    let needs = run.needs(grant, &pins);
    box_inputs(
        &run,
        grant,
        &needs,
        &[],
        &[],
        &pins,
        &TestEnvironment(vec![("HOME", HOME)]),
    )
}

/// What the walk reached: each distinct inputs with the first command line
/// reaching it, and the command words reaching each.
#[derive(Default)]
struct Joined {
    /// The distinct inputs, each with the first command line reaching it.
    inputs: Vec<(BoxInputs, Vec<String>)>,
    /// Each command word reaching an inputs, whether by its help, that
    /// inputs' index, and the first command line reaching it so.
    reached: Vec<(Option<String>, bool, usize, Vec<String>)>,
}

impl Joined {
    /// Takes the plan of `cli_args`, a run in its box or not. Returns
    /// whether it runs boxed.
    fn take(&mut self, cli_args: &[String], planned: Option<VerbPlan>) -> bool {
        let Some(VerbPlan::Run(run)) = planned else {
            return false;
        };
        // the start resolves the grant flags' directories on the disk, and
        // the closure's lines name none
        assert!(
            run.flag_dirs == FlagDirs::default() && run.run_writes.is_empty(),
            "{cli_args:?}: a grant flag"
        );
        let reached = (command_of(&run.cli_args), asks_help(&run.cli_args));
        let inputs = inputs_of(*run);
        let seen = self.inputs.iter().position(|(seen, _)| *seen == inputs);
        let index = seen.unwrap_or_else(|| {
            self.inputs.push((inputs, cli_args.to_vec()));
            self.inputs.len() - 1
        });
        let (command, by_help) = reached;
        let seen = self
            .reached
            .iter()
            .any(|(word, help, at, _)| *word == command && *help == by_help && *at == index);
        if !seen {
            self.reached
                .push((command, by_help, index, cli_args.to_vec()));
        }
        true
    }
}

/// Each command line the closure fixture enumerates, and a listed task
/// invoking each set of what it may list, planned by the pre-pass: each
/// that runs boxed has inputs equal to an instance's of the product the
/// plan's properties hold, naming no flag, and planned, and the commands
/// reached and the shapes of their closures are [`SHAPES`], each builtin's
/// help running boxed under its command's shape or the CLI's row; a listed
/// task writes the root and grants the writing tools the union of its
/// builtins' own lines does.
#[test]
fn each_boxed_closure_is_an_instance_the_properties_hold() {
    let places = places();
    let plain: Vec<(Instance, BoxInputs)> = instances()
        .into_iter()
        .filter(|instance| instance.flags() == 0)
        .map(|instance| {
            // the program files a run pins are the disk's, which the join
            // leaves out
            let inputs = BoxInputs {
                programs: Vec::new(),
                ..instance.inputs(&places)
            };
            (instance, inputs)
        })
        .collect();
    let declared = plain
        .iter()
        .find(|(instance, _)| !instance.unbounded)
        .map(|(_, inputs)| inputs.declared.clone())
        .unwrap();
    let table = BuiltinGrantsTable::carried().unwrap();
    let root = PathBuf::from(ROOT);
    let planned = |cli_args: &[String], project: &Project| {
        let inputs = VerbInputs {
            cli_args,
            fallback: None,
            node_env: None,
            home: Some(OsStr::new(HOME)),
            log_level: None,
            binary_version: VERSION,
            root: &root,
        };
        plan(&inputs, &table, project)
    };
    let mut joined = Joined::default();
    let (mut lines, mut boxed, mut fallbacks) = (0_usize, 0_usize, 0_usize);
    let bare = project(&declared, None);
    walk_enumerated(&read_fixture("command_closure.json"), |cli_args, _| {
        lines += 1;
        let planned = planned(cli_args, &bare).ok();
        fallbacks += usize::from(matches!(planned, Some(VerbPlan::Fallback(_))));
        boxed += usize::from(joined.take(cli_args, planned));
    });
    assert!(boxed > 0 && fallbacks > 0, "{lines} lines");
    let task_line: Vec<String> = [TASK_VERB, LISTED_TASK].map(str::to_owned).into();
    for set in 0..1_u32 << LISTABLE.len() {
        let invokes: Vec<&str> = LISTABLE
            .iter()
            .enumerate()
            .filter(|(index, _)| set & (1 << index) != 0)
            .map(|(_, name)| *name)
            .collect();
        let listed = project(&declared, Some(listing(&invokes)));
        let task_plan =
            planned(&task_line, &listed).unwrap_or_else(|error| panic!("{invokes:?}: {error:?}"));
        // a listed task writes the root and grants the writing tools its
        // builtins' own lines do
        let VerbPlan::Run(task) = task_plan.clone() else {
            panic!("{invokes:?}: a listed task falls back");
        };
        let task = inputs_of(*task);
        let (mut writes_root, mut tools) = (false, BTreeMap::new());
        for name in &invokes {
            let Ok(VerbPlan::Run(own)) = planned(&[(*name).to_owned()], &bare) else {
                panic!("{name}: no boxed line of its own");
            };
            let own = inputs_of(*own);
            writes_root |= own.writes_root;
            tools.extend(own.tools);
        }
        assert_eq!(
            (task.writes_root, &task.tools),
            (writes_root, &tools),
            "{invokes:?}: a listed task's box is not its builtins'"
        );
        assert!(joined.take(&task_line, Some(task_plan)), "{invokes:?}");
    }
    let mut shapes: Vec<(Option<String>, Vec<Shape>)> = Vec::new();
    let mut help: Vec<(Option<String>, Shape, &[String])> = Vec::new();
    for (index, (inputs, cli_args)) in joined.inputs.iter().enumerate() {
        let matched: Vec<&Instance> = plain
            .iter()
            .filter(|(_, planned)| planned == inputs)
            .map(|(instance, _)| instance)
            .collect();
        assert!(
            !matched.is_empty(),
            "{cli_args:?}: its box's inputs are no instance of the product the properties \
             hold:\n{inputs:#?}"
        );
        for instance in &matched {
            if let Err(refusal) = BoxPlan::for_run(inputs, &instance.facts(&places)) {
                panic!("{cli_args:?}: refused in {instance:?}: {refusal:?}");
            }
        }
        let shape = (matched[0].writes_root, matched[0].tools, matched[0].git);
        let reaching = joined.reached.iter().filter(|(_, _, at, _)| *at == index);
        for (command, by_help, _, line) in reaching {
            if *by_help {
                help.push((command.clone(), shape, line.as_slice()));
                continue;
            }
            assert!(
                own_shapes(command.as_deref()).contains(&shape),
                "{line:?}: {shape:?}, which isn't among {command:?}'s in `SHAPES`"
            );
            match shapes.iter_mut().find(|(word, _)| word == command) {
                Some((_, each)) if !each.contains(&shape) => each.push(shape),
                Some(_) => {}
                None => shapes.push((command.clone(), vec![shape])),
            }
        }
    }
    let order = |&(writes_root, tools, git): &Shape| {
        let set = ToolSet::ALL.iter().position(|each| *each == tools);
        (writes_root, set, git)
    };
    shapes.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, each) in &mut shapes {
        each.sort_by_key(order);
    }
    let expected: Vec<(Option<String>, Vec<Shape>)> = SHAPES
        .iter()
        .map(|(command, each)| (command.map(str::to_owned), each.to_vec()))
        .collect();
    assert_eq!(shapes, expected);
    // a builtin's help runs under its command's plan, or the CLI's row alone
    let builtins: BTreeSet<&String> = table.builtins.keys().collect();
    for (command, shape, line) in &help {
        let own = own_shapes(command.as_deref()).contains(shape);
        assert!(own || *shape == CLI_ROW, "{line:?}: {shape:?}");
    }
    let helped: BTreeSet<&String> = help
        .iter()
        .filter_map(|(command, ..)| command.as_ref())
        .collect();
    assert!(
        builtins.is_subset(&helped),
        "{:?}",
        builtins.difference(&helped)
    );
}
