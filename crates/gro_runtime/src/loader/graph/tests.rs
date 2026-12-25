//! Tests for the graph: root conflicts and the scan's index, re-resolving,
//! the consulted files, edges and failures, what recording off keeps, and
//! which failures are refusals by rule.

use std::cell::Cell;
use std::sync::LazyLock;

use super::*;
use crate::bootstrap::Instances;
use crate::embed::{Embed, EmbedError, encode};
use crate::loader::Unshown;
use crate::loader::grant::GrantRefusal;
use crate::loader::resolve::{Granting, resolve_into};
use crate::resolver::test_tree::{LoggingTree, MemoryTree};
use crate::resolver::{
    BUILTINS, BuiltinImporter, Conditions, Entry, GroModuleFault, MapField, NodeGroFix, Origin,
    OutsideBoxFix, PackageField, PackageFields, PeerFault, ReadRefusal, Reserved, SPLIT_MODULES,
    TargetFault, UrlFault,
};
use crate::test_support::embed_contents;

fn package(dir: &str, name: &str) -> Root {
    Root {
        dir: PathBuf::from(dir),
        origin: Origin::Package {
            name: name.to_owned(),
            version: None,
            linked: true,
        },
    }
}

/// The resolution of the file at `path` inside `root`.
fn resolution(path: &str, root: &Root) -> Resolution {
    Resolution {
        url: Url::from_file_path(path).unwrap(),
        file_id: FileId {
            dev: 1,
            ino: 1,
            born: None,
        },
        root: root.clone(),
        files_consulted: Vec::new(),
    }
}

/// A graph of the project at `/a` whose entry is `/a/main.ts`, with
/// `paths` recorded inside the project.
fn project_graph(paths: &[&str]) -> Graph {
    let project = Root {
        dir: PathBuf::from("/a"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/a/main.ts", &project),
        Roots::new(project.dir.clone()),
        Recording::Full,
    );
    for path in paths {
        graph.admit(&resolution(path, &project)).unwrap();
    }
    graph
}

fn conflict_path(result: Result<(), ResolveErrorKind>) -> Option<PathBuf> {
    match result {
        Err(ResolveErrorKind::RootConflict { path, .. }) => Some(path),
        Ok(()) => None,
        Err(error) => panic!("not a conflict: {error}"),
    }
}

/// A new root conflicts with a module recorded inside it by component:
/// one under a sibling whose name extends the root's (`/a/b-c` beside
/// `/a/b`) or under `node_modules` below it is no conflict.
#[test]
fn a_new_root_conflicts_only_with_what_it_would_hold() {
    let b = package("/a/b", "b");
    let mut graph = project_graph(&["/a/b-c/x.ts", "/a/b.ts", "/a/b/node_modules/n/x.mjs"]);
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        None
    );
    let mut graph = project_graph(&["/a/b-c/x.ts", "/a/b/c/x.ts"]);
    let before = (graph.roots.clone(), graph.records.clone());
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b/c/x.ts"))
    );
    // nothing changed on the error
    assert_eq!((graph.roots.clone(), graph.records.clone()), before);
    // the root's own directory, were it a module, is inside it
    let mut graph = project_graph(&["/a/b"]);
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b"))
    );
}

/// The scan reads past a record the new root doesn't conflict with,
/// one in a root nested in it, and the entry is recorded by its path.
#[test]
fn a_conflict_is_found_past_what_is_none_and_at_the_entry() {
    let b = package("/a/b", "b");
    let mut graph = project_graph(&["/a/b/z.ts"]);
    graph
        .admit(&resolution("/a/b/c/x.ts", &package("/a/b/c", "c")))
        .unwrap();
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b/z.ts"))
    );
    let project = Root {
        dir: PathBuf::from("/a"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/a/b/main.ts", &project),
        Roots::new(project.dir.clone()),
        Recording::Off,
    );
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b/main.ts"))
    );
}

/// A root admitted already isn't checked again, and a module resolved
/// again inside the same root keeps its first record; inside another
/// root it is a conflict.
#[test]
fn a_re_resolve_keeps_the_first_record() {
    let b = package("/a/b", "b");
    let mut graph = project_graph(&[]);
    graph.admit(&resolution("/a/b/i.ts", &b)).unwrap();
    let mut again = resolution("/a/b/i.ts", &b);
    again.file_id.ino = 2;
    graph.admit(&again).unwrap();
    let url = Url::from_file_path("/a/b/i.ts").unwrap();
    assert_eq!(graph.records[&url].module().unwrap().file_id.ino, 1);
    // the same URL inside an outer root, not admitted around it
    let a = Root {
        dir: PathBuf::from("/a"),
        origin: Origin::Project,
    };
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &a))),
        Some(PathBuf::from("/a/b/i.ts"))
    );
    // a query makes another URL for the same file, recorded on its own
    let mut query = resolution("/a/b/i.ts", &b);
    query.url.set_query(Some("q"));
    graph.admit(&query).unwrap();
    assert_eq!(graph.records.len(), 3);
    // a root nested in `b` around neither record is no conflict
    let x = package("/a/b/x", "x");
    graph.admit(&resolution("/a/b/x/y.ts", &x)).unwrap();
    // one around both conflicts with the first in path order
    let mut graph = project_graph(&["/a/b/c/z.ts", "/a/b/c/y.ts"]);
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b/c/y.ts"))
    );
}

/// A new root no admitted root contains can't hold a recorded module,
/// so it skips the scan without building the paths index; one that a
/// root contains builds it, and records made after are indexed too.
#[test]
fn only_a_contained_root_scans_and_the_index_keeps_up() {
    let mut graph = project_graph(&["/a/x.ts", "/a/c/x.ts"]);
    let installed = package("/a/node_modules/n", "n");
    graph
        .admit(&resolution("/a/node_modules/n/i.mjs", &installed))
        .unwrap();
    graph
        .admit(&resolution("/q/l/i.ts", &package("/q/l", "l")))
        .unwrap();
    assert!(graph.paths.is_none());
    // a root the project contains scans, building the index
    graph
        .admit(&resolution("/a/b/i.ts", &package("/a/b", "b")))
        .unwrap();
    assert!(graph.paths.is_some());
    // a module recorded after the index is built is found by a later scan
    let project = graph.roots.project().clone();
    graph.admit(&resolution("/a/d/x.ts", &project)).unwrap();
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/d/i.ts", &package("/a/d", "d")))),
        Some(PathBuf::from("/a/d/x.ts"))
    );
    // and one recorded before it
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/c/i.ts", &package("/a/c", "c")))),
        Some(PathBuf::from("/a/c/x.ts"))
    );
}

/// The scan's gate is sound: over every set of admitted roots drawn from
/// a small tree, a new root that would hold a module validly recorded in
/// an outer root is always inside some admitted root.
#[test]
fn a_root_that_skips_the_scan_conflicts_with_nothing() {
    const DIRS: [&str; 8] = [
        "/a/b",
        "/a/b/c",
        "/a/bc",
        "/a/node_modules/n",
        "/a/node_modules/n/node_modules/m",
        "/a/b/node_modules/n",
        "/a/b/node_modules/n/d",
        "/q",
    ];
    let candidates: Vec<Root> = DIRS.iter().map(|dir| package(dir, "x")).collect();
    let paths: Vec<PathBuf> = std::iter::once("/a")
        .chain(DIRS)
        .flat_map(|dir| [format!("{dir}/x.ts"), format!("{dir}/node_modules/z/x.ts")])
        .map(PathBuf::from)
        .collect();
    for subset in 0..1_u32 << DIRS.len() {
        let mut roots = Roots::new(PathBuf::from("/a"));
        for (index, root) in candidates.iter().enumerate() {
            if subset & (1 << index) != 0 {
                roots.admit(root.clone());
            }
        }
        for path in &paths {
            // a module is recorded only inside the root that contains it
            let Some(recorded) = roots.containing(path) else {
                continue;
            };
            for new in candidates
                .iter()
                .filter(|new| roots.get(&new.dir).is_none())
            {
                let conflicts = new.dir != recorded.dir
                    && new.dir.starts_with(&recorded.dir)
                    && new.contains(path);
                assert!(
                    !conflicts || roots.containing(&new.dir).is_some(),
                    "{} would hold {} from {}, skipping the scan",
                    new.dir.display(),
                    path.display(),
                    recorded.dir.display(),
                );
            }
        }
    }
}

fn consulted(path: &str, fields: &[PackageField]) -> ConsultedFile {
    ConsultedFile {
        path: PathBuf::from(path),
        fields: PackageFields::of(fields.iter().copied()),
    }
}

/// The entry's consulted files are the graph's first, and the union
/// keeps each file once, with the fields every resolution read of it.
#[test]
fn the_consulted_files_are_a_union_from_the_entry_on() {
    use PackageField::{Exports, Keys, Type, Version};
    let project = Root {
        dir: PathBuf::from("/a"),
        origin: Origin::Project,
    };
    let mut entry = resolution("/a/main.js", &project);
    entry.files_consulted = vec![consulted("/a/package.json", &[Keys, Type])];
    let mut graph = Graph::new(&entry, Roots::new(project.dir), Recording::Full);
    let fields = |fields: &[PackageField]| PackageFields::of(fields.iter().copied());
    assert_eq!(
        graph.consulted,
        BTreeMap::from([(PathBuf::from("/a/package.json"), fields(&[Keys, Type]))])
    );
    graph.consult([
        consulted("/a/package.json", &[Exports]),
        consulted("/a/node_modules/b/package.json", &[Exports, Version]),
    ]);
    assert_eq!(
        graph.consulted,
        BTreeMap::from([
            (
                PathBuf::from("/a/package.json"),
                fields(&[Exports, Keys, Type])
            ),
            (
                PathBuf::from("/a/node_modules/b/package.json"),
                fields(&[Exports, Version])
            ),
        ])
    );
}

/// An edge and a load each keep their first record, and a site keeps
/// each distinct failure once, in order.
#[test]
fn the_first_edge_and_load_stand_and_distinct_failures_are_kept() {
    let mut graph = project_graph(&["/a/x.ts"]);
    let main = Url::from_file_path("/a/main.ts").unwrap();
    let x = Url::from_file_path("/a/x.ts").unwrap();
    let edge = |reach| Edge {
        importer: main.clone(),
        specifier: "./x.ts".to_owned(),
        reach,
    };
    graph.link(&main, "./x.ts", Reach::Static, &x);
    graph.link(&main, "./x.ts", Reach::Static, &main);
    graph.link(&main, "./x.ts", Reach::Dynamic, &x);
    assert_eq!(
        graph.edges,
        BTreeMap::from([
            (edge(Reach::Static), x.clone()),
            (edge(Reach::Dynamic), x.clone())
        ])
    );
    let first = Loaded {
        format: ModuleFormat::TypeScript,
        hash: blake3::hash(b"first"),
    };
    graph.load(&x, Some(first));
    graph.load(
        &x,
        Some(Loaded {
            format: ModuleFormat::JavaScript,
            hash: blake3::hash(b"second"),
        }),
    );
    assert_eq!(graph.records[&x].module().unwrap().loaded, Some(first));
    // a URL never recorded gets no load
    graph.load(&Url::from_file_path("/a/y.ts").unwrap(), Some(first));
    assert_eq!(graph.records.len(), 2);
    let failure = |reason| Failure { at: None, reason };
    let dynamic = Reached::Import(Reach::Dynamic);
    let main = main.as_str();
    for error in [
        FailureReason::UnknownImporter,
        FailureReason::Load(LoadFailure::NeverResolved),
        // equal to one already there
        FailureReason::UnknownImporter,
    ] {
        graph.fail("./y.ts", Some(main), dynamic, failure(error));
    }
    // another reach is another site
    graph.fail(
        "./y.ts",
        Some(main),
        Reached::MetaResolve,
        failure(FailureReason::Load(LoadFailure::NoLocalPath)),
    );
    let site = |reached| FailureSite {
        specifier: "./y.ts".to_owned(),
        importer: Some(main.to_owned()),
        reached,
    };
    assert_eq!(
        graph.failures,
        BTreeMap::from([
            (
                site(dynamic),
                vec![
                    failure(FailureReason::UnknownImporter),
                    failure(FailureReason::Load(LoadFailure::NeverResolved)),
                ]
            ),
            (
                site(Reached::MetaResolve),
                vec![failure(FailureReason::Load(LoadFailure::NoLocalPath))]
            ),
        ])
    );
}

/// Recording off, a graph keeps its roots and records, the entry's
/// included, and conflicts are still refused, but no edge, load,
/// consulted file, or failure is recorded, a rule's refusal of an
/// `import()` included.
#[test]
fn recording_off_keeps_only_what_loading_needs() {
    let project = Root {
        dir: PathBuf::from("/a"),
        origin: Origin::Project,
    };
    let mut entry = resolution("/a/main.ts", &project);
    entry.files_consulted = vec![consulted("/a/package.json", &[PackageField::Keys])];
    let mut graph = Graph::new(&entry, Roots::new(project.dir.clone()), Recording::Off);
    assert!(!graph.is_full());
    graph.admit(&resolution("/a/b/c.ts", &project)).unwrap();
    let b = package("/a/b", "b");
    assert_eq!(
        conflict_path(graph.admit(&resolution("/a/b/i.ts", &b))),
        Some(PathBuf::from("/a/b/c.ts"))
    );
    let main = entry.url;
    let c = Url::from_file_path("/a/b/c.ts").unwrap();
    graph.consult([consulted("/a/package.json", &[PackageField::Type])]);
    graph.link(&main, "./b/c.ts", Reach::Static, &c);
    graph.load(
        &c,
        Some(Loaded {
            format: ModuleFormat::TypeScript,
            hash: blake3::hash(b""),
        }),
    );
    for reach in [Reach::Static, Reach::Dynamic] {
        graph.fail(
            "./x.ts",
            Some(main.as_str()),
            Reached::Import(reach),
            Failure {
                at: None,
                reason: FailureReason::UnknownImporter,
            },
        );
    }
    assert_eq!(graph.records.len(), 2);
    assert!(
        graph
            .records
            .values()
            .all(|record| record.module().unwrap().loaded.is_none())
    );
    assert!(graph.edges.is_empty());
    assert!(graph.consulted.is_empty());
    assert!(graph.failures.is_empty());
}

/// A load marks a `.js` file's record, the only URL a resolution asks
/// whether it loaded, recording or not; recording nothing, it marks no
/// other module's.
#[test]
fn recording_off_marks_only_a_js_file_s_load() {
    for recording in [Recording::Off, Recording::Full] {
        let project = Root {
            dir: PathBuf::from("/a"),
            origin: Origin::Project,
        };
        let mut graph = Graph::new(
            &resolution("/a/main.ts", &project),
            Roots::new(project.dir.clone()),
            recording,
        );
        let paths = ["/a/x.ts", "/a/y.mjs", "/a/w", "/a/z.js"];
        for path in paths {
            graph.admit(&resolution(path, &project)).unwrap();
            graph.load(&Url::from_file_path(path).unwrap(), None);
        }
        let sourced = paths.map(|path| {
            graph.records[&Url::from_file_path(path).unwrap()]
                .module()
                .unwrap()
                .sourced
        });
        let full = recording.is_full();
        assert_eq!(sourced, [full, full, full, true], "{recording:?}");
    }
}

/// Each failure that guards the run's authority or boundaries is a refusal
/// by rule; each that found nothing there, or failed to read, is not.
#[test]
fn the_refusals_by_rule_are_the_ones_that_guard_the_run() {
    let path = || PathBuf::from("/a/x.js");
    let rules = [
        FailureReason::NotGranted {
            builtin: &BUILTINS[0],
            refusal: GrantRefusal::Run,
        },
        FailureReason::StringCompiledImport,
        FailureReason::UnknownImporter,
        FailureReason::DynamicImport,
        FailureReason::DriverImport,
        FailureReason::Load(LoadFailure::BuiltinAttributes(&BUILTINS[0])),
        FailureReason::Load(LoadFailure::NeverResolved),
        FailureReason::Load(LoadFailure::OutsideBox),
        FailureReason::Resolve(ResolveErrorKind::Remote),
        // a Node built-in, by either form and from any importer, which no grant allows
        FailureReason::Resolve(ResolveErrorKind::NodeBuiltin {
            name: "fs".to_owned(),
            bare: true,
            importer: Box::new(BuiltinImporter::Project {
                node_gro: NodeGroFix::Installed,
            }),
        }),
        FailureReason::Resolve(ResolveErrorKind::NodeBuiltin {
            name: "fs".to_owned(),
            bare: false,
            importer: Box::new(BuiltinImporter::GroSource),
        }),
        FailureReason::Resolve(ResolveErrorKind::NodeBuiltin {
            name: "os".to_owned(),
            bare: false,
            importer: Box::new(BuiltinImporter::Package {
                name: "dep".to_owned(),
                node_gro: NodeGroFix::Installed,
            }),
        }),
        // a `#` specifier the project maps to a Node built-in's bare name
        FailureReason::Resolve(ResolveErrorKind::ImportsNodeBuiltin {
            key: "#fs".into(),
            target: "\"fs/promises\"".into(),
            name: "fs/promises".into(),
            importer: Box::new(BuiltinImporter::Project {
                node_gro: NodeGroFix::Installed,
            }),
        }),
        FailureReason::Resolve(ResolveErrorKind::UnsupportedScheme("builtin".to_owned())),
        // each kind of reserved specifier
        FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: Reserved::JsSpelling(&BUILTINS[0]),
            node_gro: NodeGroFix::Installed,
        }),
        FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: Reserved::Respelled(&BUILTINS[0]),
            node_gro: NodeGroFix::Installed,
        }),
        FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: Reserved::Unbuilt("@fuzdev/gro/fs"),
            node_gro: NodeGroFix::Installed,
        }),
        FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: Reserved::Split(&SPLIT_MODULES[0]),
            node_gro: NodeGroFix::Installed,
        }),
        FailureReason::Resolve(ResolveErrorKind::OutsideRoot {
            path: path(),
            root: path(),
            package: None,
        }),
        FailureReason::Resolve(ResolveErrorKind::IntoNodeModules {
            path: path(),
            root: path(),
        }),
        FailureReason::Resolve(ResolveErrorKind::PackageImportsProject {
            package: Box::from("p"),
            path: path(),
            project: path(),
        }),
        FailureReason::Resolve(ResolveErrorKind::WorldWritablePackage {
            name: "p".to_owned(),
            dir: path(),
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::EncodedSeparator(
            "%2F".to_owned(),
        ))),
        FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::EncodedNul(
            "%00".to_owned(),
        ))),
        // a target whose text reaches outside its package, or one Node
        // loads that gro refuses
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Exports,
            key: "./x.js".to_owned(),
            target: "\"../x.js\"".to_owned(),
            reason: TargetFault::NotRelative,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Imports,
            key: "#fs".to_owned(),
            target: "\"node:fs\"".to_owned(),
            reason: TargetFault::NotRelative,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Exports,
            key: "./x.js".to_owned(),
            target: "\"./node_modules/x.js\"".to_owned(),
            reason: TargetFault::Segment,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Exports,
            key: "./x.js".to_owned(),
            target: "\"./..?x\"".to_owned(),
            reason: TargetFault::Outside,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Imports,
            key: "#x".to_owned(),
            target: "\"./a//x.js\"".to_owned(),
            reason: TargetFault::EmptySegment,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidSubpath {
            field: MapField::Exports,
            key: "./*".to_owned(),
            matched: "../x.js".to_owned(),
        }),
        FailureReason::Resolve(ResolveErrorKind::IntoPackageRoot {
            path: path(),
            root: Box::new(package("/a", "p")),
        }),
        FailureReason::Resolve(ResolveErrorKind::InNoPackage(path())),
        FailureReason::Resolve(ResolveErrorKind::RootConflict {
            path: path(),
            recorded: Box::new(package("/a", "p")),
            admitted: Box::new(package("/a", "q")),
        }),
        FailureReason::Resolve(ResolveErrorKind::ReadOutsideBox(
            path(),
            OutsideBoxFix::NoFlag,
        )),
        // what the run serves of Gro's package, gro's own
        FailureReason::Resolve(ResolveErrorKind::GroModule {
            path: "task_args.ts?x".into(),
            fault: GroModuleFault::Missing,
        }),
        FailureReason::Resolve(ResolveErrorKind::GroModule {
            path: "gro_main.ts".into(),
            fault: GroModuleFault::NodeOnly(NodeGroFix::Installed),
        }),
        FailureReason::Resolve(ResolveErrorKind::GroPeer {
            name: "dep".into(),
            fault: Box::new(PeerFault::Undeclared),
        }),
        FailureReason::Resolve(ResolveErrorKind::NoGroLibrary(None)),
        // the loads that can't happen, each one that skipped resolution
        FailureReason::Load(LoadFailure::NoLocalPath),
        FailureReason::Load(LoadFailure::Format(ResolveErrorKind::Remote)),
        // an `"exports"` or `"imports"` target by what refused it
        FailureReason::Resolve(ResolveErrorKind::Target {
            node_gro: NodeGroFix::Installed,
            path: path(),
            error: Box::new(ResolveErrorKind::IntoNodeModules {
                path: path(),
                root: path(),
            }),
        }),
        FailureReason::Resolve(ResolveErrorKind::ImportTarget {
            package_json: path(),
            path: path(),
            error: Box::new(ResolveErrorKind::OutsideRoot {
                path: path(),
                root: path(),
                package: None,
            }),
        }),
    ];
    let nothing_there = [
        FailureReason::Resolve(ResolveErrorKind::Registry),
        FailureReason::Resolve(ResolveErrorKind::InvalidImportSpecifier),
        FailureReason::Resolve(ResolveErrorKind::NoImportScope {
            dir: path(),
            stopped_at: None,
        }),
        FailureReason::Resolve(ResolveErrorKind::ImportNotDefined {
            package_json: path(),
            defined: None,
        }),
        FailureReason::Resolve(ResolveErrorKind::ImportsPackage {
            key: "#dep".to_owned(),
            target: "\"dep\"".into(),
            specifier: "dep".into(),
        }),
        // a malformed target, which Node refuses too
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Exports,
            key: "./x.js".to_owned(),
            target: "\"x.js\"".to_owned(),
            reason: TargetFault::Bare,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Imports,
            key: "#x".to_owned(),
            target: "\".x\"".to_owned(),
            reason: TargetFault::NamesNothing,
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidTarget {
            field: MapField::Exports,
            key: "./x.js".to_owned(),
            target: "1".to_owned(),
            reason: TargetFault::NotATarget,
        }),
        FailureReason::Resolve(ResolveErrorKind::NotFound { ts_sibling: None }),
        FailureReason::Resolve(ResolveErrorKind::NoExtension { suggestion: None }),
        FailureReason::Resolve(ResolveErrorKind::UnsupportedExtension(".json".to_owned())),
        FailureReason::Resolve(ResolveErrorKind::CommonJs),
        FailureReason::Resolve(ResolveErrorKind::NoMatchingCondition {
            field: MapField::Exports,
            subpath: ".".to_owned(),
            unmatched: Vec::new(),
            conditions: Conditions::default(),
        }),
        FailureReason::Resolve(ResolveErrorKind::InvalidUrl(UrlFault::Join(
            url::ParseError::EmptyHost,
        ))),
        FailureReason::Resolve(ResolveErrorKind::Target {
            node_gro: NodeGroFix::Installed,
            path: path(),
            error: Box::new(ResolveErrorKind::NotFound { ts_sibling: None }),
        }),
        FailureReason::Resolve(ResolveErrorKind::ImportTarget {
            package_json: path(),
            path: path(),
            error: Box::new(ResolveErrorKind::NotFound { ts_sibling: None }),
        }),
        // a feature that doesn't exist, the same whatever the specifier
        FailureReason::Load(LoadFailure::UnsupportedAttribute),
        FailureReason::Load(LoadFailure::ModuleType(ModuleTypeMismatch::Untyped)),
        FailureReason::Load(LoadFailure::ModuleType(ModuleTypeMismatch::NotJson)),
        FailureReason::Load(LoadFailure::ModuleType(ModuleTypeMismatch::Unsupported)),
        FailureReason::Load(LoadFailure::Read(io::ErrorKind::PermissionDenied)),
        FailureReason::Load(LoadFailure::ReplacedSinceLookup),
        FailureReason::Load(LoadFailure::TooLarge),
        FailureReason::Load(LoadFailure::Strip {
            failure: StripFailure::Parse,
            at: None,
        }),
    ];
    for reason in rules {
        assert!(reason.guards_a_boundary(), "{reason:?}");
    }
    for reason in nothing_there {
        assert!(!reason.guards_a_boundary(), "{reason:?}");
    }
}

/// Gro's library, with `a.ts` and `b.ts` and the peer `dep` at `^1`.
fn peer_embed() -> Result<Embed<'static>, EmbedError> {
    static BLOB: LazyLock<Vec<u8>> = LazyLock::new(|| {
        encode(&embed_contents(
            &[("a.ts", ""), ("b.ts", "")],
            &[],
            &[("dep", "^1")],
        ))
        .expect("the embed encodes")
    });
    Embed::decode(&BLOB)
}

/// What Gro's library's imports of its peer and the project's imports of
/// packages leave in a graph recording as `recording` says, imported and
/// loaded as a run does, each resolved afresh when `afresh`, and the
/// answers, and how many times the tree was read.
///
/// The project's package is named as the peer is, with `"exports"`, so the
/// project's import of that name is a self-reference, though the package
/// search from the project's root found the peer for Gro's library.
fn peer_imports(afresh: bool, recording: Recording) -> (Graph, Vec<Result<Url, String>>, usize) {
    let tree = LoggingTree::new(MemoryTree {
        files: BTreeMap::from([
            (
                "/p/package.json",
                r#"{"name": "dep", "type": "module", "exports": {"./x.js": "./own.js"}}"#,
            ),
            ("/p/main.js", ""),
            ("/p/own.js", ""),
            (
                "/p/node_modules/dep/package.json",
                r#"{"name": "dep", "version": "1.0.0", "type": "module", "exports": {"./x.js": "./x.js", "./y.js": "./y.js"}}"#,
            ),
            ("/p/node_modules/dep/x.js", ""),
            ("/p/node_modules/dep/y.js", ""),
            (
                "/p/node_modules/lib/package.json",
                r#"{"name": "lib", "version": "2.0.0", "type": "module", "exports": {"./x.js": "./x.js", "./y.js": "./y.js"}}"#,
            ),
            ("/p/node_modules/lib/x.js", ""),
            ("/p/node_modules/lib/y.js", ""),
        ]),
        ..Default::default()
    });
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/p/main.js", &project),
        Roots::new(project.dir.clone()),
        recording,
    )
    .with_embed(Some(peer_embed));
    let embed = peer_embed().unwrap();
    for path in ["a.ts", "b.ts"] {
        let entry = embed.module(path).unwrap();
        let module = EmbeddedModule {
            index: entry.index,
            path: entry.path,
            text: entry.code,
            imports: entry.imports,
            code_cache: entry.code_cache,
        };
        graph.admit_embedded(&module.url().unwrap(), module);
    }
    let reached = Reached::Import(Reach::Static);
    let answers = [
        ("a.ts", "dep/x.js"),
        ("b.ts", "dep/x.js"),
        ("a.ts", "dep/missing.js"),
        ("b.ts", "dep/y.js"),
        ("b.ts", "dep/missing.js"),
        ("a.ts", "dep/y.js"),
        ("a.ts", "dep/x.js"),
        ("/p/main.js", "lib/x.js"),
        ("/p/main.js", "lib/missing.js"),
        ("/p/main.js", "lib/y.js"),
        ("/p/main.js", "dep/x.js"),
        ("/p/main.js", "dep/y.js"),
        ("/p/main.js", "lib/x.js"),
    ]
    .into_iter()
    .map(|(importer, specifier)| {
        if afresh {
            graph.peers = PeerResolutions::default();
            graph.searches = PackageSearches::default();
        }
        let importer = if importer.starts_with('/') {
            Url::from_file_path(importer).unwrap().to_string()
        } else {
            format!("gro:lib/{importer}")
        };
        let resolved = resolve_into::<String>(
            &mut graph,
            Granting {
                authority: None,
                instances: Instances::default(),
            },
            &tree,
            specifier,
            &importer,
            reached,
            false,
        );
        match resolved {
            Ok(url) => {
                // its source returned, so a later resolution skips its walk
                graph.load(
                    &url,
                    Some(Loaded {
                        format: ModuleFormat::JavaScript,
                        hash: blake3::hash(b""),
                    }),
                );
                Ok(url)
            }
            Err(refused) => {
                let failure = Failure {
                    at: None,
                    reason: *refused.reason,
                };
                graph.fail(specifier, Some(&importer), reached, failure);
                Err(refused.message)
            }
        }
    })
    .collect();
    (graph, answers, tree.paths().len())
}

/// The project at `/p`, its `package.json` `project`, installing the peer
/// `dep`.
fn peer_project(project: &'static str) -> MemoryTree {
    MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", project),
            (
                "/p/node_modules/dep/package.json",
                r#"{"name": "dep", "version": "1.0.0", "type": "module", "exports": {"./x.js": "./x.js"}}"#,
            ),
            ("/p/node_modules/dep/x.js", ""),
        ]),
        ..Default::default()
    }
}

/// A project's `package.json` parsed before the run, as a command's
/// pre-pass parses it, is served to the run's resolutions while its lookup
/// finds the file unchanged, and read again once it changed: the graph of
/// a generated entry is handed the parses, never trusting them. Rewritten
/// to a type marker of another length, the project's root is no longer
/// there, so the peer's search finds no project.
#[test]
fn a_package_json_parsed_before_the_run_is_served_until_it_changes() {
    let project = r#"{"name": "app", "type": "module"}"#;
    let before = peer_project(project);
    let parsed = ParsedPackages::default();
    resolver::read_project_package(&Parsing::new(&before, &parsed), Path::new("/p"))
        .unwrap()
        .unwrap();
    let url = Url::parse(crate::GENERATED_ENTRY_URL).unwrap();
    let resolve = |tree: &MemoryTree, parsed: &ParsedPackages| {
        let mut graph = Graph::generated(
            &url,
            String::new(),
            Roots::new(PathBuf::from("/p")),
            Recording::Off,
        )
        .with_embed(Some(peer_embed))
        .with_parsed(parsed.clone());
        let embed = peer_embed().unwrap();
        let entry = embed.module("a.ts").unwrap();
        let module = EmbeddedModule {
            index: entry.index,
            path: entry.path,
            text: entry.code,
            imports: entry.imports,
            code_cache: entry.code_cache,
        };
        let importer = module.url().unwrap();
        graph.admit_embedded(&importer, module);
        let tree = LoggingTree::new(tree.clone());
        let resolved = graph.resolve(&tree, "dep/x.js", &importer).unwrap();
        let url = match resolved {
            Ok(Resolved::Module(resolution)) => Some(resolution.url),
            Ok(other) => panic!("not a module: {other:?}"),
            Err(_) => None,
        };
        let reads = tree
            .reads()
            .iter()
            .filter(|path| *path == Path::new("/p/package.json"))
            .count();
        (url, reads)
    };
    let x = Url::from_file_path("/p/node_modules/dep/x.js").unwrap();
    assert_eq!(resolve(&before, &parsed), (Some(x.clone()), 0));
    // a graph handed none reads it
    assert_eq!(resolve(&before, &ParsedPackages::default()), (Some(x), 1));
    // the same file, its identity kept, rewritten to another length
    let after = peer_project(r#"{"type": "module"}"#);
    assert_eq!(after.id("/p/package.json"), before.id("/p/package.json"));
    assert_eq!(resolve(&after, &parsed), (None, 1));
}

/// A graph's URL of an importer is what its text parses to, whichever was
/// asked for before: the same text again, another, or one that parses to
/// another text, and a text that doesn't parse is refused each time.
#[test]
fn an_importer_s_url_is_what_its_text_parses_to() {
    let mut graph = project_graph(&[]);
    for referrer in [
        "file:///a/x.js",
        "file:///a/x.js",
        "file:///a/y.js",
        "FILE:///a/y.js",
        "file:///a/y.js",
        "file:///a/./x.js",
        "gro:lib/a.ts",
        "file:///a/x.js",
    ] {
        assert_eq!(
            graph.importer_url(referrer),
            Url::parse(referrer),
            "{referrer}"
        );
    }
    for _ in 0..2 {
        assert!(graph.importer_url("not a url").is_err());
    }
    assert_eq!(
        graph.importer_url("file:///a/x.js"),
        Url::parse("file:///a/x.js")
    );
}

/// A graph's URL of each embedded module is the module's own, whichever
/// was asked for first and however often.
#[test]
fn an_embedded_module_s_url_is_its_own() {
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/p/main.js", &project),
        Roots::new(project.dir.clone()),
        Recording::Off,
    );
    let embed = peer_embed().unwrap();
    let module = |path| {
        let entry = embed.module(path).unwrap();
        EmbeddedModule {
            index: entry.index,
            path: entry.path,
            text: entry.code,
            imports: entry.imports,
            code_cache: entry.code_cache,
        }
    };
    for path in ["b.ts", "a.ts", "b.ts", "a.ts"] {
        let module = module(path);
        let url = graph.embedded_url(&module).unwrap();
        assert_eq!(url, module.url().unwrap());
        assert_eq!(url.as_str(), format!("gro:lib/{path}"));
    }
}

/// A graph holds the same record, and each import gets the same answer,
/// its refusal naming its own importer, whether Gro's library's imports of
/// a peer and the project's of a package's subpaths are answered from the
/// graph's earlier resolutions and package searches or each resolved
/// afresh, which reads the tree more, recording in full or not.
#[test]
fn a_package_answered_again_leaves_the_record_resolving_afresh_would() {
    for recording in [Recording::Off, Recording::Full] {
        let (kept, kept_answers, kept_calls) = peer_imports(false, recording);
        let (afresh, afresh_answers, afresh_calls) = peer_imports(true, recording);
        assert_eq!(kept_answers, afresh_answers, "{recording:?}");
        let refusal = |index: usize| kept_answers[index].as_ref().unwrap_err().as_str();
        assert!(refusal(2).starts_with("cannot resolve 'dep/missing.js' from gro:lib/a.ts: "));
        assert!(refusal(4).starts_with("cannot resolve 'dep/missing.js' from gro:lib/b.ts: "));
        assert!(refusal(8).starts_with("cannot resolve 'lib/missing.js' from file:///p/main.js: "));
        assert!(refusal(11).starts_with("cannot resolve 'dep/y.js' from file:///p/main.js: "));
        let url = |path: &str| Ok(Url::from_file_path(path).unwrap());
        assert_eq!(kept_answers[3], url("/p/node_modules/dep/y.js"));
        assert_eq!(kept_answers[9], url("/p/node_modules/lib/y.js"));
        // the project's own package, by its self-reference
        assert_eq!(kept_answers[10], url("/p/own.js"));
        assert_eq!(kept.records, afresh.records);
        assert_eq!(kept.edges, afresh.edges);
        assert_eq!(kept.consulted, afresh.consulted);
        assert_eq!(format!("{:?}", kept.reads), format!("{:?}", afresh.reads));
        assert_eq!(kept.failures, afresh.failures);
        assert_eq!(kept.roots, afresh.roots);
        assert_eq!(kept.consulted.is_empty(), !recording.is_full());
        assert!(kept_calls < afresh_calls, "{kept_calls} < {afresh_calls}");
    }
}

/// The package `lib`'s subpaths, `lib/x.js` then `lib/y.js`, each resolved
/// from the project's entry in a graph recording as `recording` says: in
/// one graph, kept when `kept`, or each in a fresh graph.
fn lib_subpaths(
    tree: &MemoryTree,
    recording: Recording,
    kept: bool,
) -> Vec<Result<Resolved, ResolveError>> {
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let graph = || {
        Graph::new(
            &resolution("/p/main.js", &project),
            Roots::new(project.dir.clone()),
            recording,
        )
    };
    let entry = Url::from_file_path("/p/main.js").unwrap();
    let mut one = graph();
    ["lib/x.js", "lib/y.js"]
        .into_iter()
        .map(|specifier| {
            let mut fresh = graph();
            let graph = if kept { &mut one } else { &mut fresh };
            graph.resolve(tree, specifier, &entry).unwrap()
        })
        .collect()
}

/// A tree whose project installs the package `lib`, exporting `./x.js` and
/// `./y.js`, with `world_writable` its world-writable directories.
fn lib_tree(world_writable: Vec<&'static str>) -> MemoryTree {
    MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", r#"{"name": "app", "type": "module"}"#),
            ("/p/main.js", ""),
            (
                "/p/node_modules/lib/package.json",
                r#"{"name": "lib", "version": "2.0.0", "type": "module", "exports": {"./x.js": "./x.js", "./y.js": "./y.js"}}"#,
            ),
            ("/p/node_modules/lib/x.js", ""),
            ("/p/node_modules/lib/y.js", ""),
        ]),
        world_writable,
        ..Default::default()
    }
}

/// A package's second subpath resolves in a graph as it does in a fresh
/// one, its files consulted included, recording in full or not; with a
/// world-writable directory holding the package, both are refused.
#[test]
fn a_package_s_second_subpath_resolves_as_in_a_fresh_graph() {
    for recording in [Recording::Off, Recording::Full] {
        let tree = lib_tree(Vec::new());
        let kept = lib_subpaths(&tree, recording, true);
        assert_eq!(kept, lib_subpaths(&tree, recording, false), "{recording:?}");
        let Ok(Resolved::Module(y)) = &kept[1] else {
            panic!("lib/y.js resolves: {kept:?}");
        };
        assert_eq!(
            y.url,
            Url::from_file_path("/p/node_modules/lib/y.js").unwrap()
        );
        assert_eq!(y.files_consulted.is_empty(), !recording.is_full());
        for holder in ["/p/node_modules", "/p/node_modules/lib"] {
            let tree = lib_tree(vec![holder]);
            for answer in lib_subpaths(&tree, recording, true) {
                assert!(
                    matches!(
                        &answer,
                        Err(ResolveError {
                            kind: ResolveErrorKind::WorldWritablePackage { dir, .. },
                            ..
                        }) if dir == Path::new(holder)
                    ),
                    "{recording:?} {holder}: {answer:?}"
                );
            }
        }
    }
}

/// A package search kept by a graph that records nothing is replayed only
/// once its `package.json` passes the tree's check again, as a kept parse
/// is: a read the tree refuses now refuses the next subpath.
#[test]
fn a_kept_package_search_passes_the_tree_s_check_again() {
    struct Refusing<'a> {
        tree: &'a MemoryTree,
        refuse: Cell<bool>,
    }
    impl SourceTree for Refusing<'_> {
        fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
            self.tree.lookup(path)
        }
        fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
            self.check_read(path)?;
            self.tree.read(path, id)
        }
        fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
            self.tree.is_world_writable(dir)
        }
        fn check_read(&self, path: &Path) -> io::Result<()> {
            if self.refuse.get() && path == Path::new("/p/node_modules/lib/package.json") {
                return Err(ReadRefusal::OutsideGraph(path.to_owned()).into());
            }
            Ok(())
        }
    }
    let memory = lib_tree(Vec::new());
    let tree = Refusing {
        tree: &memory,
        refuse: Cell::new(false),
    };
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/p/main.js", &project),
        Roots::new(project.dir.clone()),
        Recording::Off,
    );
    let entry = Url::from_file_path("/p/main.js").unwrap();
    assert!(matches!(
        graph.resolve(&tree, "lib/x.js", &entry),
        Some(Ok(Resolved::Module(_)))
    ));
    tree.refuse.set(true);
    let refused = graph.resolve(&tree, "lib/y.js", &entry).unwrap();
    assert!(
        matches!(
            &refused,
            Err(ResolveError {
                kind: ResolveErrorKind::ReadOutsideGraph(path),
                ..
            }) if path == Path::new("/p/node_modules/lib/package.json")
        ),
        "{refused:?}"
    );
}

/// A package search is kept by its importer's directory as well as the
/// package's name: in one graph, an importer in another directory, with a
/// nearer install of the package, finds its own, and the first importer
/// still finds the project's.
#[test]
fn a_package_search_is_kept_per_importer_directory() {
    let tree = MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", r#"{"name": "app", "type": "module"}"#),
            ("/p/main.js", ""),
            ("/p/a/m.js", ""),
            (
                "/p/node_modules/lib/package.json",
                r#"{"name": "lib", "type": "module", "exports": {"./x.js": "./x.js"}}"#,
            ),
            ("/p/node_modules/lib/x.js", ""),
            (
                "/p/a/node_modules/lib/package.json",
                r#"{"name": "lib", "type": "module", "exports": {"./x.js": "./x.js"}}"#,
            ),
            ("/p/a/node_modules/lib/x.js", ""),
        ]),
        ..Default::default()
    };
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution("/p/main.js", &project),
        Roots::new(project.dir.clone()),
        Recording::Off,
    );
    graph.admit(&resolution("/p/a/m.js", &project)).unwrap();
    let root_of = |graph: &mut Graph, importer: &str| {
        let importer = Url::from_file_path(importer).unwrap();
        match graph.resolve(&tree, "lib/x.js", &importer).unwrap() {
            Ok(Resolved::Module(resolution)) => resolution.root.dir,
            other => panic!("lib/x.js resolves: {other:?}"),
        }
    };
    for (importer, root) in [
        ("/p/main.js", "/p/node_modules/lib"),
        ("/p/a/m.js", "/p/a/node_modules/lib"),
        ("/p/main.js", "/p/node_modules/lib"),
        ("/p/a/m.js", "/p/a/node_modules/lib"),
    ] {
        assert_eq!(root_of(&mut graph, importer), Path::new(root), "{importer}");
    }
}

/// A walk's refusal keeps the reason the loader's refusal of the same import
/// has: a builtin refused for want of a grant, a Node built-in, and a
/// missing file, each from a project module, with the loader's message
/// naming the specifier.
#[test]
fn a_walk_s_refusal_keeps_the_loader_s_reason() {
    let tree = MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", r#"{"name": "p", "type": "module"}"#),
            ("/p/main.js", ""),
        ]),
        ..Default::default()
    };
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let graph = || {
        Graph::new(
            &resolution("/p/main.js", &project),
            Roots::new(project.dir.clone()),
            Recording::Off,
        )
    };
    let granting = Granting {
        authority: None,
        instances: Instances::default(),
    };
    let importer = Url::from_file_path("/p/main.js").unwrap();
    let reached = Reached::Import(Reach::Static);
    for specifier in [BUILTINS[0].specifier, "node:fs", "./missing.js"] {
        let shown = resolve_into::<String>(
            &mut graph(),
            granting,
            &tree,
            specifier,
            importer.as_str(),
            reached,
            false,
        )
        .unwrap_err();
        let unshown = resolve_into::<Unshown>(
            &mut graph(),
            granting,
            &tree,
            specifier,
            importer.as_str(),
            reached,
            false,
        )
        .unwrap_err();
        assert_eq!(shown.reason, unshown.reason, "{specifier}");
        assert!(shown.message.contains(specifier), "{}", shown.message);
    }
}
