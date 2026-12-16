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
//! to the kernel for a sample of instances. Gro's own code is no subject
//! here: its rights are the run's box met with its `fs` roots, which the
//! plan doesn't hold.
//!
//! An instance is a layout of `node_modules` (a directory, absent, or linked
//! to another checkout's), whether the run is unbounded (`gro run` of an
//! entry in no project, so writing nothing of the root but by a flag and
//! granting no tool) and writes the root, none, one, another, or all of the
//! table's tools that write, and up
//! to [`MAX_FLAGS`] grant flags: the write flags (`--allow-write=`, and
//! `--allow-run-write=` for vitest and for cargo) each naming one of
//! [`DIRS`] (the root, above it, an ordinary entry, a dot-entry, a tool
//! directory, `node_modules`, where a linked one leads, another checkout,
//! home, and outside it), `--allow-read=` and `--allow-run-in=` the root,
//! an entry, or outside it, and `--allow-temp`. Each property counts the
//! answers that met its hypothesis, and fails when none did, so a property
//! over nothing fails. The plan refuses an instance exactly where the
//! plan's module doc owes a refusal, so no instance drops out of the product
//! unnoticed.
//!
//! Its bounds, beside the model's (`confine::model`): one directory per
//! flag, each flag's real path the one it names, one fixed set of root
//! entries, the declared packages, the system's facts, and the environment
//! fixed, and P11 to P15 out of a plan's reach. The model holds nothing of
//! Landlock's refer rule, so a move across rules (P6's stated exception) is
//! out of its reach.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::plan::table_tools;
use crate::confine::model::Model;
use crate::confine::needs::{NeededProgram, RunNeeds};
use crate::confine::plan::{
    BoxFacts, BoxInputs, BoxPlan, DirFlag, EntryKind, GrantedFlagDir, LinkedRoot, NodeModules,
    PlanRefusal, ProgramFile, RuleSource, RunWriteDir, RunWriteGrant, ToolWrites, TopEntry,
};
use crate::confine::program::ProgramWrites;
use crate::confine::rules::Rights;
use crate::confine::tool_dirs::{ToolDir, ToolDirs};

const ROOT: &str = "/h/dev/p";
const POLICY_FILE: &str = "/h/dev/p/gro.policy.json";
/// Where the linked layout's `node_modules` leads.
const LINKED_NM: &str = "/h/dev/other/node_modules";
/// The run's private directory, where the plan anchors it.
const PRIVATE_TEMP: &str = "/tmp/run";
/// The root's entries no write of the root reaches (P2).
const KEPT: [&str; 4] = [
    "/h/dev/p/.env",
    "/h/dev/p/.git",
    "/h/dev/p/.svelte-kit",
    "/h/dev/p/node_modules",
];

/// The most grant flags an instance names. Two or three together catch a
/// fault in how flags meet that one at a time misses.
const MAX_FLAGS: usize = 3;

/// What a flag may name.
const DIRS: &[&str] = &[
    ROOT,
    "/h/dev",
    "/h/dev/p/src",
    "/h/dev/p/.git",
    "/h/dev/p/.svelte-kit",
    "/h/dev/p/.svelte-kit/types",
    "/h/dev/p/node_modules",
    "/h/dev/p/node_modules/.vite",
    LINKED_NM,
    "/h/dev/other",
    "/h/.ssh",
    OUT,
];

/// A directory outside the home directory.
const OUT: &str = "/out";

/// The index of `dir` in [`DIRS`].
fn dir_index(dir: &str) -> usize {
    DIRS.iter().position(|&named| named == dir).unwrap()
}

/// The paths each subject's rights are asked at, beside a file in each tool
/// directory ([`PROBED`]).
const PATHS: &[&str] = &[
    ROOT,
    "/h/dev/p/new",
    "/h/dev/p/src/a.ts",
    "/h/dev/p/dist/a.js",
    "/h/dev/p/package.json",
    POLICY_FILE,
    "/h/dev/p/hard.txt",
    "/h/dev/p/LINK.md",
    "/h/dev/p/.env",
    "/h/dev/p/.git/hooks/x",
    "/h/dev/p/.svelte-kit/x",
    "/h/dev/p/node_modules/zod/x",
    "/h/dev/p/node_modules/.vite/deps/x",
    "/h/dev/other/node_modules/zod/x",
    "/h/dev/other/node_modules/.vite/vitest/x",
    "/h/dev/other/.svelte-kit/x",
    "/h/dev/other/src/x",
    "/h/dev/pkg/src/x",
    "/h/m/.git/config",
    "/h/.ssh/id",
    "/h/.gitconfig",
    "/h/.cargo/config.toml",
    "/h/.rustup/toolchains/x",
    "/h/node/bin/node",
    "/h/x",
    "/h/dev/x",
    "/out/x",
    "/usr/bin/git",
    "/etc/passwd",
    "/dev/null",
    "/tmp/x",
    "/tmp/run/x",
];

/// Every path asked at: [`PATHS`], and a file in each tool directory of the
/// project.
static PROBED: LazyLock<Vec<String>> = LazyLock::new(|| {
    let tool_dirs = ToolDir::ALL
        .iter()
        .map(|dir| format!("{ROOT}/{}/x", dir.path()));
    let mut probed: Vec<String> = PATHS.iter().map(|&path| path.to_owned()).collect();
    for path in tool_dirs {
        if !probed.contains(&path) {
            probed.push(path);
        }
    }
    probed
});

/// The tools of the grants table that write, any subset of which a closure
/// may grant.
const TOOLS: [&str; 3] = ["svelte-check", "svelte-kit", "vitest"];

/// The subset of [`TOOLS`] holding `name` alone, by bit.
fn tool_bit(name: &str) -> usize {
    1 << TOOLS.iter().position(|&tool| tool == name).unwrap()
}

/// The program `--allow-run-write=` names beside cargo.
const VITEST: &str = "node_modules/.bin/vitest";

/// How an instance's `node_modules` is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Layout {
    Directory,
    Absent,
    Linked,
}

/// Whether cargo is granted, and the directory `--allow-run-write=cargo=`
/// names, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Cargo {
    No,
    Granted,
    RunWrite(usize),
}

/// One instance of the product: the run's shape and its grant flags, each
/// flag's directory an index of [`DIRS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Instance {
    layout: Layout,
    unbounded: bool,
    writes_root: bool,
    /// A subset of [`TOOLS`], by bit.
    tools: usize,
    write: Option<usize>,
    read: Option<usize>,
    run_in: Option<usize>,
    /// The directory `--allow-run-write=vitest=` names.
    vitest: Option<usize>,
    cargo: Cargo,
    temp: bool,
}

impl Instance {
    /// How many grant flags it names.
    fn flags(&self) -> usize {
        [
            self.write.is_some(),
            self.read.is_some(),
            self.run_in.is_some(),
            self.vitest.is_some(),
            self.cargo != Cargo::No,
            matches!(self.cargo, Cargo::RunWrite(_)),
            self.temp,
        ]
        .into_iter()
        .filter(|&on| on)
        .count()
    }

    /// Each instance with one of its flags fewer, named by the flag, for P6.
    fn each_one_fewer(&self) -> Vec<(&'static str, Self)> {
        let mut fewer = Vec::new();
        if self.write.is_some() {
            fewer.push((
                "--allow-write=",
                Self {
                    write: None,
                    ..*self
                },
            ));
        }
        if self.read.is_some() {
            fewer.push((
                "--allow-read=",
                Self {
                    read: None,
                    ..*self
                },
            ));
        }
        if self.run_in.is_some() {
            fewer.push((
                "--allow-run-in=",
                Self {
                    run_in: None,
                    ..*self
                },
            ));
        }
        if self.vitest.is_some() {
            fewer.push((
                "--allow-run-write=vitest=",
                Self {
                    vitest: None,
                    ..*self
                },
            ));
        }
        if self.temp {
            fewer.push((
                "--allow-temp",
                Self {
                    temp: false,
                    ..*self
                },
            ));
        }
        match self.cargo {
            Cargo::No => {}
            Cargo::Granted => fewer.push((
                "--allow-run=cargo",
                Self {
                    cargo: Cargo::No,
                    ..*self
                },
            )),
            Cargo::RunWrite(_) => fewer.push((
                "--allow-run-write=cargo=",
                Self {
                    cargo: Cargo::Granted,
                    ..*self
                },
            )),
        }
        fewer
    }

    /// Whether a flag names a directory in the project's `node_modules`
    /// where it's a link, whose real path would be where it leads, not the
    /// one named: no run plans that.
    fn through_the_link(&self) -> bool {
        let cargo = match self.cargo {
            Cargo::RunWrite(dir) => Some(dir),
            Cargo::No | Cargo::Granted => None,
        };
        self.layout == Layout::Linked
            && [self.write, self.read, self.run_in, self.vitest, cargo]
                .into_iter()
                .flatten()
                .any(|dir| under(DIRS[dir], &format!("{ROOT}/node_modules")))
    }

    /// The directory `--allow-run-write=` names for `program`, if any.
    fn run_write_of(&self, program: &str) -> Option<&'static str> {
        let dir = match program {
            VITEST => self.vitest,
            "cargo" => match self.cargo {
                Cargo::RunWrite(dir) => Some(dir),
                _ => None,
            },
            _ => None,
        };
        dir.map(|dir| DIRS[dir])
    }
}

/// The project's facts: an entry of each kind the plan tells apart, the
/// policy file among them, `node_modules` as `layout` has it, among the
/// entries as `BoxFacts::read` lists it, a linked package, git's home
/// config, and cargo's reads under home when it's granted.
fn facts(instance: &Instance) -> BoxFacts {
    let entry = |name: &str, kind| TopEntry {
        name: name.into(),
        kind,
    };
    let file = EntryKind::File { links: 1 };
    let node_modules = match instance.layout {
        Layout::Directory => Some(EntryKind::Directory),
        Layout::Absent => None,
        Layout::Linked => Some(EntryKind::Symlink),
    };
    let entries = [
        Some(entry(".env", file)),
        Some(entry(".git", EntryKind::Directory)),
        Some(entry(".svelte-kit", EntryKind::Directory)),
        Some(entry("LINK.md", EntryKind::Symlink)),
        Some(entry("dist", EntryKind::Directory)),
        Some(entry("gro.policy.json", file)),
        Some(entry("hard.txt", EntryKind::File { links: 2 })),
        node_modules.map(|kind| entry("node_modules", kind)),
        // an entry in no project has no `package.json` at or above it
        (!instance.unbounded).then(|| entry("package.json", file)),
        Some(entry("src", EntryKind::Directory)),
    ];
    BoxFacts {
        entries: entries.into_iter().flatten().collect(),
        node_modules: match instance.layout {
            Layout::Directory => NodeModules::Directory,
            Layout::Absent => NodeModules::Absent,
            Layout::Linked => NodeModules::Link {
                real: LINKED_NM.into(),
                present: ToolDirs::EMPTY,
                checkout: true,
                main_checkout: false,
            },
        },
        system: vec![
            ("/bin".into(), EntryKind::Symlink),
            ("/lib64".into(), EntryKind::Directory),
        ],
        // a package is linked into `node_modules`, so an absent one links none
        linked: if instance.layout == Layout::Absent {
            Vec::new()
        } else {
            vec![LinkedRoot {
                real: "/h/dev/pkg".into(),
                entry: "/h/dev/p/node_modules/pkg".into(),
            }]
        },
        git_home: vec!["/h/.gitconfig".into()],
        git_dirs: vec!["/h/m/.git".into()],
        git_fault: None,
        need_reads: if instance.cargo == Cargo::No {
            Vec::new()
        } else {
            vec![
                ("/h/.cargo/config.toml".into(), RuleSource::CargoConfig),
                ("/h/.rustup/toolchains".into(), RuleSource::RustupToolchains),
            ]
        },
        need_fault: None,
        // a policy file is the project's, so the one an entry in no project
        // holds is an ordinary file, as `BoxFacts::read` takes it
        policy_file: (!instance.unbounded).then(|| "gro.policy.json".into()),
    }
}

/// The run's inputs: the tools of the instance's subset under `node`, cargo
/// by its flag, and each flag's directory, real where it's named.
fn inputs(instance: &Instance, tool_sets: &[BTreeMap<String, ToolWrites>]) -> BoxInputs {
    let cargo = instance.cargo != Cargo::No;
    let spawns = may_start(instance);
    let mut programs = Vec::new();
    if instance.tools != 0 {
        programs.push(ProgramFile::Node {
            found: "/h/node/bin/node".into(),
            real: "/h/node/bin/node".into(),
            script: false,
        });
    }
    if cargo {
        programs.push(ProgramFile::Direct {
            real: "/usr/bin/cargo".into(),
        });
    }
    let flags = [
        (DirFlag::Read, instance.read),
        (DirFlag::Write, instance.write),
        (DirFlag::RunIn, instance.run_in),
    ]
    .into_iter()
    .filter_map(|(flag, dir)| {
        dir.map(|dir| GrantedFlagDir {
            flag,
            dir: DIRS[dir].into(),
            real: DIRS[dir].into(),
        })
    })
    .collect();
    let run_writes = [(VITEST, "vitest"), ("cargo", "cargo")]
        .into_iter()
        .filter_map(|(program, named)| {
            instance.run_write_of(program).map(|dir| RunWriteGrant {
                program: program.into(),
                dirs: vec![RunWriteDir {
                    named: named.into(),
                    dir: dir.into(),
                    real: dir.into(),
                }],
            })
        })
        .collect();
    let rustup = Path::new("/h/.cargo/bin/rustup");
    let needs = RunNeeds::of(
        cargo.then_some(("cargo", Some(rustup))),
        tools_start(instance),
    );
    assert!(!cargo || needs.reads(NeededProgram::Cargo));
    BoxInputs {
        root: ROOT.into(),
        unbounded: instance.unbounded,
        writes_root: instance.writes_root,
        tools: tool_sets[instance.tools].clone(),
        spawns,
        // `gro run`'s declares nothing
        declared: if instance.unbounded {
            BTreeSet::new()
        } else {
            ["@sveltejs/kit", "vite", "vitest"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        },
        programs,
        flag_programs: cargo,
        flags,
        run_writes,
        temp: instance.temp,
        home: Some("/h".into()),
        needs,
        ..BoxInputs::default()
    }
}

/// Whether the run may start a program: it grants one by name (a tool of
/// the table, cargo) or names an exec root with `--allow-run-in=`, as
/// `gro_cli`'s `NamedGrant::grants_programs` has it.
fn may_start(instance: &Instance) -> bool {
    instance.tools != 0 || instance.cargo != Cargo::No || instance.run_in.is_some()
}

/// Whether the run's tools may start a program, so it takes the reads of
/// what tools run (git's): a command's run that may start one, never
/// `gro run`'s, which an entry in no project is (`start.rs`'s
/// `RunStart::needs`).
fn tools_start(instance: &Instance) -> bool {
    !instance.unbounded && may_start(instance)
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
fn access(
    instance: &Instance,
    tool_sets: &[BTreeMap<String, ToolWrites>],
) -> Result<Access, PlanRefusal> {
    let plan = BoxPlan::for_run(&inputs(instance, tool_sets), &facts(instance))?;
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
    let write = instance.write.map(|dir| DIRS[dir]);
    let run_writes: Vec<&str> = [VITEST, "cargo"]
        .into_iter()
        .filter_map(|program| instance.run_write_of(program))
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
/// reaches: the project's entries where it's the root, whose per-entry rules
/// leave the rest out, and all of `dir` otherwise.
fn reaches(instance: &Instance, dir: &str, path: &str) -> bool {
    if dir == ROOT {
        entries(instance).contains(&path)
    } else {
        under(path, dir)
    }
}

/// The probed entries a write of the whole project reaches: [`ENTRIES`],
/// and, for an entry in no project, which has no `package.json`, its
/// `gro.policy.json`, an ordinary file there.
fn entries(instance: &Instance) -> Vec<&'static str> {
    if instance.unbounded {
        vec![ENTRIES[0], ENTRIES[1], POLICY_FILE]
    } else {
        ENTRIES.to_vec()
    }
}

/// Whether `subject` reads `path`, under the home directory and outside the
/// project, for one of P9's reasons, as `box.md`'s reads list them and
/// `program.rs` keeps them for a program: what a grant flag names
/// (`--allow-read=` and `--allow-run-in=` for every subject,
/// `--allow-write=` for the run alone, and what `--allow-run-write=` names
/// for the program it names and for the run), the pinned `node`, and,
/// bounded, the project's linked package where `node_modules` is there and
/// where a linked `node_modules` leads, git's home config and git directories where the run's tools may
/// start a program, and cargo's config and rustup's toolchains where cargo
/// is granted. Nothing else under the home directory is read, so a reason
/// the box drops fails as a right it adds does.
fn readable_under_home(instance: &Instance, subject: &str, path: &str) -> bool {
    let run = subject == RUN;
    let named = |dir: Option<usize>| dir.is_some_and(|dir| under(path, DIRS[dir]));
    let run_write = [VITEST, "cargo"]
        .into_iter()
        .filter(|&program| run || program == subject)
        .filter_map(|program| instance.run_write_of(program))
        .any(|dir| reaches(instance, dir, path));
    let bounded = !instance.unbounded;
    let cargo = instance.cargo != Cargo::No;
    let git = tools_start(instance);
    let reasons = [
        (git, "/h/.gitconfig"),
        (git, "/h/m/.git"),
        (instance.tools != 0, "/h/node/bin/node"),
        (bounded && instance.layout != Layout::Absent, "/h/dev/pkg"),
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
/// system's programs; where the run may start a program, the pinned `node`,
/// and, bounded, the project's `node_modules` where it's a directory, the
/// linked package where `node_modules` is there, and where a linked
/// `node_modules` leads; what
/// `--allow-run-in=` names; for cargo, a rustup proxy here, rustup's
/// toolchains and what `--allow-run-write=` names for it; and, for the run's
/// box alone, its private directory where it has one. The run's box executes
/// cargo's two besides, as the plan's module doc says, since a program's box
/// nests in it. A program's own
/// temporary directory is in no plan.
fn executable(instance: &Instance, subject: &str, path: &str) -> bool {
    let run = subject == RUN;
    let bounded = !instance.unbounded;
    let starts = may_start(instance);
    let cargo = if run {
        instance.cargo != Cargo::No
    } else {
        subject == "cargo"
    };
    let node_modules = format!("{ROOT}/node_modules");
    let allowed = [
        (true, "/usr"),
        (true, "/lib64"),
        (starts && instance.tools != 0, "/h/node/bin/node"),
        (
            starts && bounded && instance.layout == Layout::Directory,
            node_modules.as_str(),
        ),
        (
            starts && bounded && instance.layout != Layout::Absent,
            "/h/dev/pkg",
        ),
        (
            starts && bounded && instance.layout == Layout::Linked,
            LINKED_NM,
        ),
        (cargo, "/h/.rustup/toolchains"),
        (run && (instance.temp || starts), PRIVATE_TEMP),
    ];
    allowed.iter().any(|&(on, dir)| on && under(path, dir))
        || instance.run_in.is_some_and(|dir| under(path, DIRS[dir]))
        || (cargo
            && instance
                .run_write_of("cargo")
                .is_some_and(|dir| reaches(instance, dir, path)))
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
/// instance with one flag fewer, `tool_sets` the tools each instance's
/// subset grants.
fn hold(
    instance: &Instance,
    it: &Access,
    fewer: &[(&'static str, &Access)],
    without_write: Option<&Access>,
    tool_sets: &[BTreeMap<String, ToolWrites>],
    found: &mut Found,
) {
    // P3's hypothesis: a check-mode run, naming no write flag
    let check_mode = !instance.writes_root
        && instance.write.is_none()
        && instance.vitest.is_none()
        && !matches!(instance.cargo, Cargo::RunWrite(_));
    // P7: no rule that writes covers the root's directory or one above it,
    // its hypothesis gro's own code writing the whole project
    if instance.writes_root || instance.write == Some(dir_index(ROOT)) {
        found.met("P7");
    }
    for rule in &it.writing_rules {
        if Path::new(ROOT).starts_with(rule) {
            found.fail("P7".into(), instance, || format!("{rule:?}"));
        }
    }
    for (subject, rights) in &it.rights {
        let program = subject != RUN;
        let run_write = program.then(|| instance.run_write_of(subject)).flatten();
        // what the instance's tools write, taken from its inputs, not the plan
        let own_tool_dirs: Vec<ToolDir> = tool_sets[instance.tools]
            .get(subject)
            .map_or_default(|tool| tool.tool_dirs.iter().collect());
        for (path, &rights) in PROBED.iter().zip(rights) {
            let path = path.as_str();
            // P9: what's readable under the home directory is there for a
            // listed reason, and each listed reason is readable
            if under(path, "/h") && !under(path, ROOT) {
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
                    .map(|dir| DIRS[dir])
                    .chain(instance.run_write_of("cargo"))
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

/// The entries a write of the whole project reaches: a directory, a file in
/// one, and a file at the root, which an entry in no project lacks.
const ENTRIES: [&str; 3] = [
    "/h/dev/p/src/a.ts",
    "/h/dev/p/dist/a.js",
    "/h/dev/p/package.json",
];

/// Holds the half of the box the promises leave out: what a flag, the
/// closure, or the table's tools ask for, each subject is granted, at every
/// probed path it names, so a flag the plan drops fails here and not only
/// in the plan's chosen cases.
fn hold_grants(
    instance: &Instance,
    it: &Access,
    tool_sets: &[BTreeMap<String, ToolWrites>],
    found: &mut Found,
) {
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
    // a directory a write flag names: the project's entries where it's the
    // root, whose per-entry rules leave the rest out
    let written = |dir: &str| -> Vec<&'static str> {
        if dir == ROOT {
            entries(instance)
        } else {
            named(dir)
        }
    };
    if instance.writes_root {
        for path in written(ROOT) {
            wanted.push(("grants the closure", RUN, path, read_write));
        }
    }
    if let Some(dir) = instance.write {
        for path in written(DIRS[dir]) {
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
        if let Some(dir) = dir {
            for path in named(DIRS[dir]) {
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
        if let Some(dir) = instance.run_write_of(program) {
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
    if instance.temp || may_start(instance) {
        wanted.push((
            "grants the private directory",
            RUN,
            "/tmp/run/x",
            read_write | Rights::EXECUTE,
        ));
    }
    // a tool directory in `node_modules` is written only where that's a
    // directory: an absent one holds none, and a linked one's are where it
    // leads, through a link the model doesn't follow
    for (program, tool) in &tool_sets[instance.tools] {
        let tool_dirs = tool.tool_dirs.iter();
        for dir in
            tool_dirs.filter(|dir| !dir.in_node_modules() || instance.layout == Layout::Directory)
        {
            let path = format!("{ROOT}/{}/x", dir.path());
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

/// Every instance of the product naming at most [`MAX_FLAGS`] flags.
fn instances() -> Vec<Instance> {
    let any = || std::iter::once(None).chain((0..DIRS.len()).map(Some));
    // the root, an entry, and outside the project
    let some =
        || std::iter::once(None).chain([ROOT, "/h/dev/p/src", OUT].map(|dir| Some(dir_index(dir))));
    let mut all = Vec::new();
    for layout in [Layout::Directory, Layout::Absent, Layout::Linked] {
        for unbounded in [false, true] {
            for writes_root in [false, true] {
                // none, one tool, another, and all of them
                let all_tools = (1 << TOOLS.len()) - 1;
                for tools in [0, tool_bit("svelte-kit"), tool_bit("vitest"), all_tools] {
                    // an entry in no project is `gro run`'s, whose code
                    // writes nothing it isn't granted and which grants no
                    // program of the table
                    if unbounded && (writes_root || tools != 0) {
                        continue;
                    }
                    for write in any() {
                        for vitest in any() {
                            if vitest.is_some() && tools & tool_bit("vitest") == 0 {
                                continue;
                            }
                            let cargos = std::iter::once(Cargo::No)
                                .chain(std::iter::once(Cargo::Granted))
                                .chain((0..DIRS.len()).map(Cargo::RunWrite));
                            for cargo in cargos {
                                for read in some() {
                                    for run_in in some() {
                                        for temp in [false, true] {
                                            let instance = Instance {
                                                layout,
                                                unbounded,
                                                writes_root,
                                                tools,
                                                write,
                                                read,
                                                run_in,
                                                vitest,
                                                cargo,
                                                temp,
                                            };
                                            if instance.flags() <= MAX_FLAGS
                                                && !instance.through_the_link()
                                            {
                                                all.push(instance);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    all
}

#[test]
fn the_plan_holds_its_promises_over_every_instance() {
    let tool_sets: Vec<_> = (0..1 << TOOLS.len())
        .map(|set: usize| {
            let names: Vec<_> = TOOLS
                .iter()
                .enumerate()
                .filter(|(bit, _)| set & (1 << bit) != 0)
                .map(|(_, &name)| name)
                .collect();
            table_tools(&names)
        })
        .collect();
    let instances = instances();
    // planned on every core, each instance once
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let answers: HashMap<Instance, Result<Access, PlanRefusal>> = std::thread::scope(|scope| {
        let tool_sets = &tool_sets;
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
                        .map(|instance| (*instance, access(instance, tool_sets)))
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
        let fewer: Vec<_> = instance
            .each_one_fewer()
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
        hold(instance, it, &fewer, without_write, &tool_sets, &mut found);
        hold_grants(instance, it, &tool_sets, &mut found);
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
