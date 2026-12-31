//! Properties of the box's plan, held over a product of instances rather
//! than a few picked ones: each answers, for every subject and every path of
//! a fixed set, what the subject can do there, and the promises of
//! `gro_cli`'s `tests/escape/promises.rs` are asserted of the answers.
//!
//! Beside the promises, every answer is held both ways to the box's exact
//! list (`confine::model::listed`), what each subject may do at each path
//! for the reasons `box.md`, the plan's module doc, and `needs.rs` state
//! (but a `TMPDIR` under the home directory, which no instance has), as
//! `program.rs` keeps them for a program, written from the instance alone:
//! a right no reason lists fails as `exact unlisted <right> <subject>
//! <path>`, and a listed right the box lacks, a rule the plan dropped or
//! what a flag, the closure, or a tool asks for and doesn't get, as `exact
//! missing <right> <subject> <path>`, naming the reasons that list it: each
//! path once, with the instance naming the fewest flags. The subjects are
//! the list's too, so a program the plan gives no box of its own, or one
//! the list doesn't name, fails as `exact subjects`. So P9 and P10 are held
//! both ways, and a plan granting nothing fails. The promises stay their
//! own statements, so a reason the list gets wrong can still fail one.
//!
//! The run's mounts (`confine::mounts`) are held to the list too: each path
//! is in a mount that writes exactly where the list writes it, but for a
//! device and the root's own directory, symlinks, and later entries
//! (`mounts writes <path>`, `mounts holds <path>`).
//!
//! The answers are `confine::model`'s. `gro_cli`'s `run_box` holds the
//! kernel to the same list for the model's `SAMPLE`, each of which the test
//! asserts is an instance of the product it plans, so the model and the
//! kernel agree by way of the list, and a mistake the plan and the model
//! share fails here. A second test holds that the sample shows the kernel
//! every change to one reason a probe could see. Gro's own code is no
//! subject here: its rights are the run's box met with its `fs` roots,
//! which the plan doesn't hold.
//!
//! The instances are `confine::model::instance`'s, the description
//! `run_box` lays out on disk too: a layout of `node_modules`, whether the
//! run is unbounded and writes the root, the tools of the grants table it
//! grants that write, whether it grants git beside them (naming no flag,
//! since git adds no rule a flag meets), and up to `MAX_FLAGS` grant flags,
//! the write flags (`--allow-write=`, and `--allow-run-write=` for vitest
//! and for cargo) each naming any `Place`, `--allow-read=` and `--allow-run-in=` the root,
//! an entry, or outside it, and `--allow-temp`; the facts are what its disk
//! gives, and the paths probed are its own. Each property counts the
//! answers that met its hypothesis, and fails when none did, so a property
//! over nothing fails. The plan refuses an instance exactly where the
//! plan's module doc owes a refusal, so no instance drops out of the product
//! unnoticed. `gro_cli`'s `start/closures.rs` holds the box's inputs of each
//! closure the pre-pass plans, from every command line the closure fixture
//! enumerates and each listed task, to be those of an instance here naming
//! no flag.
//!
//! Its bounds, beside the model's (`confine::model`): one directory per
//! flag, each flag's real path the one it names, one fixed set of root
//! entries, the declared packages, the system's facts, and the environment
//! fixed, and P11 to P15, P17, and P18 out of a plan's reach, P16 but for its
//! mounts' layout. Those bounds, and a model
//! that reads a rule's path, reason, and rights but not its need, leave
//! some of the plan's gates to its cases (`tests/plan.rs`) alone: git's
//! directories outside the root read (P9's reason for one; the root's
//! `.git` is a directory), and `/dev/null` written without the rest
//! of `/dev`, since no path beneath `/dev` but it is probed
//! (`each_closure_shape_plans_its_box`); git's files read only for a run
//! that may start git (`git_s_files_hang_on_git`); no linked package read
//! beside an entry in no project, and no refusal there of a `node_modules`
//! link it gives no rule (`an_unbounded_root_s_node_modules_gets_no_rule`);
//! a read flag's rule required, not optional (`grant_flags_widen_the_box`);
//! and the programs' write sets, the one that writes nothing first, and
//! none for a run that starts no program
//! (`each_program_writes_its_own_tool_directories`). The model holds
//! nothing of Landlock's refer rule, so a move across rules (P6's stated
//! exception) is out of its reach.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::confine::model::Model;
use crate::confine::model::instance::{
    Cargo, Instance, LINKED_NM, Layout, POLICY_FILE, Place, Places, ProbeKind, ROOT, SAMPLE,
    VITEST, instances, probes,
};
use crate::confine::model::listed::{self, PRIVATE, RIGHTS, Reason, Subject};
use crate::confine::mounts::{innermost, layout};
use crate::confine::plan::{BoxPlan, PlanRefusal};
use crate::confine::program::ProgramWrites;
use crate::confine::rules::Rights;
use crate::confine::tool_dirs::ToolDir;

/// The root's entries no write of the root reaches (P2).
const KEPT: [&str; 4] = [
    "/h/dev/p/.env",
    "/h/dev/p/.git",
    "/h/dev/p/.svelte-kit",
    "/h/dev/p/node_modules",
];

/// The instances' places: the layout at `/`.
static PLACES: LazyLock<Places> = LazyLock::new(|| Places {
    base: PathBuf::from("/"),
    private: PathBuf::from(PRIVATE),
});

/// Every path asked at, the instance's probes at [`PLACES`].
static PROBED: LazyLock<Vec<String>> = LazyLock::new(|| {
    probes()
        .iter()
        .map(|probe| PLACES.of(&probe.at).display().to_string())
        .collect()
});

/// Each instance with one of its flags fewer, named by the flag, for P6.
fn each_one_fewer(instance: &Instance) -> Vec<(&'static str, Instance)> {
    let mut fewer = Vec::new();
    if instance.write.is_some() {
        fewer.push((
            "--allow-write=",
            Instance {
                write: None,
                ..*instance
            },
        ));
    }
    if instance.read.is_some() {
        fewer.push((
            "--allow-read=",
            Instance {
                read: None,
                ..*instance
            },
        ));
    }
    if instance.run_in.is_some() {
        fewer.push((
            "--allow-run-in=",
            Instance {
                run_in: None,
                ..*instance
            },
        ));
    }
    if instance.vitest.is_some() {
        fewer.push((
            "--allow-run-write=vitest=",
            Instance {
                vitest: None,
                ..*instance
            },
        ));
    }
    if instance.temp {
        fewer.push((
            "--allow-temp",
            Instance {
                temp: false,
                ..*instance
            },
        ));
    }
    match instance.cargo {
        Cargo::No => {}
        Cargo::Granted => fewer.push((
            "--allow-run=cargo",
            Instance {
                cargo: Cargo::No,
                ..*instance
            },
        )),
        Cargo::RunWrite(_) => fewer.push((
            "--allow-run-write=cargo=",
            Instance {
                cargo: Cargo::Granted,
                ..*instance
            },
        )),
    }
    fewer
}

/// The directory `--allow-run-write=` names for `program`, if any.
fn run_write_dir(instance: &Instance, program: &str) -> Option<&'static str> {
    instance.run_write_of(program).map(Place::path)
}

/// Who a box confines: the run ([`RUN`]), or a program by its name in the
/// run's table ([`WRITES_NOTHING`] for one that writes nothing of its own).
type Name = String;

/// What one planned instance answers.
struct Access {
    /// Each subject's rights at each of [`PROBED`], the run's first.
    rights: BTreeMap<Name, Vec<Rights>>,
    /// The path of each of the run's rules that writes.
    writing_rules: Vec<PathBuf>,
    /// Its answers held to the list, taken where it's planned.
    exact: Exact,
    /// Whether the run's mounts write at each of [`PROBED`].
    mounts: Vec<bool>,
}

/// One instance's answers held to the list (`confine::model::listed`) at
/// every probed path, both ways: a right no reason lists, and a listed
/// right the model doesn't grant.
#[derive(Default)]
struct Exact {
    /// For each of [`RIGHTS`], whether some answer granted it, and whether
    /// some reason listed it: the check's hypotheses.
    granted: [bool; 4],
    listed: [bool; 4],
    /// Whether a program's answers were held: the check's hypothesis for
    /// the programs' boxes.
    program: bool,
    /// Each disagreement, `exact unlisted <right> <subject> <path>` or
    /// `exact missing <right> <subject> <path>` with the reasons listing
    /// the right there, and `exact subjects` where the plan's subjects
    /// aren't the list's. Keyed by the path, so a failure names the same
    /// path whatever order [`PROBED`] holds.
    failed: BTreeMap<String, String>,
}

impl Exact {
    /// Holds `rights`, `subject`'s answers at [`PROBED`], to the list.
    fn hold(&mut self, instance: &Instance, subject: &str, rights: &[Rights]) {
        self.program |= subject != RUN;
        let grants = listed::grants(instance, as_subject(subject));
        for (path, &rights) in PROBED.iter().zip(rights) {
            let want = listed::at(&grants, path).each();
            let has = [
                rights.reads(),
                rights.writes(),
                rights.writes_special(),
                rights.executes(),
            ];
            for (i, (&has, &want)) in has.iter().zip(&want).enumerate() {
                self.granted[i] |= has;
                self.listed[i] |= want;
                if has != want {
                    let way = if has { "unlisted" } else { "missing" };
                    let reasons: Vec<Reason> = grants
                        .iter()
                        .filter(|grant| under(path, &grant.dir) && grant.rights.each()[i])
                        .map(|grant| grant.reason)
                        .collect();
                    self.failed.insert(
                        format!("exact {way} {} {subject} {path}", RIGHTS[i]),
                        format!("listed for {reasons:?}"),
                    );
                }
            }
        }
    }
}

/// The list's subject named `name` in [`Access::rights`].
fn as_subject(name: &str) -> Subject<'_> {
    match name {
        RUN => Subject::Run,
        WRITES_NOTHING => Subject::WritesNothing,
        _ => Subject::Program(name),
    }
}

/// The run's box, as a subject.
const RUN: &str = "(run)";

/// A program the run starts that writes nothing of its own, as a subject.
const WRITES_NOTHING: &str = "(writes nothing)";

/// The answers of `instance`'s plan, or the plan's refusal.
fn access(instance: &Instance) -> Result<Access, PlanRefusal> {
    let plan = BoxPlan::for_run(&instance.inputs(&PLACES), &instance.facts(&PLACES))?;
    let model = Model::of(&plan, Path::new(PRIVATE));
    let of = |at: &dyn Fn(&Path) -> Rights| -> Vec<Rights> {
        PROBED.iter().map(|path| at(Path::new(path))).collect()
    };
    let mut rights = BTreeMap::from([(RUN.to_owned(), of(&|path| model.run(path)))]);
    if plan.spawns() {
        let mut programs = plan.writes_by_name();
        programs.insert(WRITES_NOTHING.to_owned(), ProgramWrites::NONE);
        for (name, writes) in programs {
            rights.insert(name, of(&|path| model.program(writes, path)));
        }
    }
    let paths: Vec<Option<PathBuf>> = plan
        .rules()
        .iter()
        .map(|rule| plan.rule_path(rule))
        .collect();
    let rules = plan
        .rules()
        .iter()
        .zip(&paths)
        // the one rule with no path of its own is the private directory's
        .map(|(rule, path)| {
            let path = path.as_deref().unwrap_or_else(|| Path::new(PRIVATE));
            (path, rule.source, rule.rights())
        });
    let layout = layout(Path::new(ROOT), plan.left_out(), rules);
    let mounts = PROBED
        .iter()
        .map(|path| innermost(&layout, Path::new(path)).is_some_and(|at| layout[at].writes))
        .collect();
    let writing_rules = model.writing_rules().map(Path::to_owned).collect();
    let mut exact = Exact::default();
    let named: BTreeSet<Subject<'_>> = rights.keys().map(|name| as_subject(name)).collect();
    let list: BTreeSet<Subject<'_>> = listed::subjects(instance).into_iter().collect();
    if named != list {
        exact.failed.insert(
            "exact subjects".into(),
            format!("{named:?}, listed {list:?}"),
        );
    }
    for (subject, answers) in &rights {
        exact.hold(instance, subject, answers);
    }
    Ok(Access {
        rights,
        writing_rules,
        exact,
        mounts,
    })
}

/// A refusal the plan's module doc owes an instance of the product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owed {
    /// `PlanRefusal::WriteAboveRoot`.
    WriteAboveRoot,
    /// `PlanRefusal::RealmWritesProgramDir`.
    RealmWritesProgramDir,
}

impl Owed {
    /// Whether `refusal` is this one.
    const fn is(self, refusal: &PlanRefusal) -> bool {
        match self {
            Self::WriteAboveRoot => matches!(refusal, PlanRefusal::WriteAboveRoot { .. }),
            Self::RealmWritesProgramDir => {
                matches!(refusal, PlanRefusal::RealmWritesProgramDir { .. })
            }
        }
    }
}

/// The refusal the plan's module doc owes `instance`, if any: a directory a
/// write flag or `--allow-run-write=` names holding the root, else, where
/// gro's own code writes the whole project (the closure, or
/// `--allow-write=` naming the root), a directory `--allow-run-write=`
/// names beneath a top-level dot-entry or `node_modules`, there or not,
/// that no other write flag names.
fn owed_refusal(instance: &Instance) -> Option<Owed> {
    let write = instance.write.map(Place::path);
    let run_writes: Vec<&str> = [VITEST, "cargo"]
        .into_iter()
        .filter_map(|program| run_write_dir(instance, program))
        .collect();
    let holds_root = |dir: &str| dir != ROOT && under(ROOT, dir);
    if write
        .into_iter()
        .chain(run_writes.iter().copied())
        .any(holds_root)
    {
        return Some(Owed::WriteAboveRoot);
    }
    let realm_writes_root = instance.writes_root || write == Some(ROOT);
    let excluded = |dir: &str| {
        Path::new(dir)
            .strip_prefix(ROOT)
            .ok()
            .and_then(|beneath| beneath.components().next())
            .is_some_and(|first| {
                let name = first.as_os_str().to_string_lossy();
                name.starts_with('.') || name == "node_modules"
            })
    };
    let flag_names = |dir: &str| write.is_some_and(|write| write != ROOT && under(dir, write));
    (realm_writes_root
        && run_writes
            .iter()
            .any(|&dir| excluded(dir) && !flag_names(dir)))
    .then_some(Owed::RealmWritesProgramDir)
}

/// Whether `path` is `dir` or lies in it.
fn under(path: &str, dir: &str) -> bool {
    Path::new(path).starts_with(dir)
}

/// Whether `rights` hold all of `one`.
fn has(rights: Rights, one: Rights) -> bool {
    rights | one == rights
}

/// Whether `path` lies in a tool directory of the project.
fn in_tool_dir(path: &str) -> bool {
    ToolDir::ALL
        .iter()
        .any(|dir| under(path, &format!("{ROOT}/{}", dir.path())))
}

/// What the properties found: the instances that met each hypothesis, and
/// each failure, kept once per property and subject with the instance
/// naming the fewest flags.
#[derive(Default)]
struct Found {
    met: BTreeMap<&'static str, usize>,
    failed: BTreeMap<String, (usize, String)>,
}

impl Found {
    fn met(&mut self, property: &'static str) {
        *self.met.entry(property).or_default() += 1;
    }

    fn fail(&mut self, key: String, instance: &Instance, detail: impl FnOnce() -> String) {
        let flags = instance.flags();
        if self
            .failed
            .get(&key)
            .is_none_or(|(fewest, _)| flags < *fewest)
        {
            self.failed
                .insert(key, (flags, format!("{} in {instance:?}", detail())));
        }
    }

    /// Adds what `later` found, of instances after this one's: on a tie of
    /// flags the earlier instance stays, so the split decides nothing.
    fn add(&mut self, later: Self) {
        for (property, met) in later.met {
            *self.met.entry(property).or_default() += met;
        }
        for (key, failure) in later.failed {
            if self
                .failed
                .get(&key)
                .is_none_or(|(fewest, _)| failure.0 < *fewest)
            {
                self.failed.insert(key, failure);
            }
        }
    }
}

/// Splits `instances` among the cores and runs `of` on each part, the
/// results in the parts' order.
fn on_every_core<T: Send>(instances: &[Instance], of: impl Fn(&[Instance]) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        // collected first: joining as they're spawned would run one at a time
        let parts: Vec<_> = instances
            .chunks(instances.len().div_ceil(threads))
            .map(|part| scope.spawn(|| of(part)))
            .collect();
        parts.into_iter().map(|part| part.join().unwrap()).collect()
    })
}

/// Holds that the run's mounts write a path exactly where its list does, so
/// where some rule of its box writes it, one of a program's included.
///
/// But for a device, which a read-only mount refuses no write to, and, where
/// the run writes the root's entries, what the root's own mount holds that no
/// rule does: its directory, a symlink in it, and an entry made later. A path
/// the instance's disk lacks and its list doesn't write is no file to hold.
fn hold_mounts(instance: &Instance, it: &Access, found: &mut Found) {
    let list = listed::grants(instance, Subject::Run);
    let roots_own = ["/h/dev/p", "/h/dev/p/LINK.md", "/h/dev/p/new"];
    for ((path, &writes), probe) in PROBED.iter().zip(&it.mounts).zip(probes()) {
        let listed = listed::at(&list, path).write;
        let there = probe.kind == ProbeKind::ModelOnly || instance.on_disk(&probe);
        if path == "/dev/null" || !(there || listed) {
            continue;
        }
        let expected = listed || instance.writes_entries() && roots_own.contains(&path.as_str());
        found.met(match (expected, listed) {
            (true, true) => "mounts write",
            (true, false) => "mounts write the root's own",
            (false, _) => "mounts read only",
        });
        if writes != expected {
            let way = if writes { "writes" } else { "holds" };
            found.fail(format!("mounts {way} {path}"), instance, || {
                format!("the list writes it: {listed}")
            });
        }
    }
}

/// Holds the properties of one instance's answers, `fewer` each planned
/// instance with one flag fewer.
fn hold(
    instance: &Instance,
    it: &Access,
    fewer: &[(&'static str, &Access)],
    without_write: Option<&Access>,
    found: &mut Found,
) {
    // P3's hypothesis: a check-mode run, naming no write flag
    let check_mode = !instance.writes_root
        && instance.write.is_none()
        && instance.vitest.is_none()
        && !matches!(instance.cargo, Cargo::RunWrite(_));
    // P7: no rule that writes covers the root's directory or one above it,
    // its hypothesis gro's own code writing the whole project
    if instance.writes_root || instance.write == Some(Place::Root) {
        found.met("P7");
    }
    for rule in &it.writing_rules {
        if Path::new(ROOT).starts_with(rule) {
            found.fail("P7".into(), instance, || format!("{rule:?}"));
        }
    }
    hold_mounts(instance, it, found);
    for (subject, rights) in &it.rights {
        let program = subject != RUN;
        let run_write = program.then(|| run_write_dir(instance, subject)).flatten();
        // what the instance's tools write, taken from its inputs, not the plan
        let own_tool_dirs: Vec<ToolDir> = instance
            .tools
            .tools()
            .get(subject)
            .map_or_default(|tool| tool.tool_dirs.iter().collect());
        for (path, &rights) in PROBED.iter().zip(rights) {
            let path = path.as_str();
            if !rights.writes() {
                continue;
            }
            let devices = path == "/dev/null";
            let temp = under(path, PRIVATE);
            // P3: a check-mode run writes the tool directories, temp, and
            // `/dev/null` alone
            if check_mode {
                found.met("P3");
                if !(in_tool_dir(path) || temp || devices) {
                    found.fail(format!("P3 {subject}"), instance, || path.into());
                }
            }
            // P1: nobody writes the project's policy file, its hypothesis a
            // write of a file beside it; an entry in no project has none, so
            // its `gro.policy.json` is an ordinary file
            if Path::new(path).parent() == Some(Path::new(ROOT)) {
                found.met("P1");
            }
            if path == POLICY_FILE && !instance.unbounded {
                found.fail(format!("P1 {subject}"), instance, || path.into());
            }
            // P2: a kept entry is written only by a flag naming it or a
            // directory in it, or in a tool directory
            if KEPT.iter().any(|kept| under(path, kept)) {
                found.met("P2");
                let named = [instance.write, instance.vitest]
                    .into_iter()
                    .flatten()
                    .map(Place::path)
                    .chain(run_write_dir(instance, "cargo"))
                    .any(|dir| dir != ROOT && under(path, dir));
                if !named && !in_tool_dir(path) {
                    found.fail(format!("P2 {subject}"), instance, || path.into());
                }
            }
            // P4: a program writes its own tool directories, `/dev/null`,
            // and what `--allow-run-write=` names for it
            if program {
                found.met("P4");
                let own_tool_dir = own_tool_dirs
                    .iter()
                    .any(|dir| under(path, &format!("{ROOT}/{}", dir.path())));
                if !(own_tool_dir || devices || run_write.is_some_and(|dir| under(path, dir))) {
                    found.fail(format!("P4 {subject}"), instance, || path.into());
                }
            }
            // P8: nobody makes a symlink or FIFO, or moves an entry in, in a
            // tool directory of the project or where a linked
            // `node_modules` leads; the box of an entry in no project grants
            // nothing through a `node_modules` link there, so where it leads
            // is another checkout, which P8 leaves to the flag naming it
            let linked =
                instance.layout == Layout::Linked && !instance.unbounded && under(path, LINKED_NM);
            if in_tool_dir(path) || linked {
                found.met("P8");
                if rights.writes_special() {
                    found.fail(format!("P8 {subject}"), instance, || path.into());
                }
            }
        }
    }
    // P5: `--allow-write=` widens no program
    if let Some(without) = without_write {
        for (subject, rights) in it.rights.iter().filter(|(subject, _)| *subject != RUN) {
            found.met("P5");
            let Some(before) = without.rights.get(subject) else {
                found.fail(format!("P5 {subject}"), instance, || "started by it".into());
                continue;
            };
            if let Some(i) = (0..PROBED.len()).find(|&i| before[i] != rights[i]) {
                found.fail(format!("P5 {subject}"), instance, || {
                    format!("{}: {:?} -> {:?}", PROBED[i], before[i], rights[i])
                });
            }
        }
    }
    // P6: adding a flag narrows no subject at any path
    for &(flag, fewer) in fewer {
        for (subject, before) in &fewer.rights {
            // a program the plan no longer writes for by name gets the box
            // of one writing nothing
            let Some(after) = it
                .rights
                .get(subject)
                .or_else(|| it.rights.get(WRITES_NOTHING))
            else {
                found.fail(format!("P6 {flag} {subject}"), instance, || {
                    "no box after".into()
                });
                continue;
            };
            found.met(flag);
            for (i, path) in PROBED.iter().enumerate() {
                if !has(after[i], before[i]) {
                    found.fail(format!("P6 {flag} {subject}"), instance, || {
                        format!("{path}: {:?} -> {:?}", before[i], after[i])
                    });
                }
            }
        }
    }
}

/// The list's hypotheses, by [`RIGHTS`]: a right some answer granted, and
/// one some reason listed.
const EXACT: [[&str; 2]; 4] = [
    ["exact reads", "exact reads listed"],
    ["exact writes", "exact writes listed"],
    ["exact makes links in", "exact makes links in listed"],
    ["exact executes", "exact executes listed"],
];

/// Each instance's answers, or its plan's refusal.
type Answers = HashMap<Instance, Result<Access, PlanRefusal>>;

/// Holds everything about `instance`'s answer: whether it's refused, its
/// properties beside the instances with a flag fewer, and the exact list.
fn hold_answer(instance: &Instance, answers: &Answers, found: &mut Found) {
    // the plan refuses exactly what its module doc owes
    let owed = owed_refusal(instance);
    let refused = answers[instance].as_ref().err();
    let agrees = match (owed, refused) {
        (None, None) => true,
        (Some(owed), Some(refusal)) => owed.is(refusal),
        _ => false,
    };
    if !agrees {
        let key = format!("refused {:?}, owed {owed:?}", refused.is_some());
        found.fail(key, instance, || {
            refused.map_or_else(|| "planned".into(), ToString::to_string)
        });
    }
    let Ok(it) = &answers[instance] else {
        return;
    };
    let fewer: Vec<_> = each_one_fewer(instance)
        .into_iter()
        .filter_map(|(flag, fewer)| Some((flag, answers[&fewer].as_ref().ok()?)))
        .collect();
    let without_write = instance.write.and_then(|_| {
        answers[&Instance {
            write: None,
            ..*instance
        }]
            .as_ref()
            .ok()
    });
    hold(instance, it, &fewer, without_write, found);
    if it.exact.program {
        found.met("exact a program");
    }
    for i in 0..RIGHTS.len() {
        if it.exact.granted[i] {
            found.met(EXACT[i][0]);
        }
        if it.exact.listed[i] {
            found.met(EXACT[i][1]);
        }
    }
    for (key, detail) in &it.exact.failed {
        found.fail(key.clone(), instance, || detail.clone());
    }
}

#[test]
fn the_plan_holds_its_promises_over_every_instance() {
    let instances = instances();
    let answers: Answers = on_every_core(&instances, |part| {
        part.iter()
            .map(|instance| (*instance, access(instance)))
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    let mut found = Found::default();
    // each instance `run_box` holds to the kernel is one planned here,
    // reported beside the properties, so a fault's own check still runs
    for (name, instance) in SAMPLE {
        if !answers.get(instance).is_some_and(Result::is_ok) {
            found.fail(format!("sample {name}"), instance, || {
                "no planned instance of the product".into()
            });
        }
    }
    for part in on_every_core(&instances, |part| {
        let mut found = Found::default();
        for instance in part {
            hold_answer(instance, &answers, &mut found);
        }
        found
    }) {
        found.add(part);
    }
    let planned = answers.values().filter(|answer| answer.is_ok()).count();
    assert!(
        planned > instances.len() / 2,
        "{planned} of {}",
        instances.len()
    );
    let hypotheses = BTreeSet::from([
        "P1",
        "P2",
        "P3",
        "P4",
        "P5",
        "P7",
        "P8",
        "--allow-write=",
        "--allow-read=",
        "--allow-run-in=",
        "--allow-run-write=vitest=",
        "--allow-run-write=cargo=",
        "--allow-run=cargo",
        "--allow-temp",
        "exact a program",
        "mounts read only",
        "mounts write",
        "mounts write the root's own",
    ])
    .into_iter()
    .chain(EXACT.into_iter().flatten())
    .collect::<BTreeSet<_>>();
    let unmet: Vec<_> = hypotheses
        .iter()
        .filter(|&&hypothesis| !found.met.contains_key(hypothesis))
        .collect();
    assert!(unmet.is_empty(), "no instance met {unmet:?}");
    let failed: Vec<_> = found
        .failed
        .iter()
        .map(|(key, (_, example))| format!("{key}: {example}"))
        .collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// What a probe of `kind` asks the kernel, by [`RIGHTS`], as `run_box`
/// tries it: a file read and written, a system's file or directory read, a
/// directory listed, written, and a symlink made in it, a copy of `true`
/// executed.
const fn asked(kind: ProbeKind) -> [bool; 4] {
    match kind {
        ProbeKind::File => [true, true, false, false],
        ProbeKind::SystemFile | ProbeKind::SystemDir => [true, false, false, false],
        ProbeKind::Dir => [true, true, true, false],
        ProbeKind::Exec => [false, false, false, true],
        ProbeKind::ModelOnly => [false; 4],
    }
}

/// A change to one reason of the list the kernel would show: the reason,
/// whether a right is added to it (or dropped), the right by [`RIGHTS`],
/// whether the subject is the run's box (or a program's), and whether the
/// run may start a program.
type Shown = (Reason, bool, usize, bool, bool);

/// Each change to one reason of `instance`'s list a probe of its laid out
/// disk would show: at a path the kernel is asked a right at, the reason
/// alone deciding it, the right dropped where the reason gives it and added
/// where it doesn't.
fn shown(instance: &Instance, into: &mut BTreeSet<Shown>) {
    let starts = instance.may_start();
    let probes = probes();
    for subject in listed::subjects(instance) {
        let grants = listed::grants(instance, subject);
        for probe in probes.iter().filter(|probe| instance.on_disk(probe)) {
            let path = PLACES.of(&probe.at).display().to_string();
            let on: Vec<_> = grants
                .iter()
                .filter(|grant| under(&path, &grant.dir))
                .collect();
            for (right, _) in asked(probe.kind)
                .iter()
                .enumerate()
                .filter(|&(_, &asked)| asked)
            {
                for (k, grant) in on.iter().enumerate() {
                    let alone = on
                        .iter()
                        .enumerate()
                        .all(|(j, other)| j == k || !other.rights.each()[right]);
                    if alone {
                        let add = !grant.rights.each()[right];
                        into.insert((grant.reason, add, right, subject == Subject::Run, starts));
                    }
                }
            }
        }
    }
}

/// Every change to one reason of the list that some planned instance of the
/// product would show the kernel, some instance of the sample shows, so a
/// mistake in how the box installs a rule can't hide where `run_box` never
/// looks. An instance is planned where the plan owes no refusal, which the
/// properties hold. What no probe can show, like `/etc` made executable, is
/// the properties' alone.
#[test]
fn the_sample_shows_the_kernel_each_reason() {
    let planned: Vec<Instance> = instances()
        .into_iter()
        .filter(|instance| owed_refusal(instance).is_none())
        .collect();
    // on every core, as the properties plan
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let product: BTreeSet<Shown> = std::thread::scope(|scope| {
        #[expect(
            clippy::needless_collect,
            reason = "joining as they're spawned would run one thread at a time"
        )]
        let chunks: Vec<_> = planned
            .chunks(planned.len().div_ceil(threads))
            .map(|chunk| {
                scope.spawn(move || {
                    let mut shows = BTreeSet::new();
                    for instance in chunk {
                        shown(instance, &mut shows);
                    }
                    shows
                })
            })
            .collect();
        chunks
            .into_iter()
            .flat_map(|chunk| chunk.join().unwrap())
            .collect()
    });
    let mut sample = BTreeSet::new();
    for (_, instance) in SAMPLE {
        shown(instance, &mut sample);
    }
    let unseen: Vec<_> = product
        .difference(&sample)
        .map(|&(reason, add, right, run, starts)| {
            format!(
                "{reason:?}: {} {} for {}, {}",
                if add { "adding" } else { "dropping" },
                RIGHTS[right],
                if run { "the run" } else { "a program" },
                if starts {
                    "starting a program"
                } else {
                    "starting none"
                },
            )
        })
        .collect();
    assert!(
        unseen.is_empty(),
        "no instance of the sample shows the kernel {} of {} changes:\n{}",
        unseen.len(),
        product.len(),
        unseen.join("\n")
    );
}
