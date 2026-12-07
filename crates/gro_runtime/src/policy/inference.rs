//! `gro policy`'s diff: what the modules gro runs from a project reach,
//! by origin, against what its policy file accepts.
//!
//! [`run_entries`] finds what gro runs from the project: `gro.config.ts`,
//! each genfile under `src` (a module whose file name holds `.gen.`, in no
//! directory named `node_modules`, `build`, or `dist`, or starting with `.`,
//! as Gro's default `search_filters` exclude them; a config's own filters
//! aren't read), and each task the policy file lists, one with no file there
//! kept as gone. [`infer`] walks each one's graph as a command resolves it
//! (`loader/walk.rs`): imported from the entry a command generates, at the
//! project's origin, its packages matching the command's conditions, each
//! module read and its imports followed as the loader's pre-pass follows
//! them (`loader::prepass::loading_records`: `import {type A}` loads its
//! module, `import type` doesn't, `export *` and an `import()` of a string
//! literal do), the static imports first, breadth first, then each
//! `import()` in the order met, with what it reaches statically before the
//! next, so a module static imports reach has a static chain. Where the
//! walk has Gro's library, it first walks `binary_main`, which every
//! command runs, and every walk follows Gro's embedded modules' imports, so
//! the packages they reach, Gro's peers, are walked as their own. Of Gro's
//! own modules it keeps only a package gro refuses on a path of static
//! imports, which fails every command and is the project's to fix
//! (`is_the_project_s`): a peer that isn't installed or is out of Gro's
//! range, once per peer whatever the subpaths ([`RefusalWhy::Peer`]), one
//! linked back to the project, or one that doesn't resolve as a package.
//! They hold no grant, and what else they refuse, like a peer Gro doesn't
//! declare, or refuse only if an `import()` of theirs runs, is Gro's. For
//! each origin, the project and each package by
//! its real root, it keeps the kinds of grant the host modules its modules
//! import need and the host modules not on gro yet, each with a chain of
//! imports that reached it, the shortest from the first entry that did, the
//! first of static imports alone where one reached it, so an `import()` met
//! first doesn't hide a static reach; and for each entry, what gro refuses on the way (a Node built-in, a
//! host module the project imports that isn't on gro yet, an import that
//! doesn't resolve or a module that doesn't load), fatal when every import
//! from the entry to it is static, at most [`MAX_REFUSALS`] of each with a
//! count of the rest, ordered by the modules on their way in the order the
//! walk reached them, and the origins with an `import()` of a computed
//! name. Every chain marks each import on it that's an `import()` ([`Link`],
//! [`Chain::last_by_import`]). [`diff`] then sorts the packages against what
//! the file accepts, by the identity the link check uses
//! (`loader/grant.rs`): an entry accepts the package at its real root, and a
//! copy no entry can name ([`check_nameable`]) says why. What a package needs
//! that an entry could accept, a kind a package can be accepted
//! ([`is_acceptable`]) of a copy an entry can name, is kept apart from what
//! no edit to the file clears: `env` and `spawn`, a host module not on gro
//! yet, and anything a copy no entry can name needs.
//!
//! The project's own modules hold every kind under a command, scoped at each
//! call, so what they reach is told, never diffed.
//!
//! Kind: a review signal (adversary: a careless dependency, an agent's
//! drift; asset: a reviewer's picture of what the file must accept). It
//! reports what the modules gro runs import, not what runs: an `import()`
//! of a computed name is listed as unknown, an `import()` in code that never
//! runs is counted as reached, and a module handed a host module or a
//! handle, by a call or a package's re-export, a patched intrinsic, an
//! import's attributes (a JSON module imported without `with {type:
//! 'json'}` fails its load in a run, not here), a task the file doesn't
//! list, and a file changed after it read all evade it. It enforces
//! nothing: the link check refuses what an import isn't granted.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tsv_ts::UnsupportedConstruct;
use url::Url;

use super::listing::{Listed, Unnamed};
use super::{
    AcceptedPackage, CAPABILITIES, Capabilities, Installed, Policy, Unnameable, check_nameable,
    is_acceptable,
};
use crate::embed::LoadEmbed;
use crate::loader::graph::{FailureReason, LoadFailure, Reach, StripFailure};
use crate::loader::walk::{ImportWalk, ModuleImports, Step};
use crate::resolver::{
    Capability, Conditions, GRO_PACKAGE, GroModuleFault, MAX_MODULE_SIZE, ModuleFormat, NodeGroFix,
    Origin, ParsedPackages, PeerFault, Reserved, ResolveErrorKind, SourceTree, module_format,
};

/// The project's config, in its root.
pub const CONFIG_FILE: &str = "gro.config.ts";

/// The directory beneath the project's root searched for genfiles.
pub const GENFILE_DIR: &str = "src";

/// What a genfile's name holds.
const GENFILE_PATTERN: &str = ".gen.";

/// The directories the genfile search skips by name, beside any starting
/// with `.`, as Gro's default `search_filters` do.
const SKIPPED_DIRS: [&str; 3] = ["node_modules", "build", "dist"];

/// What a module gro runs from the project is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// `gro.config.ts`.
    Config,
    /// A genfile.
    Genfile,
    /// A task the policy file lists.
    ListedTask,
    /// Gro's own `binary_main`, which every command runs, walked where the
    /// walk has Gro's library.
    Gro,
}

/// A module gro runs from the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEntry {
    /// Its path.
    pub path: PathBuf,
    /// Its path relative to the project's root, a listed task's key.
    pub shown: String,
    /// What it is.
    pub kind: EntryKind,
}

/// What gro runs from a project, and the tasks its policy file lists with
/// no file there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunEntries {
    /// The config, then the genfiles by path, then the listed tasks in the
    /// file's order.
    pub entries: Vec<RunEntry>,
    /// The keys of the listed tasks with no file there, in the file's order.
    pub gone_tasks: Vec<String>,
}

impl RunEntries {
    /// How many entries are of `kind`.
    pub fn count(&self, kind: EntryKind) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.kind == kind)
            .count()
    }
}

/// What gro runs from the project whose root is `project`, a real path, as
/// the [module doc](self) says, its tasks those `policy` lists.
pub fn run_entries(project: &Path, policy: Option<&Policy>) -> RunEntries {
    let mut entries = Vec::new();
    let config = project.join(CONFIG_FILE);
    if config.is_file() {
        entries.push(RunEntry {
            path: config,
            shown: CONFIG_FILE.to_owned(),
            kind: EntryKind::Config,
        });
    }
    let mut genfiles = Vec::new();
    find_genfiles(&project.join(GENFILE_DIR), &mut genfiles);
    genfiles.sort();
    entries.extend(genfiles.into_iter().map(|path| RunEntry {
        shown: shown(&path, project),
        path,
        kind: EntryKind::Genfile,
    }));
    let mut gone_tasks = Vec::new();
    for (key, _) in policy.into_iter().flat_map(Policy::tasks) {
        let path = project.join(key);
        if path.is_file() {
            entries.push(RunEntry {
                path,
                shown: key.to_owned(),
                kind: EntryKind::ListedTask,
            });
        } else {
            gone_tasks.push(key.to_owned());
        }
    }
    RunEntries {
        entries,
        gone_tasks,
    }
}

/// Pushes each genfile beneath `dir` onto `found`: a file whose name holds
/// `.gen.` that a run loads as JS or TypeScript, in no skipped directory, a
/// link to a directory not followed and one that can't be listed skipped.
fn find_genfiles(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') || SKIPPED_DIRS.contains(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            find_genfiles(&path, found);
        } else if name.contains(GENFILE_PATTERN)
            && path.is_file()
            && matches!(
                module_format(&path, NodeGroFix::Installed),
                Ok(ModuleFormat::JavaScript | ModuleFormat::TypeScript)
            )
        {
            found.push(path);
        }
    }
}

/// `path` relative to `root` where it's beneath it, its names joined by `/`.
fn shown(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// What a module can need: a kind of grant, or a host module not on gro
/// yet, by its specifier without the extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// A kind of grant.
    Grant(Capability),
    /// A host module not on gro yet.
    Unbuilt(&'static str),
}

/// The name of the host module not on gro yet whose specifier without the
/// extension is `stem`: `net` for `@fuzdev/gro/net`.
pub fn unbuilt_name(stem: &str) -> &str {
    stem.strip_prefix(GRO_PACKAGE)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(stem)
}

/// One module of a chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hop {
    /// A module on disk, by its real path.
    File(PathBuf),
    /// A module of Gro's embedded library, by its path in Gro's `src/lib`.
    Gro(&'static str),
}

/// One module of a chain, with how the module before it imports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The module.
    pub hop: Hop,
    /// Whether the module before it imports it by an `import()`; never the
    /// entry.
    pub by_import: bool,
}

/// A chain of imports: an entry first, each module it imports in turn, and
/// last the module that imports what the chain reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain {
    /// The modules, the entry first.
    pub links: Vec<Link>,
    /// Whether the last module imports what the chain reaches by an
    /// `import()`.
    pub last_by_import: bool,
}

impl Chain {
    /// The chain of `hops`, each imported statically.
    pub fn of_static(hops: impl IntoIterator<Item = Hop>) -> Self {
        Self {
            links: hops
                .into_iter()
                .map(|hop| Link {
                    hop,
                    by_import: false,
                })
                .collect(),
            last_by_import: false,
        }
    }

    /// Whether no import on it is an `import()`.
    pub fn is_static(&self) -> bool {
        !self.last_by_import && self.links.iter().all(|link| !link.by_import)
    }

    /// This chain, its last module importing what it reaches as `reach`.
    fn reaching(mut self, reach: Reach) -> Self {
        self.last_by_import = reach != Reach::Static;
        self
    }
}

/// What an origin's modules need.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    /// The kinds of grant.
    pub capabilities: Capabilities,
    /// The host modules not on gro yet, by their specifiers without the
    /// extension, sorted.
    pub unbuilt: Vec<&'static str>,
    /// Each need with the first chain of static imports that reached it, or
    /// with none, the first chain that did.
    pub chains: Vec<(Need, Chain)>,
}

impl Needs {
    /// Adds `need`, reached by the chain `chain` makes when it's new, or
    /// when that's static and the chain it has isn't, so an `import()` an
    /// earlier entry's walk met doesn't hide a static reach.
    fn add(&mut self, need: Need, chain: impl FnOnce() -> Chain) {
        if let Some(at) = self.chains.iter().position(|(had, _)| *had == need) {
            if !self.chains[at].1.is_static() {
                let chain = chain();
                if chain.is_static() {
                    self.chains[at].1 = chain;
                }
            }
            return;
        }
        match need {
            Need::Grant(capability) => self.capabilities.insert(capability),
            Need::Unbuilt(stem) => {
                self.unbuilt.push(stem);
                self.unbuilt.sort_unstable();
            }
        }
        self.chains.push((need, chain()));
    }

    /// The chain that reached `need`, if it was.
    pub fn chain(&self, need: Need) -> Option<&Chain> {
        self.chains
            .iter()
            .find_map(|(had, chain)| (*had == need).then_some(chain))
    }

    /// Whether nothing is needed.
    pub const fn is_empty(&self) -> bool {
        self.capabilities.is_empty() && self.unbuilt.is_empty()
    }
}

/// A package whose modules the entries reach, by its real root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredPackage {
    /// The name it was first imported by.
    pub name: String,
    /// Its real root.
    pub root: PathBuf,
    /// What its modules need.
    pub needs: Needs,
}

/// Whose module something is in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Holder {
    /// The project's own.
    Project,
    /// The package of this name, as it was first imported.
    Package(String),
}

/// Why gro refuses an import, or a module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalWhy {
    /// It's a Node built-in.
    NodeBuiltin,
    /// It's a host module not on gro yet, imported by the project.
    Unbuilt,
    /// It doesn't resolve, with why, short ([`resolve_reason`]).
    Unresolved(String),
    /// It's a JS module tsv can't parse for its imports.
    Unparsed,
    /// It doesn't load, with why, short.
    Unloaded(String),
    /// It's a peer of Gro's that gro refuses, by any subpath, kept once per
    /// entry: the package's name, and why, short, of "it".
    Peer {
        /// The peer's name.
        name: String,
        /// Why, of "it" (`peer_reason`).
        why: String,
    },
}

/// What gro refuses on an entry's graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRefusal {
    /// The specifier refused, as written, none for the entry itself.
    pub specifier: Option<String>,
    /// Whether every import from the entry to it is static, so the entry
    /// fails on gro, its chain then static throughout; else it's refused
    /// only if an `import()` on the way runs.
    pub fatal: bool,
    /// Why.
    pub why: RefusalWhy,
    /// The chain to the module that imports it, the entry alone for the
    /// entry itself.
    pub chain: Chain,
}

/// One entry's graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredEntry {
    /// Its path relative to the project's root.
    pub shown: String,
    /// What it is.
    pub kind: EntryKind,
    /// What gro refuses on its graph, each specifier once by the origin
    /// importing it and each of Gro's peers once, at most [`MAX_REFUSALS`]
    /// fatal ones and as many others, ordered by their chains' modules in
    /// the order the walk reached them.
    pub refused: Vec<EntryRefusal>,
    /// How many more fatal refusals there were.
    pub more_fatal: usize,
    /// How many more refusals there were that aren't fatal.
    pub more_if_run: usize,
    /// Whose modules on its graph have an `import()` of a computed name,
    /// the project first, then by name.
    pub computed: Vec<Holder>,
}

impl InferredEntry {
    /// Whether it fails on gro: a refusal every import to is static.
    pub fn fails(&self) -> bool {
        self.refused.iter().any(|refusal| refusal.fatal)
    }
}

/// What the modules gro runs from a project reach.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inference {
    /// Each entry's graph, in [`RunEntries`]' order.
    pub entries: Vec<InferredEntry>,
    /// What the project's own modules need.
    pub project: Needs,
    /// The packages whose modules need anything, by name, then root.
    pub packages: Vec<InferredPackage>,
    /// The listed tasks with no file there.
    pub gone_tasks: Vec<String>,
}

/// How [`infer`] resolves, as the command does.
#[derive(Debug, Clone, Copy, Default)]
pub struct InferOptions<'a> {
    /// The conditions packages match.
    pub conditions: Conditions,
    /// Gro's library, which a specifier of Gro's package resolves to.
    pub embed: Option<LoadEmbed>,
    /// Whether the project is Gro's own checkout.
    pub gro_checkout: bool,
    /// The `package.json` files parsed so far, which the walk's
    /// resolutions share and add to, so a run after it reads them once
    /// (`ParsedPackages`'s rule); none for a walk of its own.
    pub parsed: Option<&'a ParsedPackages>,
}

/// The most refusals an entry keeps of each kind, fatal and not, so a graph
/// built to refuse at every module costs what it lists, not its depth times
/// its size.
pub const MAX_REFUSALS: usize = 20;

/// The specifier of the module of Gro's library every command runs.
pub const BINARY_MAIN: &str = "@fuzdev/gro/binary_main.ts";

/// [`BINARY_MAIN`]'s path in Gro's `src/lib`.
const BINARY_MAIN_PATH: &str = "binary_main.ts";

/// A module's imports, each resolved.
struct Steps {
    /// Each specifier, with how it's reached and what it resolved to.
    steps: Vec<(String, Reach, Step)>,
    /// Whether it has an `import()` of a computed name.
    computed: bool,
}

/// An entry to walk: what it is, and where it starts.
struct Start<'a> {
    /// Its path relative to the project's root, or Gro's specifier.
    shown: &'a str,
    /// What it is.
    kind: EntryKind,
    /// Where it starts: its first step, and the hop a refusal of that names.
    step: Step,
    /// The hop it is.
    hop: Hop,
}

/// Walks the graph of each of `entries`, in the project whose root is
/// `project`, a real path, as the [module doc](self) says.
///
/// Where `options` hand it Gro's library, it first walks the graph of
/// [`BINARY_MAIN`], which every command runs.
///
/// Its strips recurse with a module's nesting, on the caller's stack, which
/// must hold tsv's contract (`tsv_ts::STACK_SIZE`), as a load's does.
pub fn infer(project: &Path, entries: &RunEntries, options: InferOptions<'_>) -> Inference {
    let mut walk = ImportWalk::new(
        project.to_owned(),
        options.gro_checkout,
        options.conditions,
        options.embed,
        options.parsed,
    );
    let mut starts = Vec::new();
    if options.embed.is_some() {
        starts.push(Start {
            shown: BINARY_MAIN,
            kind: EntryKind::Gro,
            step: walk.gro_module(BINARY_MAIN),
            hop: Hop::Gro(BINARY_MAIN_PATH),
        });
    }
    for entry in &entries.entries {
        starts.push(Start {
            shown: &entry.shown,
            kind: entry.kind,
            step: walk.entry(&entry.path),
            hop: Hop::File(entry.path.clone()),
        });
    }
    let mut modules = HashMap::<Url, Result<Steps, Step>>::new();
    let mut project_needs = Needs::default();
    let mut packages = BTreeMap::<PathBuf, InferredPackage>::new();
    let mut inferred = Vec::new();
    for start in starts {
        let mut out = InferredEntry {
            shown: start.shown.to_owned(),
            kind: start.kind,
            refused: Vec::new(),
            more_fatal: 0,
            more_if_run: 0,
            computed: Vec::new(),
        };
        let entry_url = match start.step {
            Step::Module(url) | Step::Embedded(url) => url,
            Step::Refused { reason, .. } => {
                out.refused.push(EntryRefusal {
                    specifier: None,
                    fatal: true,
                    why: refusal_why(&reason, project),
                    chain: Chain::of_static([start.hop]),
                });
                inferred.push(out);
                continue;
            }
            Step::Builtin(_) => {
                inferred.push(out);
                continue;
            }
        };
        // every module reached, each with the import that first did:
        // breadth first over static imports, then each `import()` in the
        // order met, with what it reaches statically before the next, so a
        // module static imports reach has a static chain
        let mut parents = HashMap::<Url, (Url, String, Reach)>::new();
        let mut order = vec![entry_url.clone()];
        let mut seen = HashSet::from([entry_url.clone()]);
        let mut dynamic = Vec::<(Url, String, Url)>::new();
        let mut next = 0;
        let mut next_dynamic = 0;
        loop {
            while let Some(url) = order.get(next).cloned() {
                next += 1;
                let read = modules
                    .entry(url.clone())
                    .or_insert_with(|| steps_of(&mut walk, &url));
                let Ok(read) = read else {
                    continue;
                };
                for (specifier, reach, step) in &read.steps {
                    let (Step::Module(module) | Step::Embedded(module)) = step else {
                        continue;
                    };
                    if *reach != Reach::Static {
                        dynamic.push((url.clone(), specifier.clone(), module.clone()));
                    } else if seen.insert(module.clone()) {
                        parents.insert(
                            module.clone(),
                            (url.clone(), specifier.clone(), Reach::Static),
                        );
                        order.push(module.clone());
                    }
                }
            }
            let Some((importer, specifier, module)) = dynamic.get(next_dynamic).cloned() else {
                break;
            };
            next_dynamic += 1;
            if seen.insert(module.clone()) {
                parents.insert(module.clone(), (importer, specifier, Reach::Dynamic));
                order.push(module);
            }
        }
        let position: HashMap<&Url, usize> = order
            .iter()
            .enumerate()
            .map(|(at, url)| (url, at))
            .collect();
        // a refusal's place: its importer's chain, by each module's position
        let place = |url: &Url| {
            let mut at = vec![position[url]];
            let mut url = url;
            while let Some((importer, ..)) = parents.get(url) {
                at.push(position[importer]);
                url = importer;
            }
            at.reverse();
            at
        };
        let mut places = Vec::<Vec<usize>>::new();
        let statics = static_modules(&entry_url, &modules);
        let chain = |url: &Url| chain_to(url, &parents, &walk);
        let mut refused_once = HashSet::<(Option<PathBuf>, String, bool)>::new();
        for url in &order {
            let holder = match walk.origin(url) {
                Some(Origin::Project) => Holder::Project,
                Some(Origin::Package { name, .. }) => Holder::Package(name.clone()),
                // Gro's library holds no grant, and what it refuses of its
                // own, or on a path only an `import()` of its reaches, is
                // Gro's to fix; a package every command needs, a peer, is
                // the project's to install
                Some(Origin::Embedded) => {
                    let Some(Ok(read)) = modules.get(url) else {
                        continue;
                    };
                    for (specifier, reach, step) in &read.steps {
                        let Step::Refused { reason } = step else {
                            continue;
                        };
                        let fatal = statics.contains(url) && *reach == Reach::Static;
                        if !fatal || !is_the_project_s(reason) {
                            continue;
                        }
                        let once = match reason {
                            FailureReason::Resolve(ResolveErrorKind::GroPeer { name, .. }) => {
                                format!("peer {name}")
                            }
                            _ => specifier.clone(),
                        };
                        if refused_once.insert((None, once, fatal))
                            && keep(&mut out, fatal, || EntryRefusal {
                                specifier: Some(specifier.clone()),
                                fatal,
                                why: refusal_why(reason, project),
                                chain: chain(url).reaching(*reach),
                            })
                        {
                            places.push(place(url));
                        }
                    }
                    continue;
                }
                None => continue,
            };
            let holder_root = walk.root(url).map(Path::to_path_buf);
            let read = match &modules[url] {
                Ok(read) => read,
                Err(Step::Refused { reason, .. }) => {
                    let fatal = statics.contains(url);
                    let importer = parents.get(url).map_or(url, |(importer, ..)| importer);
                    let kept = keep(&mut out, fatal, || {
                        let (specifier, chain) = match parents.get(url) {
                            Some((importer, specifier, reach)) => {
                                (Some(specifier.clone()), chain(importer).reaching(*reach))
                            }
                            None => (None, chain(url)),
                        };
                        EntryRefusal {
                            specifier,
                            fatal,
                            why: refusal_why(reason, project),
                            chain,
                        }
                    });
                    if kept {
                        places.push(place(importer));
                    }
                    continue;
                }
                Err(_) => continue,
            };
            if read.computed && !out.computed.contains(&holder) {
                out.computed.push(holder.clone());
            }
            let needs = match (&holder, &holder_root) {
                (Holder::Project, _) => &mut project_needs,
                (Holder::Package(name), Some(root)) => {
                    &mut packages
                        .entry(root.clone())
                        .or_insert_with(|| InferredPackage {
                            name: name.clone(),
                            root: root.clone(),
                            needs: Needs::default(),
                        })
                        .needs
                }
                // a package's module always has a root, its identity
                (Holder::Package(_), None) => continue,
            };
            for (specifier, reach, step) in &read.steps {
                match step {
                    Step::Builtin(builtin) => {
                        if let Some(capability) = builtin.grant {
                            needs.add(Need::Grant(capability), || chain(url).reaching(*reach));
                        }
                    }
                    Step::Refused {
                        reason:
                            FailureReason::Resolve(ResolveErrorKind::Reserved {
                                reserved: Reserved::Unbuilt(stem),
                                ..
                            }),
                        ..
                    } if matches!(holder, Holder::Package(_)) => {
                        needs.add(Need::Unbuilt(stem), || chain(url).reaching(*reach));
                    }
                    Step::Refused { reason, .. } => {
                        let fatal = statics.contains(url) && *reach == Reach::Static;
                        if refused_once.insert((holder_root.clone(), specifier.clone(), fatal))
                            && keep(&mut out, fatal, || EntryRefusal {
                                specifier: Some(specifier.clone()),
                                fatal,
                                why: refusal_why(reason, project),
                                chain: chain(url).reaching(*reach),
                            })
                        {
                            places.push(place(url));
                        }
                    }
                    Step::Module(_) | Step::Embedded(_) => {}
                }
            }
        }
        // by place, stably, so the modules on the way are in the walk's order
        let mut placed: Vec<_> = places.into_iter().zip(out.refused).collect();
        placed.sort_by(|a, b| a.0.cmp(&b.0));
        out.refused = placed.into_iter().map(|(_, refusal)| refusal).collect();
        out.computed.sort();
        inferred.push(out);
    }
    let mut packages: Vec<InferredPackage> = packages
        .into_values()
        .filter(|package| !package.needs.is_empty())
        .collect();
    packages.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    Inference {
        entries: inferred,
        project: project_needs,
        packages,
        gone_tasks: entries.gone_tasks.clone(),
    }
}

/// Keeps the refusal `refusal` makes in `entry` while it holds fewer than
/// [`MAX_REFUSALS`] that are `fatal` or not as it is, else counts it, making
/// none, so a refusal past the cap costs no chain; whether it kept it.
fn keep(entry: &mut InferredEntry, fatal: bool, refusal: impl FnOnce() -> EntryRefusal) -> bool {
    let held = entry
        .refused
        .iter()
        .filter(|held| held.fatal == fatal)
        .count();
    if held < MAX_REFUSALS {
        entry.refused.push(refusal());
        return true;
    }
    if fatal {
        entry.more_fatal += 1;
    } else {
        entry.more_if_run += 1;
    }
    false
}

/// Whether `reason`, refusing an import of Gro's own library, is the
/// project's to fix: what its install holds where Gro's library looks for a
/// package, a peer of Gro's that isn't installed or is out of Gro's range,
/// one installed as a link back to the project itself, or one whose
/// `package.json`, files, or directories don't resolve or load as a module.
/// Anything Gro's own specifiers or build decide is Gro's, like a peer Gro
/// doesn't declare or whose range it can't read, a module of Gro's that
/// isn't there, or a specifier no package lookup reads. Every kind is named,
/// so a new one is sorted here before it builds; one that can't be told
/// apart prints.
const fn is_the_project_s(reason: &FailureReason) -> bool {
    use ResolveErrorKind as K;
    let kind = match reason {
        FailureReason::Resolve(kind) => kind,
        FailureReason::Load(_) => return true,
        FailureReason::UnknownImporter
        | FailureReason::NotGranted { .. }
        | FailureReason::DriverImport
        | FailureReason::DynamicImport
        | FailureReason::StringCompiledImport => return false,
    };
    match kind {
        K::GroPeer { fault, .. } => match **fault {
            PeerFault::Missing { .. } | PeerFault::OutOfRange { .. } => true,
            PeerFault::Undeclared | PeerFault::UnreadRange(_) => false,
        },
        K::GroImportsProject { .. }
        | K::NoProjectRoot { .. }
        | K::PackageNotFound { .. }
        | K::WorldWritablePackage { .. }
        | K::NoPackageJson(_)
        | K::InvalidPackageJson { .. }
        | K::NoExports { .. }
        | K::NotExported { .. }
        | K::NoMatchingCondition { .. }
        | K::InvalidTarget { .. }
        | K::InvalidSubpath { .. }
        | K::Target { .. }
        | K::ImportTarget { .. }
        | K::NoExtension { .. }
        | K::NotFound { .. }
        | K::NotAFile
        | K::CommonJs
        | K::NotModuleType { .. }
        | K::NoTypeScope { .. }
        | K::Jsx
        | K::Declaration
        | K::SvelteModule(_)
        | K::UnsupportedExtension(_)
        | K::OutsideRoot { .. }
        | K::IntoNodeModules { .. }
        | K::IntoPackageRoot { .. }
        | K::PackageImportsProject { .. }
        | K::InNoPackage(_)
        | K::RootConflict { .. }
        | K::SymlinkLoop(_)
        | K::Io { .. }
        | K::ReadReplacedSinceFirstRead(_)
        | K::ReadReplacedSinceLookup(_)
        | K::ReadOutsideBox(..)
        | K::ReadOutsideGraph(_) => true,
        K::NodeBuiltin { .. }
        | K::ImportsNodeBuiltin { .. }
        | K::Registry
        | K::Remote
        | K::UnsupportedScheme(_)
        | K::InvalidImportSpecifier
        | K::NoImportScope { .. }
        | K::ImportNotDefined { .. }
        | K::ImportsPackage { .. }
        | K::Reserved { .. }
        | K::GroModule { .. }
        | K::NoGroLibrary(_)
        | K::OutsideGroLibrary
        | K::Empty
        | K::InvalidUrl(_)
        | K::InvalidPackageName => false,
    }
}

/// The module at `url`'s imports, each resolved, or the refusal its load
/// gives.
fn steps_of(walk: &mut ImportWalk<'_>, url: &Url) -> Result<Steps, Step> {
    let ModuleImports { imports, computed } = walk.read(url)?;
    let steps = imports
        .into_iter()
        .map(|(specifier, reach)| {
            let step = walk.resolve(&specifier, url, reach);
            (specifier, reach, step)
        })
        .collect();
    Ok(Steps { steps, computed })
}

/// The modules `entry` reaches by static imports alone, it included.
fn static_modules(entry: &Url, modules: &HashMap<Url, Result<Steps, Step>>) -> HashSet<Url> {
    let mut statics = HashSet::from([entry.clone()]);
    let mut stack = vec![entry.clone()];
    while let Some(url) = stack.pop() {
        let Some(Ok(read)) = modules.get(&url) else {
            continue;
        };
        for (_, reach, step) in &read.steps {
            if let Step::Module(module) | Step::Embedded(module) = step
                && *reach == Reach::Static
                && statics.insert(module.clone())
            {
                stack.push(module.clone());
            }
        }
    }
    statics
}

/// The chain from the entry to the module at `url`, by `parents`, each
/// module's first importer, with how it imported it, each hop as `walk`
/// resolved it; what the last module imports, static.
fn chain_to(
    url: &Url,
    parents: &HashMap<Url, (Url, String, Reach)>,
    walk: &ImportWalk<'_>,
) -> Chain {
    let mut links = vec![(url, false)];
    let mut at = url;
    while let Some((importer, _, reach)) = parents.get(at) {
        if let Some(last) = links.last_mut() {
            last.1 = *reach != Reach::Static;
        }
        links.push((importer, false));
        at = importer;
    }
    Chain {
        links: links
            .into_iter()
            .rev()
            .filter_map(|(url, by_import)| {
                walk.gro_path(url)
                    .map_or_else(
                        || url.to_file_path().ok().map(Hop::File),
                        |path| Some(Hop::Gro(path)),
                    )
                    .map(|hop| Link { hop, by_import })
            })
            .collect(),
        last_by_import: false,
    }
}

/// Why `reason` refuses, short, any path shown relative to `root` where
/// it's beneath it: never the loader's message, which carries a fix to
/// paste and the importer's own text.
fn refusal_why(reason: &FailureReason, root: &Path) -> RefusalWhy {
    match reason {
        FailureReason::Resolve(ResolveErrorKind::NodeBuiltin { .. }) => RefusalWhy::NodeBuiltin,
        FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: Reserved::Unbuilt(_),
            ..
        }) => RefusalWhy::Unbuilt,
        FailureReason::Resolve(ResolveErrorKind::GroPeer { name, fault }) => RefusalWhy::Peer {
            name: name.to_string(),
            why: peer_reason(None, fault),
        },
        FailureReason::Resolve(kind) => RefusalWhy::Unresolved(resolve_reason(kind, root)),
        FailureReason::Load(LoadFailure::ImportsUnread { .. }) => RefusalWhy::Unparsed,
        FailureReason::Load(failure) => RefusalWhy::Unloaded(load_reason(failure, root)),
        _ => RefusalWhy::Unloaded("gro can't load it".to_owned()),
    }
}

/// Why Gro's peer refuses, for `fault`, short: of the peer `name` where
/// given, else of "it".
fn peer_reason(name: Option<&str>, fault: &PeerFault) -> String {
    let it = name.map_or_else(
        || "it".to_owned(),
        |name| format!("its peer {}", json_quoted(name)),
    );
    match fault {
        PeerFault::Undeclared => name.map_or_else(
            || "Gro declares no peer by that name".to_owned(),
            |name| format!("Gro declares no peer {}", json_quoted(name)),
        ),
        PeerFault::Missing { range, .. } => format!(
            "Gro needs {it} at {}, and none is installed",
            json_quoted(range)
        ),
        PeerFault::OutOfRange {
            range,
            version: Some(version),
            ..
        } => format!(
            "Gro needs {it} at {}, and {} is installed",
            json_quoted(range),
            json_quoted(version)
        ),
        PeerFault::OutOfRange {
            range,
            version: None,
            ..
        } => format!(
            "Gro needs {it} at {}, and the one installed has no version",
            json_quoted(range)
        ),
        PeerFault::UnreadRange(range) => {
            format!("Gro's range {} for {it} can't be read", json_quoted(range))
        }
    }
}

/// The package a `package.json` at `path`, a real path, is: by its name in
/// the `node_modules` it's in, a scoped one's with its scope, or, in none,
/// the package at its directory.
fn package_name(path: &Path, root: &Path) -> String {
    let dir = path.parent().unwrap_or(path);
    let in_node_modules = dir
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .any(|above| above.file_name().is_some_and(|name| name == "node_modules"));
    if !in_node_modules {
        return format!("the package at {}", shown(dir, root));
    }
    named_package(path)
}

/// The package a `package.json` at `path` in a `node_modules` is, by its
/// directory's name, a scoped one's with its scope.
fn named_package(path: &Path) -> String {
    let dir = path.parent().unwrap_or(path);
    let name = dir
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    match dir
        .parent()
        .and_then(Path::file_name)
        .map(|scope| scope.to_string_lossy())
    {
        Some(scope) if scope.starts_with('@') => format!("{scope}/{name}"),
        _ => name,
    }
}

/// `text` quoted as JSON quotes it, as `package_path` quotes a name: a
/// quote or a control character in it escaped, so it can't end its quotes.
pub fn json_quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// Why `kind` refuses a specifier, short, as the clause after "because",
/// with no fix and any path shown relative to `root` where it's beneath it.
pub fn resolve_reason(kind: &ResolveErrorKind, root: &Path) -> String {
    use ResolveErrorKind as K;
    match kind {
        K::NodeBuiltin { name, .. } => format!("{} is a Node built-in", json_quoted(name)),
        K::ImportsNodeBuiltin { name, .. } => {
            format!(
                "package.json's \"imports\" map it to the Node built-in {}",
                json_quoted(name)
            )
        }
        K::Registry => "it's a registry specifier".to_owned(),
        K::Remote => "it's a remote or inline specifier".to_owned(),
        K::UnsupportedScheme(scheme) => {
            format!(
                "the scheme {} isn't supported",
                json_quoted(&format!("{scheme}:"))
            )
        }
        K::InvalidImportSpecifier => "it's no # specifier a package can map".to_owned(),
        K::NoImportScope { .. } => "no package.json above it maps # specifiers".to_owned(),
        K::ImportNotDefined { package_json, .. } => {
            format!("{} doesn't map it", shown(package_json, root))
        }
        K::ImportsPackage { .. } => {
            "package.json's \"imports\" target for it names a package".to_owned()
        }
        K::Reserved { reserved, .. } => match reserved {
            Reserved::JsSpelling(builtin) => {
                format!(
                    "it's the .js spelling of {}",
                    json_quoted(builtin.specifier)
                )
            }
            Reserved::Respelled(builtin) => {
                format!("it respells {}", json_quoted(builtin.specifier))
            }
            Reserved::Unbuilt(stem) => {
                format!("{} isn't on gro yet", json_quoted(&format!("{stem}.ts")))
            }
            Reserved::Split(split) => format!(
                "Gro has no {}, whose members are modules of their own",
                json_quoted(&format!("{}.ts", split.stem))
            ),
        },
        K::GroModule { path, fault } => {
            let path = json_quoted(path);
            match fault {
                GroModuleFault::NodeOnly(_) => format!("Gro's module {path} runs only on Node"),
                GroModuleFault::Missing => format!("Gro has no module {path}"),
                GroModuleFault::Internal => format!("Gro's module {path} is internal"),
                GroModuleFault::JsSpelling => {
                    format!("it's the .js spelling of Gro's module {path}")
                }
            }
        }
        K::NoGroLibrary(None) => "this gro holds no copy of Gro's library".to_owned(),
        K::NoGroLibrary(Some(why)) => {
            format!("this gro's copy of Gro's library doesn't load ({why})")
        }
        K::OutsideGroLibrary => "it leaves Gro's library".to_owned(),
        K::GroImportsProject { .. } => "Gro's library imports no module of the project".to_owned(),
        K::GroPeer { name, fault } => peer_reason(Some(name), fault),
        K::Empty => "it's empty".to_owned(),
        K::InvalidUrl(_) => "it's no valid URL".to_owned(),
        K::InvalidPackageName => "it's no valid package name".to_owned(),
        K::NoProjectRoot { .. } => "no project's package.json is above its importer".to_owned(),
        K::PackageNotFound { .. } => "no such package is installed".to_owned(),
        K::WorldWritablePackage { dir, .. } => {
            format!(
                "it's found through {}, which is world-writable",
                shown(dir, root)
            )
        }
        K::NoPackageJson(dir) => format!("{} has no package.json", shown(dir, root)),
        K::InvalidPackageJson { path, .. } => format!("{} isn't valid", shown(path, root)),
        K::NoExports { package_json, .. } => {
            format!(
                "{} declares no \"exports\"",
                package_name(package_json, root)
            )
        }
        K::NotExported {
            subpath,
            package_json,
            ..
        } => format!(
            "{} doesn't export {}",
            package_name(package_json, root),
            json_quoted(subpath)
        ),
        K::NoMatchingCondition { field, subpath, .. } => format!(
            "no condition gro matches in {} for {}",
            json_quoted(&field.to_string()),
            json_quoted(subpath)
        ),
        K::InvalidTarget { key, .. } => format!("its target for {} is invalid", json_quoted(key)),
        K::InvalidSubpath { .. } => "its subpath is invalid".to_owned(),
        K::Target { error, .. } | K::ImportTarget { error, .. } => resolve_reason(error, root),
        K::NoExtension { .. } => "it names no extension".to_owned(),
        K::NotFound { .. } => "nothing is there".to_owned(),
        K::NotAFile => "it's no regular file".to_owned(),
        K::CommonJs => "it's CommonJS".to_owned(),
        K::NotModuleType { package_json } => format!(
            "{} doesn't set \"type\": \"module\"",
            shown(package_json, root)
        ),
        K::NoTypeScope { .. } => "no package.json above it sets \"type\": \"module\"".to_owned(),
        K::Jsx => "it's JSX".to_owned(),
        K::Declaration => "it holds only types".to_owned(),
        K::SvelteModule(_) => "it's a Svelte module, which only the Node gro compiles".to_owned(),
        K::UnsupportedExtension(extension) => {
            format!(
                "{} doesn't load as a module",
                json_quoted(&format!(".{extension}"))
            )
        }
        K::OutsideRoot { .. } => "it leaves its importer's root".to_owned(),
        K::IntoNodeModules { .. } => "it reaches into node_modules by a path".to_owned(),
        K::IntoPackageRoot { .. } => "it reaches into another root by a path".to_owned(),
        K::PackageImportsProject { .. } => "a package reaches the project's own modules".to_owned(),
        K::InNoPackage(_) => "it's in no package".to_owned(),
        K::RootConflict { .. } => "it lies in two roots".to_owned(),
        K::SymlinkLoop(_) => "it leads into a symlink loop".to_owned(),
        K::Io { path, kind, .. } => format!("{} can't be read ({kind})", shown(path, root)),
        K::ReadReplacedSinceFirstRead(_) | K::ReadReplacedSinceLookup(_) => {
            "a file changed while gro read it".to_owned()
        }
        K::ReadOutsideBox(..) | K::ReadOutsideGraph(_) => {
            "it's outside what the run reads".to_owned()
        }
    }
}

/// Why `failure` refuses a module's load, short, as the clause after
/// "because", any path shown relative to `root` where it's beneath it.
fn load_reason(failure: &LoadFailure, root: &Path) -> String {
    match failure {
        LoadFailure::Strip { failure, .. } => match failure {
            StripFailure::Parse => "it doesn't parse as TypeScript".to_owned(),
            StripFailure::TooDeep => "it nests past tsv's depth limits".to_owned(),
            StripFailure::Unsupported(construct) => format!(
                "its TypeScript has {}, which gro doesn't strip",
                construct_name(*construct)
            ),
            StripFailure::Other => "its TypeScript doesn't strip".to_owned(),
        },
        LoadFailure::TooLarge => format!("it's over {} MiB", MAX_MODULE_SIZE >> 20),
        LoadFailure::Read(kind) => format!("it can't be read ({kind})"),
        LoadFailure::ReplacedSinceLookup => "it changed while gro read it".to_owned(),
        LoadFailure::Format(kind) => resolve_reason(kind, root),
        LoadFailure::ModuleType(_) => "its import's type doesn't match it".to_owned(),
        _ => "gro can't load it".to_owned(),
    }
}

/// What a construct the strip refuses is, as a reason names it.
const fn construct_name(construct: UnsupportedConstruct) -> &'static str {
    match construct {
        UnsupportedConstruct::Enum => "an enum",
        UnsupportedConstruct::ValueNamespace => "a namespace holding a value",
        UnsupportedConstruct::ParameterProperty => "a parameter property",
        UnsupportedConstruct::ImportEquals => "an import =",
        UnsupportedConstruct::ExportEquals => "an export =",
        UnsupportedConstruct::TypeAssertion => "an angle-bracket type assertion",
        UnsupportedConstruct::AssertionGrouping => {
            "an as or satisfies that regroups its expression"
        }
        _ => "runtime semantics",
    }
}

/// A package the entries reach that needs what the file doesn't accept it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsAcceptance {
    /// Its name: its entry's in the policy file where it has one.
    pub name: String,
    /// Its real root.
    pub root: PathBuf,
    /// What it needs and isn't accepted, with the chains that reached it.
    pub needs: Needs,
    /// Why no entry can name it, where none can.
    pub unnameable: Option<Unnameable>,
}

/// A project's policy file against what gro runs from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyDiff {
    /// Packages reached that need what the file doesn't accept them and an
    /// entry of it could: a kind a package can be accepted, of a copy an
    /// entry can name, by name, then root.
    pub needs_acceptance: Vec<NeedsAcceptance>,
    /// Packages reached that need what no edit to the file accepts: a kind
    /// no package can be accepted yet, a host module not on gro yet, or
    /// anything of a copy no entry can name, by name, then root.
    pub cannot_accept: Vec<NeedsAcceptance>,
    /// What the file accepts that nothing gro runs imports, by name, with
    /// why.
    pub unreached: Vec<(Listed, Unnamed)>,
    /// The listed tasks with no file there.
    pub gone_tasks: Vec<String>,
}

impl PolicyDiff {
    /// Whether the file accepts what the packages reached need and nothing
    /// more, and lists no task that's gone.
    pub const fn matches(&self) -> bool {
        self.needs_acceptance.is_empty()
            && self.cannot_accept.is_empty()
            && self.unreached.is_empty()
            && self.gone_tasks.is_empty()
    }
}

/// Sorts `inference`, of the project at `project`, a real path, against
/// `packages`, those its policy file accepts. `tree` is read for whether an
/// entry can name a package no entry names.
pub fn diff(
    tree: &impl SourceTree,
    project: &Path,
    packages: &[AcceptedPackage],
    inference: &Inference,
) -> PolicyDiff {
    let mut needs_acceptance = Vec::new();
    let mut cannot_accept = Vec::new();
    for package in &inference.packages {
        let entry = packages
            .iter()
            .find(|accepted| accepted.is_at(&package.root));
        let accepted =
            |capability: Capability| entry.is_some_and(|entry| entry.accepted.accepts(capability));
        let unaccepted = package
            .needs
            .capabilities
            .iter()
            .any(|capability| !accepted(capability));
        if !unaccepted && package.needs.unbuilt.is_empty() {
            continue;
        }
        let unnameable = match entry {
            Some(_) => None,
            None => check_nameable(tree, project, &package.name, &package.root).err(),
        };
        let mut clearable = Needs::default();
        let mut uncleared = Needs::default();
        for capability in package.needs.capabilities.iter() {
            if accepted(capability) {
                continue;
            }
            let need = Need::Grant(capability);
            let sorted = if is_acceptable(capability) && unnameable.is_none() {
                &mut clearable
            } else {
                &mut uncleared
            };
            sorted.add(need, || chain_of(&package.needs, need));
        }
        for stem in &package.needs.unbuilt {
            let need = Need::Unbuilt(stem);
            uncleared.add(need, || chain_of(&package.needs, need));
        }
        let name = entry.map_or_else(|| package.name.clone(), |entry| entry.name.clone());
        for (needs, sorted) in [
            (clearable, &mut needs_acceptance),
            (uncleared, &mut cannot_accept),
        ] {
            if !needs.is_empty() {
                sorted.push(NeedsAcceptance {
                    name: name.clone(),
                    root: package.root.clone(),
                    needs,
                    unnameable: unnameable.clone(),
                });
            }
        }
    }
    needs_acceptance.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    cannot_accept.sort_by(|a, b| (&a.name, &a.root).cmp(&(&b.name, &b.root)));
    let mut unreached = Vec::new();
    for package in packages {
        let reached = inference
            .packages
            .iter()
            .find(|inferred| package.is_at(&inferred.root))
            .map_or_else(Capabilities::default, |inferred| {
                inferred.needs.capabilities
            });
        let unnamed: Capabilities = CAPABILITIES
            .into_iter()
            .filter(|capability| {
                package.accepted.accepts(*capability) && !reached.contains(*capability)
            })
            .collect();
        if unnamed.is_empty() {
            continue;
        }
        let why = match &package.installed {
            Installed::Nowhere => Unnamed::NotInstalled,
            Installed::Unread(kind) => Unnamed::Unread(kind.clone()),
            Installed::At(_) => Unnamed::Read,
        };
        unreached.push((
            Listed {
                name: package.name.clone(),
                capabilities: unnamed,
            },
            why,
        ));
    }
    unreached.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    PolicyDiff {
        needs_acceptance,
        cannot_accept,
        unreached,
        gone_tasks: inference.gone_tasks.clone(),
    }
}

/// The chain that reached `need` in `needs`, empty where none did.
fn chain_of(needs: &Needs, need: Need) -> Chain {
    needs
        .chain(need)
        .cloned()
        .unwrap_or_else(|| Chain::of_static([]))
}

#[cfg(test)]
mod tests;
