use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;
use crate::loader::graph::{Loaded, Recording};
use crate::loader::reads::{Reads, RecordingTree};
use crate::resolver::test_tree::MemoryTree;
use crate::resolver::{self, NodeGroFix, module_format};

/// A test's `'static` string.
fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// A project at `<base>/p` with a self-reference, a scoped package with a
/// package nested in its own `node_modules`, a package linked from
/// `<base>/q`, and a directory `src-x` beside `src`, as `(path, content)`
/// pairs and the link. The linked package's paths sort after the
/// project's and `src-x`'s after `src`'s, while their ids sort before, so
/// the dump's order is the ids', not the record's.
fn tree(base: &str) -> MemoryTree {
    let files = [
        (
            "p/package.json",
            r#"{"name": "app", "type": "module", "exports": {"./self.js": "./self.js"}}"#,
        ),
        ("p/src/main.ts", "// main"),
        ("p/self.js", "// self"),
        ("p/src-x/y.js", "// y"),
        (
            "p/node_modules/@sc/pkg/package.json",
            r#"{"name": "@sc/pkg", "version": "1.0.0", "exports": "./i.mjs"}"#,
        ),
        ("p/node_modules/@sc/pkg/i.mjs", "// i"),
        (
            "p/node_modules/@sc/pkg/node_modules/nested/package.json",
            r#"{"exports": "./n.mjs"}"#,
        ),
        ("p/node_modules/@sc/pkg/node_modules/nested/n.mjs", "// n"),
        (
            "q/package.json",
            r#"{"name": "lnk", "version": "0.1.0", "exports": {"./l.mjs": "./l.mjs"}}"#,
        ),
        ("q/l.mjs", "// l"),
    ];
    MemoryTree {
        files: files
            .into_iter()
            .map(|(path, content)| (leak(format!("{base}/{path}")), content))
            .collect(),
        links: BTreeMap::from([(
            leak(format!("{base}/p/node_modules/lnk")),
            leak(format!("{base}/q")),
        )]),
        ..MemoryTree::default()
    }
}

/// The dump of the graph of `<base>/p/src/main.ts` in [`tree`], each of
/// `imports` (importer relative to `base`, specifier) resolved, admitted,
/// linked, and loaded in order, as the loader would, recording in full.
fn dump_of(base: &str, imports: &[(&str, &str)]) -> GraphDump {
    let tree = tree(base);
    let mut reads = Reads::default();
    let (entry, roots, _) = resolver::resolve_entry_with_bound(
        &RecordingTree::new(&tree, &mut reads),
        Path::new(&format!("{base}/p/src/main.ts")),
        Path::new("/"),
    )
    .unwrap();
    let mut graph = Graph::new(&entry, roots, Recording::Full).with_reads(reads);
    let load = |graph: &mut Graph, url: &Url| {
        let path = url.to_file_path().unwrap();
        let content = tree.files[path.to_str().unwrap()];
        graph.load(
            url,
            Some(Loaded {
                format: module_format(&path, NodeGroFix::Installed).unwrap(),
                hash: blake3::hash(content.as_bytes()),
            }),
        );
    };
    load(&mut graph, &entry.url);
    for (importer, specifier) in imports {
        let importer = Url::from_file_path(format!("{base}/{importer}")).unwrap();
        let resolver::Resolved::Module(resolution) =
            graph.resolve(&tree, specifier, &importer).unwrap().unwrap()
        else {
            panic!("{specifier} is a builtin");
        };
        graph.consult(resolution.files_consulted.iter().cloned());
        graph.admit(&resolution).unwrap();
        graph.link(&importer, specifier, Reach::Static, &resolution.url);
        load(&mut graph, &resolution.url);
    }
    let box_roots = [
        PathBuf::from(format!("{base}/p")),
        PathBuf::from(format!("{base}/q")),
    ];
    dump_graph(&graph, &entry.url, &box_roots).unwrap()
}

const IMPORTS: [(&str, &str); 7] = [
    ("p/src/main.ts", "../src-x/y.js"),
    ("p/src/main.ts", "app/self.js"),
    ("p/src/main.ts", "@sc/pkg"),
    ("p/src/main.ts", "lnk/l.mjs"),
    ("p/src/main.ts", "../self.js?q=1#f"),
    ("p/node_modules/@sc/pkg/i.mjs", "nested"),
    ("p/src/main.ts", "../self.js"),
];

fn hash(content: &str) -> String {
    blake3::hash(content.as_bytes()).to_hex().to_string()
}

/// The dump of a graph with a self-reference, a scoped package, a
/// package nested in another's `node_modules`, a linked package, and a
/// module imported with a query and fragment, pinned whole.
#[test]
fn a_graph_dumps_with_path_ids() {
    let dump = serde_json::to_value(dump_of("/w", &IMPORTS)).unwrap();
    let tree = tree("/w");
    let file = |path: &str| hash(tree.files[leak(format!("/w/{path}"))]);
    let project = json!({"kind": "project"});
    let static_import = |specifier: &str, resolved: &str| json!({"specifier": specifier, "resolved": resolved, "reach": "static"});
    let expected = json!({
        "graph_version": 3,
        "roots": ["project:src/main.ts"],
        "modules": [
            {
                "id": "linked:../q/l.mjs",
                "blake3": file("q/l.mjs"),
                "origin": {"kind": "package", "name": "lnk", "version": "0.1.0", "linked": true},
                "format": "javascript",
                "imports": [],
            },
            {
                "id": "project:node_modules/@sc/pkg/i.mjs",
                "blake3": file("p/node_modules/@sc/pkg/i.mjs"),
                "origin": {"kind": "package", "name": "@sc/pkg", "version": "1.0.0", "linked": false},
                "format": "javascript",
                "imports": [static_import(
                    "nested",
                    "project:node_modules/@sc/pkg/node_modules/nested/n.mjs",
                )],
            },
            {
                "id": "project:node_modules/@sc/pkg/node_modules/nested/n.mjs",
                "blake3": file("p/node_modules/@sc/pkg/node_modules/nested/n.mjs"),
                "origin": {"kind": "package", "name": "nested", "version": null, "linked": false},
                "format": "javascript",
                "imports": [],
            },
            {
                "id": "project:self.js",
                "blake3": file("p/self.js"),
                "origin": project,
                "format": "javascript",
                "imports": [],
            },
            {
                "id": "project:self.js?q=1#f",
                "blake3": file("p/self.js"),
                "origin": project,
                "format": "javascript",
                "imports": [],
            },
            {
                "id": "project:src-x/y.js",
                "blake3": file("p/src-x/y.js"),
                "origin": project,
                "format": "javascript",
                "imports": [],
            },
            {
                "id": "project:src/main.ts",
                "blake3": file("p/src/main.ts"),
                "origin": project,
                "format": "typescript",
                "imports": [
                    static_import("../self.js", "project:self.js"),
                    static_import("../self.js?q=1#f", "project:self.js?q=1#f"),
                    static_import("../src-x/y.js", "project:src-x/y.js"),
                    static_import("@sc/pkg", "project:node_modules/@sc/pkg/i.mjs"),
                    static_import("app/self.js", "project:self.js"),
                    static_import("lnk/l.mjs", "linked:../q/l.mjs"),
                ],
            },
        ],
        "consulted": [
            // a package's for its exports and its origin's version
            {"id": "linked:../q/package.json", "blake3": file("q/package.json"), "fields": ["exports", "version"]},
            {"id": "project:node_modules/@sc/pkg/node_modules/nested/package.json", "blake3": file("p/node_modules/@sc/pkg/node_modules/nested/package.json"), "fields": ["exports", "version"]},
            // and as its module's scope, for a self-reference of the name it doesn't have
            {"id": "project:node_modules/@sc/pkg/package.json", "blake3": file("p/node_modules/@sc/pkg/package.json"), "fields": ["exports", "name", "version"]},
            // the walk for the root, the self-reference, and the `.js` modules' type
            {"id": "project:package.json", "blake3": file("p/package.json"), "fields": ["exports", "keys", "name", "type"]},
        ],
        // each subdirectory's own package.json on each walk up, and
        // its node_modules entry on each search
        "absent": [
            "project:src-x/package.json",
            "project:src/node_modules/@sc/pkg",
            "project:src/node_modules/lnk",
            "project:src/package.json",
        ],
        "local": {},
    });
    // pinned apart from local, checked below
    let mut without_local = dump.clone();
    without_local["local"] = json!({});
    assert_eq!(without_local, expected, "{dump:#}");
    // every id has its absolute path, and only local has any
    let mut ids: Vec<&str> = ["linked:../q/l.mjs", "linked:../q/package.json"].into();
    for path in [
        "node_modules/@sc/pkg/i.mjs",
        "node_modules/@sc/pkg/node_modules/nested/n.mjs",
        "node_modules/@sc/pkg/node_modules/nested/package.json",
        "node_modules/@sc/pkg/package.json",
        "package.json",
        "self.js",
        "src-x/package.json",
        "src-x/y.js",
        "src/main.ts",
        "src/node_modules/@sc/pkg",
        "src/node_modules/lnk",
        "src/package.json",
    ] {
        ids.push(leak(format!("project:{path}")));
    }
    let paths: serde_json::Map<String, Value> = ids
        .iter()
        .map(|id| {
            let path = id.strip_prefix("project:").map_or_else(
                || id.replace("linked:../", "/w/"),
                |path| format!("/w/p/{path}"),
            );
            ((*id).to_owned(), Value::String(path))
        })
        .collect();
    assert_eq!(
        dump["local"],
        json!({"project": "/w/p", "box": ["/w/p", "/w/q"], "paths": paths})
    );
}

/// The same graph reached in another order, from a project at another
/// path, dumps the same but for `local`.
#[test]
fn a_dump_is_independent_of_order_and_location() {
    let mut reversed = IMPORTS;
    reversed.reverse();
    // the nested package needs its importer resolved first
    reversed.swap(1, 4);
    let here = dump_of("/w", &IMPORTS);
    let moved = dump_of("/x/y", &reversed);
    assert_ne!(here.local, moved.local);
    assert_eq!(
        GraphDump {
            local: here.local.clone(),
            ..moved
        },
        here
    );
}

/// A path a resolution passed appearing changes the dump: the
/// subdirectory's own `package.json`, a type marker the walks pass, is
/// consulted then, not absent.
#[test]
fn an_absent_path_appearing_changes_the_dump() {
    let before = dump_of("/w", &IMPORTS);
    assert!(
        before
            .absent
            .contains(&"project:src/package.json".to_owned())
    );
    let mut tree = tree("/w");
    tree.files
        .insert("/w/p/src/package.json", r#"{"type": "module"}"#);
    let mut reads = Reads::default();
    let (entry, roots, _) = resolver::resolve_entry_with_bound(
        &RecordingTree::new(&tree, &mut reads),
        Path::new("/w/p/src/main.ts"),
        Path::new("/"),
    )
    .unwrap();
    let graph = Graph::new(&entry, roots, Recording::Full).with_reads(reads);
    let after = dump_graph(&graph, &entry.url, &[]).unwrap();
    assert!(
        !after
            .absent
            .contains(&"project:src/package.json".to_owned())
    );
    assert!(
        after
            .consulted
            .iter()
            .any(|file| file.id == "project:src/package.json"
                && file.fields == [DumpField::Keys]
                && file.blake3 == hash(r#"{"type": "module"}"#))
    );
}

#[test]
fn ids_are_relative_to_the_project_and_escaped() {
    let p = Path::new("/home/u/p");
    let id = |path: &str| to_path_id(Path::new(path), p).unwrap();
    assert_eq!(id("/home/u/p/src/a.ts"), "project:src/a.ts");
    assert_eq!(
        id("/home/u/p/node_modules/@x/y/i.js"),
        "project:node_modules/@x/y/i.js"
    );
    assert_eq!(id("/home/u/lib/x.js"), "linked:../lib/x.js");
    assert_eq!(id("/opt/z/x.js"), "linked:../../../opt/z/x.js");
    // a sibling whose name extends the project's is outside it
    assert_eq!(id("/home/u/p2/x.js"), "linked:../p2/x.js");
    assert_eq!(id("/home/u/p/a?b#c%d.ts"), "project:a%3Fb%23c%25d.ts");
}

/// A consulted file with no read recorded, which only a host bug
/// makes, has no dump: here the entry's reads aren't passed in.
#[test]
fn a_consulted_file_with_no_read_is_unread() {
    let tree = tree("/w");
    let (entry, roots) =
        resolver::resolve_entry(&tree, Path::new("/w/p/src/main.ts"), Path::new("/")).unwrap();
    let graph = Graph::new(&entry, roots, Recording::Full);
    assert_eq!(
        dump_graph(&graph, &entry.url, &[]),
        Err(DumpError::Unread(PathBuf::from("/w/p/package.json")))
    );
}

/// A builtin module recorded in the graph, which eval's loader never
/// records, has no dump, which has no shape for one. It's
/// recorded as a run's loader links one, with the edge to it, which
/// would otherwise fail first as a URL with no path.
#[test]
fn a_builtin_module_recorded_has_no_dump() {
    let base = "/w";
    let tree = tree(base);
    let mut reads = Reads::default();
    let (entry, roots, _) = resolver::resolve_entry_with_bound(
        &RecordingTree::new(&tree, &mut reads),
        Path::new("/w/p/src/main.ts"),
        Path::new("/"),
    )
    .unwrap();
    let mut graph = Graph::new(&entry, roots, Recording::Full).with_reads(reads);
    let builtin = &resolver::BUILTINS[0];
    let url = Url::parse(builtin.url).unwrap();
    graph.admit_builtin(&url, builtin);
    graph.link(&entry.url, builtin.specifier, Reach::Static, &url);
    assert_eq!(
        dump_graph(&graph, &entry.url, &[]),
        Err(DumpError::Builtin(url))
    );
}

#[test]
fn a_path_that_is_not_utf8_has_no_id() {
    use std::os::unix::ffi::OsStrExt as _;
    let path = Path::new(std::ffi::OsStr::from_bytes(b"/p/\xff.js"));
    assert_eq!(
        to_path_id(path, Path::new("/p")),
        Err(DumpError::NotUtf8(path.to_owned()))
    );
}
