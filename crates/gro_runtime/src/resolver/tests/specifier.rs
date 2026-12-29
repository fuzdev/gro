use std::path::{Path, PathBuf};

use url::Url;

use super::{from_entry, importer, kind, ok, resolve, roots, tree};
use crate::resolver::{
    BuiltinImporter, ConsultedFile, ModuleFormat, NodeGroFix, Origin, PackageField, PackageFields,
    ResolveErrorKind, Root, Roots, UrlFault, module_format, resolve_entry,
};
use crate::{BINARY_NAME, ON_NODE_GRO};

#[test]
fn relative() {
    assert_eq!(ok("./a.js"), "file:///p/a.js");
    assert_eq!(ok("./b.mjs"), "file:///p/b.mjs");
    assert_eq!(ok("./lib/c.js"), "file:///p/lib/c.js");
    assert_eq!(ok("./lib/../a.js"), "file:///p/a.js");
}

/// `..` resolves inside the project root, and past it is refused.
#[test]
fn parent() {
    let importer = Url::parse("file:///p/lib/c.js").unwrap();
    let resolution = from_entry(&tree(), "../a.js", &importer).unwrap();
    assert_eq!(resolution.url.as_str(), "file:///p/a.js");
    // `..` past the filesystem's root stays at it, as URL parsing does, outside `/p`
    assert_eq!(
        from_entry(&tree(), "../../../abs.js", &importer)
            .unwrap_err()
            .kind,
        ResolveErrorKind::OutsideRoot {
            path: PathBuf::from("/abs.js"),
            root: PathBuf::from("/p"),
            package: None,
        }
    );
}

/// An absolute specifier resolves inside the project root, and outside
/// it is refused.
#[test]
fn absolute() {
    assert_eq!(ok("/p/a.js"), "file:///p/a.js");
    assert_eq!(ok("file:///p/a.js"), "file:///p/a.js");
    let outside = ResolveErrorKind::OutsideRoot {
        path: PathBuf::from("/abs.js"),
        root: PathBuf::from("/p"),
        package: None,
    };
    assert_eq!(kind("/abs.js"), outside);
    assert_eq!(kind("file:///abs.js"), outside);
}

#[test]
fn record() {
    let resolution = from_entry(&tree(), "./a.js", &importer()).unwrap();
    assert_eq!(resolution.root.origin, Origin::Project);
    assert_eq!(resolution.root.dir, Path::new("/p"));
    // a `.js` file's scope, read for its `"type"`
    assert_eq!(
        resolution.files_consulted,
        [ConsultedFile {
            path: PathBuf::from("/p/package.json"),
            fields: PackageFields::of([PackageField::Type]),
        }]
    );
    let resolution = from_entry(&tree(), "./typed.ts", &importer()).unwrap();
    assert!(resolution.files_consulted.is_empty());
    // a relative specifier resolves inside the importer's root, with its origin
    let origin = Origin::Package {
        name: "x".to_owned(),
        version: None,
        linked: true,
    };
    let mut roots = Roots::new(PathBuf::from("/"));
    roots.admit(Root {
        dir: PathBuf::from("/p"),
        origin: origin.clone(),
    });
    let resolution = resolve(&tree(), "./a.js", &importer(), &roots).unwrap();
    assert_eq!(resolution.root.origin, origin);
    assert_eq!(resolution.root.dir, Path::new("/p"));
}

#[test]
fn query_and_fragment_are_kept() {
    assert_eq!(ok("./a.js?v=1"), "file:///p/a.js?v=1");
    assert_eq!(ok("./a.js#x"), "file:///p/a.js#x");
    assert_eq!(ok("./a.js?v=1#x"), "file:///p/a.js?v=1#x");
}

/// A symlink resolves to its real path, which must be inside the root.
#[test]
fn symlinks_resolve_to_the_real_path() {
    assert_eq!(ok("./link.js"), "file:///p/real/linked.js");
    assert_eq!(ok("./link.js?q"), "file:///p/real/linked.js?q");
    assert_eq!(
        kind("./link_out.js"),
        ResolveErrorKind::OutsideRoot {
            path: PathBuf::from("/real/linked.js"),
            root: PathBuf::from("/p"),
            package: None,
        }
    );
}

#[test]
fn missing_extension_is_refused() {
    assert_eq!(
        kind("./a"),
        ResolveErrorKind::NoExtension {
            suggestion: Some("./a.js".to_owned())
        }
    );
    // the suggestion prefers `.ts` and keeps the query
    assert_eq!(
        kind("./schema?x"),
        ResolveErrorKind::NoExtension {
            suggestion: Some("./schema.ts?x".to_owned())
        }
    );
    assert_eq!(
        kind("./only_mts"),
        ResolveErrorKind::NoExtension {
            suggestion: Some("./only_mts.mts".to_owned())
        }
    );
    assert_eq!(
        kind("./nothing"),
        ResolveErrorKind::NoExtension { suggestion: None }
    );
    // a directory never resolves to an index
    for specifier in ["./lib", "./lib/", "./dir.js/", ".", ".."] {
        assert_eq!(
            kind(specifier),
            ResolveErrorKind::NoExtension { suggestion: None },
            "{specifier}"
        );
    }
}

#[test]
fn missing_file() {
    assert_eq!(
        kind("./missing.js"),
        ResolveErrorKind::NotFound { ts_sibling: None }
    );
    assert_eq!(
        kind("./only_ts.js"),
        ResolveErrorKind::NotFound {
            ts_sibling: Some("./only_ts.ts".to_owned())
        }
    );
    assert_eq!(
        kind("./only_mts.mjs?x"),
        ResolveErrorKind::NotFound {
            ts_sibling: Some("./only_mts.mts?x".to_owned())
        }
    );
    // only the module extension's own TypeScript twin is hinted
    assert_eq!(
        kind("./only_mts.js"),
        ResolveErrorKind::NotFound { ts_sibling: None }
    );
    assert_eq!(kind("./dir.js"), ResolveErrorKind::NotAFile);
}

#[test]
fn encoded_separators_and_nul_are_refused() {
    for specifier in [
        "./..%2Fa.js",
        "./lib%2fc.js",
        "./lib%5Cc.js",
        "file:///p/lib%2Fc.js",
    ] {
        assert!(
            matches!(
                kind(specifier),
                ResolveErrorKind::InvalidUrl(UrlFault::EncodedSeparator(_))
            ),
            "{specifier}"
        );
    }
    assert_eq!(
        kind("./%00.js"),
        ResolveErrorKind::InvalidUrl(UrlFault::EncodedNul("/p/%00.js".to_owned()))
    );
    // the query isn't part of the path
    assert_eq!(ok("./a.js?%2F"), "file:///p/a.js?%2F");
}

#[test]
fn extensions() {
    assert_eq!(ok("./typed.ts"), "file:///p/typed.ts");
    assert_eq!(ok("./typed.mts"), "file:///p/typed.mts");
    assert_eq!(kind("./common.cts"), ResolveErrorKind::CommonJs);
    assert_eq!(kind("./view.tsx"), ResolveErrorKind::Jsx);
    for specifier in ["./types.d.ts", "./types.d.mts", "./types.d.cts"] {
        assert_eq!(
            kind(specifier),
            ResolveErrorKind::Declaration,
            "{specifier}"
        );
    }
    for specifier in [
        "./state.svelte.ts",
        "./state.svelte.js",
        "./state.svelte.test.ts",
    ] {
        assert_eq!(
            kind(specifier),
            ResolveErrorKind::SvelteModule(NodeGroFix::Installed),
            "{specifier}"
        );
    }
    // exactly `.json`, by case and whole extension, and no `"type"` read for it
    assert_eq!(ok("./data.json"), "file:///p/data.json");
    assert!(
        from_entry(&tree(), "./data.json", &importer())
            .unwrap()
            .files_consulted
            .is_empty()
    );
    assert_eq!(
        kind("./upper.JSON"),
        ResolveErrorKind::UnsupportedExtension("JSON".to_owned())
    );
    assert_eq!(
        kind("./data.jsonc"),
        ResolveErrorKind::UnsupportedExtension("jsonc".to_owned())
    );
    assert_eq!(
        kind("./a.geojson"),
        ResolveErrorKind::UnsupportedExtension("geojson".to_owned())
    );
    // the real file's name decides, not the specifier's
    assert_eq!(ok("./link_to_ts.js"), "file:///p/typed.ts");
}

#[test]
fn formats() {
    let format = |name: &str| module_format(Path::new(name), NodeGroFix::Installed);
    assert_eq!(format("/p/a.js"), Ok(ModuleFormat::JavaScript));
    assert_eq!(format("/p/a.mjs"), Ok(ModuleFormat::JavaScript));
    assert_eq!(format("/p/a.ts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.mts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.json"), Ok(ModuleFormat::Json));
    assert_eq!(format("/p/a.d.json"), Ok(ModuleFormat::Json));
    // only the compound suffix is a declaration or a Svelte module
    assert_eq!(format("/p/d.ts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/svelte.ts"), Ok(ModuleFormat::TypeScript));
    // vite-plugin-svelte's default rule: `.svelte.`, any segments, then `js` or `ts`
    for name in [
        "/p/a.svelte.test.ts",
        "/p/a.svelte.test.js",
        "/p/a.svelte.x.y.ts",
        "/p/.svelte.ts",
        "/p/a.svelte.svelte.ts",
    ] {
        assert_eq!(
            format(name),
            Err(ResolveErrorKind::SvelteModule(NodeGroFix::Installed)),
            "{name}"
        );
    }
    // outside it, so plain TypeScript
    assert_eq!(format("/p/a.svelte.mts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.svelte.test.mts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.svelte..ts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.svelte_x.ts"), Ok(ModuleFormat::TypeScript));
    assert_eq!(format("/p/a.d.ts"), Err(ResolveErrorKind::Declaration));
    assert_eq!(
        format("/p/a.svelte.js"),
        Err(ResolveErrorKind::SvelteModule(NodeGroFix::Installed))
    );
    assert_eq!(
        format("/p/a.svelte"),
        Err(ResolveErrorKind::UnsupportedExtension("svelte".to_owned()))
    );
}

#[test]
fn schemes() {
    assert_eq!(
        kind("node:fs"),
        ResolveErrorKind::NodeBuiltin {
            name: "fs".to_owned(),
            bare: false,
            importer: Box::new(BuiltinImporter::Project {
                node_gro: NodeGroFix::Installed,
            }),
        }
    );
    for specifier in ["npm:svelte", "jsr:@std/toml@^1"] {
        assert_eq!(kind(specifier), ResolveErrorKind::Registry, "{specifier}");
    }
    for specifier in [
        "http://example.com/a.js",
        "https://example.com/a.js",
        "data:text/javascript,export default 1",
    ] {
        assert_eq!(kind(specifier), ResolveErrorKind::Remote, "{specifier}");
    }
    assert_eq!(
        kind("ext:deno_web/00_url.js"),
        ResolveErrorKind::UnsupportedScheme("ext".to_owned())
    );
    assert_eq!(
        kind("blob:abc"),
        ResolveErrorKind::UnsupportedScheme("blob".to_owned())
    );
}

/// A bare specifier that is exactly a name Node resolves as a built-in is
/// refused as one, ahead of any package lookup; one only `node:` names, an
/// internal starting with `_`, and a subpath that names no built-in are
/// looked up as packages, as Node does.
#[test]
fn bare_node_builtin_names() {
    let builtin = |name: &str| ResolveErrorKind::NodeBuiltin {
        name: name.to_owned(),
        bare: true,
        importer: Box::new(BuiltinImporter::Project {
            node_gro: NodeGroFix::Installed,
        }),
    };
    for name in crate::resolver::node_builtin::NODE_BUILTINS {
        assert_eq!(kind(name), builtin(name), "{name}");
    }
    for specifier in [
        "test",
        "sqlite",
        "_http_agent",
        "punycode/",
        "fs/x",
        "events/",
        "Fs",
    ] {
        assert!(
            !matches!(kind(specifier), ResolveErrorKind::NodeBuiltin { .. }),
            "{specifier}"
        );
    }
}

/// The names are sorted, distinct, and bare, so the search finds each.
#[test]
fn node_builtins_are_sorted_and_bare() {
    let names = crate::resolver::node_builtin::NODE_BUILTINS;
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        names
            .iter()
            .all(|name| !name.starts_with("node:") && !name.starts_with('_'))
    );
}

/// `#` alone and a `#` specifier ending in `/` map to nothing, as in Node,
/// refused before anything is read; `#/x` is a specifier like any other.
#[test]
fn invalid_import_specifiers_and_empty() {
    for specifier in ["#", "#lib/", "#/"] {
        assert_eq!(
            kind(specifier),
            ResolveErrorKind::InvalidImportSpecifier,
            "{specifier}"
        );
    }
    assert!(matches!(
        kind("#/x"),
        ResolveErrorKind::ImportNotDefined { .. }
    ));
    assert_eq!(kind(""), ResolveErrorKind::Empty);
}

#[test]
fn entry() {
    let cwd = Path::new("/p");
    let entry = |path| resolve_entry(&tree(), Path::new(path), cwd).map(|(entry, ..)| entry);
    assert_eq!(entry("main.js").unwrap().url.as_str(), "file:///p/main.js");
    assert_eq!(
        entry("lib/c.js").unwrap().url.as_str(),
        "file:///p/lib/c.js"
    );
    assert_eq!(entry("../abs.js").unwrap().url.as_str(), "file:///abs.js");
    assert_eq!(
        entry("./lib/../a.js").unwrap().url.as_str(),
        "file:///p/a.js"
    );
    assert_eq!(entry("/abs.js").unwrap().url.as_str(), "file:///abs.js");
    assert_eq!(
        entry("typed.ts").unwrap().url.as_str(),
        "file:///p/typed.ts"
    );
    assert_eq!(entry("main.js").unwrap().root.origin, Origin::Project);
    // the entry defines the root, its project root, so outside a project is no refusal
    assert_eq!(entry("main.js").unwrap().root.dir, Path::new("/p"));
    assert_eq!(entry("../abs.js").unwrap().root.dir, Path::new("/"));
    assert_eq!(entry("view.tsx").unwrap_err().kind, ResolveErrorKind::Jsx);
    let error = entry("missing.js").unwrap_err();
    assert_eq!(error.kind, ResolveErrorKind::NotFound { ts_sibling: None });
    assert_eq!(
        error.to_string(),
        "cannot resolve 'missing.js' from /p: no such file"
    );
    // a path, not a URL: `?`, `#`, and `%` are file name characters
    assert_eq!(
        entry("a.js?x").unwrap_err().kind,
        ResolveErrorKind::NotFound { ts_sibling: None }
    );
    assert_eq!(
        entry("lib%2Fc.js").unwrap_err().kind,
        ResolveErrorKind::NotFound { ts_sibling: None }
    );
    // a trailing `/`, as an import's URL keeps it, or a last `.` or `..`, which
    // leaves one, names a directory, never the file normalizing would reach
    for path in [
        "a.js/",
        "/p/a.js/",
        "a.js/.",
        "lib/c.js/x/..",
        "a.js//",
        ".",
        "",
    ] {
        assert_eq!(
            entry(path).unwrap_err().kind,
            ResolveErrorKind::NoExtension { suggestion: None },
            "{path:?}"
        );
    }
    assert_eq!(
        kind("./a.js/"),
        ResolveErrorKind::NoExtension { suggestion: None }
    );
}

#[test]
fn messages() {
    let message = |specifier| {
        from_entry(&tree(), specifier, &importer())
            .unwrap_err()
            .to_string()
    };
    let node = "a node: specifier names a Node built-in, and there is no Node compat";
    // the package a bare name would be, `fs` for `fs/promises`
    let bare = |name: &str| {
        let package = name.split('/').next().unwrap();
        format!(
            "it names the Node built-in 'node:{name}', which Node resolves ahead of any package \
             named '{package}', and there is no Node compat"
        )
    };
    let fs = ". Fix: import '@fuzdev/gro/fs.ts', Gro's host module for it, or run this unconfined \
              on the Node gro (node_modules/.bin/gro <args> at the root of a project that installs \
              @fuzdev/gro)";
    for (specifier, head, fix) in [
        ("node:fs", node.to_owned(), fs.to_owned()),
        ("node:fs/promises", node.to_owned(), fs.to_owned()),
        ("fs", bare("fs"), fs.to_owned()),
        ("fs/promises", bare("fs/promises"), fs.to_owned()),
        (
            "node:child_process",
            node.to_owned(),
            ". Fix: import '@fuzdev/gro/spawn.ts', Gro's host module for it, or run this \
             unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a project \
             that installs @fuzdev/gro)"
                .to_owned(),
        ),
        (
            "process",
            bare("process"),
            format!(
                ". Fix: import what you use from Gro's process modules, of which {BINARY_NAME} has \
                 '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts', '@fuzdev/gro/exit.ts', \
                 '@fuzdev/gro/stdout.ts', '@fuzdev/gro/stderr.ts', '@fuzdev/gro/cwd.ts', \
                 '@fuzdev/gro/pid.ts', and '@fuzdev/gro/runtime_version.ts', or run this \
                 unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a project \
                 that installs @fuzdev/gro)"
            ),
        ),
        (
            "node:https",
            node.to_owned(),
            format!(
                ". Gro's host module for it, '@fuzdev/gro/net.ts', isn't on {BINARY_NAME} yet. \
                 Fix: run this unconfined on the Node gro (node_modules/.bin/gro <args> at the \
                 root of a project that installs @fuzdev/gro)"
            ),
        ),
        (
            "path",
            bare("path"),
            ", and Gro has no host module for it. Fix: use code that doesn't need it, or run \
             this unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a \
             project that installs @fuzdev/gro)"
                .to_owned(),
        ),
        (
            "node:test",
            node.to_owned(),
            ", and Gro has no host module for it. Fix: use code that doesn't need it, or run \
             this unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a \
             project that installs @fuzdev/gro)"
                .to_owned(),
        ),
    ] {
        assert_eq!(
            message(specifier),
            format!("cannot resolve '{specifier}' from file:///p/main.js: {head}{fix}"),
        );
    }
    // in the run of a task the policy file lists, the fix drops its entry,
    // which the resolution carries from the roots
    let listed = roots(&tree(), &importer())
        .with_listed_task(Some(std::sync::Arc::new("src/n.task.ts".to_owned())));
    assert_eq!(
        resolve(&tree(), "node:https", &importer(), &listed)
            .unwrap_err()
            .kind,
        ResolveErrorKind::NodeBuiltin {
            name: "https".to_owned(),
            bare: false,
            importer: Box::new(BuiltinImporter::Project {
                node_gro: NodeGroFix::Unlist(std::sync::Arc::new("src/n.task.ts".to_owned())),
            }),
        }
    );
    assert_eq!(
        ResolveErrorKind::NodeBuiltin {
            name: "https".to_owned(),
            bare: false,
            importer: Box::new(BuiltinImporter::Project {
                node_gro: NodeGroFix::Unlist(std::sync::Arc::new("src/n.task.ts".to_owned())),
            }),
        }
        .to_string(),
        format!(
            "{node}. Gro's host module for it, '@fuzdev/gro/net.ts', isn't on {BINARY_NAME} yet. \
             Fix: run this unconfined on the Node gro, by dropping src/n.task.ts from \
             gro.policy.json's tasks, so gro task falls back to it"
        )
    );
    assert!(message("https://example.com/a.js").contains("only files on disk load"));
    assert!(!message("https://example.com/a.js").contains("node_modules"));
    assert!(message("jsr:@std/toml").contains("@jsr/<scope>__<name>"));
    assert_eq!(
        message(""),
        "cannot resolve '' from file:///p/main.js: the specifier is empty"
    );
    assert!(message("./dir.js").contains("not a regular file"));
    assert_eq!(
        message("./only_ts.js"),
        "cannot resolve './only_ts.js' from file:///p/main.js: no such file, but \
         './only_ts.ts' exists; write the real extension"
    );
    // a percent-encoded dot is no dot of the specifier's to replace: the
    // suggestion names the file
    assert_eq!(
        message("./only_ts%2Ejs?q"),
        "cannot resolve './only_ts%2Ejs?q' from file:///p/main.js: no such file, but \
         '/p/only_ts.ts' exists; write the real extension"
    );
    assert_eq!(
        message("./only_ts.j%73"),
        "cannot resolve './only_ts.j%73' from file:///p/main.js: no such file, but \
         '/p/only_ts.ts' exists; write the real extension"
    );
    assert_eq!(
        message("./only_ts.js?q#h"),
        "cannot resolve './only_ts.js?q#h' from file:///p/main.js: no such file, but \
         './only_ts.ts?q#h' exists; write the real extension"
    );
    assert_eq!(
        message("./common.cts"),
        "cannot resolve './common.cts' from file:///p/main.js: a .cts file is CommonJS, and \
         only ES modules load. Fix: rename it to .ts or .mts and use import and export"
    );
    assert!(message("./view.tsx").contains("JSX is not supported"));
    assert!(message("./types.d.ts").contains("a declaration file holds only types"));
    // the fix is `ON_NODE_GRO`'s, an example inside its parentheses
    let on_node_gro = ON_NODE_GRO.strip_suffix(')').unwrap();
    assert!(message("./state.svelte.ts").ends_with(&format!(
        "needs the Svelte compiler, which is not supported yet. Fix: run it {on_node_gro}, like \
         node_modules/.bin/gro test for a .svelte.test.ts)"
    )));
    assert!(message("./data.jsonc").ends_with(
        ".js, .mjs, .ts, and .mts modules load, and .json modules imported with {type: 'json'}"
    ));
    assert_eq!(
        message("./..%2Fa.js"),
        "cannot resolve './..%2Fa.js' from file:///p/main.js: not a valid file URL: the path \
         /p/..%2Fa.js has an encoded '/' or '\\' (%2F or %5C), which never names a separator"
    );
}

/// A message names its importer percent-decoded, as a frame prints its
/// module: a space, a `#`, a `%`, and a non-ASCII name read as they do on
/// disk, while the specifier is as written.
#[test]
fn a_message_names_its_importer_decoded() {
    let mut tree = tree();
    tree.files.insert("/p/sp ace#h%25/\u{fc}/main.js", "");
    let importer = Url::from_file_path("/p/sp ace#h%25/\u{fc}/main.js").unwrap();
    assert_eq!(
        importer.as_str(),
        "file:///p/sp%20ace%23h%2525/%C3%BC/main.js"
    );
    assert_eq!(
        from_entry(&tree, "./a%20b.js", &importer)
            .unwrap_err()
            .to_string(),
        "cannot resolve './a%20b.js' from file:///p/sp ace#h%25/\u{fc}/main.js: no such file"
    );
}

/// A Node built-in's fix is for who imports it: Gro's own source, in a
/// project whose `package.json` names Gro's package, found by the entry's
/// walk or said by the roots, is written for Node; a package's module is
/// the package's to change; the project's own gets Gro's host module.
#[test]
fn a_node_builtin_s_fix_is_for_its_importer() {
    let node = "a node: specifier names a Node built-in, and there is no Node compat";
    let gro_source = ". Gro's own source is written for Node. Fix: run this unconfined on the Node \
                      gro from the checkout's root (./dist/gro.js <args>)";
    let mut gro = tree();
    gro.files.insert(
        "/p/package.json",
        r#"{"name": "@fuzdev/gro", "type": "module"}"#,
    );
    for specifier in ["node:fs", "node:util", "node:https", "node:process"] {
        let error = from_entry(&gro, specifier, &importer()).unwrap_err();
        assert!(
            matches!(
                &error.kind,
                ResolveErrorKind::NodeBuiltin { importer, .. } if matches!(&**importer, BuiltinImporter::GroSource)
            ),
            "{specifier}: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("cannot resolve '{specifier}' from file:///p/main.js: {node}{gro_source}"),
        );
    }
    assert_eq!(
        from_entry(&gro, "fs", &importer()).unwrap_err().to_string(),
        format!(
            "cannot resolve 'fs' from file:///p/main.js: it names the Node built-in 'node:fs', \
             which Node resolves ahead of any package named 'fs', and there is no Node \
             compat{gro_source}"
        ),
    );
    // the roots say so for an entry no walk found, as a command's generated one
    let roots = Roots::new(PathBuf::from("/p")).with_gro_checkout(true);
    assert_eq!(
        resolve(&tree(), "node:fs", &importer(), &roots)
            .unwrap_err()
            .to_string(),
        format!("cannot resolve 'node:fs' from file:///p/main.js: {node}{gro_source}"),
    );
    // a package's module, linked or installed, by the name it was imported by
    for linked in [false, true] {
        let mut roots = Roots::new(PathBuf::from("/"));
        roots.admit(Root {
            dir: PathBuf::from("/p"),
            origin: Origin::Package {
                name: "@scope/uses_fs".to_owned(),
                version: None,
                linked,
            },
        });
        let error = resolve(&tree(), "node:fs", &importer(), &roots).unwrap_err();
        assert_eq!(
            error.kind,
            ResolveErrorKind::NodeBuiltin {
                name: "fs".to_owned(),
                bare: false,
                importer: Box::new(BuiltinImporter::Package {
                    name: "@scope/uses_fs".to_owned(),
                    node_gro: NodeGroFix::Installed,
                }),
            }
        );
        assert_eq!(
            error.to_string(),
            format!(
                "cannot resolve 'node:fs' from file:///p/main.js: {node}. Fix: use a version of \
                 '@scope/uses_fs' that doesn't import it, or run this unconfined on the Node gro \
                 (node_modules/.bin/gro <args> at the root of a project that installs @fuzdev/gro)"
            ),
        );
    }
    // the project's own, its name another package's
    assert!(matches!(
        kind("node:fs"),
        ResolveErrorKind::NodeBuiltin { importer, .. }
            if matches!(*importer, BuiltinImporter::Project { node_gro: NodeGroFix::Installed })
    ));
}

/// In Gro's own checkout, which installs no Gro, a package's module still
/// gets the package's fix, whose Node gro is the checkout's.
#[test]
fn a_package_s_node_builtin_in_gro_s_checkout_is_the_package_s() {
    let mut roots = Roots::new(PathBuf::from("/")).with_gro_checkout(true);
    roots.admit(Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Package {
            name: "uses_fs".to_owned(),
            version: None,
            linked: false,
        },
    });
    for (specifier, refusal) in [
        (
            "node:fs",
            "a node: specifier names a Node built-in, and there is no Node compat",
        ),
        (
            "fs",
            "it names the Node built-in 'node:fs', which Node resolves ahead of any package \
             named 'fs', and there is no Node compat",
        ),
    ] {
        let error = resolve(&tree(), specifier, &importer(), &roots).unwrap_err();
        assert!(
            matches!(
                &error.kind,
                ResolveErrorKind::NodeBuiltin { importer, .. } if matches!(&**importer, BuiltinImporter::Package {
                        name,
                        node_gro: NodeGroFix::Checkout,
                    } if name == "uses_fs")
            ),
            "{specifier}: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "cannot resolve '{specifier}' from file:///p/main.js: {refusal}. Fix: use a \
                 version of 'uses_fs' that doesn't import it, or run this unconfined on the Node \
                 gro from the checkout's root (./dist/gro.js <args>)"
            ),
        );
    }
}

/// In an eval's graph, which imports no builtin module and which no Node
/// gro evaluates, a Node built-in's fix offers neither: the project's module,
/// Gro's checkout's included, is told to do without the built-in, whatever
/// its counterpart, and a package's only to use another version.
#[test]
fn an_eval_s_node_builtin_fix_names_no_host_module_or_node_gro() {
    let project_fix = |name: &str| {
        format!(
            ". Fix: an eval's module imports neither a Node built-in nor a host module, so \
             compute the value without 'node:{name}'"
        )
    };
    let node = "a node: specifier names a Node built-in, and there is no Node compat";
    for gro_checkout in [false, true] {
        let roots = Roots::new(PathBuf::from("/p"))
            .with_gro_checkout(gro_checkout)
            .for_eval();
        for (specifier, name, refusal) in [
            ("node:fs", "fs", node),
            ("node:child_process", "child_process", node),
            ("node:net", "net", node),
            ("node:process", "process", node),
            ("node:util", "util", node),
            (
                "fs",
                "fs",
                "it names the Node built-in 'node:fs', which Node resolves ahead of any package \
                 named 'fs', and there is no Node compat",
            ),
            (
                "node:nonexistent",
                "nonexistent",
                "it names no Node built-in that gro knows of",
            ),
        ] {
            let error = resolve(&tree(), specifier, &importer(), &roots).unwrap_err();
            assert!(
                matches!(
                    &error.kind,
                    ResolveErrorKind::NodeBuiltin { importer, .. } if matches!(&**importer, BuiltinImporter::EvalProject)
                ),
                "{specifier}: {error:?}"
            );
            assert_eq!(
                error.to_string(),
                format!(
                    "cannot resolve '{specifier}' from file:///p/main.js: {refusal}{}",
                    project_fix(name)
                ),
            );
        }
    }
    let mut roots = Roots::new(PathBuf::from("/")).for_eval();
    roots.admit(Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Package {
            name: "uses_fs".to_owned(),
            version: None,
            linked: false,
        },
    });
    for (specifier, refusal) in [
        ("node:fs", node),
        (
            "fs",
            "it names the Node built-in 'node:fs', which Node resolves ahead of any package \
             named 'fs', and there is no Node compat",
        ),
        (
            "node:nonexistent",
            "it names no Node built-in that gro knows of",
        ),
    ] {
        let error = resolve(&tree(), specifier, &importer(), &roots).unwrap_err();
        assert!(
            matches!(
                &error.kind,
                ResolveErrorKind::NodeBuiltin { importer, .. } if matches!(&**importer, BuiltinImporter::EvalPackage { name } if name == "uses_fs")
            ),
            "{specifier}: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "cannot resolve '{specifier}' from file:///p/main.js: {refusal}. Fix: use a \
                 version of 'uses_fs' that doesn't import it"
            ),
        );
    }
}

/// The names only `node:` names and the internals are sorted, distinct, and
/// none a bare built-in's, so the search finds each.
#[test]
fn node_only_builtins_are_sorted_and_apart() {
    use crate::resolver::node_builtin::{NODE_INTERNAL_BUILTINS, NODE_ONLY_BUILTINS};
    for names in [NODE_ONLY_BUILTINS, NODE_INTERNAL_BUILTINS] {
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(names.iter().all(|name| !name.starts_with("node:")
            && !crate::resolver::node_builtin::is_node_builtin(name)));
    }
    assert!(
        NODE_INTERNAL_BUILTINS
            .iter()
            .all(|name| name.starts_with('_'))
    );
    assert!(!NODE_ONLY_BUILTINS.iter().any(|name| name.starts_with('_')));
}

/// A `node:` specifier naming no built-in gro knows of is refused saying
/// so, never that it names one, with a fix for its importer, and says
/// nothing of a Node built-in to an embedder; one only `node:` names is a
/// built-in like any other.
#[test]
fn a_node_name_gro_doesn_t_know_says_so() {
    let message = |specifier, roots: &Roots| {
        resolve(&tree(), specifier, &importer(), roots)
            .unwrap_err()
            .to_string()
    };
    let project = Roots::new(PathBuf::from("/p"));
    for specifier in ["node:nonexistent", "node:FS", "node:fs/x", "node:"] {
        let error = from_entry(&tree(), specifier, &importer()).unwrap_err();
        assert!(!error.kind.names_node_builtin(), "{specifier}");
        assert_eq!(
            message(specifier, &project),
            format!(
                "cannot resolve '{specifier}' from file:///p/main.js: it names no Node built-in \
                 that gro knows of. Fix: correct the name, or for a newer Node's built-in, run \
                 this {ON_NODE_GRO}"
            ),
        );
    }
    assert_eq!(
        message(
            "node:nonexistent",
            &Roots::new(PathBuf::from("/p")).with_gro_checkout(true)
        ),
        "cannot resolve 'node:nonexistent' from file:///p/main.js: it names no Node built-in \
         that gro knows of. Fix: correct the name, or for a newer Node's built-in, run this \
         unconfined on the Node gro from the checkout's root (./dist/gro.js <args>)",
    );
    let mut package = Roots::new(PathBuf::from("/"));
    package.admit(Root {
        dir: PathBuf::from("/p"),
        origin: Origin::Package {
            name: "uses_it".to_owned(),
            version: None,
            linked: false,
        },
    });
    assert_eq!(
        message("node:nonexistent", &package),
        format!(
            "cannot resolve 'node:nonexistent' from file:///p/main.js: it names no Node built-in \
             that gro knows of. Fix: use a version of 'uses_it' that doesn't import it, or for a \
             newer Node's built-in, run this {ON_NODE_GRO}"
        ),
    );
    for specifier in [
        "node:test",
        "node:test/reporters",
        "node:sqlite",
        "node:fs/promises",
        "node:_http_agent",
        "node:_stream_wrap",
    ] {
        let error = from_entry(&tree(), specifier, &importer()).unwrap_err();
        assert!(error.kind.names_node_builtin(), "{specifier}");
        assert!(
            error
                .to_string()
                .contains(": a node: specifier names a Node built-in, and there is no Node compat"),
            "{error}"
        );
    }
    assert!(kind("fs").names_node_builtin());
    // an internal's refusal and fix, as for any built-in Gro has no module for
    assert_eq!(
        message("node:_http_agent", &project),
        format!(
            "cannot resolve 'node:_http_agent' from file:///p/main.js: a node: specifier names a \
             Node built-in, and there is no Node compat, and Gro has no host module for it. Fix: \
             use code that doesn't need it, or run this {ON_NODE_GRO}"
        ),
    );
}
