//! Gro's own checkout: a module of the project's that names a host module's
//! own file in its `src/lib`, by a relative, absolute, `file:`, or `#`
//! specifier, gets that builtin, as from Gro's library, and nothing else
//! changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use url::Url;

use super::{resolve_any, roots};
use crate::resolver::test_tree::{LoggingTree, MemoryTree};
use crate::resolver::{
    NodeGroFix, Origin, PackageField, Reserved, ResolveErrorKind, Resolved, Root, find_builtin,
    resolve_entry,
};

/// The `package.json` of Gro's checkout, its `#lib/*` mapping Gro's.
const GRO_PACKAGE_JSON: &str =
    r##"{"name": "@fuzdev/gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##;

/// A checkout at `/p` whose `package.json` is `package_json`, with the Node
/// files of the host modules `fs` and `cwd`, a library module, a file under
/// `internal/` named as a host module's, one named so outside `src/lib`, and
/// an installed package `dep` with its own `src/lib/fs.ts` and `#lib/*`.
fn checkout(package_json: &'static str) -> MemoryTree {
    let node_file = "import 'node:fs';\n";
    MemoryTree {
        files: BTreeMap::from([
            ("/p/package.json", package_json),
            ("/p/src/lib/n.gen.ts", ""),
            ("/p/src/lib/fs.ts", node_file),
            ("/p/src/lib/cwd.ts", node_file),
            ("/p/src/lib/task.ts", ""),
            ("/p/src/lib/internal/cwd.ts", node_file),
            ("/p/src/fs.ts", node_file),
            ("/p/fs.ts", node_file),
            (
                "/p/node_modules/dep/package.json",
                r##"{"name": "dep", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
            ),
            ("/p/node_modules/dep/index.js", ""),
            ("/p/node_modules/dep/src/lib/fs.ts", node_file),
        ]),
        ..MemoryTree::default()
    }
}

/// The checkout's genfile, the importer of most cases here.
fn genfile() -> Url {
    Url::parse("file:///p/src/lib/n.gen.ts").unwrap()
}

/// The URL `specifier` resolves to from `importer` in `tree`, with the
/// project's roots and `dep`'s admitted, or the refusal's kind.
fn resolved_in(
    tree: &MemoryTree,
    specifier: &str,
    importer: &Url,
) -> Result<String, ResolveErrorKind> {
    let mut roots = roots(tree, &genfile());
    roots.admit(Root {
        dir: PathBuf::from("/p/node_modules/dep"),
        origin: Origin::Package {
            name: "dep".to_owned(),
            version: None,
            linked: false,
        },
    });
    match resolve_any(tree, specifier, importer, &roots) {
        Ok(Resolved::Module(resolution)) => Ok(resolution.url.to_string()),
        Ok(Resolved::Builtin(builtin)) => Ok(builtin.url.to_owned()),
        Ok(Resolved::Embedded(module)) => panic!("{specifier} resolved to {module:?}"),
        Err(error) => Err(error.kind),
    }
}

/// The builtin `fs` and `cwd` rows' URLs.
fn builtin_url(specifier: &str) -> String {
    find_builtin(specifier).unwrap().url.to_owned()
}

#[test]
fn a_host_module_s_own_file_is_its_builtin_in_gro_s_checkout() {
    let tree = checkout(GRO_PACKAGE_JSON);
    let fs = builtin_url("@fuzdev/gro/fs.ts");
    for specifier in [
        "./fs.ts",
        "../lib/fs.ts",
        "/p/src/lib/fs.ts",
        "file:///p/src/lib/fs.ts",
        "./f%73.ts",
        "#lib/fs.ts",
    ] {
        assert_eq!(
            resolved_in(&tree, specifier, &genfile()),
            Ok(fs.clone()),
            "{specifier}"
        );
    }
    assert_eq!(
        resolved_in(&tree, "./cwd.ts", &genfile()),
        Ok(builtin_url("@fuzdev/gro/cwd.ts"))
    );
    // from a module elsewhere in the project too
    let entry = Url::parse("file:///p/main.ts").unwrap();
    assert_eq!(resolved_in(&tree, "./src/lib/fs.ts", &entry), Ok(fs));
}

/// A path is decided by its text: nothing is looked up or read for one,
/// and a `#` specifier reads only the `package.json` that maps it.
#[test]
fn a_checkout_s_host_module_reads_nothing_for_a_path() {
    let watched = LoggingTree::new(checkout(GRO_PACKAGE_JSON));
    let roots = roots(&watched.tree, &genfile());
    for specifier in ["./fs.ts", "/p/src/lib/fs.ts", "file:///p/src/lib/fs.ts"] {
        let resolved = resolve_any(&watched, specifier, &genfile(), &roots).unwrap();
        assert!(
            matches!(resolved, Resolved::Builtin(_)),
            "{specifier}: {resolved:?}"
        );
        assert_eq!(watched.paths(), Vec::<PathBuf>::new(), "{specifier}");
    }
    let resolved = resolve_any(&watched, "#lib/fs.ts", &genfile(), &roots).unwrap();
    assert!(matches!(resolved, Resolved::Builtin(_)), "{resolved:?}");
    assert!(
        watched.paths().iter().all(|path| !path.ends_with("fs.ts")),
        "{:?}",
        watched.paths()
    );
}

/// Every other path in the checkout resolves on disk: a library module, a
/// file under `internal/` or outside `src/lib` named as a host module's,
/// a host module's file with a query or a fragment, a module instance of
/// its own, and a host module's file written as a directory, which the disk
/// refuses as having no extension.
#[test]
fn a_checkout_s_other_paths_resolve_on_disk() {
    let tree = checkout(GRO_PACKAGE_JSON);
    for (specifier, url) in [
        ("./task.ts", "file:///p/src/lib/task.ts"),
        ("#lib/task.ts", "file:///p/src/lib/task.ts"),
        ("./internal/cwd.ts", "file:///p/src/lib/internal/cwd.ts"),
        ("#lib/internal/cwd.ts", "file:///p/src/lib/internal/cwd.ts"),
        ("../fs.ts", "file:///p/src/fs.ts"),
        ("../../fs.ts", "file:///p/fs.ts"),
        ("./fs.ts?x", "file:///p/src/lib/fs.ts?x"),
        ("./fs.ts#x", "file:///p/src/lib/fs.ts#x"),
        ("#lib/fs.ts?x", "file:///p/src/lib/fs.ts?x"),
    ] {
        assert_eq!(
            resolved_in(&tree, specifier, &genfile()),
            Ok(url.to_owned()),
            "{specifier}"
        );
    }
    // a directory's path names no file, a host module's or any other; a
    // trailing `\` is a URL's `/`
    for specifier in [
        "./fs.ts/",
        "./fs.ts\\",
        "/p/src/lib/fs.ts/",
        "file:///p/src/lib/fs.ts/",
    ] {
        let resolved = resolved_in(&tree, specifier, &genfile());
        assert!(
            matches!(resolved, Err(ResolveErrorKind::NoExtension { .. })),
            "{specifier}: {resolved:?}"
        );
    }
    // a `#` specifier reaches a directory's path only by a trailing `\`
    // (`#lib/fs.ts/` is refused as written), and the mapped URL, not its
    // path, decides
    let resolved = resolved_in(&tree, "#lib/fs.ts\\", &genfile());
    assert!(
        matches!(
            &resolved,
            Err(ResolveErrorKind::ImportTarget { error, .. })
                if matches!(**error, ResolveErrorKind::NoExtension { .. })
        ),
        "{resolved:?}"
    );
}

/// An unbuilt host module's file is refused as unbuilt, as from Gro's
/// library, never its Node file.
#[test]
fn a_checkout_s_unbuilt_host_module_is_refused_as_unbuilt() {
    let tree = checkout(GRO_PACKAGE_JSON);
    for specifier in ["./watch.ts", "#lib/watch.ts", "/p/src/lib/watch.ts"] {
        assert_eq!(
            resolved_in(&tree, specifier, &genfile()),
            Err(ResolveErrorKind::Reserved {
                reserved: Reserved::Unbuilt("@fuzdev/gro/watch"),
                node_gro: NodeGroFix::Checkout
            }),
            "{specifier}"
        );
    }
}

/// A project not named Gro's package gets its own files.
#[test]
fn another_project_s_host_module_file_is_its_own() {
    // a name is Gro's only as written, whole
    for package_json in [
        r##"{"name": "p", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
        r##"{"name": " @fuzdev/gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
        r##"{"name": "@fuzdev/gro ", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
        r##"{"name": "@other/gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
        r##"{"name": "@fuzdev/Gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
    ] {
        let tree = checkout(package_json);
        for specifier in ["./fs.ts", "/p/src/lib/fs.ts", "#lib/fs.ts"] {
            assert_eq!(
                resolved_in(&tree, specifier, &genfile()),
                Ok("file:///p/src/lib/fs.ts".to_owned()),
                "{package_json}: {specifier}"
            );
        }
    }
}

/// A package's module is never mapped in the checkout: its own `src/lib`
/// is its own, and the checkout's is outside its root.
#[test]
fn a_package_s_host_module_file_in_gro_s_checkout_is_never_its_builtin() {
    let tree = checkout(GRO_PACKAGE_JSON);
    let dep = Url::parse("file:///p/node_modules/dep/index.js").unwrap();
    for specifier in ["./src/lib/fs.ts", "#lib/fs.ts"] {
        assert_eq!(
            resolved_in(&tree, specifier, &dep),
            Ok("file:///p/node_modules/dep/src/lib/fs.ts".to_owned()),
            "{specifier}"
        );
    }
    assert!(matches!(
        resolved_in(&tree, "../../src/lib/fs.ts", &dep),
        Err(ResolveErrorKind::OutsideRoot { .. })
    ));
}

/// The entry's resolution records the `"name"` its project's `package.json`
/// was read for, which decides the rule, in Gro's checkout and any other.
#[test]
fn the_entry_records_its_project_s_name() {
    for package_json in [GRO_PACKAGE_JSON, r#"{"name": "p", "type": "module"}"#] {
        let tree = checkout(package_json);
        let (resolution, roots, _) =
            resolve_entry(&tree, Path::new("src/lib/n.gen.ts"), Path::new("/p")).unwrap();
        assert_eq!(roots.gro_checkout(), package_json == GRO_PACKAGE_JSON);
        let project = resolution
            .files_consulted
            .iter()
            .find(|file| file.path == Path::new("/p/package.json"))
            .unwrap();
        assert!(
            project.fields.contains(PackageField::Name),
            "{package_json}"
        );
    }
}

/// A Svelte module's fix names the checkout's Node gro in Gro's checkout,
/// imported or run as the entry, as a reserved specifier's does, and
/// an installed Gro's in any other project.
#[test]
fn a_svelte_module_s_fix_names_the_checkout_s_node_gro() {
    let svelte = |package_json| {
        let mut tree = checkout(package_json);
        tree.files.insert("/p/src/test/a.svelte.test.ts", "");
        tree
    };
    let other = r#"{"name": "p", "type": "module"}"#;
    for (package_json, node_gro) in [
        (GRO_PACKAGE_JSON, NodeGroFix::Checkout),
        (other, NodeGroFix::Installed),
    ] {
        let tree = svelte(package_json);
        assert_eq!(
            resolved_in(&tree, "../test/a.svelte.test.ts", &genfile()),
            Err(ResolveErrorKind::SvelteModule(node_gro.clone())),
            "{package_json}"
        );
        let entry = resolve_entry(
            &tree,
            Path::new("src/test/a.svelte.test.ts"),
            Path::new("/p"),
        )
        .unwrap_err();
        assert_eq!(
            entry.kind,
            ResolveErrorKind::SvelteModule(node_gro),
            "{package_json}"
        );
    }
    assert_eq!(
        ResolveErrorKind::SvelteModule(NodeGroFix::Checkout).to_string(),
        "a Svelte module (.svelte.ts, .svelte.js, or a name like .svelte.test.ts) needs the \
         Svelte compiler, which is not supported yet. Fix: run it unconfined on the Node gro from \
         the checkout's root (./dist/src/gro.js <args>, like ./dist/src/gro.js test for a .svelte.test.ts)"
    );
    assert_eq!(
        ResolveErrorKind::SvelteModule(NodeGroFix::Installed).to_string(),
        "a Svelte module (.svelte.ts, .svelte.js, or a name like .svelte.test.ts) needs the \
         Svelte compiler, which is not supported yet. Fix: run it unconfined on the Node gro \
         (node_modules/.bin/gro <args> at the root of a project that installs @fuzdev/gro, like \
         node_modules/.bin/gro test for a .svelte.test.ts)"
    );
    // a listed task's run names its entry, with no command to leave it by
    assert_eq!(
        ResolveErrorKind::SvelteModule(NodeGroFix::Unlist(Arc::new("src/a.task.ts".to_owned())))
            .to_string(),
        "a Svelte module (.svelte.ts, .svelte.js, or a name like .svelte.test.ts) needs the \
         Svelte compiler, which is not supported yet. Fix: run it unconfined on the Node gro, by \
         dropping src/a.task.ts from gro.policy.json's tasks, so gro task falls back to it"
    );
}
