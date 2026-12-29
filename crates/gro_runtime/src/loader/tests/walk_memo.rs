//! Tests for the memo a walk resolves through (`walk_memo.rs`): an answer
//! it gives from another importer's lookups is the one a fresh search
//! gives, a failure is asked again each time, and a package's holders are
//! checked per importer.

use std::cell::{Cell, RefCell};

use super::*;
use crate::bootstrap::Instances;
use crate::loader::graph::{FailureReason, Reach};
use crate::loader::resolve::{Granting, resolve_into};
use crate::loader::walk_memo::WalkMemo;
use crate::resolver::test_tree::{Call, LoggingTree};
use crate::resolver::{Entry, Origin, Resolution, ResolveErrorKind, Root, SourceTree};

/// The resolution of the file at `path` inside `root`, its identity made up.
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

/// The graph of the project at `project`, recording nothing, as a walk's,
/// its entry `entry` and each of `importers` recorded inside its root.
fn walk_graph(project: &str, entry: &str, importers: &[(&str, &Root)]) -> Graph {
    let root = Root {
        dir: PathBuf::from(project),
        origin: Origin::Project,
    };
    let mut graph = Graph::new(
        &resolution(entry, &root),
        Roots::new(root.dir.clone()),
        Recording::Off,
    );
    for (path, root) in importers {
        graph.admit(&resolution(path, root)).unwrap();
    }
    graph
}

/// What one import resolved to: the module's URL and its origin, or the
/// refusal's reason.
type Answer = Result<(Url, Origin), FailureReason>;

/// `specifier` from `importer` in `graph`, through `memo`, or without one,
/// as a run's resolution reads the tree, when `memo` is unset.
fn answer(
    graph: &mut Graph,
    memo: Option<&WalkMemo>,
    tree: &impl SourceTree,
    specifier: &str,
    importer: &str,
) -> Answer {
    let importer = Url::from_file_path(importer).unwrap();
    let resolved = match memo {
        Some(memo) => memo.resolve_into(graph, tree, specifier, importer.as_str(), Reach::Static),
        None => resolve_into::<Unshown>(
            graph,
            Granting {
                authority: None,
                instances: Instances::default(),
            },
            tree,
            specifier,
            importer.as_str(),
            Reached::Import(Reach::Static),
            false,
        ),
    };
    match resolved {
        Ok(url) => {
            let origin = graph.origin(&url).unwrap().clone();
            Ok((url, origin))
        }
        Err(refused) => Err(*refused.reason),
    }
}

/// A project at `/p` with the package `lib` installed in its
/// `node_modules`, `packages/own` linked there as `own`, and modules in
/// `a/`, `b/`, and `b/deep/`, none of which holds a `node_modules`.
fn project_tree() -> MemoryTree {
    MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", r#"{"name": "app", "type": "module"}"#),
            ("/p/main.js", ""),
            ("/p/a/m.js", ""),
            ("/p/b/m.js", ""),
            ("/p/b/deep/m.js", ""),
            (
                "/p/node_modules/lib/package.json",
                r#"{"name": "lib", "version": "1.0.0", "type": "module", "exports": "./i.js"}"#,
            ),
            ("/p/node_modules/lib/i.js", ""),
            (
                "/p/packages/own/package.json",
                r#"{"name": "own", "type": "module", "exports": "./i.js"}"#,
            ),
            ("/p/packages/own/i.js", ""),
        ]),
        links: BTreeMap::from([("/p/node_modules/own", "/p/packages/own")]),
        ..MemoryTree::default()
    }
}

/// The lookups among `calls`.
fn lookups(calls: &[Call]) -> Vec<PathBuf> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Lookup(path) => Some(path.clone()),
            Call::Read(_) | Call::WorldWritable(_) => None,
        })
        .collect()
}

/// An importer's search answered from lookups another importer made in
/// the same walk gets what a fresh search gets: a package found in an
/// ancestor's `node_modules` (installed, and linked, its origin's `linked`
/// included), a package found nowhere, refused with the same reason, and
/// one missing from a directory the memo knows has no `node_modules`.
#[test]
fn a_memo_answers_another_importer_s_search_as_a_fresh_search_would() {
    let tree = LoggingTree::new(project_tree());
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let importers = [
        ("/p/a/m.js", &project),
        ("/p/b/m.js", &project),
        ("/p/b/deep/m.js", &project),
    ];
    let fresh_graph = || walk_graph("/p", "/p/main.js", &importers);
    let memo = WalkMemo::default();
    let mut graph = fresh_graph();
    // the first importer's searches fill the memo
    for specifier in ["lib", "own", "missing"] {
        let kept = answer(&mut graph, Some(&memo), &tree, specifier, "/p/a/m.js");
        let fresh = answer(&mut fresh_graph(), None, &tree.tree, specifier, "/p/a/m.js");
        assert_eq!(kept, fresh, "{specifier}");
    }
    tree.take();
    for importer in ["/p/b/m.js", "/p/b/deep/m.js"] {
        for specifier in ["lib", "own", "missing", "other"] {
            let kept = answer(&mut graph, Some(&memo), &tree, specifier, importer);
            let fresh = answer(&mut fresh_graph(), None, &tree.tree, specifier, importer);
            assert_eq!(kept, fresh, "{importer} {specifier}");
        }
    }
    let url = |path: &str| Url::from_file_path(path).unwrap();
    let package = |name: &str, version: Option<&str>, linked: bool| Origin::Package {
        name: name.to_owned(),
        version: version.map(str::to_owned),
        linked,
    };
    assert_eq!(
        answer(&mut graph, Some(&memo), &tree, "lib", "/p/b/m.js"),
        Ok((
            url("/p/node_modules/lib/i.js"),
            package("lib", Some("1.0.0"), false)
        ))
    );
    assert_eq!(
        answer(&mut graph, Some(&memo), &tree, "own", "/p/b/m.js"),
        Ok((url("/p/packages/own/i.js"), package("own", None, true)))
    );
    assert!(matches!(
        answer(&mut graph, Some(&memo), &tree, "missing", "/p/b/deep/m.js"),
        Err(FailureReason::Resolve(
            ResolveErrorKind::PackageNotFound { .. }
        ))
    ));
    // asked afresh: a hit and a miss in `/p/node_modules`, which the first
    // importer looked up
    let calls = tree.take();
    let asked = lookups(&calls);
    // nor the project root's mode, which the first importer's walk read
    assert!(
        !calls.contains(&Call::WorldWritable(PathBuf::from("/p"))),
        "{calls:?}"
    );
    for path in [
        "/p/node_modules/lib",
        "/p/node_modules/own",
        "/p/node_modules/missing",
    ] {
        assert!(!asked.contains(&PathBuf::from(path)), "{path}: {asked:?}");
    }
    // and a directory with no `node_modules`, looked up once: `other`,
    // which no importer searched for before, isn't looked up beneath it
    let memo = WalkMemo::default();
    let mut graph = fresh_graph();
    answer(&mut graph, Some(&memo), &tree, "lib", "/p/b/deep/m.js").unwrap();
    tree.take();
    answer(&mut graph, Some(&memo), &tree, "other", "/p/b/deep/m.js").unwrap_err();
    let asked = lookups(&tree.take());
    for path in ["/p/b/node_modules/other", "/p/b/deep/node_modules/other"] {
        assert!(!asked.contains(&PathBuf::from(path)), "{path}: {asked:?}");
    }
    assert!(
        asked.contains(&PathBuf::from("/p/node_modules/other")),
        "{asked:?}"
    );
}

/// A scoped package's root, linked from a project's `node_modules` to a
/// directory beside the project, is held by different directories for two
/// importers that share its search's `node_modules`: the project's module,
/// whose walk checked the directory above the root, and a package's module
/// inside that `node_modules`, whose walk stopped below it, so its check
/// climbs past it. With the directory past it world-writable, the second
/// importer is refused, after the first's search and its memo, as a fresh
/// search refuses it.
#[test]
fn a_package_s_holders_are_checked_per_importer_whatever_the_memo_kept() {
    let tree = MemoryTree {
        files: BTreeMap::from([
            ("/w/@s/package.json", r#"{"name": "top", "type": "module"}"#),
            ("/w/@s/app/src/main.js", ""),
            (
                "/w/@s/app/node_modules/bar/package.json",
                r#"{"name": "bar", "type": "module", "exports": "./i.js"}"#,
            ),
            ("/w/@s/app/node_modules/bar/i.js", ""),
            (
                "/w/@s/foo/package.json",
                r#"{"name": "@s/foo", "type": "module", "exports": "./i.js"}"#,
            ),
            ("/w/@s/foo/i.js", ""),
        ]),
        links: BTreeMap::from([("/w/@s/app/node_modules/@s/foo", "/w/@s/foo")]),
        world_writable: vec!["/w"],
        ..MemoryTree::default()
    };
    let bar = Root {
        dir: PathBuf::from("/w/@s/app/node_modules/bar"),
        origin: Origin::Package {
            name: "bar".to_owned(),
            version: None,
            linked: false,
        },
    };
    let importers = [("/w/@s/app/node_modules/bar/i.js", &bar)];
    let fresh_graph = || walk_graph("/w/@s", "/w/@s/app/src/main.js", &importers);
    let memo = WalkMemo::default();
    let mut graph = fresh_graph();
    let project_s = answer(
        &mut graph,
        Some(&memo),
        &tree,
        "@s/foo",
        "/w/@s/app/src/main.js",
    );
    assert_eq!(
        project_s,
        answer(
            &mut fresh_graph(),
            None,
            &tree,
            "@s/foo",
            "/w/@s/app/src/main.js"
        )
    );
    assert_eq!(
        project_s.unwrap().0,
        Url::from_file_path("/w/@s/foo/i.js").unwrap()
    );
    let refused = Err(FailureReason::Resolve(
        ResolveErrorKind::WorldWritablePackage {
            name: "@s/foo".to_owned(),
            dir: PathBuf::from("/w"),
        },
    ));
    let bar_s = "/w/@s/app/node_modules/bar/i.js";
    assert_eq!(
        answer(&mut fresh_graph(), None, &tree, "@s/foo", bar_s),
        refused
    );
    assert_eq!(
        answer(&mut graph, Some(&memo), &tree, "@s/foo", bar_s),
        refused
    );
}

/// `tree`, failing each lookup of `lookup` and each mode read of `mode`
/// with a permission error.
struct Failing {
    tree: MemoryTree,
    lookup: &'static str,
    mode: &'static str,
}

impl SourceTree for Failing {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        if path == Path::new(self.lookup) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.tree.lookup(path)
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        self.tree.read(path, id)
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        if dir == Path::new(self.mode) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.tree.is_world_writable(dir)
    }

    fn check_read(&self, path: &Path) -> io::Result<()> {
        self.tree.check_read(path)
    }
}

/// A lookup or a mode read that fails is refused as a fresh search
/// refuses it, each time it is asked, never kept as an answer: the
/// lookup of a package in a `node_modules` that exists, and the mode of
/// an importer's directory.
#[test]
fn a_failed_lookup_or_mode_is_refused_each_time_never_kept() {
    let tree = Failing {
        tree: project_tree(),
        lookup: "/p/node_modules/lib",
        mode: "/p/a",
    };
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let importers = [
        ("/p/a/m.js", &project),
        ("/p/b/m.js", &project),
        ("/p/b/deep/m.js", &project),
    ];
    let fresh_graph = || walk_graph("/p", "/p/main.js", &importers);
    let memo = WalkMemo::default();
    let mut graph = fresh_graph();
    for _ in 0..2 {
        for importer in ["/p/a/m.js", "/p/b/m.js", "/p/b/deep/m.js"] {
            for specifier in ["lib", "own", "missing"] {
                let kept = answer(&mut graph, Some(&memo), &tree, specifier, importer);
                let fresh = answer(&mut fresh_graph(), None, &tree, specifier, importer);
                assert_eq!(kept, fresh, "{importer} {specifier}");
            }
        }
    }
    let failed = |answer: Answer| {
        matches!(
            answer,
            Err(FailureReason::Resolve(ResolveErrorKind::Io { .. }))
        )
    };
    assert!(failed(answer(
        &mut graph,
        Some(&memo),
        &tree,
        "lib",
        "/p/b/m.js"
    )));
    assert!(failed(answer(
        &mut graph,
        Some(&memo),
        &tree,
        "own",
        "/p/a/m.js"
    )));
}

/// `tree`, refusing every read once `refusing` is set.
struct Gated {
    tree: MemoryTree,
    refusing: Cell<bool>,
}

impl SourceTree for Gated {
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

    fn check_read(&self, _path: &Path) -> io::Result<()> {
        if self.refusing.get() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(())
    }
}

/// A `package.json` the graph parsed for one importer is served to another
/// through the memo only once the tree's own check admits it, refused as a
/// fresh search refuses it.
#[test]
fn a_kept_parse_is_checked_through_the_memo() {
    let tree = Gated {
        tree: project_tree(),
        refusing: Cell::new(false),
    };
    let project = Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Project,
    };
    let importers = [("/p/a/m.js", &project), ("/p/b/m.js", &project)];
    let mut graph = walk_graph("/p", "/p/main.js", &importers);
    let memo = WalkMemo::default();
    answer(&mut graph, Some(&memo), &tree, "lib", "/p/a/m.js").unwrap();
    tree.refusing.set(true);
    let mut fresh_graph = walk_graph("/p", "/p/main.js", &importers);
    let kept = answer(&mut graph, Some(&memo), &tree, "lib", "/p/b/m.js");
    let fresh = answer(&mut fresh_graph, None, &tree, "lib", "/p/b/m.js");
    assert_eq!(kept, fresh);
    assert!(
        matches!(
            kept,
            Err(FailureReason::Resolve(ResolveErrorKind::Io { .. }))
        ),
        "{kept:?}"
    );
}

/// The disk, each lookup logged.
struct Asked(RefCell<Vec<PathBuf>>);

impl SourceTree for Asked {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        self.0.borrow_mut().push(path.to_owned());
        DiskTree.lookup(path)
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        DiskTree.read(path, id)
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        DiskTree.is_world_writable(dir)
    }

    fn check_read(&self, path: &Path) -> io::Result<()> {
        DiskTree.check_read(path)
    }
}

/// Beneath a `node_modules` known absent, a path one byte short of
/// `PATH_MAX` is answered by the memo, absent, and one of `PATH_MAX` bytes
/// fails as a fresh lookup does: the kernel refuses it as too long before
/// it walks any of it.
#[test]
fn a_path_too_long_beneath_a_node_modules_known_absent_fails_as_fresh() {
    let dir = TestDir::on_disk("walk_memo_too_long");
    let project = dir.path().join("p");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("package.json"),
        r#"{"name": "app", "type": "module"}"#,
    )
    .unwrap();
    std::fs::write(project.join("main.js"), "").unwrap();
    let project_s = project.to_str().unwrap().to_owned();
    let main = format!("{project_s}/main.js");
    let fresh_graph = || walk_graph(&project_s, &main, &[]);
    let tree = Asked(RefCell::default());
    let memo = WalkMemo::default();
    let mut graph = fresh_graph();
    // keeps the project's `node_modules` as absent
    answer(&mut graph, Some(&memo), &tree, "x", &main).unwrap_err();
    let node_modules = format!("{project_s}/node_modules/");
    for (len, too_long) in [(4095, false), (4096, true)] {
        let name = "a".repeat(len - node_modules.len());
        let path = PathBuf::from(format!("{node_modules}{name}"));
        tree.0.take();
        let kept = answer(&mut graph, Some(&memo), &tree, &name, &main);
        let asked = tree.0.take().contains(&path);
        let fresh = answer(&mut fresh_graph(), None, &DiskTree, &name, &main);
        assert_eq!(kept, fresh, "{len}");
        assert_eq!(asked, too_long, "{len}");
        let io = matches!(
            &kept,
            Err(FailureReason::Resolve(ResolveErrorKind::Io { path: failed, .. })) if *failed == path
        );
        assert_eq!(io, too_long, "{len}: {kept:?}");
    }
}
