use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use gro_runtime::confine::ConfineError;
use gro_runtime::confine::mounts::{MountError, RunMounts};
use gro_runtime::confine::needs::{NeededProgram, RunNeeds};
use gro_runtime::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, GRO_CODE, GrantedFlagDir, PlanRefusal, RootWriter,
    RuleSource, RunWriteDir, RunWriteGrant, ToolWrites,
};
use gro_runtime::confine::run::RunProcesses;
use gro_runtime::confine::tool_dirs::ToolDir;
use gro_runtime::policy::Policy;
use gro_runtime::resolver::InstalledPackage;
use gro_runtime::{BINARY_NAME, RunPins};
use gro_sys::namespace::Refusal;

use super::{
    BoxStartError, FrontEnd, RuleHolder, RunStart, box_inputs, command_home_root,
    net_has_a_process_list, node_builtin_hint,
};
use crate::cli::{FlagDirs, NamedGrant, RunGrant};
use crate::run::Environment;
use crate::verb::entry::BinaryMainPlan;
use crate::verb::fallback::{FallbackPolicy, FallbackReason, KernelLandlock, fallback_note};
use crate::verb::prepass::{
    CommandStart, FallbackGro, ListedTask, NodeGro, PolicyStep, VerbError, VerbFallback,
    floor_fallback, unconfined_spelling,
};
use crate::{EXIT_FAILURE, EXIT_USAGE};

/// An environment of the test's own.
pub(super) struct TestEnvironment(pub(super) Vec<(&'static str, &'static str)>);

impl Environment for TestEnvironment {
    fn var(&self, name: &str) -> Option<OsString> {
        self.0
            .iter()
            .find(|(var, _)| *var == name)
            .map(|(_, value)| OsString::from(value))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.0
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }
}

/// The programs of the grants table `tools` lists, each local, by its
/// name in the run, writing the tool directories listed for it.
fn tools(tools: &[(&str, &[ToolDir])]) -> BTreeMap<String, ToolWrites> {
    tools
        .iter()
        .map(|&(name, dirs)| {
            let tool = ToolWrites {
                name: name.to_owned(),
                tool_dirs: dirs.iter().copied().collect(),
            };
            (format!("node_modules/.bin/{name}"), tool)
        })
        .collect()
}

/// The plan of a run at `/p` that may start a program, granting the
/// grants table's `tools` and `--allow-run-write=` naming `run_writes`,
/// whose write sets a tools' note reads.
fn spawning_plan(tools: BTreeMap<String, ToolWrites>, run_writes: Vec<RunWriteGrant>) -> BoxPlan {
    spawning_plan_with(RunNeeds::default(), tools, run_writes)
}

/// [`spawning_plan`] of a run the program-needs rows `needs` apply to.
fn spawning_plan_with(
    needs: RunNeeds,
    tools: BTreeMap<String, ToolWrites>,
    run_writes: Vec<RunWriteGrant>,
) -> BoxPlan {
    let inputs = BoxInputs {
        root: PathBuf::from("/p"),
        spawns: true,
        tools,
        run_writes,
        needs,
        ..BoxInputs::default()
    };
    BoxPlan::for_run(&inputs, &BoxFacts::default()).unwrap()
}

/// `run`'s grant, which names what it grants.
fn named(run: &RunStart) -> &NamedGrant {
    let RunGrant::Named(grant) = &run.grant else {
        panic!("a run with -A takes no box");
    };
    grant
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

/// A run of `check` at `/p` with the grant flags `flags`, its closure
/// reading `.` and granting git and a local vitest, the policy `policy`
/// and the installed Gro `gro`.
fn run(
    flags: FlagDirs,
    temp: bool,
    policy: FallbackPolicy,
    gro: Option<InstalledPackage>,
) -> RunStart {
    RunStart::from(command_run(flags, temp, policy, gro))
}

/// [`run`] as its pre-pass plans it.
fn command_run(
    flags: FlagDirs,
    temp: bool,
    policy: FallbackPolicy,
    gro: Option<InstalledPackage>,
) -> RunStart<CommandStart> {
    let mut dirs = flags.clone();
    dirs.read.insert(".".to_owned());
    RunStart {
        cli_args: vec!["check".to_owned(), "--watch".to_owned()],
        root: PathBuf::from("/p"),
        cwd: PathBuf::from("/p"),
        grant: RunGrant::Named(NamedGrant {
            env: BTreeSet::new(),
            temp,
            run: set(&["git", "node_modules/.bin/vitest"]),
            run_env: BTreeSet::new(),
            net: BTreeSet::new(),
        }),
        dirs,
        flag_dirs: flags,
        run_writes: BTreeMap::new(),
        may_start: BTreeSet::new(),
        policy,
        policy_file: Policy::default(),
        development: true,
        front: CommandStart {
            written: vec!["check".to_owned(), "--watch".to_owned()],
            grant_flags: Vec::new(),
            writes_root: false,
            tools: tools(&[("vitest", &[ToolDir::Vitest])]),
            declared: set(&["vitest"]),
            programs: BTreeMap::new(),
            gro,
            gro_checkout: false,
            home: None,
            log_level: None,
            version: String::new(),
            listed_task: None,
            policy_step: PolicyStep::Skip,
        },
    }
}

/// The command `run` falls back to on a kernel below the floor, `reason`
/// ([`floor_fallback`]).
fn fallen_back(
    run: &RunStart<CommandStart>,
    reason: &FallbackReason,
) -> Result<VerbFallback, VerbError> {
    floor_fallback(run, &run.front, reason.clone())
}

/// The box's inputs take the grant flags' directories alone, as they
/// resolved, never the closure's, and what git's home is found by from the
/// environment.
#[test]
fn the_box_takes_the_grant_flags_directories_alone() {
    let flags = FlagDirs {
        read: set(&["r"]),
        write: set(&["out"]),
        run_in: BTreeSet::new(),
        run_write: BTreeMap::new(),
    };
    let resolved = [
        (DirFlag::Read, ".", "/p"),
        (DirFlag::Read, "r", "/real/r"),
        (DirFlag::Write, "out", "/p/out"),
    ]
    .map(|(flag, dir, real)| GrantedFlagDir {
        flag,
        dir: dir.to_owned(),
        real: PathBuf::from(real),
    });
    let environment = TestEnvironment(vec![
        ("HOME", "/home/u"),
        ("GIT_CONFIG_GLOBAL", "/g/config"),
    ]);
    let mut run = command_run(flags, true, FallbackPolicy::All, None);
    run.front.programs.insert(
        "node_modules/.bin/vitest".to_owned(),
        gro_runtime::ProgramGrant::Flag {
            forward: Vec::new(),
            unflagged: Vec::new(),
        },
    );
    run.run_writes = BTreeMap::from([
        ("vitest".to_owned(), "node_modules/.bin/vitest".to_owned()),
        (
            "node_modules/.bin/vitest".to_owned(),
            "node_modules/.bin/vitest".to_owned(),
        ),
        ("git".to_owned(), "git".to_owned()),
    ]);
    let run_write = |named: &str, dir: &str, real: &str| RunWriteDir {
        named: named.to_owned(),
        dir: dir.to_owned(),
        real: PathBuf::from(real),
    };
    let run_writes = [
        run_write("git", ".git", "/p/.git"),
        run_write("vitest", "src", "/p/src"),
        run_write("node_modules/.bin/vitest", "out", "/p/out"),
        // a name the pre-pass didn't resolve, which no run reaches
        run_write("x", "y", "/p/y"),
    ];
    let tools = run.front.tools.clone();
    let run = RunStart::from(run);
    let pins = RunPins::default();
    let needs = run.needs(named(&run), &pins);
    let inputs = box_inputs(
        &run,
        named(&run),
        &needs,
        &resolved,
        &run_writes,
        &pins,
        &environment,
    );
    assert_eq!(inputs.flags, resolved[1..]);
    // grouped by the program each name resolved to
    assert_eq!(
        inputs.run_writes,
        [
            RunWriteGrant {
                program: "git".to_owned(),
                dirs: vec![run_writes[0].clone()],
            },
            RunWriteGrant {
                program: "node_modules/.bin/vitest".to_owned(),
                dirs: vec![run_writes[1].clone(), run_writes[2].clone()],
            },
        ]
    );
    assert_eq!(inputs.root, Path::new("/p"));
    assert!(inputs.spawns && inputs.temp && !inputs.writes_root);
    assert_eq!(inputs.tools, tools);
    assert_eq!(inputs.declared, set(&["vitest"]));
    assert_eq!(inputs.home, Some(PathBuf::from("/home/u")));
    assert_eq!(inputs.xdg_config_home, None);
    assert_eq!(inputs.git_config_global, Some(PathBuf::from("/g/config")));
    assert!(inputs.programs.is_empty());
    // a command that may start any program reads what git does, since its
    // tools run git, and nothing cargo does
    let mut no_git = command_run(FlagDirs::default(), false, FallbackPolicy::Command, None);
    if let RunGrant::Named(grant) = &mut no_git.grant {
        grant.run = set(&["node_modules/.bin/vitest"]);
    }
    let no_git = RunStart::from(no_git);
    let needs = no_git.needs(named(&no_git), &pins);
    assert_eq!(needs.reads, [NeededProgram::Git].into());
    assert!(needs.programs.is_empty());
}

/// The kernel's shortfall reads from the floor probe's refusal, and an
/// error reading the status is none.
#[test]
fn the_floor_s_refusal_names_the_kernel_s_landlock() {
    for (error, kernel, text) in [
        (
            ConfineError::NoLandlock { built: false },
            KernelLandlock::Absent,
            "Landlock isn't available here (the kernel has none, or a seccomp filter refuses its \
             calls), which the kernel box needs at ABI 6 (Linux 6.12) or later",
        ),
        (
            ConfineError::NoLandlock { built: true },
            KernelLandlock::Disabled,
            "the kernel's Landlock isn't enabled (it is missing from the boot's lsm= list), \
             which the kernel box needs at ABI 6 (Linux 6.12) or later",
        ),
        (
            ConfineError::LandlockAbi { abi: 5 },
            KernelLandlock::Abi(5),
            "the kernel's Landlock is ABI 5, below the ABI 6 (Linux 6.12) the kernel box needs",
        ),
    ] {
        assert_eq!(KernelLandlock::from_floor_error(&error), Some(kernel));
        assert_eq!(FallbackReason::KernelFloor(kernel).to_string(), text);
    }
    assert_eq!(
        KernelLandlock::from_floor_error(&ConfineError::LandlockPartial),
        None
    );
}

/// A kernel below the floor runs the project's Node gro, saying why, Gro's
/// own checkout's build in the checkout, under `GRO_FALLBACK=all`; under the
/// strict mode, the default, it's refused, naming the variable and the Node
/// gro's command; and with no Node gro it's refused as any fallback is.
#[test]
fn a_kernel_below_the_floor_falls_back_unless_the_policy_refuses() {
    let gro = InstalledPackage {
        root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
        version: Some("1.2.3".to_owned()),
    };
    let reason = FallbackReason::KernelFloor(KernelLandlock::Abi(5));
    let fallback = fallen_back(
        &command_run(
            FlagDirs::default(),
            false,
            FallbackPolicy::All,
            Some(gro.clone()),
        ),
        &reason,
    )
    .unwrap();
    assert_eq!(
        fallback_note(&fallback),
        format!(
            "note: {BINARY_NAME} check runs on the Node gro in node_modules/@fuzdev/gro 1.2.3, \
             which confines nothing, because the kernel's Landlock is ABI 5, below the ABI 6 \
             (Linux 6.12) the kernel box needs"
        )
    );
    let refused = fallen_back(
        &command_run(
            FlagDirs::default(),
            false,
            FallbackPolicy::default(),
            Some(gro.clone()),
        ),
        &reason,
    )
    .unwrap_err();
    assert!(matches!(refused, VerbError::StrictHost { .. }), "{refused}");
    assert_eq!(refused.exit_code(), EXIT_USAGE);
    assert_eq!(
        refused.to_string(),
        format!(
            "{BINARY_NAME} refuses running the project's Node gro, which confines nothing, in the \
             kernel box's place, unless GRO_FALLBACK=all: the kernel's Landlock is ABI 5, below \
             the ABI 6 (Linux 6.12) the kernel box needs. Run node_modules/.bin/gro check --watch \
             for the project's, unconfined"
        )
    );
    let none = fallen_back(
        &command_run(FlagDirs::default(), false, FallbackPolicy::All, None),
        &reason,
    )
    .unwrap_err();
    assert_eq!(none.exit_code(), EXIT_USAGE);
    assert_eq!(
        none.to_string(),
        format!(
            "{BINARY_NAME} check runs on the Node gro, because the kernel's Landlock is ABI 5, \
             below the ABI 6 (Linux 6.12) the kernel box needs, and this project installs none: npm i \
             -D @fuzdev/gro"
        )
    );
    // no Node gro to name, strict or not
    let strict_none = fallen_back(
        &command_run(FlagDirs::default(), false, FallbackPolicy::default(), None),
        &reason,
    )
    .unwrap_err();
    assert!(
        matches!(strict_none, VerbError::StrictHost { .. }),
        "{strict_none}"
    );
    assert_eq!(
        strict_none.to_string(),
        format!(
            "{BINARY_NAME} refuses running a Node gro, which confines nothing, in the kernel box's \
             place, unless GRO_FALLBACK=all: the kernel's Landlock is ABI 5, below the ABI 6 \
             (Linux 6.12) the kernel box needs, and this project installs none: npm i -D \
             @fuzdev/gro"
        )
    );
    // where it names the command line, a flag whose list would print whole is refused first
    let refused_of = |cli_args: &[&str], gro: Option<InstalledPackage>| {
        let mut run = command_run(FlagDirs::default(), false, FallbackPolicy::default(), gro);
        run.cli_args = cli_args.iter().map(|&arg| arg.to_owned()).collect();
        fallen_back(&run, &reason).unwrap_err()
    };
    let bare = ["check", "--watch", "--allow-net", "https://u:pw@x/"];
    let listed = refused_of(&bare, Some(gro.clone()));
    assert_eq!(listed.exit_code(), EXIT_USAGE);
    assert_eq!(
        listed.to_string(),
        "--allow-net takes a list after `=`, like --allow-net=example.com: --allow-net"
    );
    assert_eq!(refused_of(&bare, None).to_string(), strict_none.to_string());
    for cli_args in [
        &["check", "--", "--allow-net", "a"][..],
        &["run", "x.ts", "--allow-net", "a"],
    ] {
        let forwarded = refused_of(cli_args, Some(gro.clone()));
        assert!(
            matches!(forwarded, VerbError::StrictHost { .. }),
            "{forwarded}"
        );
    }
    // Gro's own checkout names its CLI
    let strict_checkout = fallen_back(&checkout_run(FallbackPolicy::Command), &reason).unwrap_err();
    assert_eq!(
        strict_checkout.to_string(),
        format!(
            "{BINARY_NAME} refuses running the project's Node gro, which confines nothing, in the \
             kernel box's place, unless GRO_FALLBACK=all: the kernel's Landlock is ABI 5, below \
             the ABI 6 (Linux 6.12) the kernel box needs. Run ./dist/src/gro.js check --watch for \
             the project's, unconfined"
        )
    );
    // and runs its own build
    let checkout = fallen_back(&checkout_run(FallbackPolicy::All), &reason).unwrap();
    assert_eq!(checkout.gro, FallbackGro::Checkout(PathBuf::from("/p")));
    assert_eq!(
        fallback_note(&checkout),
        format!(
            "note: {BINARY_NAME} check runs on the Node gro in ./dist, this checkout's own build, \
             which confines nothing, because the kernel's Landlock is ABI 5, below the ABI 6 \
             (Linux 6.12) the kernel box needs"
        )
    );
}

/// A run of `check --watch` in Gro's own checkout, which installs no Gro,
/// under `policy`.
fn checkout_run(policy: FallbackPolicy) -> RunStart<CommandStart> {
    let mut start = command_run(FlagDirs::default(), false, policy, None);
    start.front.gro_checkout = true;
    start
}

/// The plan a command's entry hands Gro is the run's: `HOME` and the log
/// level as read, the command line as a message names it, its grant flags
/// as written, in order, its command on
/// the project's Node gro, `null` where it has none, whether the policy
/// file is diffed, and the listed task; its module cache waits for the
/// box's plan.
#[test]
fn the_binary_main_plan_is_the_run_s() {
    let mut start = checkout_run(FallbackPolicy::All);
    let command = &mut start.front;
    command.home = Some("/home/u".to_owned());
    command.log_level = Some("warn".to_owned());
    command.version = "1.2.3".to_owned();
    command.listed_task = Some(ListedTask {
        entry: "src/a.task.ts".to_owned(),
        invokes: vec!["gen".to_owned()],
    });
    command.policy_step = PolicyStep::Diff;
    command.grant_flags = vec!["--allow-read=src".to_owned(), "--allow-env=B".to_owned()];
    let listed = ListedTask {
        entry: "src/a.task.ts".to_owned(),
        invokes: vec!["gen".to_owned()],
    };
    assert_eq!(
        start.front.binary_main_plan(&start.cli_args),
        BinaryMainPlan {
            home: Some("/home/u"),
            log_level: Some("warn"),
            version: "1.2.3",
            cli_name: BINARY_NAME,
            command_line: format!("{BINARY_NAME} check"),
            grant_flags: &["--allow-read=src".to_owned(), "--allow-env=B".to_owned()],
            node_command: Some("./dist/src/gro.js check --watch".to_owned()),
            vitest_module_cache: None,
            diffs_policy: true,
            listed_task: Some(&listed),
        }
    );
    let command = &mut start.front;
    command.gro = Some(InstalledPackage {
        root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
        version: Some("1.2.3".to_owned()),
    });
    command.policy_step = PolicyStep::Skip;
    assert_eq!(start.front.node_gro(), NodeGro::Installed);
    let plan = start.front.binary_main_plan(&start.cli_args);
    assert_eq!(
        plan.node_command.as_deref(),
        Some("node_modules/.bin/gro check --watch")
    );
    assert!(!plan.diffs_policy);
    let command = &mut start.front;
    command.gro = None;
    command.gro_checkout = false;
    assert_eq!(start.front.node_gro(), NodeGro::Absent);
    assert_eq!(
        start.front.binary_main_plan(&start.cli_args).node_command,
        None
    );
}

/// A refusal's fix names the listed task's entry to drop only where the
/// project has a Node gro to fall back to, installed or Gro's own
/// checkout's; with none, whose fallback is refused, it names none.
#[test]
fn a_listed_task_s_fix_drops_its_entry_only_with_a_node_gro() {
    let listed = ListedTask {
        entry: "src/a.task.ts".to_owned(),
        invokes: Vec::new(),
    };
    let mut none = command_run(FlagDirs::default(), false, FallbackPolicy::All, None);
    assert_eq!(none.front.unlisted_fallback(), None);
    none.front.listed_task = Some(listed.clone());
    assert_eq!(none.front.node_gro(), NodeGro::Absent);
    assert_eq!(none.front.unlisted_fallback(), None);
    let mut checkout = checkout_run(FallbackPolicy::All);
    checkout.front.listed_task = Some(listed.clone());
    assert_eq!(checkout.front.unlisted_fallback(), Some(&listed));
    let mut installed = command_run(
        FlagDirs::default(),
        false,
        FallbackPolicy::All,
        Some(InstalledPackage {
            root: PathBuf::from("/p/node_modules/@fuzdev/gro"),
            version: Some("1.2.3".to_owned()),
        }),
    );
    installed.front.listed_task = Some(listed.clone());
    assert_eq!(installed.front.unlisted_fallback(), Some(&listed));
}

/// The hint after a refused Node built-in names the command on the
/// project's Node gro, or says the project installs none.
#[test]
fn the_node_builtin_hint_names_the_project_s_node_gro() {
    let cli_args = ["gen".to_owned(), "src/a b".to_owned(), "--check".to_owned()];
    let hint = "hint: a Node built-in's import was refused in this run; the Node gro runs it, \
                unconfined";
    assert_eq!(
        node_builtin_hint(NodeGro::Installed, &cli_args),
        format!("{hint}: node_modules/.bin/gro gen 'src/a b' --check")
    );
    assert_eq!(
        node_builtin_hint(NodeGro::Checkout, &cli_args),
        format!("{hint}: ./dist/src/gro.js gen 'src/a b' --check")
    );
    assert_eq!(
        node_builtin_hint(NodeGro::Absent, &cli_args),
        format!("{hint}, and this project installs none: npm i -D @fuzdev/gro")
    );
}

/// The refusals before the box: `-A` names the Node gro's command, a build
/// with no snapshot says how to build one, and a refusal of the plan prints
/// its paths escaped.
#[test]
fn the_refusals_before_the_box_print_their_texts_and_codes() {
    let unconfined = BoxStartError::Unconfined {
        cli_args: vec!["check".to_owned(), "a b".to_owned()],
        node_gro: NodeGro::Installed,
    };
    assert_eq!(unconfined.exit_code(), EXIT_USAGE);
    assert_eq!(
        unconfined.to_string(),
        format!(
            "-A would run a command of Gro's unconfined, and {BINARY_NAME} runs each in a kernel box: \
             the project's Node gro is the unconfined spelling (node_modules/.bin/gro check 'a b')"
        )
    );
    let unconfined = |node_gro| {
        BoxStartError::Unconfined {
            cli_args: vec!["check".to_owned()],
            node_gro,
        }
        .to_string()
    };
    assert_eq!(
        unconfined(NodeGro::Checkout),
        format!(
            "-A would run a command of Gro's unconfined, and {BINARY_NAME} runs each in a kernel box: \
             the project's Node gro is the unconfined spelling (./dist/src/gro.js check)"
        )
    );
    assert_eq!(
        unconfined(NodeGro::Absent),
        format!(
            "-A would run a command of Gro's unconfined, and {BINARY_NAME} runs each in a kernel box: \
             the Node gro is the unconfined spelling, and this project installs none: npm i -D \
             @fuzdev/gro"
        )
    );
    let unbuilt = BoxStartError::NoSnapshot {
        command: Some("check".to_owned()),
    };
    assert_eq!(unbuilt.exit_code(), EXIT_FAILURE);
    assert_eq!(
        unbuilt.to_string(),
        format!(
            "{BINARY_NAME} check runs in a kernel box, which starts only from a startup snapshot \
             embedded in the binary, and this build has none: started from source, the runtime \
             reads its JS from the build tree, outside the box. Build {BINARY_NAME} with its \
             snapshot: cargo xtask build"
        )
    );
    // a grant that reaches `/proc`, by a command's front end and by a file's
    let reaches = |cause, unconfined: &str| BoxStartError::ProcGrant {
        grant: "--allow-read=/proc\u{1b}".to_owned(),
        cause,
        unconfined: unconfined.to_owned(),
    };
    let refused = reaches(
        Some(Refusal::Proc),
        &unconfined_spelling(NodeGro::Installed, &["gen".to_owned()]),
    );
    assert_eq!(refused.exit_code(), EXIT_USAGE);
    assert_eq!(
        refused.to_string(),
        "--allow-read=/proc\\u{1b} reaches /proc, which needs a process list of the run's own, and \
         this machine refuses one (a new /proc is refused, as in a container that masks its own): \
         the project's Node gro is the unconfined spelling (node_modules/.bin/gro gen)"
    );
    assert_eq!(
        reaches(None, "-A").to_string(),
        "--allow-read=/proc\\u{1b} reaches /proc, which needs a process list of the run's own, and \
         it came to lead there as the run started: -A"
    );
    let planted = BoxStartError::Plan {
        refusal: PlanRefusal::NodeModulesLink {
            real: PathBuf::from("/h/.ssh\u{1b}[2J"),
        },
        named: format!("{BINARY_NAME} check"),
        realm: GRO_CODE,
    };
    assert_eq!(planted.exit_code(), EXIT_USAGE);
    let text = planted.to_string();
    assert!(text.contains("/h/.ssh\\u{1b}[2J"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    // the corner's refusal names the command that writes the project, or
    // the flag that does, escaped
    let corner = |command: Option<&str>, cause| BoxStartError::Plan {
        refusal: PlanRefusal::RealmWritesProgramDir {
            program: "svelte-kit".to_owned(),
            dir: ".git\u{1b}[2J".to_owned(),
            cause,
        },
        named: crate::verb::prepass::command_line(command),
        realm: GRO_CODE,
    };
    let closure = corner(Some("gen"), RootWriter::Closure);
    assert_eq!(closure.exit_code(), EXIT_USAGE);
    assert_eq!(
        closure.to_string(),
        format!(
            "--allow-run-write=svelte-kit:.git\\u{{1b}}[2J would let Gro's own code write \
             .git\\u{{1b}}[2J as well, since {BINARY_NAME} gen writes the project and only the \
             kernel box keeps it out of .git, node_modules, and the dot-entries: add \
             --allow-write=.git\\u{{1b}}[2J to grant it to both"
        )
    );
    assert_eq!(
        corner(Some("test"), RootWriter::Flag("./".to_owned())).to_string(),
        "--allow-run-write=svelte-kit:.git\\u{1b}[2J would let Gro's own code write \
         .git\\u{1b}[2J as well, since --allow-write=./ lets Gro's own code write the project \
         and only the kernel box keeps it out of .git, node_modules, and the dot-entries: add \
         --allow-write=.git\\u{1b}[2J to grant it to both"
    );
    for stdio in [
        ConfineError::StdioSocket { fds: vec![0] },
        ConfineError::StdioDirectory { fds: vec![0] },
    ] {
        assert_eq!(BoxStartError::Confine(stdio).exit_code(), EXIT_USAGE);
    }
    let threads = BoxStartError::Confine(ConfineError::Threads(gro_runtime::confine::Threads {
        count: 2,
        first_step: false,
    }));
    assert_eq!(threads.exit_code(), EXIT_FAILURE);
}

/// Every path planted where the box opens a rule or makes a tool
/// directory, which the project or the command line holds, exits 2, as do
/// the refusals the caller fixes; a step that fails exits 1.
#[test]
fn a_planted_path_exits_2_and_a_failed_step_1() {
    use gro_runtime::confine::rules::RuleError;
    use gro_runtime::confine::run::RunStepError;
    use gro_runtime::confine::tool_dirs::ToolDirError;

    let path = || PathBuf::from("/p/x");
    let io = || std::io::Error::other("x");
    let unclonable = |at: &str| MountError::Clone {
        path: PathBuf::from(at),
        source: io(),
    };
    let usage = [
        BoxStartError::Unconfined {
            cli_args: Vec::new(),
            node_gro: NodeGro::Absent,
        },
        BoxStartError::Confine(ConfineError::StdioSocket { fds: vec![0] }),
        BoxStartError::Confine(ConfineError::StdioDirectory { fds: vec![0] }),
        BoxStartError::Plan {
            refusal: PlanRefusal::WriteAboveRoot {
                program: None,
                dir: "..".to_owned(),
                real: PathBuf::from("/"),
            },
            named: BINARY_NAME.to_owned(),
            realm: GRO_CODE,
        },
        BoxStartError::Plan {
            refusal: PlanRefusal::WritesFilesystemRoot,
            named: BINARY_NAME.to_owned(),
            realm: GRO_CODE,
        },
        BoxStartError::TempInProject {
            path: path(),
            variable: Some("TMPDIR"),
        },
        BoxStartError::TempHeldByRule {
            path: path(),
            rule: PathBuf::from("/"),
            holder: RuleHolder::Flag(DirFlag::Read),
            variable: Some("TMPDIR"),
        },
        BoxStartError::ToolDir(ToolDirError::NotADirectory { path: path() }),
        BoxStartError::ToolDir(ToolDirError::Symlink { path: path() }),
        BoxStartError::Rule(RuleError::Symlink { path: path() }),
        BoxStartError::Rule(RuleError::Escapes { path: path() }),
        BoxStartError::Rule(RuleError::NotReal {
            path: path(),
            opened: path(),
        }),
    ];
    for error in usage {
        assert_eq!(error.exit_code(), EXIT_USAGE, "{error}");
    }
    let failure = [
        BoxStartError::NoSnapshot { command: None },
        BoxStartError::Confine(ConfineError::LandlockPartial),
        BoxStartError::Step(RunStepError::Descriptors(io())),
        BoxStartError::TempDir {
            path: path(),
            source: io(),
        },
        BoxStartError::Facts {
            root: path(),
            source: io(),
        },
        BoxStartError::ToolDir(ToolDirError::Make {
            path: path(),
            source: io(),
        }),
        BoxStartError::Rule(RuleError::Missing { path: path() }),
        BoxStartError::Rule(RuleError::Open {
            path: path(),
            source: io(),
        }),
        BoxStartError::Rule(RuleError::NoPrivateDir { path: path() }),
        BoxStartError::Mount(MountError::Root(io())),
        BoxStartError::Mount(unclonable("/p/x")),
        BoxStartError::Environment {
            name: "TMPDIR",
            source: io(),
        },
        BoxStartError::ChildSignal(io()),
        BoxStartError::Thread(io()),
    ];
    for error in failure {
        assert_eq!(error.exit_code(), EXIT_FAILURE, "{error}");
    }
    // a path's own bytes print escaped, the kernel's error once
    assert_eq!(
        BoxStartError::Mount(unclonable("/p/x\u{1b}[2J")).to_string(),
        "the kernel box can't clone the mounts at /p/x\\u{1b}[2J for the run (open_tree): x"
    );
    let inside = BoxStartError::TempInProject {
        path: PathBuf::from("/p/src\u{1b}[2J"),
        variable: Some("TMP"),
    };
    let text = inside.to_string();
    assert!(
        text.contains("/p/src\\u{1b}[2J is inside the project"),
        "{text}"
    );
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(text.ends_with(": point TMP outside the project"), "{text}");
    let default = BoxStartError::TempInProject {
        path: PathBuf::from("/tmp"),
        variable: None,
    };
    assert!(
        default
            .to_string()
            .ends_with(": it's the default, so set TMPDIR outside the project"),
        "{default}"
    );
}

/// A rule as the wall texts read it.
fn wall(path: &str, source: RuleSource, writes: bool) -> super::walls::WallRule {
    super::walls::WallRule {
        path: PathBuf::from(path),
        source,
        writes,
    }
}

/// The wall texts are built from the rules: the top-level entries
/// summarized, tool and flag directories named and escaped, the private
/// directory last; `.git` and `node_modules` left out of what stays
/// read-only where a write rule covers them, `node_modules` naming its tool
/// directories only where there are some; and the cause added only to a
/// path no write rule holds.
#[test]
fn the_wall_texts_follow_the_rules() {
    use gro_runtime::confine::run::RunNetwork;

    let generating = RunStart {
        cli_args: vec!["gen".to_owned()],
        ..run(FlagDirs::default(), false, FallbackPolicy::All, None)
    };
    let mut check = run(FlagDirs::default(), false, FallbackPolicy::All, None);
    check.may_start = set(&["git", "vitest"]);
    let writing = [
        wall("/p", RuleSource::Project, false),
        wall("/p/src", RuleSource::Entry, true),
        wall("/p/package.json", RuleSource::Entry, true),
        wall("/p/node_modules", RuleSource::NodeModules, false),
        wall(
            "/p/.svelte-kit",
            RuleSource::ToolDir(ToolDir::SvelteKit),
            true,
        ),
        wall(
            "/p/node_modules/.vite/vitest",
            RuleSource::ToolDir(ToolDir::Vitest),
            true,
        ),
        wall("/dev/null", RuleSource::Device, true),
        wall("/tmp/gro-1-2", RuleSource::PrivateTemp, true),
    ];
    let cause = super::walls::denied_write_cause(&generating, &writing, true, true);
    assert_eq!(
        cause.cause,
        format!(
            "the run's kernel box lets {BINARY_NAME} gen write only to the top-level entries the \
             project had as it started (but .git, node_modules, the dot-entries, symlinks, \
             hard-linked files, gro.policy.json), .svelte-kit, node_modules/.vite/vitest, and a \
             temporary directory of the run's; .git, node_modules but its tool directories, the \
             other dot-entries, gro.policy.json, and a new top-level entry stay read-only"
        )
    );
    // a project with no policy file, and one whose run's own code writes no
    // root, where every top-level file is read-only to it: none named
    for (writes_root, policy_skipped) in [(true, false), (false, true)] {
        let cause =
            super::walls::denied_write_cause(&generating, &writing, writes_root, policy_skipped);
        assert!(
            cause.cause.ends_with(
                "; .git, node_modules but its tool directories, the other dot-entries, and a new \
                 top-level entry stay read-only"
            ),
            "{writes_root} {policy_skipped}: {}",
            cause.cause
        );
    }
    assert_eq!(
        cause.writable,
        [
            "/p/src",
            "/p/package.json",
            "/p/.svelte-kit",
            "/p/node_modules/.vite/vitest",
            "/dev/null",
            "/tmp/gro-1-2"
        ]
        .map(PathBuf::from)
    );
    // check mode, a linked node_modules with no tool directory there: each
    // program names only its own of the tool directories the box made
    let checking = [
        wall("/p", RuleSource::Project, false),
        wall("/o/node_modules", RuleSource::NodeModules, false),
        wall(
            "/p/.svelte-kit",
            RuleSource::ToolDir(ToolDir::SvelteKit),
            true,
        ),
        wall("/tmp/gro-1-2", RuleSource::PrivateTemp, true),
    ];
    let table = spawning_plan(
        tools(&[
            ("svelte-kit", &[ToolDir::SvelteKit, ToolDir::App]),
            ("vitest", &[ToolDir::SvelteKitDev, ToolDir::SvelteKitTypes]),
        ]),
        Vec::new(),
    );
    assert_eq!(
        super::walls::walls_note(
            &check,
            &checking,
            &table,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        ),
        format!(
            "note: a tool the run started ended other than by exiting 0, which may be its own \
             failure and not a wall; {BINARY_NAME} check's tools each ran in a kernel box of \
             their own inside the \
             run's, which lets them reach no network but the run's own loopback, write only to \
             a temporary directory of their own and to their own directories (svelte-kit: \
             .svelte-kit), and run only the system's programs, the programs the run grants, and \
             what node_modules and their temporary directory hold: a tool that hits a wall fails \
             with EROFS (\"Read-only file system\") for a write anywhere else (ENOENT from Node's \
             recursive mkdir), or with EACCES, EXDEV, EPERM, or ENOSYS, or finds no network \
             (ENETUNREACH, or EAI_AGAIN for a host name); \
             --allow-run-write=<program>:<dirs> lets one of them (git or vitest) write more, \
             --allow-read=, --allow-run=, and --allow-run-in= widen every box, --allow-write= \
             widens only what Gro's own code writes, and --allow-net= only what it reaches"
        )
    );
    // write flags naming .git and the linked node_modules's checkout, and
    // a name the terminal would read
    let flagged = [
        wall("/p", RuleSource::Project, false),
        wall("/o/node_modules", RuleSource::NodeModules, false),
        wall("/p/.git", RuleSource::Flag(DirFlag::Write), true),
        wall("/o", RuleSource::Flag(DirFlag::Write), true),
        wall("/p/out\u{1b}[2J", RuleSource::Flag(DirFlag::Write), true),
    ];
    let cause = super::walls::denied_write_cause(&generating, &flagged, false, false);
    assert_eq!(
        cause.cause,
        format!(
            "the run's kernel box lets {BINARY_NAME} gen write only to .git, /o, and \
             out\\u{{1b}}[2J; the other dot-entries and a new top-level entry stay read-only"
        )
    );
    // a program's write rules, and the entries only a program's names the
    // root for: the tools' note names them for the program each is for,
    // a program of the table's beside its own tool directories, one its
    // flag names too named once, and never a write flag's; the realm's cause leaves them out, though the kernel
    // lets the run write there, and they cover nothing it keeps read-only
    let programs = [
        wall("/p", RuleSource::Project, false),
        wall("/p/src", RuleSource::Entry, true),
        wall("/p/.git", RuleSource::RunWrite(0), true),
        wall("/p/node_modules", RuleSource::RunWrite(1), true),
        wall("/o", RuleSource::RunWrite(1), true),
        wall("/p/lib", RuleSource::RunWrite(2), true),
        wall(
            "/p/.svelte-kit/generated/dev",
            RuleSource::RunWrite(2),
            true,
        ),
        wall("/p/out", RuleSource::Flag(DirFlag::Write), true),
        wall(
            "/p/.svelte-kit",
            RuleSource::ToolDir(ToolDir::SvelteKit),
            true,
        ),
        wall(
            "/p/.svelte-kit/generated/dev",
            RuleSource::ToolDir(ToolDir::SvelteKitDev),
            true,
        ),
        wall("/tmp/gro-1-2", RuleSource::PrivateTemp, true),
    ];
    let run_write = |program: &str, named: &str, dirs: &[&str]| RunWriteGrant {
        program: program.to_owned(),
        dirs: dirs
            .iter()
            .map(|dir| RunWriteDir {
                named: named.to_owned(),
                dir: (*dir).to_owned(),
                real: PathBuf::from(dir),
            })
            .collect(),
    };
    let named = spawning_plan(
        tools(&[
            ("svelte-kit", &[ToolDir::SvelteKit]),
            ("vitest", &[ToolDir::SvelteKitDev, ToolDir::Vitest]),
        ]),
        vec![
            run_write("git", "git", &["/p", "/p/.git"]),
            run_write(
                "vi\u{1b}[2Jtest",
                "vi\u{1b}[2Jtest",
                &["/p/node_modules", "/o"],
            ),
            run_write(
                "node_modules/.bin/vitest",
                "vitest",
                &["/p/lib", "/p/.svelte-kit/generated/dev"],
            ),
        ],
    );
    let cause = super::walls::denied_write_cause(&check, &programs, false, true);
    assert_eq!(
        cause.cause,
        format!(
            "the run's kernel box lets {BINARY_NAME} check write only to out, .svelte-kit, \
             .svelte-kit/generated/dev, and a temporary directory of the run's; .git, \
             node_modules, the other dot-entries, and a new top-level entry stay read-only"
        )
    );
    assert_eq!(
        cause.writable,
        [
            "/p/src",
            "/p/.git",
            "/p/node_modules",
            "/o",
            "/p/lib",
            "/p/.svelte-kit/generated/dev",
            "/p/out",
            "/p/.svelte-kit",
            "/p/.svelte-kit/generated/dev",
            "/tmp/gro-1-2"
        ]
        .map(PathBuf::from)
    );
    // the entries are the realm's where it writes the root
    assert!(
        super::walls::denied_write_cause(&check, &programs, true, false)
            .cause
            .contains("write only to the top-level entries the project had as it started"),
    );
    assert_eq!(
        super::walls::walls_note(
            &check,
            &programs,
            &named,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        ),
        format!(
            "note: a tool the run started ended other than by exiting 0, which may be its own \
             failure and not a wall; {BINARY_NAME} check's tools each ran in a kernel box of \
             their own inside the \
             run's, which lets them reach no network but the run's own loopback, write only to \
             a temporary directory of their own and to their own directories (git: the \
             top-level entries the project had as it started (but .git, node_modules, the \
             dot-entries, symlinks, hard-linked files, gro.policy.json), .git; svelte-kit: \
             .svelte-kit; vi\\u{{1b}}[2Jtest: node_modules, /o; vitest: \
             .svelte-kit/generated/dev, lib), and run only the system's programs, the \
             programs the run grants, and what their temporary directory holds: a tool that \
             hits a wall fails with EROFS (\"Read-only file system\") for a write anywhere else \
             (ENOENT from Node's recursive mkdir), or with EACCES, EXDEV, EPERM, or ENOSYS, or \
             finds no network \
             (ENETUNREACH, or EAI_AGAIN for a host name); --allow-run-write=<program>:<dirs> \
             lets one of them (git or vitest) write more, --allow-read=, --allow-run=, and \
             --allow-run-in= widen every box, --allow-write= widens only what Gro's own code \
             writes, and --allow-net= only what it reaches"
        )
    );
    // a lone program, and none
    let mut alone = check.clone();
    alone.may_start = set(&["vitest"]);
    assert!(
        super::walls::walls_note(
            &alone,
            &checking,
            &table,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        )
        .contains("lets one of them (vitest) write more"),
    );
    alone.may_start = set(&["eslint", "git", "vitest"]);
    assert!(
        super::walls::walls_note(
            &alone,
            &checking,
            &table,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        )
        .contains("lets one of them (eslint, git, or vitest) write more"),
    );
    // only programs found beneath an exec root, which no name reaches and
    // which write nothing of their own
    alone.may_start = BTreeSet::new();
    let found = spawning_plan(BTreeMap::new(), Vec::new());
    assert_eq!(
        super::walls::walls_note(
            &alone,
            &checking,
            &found,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        ),
        format!(
            "note: a tool the run started ended other than by exiting 0, which may be its own \
             failure and not a wall; {BINARY_NAME} check's tools each ran in a kernel box of \
             their own inside the \
             run's, which lets them reach no network but the run's own loopback, write only to \
             a temporary directory of their own, and run only the system's programs, the \
             programs the run grants, and what node_modules and their temporary directory hold: \
             a tool that hits a wall fails with EROFS (\"Read-only file system\") for a write \
             anywhere else (ENOENT from Node's recursive mkdir), or with EACCES, EXDEV, EPERM, or \
             ENOSYS, or finds no network (ENETUNREACH, or EAI_AGAIN for a host name); \
             --allow-read=, --allow-run=, and --allow-run-in= widen every box, \
             --allow-write= widens only what Gro's own code writes, and --allow-net= only what it reaches"
        )
    );
    let inet = super::walls::walls_note(
        &check,
        &[wall("/p", RuleSource::Project, false)],
        &found,
        &RunNetwork::InetRefused {
            cause: Refusal::Filtered,
            errno: None,
        },
        RunMounts::Host,
    );
    // the host's network refuses the socket itself, with EPERM, so no
    // ENETUNREACH is named, and a lookup finds no resolver
    assert!(
        inet.contains(
            "which lets them reach no network, write nothing, and run only the system's \
             programs and the programs the run grants: a tool that hits a wall fails with \
             EACCES, EXDEV, EPERM, or ENOSYS, or finds no network (EAI_AGAIN for a host name); \
             --allow-run-write="
        ),
        "{inet}"
    );
    assert_eq!(
        super::walls::walls_note(
            &check,
            &[wall("/p", RuleSource::Project, false)],
            &found,
            &RunNetwork::Host,
            RunMounts::Host
        ),
        inet
    );
    // in mounts of the run's own a write elsewhere is refused by its mount
    // first, which an errno alone reads as a fault of the disk
    assert_eq!(
        super::walls::walls_note(
            &check,
            &[wall("/p", RuleSource::Project, false)],
            &found,
            &RunNetwork::Host,
            RunMounts::ReadOnly
        ),
        inet.replace(
            "fails with EACCES, ",
            "fails with EROFS (\"Read-only file system\") for a write anywhere else (ENOENT from \
             Node's recursive mkdir), or with EACCES, "
        )
    );
    // what the tools may run follows the rules that execute: a linked
    // package's as node_modules's, and the directories --allow-run-in= names
    let running = [
        wall("/p", RuleSource::Project, false),
        wall("/l/pkg", RuleSource::Linked, false),
        wall("/p/tools", RuleSource::Flag(DirFlag::RunIn), false),
        wall("/tmp/gro-1-2", RuleSource::PrivateTemp, true),
    ];
    let note = super::walls::walls_note(
        &alone,
        &running,
        &found,
        &RunNetwork::Namespace,
        RunMounts::ReadOnly,
    );
    assert!(
        note.contains(
            ", and run only the system's programs, the programs the run grants, and what \
             node_modules, their temporary directory, and the directories --allow-run-in= names \
             hold: a tool"
        ),
        "{note}"
    );
    let note = super::walls::walls_note(
        &alone,
        &running[2..3],
        &found,
        &RunNetwork::Namespace,
        RunMounts::ReadOnly,
    );
    assert!(
        note.contains(
            ", and run only the system's programs, the programs the run grants, and what the \
             directories --allow-run-in= names hold: a tool"
        ),
        "{note}"
    );
}

/// A temporary directory lies in the project by its text, or by its
/// identity up its ancestors where another path names the project (here
/// `/proc/self/root`, as a bind mount would), and not otherwise.
#[test]
fn a_temporary_directory_lies_in_the_project_by_text_or_identity() {
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("gro_cli_lies_in_{}", std::process::id()));
    let root = base.join("project");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(base.join("outside")).unwrap();
    let other_name = Path::new("/proc/self/root").join(root.strip_prefix("/").unwrap());
    let cases = [
        (root.join("src"), true),
        (root.clone(), true),
        (other_name.join("src"), true),
        (base.join("outside"), false),
        (base.clone(), false),
    ];
    let found: Vec<bool> = cases
        .iter()
        .map(|(path, _)| super::lies_in(path, &root))
        .collect();
    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(found, cases.map(|(_, expected)| expected));
}

/// A `node_modules` the box follows to another checkout's is read by the
/// realm as the link's own path, `<root>/node_modules`, its directory the
/// link's target, and never written; a read flag already granted as that
/// path keeps its grant, and a target that can't be looked at grants
/// nothing.
#[test]
fn a_linked_node_modules_is_read_through_its_link() {
    use gro_runtime::file_id::FileId;
    use gro_runtime::{FsGrant, GrantedDir};

    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("gro_cli_read_through_link_{}", std::process::id()));
    let root = base.join("project");
    let target = base.join("other").join("node_modules");
    let flagged = base.join("flagged");
    for dir in [&root, &target, &flagged] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let granted = |dir: &Path| GrantedDir {
        real: dir.to_owned(),
        id: FileId::of(&std::fs::metadata(dir).unwrap()),
    };
    let link = root.join("node_modules");
    let written = BTreeMap::from([(base.join("out"), granted(&flagged))]);

    let mut fs = FsGrant {
        write: written.clone(),
        ..FsGrant::default()
    };
    let linked = super::read_through_link(&mut fs, &root, &target).map(|()| fs);
    let mut read_flag = FsGrant {
        read: BTreeMap::from([(link.clone(), granted(&flagged))]),
        ..FsGrant::default()
    };
    let kept = super::read_through_link(&mut read_flag, &root, &target).map(|()| read_flag);
    let mut nothing = FsGrant::default();
    let missing = super::read_through_link(&mut nothing, &root, &base.join("gone"));
    let expected = granted(&target);
    let flag = granted(&flagged);
    std::fs::remove_dir_all(&base).unwrap();

    let linked = linked.unwrap();
    assert_eq!(linked.write, written, "the realm writes through the link");
    assert_eq!(
        linked.read,
        BTreeMap::from([(link.clone(), expected)]),
        "the realm reads the link as its own path, its directory the target"
    );
    assert!(!linked.temp);
    assert_eq!(
        kept.unwrap().read,
        BTreeMap::from([(link, flag)]),
        "a read flag on the link keeps its grant"
    );
    assert!(missing.is_err());
    assert_eq!(nothing, FsGrant::default());
}

/// A rule holding the temporary directory is refused naming it: a flag by
/// its spelling and the fix of narrowing it, any other rule by its path,
/// and the variable to move, or `TMPDIR` for the default; each path
/// escaped.
#[test]
fn a_rule_holding_the_temporary_directory_names_its_fix() {
    let held = |rule: &str, holder, variable| {
        BoxStartError::TempHeldByRule {
            path: PathBuf::from("/tmp\u{1b}[2J"),
            rule: PathBuf::from(rule),
            holder,
            variable,
        }
        .to_string()
    };
    assert_eq!(
        held("/", RuleHolder::Flag(DirFlag::RunIn), Some("TMP")),
        "the kernel box makes the run's private directory in the OS's temporary directory, \
         /tmp\\u{1b}[2J, and --allow-run-in=/ holds it, so every program the run starts could \
         read the others' temporary directories there: narrow --allow-run-in to a directory \
         that doesn't hold /tmp\\u{1b}[2J, or point TMP elsewhere"
    );
    assert_eq!(
        held(
            "/tmp",
            RuleHolder::RunWrite {
                program: "vitest\u{1b}".to_owned()
            },
            Some("TMPDIR")
        ),
        "the kernel box makes the run's private directory in the OS's temporary directory, \
         /tmp\\u{1b}[2J, and --allow-run-write=vitest\\u{1b}:/tmp holds it, so vitest\\u{1b} \
         could read every other program's temporary directory there: narrow vitest\\u{1b}'s \
         directories to ones that don't hold /tmp\\u{1b}[2J, or point TMPDIR elsewhere"
    );
    assert_eq!(
        held("/usr", RuleHolder::Rule, None),
        "the kernel box makes the run's private directory in the OS's temporary directory, \
         /tmp\\u{1b}[2J, and the box's rule on /usr, which every program the run starts reads, \
         holds it, so each could read the others' temporary directories there: it's the \
         default, so set TMPDIR elsewhere"
    );
}

/// A box that fails to go up says the failure's cause once: the wrapped
/// error's message holds it already, so the variant names no source for the
/// box's start to print again.
#[test]
fn a_box_that_fails_to_go_up_says_its_cause_once() {
    use gro_runtime::confine::seccomp::tree::TreeError;

    assert_eq!(
        BoxStartError::Confine(ConfineError::Denylist(TreeError::Twice { nr: 1 })).to_string(),
        "failed to assemble the run's seccomp denylist: the call number 1 is classified twice"
    );
}

/// A program's write directory holding the temporary directory is named by
/// the spelling of the flag that named that directory, where two flags
/// name one program two ways, not by the program's first.
#[test]
fn a_held_temporary_directory_names_the_flag_that_holds_it() {
    let dir = |named: &str, dir: &str| RunWriteDir {
        named: named.to_owned(),
        dir: dir.to_owned(),
        real: PathBuf::from(dir),
    };
    let inputs = BoxInputs {
        root: PathBuf::from("/p"),
        spawns: true,
        run_writes: vec![RunWriteGrant {
            program: "node_modules/.bin/vitest".to_owned(),
            dirs: vec![
                dir("vitest", "/p/src"),
                dir("node_modules/.bin/vitest", "/tmp"),
            ],
        }],
        ..BoxInputs::default()
    };
    let plan = BoxPlan::for_run(&inputs, &BoxFacts::default()).unwrap();
    let (rule, from) = plan.holding(Path::new("/tmp/gro-1")).unwrap();
    assert_eq!(rule, Path::new("/tmp"));
    let holder = RuleHolder::of(from, &rule, &plan);
    assert_eq!(
        holder,
        RuleHolder::RunWrite {
            program: "node_modules/.bin/vitest".to_owned()
        }
    );
    assert!(
        BoxStartError::TempHeldByRule {
            path: PathBuf::from("/tmp"),
            rule,
            holder,
            variable: None,
        }
        .to_string()
        .contains("and --allow-run-write=node_modules/.bin/vitest:/tmp holds it")
    );
}

/// `gro run`'s file names the command `gro run` in what the box says,
/// its programs and the run's modules where a command of Gro's names its
/// tools and Gro's own code; its box reads git's files only where
/// `--allow-run=` grants git, beside an entry's own directory with no
/// project's `package.json` at or above it, a root its programs read only
/// as a flag names it.
#[test]
fn a_file_s_run_names_fgro_run_and_reads_git_s_files_only_for_git() {
    use gro_runtime::confine::run::RunNetwork;

    use std::os::unix::fs::PermissionsExt as _;

    // world-writable, with `/tmp`'s mode, so the entry's walk up past the
    // type marker stops at it wherever `TMPDIR` sits
    let dir = std::env::temp_dir().join(format!("gro_cli_start_file_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("marker/b")).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o1777)).unwrap();
    std::fs::write(dir.join("marker/package.json"), "{\"type\": \"module\"}\n").unwrap();
    std::fs::write(dir.join("marker/b/x.mjs"), "").unwrap();
    let entry = gro_runtime::resolve_file_entry(Path::new("b/x.mjs"), &dir.join("marker")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let file = |run: &[&str]| RunStart {
        cli_args: vec!["--watch".to_owned()],
        root: PathBuf::from("/p"),
        cwd: PathBuf::from("/p"),
        grant: RunGrant::Named(NamedGrant {
            env: BTreeSet::new(),
            temp: false,
            run: set(run),
            run_env: BTreeSet::new(),
            net: BTreeSet::new(),
        }),
        dirs: FlagDirs::default(),
        flag_dirs: FlagDirs::default(),
        run_writes: [("cargo".to_owned(), "cargo".to_owned())].into(),
        may_start: set(run),
        policy: FallbackPolicy::All,
        policy_file: Policy::default(),
        development: true,
        front: FrontEnd::File(Box::new(entry.clone())),
    };
    let inputs = |start: &RunStart| {
        let pins = RunPins::default();
        box_inputs(
            start,
            named(start),
            &start.needs(named(start), &pins),
            &[],
            &[],
            &pins,
            &TestEnvironment(Vec::new()),
        )
    };
    let cargo = file(&["cargo"]);
    assert!(!inputs(&cargo).needs.reads(NeededProgram::Git));
    assert!(inputs(&cargo).unbounded);
    assert!(
        inputs(&file(&["cargo", "git"]))
            .needs
            .reads(NeededProgram::Git)
    );
    assert!(inputs(&cargo).needs.reads(NeededProgram::Cargo));
    let plan = spawning_plan_with(
        RunNeeds::of(
            [
                ("cargo", Some(Path::new("/h/.cargo/bin/rustup"))),
                ("git", None),
            ],
            false,
        ),
        BTreeMap::new(),
        vec![RunWriteGrant {
            program: "cargo".to_owned(),
            dirs: vec![RunWriteDir {
                named: "cargo".to_owned(),
                dir: "target".to_owned(),
                real: PathBuf::from("/p/target"),
            }],
        }],
    );
    let rules = [
        wall("/p", RuleSource::Project, false),
        wall("/p/target", RuleSource::RunWrite(0), true),
        wall("/h/.rustup/toolchains", RuleSource::RustupToolchains, false),
        wall("/tmp/gro-1-2", RuleSource::PrivateTemp, true),
    ];
    assert_eq!(
        super::walls::walls_note(
            &cargo,
            &rules,
            &plan,
            &RunNetwork::Namespace,
            RunMounts::ReadOnly
        ),
        format!(
            "note: a program the run started ended other than by exiting 0, which may be its own \
             failure and not a wall; {BINARY_NAME} run's programs each ran in a kernel box of \
             their own inside the \
             run's, which lets them reach no network but the run's own loopback, write only to \
             a temporary directory of their own and to their own directories (cargo: target), \
             and run only the system's programs, the programs the run grants, and what their \
             temporary directory holds (cargo runs rustup's toolchains and what it writes too): a \
             program that hits a wall fails with EROFS (\"Read-only file system\") for a write \
             anywhere else (ENOENT from Node's recursive mkdir), or with EACCES, EXDEV, EPERM, or \
             ENOSYS, or \
             finds no network (ENETUNREACH, or EAI_AGAIN for a host name); \
             --allow-run-write=<program>:<dirs> lets one of them (cargo) write more, \
             --allow-read=, --allow-run=, and --allow-run-in= widen every box, \
             --allow-write= widens only what the run's modules write, and --allow-net= only what they reach"
        )
    );
    assert_eq!(
        super::walls::denied_write_cause(&cargo, &rules, false, false).cause,
        format!(
            "the run's kernel box lets {BINARY_NAME} run write only to a temporary directory of \
             the run's; .git, node_modules, the other dot-entries, and a new top-level entry \
             stay read-only"
        )
    );
}

/// A command of Gro's whose root, the working directory, is or holds the
/// home directory, read by its real path, is refused, naming the command
/// and the `package.json` that made the root; one beside it, an unset or
/// relative `HOME`, and `gro run`'s file, whose front end refuses its own,
/// are not.
#[test]
fn a_command_s_root_that_is_or_holds_the_home_directory_is_refused() {
    let dir = std::env::temp_dir().join(format!("gro_cli_start_home_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home/b")).unwrap();
    std::os::unix::fs::symlink(dir.join("home"), dir.join("link")).unwrap();
    std::fs::write(dir.join("home/b/x.mjs"), "").unwrap();
    let real = dir.join("home").canonicalize().unwrap();
    let entry = gro_runtime::resolve_file_entry(Path::new("b/x.mjs"), &real).unwrap();
    let link = dir.join("link");
    let mut check = run(FlagDirs::default(), false, FallbackPolicy::All, None);
    check.root.clone_from(&real);
    let refused = |run: &RunStart, home: Option<&Path>| {
        command_home_root(run, home.map(Path::as_os_str)).map(|error| {
            assert_eq!(error.exit_code(), EXIT_USAGE);
            error.to_string()
        })
    };
    let shown = real.display();
    let is = format!(
        "{BINARY_NAME} check's project root, {shown}, is your home directory, since \
         {shown}/package.json is in the working directory, which a command of Gro's takes as \
         its root, and the run reads its root whole: run it from a project of its own, or \
         remove that package.json"
    );
    assert_eq!(refused(&check, Some(&real)), Some(is.clone()));
    // a symlink to it is the home directory too
    assert_eq!(refused(&check, Some(&link)), Some(is));
    assert_eq!(
        refused(&check, Some(&real.join("b"))),
        Some(format!(
            "{BINARY_NAME} check's project root, {shown}, holds your home directory, since \
             {shown}/package.json is in the working directory, which a command of Gro's takes \
             as its root, and the run reads its root whole: run it from a project of its own, \
             or remove that package.json"
        ))
    );
    // a sibling that shares its name's start, and one that doesn't exist
    assert_eq!(refused(&check, Some(&dir.join("homeless"))), None);
    assert_eq!(refused(&check, Some(&dir)), None);
    assert_eq!(refused(&check, Some(Path::new("home"))), None);
    assert_eq!(refused(&check, None), None);
    let mut file = check.clone();
    file.front = FrontEnd::File(Box::new(entry));
    assert_eq!(refused(&file, Some(&real)), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// On a machine that refuses the run a process list, a host is granted neither beside a
/// program nor in a project whose root is `/`, whose own code reads the machine's
/// `/proc` with no other flag; an entry in no project, whose directory only a flag
/// reads, takes it at `/`, and so do a run that reads no `/proc` and any run with a list
/// of its own.
#[test]
fn a_run_granted_hosts_that_reads_proc_has_a_process_list_of_its_own() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = std::env::temp_dir().join(format!("gro_cli_start_net_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for at in ["project", "loose"] {
        std::fs::create_dir_all(dir.join(at)).unwrap();
        std::fs::write(dir.join(at).join("x.mjs"), "").unwrap();
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o1777)).unwrap();
    std::fs::write(dir.join("project/package.json"), "{\"name\": \"p\"}\n").unwrap();
    let [project, loose] = ["project", "loose"]
        .map(|at| gro_runtime::resolve_file_entry(Path::new("x.mjs"), &dir.join(at)).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!project.is_unbounded() && loose.is_unbounded());
    let refused = RunProcesses::Refused {
        cause: Refusal::Disabled,
        errno: None,
    };
    let said = |front: &FrontEnd, root: &str, net: &[&str], programs: &[&str], processes| {
        let mut start = run(FlagDirs::default(), false, FallbackPolicy::All, None);
        start.root = PathBuf::from(root);
        start.front = front.clone();
        let mut grant = named(&start).clone();
        grant.net = set(net);
        grant.run = set(programs);
        net_has_a_process_list(&start, &grant, processes)
            .err()
            .map(|error| {
                assert_eq!(error.exit_code(), EXIT_USAGE);
                error.to_string()
            })
    };
    let project = FrontEnd::File(Box::new(project));
    let loose = FrontEnd::File(Box::new(loose));
    let command = run(FlagDirs::default(), false, FallbackPolicy::All, None).front;
    let host = ["a.example"].as_slice();
    let at_root = said(&project, "/", host, &[], refused).unwrap();
    assert!(
        at_root.starts_with("--allow-net in a project whose root is / needs a process list")
            && at_root.contains("the run's own code could read")
            && at_root.contains("Move the entry into a project of its own"),
        "{at_root}"
    );
    let gro_s = said(&command, "/", host, &[], refused).unwrap();
    assert!(gro_s.contains("Gro's own code could read"), "{gro_s}");
    for front in [&project, &loose] {
        let beside = said(front, "/p", host, &["git"], refused).unwrap();
        assert!(
            beside.starts_with("--allow-net beside a grant of a program needs")
                && beside.contains("those programs could read"),
            "{beside}"
        );
    }
    assert_eq!(said(&loose, "/", host, &[], refused), None);
    assert_eq!(said(&project, "/p", host, &[], refused), None);
    assert_eq!(said(&project, "/", &[], &["git"], refused), None);
    assert_eq!(said(&project, "/", host, &["git"], RunProcesses::Own), None);
}
