//! A builtin through the loader: the grant check at link time, by the run's
//! authority and the importer's origin, and what the graph records.

use super::*;
use crate::bootstrap::Instances;
use crate::loader::grant::{GrantRefusal, PackageRefusal};
use crate::loader::refused::NeededGrant;
use crate::policy::{AcceptedGrants, AcceptedPackage, Installed, PackageFsGrant, Unnameable};
use crate::resolver::{BUILTINS, Builtin, Capability, ResolveErrorKind};
use crate::test_support::run_authority;
use crate::{ArgsGrant, Authority, Grants, StdoutGrant};

const ARGS: &str = "@fuzdev/gro/args.ts";
const BAR: &str = "file:///p/node_modules/bar/i.mjs";

/// `gro run`'s authority (`run_authority`): `args`, `exit`, `env` for one
/// variable, and `fs`.
fn granted() -> Authority {
    run_authority()
}

/// A loader of `tree`'s graph with `bar` admitted, granting as `authority`
/// says, none when unset.
fn loader(tree: &MemoryTree, authority: Option<Authority>) -> Loader {
    let loader = new_loader(tree);
    let loader = match authority {
        Some(authority) => loader.with_authority(authority),
        None => loader,
    };
    loader
        .resolve_reached(tree, "bar", MAIN, STATIC, false)
        .unwrap();
    loader
}

/// `bar` refused for `missing`.
fn bar(missing: PackageRefusal) -> GrantRefusal {
    GrantRefusal::Package {
        name: "bar".to_owned(),
        missing,
    }
}

/// Asserts `loader` refuses `args` to `importer`, reached as `reached`,
/// with a message ending in `why`, recording [`FailureReason::NotGranted`]
/// with `refusal`.
fn assert_refused(
    loader: &Loader,
    importer: &str,
    reached: Reached,
    refusal: &GrantRefusal,
    why: &str,
) {
    let tree = tree();
    let error = loader
        .resolve_reached(&tree, ARGS, importer, reached, false)
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        format!("cannot import '{ARGS}' from {importer}: it needs the grant 'args', {why}")
    );
    let graph = graph(loader);
    assert_failed(
        &graph,
        ARGS,
        &FailureReason::NotGranted {
            builtin: &BUILTINS[0],
            refusal: refusal.clone(),
        },
    );
}

/// Asserts `loader` recorded no builtin.
fn assert_no_builtin(loader: &Loader) {
    assert!(
        !graph(loader)
            .records()
            .values()
            .any(|record| matches!(record, Record::Builtin(_)))
    );
}

/// A grant's refusal names its importer percent-decoded, as a frame
/// prints it.
#[test]
fn a_grant_s_refusal_names_its_importer_decoded() {
    let mut tree = tree();
    tree.files.insert("/p/sp ace/\u{fc}.ts", "");
    let loader = loader(&tree, Some(Authority::default()));
    let importer = loader
        .resolve_reached(&tree, "./sp ace/\u{fc}.ts", MAIN, STATIC, false)
        .unwrap();
    assert_eq!(importer.as_str(), "file:///p/sp%20ace/%C3%BC.ts");
    let error = loader
        .resolve_reached(&tree, ARGS, importer.as_str(), STATIC, false)
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        format!(
            "cannot import '{ARGS}' from file:///p/sp ace/\u{fc}.ts: it needs the grant \
             'args', which this run doesn't grant"
        )
    );
}

/// With no authority, as eval's loader, nothing is granted, to the project
/// or a package, by a static import or `import()`.
#[test]
fn no_authority_grants_nothing() {
    let tree = tree();
    let loader = loader(&tree, None);
    for reached in [STATIC, Reached::Import(Reach::Dynamic)] {
        assert_refused(
            &loader,
            MAIN,
            reached,
            &GrantRefusal::Eval,
            "and eval imports no builtin module",
        );
        assert_refused(
            &loader,
            BAR,
            reached,
            &GrantRefusal::Eval,
            "and eval imports no builtin module",
        );
    }
    assert_no_builtin(&loader);
    assert_eq!(
        loader.take_refused().needed,
        [],
        "no grant lets eval import"
    );
}

/// Granting nothing refuses the project, recording the row its import
/// needed, once; granting `args` grants it to the project and still
/// refuses a package the policy file accepts nothing for, whichever imports
/// first, recording that the file could accept it.
#[test]
fn the_project_is_granted_and_an_unaccepted_package_isn_t() {
    let tree = tree();
    let empty = loader(&tree, Some(Authority::default()));
    assert_refused(
        &empty,
        MAIN,
        STATIC,
        &GrantRefusal::Run,
        "which this run doesn't grant",
    );
    assert_no_builtin(&empty);
    assert_refused(
        &empty,
        MAIN,
        Reached::Import(Reach::Dynamic),
        &GrantRefusal::Run,
        "which this run doesn't grant",
    );
    assert_eq!(
        empty.take_refused().needed,
        [NeededGrant::Module(Capability::Args)]
    );
    let package_refusal = "which package 'bar' isn't granted: gro.policy.json doesn't accept it";
    let refusal = bar(PackageRefusal::Unaccepted { run: true });
    for project_first in [true, false] {
        let granted = loader(&tree, Some(granted()));
        if !project_first {
            assert_refused(&granted, BAR, STATIC, &refusal, package_refusal);
            assert_no_builtin(&granted);
        }
        for reached in [STATIC, Reached::Import(Reach::Dynamic)] {
            let url = granted
                .resolve_reached(&tree, ARGS, MAIN, reached, false)
                .unwrap();
            assert_eq!(url.as_str(), BUILTINS[0].url);
        }
        assert_refused(
            &granted,
            BAR,
            Reached::Import(Reach::Dynamic),
            &refusal,
            package_refusal,
        );
        let graph = graph(&granted);
        let url = Url::parse(BUILTINS[0].url).unwrap();
        assert_eq!(graph.records()[&url], Record::Builtin(&BUILTINS[0]));
        assert_eq!(graph.roots().iter().count(), 2, "a builtin admits no root");
        let edges: Vec<_> = graph
            .edges()
            .iter()
            .filter(|(_, to)| **to == url)
            .map(|(edge, _)| (edge.importer.as_str(), edge.reach))
            .collect();
        assert_eq!(edges, [(MAIN, Reach::Static), (MAIN, Reach::Dynamic)]);
        // a builtin is served as its synthetic module, never loaded
        assert!(
            load_disk(&granted, &url)
                .unwrap_err()
                .contains("a builtin has no file to load")
        );
        assert_eq!(
            granted.take_refused().needed,
            [needed("bar", Capability::Args)]
        );
    }
}

/// `import.meta.resolve` returns the builtin's URL to any importer, granted
/// or not, recording nothing, since it imports nothing.
#[test]
fn import_meta_resolve_returns_the_url_to_anyone() {
    let tree = tree();
    for authority in [None, Some(Authority::default()), Some(granted())] {
        let loader = loader(&tree, authority);
        let before = graph(&loader);
        for importer in [MAIN, BAR] {
            let url = loader
                .resolve_reached(&tree, ARGS, importer, Reached::MetaResolve, false)
                .unwrap();
            assert_eq!(url.as_str(), BUILTINS[0].url);
        }
        let after = graph(&loader);
        assert_eq!(after.records(), before.records());
        assert_eq!(after.edges(), before.edges());
        assert_eq!(after.failures(), before.failures());
    }
}

/// The URL itself, written in source, is refused by its scheme, granted or
/// not.
#[test]
fn the_builtin_url_is_refused_from_source() {
    let tree = tree();
    let loader = loader(&tree, Some(granted()));
    for reached in [
        STATIC,
        Reached::Import(Reach::Dynamic),
        Reached::MetaResolve,
    ] {
        loader
            .resolve_reached(&tree, BUILTINS[0].url, MAIN, reached, false)
            .unwrap_err();
    }
    assert_failed(
        &graph(&loader),
        BUILTINS[0].url,
        &FailureReason::Resolve(ResolveErrorKind::UnsupportedScheme("builtin".to_owned())),
    );
}

/// The table's grant-free rows, of which it has some.
fn grant_free_rows() -> Vec<&'static Builtin> {
    let rows: Vec<_> = BUILTINS
        .iter()
        .filter(|builtin| builtin.grant.is_none())
        .collect();
    assert!(!rows.is_empty());
    rows
}

/// With no authority, as eval's loader, every grant-free builtin is
/// refused too, to the project and a package, by a static import and
/// `import()`, the eval checked before the grant, with a message that
/// names no grant; a run's loader links each for the project and a package
/// alike, whatever the run grants, nothing included.
#[test]
fn eval_refuses_a_grant_free_builtin_and_a_run_links_it() {
    let tree = tree();
    for builtin in grant_free_rows() {
        let specifier = builtin.specifier;
        let eval = loader(&tree, None);
        for importer in [MAIN, BAR] {
            for reach in [Reach::Static, Reach::Dynamic] {
                let refused = eval
                    .resolve_reached(&tree, specifier, importer, Reached::Import(reach), false)
                    .unwrap_err();
                assert_eq!(
                    refused.to_string(),
                    format!(
                        "cannot import '{specifier}' from {importer}: eval imports no builtin \
                         module"
                    )
                );
                assert_failed(
                    &graph(&eval),
                    specifier,
                    &FailureReason::NotGranted {
                        builtin,
                        refusal: GrantRefusal::Eval,
                    },
                );
            }
        }
        assert_no_builtin(&eval);
        for authority in [Authority::default(), granted()] {
            let loader = loader(&tree, Some(authority));
            for importer in [MAIN, BAR] {
                for reach in [Reach::Static, Reach::Dynamic] {
                    let url = loader
                        .resolve_reached(&tree, specifier, importer, Reached::Import(reach), false)
                        .unwrap_or_else(|refused| panic!("{refused}"));
                    assert_eq!(url.as_str(), builtin.url);
                }
            }
            let url = Url::parse(builtin.url).unwrap();
            let graph = graph(&loader);
            assert_eq!(graph.records()[&url], Record::Builtin(builtin));
            assert_eq!(graph.roots().iter().count(), 2, "a builtin admits no root");
            let edges: Vec<_> = graph
                .edges()
                .iter()
                .filter(|(_, to)| **to == url)
                .map(|(edge, _)| (edge.importer.as_str(), edge.reach))
                .collect();
            assert_eq!(
                edges,
                [
                    (MAIN, Reach::Static),
                    (MAIN, Reach::Dynamic),
                    (BAR, Reach::Static),
                    (BAR, Reach::Dynamic),
                ]
            );
        }
    }
}

/// Why no entry names a package that isn't the project root's own, and the
/// fix the refusal names.
const NOT_AT_NAME: &str = "an entry names a package by its name in the project root's own \
                           node_modules, and this one isn't there by that name. Fix: install it \
                           in the project root's node_modules and import it by that name first, \
                           or hand it what it needs from the project's code";

/// The fix a refusal names for a package no entry can name at all.
const HAND_IT: &str = ". Fix: hand the package what it needs from the project's code";

/// What a package's refused import needed of the policy file.
fn needed(name: &str, capability: Capability) -> NeededGrant {
    NeededGrant::Package {
        name: name.to_owned(),
        capability,
    }
}

/// The package `name`, `installed`, accepted `args`.
fn accepted(name: &str, installed: Installed) -> AcceptedPackage {
    AcceptedPackage {
        name: name.to_owned(),
        installed,
        accepted: AcceptedGrants {
            args: Some(ArgsGrant {}),
            ..AcceptedGrants::default()
        },
    }
}

/// `bar`'s real root in [`tree`].
fn at_bar() -> Installed {
    Installed::At(PathBuf::from("/p/node_modules/bar"))
}

/// [`granted`]'s grants, `packages` accepted.
fn accepting(packages: Vec<AcceptedPackage>) -> Authority {
    let Authority::Confined { project, .. } = granted() else {
        panic!("confined");
    };
    Authority::Confined { project, packages }
}

/// A package holds exactly what's both accepted for it and granted the run,
/// by a static import and `import()`: a kind it isn't accepted is refused it,
/// a package no entry names is refused everything, and an acceptance the run
/// doesn't grant the project is refused it and grants nobody anything, the
/// project included.
#[test]
fn an_accepted_package_holds_the_overlap() {
    let mut tree = tree();
    tree.files.insert(
        "/p/node_modules/foo/package.json",
        r#"{"exports": "./i.mjs"}"#,
    );
    tree.files.insert("/p/node_modules/foo/i.mjs", "");
    let foo = "file:///p/node_modules/foo/i.mjs";
    let stdout = "@fuzdev/gro/stdout.ts";
    for reached in [STATIC, Reached::Import(Reach::Dynamic)] {
        let loader = loader(&tree, Some(accepting(vec![accepted("bar", at_bar())])));
        loader
            .resolve_reached(&tree, "foo", MAIN, STATIC, false)
            .unwrap();
        for importer in [BAR, MAIN] {
            let url = loader
                .resolve_reached(&tree, ARGS, importer, reached, false)
                .unwrap_or_else(|refused| panic!("{importer}: {refused}"));
            assert_eq!(url.as_str(), BUILTINS[0].url);
        }
        for (importer, specifier, name, kind) in [
            (BAR, stdout, "bar", "stdout"),
            (foo, stdout, "foo", "stdout"),
            (foo, ARGS, "foo", "args"),
        ] {
            let error = loader
                .resolve_reached(&tree, specifier, importer, reached, false)
                .unwrap_err()
                .to_string();
            assert_eq!(
                error,
                format!(
                    "cannot import '{specifier}' from {importer}: it needs the grant '{kind}', \
                     which package '{name}' isn't granted: gro.policy.json doesn't accept it"
                )
            );
        }
        assert_eq!(
            loader.take_refused().needed,
            [
                needed("bar", Capability::Stdout),
                needed("foo", Capability::Stdout),
                needed("foo", Capability::Args),
            ]
        );

        // the run grants stdout alone, and the acceptance nothing
        let authority = Authority::Confined {
            project: Grants {
                stdout: Some(StdoutGrant {}),
                ..Grants::default()
            },
            packages: vec![accepted("bar", at_bar())],
        };
        let loader = new_loader(&tree).with_authority(authority);
        loader
            .resolve_reached(&tree, "bar", MAIN, STATIC, false)
            .unwrap();
        assert_refused(
            &loader,
            BAR,
            reached,
            &bar(PackageRefusal::Run),
            "which gro.policy.json accepts for package 'bar', but this run doesn't grant it",
        );
        assert_eq!(
            loader.take_refused().needed,
            [NeededGrant::Module(Capability::Args)]
        );
        assert_refused(
            &loader,
            MAIN,
            reached,
            &GrantRefusal::Run,
            "which this run doesn't grant",
        );
        assert_eq!(
            loader.take_refused().needed,
            [NeededGrant::Module(Capability::Args)]
        );
        assert_no_builtin(&loader);
    }
}

/// A refusal that needs both halves names both, and needs both.
#[test]
fn a_package_unaccepted_what_the_run_lacks_is_told_both() {
    let loader = loader(&tree(), Some(Authority::default()));
    assert_refused(
        &loader,
        BAR,
        STATIC,
        &bar(PackageRefusal::Unaccepted { run: false }),
        "which package 'bar' isn't granted: gro.policy.json doesn't accept it, and this run \
         doesn't grant it",
    );
    assert_eq!(
        loader.take_refused().needed,
        [
            needed("bar", Capability::Args),
            NeededGrant::Module(Capability::Args)
        ]
    );
}

/// A package is the one at its real root: an entry of its name for a package
/// elsewhere, one that couldn't be looked for, and one that isn't installed
/// each grant it nothing, saying why, and need nothing the file could accept;
/// and an entry of another name at its root grants it, which is how a package
/// reached by a second name is found.
#[test]
fn an_entry_is_its_package_s_real_root() {
    let world_writable = ResolveErrorKind::WorldWritablePackage {
        name: "bar".to_owned(),
        dir: PathBuf::from("/p/node_modules"),
    };
    let elsewhere = PathBuf::from("/p/node_modules/other");
    for (installed, missing, why) in [
        (
            Installed::At(elsewhere.clone()),
            PackageRefusal::OtherCopy {
                root: PathBuf::from("/p/node_modules/bar"),
                accepted: elsewhere,
            },
            "which package 'bar' at /p/node_modules/bar isn't granted: gro.policy.json accepts \
             the one at /p/node_modules/other"
                .to_owned(),
        ),
        (
            Installed::Unread(Box::new(world_writable.clone())),
            PackageRefusal::Unread(Box::new(world_writable.clone())),
            format!(
                "which package 'bar' isn't granted: gro.policy.json accepts the one in the \
                 project root's node_modules, which couldn't be found: {world_writable}"
            ),
        ),
    ] {
        let loader = loader(&tree(), Some(accepting(vec![accepted("bar", installed)])));
        assert_refused(&loader, BAR, STATIC, &bar(missing), &why);
        assert_eq!(loader.take_refused().needed, []);
        assert_no_builtin(&loader);
    }
    let loader = loader(&tree(), Some(accepting(vec![accepted("alias", at_bar())])));
    loader
        .resolve_reached(&tree(), ARGS, BAR, STATIC, false)
        .unwrap();
    // a kind it doesn't accept is told by the entry's name, where it's added
    let error = loader
        .resolve_reached(&tree(), "@fuzdev/gro/stdout.ts", BAR, STATIC, false)
        .unwrap_err()
        .to_string();
    assert!(
        error.ends_with("which package 'alias' isn't granted: gro.policy.json doesn't accept it"),
        "{error}"
    );
    assert_eq!(
        loader.take_refused().needed,
        [needed("alias", Capability::Stdout)]
    );
}

/// A copy of a package in another package's `node_modules` isn't the project
/// root's own, so no entry can name it: refused under the accepted name, and
/// under one no entry has, naming where it is, needing nothing the file could
/// accept.
#[test]
fn a_nested_copy_is_no_entry_s() {
    let mut tree = tree();
    for (path, text) in [
        (
            "/p/node_modules/evil/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/evil/i.mjs", ""),
        (
            "/p/node_modules/evil/node_modules/bar/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/evil/node_modules/bar/i.mjs", ""),
    ] {
        tree.files.insert(path, text);
    }
    let nested = "file:///p/node_modules/evil/node_modules/bar/i.mjs";
    let root = PathBuf::from("/p/node_modules/evil/node_modules/bar");
    let at = "which package 'bar' at /p/node_modules/evil/node_modules/bar isn't granted: \
              gro.policy.json";
    for (packages, missing, why) in [
        (
            vec![accepted("bar", at_bar())],
            PackageRefusal::OtherCopy {
                root: root.clone(),
                accepted: PathBuf::from("/p/node_modules/bar"),
            },
            format!("{at} accepts the one at /p/node_modules/bar"),
        ),
        (
            Vec::new(),
            PackageRefusal::Unnameable {
                root: root.clone(),
                why: Unnameable::NotAtName,
            },
            format!("{at} doesn't accept it, and {NOT_AT_NAME}"),
        ),
        (
            vec![accepted("bar", Installed::Nowhere)],
            PackageRefusal::Unnameable {
                root,
                why: Unnameable::NotAtName,
            },
            format!("{at} doesn't accept it, and {NOT_AT_NAME}"),
        ),
    ] {
        let loader = new_loader(&tree).with_authority(accepting(packages));
        for (specifier, importer) in [("evil", MAIN), ("bar", "file:///p/node_modules/evil/i.mjs")]
        {
            loader
                .resolve_reached(&tree, specifier, importer, STATIC, false)
                .unwrap();
        }
        assert_refused(&loader, nested, STATIC, &bar(missing), &why);
        assert_eq!(loader.take_refused().needed, []);
    }
}

/// An entry is its package's own root and no other: a package installed
/// beneath the accepted one, or whose root holds the accepted one's, is
/// refused.
#[test]
fn an_entry_reaches_no_package_beneath_or_around_it() {
    let mut tree = tree();
    for (path, text) in [
        (
            "/p/node_modules/bar/node_modules/inner/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/bar/node_modules/inner/i.mjs", ""),
    ] {
        tree.files.insert(path, text);
    }
    let inner = "/p/node_modules/bar/node_modules/inner";
    let missing = PackageRefusal::Unnameable {
        root: PathBuf::from(inner),
        why: Unnameable::NotAtName,
    };
    let loader = new_loader(&tree).with_authority(accepting(vec![accepted("bar", at_bar())]));
    for (specifier, importer) in [("bar", MAIN), ("inner", BAR)] {
        loader
            .resolve_reached(&tree, specifier, importer, STATIC, false)
            .unwrap();
    }
    assert_refused(
        &loader,
        &format!("file://{inner}/i.mjs"),
        STATIC,
        &GrantRefusal::Package {
            name: "inner".to_owned(),
            missing,
        },
        &format!(
            "which package 'inner' at {inner} isn't granted: gro.policy.json doesn't accept it, \
             and {NOT_AT_NAME}"
        ),
    );
    // the control: the package it's beneath
    loader
        .resolve_reached(&tree, ARGS, BAR, STATIC, false)
        .unwrap();
    let at = Installed::At(PathBuf::from(format!("{inner}/linked")));
    let authority = accepting(vec![accepted("linked", at)]);
    let loader = self::loader(&tree, Some(authority));
    assert_refused(
        &loader,
        BAR,
        STATIC,
        &bar(PackageRefusal::Unaccepted { run: true }),
        "which package 'bar' isn't granted: gro.policy.json doesn't accept it",
    );
}

/// A package no entry can name is refused saying why, each cause truthfully,
/// and needs nothing the file could accept.
#[test]
fn a_package_no_entry_can_name_is_told_why() {
    let mut tree = tree();
    for (path, text) in [
        (
            "/p/node_modules/a>b/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/a>b/i.mjs", ""),
        ("/up/package.json", r#"{"exports": "./i.mjs"}"#),
        ("/up/i.mjs", ""),
        ("/up/p/package.json", r#"{"name": "p", "type": "module"}"#),
        ("/up/p/main.ts", ""),
        (
            "/p/node_modules/evil/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/evil/i.mjs", ""),
        (
            "/p/node_modules/held/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        (
            "/p/node_modules/evil/node_modules/held/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/evil/node_modules/held/i.mjs", ""),
        ("/p/node_modules/@fuzdev/gro/package.json", "{}"),
        ("/p/node_modules/@fuzdev/gro/x.mjs", ""),
    ] {
        tree.files.insert(path, text);
    }
    for link in ["other", "lnk"] {
        let path = format!("/p/node_modules/evil/node_modules/{link}");
        tree.links.insert(path.leak(), "/p/node_modules/bar");
    }
    tree.links.insert("/up/p/node_modules/up", "/up");
    tree.world_writable.push("/p/node_modules/held");
    let evil = "file:///p/node_modules/evil/i.mjs";
    let key = "a key is a package's whole name in npm's ASCII form, of letters, digits, '.', \
               '_', '~', and '-', each part starting with a letter or a digit, scoped or not";
    let held = ResolveErrorKind::WorldWritablePackage {
        name: "held".to_owned(),
        dir: PathBuf::from("/p/node_modules/held"),
    };
    let inner = "/p/node_modules/evil/node_modules/held";
    for (entry, imports, importer, name, root, why, text) in [
        (
            "/p/main.ts",
            &[("a>b", MAIN)][..],
            "file:///p/node_modules/a%3Eb/i.mjs",
            "a>b",
            "/p/node_modules/a>b",
            Unnameable::Name,
            format!("no entry can name the package, because {key}{HAND_IT}"),
        ),
        (
            "/up/p/main.ts",
            &[("up", "file:///up/p/main.ts")],
            "file:///up/i.mjs",
            "up",
            "/up",
            Unnameable::HoldsProject,
            format!(
                "no entry can name the package, because its directory holds the project{HAND_IT}"
            ),
        ),
        // installed in the root's `node_modules`, under another name
        (
            "/p/main.ts",
            &[("evil", MAIN), ("other", evil)],
            BAR,
            "other",
            "/p/node_modules/bar",
            Unnameable::NotAtName,
            NOT_AT_NAME.to_owned(),
        ),
        // and under one another package there has
        (
            "/p/main.ts",
            &[("evil", MAIN), ("lnk", evil)],
            BAR,
            "lnk",
            "/p/node_modules/bar",
            Unnameable::NotAtName,
            NOT_AT_NAME.to_owned(),
        ),
        (
            "/p/main.ts",
            &[("evil", MAIN), ("held", evil)],
            "file:///p/node_modules/evil/node_modules/held/i.mjs",
            "held",
            inner,
            Unnameable::Unread(Box::new(held.clone())),
            format!(
                "an entry names a package by its name in the project root's own node_modules, \
                 and the one there by that name couldn't be found: {held}"
            ),
        ),
        // an entry inside Gro's own package, an installed copy
        (
            "/p/node_modules/@fuzdev/gro/x.mjs",
            &[],
            "file:///p/node_modules/@fuzdev/gro/x.mjs",
            "@fuzdev/gro",
            "/p/node_modules/@fuzdev/gro",
            Unnameable::Gro,
            format!("no entry can name the package, because it's Gro itself{HAND_IT}"),
        ),
    ] {
        let (entry, roots, _) =
            resolver::resolve_entry(&tree, Path::new(entry), Path::new("/")).unwrap();
        let loader = Loader::new(&entry, roots, Recording::Full).with_authority(granted());
        for (specifier, importer) in imports {
            loader
                .resolve_reached(&tree, specifier, importer, STATIC, false)
                .unwrap();
        }
        let error = loader
            .resolve_reached(&tree, ARGS, importer, STATIC, false)
            .unwrap_err()
            .to_string();
        // the message shows the importer's URL decoded
        let shown = importer.replace("%3E", ">");
        assert_eq!(
            error,
            format!(
                "cannot import '{ARGS}' from {shown}: it needs the grant 'args', which package \
                 '{name}' at {root} isn't granted: gro.policy.json doesn't accept it, and {text}"
            )
        );
        assert_failed(
            &graph(&loader),
            ARGS,
            &FailureReason::NotGranted {
                builtin: &BUILTINS[0],
                refusal: GrantRefusal::Package {
                    name: name.to_owned(),
                    missing: PackageRefusal::Unnameable {
                        root: PathBuf::from(root),
                        why,
                    },
                },
            },
        );
        assert_eq!(loader.take_refused().needed, [], "{name}");
    }
}

/// A package the file accepts that wasn't installed as the run started and is
/// as it imports is told so, needing nothing more of the file; a kind its
/// entry doesn't accept is unaccepted, and needed, as for one that was. An
/// entry of its name for another copy says so only of what it accepts.
#[test]
fn a_package_installed_since_the_run_started_is_told_so() {
    let tree = tree();
    let stdout = "@fuzdev/gro/stdout.ts";
    let unaccepted = "isn't granted: gro.policy.json doesn't accept it";
    let late = loader(
        &tree,
        Some(accepting(vec![accepted("bar", Installed::Nowhere)])),
    );
    assert_refused(
        &late,
        BAR,
        STATIC,
        &bar(PackageRefusal::Late),
        "which package 'bar' isn't granted: gro.policy.json accepts it, but the package wasn't \
         installed when the run started",
    );
    assert_eq!(late.take_refused().needed, []);
    let error = late
        .resolve_reached(&tree, stdout, BAR, STATIC, false)
        .unwrap_err()
        .to_string();
    assert!(error.ends_with(&format!("'bar' {unaccepted}")), "{error}");
    assert_eq!(
        late.take_refused().needed,
        [needed("bar", Capability::Stdout)]
    );
    let elsewhere = Installed::At(PathBuf::from("/p/node_modules/other"));
    let loader = loader(&tree, Some(accepting(vec![accepted("bar", elsewhere)])));
    let error = loader
        .resolve_reached(&tree, stdout, BAR, STATIC, false)
        .unwrap_err()
        .to_string();
    assert!(error.ends_with(&format!("'bar' {unaccepted}")), "{error}");
}

/// A kind no package can be accepted is refused a package as such, whatever
/// the run grants it, accepted or not, needing nothing.
#[test]
fn a_kind_no_package_can_be_accepted_is_named() {
    for packages in [Vec::new(), vec![accepted("bar", at_bar())]] {
        let tree = tree();
        let loader = loader(&tree, Some(accepting(packages)));
        for kind in ["env", "spawn"] {
            let specifier = format!("@fuzdev/gro/{kind}.ts");
            let error = loader
                .resolve_reached(&tree, &specifier, BAR, STATIC, false)
                .unwrap_err()
                .to_string();
            assert_eq!(
                error,
                format!(
                    "cannot import '{specifier}' from {BAR}: it needs the grant '{kind}', which \
                     package 'bar' isn't granted: gro.policy.json can't accept '{kind}' for a \
                     package yet. Fix: hand the package what it needs from the project's code, or \
                     use a version of 'bar' that doesn't import it"
                )
            );
        }
        assert_eq!(loader.take_refused().needed, []);
    }
}

/// Under a command of Gro's, whose entry is generated, a package's refusal
/// ends with what the policy file accepts or can't, naming no Node gro to
/// run it on, where no acceptance would let its import through as well, in
/// a project and in Gro's own checkout alike; a project module's names none.
#[test]
fn a_package_s_refusal_under_a_command_names_no_node_gro() {
    let mut tree = tree();
    for (path, text) in [
        (
            "/p/node_modules/bar/node_modules/inner/package.json",
            r#"{"exports": "./i.mjs"}"#,
        ),
        ("/p/node_modules/bar/node_modules/inner/i.mjs", ""),
    ] {
        tree.files.insert(path, text);
    }
    let inner = "/p/node_modules/bar/node_modules/inner";
    let entry = Url::parse(crate::GENERATED_ENTRY_URL).unwrap();
    let env = "@fuzdev/gro/env.ts";
    for gro_checkout in [false, true] {
        let roots = || Roots::new(PathBuf::from("/p")).with_gro_checkout(gro_checkout);
        let generated = |authority| {
            let loader = Loader::generated(&entry, String::new(), roots(), Recording::Full)
                .with_authority(authority);
            // the entry imports the project's module, which imports the package
            for (specifier, importer) in [(MAIN, entry.as_str()), ("bar", MAIN)] {
                loader
                    .resolve_reached(&tree, specifier, importer, STATIC, false)
                    .unwrap();
            }
            loader
        };
        let loader = generated(granted());
        assert_refused(
            &loader,
            BAR,
            STATIC,
            &bar(PackageRefusal::Unaccepted { run: true }),
            "which package 'bar' isn't granted: gro.policy.json doesn't accept it",
        );
        // one no entry can name
        loader
            .resolve_reached(&tree, "inner", BAR, STATIC, false)
            .unwrap();
        assert_refused(
            &loader,
            &format!("file://{inner}/i.mjs"),
            STATIC,
            &GrantRefusal::Package {
                name: "inner".to_owned(),
                missing: PackageRefusal::Unnameable {
                    root: PathBuf::from(inner),
                    why: Unnameable::NotAtName,
                },
            },
            &format!(
                "which package 'inner' at {inner} isn't granted: gro.policy.json doesn't accept \
                 it, and {NOT_AT_NAME}"
            ),
        );
        let unacceptable = loader
            .resolve_reached(&tree, env, BAR, STATIC, false)
            .unwrap_err()
            .to_string();
        assert!(
            unacceptable.ends_with(
                "gro.policy.json can't accept 'env' for a package yet. Fix: hand the package what \
                 it needs from the project's code, or use a version of 'bar' that doesn't import \
                 it"
            ),
            "{unacceptable}"
        );
        let elsewhere = PathBuf::from("/p/node_modules/other");
        assert_refused(
            &generated(accepting(vec![accepted(
                "bar",
                Installed::At(elsewhere.clone()),
            )])),
            BAR,
            STATIC,
            &bar(PackageRefusal::OtherCopy {
                root: PathBuf::from("/p/node_modules/bar"),
                accepted: elsewhere,
            }),
            "which package 'bar' at /p/node_modules/bar isn't granted: gro.policy.json accepts \
             the one at /p/node_modules/other",
        );
        assert_refused(
            &generated(accepting(vec![accepted("bar", Installed::Nowhere)])),
            BAR,
            STATIC,
            &bar(PackageRefusal::Late),
            "which package 'bar' isn't granted: gro.policy.json accepts it, but the package \
             wasn't installed when the run started",
        );
        let project = generated(Authority::default())
            .resolve_reached(&tree, ARGS, MAIN, STATIC, false)
            .unwrap_err()
            .to_string();
        assert!(
            project.ends_with("which this run doesn't grant"),
            "{project}"
        );
    }
}

/// A package an entry accepts `fs`, imported as an instance of its own,
/// resolves to the instance the run declared for it, and with none declared
/// is refused, never given the row's namespace, whose handles act as the
/// project: the drift forced by a loader whose instances table lacks it.
#[test]
fn a_package_accepted_an_instance_with_none_declared_is_refused() {
    const FS: &str = "@fuzdev/gro/fs.ts";
    let tree = tree();
    let fs_row = BUILTINS
        .iter()
        .find(|builtin| builtin.specifier == FS)
        .unwrap();
    let authority = || {
        accepting(vec![AcceptedPackage {
            name: "bar".to_owned(),
            installed: at_bar(),
            accepted: AcceptedGrants {
                fs: Some(PackageFsGrant {
                    read: vec![".".to_owned()],
                    ..PackageFsGrant::default()
                }),
                ..AcceptedGrants::default()
            },
        }])
    };
    // the control: the declared instance
    let loader = loader(&tree, Some(authority()));
    let url = loader
        .resolve_reached(&tree, FS, BAR, STATIC, false)
        .unwrap();
    assert_eq!(url.as_str(), format!("{}?holder=1", fs_row.url));
    // the drift: the same authority, its instances table empty
    let loader = Loader {
        instances: Instances::default(),
        ..self::loader(&tree, Some(authority()))
    };
    let error = loader
        .resolve_reached(&tree, FS, BAR, STATIC, false)
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        format!(
            "cannot import '{FS}' from {BAR}: it needs the grant 'fs', which gro.policy.json \
             accepts for package 'bar', but the run started with no namespace of the package's \
             own to give it"
        )
    );
    let graph = graph(&loader);
    assert_failed(
        &graph,
        FS,
        &FailureReason::NotGranted {
            builtin: fs_row,
            refusal: bar(PackageRefusal::NoInstance),
        },
    );
    assert!(
        !graph
            .records()
            .values()
            .any(|record| matches!(record, Record::Builtin(_))),
        "the row's namespace was admitted"
    );
    assert_eq!(loader.take_refused().needed, []);
}
