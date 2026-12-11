//! What gro runs from a project, what each entry's graph reaches by origin
//! with its chains and refusals, and the diff against the policy file.

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::diff::{NeedsAcceptance, PolicyDiff, diff};
use super::*;
use crate::embed::{Embed, EmbedError, encode};
use crate::policy::listing::Unnamed;
use crate::policy::parse::parse_policy;
use crate::policy::{Unnameable, accepted_packages};
use crate::resolver::DiskTree;
use crate::test_support::{TestDir, embed_contents};

/// A package `name` whose `index.js` is `source`.
fn package(name: &str, source: &str) -> [(String, String); 2] {
    [
        (
            format!("node_modules/{name}/package.json"),
            format!(r#"{{"name": "{name}", "type": "module", "exports": "./index.js"}}"#),
        ),
        (format!("node_modules/{name}/index.js"), source.to_owned()),
    ]
}

/// The policy file of the fixture: four packages accepted, `inner` by a name
/// the project root's `node_modules` holds none of, a task listed and one
/// gone.
const POLICY: &str = r#"{
	"packages": {
		"alpha": {"stdout": true}, "beta": {"args": true}, "old": {"exit": true}, "inner": {"exit": true}
	},
	"tasks": {"src/t.task.ts": {}, "src/gone.task.ts": {}}
}"#;

/// Writes a project at `project/` in a fresh directory named for `name`,
/// with `beta` linked from `beta_checkout/` beside it, and returns the
/// directory and the project's real root.
fn fixture(name: &str) -> (TestDir, PathBuf) {
    let dir = TestDir::on_disk(name);
    let root = dir.path().join("project");
    let mut files: Vec<(String, String)> = [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("gro.policy.json", POLICY),
        (
            "gro.config.ts",
            "import {fs} from '@fuzdev/gro/fs.ts';
import {cwd} from '@fuzdev/gro/cwd.ts';
import type {X} from 'never';
import {type Y} from 'alpha';
",
        ),
        (
            "src/a.gen.ts",
            "import './lib/deep.ts';
const name = 'x';
await import('./' + name + '.ts');
if (Math.random() > 2) await import('beta');
if (Math.random() > 2) await import('node:fs');
",
        ),
        ("src/lib/deep.ts", "import 'gamma';\nimport 'node:path';\n"),
        (
            "src/t.task.ts",
            "import {spawn} from '@fuzdev/gro/spawn.ts';
import {net} from '@fuzdev/gro/net.ts';
import './enum.ts';
",
        ),
        ("src/enum.ts", "enum E {A}\n"),
        ("src/nested/b.gen.js", "export {};\n"),
        ("src/.hidden/x.gen.ts", ""),
        ("src/node_modules/y.gen.ts", ""),
        ("src/build/z.gen.ts", ""),
        ("src/dist/w.gen.ts", ""),
        ("src/data.gen.json", "{}"),
        ("src/types.gen.d.ts", ""),
        ("src/not_a_genfile.ts", ""),
        (
            "node_modules/alpha/out.js",
            "import {stdout} from '@fuzdev/gro/stdout.ts';\n",
        ),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.to_owned()))
    .collect();
    files.extend(package("alpha", "export * from './out.js';\n"));
    files.extend(package(
        "never",
        "import {args} from '@fuzdev/gro/args.ts';\n",
    ));
    files.extend(package(
        "gamma",
        "import {env} from '@fuzdev/gro/env.ts';
import {net} from '@fuzdev/gro/net.ts';
import 'inner';
",
    ));
    files.extend(
        package("inner", "import {exit} from '@fuzdev/gro/exit.ts';\n").map(|(path, source)| {
            (
                path.replace(
                    "node_modules/inner",
                    "node_modules/gamma/node_modules/inner",
                ),
                source,
            )
        }),
    );
    for (path, source) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let beta = dir.path().join("beta_checkout");
    std::fs::create_dir_all(&beta).unwrap();
    std::fs::write(
        beta.join("package.json"),
        r#"{"name": "beta", "type": "module", "exports": "./index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        beta.join("index.js"),
        "import {fs} from '@fuzdev/gro/fs.ts';\nimport {spawn} from '@fuzdev/gro/spawn.ts';\nimport 'node:os';\nimport './broken.js';\n",
    )
    .unwrap();
    std::fs::write(beta.join("broken.js"), "import (((\n").unwrap();
    symlink(&beta, root.join("node_modules/beta")).unwrap();
    (dir, root)
}

/// The paths `shown`, each beneath `base`.
fn chain(base: &Path, shown: &[&str]) -> Chain {
    files(shown.iter().map(|path| base.join(path)))
}

/// The chain of the files `paths`.
fn files(paths: impl IntoIterator<Item = PathBuf>) -> Chain {
    Chain::of_static(paths.into_iter().map(Hop::File))
}

/// The chain of the files `paths`, those at `by_import` imported by an
/// `import()`, and its last module importing what it reaches by one where
/// `last_by_import`.
fn marked(
    paths: impl IntoIterator<Item = PathBuf>,
    by_import: &[usize],
    last_by_import: bool,
) -> Chain {
    Chain {
        links: paths
            .into_iter()
            .enumerate()
            .map(|(at, path)| Link {
                hop: Hop::File(path),
                by_import: by_import.contains(&at),
            })
            .collect(),
        last_by_import,
    }
}

/// The config, each genfile under `src` but those in a skipped directory or
/// that no run loads as JS or TypeScript, and each listed task in the
/// file's order are what gro runs, a listed task with no file kept as gone.
#[test]
fn what_gro_runs_is_the_config_the_genfiles_and_the_listed_tasks() {
    let (_dir, root) = fixture("inference_entries");
    let policy = parse_policy(POLICY.as_bytes()).unwrap();
    let entries = run_entries(&root, Some(&policy));
    let found: Vec<(&str, EntryKind)> = entries
        .entries
        .iter()
        .map(|entry| (entry.shown.as_str(), entry.kind))
        .collect();
    assert_eq!(
        found,
        [
            ("gro.config.ts", EntryKind::Config),
            ("src/a.gen.ts", EntryKind::Genfile),
            ("src/nested/b.gen.js", EntryKind::Genfile),
            ("src/t.task.ts", EntryKind::ListedTask),
        ]
    );
    assert_eq!(entries.entries[0].path, root.join("gro.config.ts"));
    assert_eq!(entries.gone_tasks, ["src/gone.task.ts"]);
    // with no file, no task is listed
    let unlisted = run_entries(&root, None);
    assert_eq!(unlisted.count(EntryKind::ListedTask), 0);
    assert!(unlisted.gone_tasks.is_empty());
}

/// Each origin's needs are what its modules import, by the records a run
/// loads (`import {type Y}` and `export *` and a literal `import()` reach,
/// `import type` doesn't, and a grant-free builtin needs nothing), a
/// package keyed by its real root, a linked one included, each with the
/// shortest chain from the first entry that reached it; a package's host
/// module not on gro yet is a need, the project's a refusal.
#[test]
fn each_origin_s_needs_have_their_chains() {
    let (dir, root) = fixture("inference_needs");
    let policy = parse_policy(POLICY.as_bytes()).unwrap();
    let entries = run_entries(&root, Some(&policy));
    let inference = infer(&root, &entries, InferOptions::default());
    let project = |paths: &[&str]| chain(&root, paths);
    assert_eq!(
        inference.project,
        Needs {
            capabilities: [Capability::Fs, Capability::Spawn].into_iter().collect(),
            unbuilt: Vec::new(),
            chains: vec![
                (Need::Grant(Capability::Fs), project(&["gro.config.ts"])),
                (Need::Grant(Capability::Spawn), project(&["src/t.task.ts"])),
            ],
        }
    );
    let nm = |name: &str| root.join("node_modules").join(name);
    let beta = dir.path().join("beta_checkout");
    let inner = root.join("node_modules/gamma/node_modules/inner");
    let deep = [
        "src/a.gen.ts",
        "src/lib/deep.ts",
        "node_modules/gamma/index.js",
    ];
    assert_eq!(
        inference.packages,
        [
            InferredPackage {
                name: "alpha".to_owned(),
                root: nm("alpha"),
                needs: Needs {
                    capabilities: std::iter::once(Capability::Stdout).collect(),
                    unbuilt: Vec::new(),
                    chains: vec![(
                        Need::Grant(Capability::Stdout),
                        project(&[
                            "gro.config.ts",
                            "node_modules/alpha/index.js",
                            "node_modules/alpha/out.js"
                        ]),
                    )],
                },
            },
            InferredPackage {
                name: "beta".to_owned(),
                root: beta.clone(),
                needs: Needs {
                    capabilities: [Capability::Fs, Capability::Spawn].into_iter().collect(),
                    unbuilt: Vec::new(),
                    // reached only by an `import()`, marked
                    chains: vec![
                        (
                            Need::Grant(Capability::Fs),
                            marked(
                                [root.join("src/a.gen.ts"), beta.join("index.js")],
                                &[1],
                                false
                            ),
                        ),
                        (
                            Need::Grant(Capability::Spawn),
                            marked(
                                [root.join("src/a.gen.ts"), beta.join("index.js")],
                                &[1],
                                false
                            ),
                        ),
                    ],
                },
            },
            InferredPackage {
                name: "gamma".to_owned(),
                root: nm("gamma"),
                needs: Needs {
                    capabilities: std::iter::once(Capability::Env).collect(),
                    unbuilt: vec!["@fuzdev/gro/net"],
                    chains: vec![
                        (Need::Grant(Capability::Env), project(&deep)),
                        (Need::Unbuilt("@fuzdev/gro/net"), project(&deep)),
                    ],
                },
            },
            InferredPackage {
                name: "inner".to_owned(),
                root: inner,
                needs: Needs {
                    capabilities: std::iter::once(Capability::Exit).collect(),
                    unbuilt: Vec::new(),
                    chains: vec![(
                        Need::Grant(Capability::Exit),
                        project(&[
                            "src/a.gen.ts",
                            "src/lib/deep.ts",
                            "node_modules/gamma/index.js",
                            "node_modules/gamma/node_modules/inner/index.js"
                        ]),
                    )],
                },
            },
        ]
    );
}

/// What gro refuses on an entry's graph is kept by entry, fatal where every
/// import to it is static: a Node built-in, the project's import of a host
/// module not on gro yet, and a module that doesn't load; the origins with
/// an `import()` of a computed name are kept too.
#[test]
fn each_entry_keeps_what_gro_refuses() {
    let (dir, root) = fixture("inference_refused");
    let policy = parse_policy(POLICY.as_bytes()).unwrap();
    let entries = run_entries(&root, Some(&policy));
    let inference = infer(&root, &entries, InferOptions::default());
    let project = |paths: &[&str]| chain(&root, paths);
    let [config, a, b, t] = inference.entries.as_slice() else {
        panic!("four entries: {:#?}", inference.entries);
    };
    assert!(config.refused.is_empty() && config.computed.is_empty() && !config.fails());
    assert!(b.refused.is_empty() && !b.fails());
    assert_eq!(
        a.refused,
        [
            EntryRefusal {
                specifier: Some("node:fs".to_owned()),
                fatal: false,
                why: RefusalWhy::NodeBuiltin,
                chain: marked([root.join("src/a.gen.ts")], &[], true),
            },
            EntryRefusal {
                specifier: Some("node:path".to_owned()),
                fatal: true,
                why: RefusalWhy::NodeBuiltin,
                chain: project(&["src/a.gen.ts", "src/lib/deep.ts"]),
            },
            // a static import in a module only an `import()` reaches
            EntryRefusal {
                specifier: Some("node:os".to_owned()),
                fatal: false,
                why: RefusalWhy::NodeBuiltin,
                chain: marked(
                    [
                        root.join("src/a.gen.ts"),
                        dir.path().join("beta_checkout/index.js"),
                    ],
                    &[1],
                    false
                ),
            },
            // a module only an `import()` reaches that doesn't parse
            EntryRefusal {
                specifier: Some("./broken.js".to_owned()),
                fatal: false,
                why: RefusalWhy::Unparsed,
                chain: marked(
                    [
                        root.join("src/a.gen.ts"),
                        dir.path().join("beta_checkout/index.js"),
                    ],
                    &[1],
                    false
                ),
            },
        ]
    );
    assert_eq!(a.computed, [Holder::Project]);
    assert!(a.fails());
    assert_eq!(t.kind, EntryKind::ListedTask);
    let [net, unloaded] = t.refused.as_slice() else {
        panic!("two refusals: {:#?}", t.refused);
    };
    assert_eq!(
        net,
        &EntryRefusal {
            specifier: Some("@fuzdev/gro/net.ts".to_owned()),
            fatal: true,
            why: RefusalWhy::Unbuilt,
            chain: project(&["src/t.task.ts"]),
        }
    );
    assert_eq!(unloaded.specifier.as_deref(), Some("./enum.ts"));
    assert!(unloaded.fatal);
    assert_eq!(unloaded.chain, project(&["src/t.task.ts"]));
    assert_eq!(
        unloaded.why,
        RefusalWhy::Unloaded("its TypeScript has an enum, which gro doesn't strip".to_owned())
    );
}

/// An entry that doesn't load is refused itself, with no specifier, and a
/// package's `import()` of a computed name names the package.
#[test]
fn an_entry_that_doesn_t_load_is_refused_itself() {
    let dir = TestDir::on_disk("inference_entry_refused");
    let root = dir.path();
    for (path, source) in [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("gro.config.ts", "enum E {A}\n"),
        ("src/a.gen.js", "import 'dyn';\n"),
        (
            "node_modules/dyn/package.json",
            r#"{"name": "dyn", "type": "module", "exports": "./index.js"}"#,
        ),
        ("node_modules/dyn/index.js", "await import(globalThis.x);\n"),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let entries = run_entries(root, None);
    let inference = infer(root, &entries, InferOptions::default());
    let [config, a] = inference.entries.as_slice() else {
        panic!("two entries: {:#?}", inference.entries);
    };
    let [refusal] = config.refused.as_slice() else {
        panic!("one refusal: {:#?}", config.refused);
    };
    assert_eq!(refusal.specifier, None);
    assert!(refusal.fatal);
    assert_eq!(refusal.chain, files([root.join("gro.config.ts")]));
    assert!(
        matches!(&refusal.why, RefusalWhy::Unloaded(_)),
        "{refusal:?}"
    );
    assert_eq!(a.computed, [Holder::Package("dyn".to_owned())]);
    assert!(inference.packages.is_empty());
}

/// The diff sorts the packages reached against the file by the package at
/// each entry's real root: a kind the entry doesn't accept, and every kind
/// of a package no entry names, needs acceptance where an entry could accept
/// it, a kind a package can be accepted of a copy an entry can name, and
/// else is what no edit to the file accepts, a host module not on gro yet
/// and a nested copy, with why no entry can name it, an entry of its name
/// accepting it included; what an entry accepts that nothing reached
/// needs, a package not installed included, is listed by kind, beside the
/// gone tasks.
#[test]
fn the_diff_sorts_the_packages_against_the_file() {
    let (dir, root) = fixture("inference_diff");
    let policy = parse_policy(POLICY.as_bytes()).unwrap();
    let packages = accepted_packages(&DiskTree, &root, &policy).unwrap();
    let entries = run_entries(&root, Some(&policy));
    let inference = infer(&root, &entries, InferOptions::default());
    let policy_diff = diff(&DiskTree, &root, &packages, &inference);
    let sorted = |packages: &[NeedsAcceptance]| -> Vec<(String, Vec<Need>, Option<Unnameable>)> {
        packages
            .iter()
            .map(|package| {
                (
                    package.name.clone(),
                    package.needs.chains.iter().map(|(need, _)| *need).collect(),
                    package.unnameable.clone(),
                )
            })
            .collect()
    };
    assert_eq!(
        sorted(&policy_diff.needs_acceptance),
        [("beta".to_owned(), vec![Need::Grant(Capability::Fs)], None)]
    );
    assert_eq!(
        sorted(&policy_diff.cannot_accept),
        [
            (
                "beta".to_owned(),
                vec![Need::Grant(Capability::Spawn)],
                None
            ),
            (
                "gamma".to_owned(),
                vec![
                    Need::Grant(Capability::Env),
                    Need::Unbuilt("@fuzdev/gro/net")
                ],
                None
            ),
            (
                "inner".to_owned(),
                vec![Need::Grant(Capability::Exit)],
                Some(Unnameable::NotAtName)
            ),
        ]
    );
    // each need keeps the chain that reached it
    assert_eq!(
        policy_diff.needs_acceptance[0]
            .needs
            .chain(Need::Grant(Capability::Fs)),
        Some(&marked(
            [
                root.join("src/a.gen.ts"),
                dir.path().join("beta_checkout/index.js")
            ],
            &[1],
            false
        ))
    );
    let unneeded: Vec<(&str, Vec<Capability>, &Unnamed)> = policy_diff
        .unneeded
        .iter()
        .map(|(listed, why)| {
            (
                listed.name.as_str(),
                listed.capabilities.iter().collect(),
                why,
            )
        })
        .collect();
    assert_eq!(
        unneeded,
        [
            ("beta", vec![Capability::Args], &Unnamed::Read),
            ("inner", vec![Capability::Exit], &Unnamed::NotInstalled),
            ("old", vec![Capability::Exit], &Unnamed::NotInstalled),
        ]
    );
    assert_eq!(policy_diff.gone_tasks, ["src/gone.task.ts"]);
    assert!(!policy_diff.matches());
}

/// A file that accepts what the packages reached need and nothing more,
/// listing no gone task, matches.
#[test]
fn a_file_accepting_what_is_reached_matches() {
    let dir = TestDir::on_disk("inference_matches");
    let root = dir.path();
    let policy_text =
        r#"{"packages": {"alpha": {"stdout": true}}, "tasks": {"src/t.task.ts": {}}}"#;
    let mut files: Vec<(String, String)> = [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("src/t.task.ts", "import 'alpha';\n"),
        (
            "node_modules/alpha/out.js",
            "import {stdout} from '@fuzdev/gro/stdout.ts';\n",
        ),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.to_owned()))
    .collect();
    files.extend(package("alpha", "export * from './out.js';\n"));
    for (path, source) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let policy = parse_policy(policy_text.as_bytes()).unwrap();
    let packages = accepted_packages(&DiskTree, root, &policy).unwrap();
    let entries = run_entries(root, Some(&policy));
    let inference = infer(root, &entries, InferOptions::default());
    let policy_diff = diff(&DiskTree, root, &packages, &inference);
    assert_eq!(policy_diff, PolicyDiff::default());
    assert!(policy_diff.matches());
    assert!(inference.entries.iter().all(|entry| !entry.fails()));
}

/// A copy of Gro's library whose `binary_main.ts` reaches its peer
/// `peer_pkg` through `cli.ts`, which also imports a host module, two peers
/// that aren't installed, one only by an `import()`, a module of Gro's that
/// isn't there, statically, and a name built at run time.
fn library() -> Result<Embed<'static>, EmbedError> {
    static BLOB: LazyLock<Vec<u8>> = LazyLock::new(|| {
        encode(&embed_contents(
            &[
                ("binary_main.ts", "import './cli.ts';\n"),
                (
                    "cli.ts",
                    "import { fs } from './fs.ts';
import { e } from 'peer_pkg/e.js';
import 'absent_peer';
import 'absent_peer/x.js';
import '@fuzdev/gro/missing.ts';
const load = (url) => import(url);
if (Math.random() > 2) await import('gone_peer/x.js');
",
                ),
            ],
            &[],
            &[
                ("absent_peer", "^2"),
                ("gone_peer", "^1"),
                ("peer_pkg", "^1"),
            ],
        ))
        .expect("the test library encodes")
    });
    Embed::decode(&BLOB)
}

/// With Gro's library, `binary_main`, which every command runs, is walked
/// first, and every walk follows Gro's modules into the packages they
/// reach, each needing what it imports as its own origin. Of Gro's modules
/// themselves only a peer gro refuses on a path of static imports is kept,
/// once whatever its subpaths, the project's to install; not their host modules, their `import()` of a
/// computed name, a peer only their `import()` reaches, or what's refused
/// of Gro's own.
#[test]
fn gro_s_library_is_walked_into_the_packages_it_reaches() {
    let dir = TestDir::on_disk("inference_library");
    let root = dir.path();
    for (path, source) in [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("gro.config.ts", "import '@fuzdev/gro/cli.ts';\n"),
        (
            "node_modules/peer_pkg/package.json",
            r#"{"name": "peer_pkg", "version": "1.0.0", "type": "module", "exports": {"./e.js": "./e.js"}}"#,
        ),
        (
            "node_modules/peer_pkg/e.js",
            "import { fs } from '@fuzdev/gro/fs.ts';\nimport 'node:path';\nexport const e = 1;\n",
        ),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let entries = run_entries(root, None);
    let options = InferOptions {
        embed: Some(library),
        ..InferOptions::default()
    };
    let inference = infer(root, &entries, options);
    let peer = root.join("node_modules/peer_pkg/e.js");
    let through_main = Chain::of_static(vec![
        Hop::Gro("binary_main.ts"),
        Hop::Gro("cli.ts"),
        Hop::File(peer.clone()),
    ]);
    assert_eq!(
        inference.packages,
        [InferredPackage {
            name: "peer_pkg".to_owned(),
            root: root.join("node_modules/peer_pkg"),
            needs: Needs {
                capabilities: std::iter::once(Capability::Fs).collect(),
                unbuilt: Vec::new(),
                chains: vec![(Need::Grant(Capability::Fs), through_main.clone())],
            },
        }]
    );
    assert!(inference.project.is_empty(), "{:?}", inference.project);
    let [main, config] = inference.entries.as_slice() else {
        panic!("binary_main and the config: {:#?}", inference.entries);
    };
    assert_eq!(
        (main.shown.as_str(), main.kind),
        (BINARY_MAIN, EntryKind::Gro)
    );
    assert_eq!(config.kind, EntryKind::Config);
    for (entry, to_cli, chain) in [
        (
            main,
            Chain::of_static(vec![Hop::Gro("binary_main.ts"), Hop::Gro("cli.ts")]),
            through_main,
        ),
        (
            config,
            Chain::of_static(vec![
                Hop::File(root.join("gro.config.ts")),
                Hop::Gro("cli.ts"),
            ]),
            Chain::of_static(vec![
                Hop::File(root.join("gro.config.ts")),
                Hop::Gro("cli.ts"),
                Hop::File(peer),
            ]),
        ),
    ] {
        assert_eq!(
            entry.refused,
            [
                EntryRefusal {
                    specifier: Some("absent_peer".to_owned()),
                    fatal: true,
                    why: RefusalWhy::Peer {
                        name: "absent_peer".to_owned(),
                        why: "Gro needs it at \"^2\", and none is installed".to_owned(),
                    },
                    chain: to_cli,
                },
                EntryRefusal {
                    specifier: Some("node:path".to_owned()),
                    fatal: true,
                    why: RefusalWhy::NodeBuiltin,
                    chain,
                },
            ],
            "{}",
            entry.shown
        );
        assert!(entry.computed.is_empty(), "{}", entry.shown);
    }
    // without the library, nothing of Gro's is walked
    let without = infer(root, &entries, InferOptions::default());
    assert_eq!(without.entries.len(), 1);
    assert!(without.packages.is_empty());
}

/// An entry keeps at most [`MAX_REFUSALS`] refusals of each kind, counting
/// the rest, so a graph refused at every module costs what's listed.
#[test]
fn an_entry_keeps_a_bounded_count_of_refusals() {
    let dir = TestDir::on_disk("inference_bounded");
    let root = dir.path();
    let mut files = vec![
        (
            "package.json".to_owned(),
            r#"{"name": "p", "type": "module"}"#.to_owned(),
        ),
        ("gro.config.ts".to_owned(), "import './m0.ts';\n".to_owned()),
    ];
    let depth = MAX_REFUSALS + 5;
    for index in 0..depth {
        files.push((
            format!("m{index}.ts"),
            format!(
                "import './m{}.ts';\nimport 'missing_{index}';\nif (Math.random() > 2) await import('gone_{index}');\n",
                index + 1
            ),
        ));
    }
    files.push((format!("m{depth}.ts"), String::new()));
    for (path, source) in files {
        std::fs::write(root.join(path), source).unwrap();
    }
    let inference = infer(root, &run_entries(root, None), InferOptions::default());
    let [config] = inference.entries.as_slice() else {
        panic!("one entry: {:#?}", inference.entries);
    };
    let fatal = config
        .refused
        .iter()
        .filter(|refusal| refusal.fatal)
        .count();
    assert_eq!(
        (fatal, config.refused.len() - fatal),
        (MAX_REFUSALS, MAX_REFUSALS)
    );
    assert_eq!((config.more_fatal, config.more_if_run), (5, 5));
    assert_eq!(
        config.refused[0].why,
        RefusalWhy::Unresolved("no such package is installed".to_owned())
    );
}

/// A refusal's reason is short and says which of the package's maps, which
/// peer at what range, and which of Gro's modules: a `#` specifier mapped to
/// a Node built-in doesn't resolve, and an `"imports"` with no condition gro
/// matches says `"imports"`.
#[test]
fn each_reason_names_what_it_refuses() {
    let dir = TestDir::on_disk("inference_reasons");
    let root = dir.path();
    for (path, source) in [
        (
            "package.json",
            r##"{"name": "p", "type": "module", "imports": {"#x": {"browser": "./x.js"}, "#fs": "fs"}}"##,
        ),
        ("gro.config.ts", "import '#x';\nimport '#fs';\n"),
    ] {
        std::fs::write(root.join(path), source).unwrap();
    }
    let inference = infer(root, &run_entries(root, None), InferOptions::default());
    let whys: Vec<_> = inference.entries[0]
        .refused
        .iter()
        .map(|refusal| (refusal.specifier.as_deref(), &refusal.why))
        .collect();
    assert_eq!(
        whys,
        [
            (
                Some("#x"),
                &RefusalWhy::Unresolved(
                    "no condition gro matches in \"imports\" for \"#x\"".to_owned()
                )
            ),
            (
                Some("#fs"),
                &RefusalWhy::Unresolved(
                    "package.json's \"imports\" map it to the Node built-in \"fs\"".to_owned()
                )
            ),
        ]
    );
    let range = || "^1".into();
    for (kind, reason) in [
        (
            ResolveErrorKind::NoMatchingCondition {
                field: crate::resolver::MapField::Exports,
                subpath: "./a".to_owned(),
                unmatched: Vec::new(),
            },
            "no condition gro matches in \"exports\" for \"./a\"",
        ),
        (
            ResolveErrorKind::NoExports {
                package_json: root.join("node_modules/@s/q/package.json"),
                node_gro: NodeGroFix::Installed,
            },
            "@s/q declares no \"exports\"",
        ),
        (
            ResolveErrorKind::NoExports {
                package_json: root.join("vendor/q/package.json"),
                node_gro: NodeGroFix::Installed,
            },
            "the package at vendor/q declares no \"exports\"",
        ),
        (
            ResolveErrorKind::GroPeer {
                name: "q".into(),
                fault: Box::new(PeerFault::Undeclared),
            },
            "Gro declares no peer \"q\"",
        ),
        (
            ResolveErrorKind::GroPeer {
                name: "q".into(),
                fault: Box::new(PeerFault::Missing {
                    range: range(),
                    node_modules: root.join("node_modules"),
                }),
            },
            "Gro needs its peer \"q\" at \"^1\", and none is installed",
        ),
        (
            ResolveErrorKind::GroPeer {
                name: "q".into(),
                fault: Box::new(PeerFault::OutOfRange {
                    range: range(),
                    version: Some("0.1.0".into()),
                    dir: root.join("node_modules/q"),
                }),
            },
            "Gro needs its peer \"q\" at \"^1\", and \"0.1.0\" is installed",
        ),
        (
            ResolveErrorKind::GroPeer {
                name: "q".into(),
                fault: Box::new(PeerFault::OutOfRange {
                    range: range(),
                    version: None,
                    dir: root.join("node_modules/q"),
                }),
            },
            "Gro needs its peer \"q\" at \"^1\", and the one installed has no version",
        ),
        (
            ResolveErrorKind::GroPeer {
                name: "q".into(),
                fault: Box::new(PeerFault::UnreadRange("^x".into())),
            },
            "Gro's range \"^x\" for its peer \"q\" can't be read",
        ),
        (
            ResolveErrorKind::GroModule {
                path: "loader.ts".into(),
                fault: GroModuleFault::NodeOnly(NodeGroFix::Installed),
            },
            "Gro's module \"loader.ts\" runs only on Node",
        ),
        (
            ResolveErrorKind::GroModule {
                path: "nope.ts".into(),
                fault: GroModuleFault::Missing,
            },
            "Gro has no module \"nope.ts\"",
        ),
        (
            ResolveErrorKind::GroModule {
                path: "internal/a.ts".into(),
                fault: GroModuleFault::Internal,
            },
            "Gro's module \"internal/a.ts\" is internal",
        ),
        (
            ResolveErrorKind::GroModule {
                path: "task.ts".into(),
                fault: GroModuleFault::JsSpelling,
            },
            "it's the .js spelling of Gro's module \"task.ts\"",
        ),
        (
            ResolveErrorKind::UnsupportedExtension("jsx".to_owned()),
            "\".jsx\" doesn't load as a module",
        ),
        (
            ResolveErrorKind::NoGroLibrary(Some("it's corrupt".into())),
            "this gro's copy of Gro's library doesn't load (it's corrupt)",
        ),
    ] {
        assert_eq!(resolve_reason(&kind, root), reason);
    }
}

/// A module static imports reach has a static chain even where an
/// `import()` met first reaches it too, and an entry's refusals are in the
/// order the walk reached the modules on their way, not the order refused.
#[test]
fn a_fatal_chain_is_static_and_refusals_follow_the_walk() {
    let dir = TestDir::on_disk("inference_walk_order");
    let root = dir.path();
    for (path, source) in [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        (
            "src/x.gen.ts",
            "const m = await import('./b.ts');\nimport './a.ts';\nimport './c.ts';\n",
        ),
        ("src/a.ts", "import './a1.ts';\nimport './b.ts';\n"),
        ("src/a1.ts", "import 'node:fs';\n"),
        ("src/b.ts", "import 'node:os';\n"),
        ("src/c.ts", "import 'node:path';\n"),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let inference = infer(root, &run_entries(root, None), InferOptions::default());
    let at = |name: &str| Hop::File(root.join("src").join(name));
    let builtin = |specifier: &str, chain: Vec<Hop>| EntryRefusal {
        specifier: Some(specifier.to_owned()),
        fatal: true,
        why: RefusalWhy::NodeBuiltin,
        chain: Chain::of_static(chain),
    };
    // walked: x, a, c, a1, b; `b` by `a`'s static import, not x's `import()`
    assert_eq!(
        inference.entries[0].refused,
        [
            builtin("node:fs", vec![at("x.gen.ts"), at("a.ts"), at("a1.ts")]),
            builtin("node:os", vec![at("x.gen.ts"), at("a.ts"), at("b.ts")]),
            builtin("node:path", vec![at("x.gen.ts"), at("c.ts")]),
        ]
    );
}

/// A copy of Gro's library whose `binary_main.ts` imports a peer that's
/// the project itself, linked back, one Gro doesn't declare, one whose
/// range Gro can't read, and one out of its range.
fn peers_library() -> Result<Embed<'static>, EmbedError> {
    static BLOB: LazyLock<Vec<u8>> = LazyLock::new(|| {
        encode(&embed_contents(
            &[(
                "binary_main.ts",
                "import 'self_peer/x.js';\nimport 'undeclared';\nimport 'unread_range';\nimport 'old_peer';\n\
                 import 'no_exports';\nimport 'no_package_json';\nimport 'no_target';\n",
            )],
            &[],
            &[
                ("no_exports", "^1"),
                ("no_package_json", "^1"),
                ("no_target", "^1"),
                ("old_peer", "^2"),
                ("self_peer", "^1"),
                ("unread_range", "not a range"),
            ],
        ))
        .expect("the test library encodes")
    });
    Embed::decode(&BLOB)
}

/// A peer linked back to the project, or out of Gro's range, fails every
/// command and is the project's to fix, so it's kept, fatal; a peer Gro
/// doesn't declare, or whose range Gro can't read, is Gro's build's bug,
/// and isn't.
#[test]
fn a_peer_linked_to_the_project_is_kept_and_gro_s_own_faults_are_not() {
    let dir = TestDir::on_disk("inference_peer_faults");
    let root = dir.path();
    for (path, source) in [
        (
            "package.json",
            r#"{"name": "self_peer", "version": "1.0.0", "type": "module", "exports": {"./x.js": "./x.js"}}"#,
        ),
        ("x.js", "export {};\n"),
        (
            "node_modules/unread_range/package.json",
            r#"{"name": "unread_range", "version": "1.0.0", "type": "module", "exports": "./i.js"}"#,
        ),
        ("node_modules/unread_range/i.js", "export {};\n"),
        (
            "node_modules/old_peer/package.json",
            r#"{"name": "old_peer", "version": "1.0.0", "type": "module", "exports": "./i.js"}"#,
        ),
        ("node_modules/old_peer/i.js", "export {};\n"),
        (
            "node_modules/no_exports/package.json",
            r#"{"name": "no_exports", "version": "1.0.0", "type": "module"}"#,
        ),
        ("node_modules/no_exports/index.js", "export {};\n"),
        ("node_modules/no_package_json/index.js", "export {};\n"),
        (
            "node_modules/no_target/package.json",
            r#"{"name": "no_target", "version": "1.0.0", "type": "module", "exports": "./gone.js"}"#,
        ),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    symlink("..", root.join("node_modules/self_peer")).unwrap();
    let options = InferOptions {
        embed: Some(peers_library),
        ..InferOptions::default()
    };
    let inference = infer(root, &run_entries(root, None), options);
    let main = Chain::of_static(vec![Hop::Gro("binary_main.ts")]);
    assert_eq!(
        inference.entries[0].refused,
        [
            EntryRefusal {
                specifier: Some("self_peer/x.js".to_owned()),
                fatal: true,
                why: RefusalWhy::Unresolved(
                    "Gro's library imports no module of the project".to_owned()
                ),
                chain: main.clone(),
            },
            EntryRefusal {
                specifier: Some("old_peer".to_owned()),
                fatal: true,
                why: RefusalWhy::Peer {
                    name: "old_peer".to_owned(),
                    why: "Gro needs it at \"^2\", and \"1.0.0\" is installed".to_owned(),
                },
                chain: main.clone(),
            },
            // a peer installed malformed is the project's install to fix
            EntryRefusal {
                specifier: Some("no_exports".to_owned()),
                fatal: true,
                why: RefusalWhy::Unresolved("no_exports declares no \"exports\"".to_owned()),
                chain: main.clone(),
            },
            EntryRefusal {
                specifier: Some("no_package_json".to_owned()),
                fatal: true,
                why: RefusalWhy::Unresolved(
                    "node_modules/no_package_json has no package.json".to_owned(),
                ),
                chain: main.clone(),
            },
            EntryRefusal {
                specifier: Some("no_target".to_owned()),
                fatal: true,
                why: RefusalWhy::Unresolved("nothing is there".to_owned()),
                chain: main,
            },
        ]
    );
}

/// A need an earlier entry reaches only by an `import()` keeps the chain of
/// static imports a later entry reaches it by, and an `import()` of the
/// host module itself marks the chain's end.
#[test]
fn a_static_chain_replaces_one_through_an_import() {
    let dir = TestDir::on_disk("inference_static_chain");
    let root = dir.path();
    for (path, source) in [
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        (
            "gro.config.ts",
            "if (Math.random() > 2) await import('dep');\nimport 'lazy';\n",
        ),
        ("src/a.gen.ts", "import 'dep';\n"),
        (
            "node_modules/dep/package.json",
            r#"{"name": "dep", "type": "module", "exports": "./index.js"}"#,
        ),
        (
            "node_modules/dep/index.js",
            "import {fs} from '@fuzdev/gro/fs.ts';\n",
        ),
        (
            "node_modules/lazy/package.json",
            r#"{"name": "lazy", "type": "module", "exports": "./index.js"}"#,
        ),
        (
            "node_modules/lazy/index.js",
            "export const load = () => import('@fuzdev/gro/stdout.ts');\n",
        ),
    ] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let inference = infer(root, &run_entries(root, None), InferOptions::default());
    let needs: Vec<(&str, &Needs)> = inference
        .packages
        .iter()
        .map(|package| (package.name.as_str(), &package.needs))
        .collect();
    let [("dep", dep), ("lazy", lazy)] = needs.as_slice() else {
        panic!("dep and lazy: {needs:#?}");
    };
    assert_eq!(
        dep.chain(Need::Grant(Capability::Fs)),
        Some(&marked(
            [
                root.join("src/a.gen.ts"),
                root.join("node_modules/dep/index.js")
            ],
            &[],
            false
        ))
    );
    assert_eq!(
        lazy.chain(Need::Grant(Capability::Stdout)),
        Some(&marked(
            [
                root.join("gro.config.ts"),
                root.join("node_modules/lazy/index.js")
            ],
            &[],
            true
        ))
    );
}

/// A package reached under a name outside npm's ASCII form needs what no
/// edit to the file accepts, because no entry can name it, while an
/// uppercase name needs acceptance an entry could give.
#[test]
fn a_copy_named_outside_npm_s_form_needs_what_no_edit_accepts() {
    let dir = TestDir::on_disk("inference_unnameable_name");
    let root = dir.path().join("project");
    let mut files = vec![
        (
            "package.json".to_owned(),
            r#"{"name": "p", "type": "module"}"#.to_owned(),
        ),
        (
            "gro.config.ts".to_owned(),
            "import '_a';\nimport 'a\u{202e}b';\nimport 'React';\n".to_owned(),
        ),
    ];
    files.extend(package("_a", "import '@fuzdev/gro/args.ts';\n"));
    files.extend(package("a\u{202e}b", "import '@fuzdev/gro/exit.ts';\n"));
    files.extend(package("React", "import '@fuzdev/gro/stdout.ts';\n"));
    for (path, source) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let entries = run_entries(&root, None);
    let inference = infer(&root, &entries, InferOptions::default());
    let policy_diff = diff(&DiskTree, &root, &[], &inference);
    let sorted = |packages: &[NeedsAcceptance]| -> Vec<(String, Vec<Need>, Option<Unnameable>)> {
        let mut sorted: Vec<_> = packages
            .iter()
            .map(|package| {
                (
                    package.name.clone(),
                    package.needs.chains.iter().map(|(need, _)| *need).collect(),
                    package.unnameable.clone(),
                )
            })
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        sorted
    };
    assert_eq!(
        sorted(&policy_diff.needs_acceptance),
        [(
            "React".to_owned(),
            vec![Need::Grant(Capability::Stdout)],
            None
        )]
    );
    assert_eq!(
        sorted(&policy_diff.cannot_accept),
        [
            (
                "_a".to_owned(),
                vec![Need::Grant(Capability::Args)],
                Some(Unnameable::Name)
            ),
            (
                "a\u{202e}b".to_owned(),
                vec![Need::Grant(Capability::Exit)],
                Some(Unnameable::Name)
            ),
        ]
    );
}

/// The genfiles a case of `tests/fixtures/genfile_search.json` names in its
/// `src` that the diff leaves out where `gro gen`'s search finds them, each
/// with why: none is a module a run on gro loads, so `gro gen` on gro fails
/// loading it, as the Node gro's does too but for the Svelte module.
const GENFILES_NO_RUN_LOADS: [(&str, &str, &str); 5] = [
    ("tree", "src/dangling.gen.ts", "a symlink to nothing"),
    (
        "tree",
        "src/data.gen.json",
        "a JSON file, not JS or TypeScript",
    ),
    ("tree", "src/linked_dir.gen.ts", "a symlink to a directory"),
    (
        "tree",
        "src/m.gen.svelte.ts",
        "a Svelte module, which gro refuses, naming the Node gro",
    ),
    (
        "tree",
        "src/notes.gen.md",
        "a markdown file, not JS or TypeScript",
    ),
];

/// Builds the tree of a fixture case beneath `root`, each file with a
/// module's text (the `package.json` a project's), each symlink to its
/// target as the link holds it, and each directory marked unreadable left
/// with no permissions once its entries are made, returning those.
fn build_tree(root: &Path, entries: &[serde_json::Value]) -> Vec<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut unreadable = Vec::new();
    for entry in entries {
        let path = root.join(entry["path"].as_str().unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        match entry["kind"].as_str().unwrap() {
            "directory" => std::fs::create_dir_all(&path).unwrap(),
            "symlink" => symlink(entry["target"].as_str().unwrap(), &path).unwrap(),
            "file" if path.ends_with("package.json") => {
                std::fs::write(&path, r#"{"name": "p", "type": "module"}"#).unwrap();
            }
            "file" => std::fs::write(&path, "export const gen = () => '';\n").unwrap(),
            kind => panic!("no entry is a {kind}"),
        }
        if entry["unreadable"].as_bool() == Some(true) {
            unreadable.push(path);
        }
    }
    for dir in &unreadable {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    unreadable
}

/// The diff's genfile search finds what `gro gen`'s finds with Gro's
/// default `search_filters` (`tests/fixtures/genfile_search.json`, which
/// `src/test/genfile_search_fixture.gen.ts` writes from the search itself),
/// in its order, but for what no run loads as a module
/// ([`GENFILES_NO_RUN_LOADS`]), and a directory it can't list, which
/// it skips where `gro gen`'s search throws.
#[test]
fn the_genfile_search_finds_what_gro_gen_s_finds() {
    use std::os::unix::fs::PermissionsExt as _;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/genfile_search.json");
    let fixture: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    let names: Vec<&str> = cases.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tree", "unreadable", "no_src"]);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let dir = TestDir::in_system_temp(&format!("genfile_search_{name}"));
        let unreadable = build_tree(dir.path(), case["entries"].as_array().unwrap());
        let listable = unreadable.iter().any(|dir| std::fs::read_dir(dir).is_ok());
        let found: Vec<String> = run_entries(dir.path(), None)
            .entries
            .into_iter()
            .filter(|entry| entry.kind == EntryKind::Genfile)
            .map(|entry| entry.shown)
            .collect();
        for dir in &unreadable {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        if listable {
            // a process that reads past permissions, as root does, lists it
            eprintln!("skipped {name}: an unreadable directory was listed");
            continue;
        }
        // `gro gen` throws on a directory it can't list, which the diff
        // skips, listing the rest
        let expected: Vec<String> = case["found"].as_array().map_or_else(
            || {
                assert_eq!(case["error"], "permission_denied", "{name}");
                assert_eq!(name, "unreadable");
                vec!["src/a.gen.ts".to_owned(), "src/z.gen.ts".to_owned()]
            },
            |found| {
                found
                    .iter()
                    .map(|path| path.as_str().unwrap().to_owned())
                    .filter(|path| {
                        !GENFILES_NO_RUN_LOADS
                            .iter()
                            .any(|&(case, left_out, _)| case == name && left_out == path)
                    })
                    .collect()
            },
        );
        assert_eq!(found, expected, "{name}");
    }
    // each difference declared is one the search makes
    for (case, left_out, why) in GENFILES_NO_RUN_LOADS {
        let found = cases
            .iter()
            .find(|c| c["name"] == case)
            .and_then(|c| c["found"].as_array())
            .unwrap();
        assert!(
            found.iter().any(|path| path == left_out),
            "{left_out}: {why}"
        );
    }
}
