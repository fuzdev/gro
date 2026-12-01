//! Tests that a resolution checks and reads each path once: no directory's
//! mode, no lookup, and no `package.json` twice, every directory a walk
//! passes still checked, and nothing kept from one resolution to the next.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use url::Url;

use super::from_entry;
use crate::file_id::FileId;
use crate::resolver::test_tree::MemoryTree;
use crate::resolver::{
    Entry, NodeGroFix, Resolution, ResolveErrorKind, ResolveOptions, Resolved, SourceTree,
    resolve_from,
};

/// What a resolution asked of its tree.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    Lookup(PathBuf),
    Read(PathBuf),
    WorldWritable(PathBuf),
}

/// A tree that logs every call, its world-writable directories `extra`
/// beside the inner tree's, settable between resolutions.
struct LoggingTree {
    tree: MemoryTree,
    calls: RefCell<Vec<Call>>,
    extra: Cell<Option<&'static str>>,
}

impl LoggingTree {
    fn new(tree: MemoryTree) -> Self {
        Self {
            tree,
            calls: RefCell::default(),
            extra: Cell::new(None),
        }
    }

    /// The calls since the last take.
    fn take(&self) -> Vec<Call> {
        self.calls.take()
    }
}

impl SourceTree for LoggingTree {
    fn lookup(&self, path: &Path) -> io::Result<Option<Entry>> {
        self.calls.borrow_mut().push(Call::Lookup(path.to_owned()));
        self.tree.lookup(path)
    }

    fn read(&self, path: &Path, id: FileId) -> io::Result<Vec<u8>> {
        self.calls.borrow_mut().push(Call::Read(path.to_owned()));
        self.tree.read(path, id)
    }

    fn is_world_writable(&self, dir: &Path) -> io::Result<bool> {
        self.calls
            .borrow_mut()
            .push(Call::WorldWritable(dir.to_owned()));
        Ok(self
            .extra
            .get()
            .is_some_and(|extra| dir == Path::new(extra))
            || self.tree.is_world_writable(dir)?)
    }
}

/// A project at `/p` mapping `#lib/*` into `src/lib` and its own
/// `proj/self.js`, with `foo` and the scoped `@s/bar` installed, each a
/// real directory, `foo` with a `dist/` of `.js` targets, one under a
/// nested `package.json` that isn't a module scope, and `untyped` with no
/// `"type"`.
fn project() -> MemoryTree {
    MemoryTree {
        files: BTreeMap::from([
            (
                "/p/package.json",
                r##"{"name": "proj", "type": "module", "imports": {"#lib/*": "./src/lib/*"}, "exports": {"./self.js": "./src/lib/self.js"}}"##,
            ),
            ("/p/m.ts", ""),
            ("/p/src/lib/main.ts", ""),
            ("/p/src/lib/x.js", ""),
            ("/p/src/lib/self.js", ""),
            (
                "/p/node_modules/foo/package.json",
                r#"{"type": "module", "exports": {"./x.js": "./dist/x.js", "./cjs.js": "./dist/cjs/c.js"}}"#,
            ),
            ("/p/node_modules/foo/dist/x.js", ""),
            (
                "/p/node_modules/foo/dist/cjs/package.json",
                r#"{"type": "commonjs"}"#,
            ),
            ("/p/node_modules/foo/dist/cjs/c.js", ""),
            ("/p/node_modules/foo/sub/y.mjs", ""),
            (
                "/p/node_modules/@s/bar/package.json",
                r#"{"type": "module", "exports": "./i.js"}"#,
            ),
            ("/p/node_modules/@s/bar/i.js", ""),
            (
                "/p/node_modules/@s/baz/package.json",
                r#"{"type": "module"}"#,
            ),
            ("/p/node_modules/@s/baz/i.mjs", ""),
            (
                "/p/node_modules/untyped/package.json",
                r#"{"exports": "./i.js"}"#,
            ),
            ("/p/node_modules/untyped/i.js", ""),
        ]),
        ..MemoryTree::default()
    }
}

/// The resolutions [`each_resolution_asks_each_path_once`] makes: the
/// importer, the specifier, and the directories its walks check.
const CASES: [(&str, &str, &[&str]); 6] = [
    // from the project's root, through the root's package.json and holders
    (
        "/p/m.ts",
        "foo/x.js",
        &[
            "/p",
            "/p/node_modules",
            "/p/node_modules/foo",
            "/p/node_modules/foo/dist",
        ],
    ),
    // from below the scope, whose directories the walk to the bound passes
    (
        "/p/src/lib/main.ts",
        "foo/x.js",
        &[
            "/p/src/lib",
            "/p/src",
            "/p",
            "/p/node_modules",
            "/p/node_modules/foo",
            "/p/node_modules/foo/dist",
        ],
    ),
    // from inside node_modules, to a scoped package beside the importer's
    (
        "/p/node_modules/foo/sub/y.mjs",
        "@s/bar",
        &[
            "/p/node_modules/foo/sub",
            "/p/node_modules/foo",
            "/p/node_modules",
            "/p",
            "/p/node_modules/@s",
            "/p/node_modules/@s/bar",
        ],
    ),
    // from inside the scope directory it imports from
    (
        "/p/node_modules/@s/baz/i.mjs",
        "@s/bar",
        &[
            "/p/node_modules/@s/baz",
            "/p/node_modules/@s",
            "/p/node_modules",
            "/p",
            "/p/node_modules/@s/bar",
        ],
    ),
    // a `#` specifier's `.js` target, whose walk ends at the mapping scope
    ("/p/m.ts", "#lib/x.js", &["/p", "/p/src/lib", "/p/src"]),
    // and a self-reference's
    ("/p/m.ts", "proj/self.js", &["/p", "/p/src/lib", "/p/src"]),
];

/// A resolution looks up no path twice, reads no `package.json` twice, and
/// checks no directory's mode twice, while every directory its walks pass
/// is checked: the project root's `package.json`, read for the scope,
/// bounds the search unread again, a package's or a mapping scope's
/// `package.json` ends its `.js` target's walk for the `"type"`, and the
/// `node_modules` and scope directory of a package at its own path aren't
/// looked up for their real paths.
#[test]
fn each_resolution_asks_each_path_once() {
    let tree = LoggingTree::new(project());
    for (importer, specifier, checked) in CASES {
        let importer = Url::from_file_path(importer).unwrap();
        // the entry's own walk is the graph's, before any resolution
        let roots = super::roots(&tree, &importer);
        tree.take();
        super::resolve(&tree, specifier, &importer, &roots)
            .unwrap_or_else(|error| panic!("{specifier}: {error}"));
        let calls = tree.take();
        let unique: BTreeSet<&Call> = calls.iter().collect();
        assert_eq!(
            unique.len(),
            calls.len(),
            "{importer} {specifier}: {calls:#?}"
        );
        let world_writable: BTreeSet<&Path> = calls
            .iter()
            .filter_map(|call| match call {
                Call::WorldWritable(dir) => Some(dir.as_path()),
                Call::Lookup(_) | Call::Read(_) => None,
            })
            .collect();
        let expected: BTreeSet<&Path> = checked.iter().map(Path::new).collect();
        assert_eq!(world_writable, expected, "{importer} {specifier}");
        for dir in ["/p/node_modules", "/p/node_modules/@s"] {
            assert!(
                !calls.contains(&Call::Lookup(PathBuf::from(dir))),
                "{importer} {specifier}: {dir} looked up: {calls:#?}"
            );
        }
    }
}

/// The walk for a `.js` target's `"type"` reads the nearest `package.json`
/// below the one that maps it, and takes the `"type"` of the one that maps
/// it from what it says.
#[test]
fn a_target_s_type_is_its_nearest_package_json_s() {
    let tree = project();
    let importer = Url::from_file_path("/p/m.ts").unwrap();
    assert_eq!(
        from_entry(&tree, "foo/cjs.js", &importer).unwrap_err().kind,
        ResolveErrorKind::Target {
            node_gro: NodeGroFix::Installed,
            path: PathBuf::from("/p/node_modules/foo/dist/cjs/c.js"),
            error: Box::new(ResolveErrorKind::NotModuleType {
                package_json: PathBuf::from("/p/node_modules/foo/dist/cjs/package.json"),
            }),
        }
    );
    assert_eq!(
        from_entry(&tree, "untyped", &importer).unwrap_err().kind,
        ResolveErrorKind::Target {
            node_gro: NodeGroFix::Installed,
            path: PathBuf::from("/p/node_modules/untyped/i.js"),
            error: Box::new(ResolveErrorKind::NotModuleType {
                package_json: PathBuf::from("/p/node_modules/untyped/package.json"),
            }),
        }
    );
}

/// A directory made world-writable between two resolutions refuses the
/// second: every resolution checks its directories afresh.
#[test]
fn a_directory_made_world_writable_refuses_the_next_resolution() {
    let tree = LoggingTree::new(project());
    let importer = Url::from_file_path("/p/src/lib/main.ts").unwrap();
    let roots = super::roots(&tree, &importer);
    for dir in ["/p/src", "/p/node_modules", "/p/node_modules/foo/dist"] {
        tree.extra.set(None);
        super::resolve(&tree, "foo/x.js", &importer, &roots).unwrap();
        tree.extra.set(Some(dir));
        let error = super::resolve(&tree, "foo/x.js", &importer, &roots).unwrap_err();
        match dir {
            "/p/src" => assert_eq!(
                error.kind,
                ResolveErrorKind::NoProjectRoot {
                    dir: PathBuf::from("/p/src/lib"),
                    stopped_at: Some(PathBuf::from(dir)),
                }
            ),
            "/p/node_modules" => assert_eq!(
                error.kind,
                ResolveErrorKind::WorldWritablePackage {
                    name: "foo".to_owned(),
                    dir: PathBuf::from(dir),
                }
            ),
            _ => assert_eq!(
                error.kind,
                ResolveErrorKind::Target {
                    node_gro: NodeGroFix::Installed,
                    path: PathBuf::from("/p/node_modules/foo/dist/x.js"),
                    error: Box::new(ResolveErrorKind::NoTypeScope {
                        stopped_at: Some(PathBuf::from(dir)),
                    }),
                }
            ),
        }
    }
}

/// A resolution asks whether its URL loaded only of a `.js` file, the one
/// format whose walk a loaded module skips.
#[test]
fn only_a_js_file_s_url_is_asked_whether_it_loaded() {
    let mut tree = project();
    tree.files.insert("/p/src/lib/y.mjs", "");
    let importer = Url::from_file_path("/p/m.ts").unwrap();
    let roots = super::roots(&tree, &importer);
    let asked = RefCell::new(Vec::new());
    let loaded = |url: &Url| {
        asked.borrow_mut().push(url.path().to_owned());
        false
    };
    for specifier in [
        "./src/lib/main.ts",
        "#lib/main.ts",
        "./src/lib/y.mjs",
        "./src/lib/x.js",
        "foo/x.js",
    ] {
        let options = ResolveOptions {
            loaded: &loaded,
            ..ResolveOptions::default()
        };
        let resolved = resolve_from(
            &tree,
            Err(None),
            specifier,
            &importer,
            roots.project(),
            &roots,
            options,
        );
        assert!(
            matches!(resolved, Ok(Resolved::Module(_))),
            "{specifier}: {resolved:?}"
        );
    }
    assert_eq!(
        asked.take(),
        ["/p/src/lib/x.js", "/p/node_modules/foo/dist/x.js"]
    );
}

/// A resolution that records nothing keeps no `package.json` it read, and
/// resolves as one that records does, which keeps each.
#[test]
fn a_resolution_that_records_nothing_keeps_no_files() {
    let tree = project();
    let importer = Url::from_file_path("/p/m.ts").unwrap();
    let roots = super::roots(&tree, &importer);
    let root = roots.project();
    for specifier in ["foo/x.js", "#lib/x.js", "proj/self.js", "./src/lib/x.js"] {
        let resolve = |record| {
            let options = ResolveOptions {
                record,
                ..ResolveOptions::default()
            };
            match resolve_from(
                &tree,
                Err(None),
                specifier,
                &importer,
                root,
                &roots,
                options,
            ) {
                Ok(Resolved::Module(resolution)) => resolution,
                other => panic!("{specifier}: {other:?}"),
            }
        };
        let (recorded, off) = (resolve(true), resolve(false));
        assert!(!recorded.files_consulted.is_empty(), "{specifier}");
        assert!(off.files_consulted.is_empty(), "{specifier}");
        assert_eq!(
            Resolution {
                files_consulted: Vec::new(),
                ..recorded
            },
            off,
            "{specifier}"
        );
    }
}
