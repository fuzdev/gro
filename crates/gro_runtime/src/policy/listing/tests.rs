//! The census of a project's `node_modules` and its listing against the
//! policy file's packages.

use std::os::unix::fs::symlink;
use std::path::Path;

use super::*;
use crate::host::net::hosts::HostList;
use crate::policy::parse::parse_policy;
use crate::policy::{AcceptedGrants, PackageFsGrant, PackageNetGrant, accepted_packages};
use crate::resolver::{Capability, DiskTree};
use crate::test_support::{TestDir, require_modes_bind};
use crate::{ArgsGrant, StdoutGrant};

/// Writes each of `files` at its path beneath `dir`, its directories made.
fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A project at `dir` with `files` beside its `package.json`.
fn project(dir: &TestDir, files: &[(&str, &str)]) -> PathBuf {
    let root = dir.path().join("p");
    write(&root, &[("package.json", r#"{"name": "p"}"#)]);
    write(&root, files);
    root
}

/// The kinds of grant in `capabilities`, in order.
fn kinds(capabilities: Capabilities) -> Vec<String> {
    capabilities.iter().map(|c| c.to_string()).collect()
}

/// Each copy the census of `root` holds: its name, its root relative to
/// `root` where it's beneath it, what it names, and whether it computes one.
fn copies(root: &Path) -> Vec<(String, String, Vec<String>, bool)> {
    census(root)
        .unwrap()
        .unwrap()
        .copies
        .into_iter()
        .map(|copy| {
            let at = copy.root.strip_prefix(root).unwrap_or(&copy.root);
            (
                copy.name,
                at.display().to_string(),
                kinds(copy.named),
                copy.computed,
            )
        })
        .collect()
}

/// A file names a host module by each import the pre-pass follows, a
/// static import, a re-export, a literal `import()`, and an `import {type}`
/// among them, and by nothing else: no `import type` or `export type`, no
/// `.js` spelling, no row that needs no grant, no string or comment.
#[test]
fn a_file_names_what_its_loading_imports_name() {
    let dir = TestDir::on_disk("listing_imports");
    let cases: &[(&str, &[&str], bool)] = &[
        (
            "import {args} from '@fuzdev/gro/args.ts';",
            &["args"],
            false,
        ),
        (
            "export {exit} from '@fuzdev/gro/exit.ts';",
            &["exit"],
            false,
        ),
        ("export * from '@fuzdev/gro/stdout.ts';", &["stdout"], false),
        ("await import('@fuzdev/gro/stderr.ts');", &["stderr"], false),
        ("await import(`@fuzdev/gro/env.ts`);", &["env"], false),
        ("import '@fuzdev/gro/fs.ts';", &["fs"], false),
        (
            "import {type spawn} from '@fuzdev/gro/spawn.ts';",
            &["spawn"],
            false,
        ),
        ("import type {fs} from '@fuzdev/gro/fs.ts';", &[], false),
        ("export type {fs} from '@fuzdev/gro/fs.ts';", &[], false),
        ("import {fs} from '@fuzdev/gro/fs.js';", &[], false),
        ("import {pid} from '@fuzdev/gro/pid.ts';", &[], false),
        (
            "const s = '@fuzdev/gro/fs.ts'; // import('@fuzdev/gro/env.ts')",
            &[],
            false,
        ),
        (
            "const name = 'fs'; await import(`@fuzdev/gro/${name}.ts`);",
            &[],
            true,
        ),
        ("await import(name);", &[], true),
    ];
    for (index, (text, named, computed)) in cases.iter().enumerate() {
        let root = project(&dir, &[(&format!("node_modules/a/{index}.ts"), text)]);
        let expected: Vec<_> = if named.is_empty() && !computed {
            Vec::new()
        } else {
            vec![(
                "a".to_owned(),
                "node_modules/a".to_owned(),
                named.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
                *computed,
            )]
        };
        assert_eq!(copies(&root), expected, "{text}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// Only `.js`, `.mjs`, `.ts`, and `.mts` modules are read, declaration files
/// left out, each parsed as a module, and each counted: never a `.json`,
/// which a run loads as a JSON module but which imports nothing, so a
/// package's `package.json` and data files are neither read nor counted.
#[test]
fn modules_are_read_by_their_extension() {
    let dir = TestDir::on_disk("listing_extensions");
    let import = "import '@fuzdev/gro/args.ts';";
    let root = project(
        &dir,
        &[
            ("node_modules/js/a.js", import),
            ("node_modules/mjs/a.mjs", import),
            ("node_modules/ts/a.ts", import),
            ("node_modules/mts/a.mts", import),
            ("node_modules/dts/a.d.ts", import),
            ("node_modules/dmts/a.d.mts", import),
            ("node_modules/cjs/a.cjs", import),
            ("node_modules/cts/a.cts", import),
            ("node_modules/svelte/a.svelte", import),
            ("node_modules/json/a.json", import),
            ("node_modules/jsx/a.jsx", import),
            ("node_modules/svelte_js/a.svelte.js", import),
            ("node_modules/svelte_ts/a.svelte.ts", import),
            ("node_modules/svelte_test/a.svelte.test.ts", import),
        ],
    );
    let census = census(&root).unwrap().unwrap();
    let names: Vec<_> = census
        .copies
        .iter()
        .map(|copy| copy.name.as_str())
        .collect();
    assert_eq!(names, ["js", "mjs", "mts", "ts"]);
    assert_eq!((census.files, census.packages), (4, 14));
    assert!(census.not_read.is_empty(), "{:?}", census.not_read);
}

/// A file belongs to the package whose directory follows the last
/// `node_modules` in its path: a copy nested in another package's
/// `node_modules` is its own, scoped names are two segments, and entries
/// whose names start with `.` and Gro's own package are skipped.
#[test]
fn a_file_belongs_to_the_directory_after_its_last_node_modules() {
    let dir = TestDir::on_disk("listing_owners");
    let root = project(
        &dir,
        &[
            ("node_modules/a/index.js", "import '@fuzdev/gro/args.ts';"),
            (
                "node_modules/a/node_modules/b/index.js",
                "import '@fuzdev/gro/exit.ts';",
            ),
            (
                "node_modules/a/lib/node_modules/@s/c/x.js",
                "import '@fuzdev/gro/stdout.ts';",
            ),
            ("node_modules/@s/d/x.ts", "import '@fuzdev/gro/fs.ts';"),
            (
                "node_modules/@fuzdev/gro/x.js",
                "import '@fuzdev/gro/fs.ts';",
            ),
            (
                "node_modules/a/node_modules/@fuzdev/gro/x.js",
                "import '@fuzdev/gro/fs.ts';",
            ),
            ("node_modules/.bin/x.js", "import '@fuzdev/gro/fs.ts';"),
            ("node_modules/.vite/x.js", "import '@fuzdev/gro/fs.ts';"),
            ("node_modules/@s/.x/x.js", "import '@fuzdev/gro/fs.ts';"),
            (
                "node_modules/a/node_modules/.vite/x.js",
                "import '@fuzdev/gro/fs.ts';",
            ),
            (
                "node_modules/a/.hidden/x.js",
                "import '@fuzdev/gro/env.ts';",
            ),
        ],
    );
    let named = |name: &str, at: &str, kind: &str| {
        (name.to_owned(), at.to_owned(), vec![kind.to_owned()], false)
    };
    assert_eq!(
        copies(&root),
        [
            named("@s/.x", "node_modules/@s/.x", "fs"),
            named("@s/d", "node_modules/@s/d", "fs"),
            named("@s/c", "node_modules/a/lib/node_modules/@s/c", "stdout"),
            named("b", "node_modules/a/node_modules/b", "exit"),
            (
                "a".to_owned(),
                "node_modules/a".to_owned(),
                vec!["args".to_owned(), "env".to_owned()],
                false
            ),
        ]
    );
}

/// A link at the top level is read at its real root, once however many
/// names lead there, but where that root is the project or holds it, or is
/// no directory; a link beneath, a package's file or directory or a
/// package in a nested `node_modules`, is never followed, and one is counted
/// only where it leads to what's in no package read, wherever that is. A
/// link to the `node_modules` itself holds it.
#[test]
fn links_are_followed_at_the_top_level_alone() {
    let dir = TestDir::on_disk("listing_links");
    let root = project(&dir, &[("node_modules/b/x.js", "")]);
    let outside = dir.path().join("outside");
    write(
        &outside,
        &[
            ("linked/x.js", "import '@fuzdev/gro/args.ts';"),
            ("hidden/x.js", "import '@fuzdev/gro/fs.ts';"),
        ],
    );
    let modules = root.join("node_modules");
    symlink(outside.join("linked"), modules.join("one")).unwrap();
    symlink(outside.join("linked"), modules.join("two")).unwrap();
    symlink(dir.path(), modules.join("holder")).unwrap();
    symlink(&root, modules.join("self")).unwrap();
    symlink(".", modules.join("modules")).unwrap();
    std::fs::create_dir(modules.join("b/node_modules")).unwrap();
    symlink("../b", modules.join("b/inside")).unwrap();
    symlink("../x.js", modules.join("b/node_modules/inside.js")).unwrap();
    symlink(outside.join("linked/x.js"), modules.join("b/to_one.js")).unwrap();
    symlink(outside.join("missing"), modules.join("b/dead.js")).unwrap();
    symlink(dir.path(), modules.join("@holder")).unwrap();
    symlink(outside.join("missing"), modules.join("dangling")).unwrap();
    symlink(outside.join("linked/x.js"), modules.join("file")).unwrap();
    symlink(outside.join("hidden"), modules.join("b/inner")).unwrap();
    symlink(outside.join("hidden/x.js"), modules.join("b/y.js")).unwrap();
    symlink(outside.join("hidden"), modules.join("b/node_modules/c")).unwrap();
    let census = census(&root).unwrap().unwrap();
    assert_eq!(
        census
            .copies
            .iter()
            .map(|copy| (copy.name.as_str(), copy.root.clone()))
            .collect::<Vec<_>>(),
        [("one", outside.join("linked").canonicalize().unwrap())]
    );
    assert_eq!(census.packages, 2);
    assert_eq!(
        census.not_read,
        NotRead {
            links: 4,
            dangling: 2,
            holding_project: 4,
            ..NotRead::default()
        }
    );
}

/// A project whose `node_modules` is a link reads it at its real path, and
/// one with none has no census.
#[test]
fn a_linked_node_modules_is_read_where_it_leads() {
    let dir = TestDir::on_disk("listing_linked_modules");
    let root = project(&dir, &[]);
    let elsewhere = dir.path().join("elsewhere/node_modules");
    write(&elsewhere, &[("a/x.js", "import '@fuzdev/gro/args.ts';")]);
    assert_eq!(census(&root).unwrap(), None);
    symlink(&elsewhere, root.join("node_modules")).unwrap();
    let census = census(&root).unwrap().unwrap();
    assert_eq!(census.packages, 1);
    assert_eq!(
        census
            .copies
            .iter()
            .map(|copy| copy.root.clone())
            .collect::<Vec<_>>(),
        [elsewhere.canonicalize().unwrap().join("a")]
    );
}

/// A module over the cap, one that doesn't parse as a module, and one
/// that isn't a regular file are counted, never read; one at the cap is
/// read.
#[test]
fn a_module_not_read_is_counted() {
    use std::os::unix::net::UnixListener;
    // a socket's path must be short, which the system's temporary directory keeps it
    let dir = TestDir::in_system_temp("listing_unread");
    let root = project(
        &dir,
        &[
            ("node_modules/a/ok.js", "import '@fuzdev/gro/args.ts';"),
            ("node_modules/a/bad.js", "import '@fuzdev/gro/fs.ts'; ((("),
            // a script's grammar, which no module parses as
            (
                "node_modules/a/script.js",
                "var await = 1; import('@fuzdev/gro/env.ts');",
            ),
        ],
    );
    let modules = root.join("node_modules/a");
    let large = std::fs::File::create(modules.join("large.js")).unwrap();
    large.set_len(MAX_MODULE_SIZE + 1).unwrap();
    let mut at_cap = b"import '@fuzdev/gro/stdout.ts';".to_vec();
    at_cap.resize(usize::try_from(MAX_MODULE_SIZE).unwrap(), b' ');
    std::fs::write(modules.join("at_cap.js"), at_cap).unwrap();
    let _socket = UnixListener::bind(modules.join("s.js")).unwrap();
    let census = census(&root).unwrap().unwrap();
    assert_eq!(
        census
            .copies
            .iter()
            .map(|copy| kinds(copy.named))
            .collect::<Vec<_>>(),
        [["args", "stdout"]]
    );
    assert_eq!(census.files, 2);
    assert_eq!(
        census.not_read,
        NotRead {
            too_large: 1,
            unparsed: 2,
            unreadable: 1,
            ..NotRead::default()
        }
    );
}

/// A directory beneath the project's `node_modules` that can't be listed,
/// for its mode or its path's length, is counted, the rest read; the
/// project's own `node_modules` that can't be fails the census, naming it.
#[test]
fn an_unlistable_directory_is_counted() {
    use std::os::unix::fs::PermissionsExt as _;
    require_modes_bind("an_unlistable_directory_is_counted");
    let dir = TestDir::on_disk("listing_unlistable");
    let root = project(
        &dir,
        &[
            ("node_modules/a/lib/x.js", ""),
            ("node_modules/a/y.js", "import '@fuzdev/gro/args.ts';"),
            ("node_modules/@s/b/x.js", ""),
        ],
    );
    // a chain of short names, each renamed long from the deepest up, so every
    // rename's path stays short and the deepest path ends past PATH_MAX
    let deep = root.join("node_modules/long");
    let mut chain = deep.clone();
    for _ in 0..20 {
        chain.push("d");
    }
    std::fs::create_dir_all(&chain).unwrap();
    std::fs::write(chain.join("x.js"), "import '@fuzdev/gro/fs.ts';").unwrap();
    let long = "l".repeat(250);
    for depth in (1..=20).rev() {
        let mut at = deep.clone();
        for _ in 0..depth - 1 {
            at.push("d");
        }
        std::fs::rename(at.join("d"), at.join(&long)).unwrap();
    }
    let modes = |mode| {
        for path in ["node_modules/a/lib", "node_modules/@s"] {
            let path = root.join(path);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    modes(0o000);
    let read = census(&root);
    modes(0o755);
    let read = read.unwrap().unwrap();
    assert_eq!(
        read.copies
            .iter()
            .map(|copy| kinds(copy.named))
            .collect::<Vec<_>>(),
        [["args"]]
    );
    assert_eq!(read.not_read.unlistable, 3, "{:?}", read.not_read);
    let modules = root.join("node_modules");
    std::fs::set_permissions(&modules, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = census(&root);
    std::fs::set_permissions(&modules, std::fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.dir, modules);
    assert_eq!(error.source.kind(), std::io::ErrorKind::PermissionDenied);
}

/// A package manager's store, a directory at the top level whose name
/// starts with `.`, is read through the `node_modules` in each of its
/// directories, each real root once, a link there counted only where it
/// leads to what's in no package read; the package an entry of the
/// policy file names is found through its top-level link, and a copy only
/// the store holds is one no entry can name. Of any top-level directory
/// whose name starts with `.`, only such `node_modules` are read.
#[test]
fn a_package_manager_s_store_is_read() {
    let dir = TestDir::on_disk("listing_store");
    let root = project(
        &dir,
        &[
            (
                "node_modules/.pnpm/a@1/node_modules/a/x.js",
                "import '@fuzdev/gro/args.ts';",
            ),
            (
                "node_modules/.pnpm/b@1/node_modules/b/x.js",
                "import '@fuzdev/gro/exit.ts';",
            ),
            (
                "node_modules/.pnpm/c@1/node_modules/@s/c/x.js",
                "import '@fuzdev/gro/stdout.ts';",
            ),
            (
                "node_modules/.deno/d@1/node_modules/d/x.js",
                "import '@fuzdev/gro/stderr.ts';",
            ),
            (
                "node_modules/.vite/deps/x.js",
                "import '@fuzdev/gro/fs.ts';",
            ),
            (
                "node_modules/.cache/x/node_modules/e/x.js",
                "import '@fuzdev/gro/env.ts';",
            ),
            ("outside/x.js", ""),
        ],
    );
    let modules = root.join("node_modules");
    let store = modules.join(".pnpm");
    symlink(".pnpm/a@1/node_modules/a", modules.join("a")).unwrap();
    symlink("../../b@1/node_modules/b", store.join("a@1/node_modules/b")).unwrap();
    std::fs::create_dir(store.join("a@1/node_modules/@s")).unwrap();
    symlink(
        "../../../c@1/node_modules/@s/c",
        store.join("a@1/node_modules/@s/c"),
    )
    .unwrap();
    std::fs::create_dir_all(store.join("node_modules")).unwrap();
    symlink("../b@1/node_modules/b", store.join("node_modules/b")).unwrap();
    symlink(root.join("outside"), store.join("a@1/node_modules/out")).unwrap();
    let census = census(&root).unwrap().unwrap();
    assert_eq!(
        copies(&root),
        [
            (
                "e".to_owned(),
                "node_modules/.cache/x/node_modules/e".to_owned(),
                vec!["env".to_owned()],
                false
            ),
            (
                "d".to_owned(),
                "node_modules/.deno/d@1/node_modules/d".to_owned(),
                vec!["stderr".to_owned()],
                false
            ),
            (
                "a".to_owned(),
                "node_modules/.pnpm/a@1/node_modules/a".to_owned(),
                vec!["args".to_owned()],
                false
            ),
            (
                "b".to_owned(),
                "node_modules/.pnpm/b@1/node_modules/b".to_owned(),
                vec!["exit".to_owned()],
                false
            ),
            (
                "@s/c".to_owned(),
                "node_modules/.pnpm/c@1/node_modules/@s/c".to_owned(),
                vec!["stdout".to_owned()],
                false
            ),
        ]
    );
    assert_eq!(census.packages, 5);
    assert_eq!(
        census.not_read,
        NotRead {
            links: 1,
            ..NotRead::default()
        }
    );
    let packages = accepted(
        &root,
        r#"{"packages": {"a": {"args": true}, "b": {"exit": true}}}"#,
    );
    let listing = list(&DiskTree, &root, &packages, &census);
    assert_eq!(
        listed(&listing.accepted_named),
        [("a".to_owned(), vec!["args".to_owned()])]
    );
    assert_eq!(
        listing
            .unacceptable
            .iter()
            .map(|copy| copy.name.as_str())
            .collect::<Vec<_>>(),
        ["@s/c", "b", "d", "e"]
    );
}

/// The packages the policy `text` accepts in the project at `root`.
fn accepted(root: &Path, text: &str) -> Vec<AcceptedPackage> {
    accepted_packages(&DiskTree, root, &parse_policy(text.as_bytes()).unwrap()).unwrap()
}

/// What a listing's group holds, by name and kinds.
fn listed(group: &[Listed]) -> Vec<(String, Vec<String>)> {
    group
        .iter()
        .map(|listed| (listed.name.clone(), kinds(listed.capabilities)))
        .collect()
}

/// A package's kinds are sorted against its entry by its real root: what's
/// accepted and named, accepted and named by no file read, named and not
/// accepted (by an entry's package or one an entry could name), and named by
/// a copy no entry can name; an `import()` of a computed name is listed
/// apart, by the name an entry gives the package where one does.
#[test]
fn a_listing_sorts_each_kind_against_the_file() {
    let dir = TestDir::on_disk("listing_sorted");
    let root = project(
        &dir,
        &[
            (
                "node_modules/accepted/x.js",
                "import '@fuzdev/gro/args.ts'; import '@fuzdev/gro/exit.ts'; import '@fuzdev/gro/fs.ts'; import(name);",
            ),
            ("node_modules/quiet/x.js", ""),
            (
                "node_modules/unaccepted/x.js",
                "import '@fuzdev/gro/stdout.ts';",
            ),
            (
                "node_modules/unaccepted/node_modules/accepted/x.js",
                "import '@fuzdev/gro/args.ts'; import(name);",
            ),
            ("node_modules/z/x.js", "import(name);"),
        ],
    );
    let outside = dir.path().join("outside");
    write(&outside, &[("x.js", "import '@fuzdev/gro/stderr.ts';")]);
    symlink(&outside, root.join("node_modules/alias")).unwrap();
    symlink(&outside, root.join("node_modules/linked")).unwrap();
    let packages = accepted(
        &root,
        r#"{"packages": {
            "accepted": {"args": true, "stdout": true},
            "quiet": {"stderr": true},
            "missing": {"exit": true},
            "linked": {"stdout": true}
        }}"#,
    );
    let census = census(&root).unwrap().unwrap();
    let listing = list(&DiskTree, &root, &packages, &census);
    let named = |names: &[(&str, &[&str])]| {
        names
            .iter()
            .map(|(name, kinds)| {
                (
                    (*name).to_owned(),
                    kinds
                        .iter()
                        .map(|kind| (*kind).to_owned())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        listed(&listing.accepted_named),
        named(&[("accepted", &["args"])])
    );
    assert_eq!(
        listing
            .accepted_unnamed
            .iter()
            .map(|(listed, why)| (
                listed.name.as_str(),
                kinds(listed.capabilities),
                why.clone()
            ))
            .collect::<Vec<_>>(),
        [
            ("accepted", vec!["stdout".to_owned()], Unnamed::Read),
            ("linked", vec!["stdout".to_owned()], Unnamed::Read),
            ("missing", vec!["exit".to_owned()], Unnamed::NotInstalled),
            ("quiet", vec!["stderr".to_owned()], Unnamed::Read),
        ]
    );
    assert_eq!(
        listed(&listing.named_unaccepted),
        named(&[
            ("accepted", &["exit", "fs"]),
            ("linked", &["stderr"]),
            ("unaccepted", &["stdout"]),
        ])
    );
    assert_eq!(
        listing
            .unacceptable
            .iter()
            .map(|copy| (
                copy.name.as_str(),
                copy.root.clone(),
                kinds(copy.capabilities),
                copy.why.clone()
            ))
            .collect::<Vec<_>>(),
        [(
            "accepted",
            root.join("node_modules/unaccepted/node_modules/accepted"),
            vec!["args".to_owned()],
            Unnameable::NotAtName
        )]
    );
    assert_eq!(listing.computed, ["accepted", "z"]);
}

/// With no policy file, every named kind is unaccepted, and an entry whose
/// package couldn't be looked for says why.
#[test]
fn a_listing_with_no_file_accepts_nothing() {
    let dir = TestDir::on_disk("listing_no_file");
    let root = project(
        &dir,
        &[("node_modules/a/x.js", "import '@fuzdev/gro/args.ts';")],
    );
    let census = census(&root).unwrap().unwrap();
    let listing = list(&DiskTree, &root, &[], &census);
    assert_eq!(
        listing,
        PolicyListing {
            named_unaccepted: vec![Listed {
                name: "a".to_owned(),
                capabilities: std::iter::once(Capability::Args).collect(),
                fs: None,
                hosts: None,
            }],
            ..PolicyListing::default()
        }
    );
    let unread = AcceptedPackage {
        name: "b".to_owned(),
        installed: Installed::Unread(Box::new(ResolveErrorKind::InvalidPackageName)),
        accepted: AcceptedGrants {
            args: Some(ArgsGrant {}),
            stdout: Some(StdoutGrant {}),
            ..AcceptedGrants::default()
        },
    };
    let listing = list(&DiskTree, &root, &[unread], &census);
    assert_eq!(
        listing.accepted_unnamed,
        [(
            Listed {
                name: "b".to_owned(),
                capabilities: [Capability::Args, Capability::Stdout].into_iter().collect(),
                fs: None,
                hosts: None,
            },
            Unnamed::Unread(Box::new(ResolveErrorKind::InvalidPackageName))
        )]
    );
}

/// The hosts an entry accepts are beside its `net` where a listing says it's
/// accepted, named by the package's files or not, and in no other row.
#[test]
fn a_listing_holds_the_hosts_of_an_accepted_net() {
    let dir = TestDir::on_disk("listing_net");
    let import = "import '@fuzdev/gro/net.ts';";
    let root = project(
        &dir,
        &[
            ("node_modules/a/x.js", import),
            ("node_modules/b/x.js", import),
            ("node_modules/c/x.js", "import '@fuzdev/gro/args.ts';"),
        ],
    );
    let census = census(&root).unwrap().unwrap();
    let accepted = |name: &str| AcceptedPackage {
        name: name.to_owned(),
        installed: Installed::At(root.join("node_modules").join(name)),
        accepted: AcceptedGrants {
            stdout: Some(StdoutGrant {}),
            net: Some(PackageNetGrant {
                hosts: HostList::parse(["b.test", "*.a.test"]).unwrap(),
            }),
            ..AcceptedGrants::default()
        },
    };
    let listing = list(&DiskTree, &root, &[accepted("a"), accepted("c")], &census);
    let row = |name: &str, capabilities: &[Capability], hosts: Option<&str>| Listed {
        name: name.to_owned(),
        capabilities: capabilities.iter().copied().collect(),
        fs: None,
        hosts: hosts.map(str::to_owned),
    };
    let hosts = Some("b.test, *.a.test");
    let (net, stdout) = (Capability::Net, Capability::Stdout);
    assert_eq!(listing.accepted_named, [row("a", &[net], hosts)]);
    let unnamed: Vec<_> = listing
        .accepted_unnamed
        .into_iter()
        .map(|(listed, _)| listed)
        .collect();
    assert_eq!(
        unnamed,
        [row("a", &[stdout], None), row("c", &[stdout, net], hosts)]
    );
    assert_eq!(
        listing.named_unaccepted,
        [row("b", &[net], None), row("c", &[Capability::Args], None)]
    );
}

/// The directories an entry accepts are beside its `fs` where a listing says it's
/// accepted, named by the package's files or not, and in no other row.
#[test]
fn a_listing_holds_the_directories_of_an_accepted_fs() {
    let dir = TestDir::on_disk("listing_fs");
    let import = "import '@fuzdev/gro/fs.ts';";
    let root = project(
        &dir,
        &[
            ("node_modules/a/x.js", import),
            ("node_modules/b/x.js", import),
            ("node_modules/c/x.js", ""),
        ],
    );
    let census = census(&root).unwrap().unwrap();
    let fs = PackageFsGrant {
        read: vec!["src".to_owned()],
        write: Vec::new(),
        temp: true,
    };
    let accepted = |name: &str| AcceptedPackage {
        name: name.to_owned(),
        installed: Installed::At(root.join("node_modules").join(name)),
        accepted: AcceptedGrants {
            stdout: Some(StdoutGrant {}),
            fs: Some(fs.clone()),
            ..AcceptedGrants::default()
        },
    };
    let listing = list(&DiskTree, &root, &[accepted("a"), accepted("c")], &census);
    let row = |name: &str, capabilities: &[Capability], fs: Option<&PackageFsGrant>| Listed {
        name: name.to_owned(),
        capabilities: capabilities.iter().copied().collect(),
        fs: fs.cloned(),
        hosts: None,
    };
    let (kind, stdout) = (Capability::Fs, Capability::Stdout);
    assert_eq!(listing.accepted_named, [row("a", &[kind], Some(&fs))]);
    let unnamed: Vec<_> = listing
        .accepted_unnamed
        .into_iter()
        .map(|(listed, _)| listed)
        .collect();
    assert_eq!(
        unnamed,
        [
            row("a", &[stdout], None),
            row("c", &[stdout, kind], Some(&fs))
        ]
    );
    assert_eq!(listing.named_unaccepted, [row("b", &[kind], None)]);
}

/// A file or directory inside a package whose name isn't UTF-8 is read as
/// any other, as a run loads it by its percent-encoded name.
#[test]
fn names_that_are_not_utf8_are_read() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let dir = TestDir::on_disk("listing_not_utf8");
    let root = project(&dir, &[("node_modules/n/index.js", "")]);
    let package = root.join("node_modules/n");
    std::fs::write(
        package.join(OsStr::from_bytes(b"\xff.js")),
        "import '@fuzdev/gro/args.ts';",
    )
    .unwrap();
    let inner = package.join(OsStr::from_bytes(b"d\xfe"));
    std::fs::create_dir(&inner).unwrap();
    std::fs::write(inner.join("x.js"), "import '@fuzdev/gro/exit.ts';").unwrap();
    assert_eq!(
        copies(&root),
        [(
            "n".to_owned(),
            "node_modules/n".to_owned(),
            vec!["args".to_owned(), "exit".to_owned()],
            false
        )]
    );
}

/// A top-level entry whose name starts with `.` and is a link is followed as
/// the top level's links are, and the store it leads to read; a store's own
/// entry that is a link is never followed, counted as any link beneath the
/// top level is: where it leads to nothing the walk read, or nowhere. A link
/// to a file there, as `.bin` holds, is no store entry.
#[test]
fn a_store_s_links_go_through_the_link_rule() {
    let dir = TestDir::on_disk("listing_store_links");
    let root = project(&dir, &[]);
    let modules = root.join("node_modules");
    // pnpm's store reached through a link at the top level
    let linked = dir.path().join("linked_store");
    write(
        &linked,
        &[
            ("t@1/node_modules/t/x.js", "import '@fuzdev/gro/args.ts';"),
            ("u@1/node_modules/u/x.js", "import '@fuzdev/gro/env.ts';"),
        ],
    );
    symlink(
        "../../u@1/node_modules/u",
        linked.join("t@1/node_modules/u"),
    )
    .unwrap();
    std::fs::create_dir_all(&modules).unwrap();
    symlink(&linked, modules.join(".pnpm")).unwrap();
    symlink(".pnpm/t@1/node_modules/t", modules.join("t")).unwrap();
    // a link at the top level to a store that holds the project
    symlink(dir.path(), modules.join(".holder")).unwrap();
    let read = census(&root).unwrap().unwrap();
    let linked = linked.canonicalize().unwrap();
    assert_eq!(
        read.copies
            .iter()
            .map(|copy| (copy.name.as_str(), copy.root.clone(), kinds(copy.named)))
            .collect::<Vec<_>>(),
        [
            (
                "t",
                linked.join("t@1/node_modules/t"),
                vec!["args".to_owned()]
            ),
            (
                "u",
                linked.join("u@1/node_modules/u"),
                vec!["env".to_owned()]
            ),
        ]
    );
    assert_eq!(
        read.not_read,
        NotRead {
            holding_project: 1,
            ..NotRead::default()
        }
    );
    // a store of real directories with links among its own entries
    let dir = TestDir::on_disk("listing_store_entry_links");
    let root = project(&dir, &[("node_modules/.pnpm/t@1/node_modules/t/x.js", "")]);
    let store = root.join("node_modules/.pnpm");
    let far = dir.path().join("far");
    write(
        &far,
        &[
            ("v@1/node_modules/v/x.js", "import '@fuzdev/gro/env.ts';"),
            ("w/x.js", "import '@fuzdev/gro/fs.ts';"),
        ],
    );
    symlink(far.join("v@1"), store.join("v@1")).unwrap();
    symlink("../../v@1/node_modules/v", store.join("t@1/node_modules/v")).unwrap();
    symlink(far.join("w"), store.join("t@1/node_modules/w")).unwrap();
    // a program `.bin` links to, in a package no walk reads, is no store entry
    write(&root, &[("node_modules/@fuzdev/gro/gro.js", "")]);
    std::fs::create_dir_all(root.join("node_modules/.bin")).unwrap();
    symlink("../@fuzdev/gro/gro.js", root.join("node_modules/.bin/gro")).unwrap();
    std::fs::create_dir_all(store.join("lk/node_modules")).unwrap();
    symlink("y", store.join("lk/node_modules/x")).unwrap();
    symlink("x", store.join("lk/node_modules/y")).unwrap();
    let census = census(&root).unwrap().unwrap();
    assert_eq!(census.copies, []);
    assert_eq!((census.packages, census.files), (1, 1));
    // v@1 and the link to its v, w, and the two that loop
    assert_eq!(
        census.not_read,
        NotRead {
            links: 5,
            ..NotRead::default()
        }
    );
}

/// A copy installed under a name outside npm's ASCII form is one no entry
/// can name, while an uppercase name is one an entry can.
#[test]
fn a_copy_named_outside_npm_s_form_is_unnameable() {
    let dir = TestDir::on_disk("listing_unnameable_name");
    let root = project(
        &dir,
        &[
            ("node_modules/_a/x.js", "import '@fuzdev/gro/args.ts';"),
            (
                "node_modules/a\u{202e}b/x.js",
                "import '@fuzdev/gro/exit.ts';",
            ),
            (
                "node_modules/\u{441}hal/x.js",
                "import '@fuzdev/gro/stdout.ts';",
            ),
            ("node_modules/React/x.js", "import '@fuzdev/gro/stderr.ts';"),
        ],
    );
    let census = census(&root).unwrap().unwrap();
    let listing = list(&DiskTree, &root, &[], &census);
    assert_eq!(
        listing.named_unaccepted,
        [Listed {
            name: "React".to_owned(),
            capabilities: std::iter::once(Capability::Stderr).collect(),
            fs: None,
            hosts: None,
        }]
    );
    let mut unacceptable: Vec<_> = listing
        .unacceptable
        .iter()
        .map(|copy| {
            (
                copy.name.as_str(),
                kinds(copy.capabilities),
                copy.why.clone(),
            )
        })
        .collect();
    unacceptable.sort_by(|a, b| a.0.cmp(b.0));
    assert_eq!(
        unacceptable,
        [
            ("_a", vec!["args".to_owned()], Unnameable::Name),
            ("a\u{202e}b", vec!["exit".to_owned()], Unnameable::Name),
            ("\u{441}hal", vec!["stdout".to_owned()], Unnameable::Name),
        ]
    );
}
