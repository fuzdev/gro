//! Parity between `gro policy`'s inference and the link check: on one
//! project, what inference says each origin reaches is exactly what a run's
//! loader refuses each origin when it isn't granted, by the identity the
//! check uses, each package's real root.

use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::super::{Ended, run_recorded};
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::host::net::hosts::{HostList, Hosts};
use crate::loader::grant::{GrantRefusal, PackageRefusal};
use crate::loader::graph::{FailureReason, Graph, Recording};
use crate::policy::inference::{EntryKind, Holder, InferOptions, RunEntries, RunEntry, infer};
use crate::policy::{
    AcceptedGrants, AcceptedPackage, CAPABILITIES, Capabilities, Installed, PackageFsGrant,
    PackageNetGrant,
};
use crate::resolver::Capability;
use crate::test_support::{TestDir, never_exits};
use crate::{
    ArgsGrant, Authority, EnvGrant, ExitGrant, FsGrant, Grants, NetGrant, RuntimeOptions,
    STACK_SIZE, SpawnGrant, StderrGrant, StdinGrant, StdoutGrant,
};

/// One origin's need of one kind: the project's, or a package's by its name
/// and real root.
type Pair = (Holder, Option<PathBuf>, Capability);

/// Writes `files` into `project/` of a fresh directory named for `name`,
/// with `beta` linked from `beta_checkout/` beside it, whose `index.js` is
/// `beta`, returning the directory and the project's real root.
fn fixture(name: &str, files: &[(&str, &str)], beta: &str) -> (TestDir, PathBuf) {
    let dir = TestDir::on_disk(name);
    let root = dir.path().join("project");
    for (path, source) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let checkout = dir.path().join("beta_checkout");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(
        checkout.join("package.json"),
        r#"{"name": "beta", "type": "module", "exports": "./index.js"}"#,
    )
    .unwrap();
    std::fs::write(checkout.join("index.js"), beta).unwrap();
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    symlink(&checkout, root.join("node_modules/beta")).unwrap();
    (dir, root)
}

/// The entries `shown`, beneath `root`.
fn entries(root: &Path, shown: &[&str]) -> RunEntries {
    RunEntries {
        entries: shown
            .iter()
            .map(|shown| RunEntry {
                path: root.join(shown),
                shown: (*shown).to_owned(),
                kind: EntryKind::Genfile,
            })
            .collect(),
        gone_tasks: Vec::new(),
    }
}

/// What inference says each origin of `entries`' graphs reaches.
fn inferred(root: &Path, entries: &RunEntries) -> Vec<Pair> {
    let inference = infer(root, entries, InferOptions::default());
    let project = inference
        .project
        .capabilities
        .iter()
        .map(|capability| (Holder::Project, None, capability));
    let packages = inference.packages.iter().flat_map(|package| {
        package.needs.capabilities.iter().map(|capability| {
            (
                Holder::Package(package.name.clone()),
                Some(package.root.clone()),
                capability,
            )
        })
    });
    project.chain(packages).collect()
}

/// The project's grants: each of `kinds`, `fs` reading the project's root.
fn grants(kinds: Capabilities) -> Grants {
    let has = |capability| kinds.contains(capability);
    Grants {
        args: has(Capability::Args).then_some(ArgsGrant {}),
        exit: has(Capability::Exit).then_some(ExitGrant {}),
        stdin: has(Capability::Stdin).then_some(StdinGrant {}),
        stdout: has(Capability::Stdout).then_some(StdoutGrant {}),
        stderr: has(Capability::Stderr).then_some(StderrGrant {}),
        env: has(Capability::Env).then(EnvGrant::default),
        fs: has(Capability::Fs).then(FsGrant::default),
        spawn: has(Capability::Spawn).then(|| SpawnGrant {
            programs: BTreeMap::new(),
            exec_roots: BTreeMap::new(),
        }),
        net: has(Capability::Net).then(|| NetGrant {
            hosts: Box::new(Hosts::unconfined()),
        }),
    }
}

/// What a package is accepted: each of `kinds`, `fs` reading the project's
/// root and `net` of every host at a public address.
fn accepted(kinds: Capabilities) -> AcceptedGrants {
    let has = |capability| kinds.contains(capability);
    AcceptedGrants {
        args: has(Capability::Args).then_some(ArgsGrant {}),
        exit: has(Capability::Exit).then_some(ExitGrant {}),
        stdin: has(Capability::Stdin).then_some(StdinGrant {}),
        stdout: has(Capability::Stdout).then_some(StdoutGrant {}),
        stderr: has(Capability::Stderr).then_some(StderrGrant {}),
        fs: has(Capability::Fs).then(|| PackageFsGrant {
            read: vec![".".to_owned()],
            write: Vec::new(),
            temp: false,
        }),
        net: has(Capability::Net).then(|| PackageNetGrant {
            hosts: HostList::parse(["*"]).unwrap(),
        }),
    }
}

/// Runs `entry`, in the project at `root`, as `gro run` does, recording in
/// full, the project granted `project` and each package of `packages`
/// accepted its kinds, at its real root.
fn run(
    root: &Path,
    entry: &str,
    project: Capabilities,
    packages: &BTreeMap<(String, PathBuf), Capabilities>,
) -> (Ended, Graph) {
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let options = RuntimeOptions {
        authority: Authority::Confined {
            project: grants(project),
            packages: packages
                .iter()
                .map(|((name, at), kinds)| AcceptedPackage {
                    name: name.clone(),
                    installed: Installed::At(at.clone()),
                    accepted: accepted(*kinds),
                })
                .collect(),
        },
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let entry = root.join(entry);
    let cwd = root.to_owned();
    let (ended, graph) = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run_recorded(engine, &options, &entry, &cwd, Recording::Full))
        .unwrap()
        .join()
        .unwrap();
    (ended, graph.unwrap())
}

/// Each grant refusal `graph` recorded, as the origin refused and the kind,
/// with how a package's was refused.
fn refused(graph: &Graph) -> Vec<(Holder, Capability, Option<PackageRefusal>)> {
    graph
        .failures()
        .values()
        .flatten()
        .filter_map(|failure| match &failure.reason {
            FailureReason::NotGranted { builtin, refusal } => {
                let capability = builtin.grant?;
                Some(match refusal {
                    GrantRefusal::Package { name, missing } => (
                        Holder::Package(name.clone()),
                        capability,
                        Some(missing.clone()),
                    ),
                    _ => (Holder::Project, capability, None),
                })
            }
            _ => None,
        })
        .collect()
}

/// The project's files: `main.ts` reaching the project's `spawn` and
/// `stderr` through `lib.ts`, `alpha`'s `stdout` through a re-export and an
/// import of only a type's specifier, `delta`'s `exit` through a re-export
/// of only a type's specifier, and `beta`'s `fs` and `args`, linked,
/// by an `import()` that runs; `never`, imported only by `import type`,
/// and the grant-free `cwd` need nothing.
const FILES: &[(&str, &str)] = &[
    ("package.json", r#"{"name": "p", "type": "module"}"#),
    (
        "main.ts",
        "import {type Y} from 'alpha';
export {type W} from 'delta';
import type {Z} from 'never';
import {cwd} from '@fuzdev/gro/cwd.ts';
import './lib.ts';
await import('beta');
",
    ),
    (
        "lib.ts",
        "import {spawn} from '@fuzdev/gro/spawn.ts';
import {stderr} from '@fuzdev/gro/stderr.ts';
",
    ),
    (
        "node_modules/alpha/package.json",
        r#"{"name": "alpha", "type": "module", "exports": "./index.js"}"#,
    ),
    ("node_modules/alpha/index.js", "export * from './out.js';\n"),
    (
        "node_modules/alpha/out.js",
        "import {stdout} from '@fuzdev/gro/stdout.ts';\nexport const a = 1;\n",
    ),
    (
        "node_modules/delta/package.json",
        r#"{"name": "delta", "type": "module", "exports": "./index.js"}"#,
    ),
    (
        "node_modules/delta/index.js",
        "import {exit} from '@fuzdev/gro/exit.ts';\n",
    ),
    (
        "node_modules/never/package.json",
        r#"{"name": "never", "type": "module", "exports": "./index.js"}"#,
    ),
    (
        "node_modules/never/index.js",
        "import {exit} from '@fuzdev/gro/exit.ts';\n",
    ),
];

/// Granted exactly what inference says each origin reaches, the run links;
/// with any one of them withheld, the run's loader refuses exactly that
/// origin that kind: inference's per-origin kinds are the link check's.
#[test]
fn inference_names_what_the_link_check_refuses() {
    let (_dir, root) = fixture(
        "inference_parity",
        FILES,
        "import * as fs from '@fuzdev/gro/fs.ts';
import {args} from '@fuzdev/gro/args.ts';
",
    );
    let pairs = inferred(&root, &entries(&root, &["main.ts"]));
    let mut project = Capabilities::default();
    let mut packages = BTreeMap::<(String, PathBuf), Capabilities>::new();
    for (holder, at, capability) in &pairs {
        match (holder, at) {
            (Holder::Package(name), Some(at)) => {
                packages
                    .entry((name.clone(), at.clone()))
                    .or_default()
                    .insert(*capability);
            }
            _ => {
                project.insert(*capability);
            }
        }
    }
    // the fixture keeps the project's kinds apart from the packages', so a
    // package's import holds what the run grants it whichever one is withheld
    let package_kinds: Capabilities = packages.values().flat_map(|kinds| kinds.iter()).collect();
    assert!(
        project
            .iter()
            .all(|capability| !package_kinds.contains(capability)),
        "{pairs:?}"
    );
    assert!(!project.is_empty() && packages.len() >= 2, "{pairs:?}");
    let granted: Capabilities = project.iter().chain(package_kinds.iter()).collect();
    let (ended, graph) = run(&root, "main.ts", granted, &packages);
    assert!(
        ended.result.is_ok(),
        "{:?} {:?}",
        ended.result,
        graph.failures()
    );
    assert_eq!(refused(&graph), []);
    for (holder, at, capability) in &pairs {
        let without = |kinds: Capabilities| -> Capabilities {
            kinds.iter().filter(|kind| kind != capability).collect()
        };
        let mut withheld_project = granted;
        let mut withheld_packages = packages.clone();
        match at {
            Some(at) => {
                let Holder::Package(name) = holder else {
                    unreachable!("a package's pair has its name");
                };
                let kinds = withheld_packages
                    .get_mut(&(name.clone(), at.clone()))
                    .unwrap();
                *kinds = without(*kinds);
            }
            None => withheld_project = without(granted),
        }
        let (ended, graph) = run(&root, "main.ts", withheld_project, &withheld_packages);
        assert!(ended.result.is_err(), "{holder:?} {capability} withheld");
        let missing = at
            .as_ref()
            .map(|_| PackageRefusal::Unaccepted { run: true });
        assert_eq!(
            refused(&graph),
            [(holder.clone(), *capability, missing)],
            "{holder:?} {capability} withheld"
        );
    }
}

/// What no entry can accept, a kind no package can be accepted and a copy
/// nested in another package, inference names as the link check refuses
/// it: the kind, and the copy by its real root.
#[test]
fn inference_names_what_no_entry_can_accept_as_the_link_check_does() {
    let files: &[(&str, &str)] = &[
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("env.ts", "import 'gamma';\n"),
        ("inner.ts", "import 'outer';\n"),
        (
            "node_modules/gamma/package.json",
            r#"{"name": "gamma", "type": "module", "exports": "./index.js"}"#,
        ),
        (
            "node_modules/gamma/index.js",
            "import {env} from '@fuzdev/gro/env.ts';\n",
        ),
        (
            "node_modules/outer/package.json",
            r#"{"name": "outer", "type": "module", "exports": "./index.js"}"#,
        ),
        ("node_modules/outer/index.js", "import 'inner';\n"),
        (
            "node_modules/outer/node_modules/inner/package.json",
            r#"{"name": "inner", "type": "module", "exports": "./index.js"}"#,
        ),
        (
            "node_modules/outer/node_modules/inner/index.js",
            "import {exit} from '@fuzdev/gro/exit.ts';\n",
        ),
    ];
    let (_dir, root) = fixture("inference_parity_unacceptable", files, "");
    let every: Capabilities = CAPABILITIES.into_iter().collect();
    for (entry, name, capability) in [
        ("env.ts", "gamma", Capability::Env),
        ("inner.ts", "inner", Capability::Exit),
    ] {
        let pairs = inferred(&root, &entries(&root, &[entry]));
        let [(Holder::Package(inferred_name), Some(at), inferred_kind)] = pairs.as_slice() else {
            panic!("one package's need: {pairs:?}");
        };
        assert_eq!((inferred_name.as_str(), *inferred_kind), (name, capability));
        let (ended, graph) = run(&root, entry, every, &BTreeMap::new());
        assert!(ended.result.is_err(), "{entry}");
        let refusals = refused(&graph);
        let [(Holder::Package(refused_name), refused_kind, Some(missing))] = refusals.as_slice()
        else {
            panic!("one package refused: {refusals:?}");
        };
        assert_eq!((refused_name.as_str(), *refused_kind), (name, capability));
        match missing {
            PackageRefusal::Unacceptable => assert_eq!(capability, Capability::Env),
            PackageRefusal::Unnameable {
                root: refused_at, ..
            } => assert_eq!(refused_at, at),
            missing => panic!("{missing:?}"),
        }
    }
}
