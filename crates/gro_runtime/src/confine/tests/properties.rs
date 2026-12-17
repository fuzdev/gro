//! Properties of the box's plan, held over a product of instances rather
//! than a few picked ones: each answers, for every subject and every path of
//! a fixed set, what the subject can do there, and the promises of
//! `gro_cli`'s `tests/escape/promises.rs` are asserted of the answers. The
//! promises bound what a box grants, so beside them the answers hold what a
//! flag, the closure, or a tool asks for, which a plan granting nothing
//! would otherwise pass.
//!
//! P9 and P10 are held both ways, each subject's reads under the home
//! directory and its execute rights to the exact list of reasons
//! `box.md`, the plan's module doc, and `needs.rs` state (but a `TMPDIR`
//! under the home directory, which no instance has), kept for a program as
//! `program.rs` keeps them: a right no reason lists
//! fails as `P9 <subject>`, and a reason with no right, a rule the plan
//! dropped, as `P9 missing <subject>`. The run's box is held the same way
//! to `box.md`'s execute list (`run executes`), which P10 bounds for the
//! programs nested in it.
//!
//! The answers are `confine::model`'s, which `gro_cli`'s `run_box` holds
//! to the kernel for the model's `SAMPLE`, each of which the test asserts
//! is an instance of the product it plans. Gro's own code is no subject
//! here: its rights are the run's box met with its `fs` roots, which the
//! plan doesn't hold.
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
//! fixed, and P11 to P15 out of a plan's reach. The root's `.git` is a
//! directory, so git reads no directory outside it, and P9's reason for
//! one is held by the plan's cases (`tests/plan.rs`'s `SPAWNING`). The
//! facts a disk gives also leave two of the plan's gates to its cases alone:
//! git's reads only for a run whose tools may start a program
//! (`git_s_files_hang_on_git`) and no linked package read beside an entry in
//! no project (`an_unbounded_root_s_node_modules_gets_no_rule`). The model
//! holds nothing of Landlock's refer rule, so a move across rules (P6's
//! stated exception) is out of its reach.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::confine::model::Model;
use crate::confine::model::instance::{
    Cargo, HOME, Instance, LINKED_NM, Layout, NODE, PACKAGE, POLICY_FILE, Place, Places, ROOT,
    RUSTUP, SAMPLE, ToolSet, VITEST, instances, probes,
};
use crate::confine::plan::{BoxPlan, PlanRefusal};
use crate::confine::program::ProgramWrites;
use crate::confine::rules::Rights;
use crate::confine::tool_dirs::ToolDir;

/// The run's private directory, where the plan anchors it.
const PRIVATE_TEMP: &str = "/tmp/run";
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
    private: PathBuf::from(PRIVATE_TEMP),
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
type Subject = String;

/// What one planned instance answers.
struct Access {
    /// Each subject's rights at each of [`PROBED`], the run's first.
    rights: BTreeMap<Subject, Vec<Rights>>,
    /// The path of each of the run's rules that writes.
    writing_rules: Vec<PathBuf>,
}

/// The run's box, as a subject.
const RUN: &str = "(run)";

/// A program the run starts that writes nothing of its own, as a subject.
const WRITES_NOTHING: &str = "(writes nothing)";

/// The answers of `instance`'s plan, or the plan's refusal.
fn access(instance: &Instance) -> Result<Access, PlanRefusal> {
    let plan = BoxPlan::for_run(&instance.inputs(&PLACES), &instance.facts(&PLACES))?;
    let model = Model::of(&plan, Path::new(PRIVATE_TEMP));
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
    let writing_rules = model.writing_rules().map(Path::to_owned).collect();
    Ok(Access {
        rights,
        writing_rules,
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
}

/// The probed paths a write flag or `--allow-run-write=` naming `dir`
/// reaches: the project's written entries where it's the root, whose
/// per-entry rules leave the rest out, and all of `dir` otherwise.
fn reaches(instance: &Instance, dir: &str, path: &str) -> bool {
    if dir == ROOT {
        written_entry(instance, path)
    } else {
        under(path, dir)
    }
}

/// Whether `path` lies in an entry a write of the whole project reaches:
/// [`ENTRIES`], and the file at the root an instance has, `package.json`,
/// or, for an entry in no project, which has none, its `gro.policy.json`,
/// an ordinary file there.
fn written_entry(instance: &Instance, path: &str) -> bool {
    let file = if instance.unbounded {
        POLICY_FILE
    } else {
        "/h/dev/p/package.json"
    };
    ENTRIES
        .iter()
        .chain([&file])
        .any(|entry| under(path, entry))
}

/// Whether `subject` reads `path`, under the home directory and outside the
/// project, for one of P9's reasons, as `box.md`'s reads list them and
/// `program.rs` keeps them for a program: what a grant flag names
/// (`--allow-read=` and `--allow-run-in=` for every subject,
/// `--allow-write=` for the run alone, and what `--allow-run-write=` names
/// for the program it names and for the run), the pinned files (`node`,
/// and cargo's, a proxy of rustup's), and, bounded, the project's linked
/// package where `node_modules` is there and where a linked `node_modules`
/// leads, git's home config where the run's tools may start a program, and
/// cargo's config and rustup's toolchains where cargo is granted. Nothing
/// else under the home directory is read, so a reason the box drops fails
/// as a right it adds does.
fn readable_under_home(instance: &Instance, subject: &str, path: &str) -> bool {
    let run = subject == RUN;
    let named = |place: Option<Place>| place.is_some_and(|place| under(path, place.path()));
    let run_write = [VITEST, "cargo"]
        .into_iter()
        .filter(|&program| run || program == subject)
        .filter_map(|program| run_write_dir(instance, program))
        .any(|dir| reaches(instance, dir, path));
    let bounded = !instance.unbounded;
    let cargo = instance.cargo != Cargo::No;
    let reasons = [
        (instance.tools_start(), "/h/.gitconfig"),
        (instance.tools != ToolSet::None, NODE),
        (cargo, RUSTUP),
        (bounded && instance.layout != Layout::Absent, PACKAGE),
        (bounded && instance.layout == Layout::Linked, LINKED_NM),
        (cargo, "/h/.cargo/config.toml"),
        (cargo, "/h/.rustup/toolchains"),
    ];
    (run && named(instance.write))
        || named(instance.read)
        || named(instance.run_in)
        || run_write
        || reasons.iter().any(|&(on, dir)| on && under(path, dir))
}

/// Whether `subject` executes `path`, by `box.md`'s execute list: the
/// system's programs; where the run may start a program, the pinned files
/// (`node`, and cargo's where it's granted), and, bounded, the project's
/// `node_modules` where it's a directory, the linked package where
/// `node_modules` is there, and where a linked `node_modules` leads; what
/// `--allow-run-in=` names; for cargo, a rustup proxy here, rustup's
/// toolchains and what `--allow-run-write=` names for it; and, for the run's
/// box alone, its private directory where it has one. The run's box executes
/// cargo's two besides, as the plan's module doc says, since a program's box
/// nests in it. A program's own temporary directory is in no plan.
fn executable(instance: &Instance, subject: &str, path: &str) -> bool {
    let run = subject == RUN;
    let bounded = !instance.unbounded;
    let starts = instance.may_start();
    let cargo = if run {
        instance.cargo != Cargo::No
    } else {
        subject == "cargo"
    };
    let node_modules = format!("{ROOT}/node_modules");
    let allowed = [
        (true, "/usr"),
        (true, "/lib64"),
        (starts && instance.tools != ToolSet::None, NODE),
        (starts && instance.cargo != Cargo::No, RUSTUP),
        (
            starts && bounded && instance.layout == Layout::Directory,
            node_modules.as_str(),
        ),
        (
            starts && bounded && instance.layout != Layout::Absent,
            PACKAGE,
        ),
        (
            starts && bounded && instance.layout == Layout::Linked,
            LINKED_NM,
        ),
        (cargo, "/h/.rustup/toolchains"),
        (run && (instance.temp || starts), PRIVATE_TEMP),
    ];
    allowed.iter().any(|&(on, dir)| on && under(path, dir))
        || instance
            .run_in
            .is_some_and(|place| under(path, place.path()))
        || (cargo
            && run_write_dir(instance, "cargo").is_some_and(|dir| reaches(instance, dir, path)))
}

/// Holds `granted` to `listed` at `path`, both ways: a right with no
/// reason fails as `<property> <subject>`, and a reason with no right as
/// `<property> missing <subject>`. Each way's hypothesis is met apart,
/// `<property>` by a right and `<property> listed` by a reason.
fn exactly(
    property: &'static str,
    subject: &str,
    granted: bool,
    listed: bool,
    instance: &Instance,
    path: &str,
    found: &mut Found,
) {
    if granted {
        found.met(property);
        if !listed {
            found.fail(format!("{property} {subject}"), instance, || path.into());
        }
    }
    if listed {
        found.met(match property {
            "P9" => "P9 listed",
            "P10" => "P10 listed",
            _ => "run executes listed",
        });
        if !granted {
            found.fail(format!("{property} missing {subject}"), instance, || {
                path.into()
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
            // P9: what's readable under the home directory is there for a
            // listed reason, and each listed reason is readable
            if under(path, HOME) && !under(path, ROOT) {
                exactly(
                    "P9",
                    subject,
                    rights.reads(),
                    readable_under_home(instance, subject, path),
                    instance,
                    path,
                    found,
                );
            }
            // P10: a program executes exactly what its list names, and the
            // run's box what `box.md`'s execute list names
            exactly(
                if program { "P10" } else { "run executes" },
                subject,
                rights.executes(),
                executable(instance, subject, path),
                instance,
                path,
                found,
            );
            if !rights.writes() {
                continue;
            }
            let devices = path == "/dev/null";
            let temp = under(path, PRIVATE_TEMP);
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

/// The directories at the root a write of the whole project reaches.
const ENTRIES: [&str; 2] = ["/h/dev/p/src", "/h/dev/p/dist"];

/// Holds the half of the box the promises leave out: what a flag, the
/// closure, or the table's tools ask for, each subject is granted, at every
/// probed path it names, so a flag the plan drops fails here and not only
/// in the plan's chosen cases.
fn hold_grants(instance: &Instance, it: &Access, found: &mut Found) {
    let read_write = Rights::READ | Rights::WRITE_PLAIN;
    let mut wanted: Vec<(&'static str, &str, &str, Rights)> = Vec::new();
    let subjects: Vec<&str> = it.rights.keys().map(String::as_str).collect();
    // a directory a flag names, as probed: each probed path under it
    let named = |dir: &str| -> Vec<&'static str> {
        PROBED
            .iter()
            .map(String::as_str)
            .filter(|path| under(path, dir))
            .collect()
    };
    // a directory a write flag names: the project's written entries where
    // it's the root, whose per-entry rules leave the rest out
    let written = |dir: &str| -> Vec<&'static str> {
        PROBED
            .iter()
            .map(String::as_str)
            .filter(|path| reaches(instance, dir, path))
            .collect()
    };
    if instance.writes_root {
        for path in written(ROOT) {
            wanted.push(("grants the closure", RUN, path, read_write));
        }
    }
    if let Some(place) = instance.write {
        for path in written(place.path()) {
            wanted.push(("grants --allow-write=", RUN, path, read_write));
        }
    }
    for (flag, dir, rights) in [
        ("grants --allow-read=", instance.read, Rights::READ),
        (
            "grants --allow-run-in=",
            instance.run_in,
            Rights::READ | Rights::EXECUTE,
        ),
    ] {
        if let Some(place) = dir {
            for path in named(place.path()) {
                for &subject in &subjects {
                    wanted.push((flag, subject, path, rights));
                }
            }
        }
    }
    for (flag, program) in [
        ("grants --allow-run-write=vitest=", VITEST),
        ("grants --allow-run-write=cargo=", "cargo"),
    ] {
        if let Some(dir) = run_write_dir(instance, program) {
            let rights = if program == "cargo" {
                read_write | Rights::EXECUTE
            } else {
                read_write
            };
            for path in written(dir) {
                wanted.push((flag, program, path, rights));
                wanted.push((flag, RUN, path, read_write));
            }
        }
    }
    // the private directory, for `--allow-temp` or a run that may start a
    // program
    if instance.temp || instance.may_start() {
        wanted.push((
            "grants the private directory",
            RUN,
            PRIVATE_TEMP,
            read_write | Rights::EXECUTE,
        ));
    }
    // a tool directory in `node_modules` is written only where that's a
    // directory: an absent one holds none, and a linked one's are where it
    // leads, through a link the model doesn't follow
    for (program, tool) in instance.tools.tools() {
        let tool_dirs = tool.tool_dirs.iter();
        for dir in
            tool_dirs.filter(|dir| !dir.in_node_modules() || instance.layout == Layout::Directory)
        {
            let path = format!("{ROOT}/{}", dir.path());
            let path = PROBED.iter().find(|probed| **probed == path).unwrap();
            for subject in [program.as_str(), RUN] {
                wanted.push(("grants a tool directory", subject, path, read_write));
            }
        }
    }
    for (name, subject, path, rights) in wanted {
        let i = PROBED.iter().position(|probed| probed == path).unwrap();
        found.met(name);
        let Some(granted) = it.rights.get(subject).map(|all| all[i]) else {
            found.fail(format!("{name} {subject}"), instance, || "no box".into());
            continue;
        };
        if !has(granted, rights) {
            found.fail(format!("{name} {subject}"), instance, || {
                format!("{path}: {granted:?}")
            });
        }
    }
}

#[test]
fn the_plan_holds_its_promises_over_every_instance() {
    let instances = instances();
    // planned on every core, each instance once
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let answers: HashMap<Instance, Result<Access, PlanRefusal>> = std::thread::scope(|scope| {
        // every thread spawned before any is joined
        #[expect(
            clippy::needless_collect,
            reason = "joining as they're spawned would run one thread at a time"
        )]
        let chunks: Vec<_> = instances
            .chunks(instances.len().div_ceil(threads))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|instance| (*instance, access(instance)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        chunks
            .into_iter()
            .flat_map(|chunk| chunk.join().unwrap())
            .collect()
    });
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
    let mut planned = 0;
    for instance in &instances {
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
            continue;
        };
        planned += 1;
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
        hold(instance, it, &fewer, without_write, &mut found);
        hold_grants(instance, it, &mut found);
    }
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
        "P9",
        "P9 listed",
        "P10",
        "P10 listed",
        "run executes",
        "run executes listed",
        "--allow-write=",
        "--allow-read=",
        "--allow-run-in=",
        "--allow-run-write=vitest=",
        "--allow-run-write=cargo=",
        "--allow-run=cargo",
        "--allow-temp",
        "grants the closure",
        "grants --allow-write=",
        "grants --allow-read=",
        "grants --allow-run-in=",
        "grants --allow-run-write=vitest=",
        "grants --allow-run-write=cargo=",
        "grants the private directory",
        "grants a tool directory",
    ]);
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
