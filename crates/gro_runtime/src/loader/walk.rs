//! A project's modules walked as a command of Gro's resolves them, for
//! `gro policy`'s inference (`policy::inference`): each entry imported from
//! the entry a command generates, at the project's origin, and each module
//! read and its imports resolved by the loader's own steps, the pre-pass's
//! read ([`read_one`]) and [`resolve_into`]. A module of Gro's embedded
//! library is read from its code, as the loader serves it.
//!
//! It imports no builtin: an import of one resolves as eval's would, refused
//! with the builtin named, which is how the walk learns what a module
//! imports. It runs no JS, checks no grant, and holds no box, so a file a
//! command's box would refuse is read here, and refused in the run.

use std::path::{Path, PathBuf};

use url::Url;

use super::Refused;
use super::boxed::BoxCheck;
use super::graph::{FailureReason, Graph, Reach, Reached, Record, Recording};
use super::prepass::{read_one, specifiers};
use super::resolve::{Granting, resolve_into};
use super::strip::js_module_imports;
use crate::GENERATED_ENTRY_URL;
use crate::bootstrap::Instances;
use crate::embed::LoadEmbed;
use crate::resolver::{Builtin, Conditions, DiskTree, Origin, OutsideBoxFix, Roots};

/// A command's graph of a project's modules, walked one import at a time.
pub struct ImportWalk {
    /// The graph, its entry the one a command generates.
    graph: Graph,
    /// The reads' check, which admits every read.
    reach: BoxCheck,
}

/// What a module imports, read once.
#[derive(Debug, Clone, Default)]
pub struct ModuleImports {
    /// The specifiers that load a module, each with how it's reached.
    pub imports: Vec<(String, Reach)>,
    /// Whether it has an `import()` of a name built at run time.
    pub computed: bool,
}

/// What one specifier resolved to.
#[derive(Debug, Clone)]
pub enum Step {
    /// A module on disk, by its URL.
    Module(Url),
    /// A builtin, imported.
    Builtin(&'static Builtin),
    /// A module of Gro's embedded library, which holds no grant, by its
    /// URL.
    Embedded(Url),
    /// Refused, with why.
    Refused {
        /// Why.
        reason: FailureReason,
    },
}

impl ImportWalk {
    /// A walk of the project whose root is `root`, a real path, Gro's own
    /// checkout when `gro_checkout`, its packages matching `conditions`, a
    /// specifier of Gro's package resolving to the copy `embed` gives.
    pub fn new(
        root: PathBuf,
        gro_checkout: bool,
        conditions: Conditions,
        embed: Option<LoadEmbed>,
    ) -> Self {
        #[expect(
            clippy::expect_used,
            reason = "a constant URL, which run's tests parse"
        )]
        let url = Url::parse(GENERATED_ENTRY_URL).expect("the generated entry's URL parses");
        let roots = Roots::new(root).with_gro_checkout(gro_checkout);
        let graph = Graph::generated(&url, String::new(), roots, Recording::Off)
            .with_conditions(conditions)
            .with_embed(embed);
        Self {
            graph,
            reach: BoxCheck::new(None, OutsideBoxFix::NoFlag),
        }
    }

    /// The module at `path`, imported as a command imports a project
    /// module: by its `file:` URL from the generated entry, by `import()`.
    pub fn entry(&mut self, path: &Path) -> Step {
        let Ok(url) = Url::from_file_path(path) else {
            return Step::Refused {
                reason: FailureReason::UnknownImporter,
            };
        };
        self.step(url.as_str(), GENERATED_ENTRY_URL, Reach::Dynamic)
    }

    /// `specifier`, imported by the module at `importer`, reached by `reach`.
    pub fn resolve(&mut self, specifier: &str, importer: &Url, reach: Reach) -> Step {
        self.step(specifier, importer.as_str(), reach)
    }

    /// `specifier`, imported by `referrer`, reached by `reach`.
    fn step(&mut self, specifier: &str, referrer: &str, reach: Reach) -> Step {
        let granting = Granting {
            authority: None,
            instances: Instances::default(),
        };
        let resolved = resolve_into(
            &mut self.graph,
            granting,
            &DiskTree,
            specifier,
            referrer,
            Reached::Import(reach),
            false,
        );
        match resolved {
            Ok(url) => match self.graph.records().get(&url) {
                Some(Record::Embedded(_)) => Step::Embedded(url),
                _ => Step::Module(url),
            },
            Err(Refused { reason, .. }) => match *reason {
                // no authority imports no builtin, the refusal naming it
                FailureReason::NotGranted { builtin, .. } => Step::Builtin(builtin),
                reason => Step::Refused { reason },
            },
        }
    }

    /// The module of Gro's embedded library `specifier` names, imported
    /// statically from the generated entry, as that entry imports
    /// `binary_main`.
    pub fn gro_module(&mut self, specifier: &str) -> Step {
        self.step(specifier, GENERATED_ENTRY_URL, Reach::Static)
    }

    /// What the module at `url`, resolved here, imports, or the refusal its
    /// load gives: nothing for a JSON module, which imports nothing. A
    /// module of Gro's embedded library is read from its code.
    pub fn read(&self, url: &Url) -> Result<ModuleImports, Step> {
        let module = match self.graph.records().get(url) {
            Some(Record::Module(module)) => module,
            Some(Record::Embedded(module)) => return Ok(embedded_imports(url, module.code().ok())),
            _ => return Ok(ModuleImports::default()),
        };
        match read_one(url, module.file_id, &self.reach, Recording::Off) {
            None => Ok(ModuleImports::default()),
            Some(read) => match read.read {
                Ok(_) => Ok(ModuleImports {
                    imports: read.imports,
                    computed: read.computed,
                }),
                Err(Refused { reason, .. }) => Err(Step::Refused { reason: *reason }),
            },
        }
    }

    /// The origin of the module at `url`, resolved here.
    pub fn origin(&self, url: &Url) -> Option<&Origin> {
        self.graph.origin(url)
    }

    /// The real root of the module at `url`, resolved here.
    pub fn root(&self, url: &Url) -> Option<&Path> {
        self.graph.root(url).map(|root| root.dir.as_path())
    }

    /// The path in Gro's `src/lib` of the embedded module at `url`, if it's
    /// one.
    pub fn gro_path(&self, url: &Url) -> Option<&'static str> {
        match self.graph.records().get(url) {
            Some(Record::Embedded(module)) => Some(module.path),
            _ => None,
        }
    }
}

/// What the embedded module at `url`, whose code is `code`, imports: its
/// code is JS already stripped, read as the pre-pass reads a JS module's;
/// nothing for code that isn't UTF-8 or doesn't parse, which its load
/// refuses in the run, Gro's own fault and no project's.
fn embedded_imports(url: &Url, code: Option<&str>) -> ModuleImports {
    let Some(code) = code else {
        return ModuleImports::default();
    };
    js_module_imports(code, url).map_or_else(
        |_| ModuleImports::default(),
        |imports| {
            let (imports, computed) = specifiers(&imports, code);
            ModuleImports { imports, computed }
        },
    )
}
