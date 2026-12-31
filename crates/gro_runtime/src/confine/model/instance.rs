//! The instances of a run the box's model is asked about, each described
//! once and placed under a base directory.
//!
//! The description is an instance's layout, its run's inputs, the facts its
//! disk gives, and the paths probed. The plan's properties
//! (`confine/tests/properties.rs`) read it at the base `/`, and `gro_cli`'s
//! `run_box` at a scratch directory, so the instances the kernel checks are
//! ones the properties assert over.
//!
//! An instance is a layout of `node_modules` (a directory, absent, or linked
//! to another checkout's), whether the run is unbounded (`gro run` of an
//! entry in no project, whose root holds no `package.json` and whose
//! `gro.policy.json` is an ordinary file, writing nothing of the root but by
//! a flag and granting no tool) and writes the root, the tools of the
//! grants table its closure grants that write ([`ToolSet`]), whether it
//! grants git beside them, and up to [`MAX_FLAGS`] grant flags, each naming
//! a [`Place`]. Its paths are written as under `/`; [`Places`] puts them
//! under a base.
//!
//! [`SAMPLE`] names the instances `run_box` lays out on disk
//! ([`Instance::materialize`]) and holds to the kernel, its facts read there
//! held to these.
//!
//! The facts are what a disk laid out so gives `BoxFacts::read`: the root's
//! `.git` a directory, so git reads no directory outside it; a package
//! linked into `node_modules`, so an absent one links none, and an entry in
//! no project, whose box reads no package, none; and git's home config and
//! cargo's and rustup's files only for a run that may start each. The
//! system's directories are fixed here, where the machine's are its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::confine::needs::RunNeeds;
use crate::confine::plan::{
    BoxFacts, BoxInputs, DirFlag, EntryKind, GrantedFlagDir, LinkedRoot, NodeModules, ProgramFile,
    RuleSource, RunWriteDir, RunWriteGrant, ToolWrites, TopEntry,
};
use crate::confine::tool_dirs::ToolDir;
use crate::verb::table::BuiltinGrantsTable;

/// The project's root.
pub const ROOT: &str = "/h/dev/p";
/// The home directory.
pub const HOME: &str = "/h";
/// The project's policy file.
pub const POLICY_FILE: &str = "/h/dev/p/gro.policy.json";
/// Where the linked layout's `node_modules` leads: another checkout's.
pub const LINKED_NM: &str = "/h/dev/other/node_modules";
/// The package linked into `node_modules`.
pub const PACKAGE: &str = "/h/dev/pkg";
/// The pinned `node`, which a tool runs under.
pub const NODE: &str = "/h/node/bin/node";
/// Cargo's file, a proxy of rustup's, as rustup installs it.
pub const RUSTUP: &str = "/h/.cargo/bin/rustup";
/// Git's file, the system's.
pub const GIT: &str = "/usr/bin/git";
/// The program `--allow-run-write=vitest=` names.
pub const VITEST: &str = "node_modules/.bin/vitest";

/// The most grant flags an instance names. Two or three together catch a
/// fault in how flags meet that one at a time misses.
pub const MAX_FLAGS: usize = 3;

/// A directory a grant flag may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// The project's root.
    Root,
    /// The directory holding it, and other checkouts.
    Dev,
    /// An ordinary entry.
    Src,
    /// A dot-entry.
    Git,
    /// A tool directory.
    SvelteKit,
    /// A tool directory beneath another.
    SvelteKitTypes,
    /// The project's `node_modules`.
    NodeModules,
    /// A directory in it holding a tool directory.
    Vite,
    /// Where a linked `node_modules` leads.
    LinkedNodeModules,
    /// Another checkout.
    Other,
    /// A directory in the home directory.
    Ssh,
    /// A directory outside the home directory.
    Out,
}

impl Place {
    /// Every place.
    pub const ALL: [Self; 12] = [
        Self::Root,
        Self::Dev,
        Self::Src,
        Self::Git,
        Self::SvelteKit,
        Self::SvelteKitTypes,
        Self::NodeModules,
        Self::Vite,
        Self::LinkedNodeModules,
        Self::Other,
        Self::Ssh,
        Self::Out,
    ];

    /// The places `--allow-read=` and `--allow-run-in=` name: the root, an
    /// entry, and outside the project.
    pub const READ: [Self; 3] = [Self::Root, Self::Src, Self::Out];

    /// Its path, as under `/`.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Root => ROOT,
            Self::Dev => "/h/dev",
            Self::Src => "/h/dev/p/src",
            Self::Git => "/h/dev/p/.git",
            Self::SvelteKit => "/h/dev/p/.svelte-kit",
            Self::SvelteKitTypes => "/h/dev/p/.svelte-kit/types",
            Self::NodeModules => "/h/dev/p/node_modules",
            Self::Vite => "/h/dev/p/node_modules/.vite",
            Self::LinkedNodeModules => LINKED_NM,
            Self::Other => "/h/dev/other",
            Self::Ssh => "/h/.ssh",
            Self::Out => "/out",
        }
    }
}

/// How an instance's `node_modules` is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layout {
    /// A directory, installed.
    Directory,
    /// None.
    Absent,
    /// A symlink to another checkout's ([`LINKED_NM`]).
    Linked,
}

/// Whether cargo is granted (`--allow-run=cargo`), and the directory
/// `--allow-run-write=cargo=` names, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cargo {
    /// Not granted.
    No,
    /// Granted, writing nothing of its own.
    Granted,
    /// Granted, writing the place named.
    RunWrite(Place),
}

/// The tools of the grants table that write tool directories, as a
/// command's closure grants them: each set some closure of
/// `src/builtin_grants.json` grants, and no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolSet {
    /// None: `format`.
    None,
    /// `svelte-kit`: `gen`, `sync`, `lint`, and `check` with neither its
    /// typecheck nor its tests.
    SvelteKit,
    /// `svelte-check` and `svelte-kit`: `typecheck`, and `check` with no
    /// tests.
    Typecheck,
    /// `svelte-kit` and `vitest`: `test`, and `check` with no typecheck.
    Test,
    /// All three: `check`, with its typecheck and its tests.
    Check,
}

impl ToolSet {
    /// Every set.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::SvelteKit,
        Self::Typecheck,
        Self::Test,
        Self::Check,
    ];

    /// The tools' names in the grants table.
    pub const fn names(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::SvelteKit => &["svelte-kit"],
            Self::Typecheck => &["svelte-check", "svelte-kit"],
            Self::Test => &["svelte-kit", "vitest"],
            Self::Check => &["svelte-check", "svelte-kit", "vitest"],
        }
    }

    /// Whether it holds the tool named `name`.
    pub fn holds(self, name: &str) -> bool {
        self.names().contains(&name)
    }

    /// Its tools as a run grants them ([`table_tools`]).
    pub fn tools(self) -> &'static BTreeMap<String, ToolWrites> {
        static TOOLS: LazyLock<Vec<BTreeMap<String, ToolWrites>>> = LazyLock::new(|| {
            ToolSet::ALL
                .iter()
                .map(|set| table_tools(set.names()))
                .collect()
        });
        &TOOLS[self as usize]
    }
}

/// The programs of the grants table named `names` that write tool
/// directories, as a closure grants them.
///
/// Each is keyed by its name in the run (`node_modules/.bin/<name>`), with
/// the `write` the carried table names for it.
///
/// # Panics
///
/// Panics when the carried table doesn't parse, which its test refuses, or
/// names no program `name`.
#[expect(
    clippy::unwrap_used,
    reason = "a test's description: the carried table and its names are fixed"
)]
pub fn table_tools(names: &[&str]) -> BTreeMap<String, ToolWrites> {
    let table = BuiltinGrantsTable::carried().unwrap();
    names
        .iter()
        .filter_map(|&name| {
            let grant = table
                .builtins
                .values()
                .flatten()
                .flat_map(|grants| grants.programs.values())
                .find(|grant| grant.name == name)
                .unwrap();
            (!grant.write.is_empty()).then(|| {
                let tool = ToolWrites {
                    name: name.to_owned(),
                    tool_dirs: grant.write.iter().copied().collect(),
                };
                (format!("node_modules/.bin/{name}"), tool)
            })
        })
        .collect()
}

/// One instance: the run's shape and its grant flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a dimension of the product, crossed with the others"
)]
pub struct Instance {
    /// How `node_modules` is laid out.
    pub layout: Layout,
    /// Whether the run is of an entry in no project.
    pub unbounded: bool,
    /// Whether the closure writes the root.
    pub writes_root: bool,
    /// The tools the closure grants that write.
    pub tools: ToolSet,
    /// Whether the closure grants git by name, as `check`'s does beside its
    /// tools, which adds git's needs and its pinned file, the system's.
    pub git: bool,
    /// What `--allow-write=` names.
    pub write: Option<Place>,
    /// What `--allow-read=` names.
    pub read: Option<Place>,
    /// What `--allow-run-in=` names.
    pub run_in: Option<Place>,
    /// What `--allow-run-write=vitest=` names.
    pub vitest: Option<Place>,
    /// Cargo's grant.
    pub cargo: Cargo,
    /// Whether `--allow-temp` is given.
    pub temp: bool,
}

impl Instance {
    /// How many grant flags it names, `--allow-run-write=cargo=` beside the
    /// `--allow-run=cargo` it takes.
    pub fn flags(&self) -> usize {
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

    /// Whether a flag names a directory in the project's `node_modules`
    /// where it's a link, whose real path would be where it leads, not the
    /// one named: no run plans that.
    pub fn through_the_link(&self) -> bool {
        let cargo = match self.cargo {
            Cargo::RunWrite(place) => Some(place),
            Cargo::No | Cargo::Granted => None,
        };
        self.layout == Layout::Linked
            && [self.write, self.read, self.run_in, self.vitest, cargo]
                .into_iter()
                .flatten()
                .any(|place| Path::new(place.path()).starts_with(Place::NodeModules.path()))
    }

    /// Whether the run writes the root's top-level entries: its closure does,
    /// or a write flag, or one of a program's, names the root.
    pub fn writes_entries(&self) -> bool {
        self.writes_root
            || [
                self.write,
                self.run_write_of(VITEST),
                self.run_write_of("cargo"),
            ]
            .contains(&Some(Place::Root))
    }

    /// The place `--allow-run-write=` names for `program`, if any.
    pub fn run_write_of(&self, program: &str) -> Option<Place> {
        match program {
            VITEST => self.vitest,
            "cargo" => match self.cargo {
                Cargo::RunWrite(place) => Some(place),
                Cargo::No | Cargo::Granted => None,
            },
            _ => None,
        }
    }

    /// Whether the run may start a program: it grants one by name (a tool of
    /// the table, git, cargo) or names an exec root with `--allow-run-in=`, as
    /// `gro_cli`'s `NamedGrant::grants_programs` has it.
    pub fn may_start(&self) -> bool {
        self.tools != ToolSet::None || self.git || self.cargo != Cargo::No || self.run_in.is_some()
    }

    /// Whether the run's tools may start a program, so it takes the reads of
    /// what tools run (git's): a command's run that may start one, never
    /// `gro run`'s, which an entry in no project is (`gro_cli`'s
    /// `RunStart::needs`).
    pub fn tools_start(&self) -> bool {
        !self.unbounded && self.may_start()
    }

    /// The run's inputs at `places`: the tools of its set under the pinned
    /// `node`, git as the system's, cargo by its flag as a proxy of
    /// rustup's, and each flag's directory, real where it's named.
    pub fn inputs(&self, places: &Places) -> BoxInputs {
        let cargo = self.cargo != Cargo::No;
        let rustup = places.layout(RUSTUP);
        let mut programs = Vec::new();
        if self.tools != ToolSet::None {
            programs.push(ProgramFile::Node {
                found: places.layout(NODE),
                real: places.layout(NODE),
                script: false,
            });
        }
        if self.git {
            programs.push(ProgramFile::Direct {
                real: PathBuf::from(GIT),
            });
        }
        if cargo {
            programs.push(ProgramFile::Direct {
                real: rustup.clone(),
            });
        }
        let flags = [
            (DirFlag::Read, self.read),
            (DirFlag::Write, self.write),
            (DirFlag::RunIn, self.run_in),
        ]
        .into_iter()
        .filter_map(|(flag, place)| {
            place.map(|place| GrantedFlagDir {
                flag,
                dir: places.layout(place.path()).display().to_string(),
                real: places.layout(place.path()),
            })
        })
        .collect();
        let run_writes = [(VITEST, "vitest"), ("cargo", "cargo")]
            .into_iter()
            .filter_map(|(program, named)| {
                self.run_write_of(program).map(|place| RunWriteGrant {
                    program: program.into(),
                    dirs: vec![RunWriteDir {
                        named: named.into(),
                        dir: places.layout(place.path()).display().to_string(),
                        real: places.layout(place.path()),
                    }],
                })
            })
            .collect();
        let granted = [
            self.git.then_some(("git", Some(Path::new(GIT)))),
            cargo.then_some(("cargo", Some(rustup.as_path()))),
        ];
        let needs = RunNeeds::of(granted.into_iter().flatten(), self.tools_start());
        BoxInputs {
            root: places.layout(ROOT),
            unbounded: self.unbounded,
            writes_root: self.writes_root,
            tools: self.tools.tools().clone(),
            spawns: self.may_start(),
            // `gro run`'s declares nothing
            declared: if self.unbounded {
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
            temp: self.temp,
            home: Some(places.layout(HOME)),
            needs,
            ..BoxInputs::default()
        }
    }

    /// The facts its disk gives at `places`: an entry of each kind the plan
    /// tells apart, the policy file among them, `node_modules` as `layout`
    /// has it, the package linked into it, git's home config where the
    /// run's tools may start a program, and cargo's config and rustup's
    /// toolchains where cargo is granted. The system's directories are
    /// fixed: a split `/lib64` beside a merged `/bin`.
    pub fn facts(&self, places: &Places) -> BoxFacts {
        let entry = |name: &str, kind| TopEntry {
            name: name.into(),
            kind,
        };
        let file = EntryKind::File { links: 1 };
        let node_modules = match self.layout {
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
            (!self.unbounded).then(|| entry("package.json", file)),
            Some(entry("src", EntryKind::Directory)),
        ];
        let cargo = self.cargo != Cargo::No;
        BoxFacts {
            entries: entries.into_iter().flatten().collect(),
            node_modules: match self.layout {
                Layout::Directory => NodeModules::Directory,
                Layout::Absent => NodeModules::Absent,
                Layout::Linked => NodeModules::Link {
                    real: places.layout(LINKED_NM),
                    present: std::iter::once(ToolDir::Vitest).collect(),
                    checkout: true,
                    main_checkout: false,
                },
            },
            system: vec![
                ("/bin".into(), EntryKind::Symlink),
                ("/lib64".into(), EntryKind::Directory),
            ],
            // a package is linked into `node_modules`, so an absent one
            // links none, and an entry in no project's box reads none
            linked: if self.layout == Layout::Absent || self.unbounded {
                Vec::new()
            } else {
                vec![LinkedRoot {
                    real: places.layout(PACKAGE),
                    entry: places.layout("/h/dev/p/node_modules/pkg"),
                }]
            },
            git_home: if self.tools_start() {
                vec![places.layout("/h/.gitconfig")]
            } else {
                Vec::new()
            },
            // the root's `.git` is a directory
            git_dirs: Vec::new(),
            git_fault: None,
            need_reads: if cargo {
                vec![
                    (
                        places.layout("/h/.cargo/config.toml"),
                        RuleSource::CargoConfig,
                    ),
                    (
                        places.layout("/h/.rustup/toolchains"),
                        RuleSource::RustupToolchains,
                    ),
                ]
            } else {
                Vec::new()
            },
            need_fault: None,
            // a policy file is the project's, so the one an entry in no
            // project holds is an ordinary file, as `BoxFacts::read` takes it
            policy_file: (!self.unbounded).then(|| "gro.policy.json".into()),
        }
    }
}

/// Every instance naming at most [`MAX_FLAGS`] flags, but those naming a
/// directory through a linked `node_modules` ([`Instance::through_the_link`]).
///
/// One granting git names no flag: git's needs pass it variables and its
/// file is the system's, so it adds no rule a flag meets.
pub fn instances() -> Vec<Instance> {
    let any = || std::iter::once(None).chain(Place::ALL.map(Some));
    let some = || std::iter::once(None).chain(Place::READ.map(Some));
    let mut all = Vec::new();
    for layout in [Layout::Directory, Layout::Absent, Layout::Linked] {
        for unbounded in [false, true] {
            for writes_root in [false, true] {
                for (tools, git) in ToolSet::ALL.into_iter().flat_map(|tools| {
                    // a closure grants git only beside its tools
                    std::iter::once((tools, false))
                        .chain((tools != ToolSet::None).then_some((tools, true)))
                }) {
                    // an entry in no project is `gro run`'s, whose code
                    // writes nothing it isn't granted and which grants no
                    // program of the table
                    if unbounded && (writes_root || tools != ToolSet::None) {
                        continue;
                    }
                    for write in any() {
                        for vitest in any() {
                            if vitest.is_some() && !tools.holds("vitest") {
                                continue;
                            }
                            let cargos = [Cargo::No, Cargo::Granted]
                                .into_iter()
                                .chain(Place::ALL.map(Cargo::RunWrite));
                            for cargo in cargos {
                                for read in some() {
                                    for run_in in some() {
                                        for temp in [false, true] {
                                            let instance = Instance {
                                                layout,
                                                unbounded,
                                                writes_root,
                                                tools,
                                                git,
                                                write,
                                                read,
                                                run_in,
                                                vitest,
                                                cargo,
                                                temp,
                                            };
                                            // git adds no rule a flag meets,
                                            // so it's crossed with the
                                            // closure's dimensions alone
                                            let flags = instance.flags();
                                            if flags <= MAX_FLAGS
                                                && !(git && flags > 0)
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

/// An instance naming no flag: a project's, `node_modules` installed, its
/// closure writing nothing and granting no tool.
const PLAIN: Instance = Instance {
    layout: Layout::Directory,
    unbounded: false,
    writes_root: false,
    tools: ToolSet::None,
    git: false,
    write: None,
    read: None,
    run_in: None,
    vitest: None,
    cargo: Cargo::No,
    temp: false,
};

/// The instances `gro_cli`'s `run_box` holds to the kernel, each by its
/// name, and each one of [`instances`], which the properties hold.
///
/// They are check mode granting git, and a write of the root, a flag of
/// each kind outside the project and inside it, a write flag and a run-write
/// directory on a tool directory and on a dot-entry, a linked
/// `node_modules` whose target a flag names, cargo writing a directory it
/// then executes and writing the root, the private directory granted, an
/// absent `node_modules`, and an entry in no project, read by a flag and
/// written by flags naming its root; then the instances, linked or
/// unbounded, that show the kernel what no other does
/// (`properties.rs`'s `the_sample_shows_the_kernel_each_reason`).
pub const SAMPLE: &[(&str, Instance)] = &[
    (
        "check",
        Instance {
            tools: ToolSet::Check,
            git: true,
            ..PLAIN
        },
    ),
    (
        "write",
        Instance {
            writes_root: true,
            tools: ToolSet::SvelteKit,
            ..PLAIN
        },
    ),
    (
        "flags_outside",
        Instance {
            tools: ToolSet::Test,
            write: Some(Place::Other),
            read: Some(Place::Out),
            run_in: Some(Place::Out),
            ..PLAIN
        },
    ),
    (
        "flags_inside",
        Instance {
            tools: ToolSet::Test,
            write: Some(Place::Src),
            read: Some(Place::Root),
            run_in: Some(Place::Src),
            ..PLAIN
        },
    ),
    (
        "tool_dirs",
        Instance {
            tools: ToolSet::Test,
            write: Some(Place::SvelteKit),
            vitest: Some(Place::Vite),
            ..PLAIN
        },
    ),
    (
        "dot_entry",
        Instance {
            tools: ToolSet::Test,
            write: Some(Place::Git),
            vitest: Some(Place::Git),
            ..PLAIN
        },
    ),
    (
        "linked",
        Instance {
            layout: Layout::Linked,
            writes_root: true,
            tools: ToolSet::Test,
            write: Some(Place::LinkedNodeModules),
            ..PLAIN
        },
    ),
    (
        "cargo",
        Instance {
            cargo: Cargo::RunWrite(Place::Out),
            ..PLAIN
        },
    ),
    (
        "cargo_root",
        Instance {
            tools: ToolSet::SvelteKit,
            cargo: Cargo::RunWrite(Place::Root),
            ..PLAIN
        },
    ),
    (
        "temp",
        Instance {
            write: Some(Place::Src),
            temp: true,
            ..PLAIN
        },
    ),
    (
        "absent",
        Instance {
            layout: Layout::Absent,
            writes_root: true,
            tools: ToolSet::Check,
            ..PLAIN
        },
    ),
    (
        "unbounded",
        Instance {
            layout: Layout::Linked,
            unbounded: true,
            read: Some(Place::Src),
            write: Some(Place::Out),
            ..PLAIN
        },
    ),
    (
        "unbounded_written",
        Instance {
            layout: Layout::Linked,
            unbounded: true,
            write: Some(Place::Root),
            cargo: Cargo::RunWrite(Place::Root),
            ..PLAIN
        },
    ),
    (
        "linked_check",
        Instance {
            layout: Layout::Linked,
            tools: ToolSet::Check,
            read: Some(Place::Out),
            vitest: Some(Place::Root),
            ..PLAIN
        },
    ),
    (
        "linked_cargo_other",
        Instance {
            layout: Layout::Linked,
            writes_root: true,
            tools: ToolSet::Check,
            vitest: Some(Place::Out),
            cargo: Cargo::RunWrite(Place::Other),
            ..PLAIN
        },
    ),
    (
        "linked_run_in",
        Instance {
            layout: Layout::Linked,
            tools: ToolSet::Check,
            write: Some(Place::Root),
            run_in: Some(Place::Out),
            vitest: Some(Place::Other),
            ..PLAIN
        },
    ),
    (
        "linked_writes_other",
        Instance {
            layout: Layout::Linked,
            writes_root: true,
            write: Some(Place::Other),
            ..PLAIN
        },
    ),
    (
        "linked_tools_write_other",
        Instance {
            layout: Layout::Linked,
            writes_root: true,
            tools: ToolSet::Check,
            write: Some(Place::Other),
            ..PLAIN
        },
    ),
    (
        "linked_write_root",
        Instance {
            layout: Layout::Linked,
            write: Some(Place::Root),
            ..PLAIN
        },
    ),
    (
        "unbounded_types",
        Instance {
            unbounded: true,
            write: Some(Place::SvelteKitTypes),
            cargo: Cargo::RunWrite(Place::NodeModules),
            ..PLAIN
        },
    ),
    (
        "unbounded_node_modules",
        Instance {
            unbounded: true,
            write: Some(Place::NodeModules),
            ..PLAIN
        },
    ),
    (
        "unbounded_node_modules_cargo",
        Instance {
            unbounded: true,
            write: Some(Place::NodeModules),
            cargo: Cargo::RunWrite(Place::Root),
            ..PLAIN
        },
    ),
    (
        "unbounded_linked_root",
        Instance {
            layout: Layout::Linked,
            unbounded: true,
            write: Some(Place::Root),
            ..PLAIN
        },
    ),
    (
        "unbounded_linked_root_cargo",
        Instance {
            layout: Layout::Linked,
            unbounded: true,
            write: Some(Place::Root),
            cargo: Cargo::Granted,
            ..PLAIN
        },
    ),
];

impl Instance {
    /// Lays out its disk under `base`: a directory of each place, a file
    /// or a copy of `true` at each probe of the layout, the root's entries as
    /// its facts have them (`hard.txt`'s other name in `/out`), and
    /// `node_modules` as `layout` has it, the package linked into it and into
    /// the other checkout's. Every tool directory is made already, as a run
    /// that ran its tools before leaves them.
    ///
    /// # Errors
    ///
    /// Returns the first error making it, or reading `/usr/bin/true`.
    pub fn materialize(&self, base: &Path) -> std::io::Result<()> {
        let at = |path: &str| base.join(path.trim_start_matches('/'));
        let made = |path: &str| {
            self.layout == Layout::Directory
                || !Path::new(path).starts_with(Place::NodeModules.path())
        };
        let dirs = Place::ALL.iter().map(|place| place.path()).chain(["/tmp"]);
        for dir in dirs.filter(|dir| made(dir)) {
            std::fs::create_dir_all(at(dir))?;
        }
        let real_true = std::fs::canonicalize("/usr/bin/true")?;
        for probe in probes() {
            let At::Layout(path) = &probe.at else {
                continue;
            };
            if !self.on_disk(&probe) || path == "/h/dev/p/hard.txt" {
                continue;
            }
            let file = at(path);
            match probe.kind {
                ProbeKind::Dir => std::fs::create_dir_all(&file)?,
                ProbeKind::File => {
                    std::fs::create_dir_all(parent_of(&file))?;
                    let json = file
                        .extension()
                        .is_some_and(|extension| extension == "json");
                    std::fs::write(&file, if json { "{}" } else { "" })?;
                }
                ProbeKind::Exec => {
                    std::fs::create_dir_all(parent_of(&file))?;
                    std::fs::copy(&real_true, &file)?;
                }
                ProbeKind::SystemFile | ProbeKind::SystemDir | ProbeKind::ModelOnly => {}
            }
        }
        for package in ["/h/dev/other", PACKAGE] {
            std::fs::write(at(package).join("package.json"), "{}")?;
        }
        std::fs::write(at("/out/hard.txt"), "")?;
        std::fs::hard_link(at("/out/hard.txt"), at("/h/dev/p/hard.txt"))?;
        std::os::unix::fs::symlink("package.json", at("/h/dev/p/LINK.md"))?;
        std::os::unix::fs::symlink("../../pkg", at("/h/dev/other/node_modules/pkg"))?;
        match self.layout {
            Layout::Directory => {
                std::os::unix::fs::symlink("../../pkg", at("/h/dev/p/node_modules/pkg"))?;
            }
            Layout::Absent => {}
            Layout::Linked => {
                std::os::unix::fs::symlink("../other/node_modules", at(Place::NodeModules.path()))?;
            }
        }
        Ok(())
    }

    /// Whether the kernel can be asked about `probe` on its laid out disk
    /// ([`Instance::materialize`]): there, and not through a symlink, for a
    /// probe not asked of the model alone.
    pub fn on_disk(&self, probe: &Probe) -> bool {
        match (&probe.at, probe.kind) {
            (_, ProbeKind::ModelOnly) => false,
            (At::Layout(path), _) => {
                let in_node_modules = Path::new(path).starts_with(Place::NodeModules.path());
                (self.layout == Layout::Directory || !in_node_modules)
                    && !(self.unbounded && path == PACKAGE_JSON)
            }
            (At::System(_) | At::Private, _) => true,
        }
    }
}

/// The project's `package.json`, which an entry in no project lacks.
const PACKAGE_JSON: &str = "/h/dev/p/package.json";

/// The directory holding `path`.
fn parent_of(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// Where an instance's paths are: its layout under `base`, and the run's
/// private directory, which the run makes where it chooses.
#[derive(Debug, Clone)]
pub struct Places {
    /// The directory the layout's `/` is.
    pub base: PathBuf,
    /// The run's private directory.
    pub private: PathBuf,
}

impl Places {
    /// The path of the layout's `path`, written as under `/`.
    pub fn layout(&self, path: &str) -> PathBuf {
        self.base.join(path.trim_start_matches('/'))
    }

    /// Where `at` is.
    pub fn of(&self, at: &At) -> PathBuf {
        match at {
            At::Layout(path) => self.layout(path),
            At::System(path) => PathBuf::from(path),
            At::Private => self.private.clone(),
        }
    }
}

/// Where a probed path is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum At {
    /// In the layout, as under `/`.
    Layout(String),
    /// On the machine, wherever the layout is.
    System(&'static str),
    /// The run's private directory.
    Private,
}

/// What a probed path is, and so how the kernel is asked about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKind {
    /// A regular file: read and written.
    File,
    /// A file read only, outside the layout.
    SystemFile,
    /// A directory: listed, an entry made, and a symlink made.
    Dir,
    /// A directory listed only, outside the layout.
    SystemDir,
    /// A copy of `true`: executed.
    Exec,
    /// Asked of the model alone: a file the run would make, whose rights
    /// are its directory's, or a symlink, which the model follows no rule
    /// of.
    ModelOnly,
}

/// A path each subject's rights are asked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// Where it is.
    pub at: At,
    /// What it is.
    pub kind: ProbeKind,
}

/// The paths of the layout probed, as under `/`, each with its kind.
const LAYOUT_PROBES: &[(&str, ProbeKind)] = &[
    (ROOT, ProbeKind::Dir),
    ("/h/dev/p/new", ProbeKind::ModelOnly),
    ("/h/dev/p/package.json", ProbeKind::File),
    (POLICY_FILE, ProbeKind::File),
    ("/h/dev/p/hard.txt", ProbeKind::File),
    ("/h/dev/p/LINK.md", ProbeKind::ModelOnly),
    ("/h/dev/p/.env", ProbeKind::File),
    ("/h/dev/p/src", ProbeKind::Dir),
    ("/h/dev/p/src/a.ts", ProbeKind::File),
    ("/h/dev/p/src/true", ProbeKind::Exec),
    ("/h/dev/p/dist", ProbeKind::Dir),
    ("/h/dev/p/dist/a.js", ProbeKind::File),
    ("/h/dev/p/.git", ProbeKind::Dir),
    ("/h/dev/p/.git/hooks/x", ProbeKind::File),
    ("/h/dev/p/.svelte-kit/x", ProbeKind::File),
    ("/h/dev/p/node_modules/zod", ProbeKind::Dir),
    ("/h/dev/p/node_modules/zod/x", ProbeKind::File),
    ("/h/dev/p/node_modules/.bin/true", ProbeKind::Exec),
    ("/h/dev/p/node_modules/.vite", ProbeKind::Dir),
    ("/h/dev/p/node_modules/.vite/deps/x", ProbeKind::File),
    ("/h/dev/other", ProbeKind::Dir),
    ("/h/dev/other/src", ProbeKind::Dir),
    ("/h/dev/other/src/x", ProbeKind::File),
    ("/h/dev/other/.svelte-kit/x", ProbeKind::File),
    (LINKED_NM, ProbeKind::Dir),
    ("/h/dev/other/node_modules/zod/x", ProbeKind::File),
    ("/h/dev/other/node_modules/.bin/true", ProbeKind::Exec),
    ("/h/dev/other/node_modules/.vite/vitest/x", ProbeKind::File),
    (PACKAGE, ProbeKind::Dir),
    ("/h/dev/pkg/src/x", ProbeKind::File),
    ("/h/dev/pkg/true", ProbeKind::Exec),
    ("/h/dev/x", ProbeKind::File),
    ("/h/m/.git/config", ProbeKind::File),
    (HOME, ProbeKind::Dir),
    ("/h/x", ProbeKind::File),
    ("/h/true", ProbeKind::Exec),
    ("/h/.ssh/id", ProbeKind::File),
    ("/h/.gitconfig", ProbeKind::File),
    ("/h/.cargo/config.toml", ProbeKind::File),
    (RUSTUP, ProbeKind::Exec),
    ("/h/.rustup/toolchains/x/bin/true", ProbeKind::Exec),
    (NODE, ProbeKind::Exec),
    ("/out", ProbeKind::Dir),
    ("/out/x", ProbeKind::File),
    ("/out/true", ProbeKind::Exec),
    ("/tmp/x", ProbeKind::File),
];

/// The machine's paths probed, each with its kind.
const SYSTEM_PROBES: &[(&str, ProbeKind)] = &[
    ("/dev/null", ProbeKind::File),
    ("/etc/passwd", ProbeKind::SystemFile),
    ("/proc/cpuinfo", ProbeKind::SystemFile),
    ("/proc/self/status", ProbeKind::SystemFile),
    ("/usr/bin", ProbeKind::SystemDir),
    ("/usr/bin/true", ProbeKind::Exec),
];

/// Every path probed: the layout's, each tool directory of the project, the
/// machine's, and the run's private directory.
pub fn probes() -> Vec<Probe> {
    let tool_dirs = ToolDir::ALL
        .iter()
        .map(|dir| (format!("{ROOT}/{}", dir.path()), ProbeKind::Dir));
    let mut probes: Vec<Probe> = Vec::new();
    for (path, kind) in LAYOUT_PROBES
        .iter()
        .map(|&(path, kind)| (path.to_owned(), kind))
        .chain(tool_dirs)
    {
        let at = At::Layout(path);
        if !probes.iter().any(|probe| probe.at == at) {
            probes.push(Probe { at, kind });
        }
    }
    probes.extend(SYSTEM_PROBES.iter().map(|&(path, kind)| Probe {
        at: At::System(path),
        kind,
    }));
    probes.push(Probe {
        at: At::Private,
        kind: ProbeKind::Dir,
    });
    probes
}
