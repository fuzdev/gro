//! What a command's box is planned from, enumerated: the closure of every
//! command line of a builtin with each set of the boolean args that change
//! it, and of every task the policy file may list, read from the grants table
//! the binary carries, with no run and no box.
//!
//! What a closure gives the box's plan is what the run writes in the project,
//! the variables it reads, and each program it may start, with the tool
//! directories that program writes and the environment it sees ([`Plan`]); the
//! rest of the plan is the disk's and the grant flags'. Whether a line runs on
//! gro mirrors the pre-pass (`prepass::plan`, `fallback_reasons` in `gro_cli`'s
//! `verb/`): the closure's fallbacks, the builtins gro leaves to Node by
//! policy, and `task`'s listing; the fallbacks the project's files or the host
//! decide aren't a command line's. A builtin's `--help` runs under its
//! command's own plan where the command falls back for nothing; where it would
//! fall back and every reason is moot for help
//! (`FallbackReason::is_moot_for_help`), under the CLI's row alone, the plan of
//! a listed task invoking nothing; and otherwise on the Node gro, as its
//! command does. Each of those is a plan enumerated here, so the enumeration
//! holds no `--help` line. Each line's plan, or why it runs on the Node gro, is
//! held to what the docs say of it, and the distinct ones are pinned in
//! `tests/fixtures/escape/grant_sets.txt`, so a change to the table or the
//! closure that moves a command line to another plan shows there as a diff.
//!
//! A refusal only adds as a plan narrows, so the kernel's battery attacks
//! each plan no other contains, each distinct program box, and each command,
//! and the realm's each kind of realm; what gets
//! through is per plan, and is held here. [`every_plan_has_a_vantage`] fails
//! where a plan no other contains, a program box, or a command has no vantage
//! in `kernel.rs`, or a kind of realm, by the writes that get through it, has
//! none in `realm.rs`, so a new command, or a new `when` that changes a plan,
//! fails until it's attacked.
//!
//! Kind: a review signal, like the suite: it reads the table and the closure
//! as the pre-pass does, and holds them to the docs, so a change to either
//! that widens a command's reach fails here until the docs say it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use gro_runtime::policy::LISTABLE;
use gro_runtime::verb::closure::{
    ClosureFallback, CommandClosure, RUN_TASK_NAME, TASK_VERB, command_closure, task_closure,
};
use gro_runtime::verb::table::{BuiltinGrantsTable, PassEnv};

use crate::{Said, Under, kernel, realm};

const fn said(doc: &'static str, text: &'static str) -> Said {
    Said { doc, text }
}

const BOXED_COMMANDS: Said = said(
    "authority.md",
    "The first release of Gro on its runtime is for local and agent runs of the check commands \
     (`check`, `test`, `typecheck`, `lint`, `format`, `gen`, and `sync`) on a Linux workstation",
);

const ON_NODE: Said = said(
    "authority.md",
    "Every other command, like `dev`, `build`, and `clean`, keeps running on the Node gro, and so \
     does `check --build`",
);
/// The builtins gro runs on the Node gro by policy, whatever their
/// closure, of those [`ON_NODE`] names.
const NODE_BY_POLICY: [&str; 1] = ["clean"];

const TASK_LISTING: Said = said(
    "runtime.md",
    "A command gro leaves to Node, like `dev`, `build`, `clean`, `check --build`, a project task \
     the policy file doesn't list, or `task`'s listing",
);

const INSTALL: Said = said("authority.md", "and install runs outside any run");

const ROOT_WRITERS: Said = said(
    "box.md",
    "Gro's own code, which the project's config and genfiles run beside, writes the project's \
     top-level entries only under `gen`, `format`, `sync`, and a task the policy file lists with \
     `gen` or `format`",
);
/// The commands [`ROOT_WRITERS`] names, and the builtins a listed task
/// writes the project's top-level entries by.
const ROOT_WRITING: [&str; 3] = ["gen", "format", "sync"];
const ROOT_WRITING_TASK: [&str; 2] = ["gen", "format"];

pub const NO_WRITES: Said = said(
    "box.md",
    "A check-mode command, like a plain `check`, `gen --check`, or `format --check`, gets no write \
     on the project from its grants, and neither do `test`, `typecheck`, and `lint`.",
);

const TOOL_TABLE: Said = said(
    "box.md",
    "each a write root of the tools whose grant in the grants table names it (their `write`)",
);

pub const PLAIN_CHECK: Said = said(
    "box.md",
    "So a plain `check` writes the tool directories and nothing else in the project, and `format \
     --check`, which starts no tool, writes nothing at all.",
);

const NO_TEST: Said = said(
    "box.md",
    "A step the command line turns off takes its tool out of the closure, so `check --no-test` \
     grants no Vitest",
);

const REALM_TOOL_DIRS: Said = said(
    "box.md",
    "Gro's own code writes a command's tool directories too, where its `fs` scope covers the \
     project, since the run's box holds a rule on each for the tools' own boxes to nest in: under \
     `gen` and `sync`",
);
/// The commands [`REALM_TOOL_DIRS`] names.
const REALM_WRITING_TOOL_DIRS: [&str; 2] = ["gen", "sync"];

const LISTED_REALM_TOOL_DIRS: Said = said(
    "box.md",
    "A task the policy file lists with `gen` or `format` writes the tool directories of the \
     builtins it invokes the same way",
);

const NO_REALM_TOOL_DIRS: Said = said(
    "box.md",
    "`gen --check` and `check`, `test`, `typecheck`, and `lint` write none of them from Gro's own \
     code without a write flag that covers one, and neither does `format`, whose closure starts no \
     tool",
);

/// The sentences the plans are held to.
pub fn sentences() -> Vec<Said> {
    vec![
        BOXED_COMMANDS,
        ON_NODE,
        INSTALL,
        ROOT_WRITERS,
        NO_WRITES,
        TOOL_TABLE,
        PLAIN_CHECK,
        NO_TEST,
        REALM_TOOL_DIRS,
        NO_REALM_TOOL_DIRS,
        TASK_LISTING,
        LISTED_REALM_TOOL_DIRS,
    ]
}

/// The backticked words of `said`'s text, in order.
fn backticked(said: Said) -> Vec<&'static str> {
    said.text.split('`').skip(1).step_by(2).collect()
}

/// The directory a project's own installs are found in, which the run names
/// a `local` program of the grants table under.
const LOCAL_BIN_DIR: &str = "node_modules/.bin";

/// The environment a program of a run sees beyond the base set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Env {
    /// The run's whole environment, but for what the table omits.
    All,
    /// The variables listed.
    Names(Vec<String>),
    /// What `--allow-run-env=` forwards, for a program a grant flag names.
    Flag,
}

/// A program's own box, as a plan shapes it: the tool directories it
/// writes, and the environment it sees, with the variables left out of it
/// and those set whatever the host's are.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ProgramBox {
    writes: Vec<&'static str>,
    env: Env,
    omit_env: Vec<String>,
    set_env: BTreeMap<String, String>,
}

impl ProgramBox {
    /// The box of a program a grant flag names.
    const FLAG: Self = Self {
        writes: Vec::new(),
        env: Env::Flag,
        omit_env: Vec::new(),
        set_env: BTreeMap::new(),
    };
}

/// What a closure gives the box's plan: what the run reads and writes in the
/// project, relative to its root, the variables it reads, and each program it may
/// start, by the name the run grants it as.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Plan {
    reads: BTreeSet<String>,
    writes: BTreeSet<String>,
    env: BTreeSet<String>,
    programs: BTreeMap<String, ProgramBox>,
}

impl Plan {
    fn of(closure: &CommandClosure) -> Self {
        let mut programs = BTreeMap::new();
        for program in &closure.grants.programs {
            let grant = &program.grant;
            let name = if grant.local {
                format!("{LOCAL_BIN_DIR}/{}", grant.name)
            } else {
                grant.name.clone()
            };
            let env = match &grant.pass_env {
                Some(PassEnv::All(_)) => Env::All,
                Some(PassEnv::Names(names)) => Env::Names(names.clone()),
                None => Env::Names(Vec::new()),
            };
            let program_box = ProgramBox {
                writes: grant.write.iter().map(|dir| dir.path()).collect(),
                env,
                omit_env: grant.omit_env.clone().unwrap_or_default(),
                set_env: grant.env.clone().unwrap_or_default(),
            };
            // the pre-pass refuses a name two builtins grant differently
            let other = programs.insert(name.clone(), program_box.clone());
            assert!(other.is_none_or(|other| other == program_box), "{name}");
        }
        Self {
            reads: closure.grants.read.clone(),
            writes: closure.grants.write.clone(),
            env: closure.grants.env.clone(),
            programs,
        }
    }

    /// Whether Gro's own code writes the project's top-level entries.
    fn writes_root(&self) -> bool {
        self.writes.contains(".")
    }

    /// The tool directories its box holds, which its realm writes too where
    /// it writes the root.
    fn held_tool_dirs(&self) -> BTreeSet<&'static str> {
        self.programs
            .values()
            .flat_map(|program| program.writes.iter().copied())
            .collect()
    }

    /// Whether its box holds tool directories.
    fn holds_tool_dirs(&self) -> bool {
        !self.held_tool_dirs().is_empty()
    }

    /// Its realm's kind, by what each of the realm's writes gets.
    fn realm_kind(&self) -> Vec<(&'static str, &'static str)> {
        let held: Vec<&str> = self.held_tool_dirs().into_iter().collect();
        realm::kind(self.writes_root(), &held)
    }

    /// Whether `other` holds all of it.
    fn within(&self, other: &Self) -> bool {
        self.writes.is_subset(&other.writes)
            && self.env.is_subset(&other.env)
            && self
                .programs
                .iter()
                .all(|(name, program)| other.programs.get(name) == Some(program))
    }

    /// The box of the program the run starts as `name`, a grant flag's
    /// where the closure grants none by that name.
    fn program_box(&self, name: &str) -> ProgramBox {
        self.programs.get(name).cloned().unwrap_or(ProgramBox::FLAG)
    }

    /// Whether its program named `tool`, the table's name for it, starts.
    fn starts(&self, tool: &str) -> bool {
        self.programs
            .keys()
            .any(|name| name.rsplit('/').next() == Some(tool))
    }
}

/// Where a command line runs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Runs {
    /// On gro, in a box planned so.
    Boxed(Plan),
    /// On the Node gro, for these reasons.
    Node(Vec<String>),
}

/// A command line the enumeration reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// A command of Gro's, by its args after the CLI's path, with no grant
    /// flags.
    Command(Vec<String>),
    /// A task the policy file lists invoking these builtins.
    Task(Vec<String>),
}

impl Line {
    fn of(under: Under) -> Self {
        let owned = |args: &[&str]| args.iter().map(|&arg| arg.to_owned()).collect();
        match under {
            Under::Genfile(args) | Under::Config(args) => Self::Command(owned(args)),
            Under::Task(invokes) => Self::Task(owned(invokes)),
        }
    }

    /// Its command word.
    fn word(&self) -> &str {
        match self {
            Self::Command(args) => &args[0],
            Self::Task(_) => TASK_VERB,
        }
    }

    /// Whether it sets `--check`.
    fn checks(&self) -> bool {
        matches!(self, Self::Command(args) if args.iter().any(|arg| arg == "--check"))
    }

    /// The command it runs, as the docs name it: its word, with `--check`
    /// where it sets that.
    fn command(&self) -> String {
        if self.checks() {
            format!("{} --check", self.word())
        } else {
            self.word().to_owned()
        }
    }

    fn sets(&self, flag: &str) -> bool {
        matches!(self, Self::Command(args) if args.iter().any(|arg| arg == flag))
    }

    fn closure(&self, table: &BuiltinGrantsTable) -> CommandClosure {
        match self {
            Self::Command(args) => command_closure(table, args),
            Self::Task(invokes) => task_closure(table, invokes),
        }
    }

    fn runs(&self, table: &BuiltinGrantsTable) -> Runs {
        let closure = self.closure(table);
        let mut node: Vec<String> = closure
            .fallback
            .iter()
            .map(|fallback| match fallback {
                ClosureFallback::Ungranted { builtin } => format!("{builtin} declares no grants"),
                ClosureFallback::Install => "it installs".to_owned(),
                ClosureFallback::ProjectTask => "a task the policy file doesn't list".to_owned(),
            })
            .collect();
        for builtin in &closure.builtins {
            if NODE_BY_POLICY.contains(&builtin.name.as_str()) {
                node.push(format!("gro runs {} on the Node gro", builtin.name));
            }
        }
        if matches!(self, Self::Command(args) if args == &[TASK_VERB]) {
            node.push("`task` lists the project's tasks, whose grants no table holds".to_owned());
        }
        node.sort();
        node.dedup();
        if node.is_empty() {
            Runs::Boxed(Plan::of(&closure))
        } else {
            Runs::Node(node)
        }
    }

    fn plan(&self, table: &BuiltinGrantsTable) -> Option<Plan> {
        match self.runs(table) {
            Runs::Boxed(plan) => Some(plan),
            Runs::Node(_) => None,
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Command(args) => format!("gro {}", args.join(" ")),
            Self::Task(invokes) if invokes.is_empty() => {
                "gro task, listed invoking nothing".to_owned()
            }
            Self::Task(invokes) => format!("gro task, listed invoking {}", invokes.join(" ")),
        }
    }
}

/// Every command line whose closure differs: each builtin's with each set of
/// the boolean args its `when` invokes read, `check` where it's
/// check-capable, and `install` where it holds that, each spelled only where
/// it differs from the default; `gro task`'s listing; and every task the
/// policy file may list, by the builtins it invokes. `run` is the binary's
/// own word, never a command of Gro's.
fn lines(table: &BuiltinGrantsTable) -> Vec<Line> {
    let mut lines = Vec::new();
    for (name, grants) in &table.builtins {
        if name == RUN_TASK_NAME {
            continue;
        }
        let args = table.args_of(name);
        let mut flags: BTreeSet<&str> = grants
            .iter()
            .flat_map(|grants| grants.invokes.values())
            .filter_map(|invoke| invoke.when.as_deref())
            .collect();
        if table.is_check_capable(name) {
            flags.insert("check");
        }
        if args.is_some_and(|args| args.holds("install")) {
            flags.insert("install");
        }
        let flags: Vec<&str> = flags.into_iter().collect();
        for set in 0..1_u32 << flags.len() {
            let mut line = vec![name.clone()];
            for (index, flag) in flags.iter().enumerate() {
                let on = set & (1 << index) != 0;
                let default = args
                    .and_then(|args| args.boolean_default(flag))
                    .unwrap_or(false);
                if on && !default {
                    line.push(format!("--{flag}"));
                } else if !on && default {
                    let dual = format!("no-{flag}");
                    assert!(
                        args.is_some_and(|args| args.holds(&dual)),
                        "{name} --{dual}"
                    );
                    line.push(format!("--{dual}"));
                }
            }
            lines.push(Line::Command(line));
        }
    }
    lines.push(Line::Command(vec![TASK_VERB.to_owned()]));
    for set in 0..1_u32 << LISTABLE.len() {
        let invokes = LISTABLE
            .iter()
            .enumerate()
            .filter(|(index, _)| set & (1 << index) != 0)
            .map(|(_, name)| (*name).to_owned())
            .collect();
        lines.push(Line::Task(invokes));
    }
    lines
}

/// The table the binary carries.
fn table() -> BuiltinGrantsTable {
    BuiltinGrantsTable::carried().unwrap()
}

/// Each distinct plan, or reason to run on the Node gro, with the lines
/// that reach it, as `grant_sets.txt` holds them.
fn render(table: &BuiltinGrantsTable) -> String {
    let mut reached: BTreeMap<Runs, Vec<String>> = BTreeMap::new();
    for line in lines(table) {
        reached
            .entry(line.runs(table))
            .or_default()
            .push(line.display());
    }
    let mut text = String::new();
    for (runs, lines) in reached {
        match runs {
            Runs::Boxed(plan) => render_plan(&mut text, &plan),
            Runs::Node(reasons) => {
                writeln!(text, "on the Node gro: {}", reasons.join("; ")).unwrap();
            }
        }
        for line in lines {
            writeln!(text, "  by {line}").unwrap();
        }
        text.push('\n');
    }
    // a blank line between blocks, none after the last
    text.pop();
    text
}

/// `words`, space-separated, or `none`.
fn listed<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let words: Vec<&str> = words.into_iter().collect();
    if words.is_empty() {
        "none".to_owned()
    } else {
        words.join(" ")
    }
}

fn render_plan(text: &mut String, plan: &Plan) {
    writeln!(
        text,
        "boxed, writing {} in the project, reading the variables {}",
        listed(plan.writes.iter().map(String::as_str)),
        listed(plan.env.iter().map(String::as_str))
    )
    .unwrap();
    for (name, program) in &plan.programs {
        let env = match &program.env {
            Env::All => "all".to_owned(),
            Env::Names(names) => listed(names.iter().map(String::as_str)),
            Env::Flag => "the flag's".to_owned(),
        };
        let set: Vec<String> = program
            .set_env
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        writeln!(
            text,
            "  starts {name}, writing {}, env {env}, omitting {}, setting {}",
            listed(program.writes.iter().copied()),
            listed(program.omit_env.iter().map(String::as_str)),
            listed(set.iter().map(String::as_str))
        )
        .unwrap();
    }
}

fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/escape/grant_sets.txt")
}

/// The distinct plans are pinned, so a change that moves a command line to
/// another plan, or onto or off gro, is a diff of `grant_sets.txt`: update
/// it only where the change is deliberate, with
/// `UPDATE_FIXTURES=1 cargo test -p gro_cli --test escape grant_sets`.
#[test]
fn the_distinct_plans_are_pinned() {
    let rendered = render(&table());
    if std::env::var_os("UPDATE_FIXTURES").is_some_and(|value| value == "1") {
        std::fs::write(fixture(), &rendered).unwrap();
    }
    let pinned = std::fs::read_to_string(fixture()).unwrap();
    assert!(
        rendered == pinned,
        "the plans differ from tests/fixtures/escape/grant_sets.txt; update it only if the change \
         is deliberate (see this test's doc):\n{rendered}"
    );
}

/// The tool directories each tool writes by `box.md`'s table, by the
/// table's name for it.
fn documented_tool_dirs() -> BTreeMap<String, BTreeSet<String>> {
    let doc = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/docs/box.md"),
    )
    .unwrap();
    let start = doc.find("- **Tool directories:**").unwrap();
    let mut tools: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let rows = doc[start..]
        .lines()
        .skip_while(|line| !line.trim_start().starts_with('|'))
        .take_while(|line| line.trim_start().starts_with('|'))
        .skip(2);
    for row in rows {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let dir = cells[1].trim_matches('`');
        for tool in cells[3].split(", ") {
            tools
                .entry(tool.trim_matches('`').to_lowercase())
                .or_default()
                .insert(dir.to_owned());
        }
    }
    assert!(
        !tools.is_empty(),
        "box.md holds no table of tool directories"
    );
    tools
}

/// Every command line's plan, or its run on the Node gro, is what the docs
/// say of it, a sentence each claim's.
#[test]
fn the_plans_are_what_the_docs_state() {
    let table = table();
    let lines = lines(&table);
    let plans: Vec<(&Line, Option<Plan>)> =
        lines.iter().map(|line| (line, line.plan(&table))).collect();
    let boxed = || {
        plans
            .iter()
            .filter_map(|(line, plan)| plan.as_ref().map(|plan| (*line, plan)))
    };
    let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();

    // BOXED_COMMANDS, ON_NODE, INSTALL, TASK_LISTING
    let boxed_words: BTreeSet<String> = boxed()
        .map(|(line, _)| line.word().to_owned())
        .filter(|word| word != TASK_VERB)
        .collect();
    assert_eq!(
        boxed_words,
        words(&backticked(BOXED_COMMANDS)),
        "{}",
        BOXED_COMMANDS.text
    );
    let node = backticked(ON_NODE);
    for parsed in [
        backticked(BOXED_COMMANDS),
        node.clone(),
        backticked(NO_WRITES),
    ] {
        assert!(!parsed.is_empty());
        for word in parsed {
            let builtin = word.split(' ').next().unwrap();
            assert!(table.builtins.contains_key(builtin), "{word}");
        }
    }
    for builtin in NODE_BY_POLICY {
        assert!(node.contains(&builtin), "{builtin}: {}", ON_NODE.text);
    }
    for (line, plan) in &plans {
        if node.contains(&line.word()) || line.word() == "check" && line.sets("--build") {
            assert!(plan.is_none(), "{}: {}", line.display(), ON_NODE.text);
        }
        if matches!(line, Line::Command(args) if args == &[TASK_VERB]) {
            assert!(plan.is_none(), "{}", TASK_LISTING.text);
        }
        if line.sets("--install") {
            assert!(plan.is_none(), "{}: {}", line.display(), INSTALL.text);
        }
    }

    // ROOT_WRITERS, NO_WRITES
    for (line, plan) in boxed() {
        let writes_root = match line {
            Line::Command(_) => ROOT_WRITING.contains(&line.word()) && !line.checks(),
            Line::Task(invokes) => invokes
                .iter()
                .any(|name| ROOT_WRITING_TASK.contains(&name.as_str())),
        };
        let expected: BTreeSet<String> = if writes_root {
            words(&["."])
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            plan.writes,
            expected,
            "{}: {}",
            line.display(),
            ROOT_WRITERS.text
        );
        if backticked(NO_WRITES).contains(&line.command().as_str()) {
            assert!(
                plan.writes.is_empty(),
                "{}: {}",
                line.display(),
                NO_WRITES.text
            );
        }
    }

    // TOOL_TABLE: each tool writes the directories box.md's table gives it,
    // and each tool the table names is one a plan starts
    let documented = documented_tool_dirs();
    let mut started = BTreeSet::new();
    for (line, plan) in boxed() {
        for (name, program) in &plan.programs {
            let tool = name.rsplit('/').next().unwrap();
            started.insert(tool.to_owned());
            let writes: BTreeSet<String> =
                program.writes.iter().map(|&dir| dir.to_owned()).collect();
            assert_eq!(
                Some(&writes).filter(|writes| !writes.is_empty()),
                documented.get(tool),
                "{}, {name}: {}",
                line.display(),
                TOOL_TABLE.text
            );
        }
    }
    for tool in documented.keys() {
        assert!(started.contains(tool), "{tool}: {}", TOOL_TABLE.text);
    }

    // PLAIN_CHECK, NO_TEST
    for (line, plan) in boxed() {
        if line.display() == "gro check" {
            assert!(
                plan.writes.is_empty() && plan.holds_tool_dirs(),
                "{}",
                PLAIN_CHECK.text
            );
        }
        if line.command() == "format --check" {
            assert!(
                plan.writes.is_empty() && plan.programs.is_empty(),
                "{}",
                PLAIN_CHECK.text
            );
        }
        if line.word() == "check" {
            assert_eq!(
                plan.starts("vitest"),
                !line.sets("--no-test"),
                "{}: {}",
                line.display(),
                NO_TEST.text
            );
        }
    }

    // REALM_TOOL_DIRS, NO_REALM_TOOL_DIRS, LISTED_REALM_TOOL_DIRS: Gro's own
    // code writes the tool directories of a command whose realm writes the
    // root and whose box holds them, and a listed task's those of each
    // builtin it invokes
    for (line, plan) in boxed() {
        match line {
            Line::Command(_) => {
                let writes = REALM_WRITING_TOOL_DIRS.contains(&line.word()) && !line.checks();
                assert_eq!(
                    plan.writes_root() && plan.holds_tool_dirs(),
                    writes,
                    "{}: {} / {}",
                    line.display(),
                    REALM_TOOL_DIRS.text,
                    NO_REALM_TOOL_DIRS.text
                );
            }
            Line::Task(invokes) if plan.writes_root() => {
                let invoked: BTreeSet<&str> = invokes
                    .iter()
                    .filter_map(|name| Line::Command(vec![name.clone()]).plan(&table))
                    .flat_map(|plan| plan.held_tool_dirs())
                    .collect();
                assert_eq!(
                    plan.held_tool_dirs(),
                    invoked,
                    "{}: {}",
                    line.display(),
                    LISTED_REALM_TOOL_DIRS.text
                );
            }
            // a listed task that writes no root: its realm writes nothing,
            // whatever its box holds
            Line::Task(_) => {}
        }
    }

    // each tool directory a root-writing plan's box holds has a realm row at
    // or under it, so the realm's kind sees every directory it writes
    let row_dirs = realm::tool_dir_row_dirs();
    for (line, plan) in boxed() {
        if plan.writes_root() {
            for held in plan.held_tool_dirs() {
                assert!(
                    row_dirs.iter().any(|dir| realm::holds(&[held], dir)),
                    "{}: no realm row writes in {held}",
                    line.display()
                );
            }
        }
    }

    // each plan reads the whole project and nothing else
    for (line, plan) in boxed() {
        assert_eq!(plan.reads, words(&["."]), "{}", line.display());
    }
}

/// Every distinct plan has a vantage: each command, each plan no other
/// holds, and each distinct program box has one in the kernel's battery,
/// where refusals are attacked, and each kind of realm, by what each of the
/// realm's writes gets, has one in the realm's. Each attack runs on gro, its
/// vantages run programs its plan or the attack's grant flag grants, but a
/// refused one, whose program neither grants and which counts as no box, and
/// a realm attack names the tool directories its box holds, and whether it
/// writes the project, as its plan does. In a snapshot build, an exploit's
/// child attacks a command whose realm writes the project and one whose
/// realm writes nothing.
#[test]
fn every_plan_has_a_vantage() {
    let table = table();
    let plans: Vec<(Line, Plan)> = lines(&table)
        .into_iter()
        .filter_map(|line| line.plan(&table).map(|plan| (line, plan)))
        .collect();
    let kernel: Vec<(Line, Plan, Vec<kernel::Vantage>)> = kernel::probed()
        .into_iter()
        .map(|(under, vantages)| {
            let line = Line::of(under);
            let plan = line
                .plan(&table)
                .unwrap_or_else(|| panic!("{} runs on the Node gro, in no box", line.display()));
            for vantage in &vantages {
                let granted = plan.programs.contains_key(vantage.program)
                    || kernel::FLAG_PROGRAMS.contains(&vantage.program);
                assert_eq!(
                    granted,
                    !vantage.refused,
                    "{}: {}",
                    line.display(),
                    vantage.program
                );
            }
            (line, plan, vantages)
        })
        .collect();
    let mut missing = Vec::new();

    let attacked: BTreeSet<String> = kernel.iter().map(|(line, ..)| line.command()).collect();
    let commands: BTreeSet<String> = plans.iter().map(|(line, _)| line.command()).collect();
    for command in commands.difference(&attacked) {
        missing.push(format!("the command {command}"));
    }

    let distinct: BTreeSet<&Plan> = plans.iter().map(|(_, plan)| plan).collect();
    for widest in distinct.iter().filter(|plan| {
        !distinct
            .iter()
            .any(|other| other != *plan && plan.within(other))
    }) {
        if !kernel.iter().any(|(_, plan, _)| plan == *widest) {
            let by = plans
                .iter()
                .find(|(_, plan)| plan == *widest)
                .unwrap()
                .0
                .display();
            missing.push(format!("the widest plan of {by}"));
        }
    }

    let boxes: BTreeSet<ProgramBox> = plans
        .iter()
        .flat_map(|(_, plan)| plan.programs.values().cloned())
        .chain([ProgramBox::FLAG])
        .collect();
    let launched: BTreeSet<ProgramBox> = kernel
        .iter()
        .flat_map(|(_, plan, vantages)| {
            vantages
                .iter()
                .filter(|vantage| !vantage.refused)
                .map(|vantage| plan.program_box(vantage.program))
        })
        .collect();
    for program_box in boxes.difference(&launched) {
        let name = plans
            .iter()
            .flat_map(|(_, plan)| &plan.programs)
            .find(|(_, other)| *other == program_box)
            .map_or("a program a flag grants", |(name, _)| name.as_str());
        missing.push(format!("the box of {name}, {program_box:?}"));
    }

    let mut realms: BTreeMap<Vec<(&str, &str)>, String> = BTreeMap::new();
    for (line, plan) in &plans {
        realms
            .entry(plan.realm_kind())
            .or_insert_with(|| line.display());
    }
    let mut attacked_realms = BTreeSet::new();
    for (under, held, writes) in realm::probed() {
        let line = Line::of(under);
        let plan = line.plan(&table).unwrap();
        let held: BTreeSet<&str> = held.iter().copied().collect();
        assert_eq!(plan.held_tool_dirs(), held, "{}", line.display());
        assert_eq!(plan.writes_root(), writes, "{}", line.display());
        attacked_realms.insert(plan.realm_kind());
    }
    for (kind, by) in &realms {
        if !attacked_realms.contains(kind) {
            missing.push(format!("the realm of {by}"));
        }
    }

    // an exploit's child attacks a command whose realm writes the project
    // and one whose realm writes nothing, each a command line gro runs in
    // its box
    #[cfg(feature = "snapshot")]
    {
        let writes: BTreeSet<bool> = crate::in_process::command_lines()
            .into_iter()
            .filter(|args| args[0] != "run")
            .map(|args| {
                let line = Line::Command(args.iter().map(|&arg| arg.to_owned()).collect());
                line.plan(&table)
                    .unwrap_or_else(|| panic!("{} runs on the Node gro, in no box", line.display()))
                    .writes_root()
            })
            .collect();
        for (written, realm) in [(true, "writes the project"), (false, "writes nothing")] {
            if !writes.contains(&written) {
                missing.push(format!(
                    "an exploit's child under a command whose realm {realm}"
                ));
            }
        }
    }

    assert!(
        missing.is_empty(),
        "no vantage attacks:\n{}",
        missing.join("\n")
    );
}
