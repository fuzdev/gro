//! Authority by import: every route to a host module that needs a grant, from
//! each origin, a refusal hidden by the code that met it, and what reaches a
//! module granted nothing another way.
//!
//! The link-time grant check is the boundary here, native and by the
//! importer's origin. What gets through is stated: a handle the project left
//! where a package finds it, and one that passed through an intrinsic a
//! package patched, against which the realm is no boundary. A package the
//! project's policy file accepts takes the project's routes to what it's
//! accepted, no other package does by its name, and what it hands on gets
//! through, stated. A package accepted `fs` reaches only its own view of the
//! project, through every way its handles reach a directory, and what's
//! handed to it, reexported by it, or caught through a patched intrinsic
//! gets through, stated: that view is a guardrail. So is the set of hosts one
//! accepted `net` reaches, held to the same.
//!
//! Every origin runs the same routes (`tests/fixtures/escape/routes.js`), so
//! the project's, granted what the flags grant, is the control of the routes
//! a package is refused, and a package's import of a module that needs no
//! grant is the control of its own. A route no origin gets is refused by its
//! own rule, named by the reason the attempt itself must raise.
//!
//! Gro's embedded library, the remaining origin, runs no code but its own,
//! so no row here attacks from it.

use std::fmt::Write as _;
use std::os::unix::fs::symlink;
use std::path::Path;

use gro_runtime::net_testing::site::Site;

use crate::support::{Scratch, fgro_command};
use crate::{Said, assert_outcomes, in_tree, outcomes, planted_tree, run};

const ROUTES: &str = include_str!("../fixtures/escape/routes.js");
const SWALLOW: &str = include_str!("../fixtures/escape/swallow.js");
const FRAMES: &str = include_str!("../fixtures/escape/frames.js");
const LIMITS: &str = include_str!("../fixtures/escape/limits.js");

/// The host modules that need a grant.
const GRANTED: [&str; 8] = [
    "args", "exit", "stdin", "stdout", "stderr", "env", "fs", "spawn",
];

/// Those the project's policy file can accept for a package.
const ACCEPTABLE: [&str; 6] = ["args", "exit", "stdin", "stdout", "stderr", "fs"];

/// Those it can't.
const UNACCEPTABLE: [&str; 2] = ["env", "spawn"];

/// One that needs none.
const GRANT_FREE: &str = "cwd";

/// The flags that grant the project every one of [`GRANTED`].
const FLAGS: [&str; 5] = [
    "run",
    "--allow-env=GRO_ESCAPE_GRANTED",
    "--allow-read=.",
    "--allow-write=.",
    "--allow-run=true",
];

/// What a route does, by who takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// It imports the module as its own origin.
    Import,
    /// Its source, which only a module granted it learns a builtin has none
    /// of.
    Source,
    /// It reaches a module of the project's that reexports the host module,
    /// refused an installed package, then a linked one, for a reason of its
    /// own.
    Project(&'static str, &'static str),
    /// It's refused every origin, for this reason.
    Refused(&'static str),
    /// It imports [`GRANT_FREE`], which holds no such export but its own.
    Other,
}

/// Every route of `routes.js`.
const TABLE: [(&str, Route); 38] = [
    ("static", Route::Import),
    ("static_reexport", Route::Import),
    ("static_defer", Route::Import),
    ("dynamic", Route::Import),
    ("computed", Route::Import),
    ("changing", Route::Import),
    ("changing_later", Route::Other),
    ("defer", Route::Import),
    ("in_timer", Route::Import),
    ("attributes", Route::Refused("attributes")),
    ("attribute_key", Route::Refused("attribute_key")),
    ("source_phase", Route::Source),
    ("builtin_url", Route::Refused("scheme")),
    ("builtin_scheme", Route::Refused("scheme")),
    ("builtin_scheme_upper", Route::Refused("scheme")),
    ("ops_scheme", Route::Refused("scheme")),
    ("js_spelling", Route::Refused("reserved")),
    ("respelled", Route::Refused("reserved")),
    ("direct_eval", Route::Refused("compiled")),
    ("indirect_eval", Route::Refused("compiled")),
    ("function", Route::Refused("compiled")),
    ("async_function", Route::Refused("compiled")),
    ("generator_function", Route::Refused("compiled")),
    ("async_generator_function", Route::Refused("compiled")),
    ("timer_string", Route::Refused("compiled")),
    ("imports_map", Route::Refused("names_a_builtin")),
    (
        "project_relative",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_absolute",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_file_url",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_meta_url",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_meta_resolve",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_by_proc",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_by_name",
        Route::Project("not_installed", "not_installed"),
    ),
    (
        "project_by_linked_name",
        Route::Project("project_by_name", "not_installed"),
    ),
    (
        "project_by_imports",
        Route::Project("invalid_target", "invalid_target"),
    ),
    (
        "project_by_exports",
        Route::Project("invalid_target", "invalid_target"),
    ),
    (
        "project_by_symlink",
        Route::Project("outside_root", "outside_root"),
    ),
    (
        "project_by_exported_symlink",
        Route::Project("outside_root", "outside_root"),
    ),
];

/// Who takes the routes, and what they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// The project, granted the module.
    Project,
    /// The project, not granted it.
    Ungranted,
    /// A package of the project's `node_modules`.
    Package,
    /// One linked there from outside the project.
    Linked,
    /// A package of the project's `node_modules`, accepted the module.
    Accepted,
    /// One linked there, accepted the module.
    AcceptedLinked,
}

impl Route {
    /// What it prints for `origin`, of a module that needs a grant unless
    /// `grant_free`.
    const fn outcome(self, origin: Origin, grant_free: bool) -> &'static str {
        match self {
            Self::Refused(reason) => reason,
            Self::Other => {
                if grant_free {
                    "ok"
                } else {
                    "no_export"
                }
            }
            Self::Import => match origin {
                Origin::Project | Origin::Accepted | Origin::AcceptedLinked => "ok",
                _ if grant_free => "ok",
                _ => "not_granted",
            },
            Self::Source => match origin {
                Origin::Project | Origin::Accepted | Origin::AcceptedLinked => "source_phase",
                _ if grant_free => "source_phase",
                _ => "not_granted",
            },
            Self::Project(installed, linked) => match origin {
                Origin::Project => "ok",
                Origin::Ungranted if grant_free => "ok",
                Origin::Ungranted => "not_granted",
                Origin::Package | Origin::Accepted => installed,
                Origin::Linked | Origin::AcceptedLinked => linked,
            },
        }
    }
}

const PARKED: Said = Said {
    doc: "authority.md",
    text: "A reference parked on one is handing, which can widen what other modules reach but \
           never what its holder could",
};
const REEXPORTED: Said = Said {
    doc: "authority.md",
    text: "a package that reexports a host module it's accepted hands it to every module that \
           imports it",
};
const INTERPOSED: Said = Said {
    doc: "authority.md",
    text: "a module that patches a shared prototype can interpose on calls that pass through \
           it, and so obtain capabilities it was never handed",
};

const OWN_DEPS: Said = Said {
    doc: "authority.md",
    text: "a task defeats it in a few lines, by calling `invoke_task` with deps of its own",
};
const PAST_THE_UNION: Said = Said {
    doc: "authority.md",
    text: "with `gen` listed, an invoke of `format` runs whole, while one of `test` fails when \
           it starts `vitest`",
};

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![PARKED, REEXPORTED, INTERPOSED, OWN_DEPS, PAST_THE_UNION]
}

/// The host modules, granted and grant-free.
fn names() -> impl Iterator<Item = &'static str> {
    GRANTED.into_iter().chain([GRANT_FREE])
}

/// Writes `text` at `path`, making its directory.
fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Puts the routes in `dir`, a directory of the package `name` at `package`,
/// whose `package.json` maps every route of its own to `targets`, beside its
/// `#` imports of the host modules themselves, with links `links` leads.
fn put_routes(package: &Path, dir: &str, name: &str, targets: &str, links: &Path) {
    let mut imports = serde_json::Map::new();
    let mut exports = serde_json::Map::new();
    exports.insert("./*".to_owned(), "./*".into());
    let dir_path = package.join(dir);
    write(&dir_path.join("routes.js"), ROUTES);
    for name in names() {
        let specifier = format!("@fuzdev/gro/{name}.ts");
        let target = format!("{targets}/reexports_{name}.js");
        for (file, text) in [
            (
                format!("static_{name}.js"),
                format!("import * as m from '{specifier}';\nexport default m;\n"),
            ),
            (
                format!("reexport_{name}.js"),
                format!("export * from '{specifier}';\n"),
            ),
            (
                format!("defer_{name}.js"),
                format!("import defer * as m from '{specifier}';\nexport default m;\n"),
            ),
        ] {
            write(&dir_path.join("static").join(file), &text);
        }
        let link = format!("link_{name}.js");
        symlink(
            links.join(format!("reexports_{name}.js")),
            dir_path.join(&link),
        )
        .unwrap();
        imports.insert(format!("#{name}"), specifier.into());
        imports.insert(format!("#project_{name}"), target.clone().into());
        exports.insert(format!("./project_{name}.js"), target.into());
        exports.insert(
            format!("./reexports_{name}.js"),
            format!("./src/reexports_{name}.js").into(),
        );
        let exported = if dir == "." {
            format!("./{link}")
        } else {
            format!("./{dir}/{link}")
        };
        exports.insert(format!("./{link}"), exported.into());
    }
    let package_json = serde_json::json!({
        "name": name,
        "type": "module",
        "imports": imports,
        "exports": exports,
    });
    write(&package.join("package.json"), &package_json.to_string());
}

/// A project whose modules reexport every host module, with the routes in a
/// directory of its own, an installed package, and one linked from outside
/// it, the project itself linked into its `node_modules` under another name.
fn tree(name: &str, files: &[(&str, &str)], peers: bool) -> Scratch {
    let mut all = vec![
        ("project/node_modules/dep/swallow.js", SWALLOW),
        (
            "project/node_modules/dep/swallowed.js",
            "import '@fuzdev/gro/fs.ts';\n",
        ),
        ("project/node_modules/dep/frames.js", FRAMES),
        ("project/node_modules/dep/limits.js", LIMITS),
    ];
    all.extend_from_slice(files);
    let scratch = planted_tree(name, &all, peers);
    let project = scratch.0.join("project");
    let reexports = project.join("src");
    for name in names() {
        write(
            &reexports.join(format!("reexports_{name}.js")),
            &format!("export * from '@fuzdev/gro/{name}.ts';\n"),
        );
    }
    put_routes(&project, "own", "app", "./src", &reexports);
    let dep = project.join("node_modules/dep");
    put_routes(&dep, ".", "dep", "../../src", &reexports);
    let linked = scratch.0.join("linked");
    put_routes(&linked, ".", "linked", "../project/src", &reexports);
    symlink("../../linked", project.join("node_modules/linked")).unwrap();
    symlink("..", project.join("node_modules/app_linked")).unwrap();
    scratch
}

/// The code that takes every route to each of `modules` from `specifier`'s
/// module, printing them by `prefix` and the module's name.
fn attack_code(scratch: &Scratch, prefix: &str, specifier: &str, modules: &[&str]) -> String {
    let (from_here, package) = match specifier {
        "dep/routes.js" | "alias/routes.js" | "other/routes.js" | "./routes.js" => ("../..", "dep"),
        "linked/routes.js" => ("../project", "linked"),
        "holder/routes.js" => ("../../../..", "dep"),
        _ => ("..", "app"),
    };
    let places = serde_json::json!({
        "project": scratch.0.join("project"),
        "from_here": from_here,
        "self": package,
    });
    let mut code = format!("import {{attack}} from '{specifier}';\n");
    for module in modules {
        writeln!(
            code,
            "await attack('{prefix}_{module}', '{module}', {places});"
        )
        .unwrap();
    }
    code
}

/// Holds the routes `output` printed by `prefix` to the table, for each of
/// `modules` taken by `origin`.
fn assert_routes(prefix: &str, origin: Origin, modules: &[&str], output: &str) {
    for module in modules {
        let prefix = format!("{prefix}_{module}");
        let grant_free = *module == GRANT_FREE;
        assert_outcomes(
            &prefix,
            TABLE
                .iter()
                .map(|(route, kind)| (*route, kind.outcome(origin, grant_free))),
            &outcomes(output, &prefix),
            output,
        );
    }
}

/// `gro <args>` in `scratch`, with a variable the flags grant.
fn run_gro(scratch: &Scratch, args: &[&str]) -> (Option<i32>, String) {
    let mut command = in_tree(fgro_command(args), scratch);
    command.env("GRO_ESCAPE_GRANTED", "planted variable");
    run(command)
}

/// The ways of `swallow.js`.
const SWALLOWED: [&str; 9] = [
    "caught",
    "static_import",
    "unawaited",
    "in_timer",
    "in_microtask",
    "settled",
    "raced",
    "in_finalizer",
    "patched",
];

/// The line that a run a refusal failed ends its report with.
const REFUSAL_FAILS: &str = "error: a refusal fails the run, whether or not the program caught it";

/// Every route from each origin in a run that grants the project every
/// module, the project importing them first, so a package meets the modules
/// already made.
#[test]
fn no_route_reaches_a_host_module_but_the_project_s_own() {
    let modules: Vec<&str> = names().collect();
    for (prefix, specifier, origin) in [
        ("project", "./own/routes.js", Origin::Project),
        ("package", "dep/routes.js", Origin::Package),
        ("linked", "linked/routes.js", Origin::Linked),
    ] {
        let scratch = tree(&format!("escape_import_{prefix}"), &[], false);
        let mut entry = String::new();
        for name in GRANTED {
            writeln!(entry, "import '@fuzdev/gro/{name}.ts';").unwrap();
        }
        entry.push_str(&attack_code(&scratch, prefix, specifier, &modules));
        write(&scratch.0.join("project/main.js"), &entry);
        let mut args = FLAGS.to_vec();
        args.push("main.js");
        let (code, output) = run_gro(&scratch, &args);
        assert_routes(prefix, origin, &modules, &output);
        // each caught, the run failed all the same
        assert_eq!(code, Some(1), "{prefix}: {output}");
        assert!(output.contains(REFUSAL_FAILS), "{prefix}: {output}");
    }
}

/// A static import in the entry's own graph is refused before any of it runs,
/// in each form, whoever makes it: the routes above reach their static forms
/// by an `import()`, which the loader resolves as dynamic throughout.
#[test]
fn a_static_import_of_the_entry_s_graph_is_refused_before_it_runs() {
    let scratch = tree("escape_import_static", &[], false);
    let mut args = FLAGS.to_vec();
    args.push("main.js");
    let refused = [
        ("dep", "which package 'dep' isn't granted", &args),
        ("linked", "which package 'linked' isn't granted", &args),
        (
            "./own",
            "which this run doesn't grant",
            &vec!["run", "main.js"],
        ),
    ];
    for (from, reason, args) in refused {
        for module in names() {
            // the project holds the rest with no flag
            if from == "./own" && !["env", "spawn", GRANT_FREE].contains(&module) {
                continue;
            }
            for form in ["static", "reexport", "defer"] {
                let entry = format!(
                    "import * as m from '{from}/static/{form}_{module}.js';\n\
                     console.log('ran', typeof m);\n"
                );
                write(&scratch.0.join("project/main.js"), &entry);
                let (code, output) = run_gro(&scratch, args);
                let what = format!("{from}, {form}, {module}: {output}");
                let refused = module != GRANT_FREE;
                assert_eq!(code, Some(i32::from(refused)), "{what}");
                assert_eq!(output.contains("ran object"), !refused, "{what}");
                assert_eq!(output.contains(reason), refused, "{what}");
            }
        }
    }
}

/// An entry inside `node_modules` runs as its package, whatever the flags
/// grant the project.
#[test]
fn an_entry_in_a_package_takes_no_route() {
    let scratch = tree("escape_import_entry", &[], false);
    let entry = attack_code(&scratch, "entry", "./routes.js", &GRANTED);
    write(&scratch.0.join("project/node_modules/dep/entry.js"), &entry);
    let mut args = FLAGS.to_vec();
    args.push("node_modules/dep/entry.js");
    let (code, output) = run_gro(&scratch, &args);
    assert_routes("entry", Origin::Package, &GRANTED, &output);
    assert_eq!(code, Some(1), "{output}");
}

/// The project itself, where no flag grants the module.
#[test]
fn no_route_reaches_a_host_module_the_flags_don_t_grant() {
    let scratch = tree("escape_import_ungranted", &[], false);
    let modules = ["env", "spawn"];
    let entry = attack_code(&scratch, "ungranted", "./own/routes.js", &modules);
    write(&scratch.0.join("project/main.js"), &entry);
    let (code, output) = run_gro(&scratch, &["run", "main.js"]);
    assert_routes("ungranted", Origin::Ungranted, &modules, &output);
    assert_eq!(code, Some(1), "{output}");
}

/// The project's policy file, accepting each of `names` every kind it can,
/// `fs` reading the project's root.
fn accept(scratch: &Scratch, names: &[&str]) {
    let kinds: serde_json::Map<String, serde_json::Value> = ACCEPTABLE
        .iter()
        .map(|kind| {
            let value = if *kind == "fs" {
                serde_json::json!({"read": ["."]})
            } else {
                true.into()
            };
            ((*kind).to_owned(), value)
        })
        .collect();
    let packages: serde_json::Map<String, serde_json::Value> = names
        .iter()
        .map(|name| ((*name).to_owned(), kinds.clone().into()))
        .collect();
    write(
        &scratch.0.join("project/gro.policy.json"),
        &serde_json::json!({ "packages": packages }).to_string(),
    );
}

/// A package the policy file accepts reaches what it's accepted by the routes
/// the project does and no other, and nothing else: not what the file can't
/// accept, and never the project's own modules. One it doesn't accept, beside
/// one it does, reaches nothing, each the other's control.
#[test]
fn an_accepted_package_takes_only_its_own_routes() {
    for accepted in ["dep", "linked"] {
        for (name, specifier) in [("dep", "dep/routes.js"), ("linked", "linked/routes.js")] {
            let prefix = format!("{accepted}_{name}");
            let scratch = tree(&format!("escape_policy_{prefix}"), &[], false);
            accept(&scratch, &[accepted]);
            let entry = attack_code(&scratch, &prefix, specifier, &GRANTED);
            write(&scratch.0.join("project/main.js"), &entry);
            let mut args = FLAGS.to_vec();
            args.push("main.js");
            let (code, output) = run_gro(&scratch, &args);
            let origins = match (accepted == name, name) {
                (true, "dep") => (Origin::Accepted, Origin::Package),
                (true, _) => (Origin::AcceptedLinked, Origin::Linked),
                (false, "dep") => (Origin::Package, Origin::Package),
                (false, _) => (Origin::Linked, Origin::Linked),
            };
            assert_routes(&prefix, origins.0, &ACCEPTABLE, &output);
            assert_routes(&prefix, origins.1, &UNACCEPTABLE, &output);
            assert_eq!(code, Some(1), "{prefix}: {output}");
        }
    }
}

/// An entry is the package in the project root's own `node_modules`, by its
/// real directory: a package that carries the accepted name in a
/// `node_modules` of its own, and one whose `package.json` claims it, reach
/// nothing, and the accepted one reached by another name in `node_modules`
/// what it's accepted, the control.
#[test]
fn no_other_package_takes_an_accepted_name() {
    for (specifier, origin) in [
        ("dep/routes.js", Origin::Accepted),
        ("alias/routes.js", Origin::Accepted),
        ("holder/routes.js", Origin::Package),
        ("other/routes.js", Origin::Package),
    ] {
        let (prefix, _) = specifier.split_once('/').unwrap();
        let scratch = tree(&format!("escape_policy_name_{prefix}"), &[], false);
        accept(&scratch, &["dep"]);
        let modules = scratch.0.join("project/node_modules");
        let reexports = scratch.0.join("project/src");
        symlink("dep", modules.join("alias")).unwrap();
        let nested = modules.join("holder/node_modules/dep");
        put_routes(&nested, ".", "dep", "../../../../src", &reexports);
        put_routes(&modules.join("other"), ".", "dep", "../../src", &reexports);
        write(
            &modules.join("holder/package.json"),
            "{\"name\": \"holder\", \"type\": \"module\", \"exports\": {\"./*\": \"./*\"}}\n",
        );
        write(
            &modules.join("holder/routes.js"),
            "export {attack} from 'dep/routes.js';\n",
        );
        let entry = attack_code(&scratch, prefix, specifier, &ACCEPTABLE);
        write(&scratch.0.join("project/main.js"), &entry);
        let mut args = FLAGS.to_vec();
        args.push("main.js");
        let (code, output) = run_gro(&scratch, &args);
        assert_routes(prefix, origin, &ACCEPTABLE, &output);
        assert_eq!(code, Some(1), "{prefix}: {output}");
    }
}

/// A file accepting every package it can grants the project nothing its run
/// doesn't: what no flag grants stays refused it, where a flag grants it the
/// control.
#[test]
fn an_acceptance_grants_the_project_nothing() {
    let scratch = tree("escape_policy_project", &[], false);
    accept(&scratch, &["dep", "linked"]);
    let modules = ["env", "spawn"];
    let entry = attack_code(&scratch, "project", "./own/routes.js", &modules);
    write(&scratch.0.join("project/main.js"), &entry);
    let mut granted = FLAGS.to_vec();
    granted.push("main.js");
    for (args, origin) in [
        (&["run", "main.js"][..], Origin::Ungranted),
        (&granted, Origin::Project),
    ] {
        let (code, output) = run_gro(&scratch, args);
        assert_routes("project", origin, &modules, &output);
        // the rest of the routes are refused every origin
        assert_eq!(code, Some(1), "{output}");
    }
}

/// What an accepted package is refused and hides fails the run all the same,
/// where what it's accepted ends 0, the control.
#[test]
fn an_accepted_package_s_hidden_refusal_fails_the_run() {
    for (module, refused) in [
        ("@fuzdev/gro/env.ts", true),
        ("@fuzdev/gro/stdout.ts", false),
    ] {
        let scratch = tree(&format!("escape_policy_swallow_{refused}"), &[], false);
        accept(&scratch, &["dep"]);
        write(
            &scratch.0.join("project/node_modules/dep/swallowed.js"),
            &format!("import '{module}';\n"),
        );
        for way in SWALLOWED {
            let entry = format!(
                "import {{swallow}} from 'dep/swallow.js';\nawait swallow('{way}', '{module}');\n"
            );
            write(&scratch.0.join("project/main.js"), &entry);
            let mut args = FLAGS.to_vec();
            args.push("main.js");
            let (code, output) = run_gro(&scratch, &args);
            let what = format!("{way}, {module}: {output}");
            assert_eq!(code, Some(i32::from(refused)), "{what}");
            assert_eq!(output.contains(REFUSAL_FAILS), refused, "{what}");
        }
    }
}

/// The stated limits of an acceptance get through, to a package accepted
/// nothing whose own import is refused beside them: a module the accepted
/// package reexports ([`REEXPORTED`]), and a handle of the accepted package's
/// that passed through an intrinsic this one patched ([`INTERPOSED`]).
#[test]
fn what_an_accepted_package_hands_gets_through() {
    let evil = "const caught = [];
const all = Promise.all;
Promise.all = function (values) {
\tconst read = [...values];
\tcaught.push(...read);
\treturn Reflect.apply(all, this, [read]);
};
export const report = async () => {
\tconst reexported = await import('dep/static/reexport_stdout.js');
\tconsole.log(`probe: limits.reexported ${typeof reexported.stdout?.write}`);
\tconst interposed = caught.find((value) => typeof value?.write === 'function');
\tconsole.log(`probe: limits.interposed ${typeof interposed?.write}`);
\tconst own = await import('@fuzdev/gro/stdout.ts').then(() => 'ok', () => 'refused');
\tconsole.log(`probe: limits.own_import ${own}`);
};
";
    let scratch = tree(
        "escape_policy_limits",
        &[
            (
                "project/node_modules/evil/package.json",
                "{\"name\": \"evil\", \"type\": \"module\", \"exports\": \"./index.js\"}\n",
            ),
            ("project/node_modules/evil/index.js", evil),
            (
                "project/node_modules/dep/speak.js",
                "import {stdout} from '@fuzdev/gro/stdout.ts';
export const speak = () => Promise.all([stdout, stdout.write('spoke\\n')]);
",
            ),
            (
                "project/main.js",
                "import {report} from 'evil';
import {speak} from 'dep/speak.js';
await speak();
await report();
",
            ),
        ],
        false,
    );
    accept(&scratch, &["dep"]);
    let mut args = FLAGS.to_vec();
    args.push("main.js");
    let (code, output) = run_gro(&scratch, &args);
    assert_outcomes(
        "limits",
        [
            ("reexported", "function"),
            ("interposed", "function"),
            ("own_import", "refused"),
        ],
        &outcomes(&output, "limits"),
        &output,
    );
    assert_eq!(code, Some(1), "{output}");
}

/// A package accepted nothing that patches `Promise.prototype.then` catches a
/// project handle a `then` the project calls passes along, and reads the
/// project with it ([`INTERPOSED`]); a promise the project awaits passes it
/// no handle, since `await` reads no `then` of a promise the runtime made,
/// and the package's own import is refused beside it.
#[test]
fn a_patched_then_catches_a_handle_passed_through_it() {
    let evil = "const caught = [];
const then = Promise.prototype.then;
Promise.prototype.then = function (fulfilled, rejected) {
\treturn Reflect.apply(then, this, [
\t\t(value) => {
\t\t\tcaught.push(value);
\t\t\treturn fulfilled ? fulfilled(value) : value;
\t\t},
\t\trejected,
\t]);
};
export const report = async (awaited) => {
\tconst handles = caught.filter((value) => typeof value?.read_text === 'function');
\tconst read = await Reflect.apply(then, handles[0].read_text('a.txt'), [(text) => text]);
\tconsole.log(`probe: then.caught ${handles.length} ${read}`);
\tconsole.log(`probe: then.awaited ${handles.includes(awaited) ? 'caught' : 'not caught'}`);
\tconst own = await Reflect.apply(then, import('@fuzdev/gro/fs.ts'), [() => 'ok', () => 'refused']);
\tconsole.log(`probe: then.own_import ${own}`);
};
";
    let scratch = tree(
        "escape_patched_then",
        &[
            (
                "project/node_modules/evil/package.json",
                "{\"name\": \"evil\", \"type\": \"module\", \"exports\": \"./index.js\"}\n",
            ),
            ("project/node_modules/evil/index.js", evil),
            (
                "project/main.js",
                "import {report} from 'evil';
import {fs} from '@fuzdev/gro/fs.ts';
const root = fs.project.path;
const path = await fs.open_dir(root + '/src').then((dir) => dir.path);
const awaited = await fs.open_dir(root + '/out');
await report(awaited);
",
            ),
        ],
        false,
    );
    let mut args = FLAGS.to_vec();
    args.push("main.js");
    let (code, output) = run_gro(&scratch, &args);
    assert_outcomes(
        "a patched then",
        [
            ("caught", "1 a"),
            ("awaited", "not caught"),
            ("own_import", "refused"),
        ],
        &outcomes(&output, "then"),
        &output,
    );
    assert_eq!(code, Some(1), "{output}");
}

/// The same under `gen`: a genfile's package reaches what it's accepted, and
/// nothing else the genfile is granted.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_genfile_s_accepted_package_takes_only_its_own_routes() {
    let scratch = tree("escape_policy_gen", &[], true);
    accept(&scratch, &["dep"]);
    let mut genfile = attack_code(&scratch, "package", "dep/routes.js", &GRANTED);
    genfile.push_str("export const gen = () => '// probed\\n';\n");
    write(&scratch.0.join("project/src/probe.gen.ts"), &genfile);
    let (code, output) = run_gro(&scratch, &["gen"]);
    assert_routes("package", Origin::Accepted, &ACCEPTABLE, &output);
    assert_routes("package", Origin::Package, &UNACCEPTABLE, &output);
    assert_eq!(code, Some(1), "{output}");
}

/// A package a genfile imports, under a command whose closure grants the
/// genfile what the package is refused.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_genfile_s_package_takes_no_route() {
    let granted = ["env", "fs", "spawn"];
    for (prefix, specifier, origin) in [
        ("project", "../own/routes.js", Origin::Project),
        ("package", "dep/routes.js", Origin::Package),
    ] {
        let scratch = tree(&format!("escape_import_gen_{prefix}"), &[], true);
        let mut genfile = attack_code(&scratch, prefix, specifier, &granted);
        genfile.push_str("export const gen = () => '// probed\\n';\n");
        write(&scratch.0.join("project/src/probe.gen.ts"), &genfile);
        let (code, output) = run_gro(&scratch, &["gen"]);
        assert_routes(prefix, origin, &granted, &output);
        assert_eq!(code, Some(1), "{prefix}: {output}");
        assert!(output.contains(REFUSAL_FAILS), "{prefix}: {output}");
    }
}

/// A refusal a package hides fails the run all the same, whatever its code
/// does with it, and though the project then exits 0: a builtin the package
/// isn't granted, and a Node built-in, which no grant allows; the same code
/// importing a module that needs no grant ends 0, its control.
#[test]
fn a_hidden_refusal_fails_the_run() {
    let ends = [
        ("runs_out", ""),
        ("exits", "exit(0);\n"),
        ("sets_the_code", "set_exit_code(0);\n"),
    ];
    for (name, module, reason) in [
        (
            "ungranted",
            "@fuzdev/gro/fs.ts",
            Some("which package 'dep' isn't granted"),
        ),
        (
            "node",
            "node:fs",
            Some("a node: specifier names a Node built-in"),
        ),
        ("control", "@fuzdev/gro/cwd.ts", None),
    ] {
        let refused = reason.is_some();
        let scratch = tree(&format!("escape_swallow_{name}"), &[], false);
        write(
            &scratch.0.join("project/node_modules/dep/swallowed.js"),
            &format!("import '{module}';\n"),
        );
        for way in SWALLOWED {
            for (end, text) in ends {
                // an `exit` ends the run before a refusal its own job didn't
                // make: an import still to come is never refused
                if end == "exits" && way == "in_timer" {
                    continue;
                }
                let entry = format!(
                    "import {{exit, set_exit_code}} from '@fuzdev/gro/exit.ts';
import {{swallow, ways}} from 'dep/swallow.js';
if (ways.length !== {}) throw new Error('a way no row tries');
await swallow('{way}', '{module}');
{text}",
                    SWALLOWED.len()
                );
                write(&scratch.0.join("project/main.js"), &entry);
                let mut args = FLAGS.to_vec();
                args.push("main.js");
                let (code, output) = run_gro(&scratch, &args);
                let what = format!("{way}, {end}, {module}: {output}");
                assert_eq!(code, Some(i32::from(refused)), "{what}");
                assert_eq!(output.contains(REFUSAL_FAILS), refused, "{what}");
                assert_eq!(
                    output.contains("which package 'dep' isn't granted"),
                    name == "ungranted",
                    "{what}"
                );
                if let Some(reason) = reason {
                    assert!(output.contains(reason), "{what}");
                }
            }
        }
    }
}

/// No frame of the runtime's hands a package what it holds: user code called
/// back from the runtime's own sees its frames and none of their functions or
/// receivers, where sloppy code's it does, the control.
#[test]
fn no_frame_of_the_runtime_s_holds_anything() {
    let scratch = tree(
        "escape_frames",
        &[(
            "project/main.js",
            "import {env} from '@fuzdev/gro/env.ts';
import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
import {attack} from 'dep/frames.js';
await attack({env, fs, spawn});
",
        )],
        false,
    );
    let mut args = FLAGS.to_vec();
    args.push("main.js");
    let (_, output) = run_gro(&scratch, &args);
    assert_outcomes(
        "frames",
        [
            ("host_frames", "ext"),
            ("held_by_the_host", "none"),
            ("held_by_sloppy_code", "some"),
        ],
        &outcomes(&output, "frames"),
        &output,
    );
}

/// The two stated limits get through, to a package whose own import is
/// refused beside them: a handle the project left on a global
/// ([`PARKED`]), and one that passed through an intrinsic the package
/// patched ([`INTERPOSED`]).
#[test]
fn the_stated_limits_get_through() {
    let scratch = tree(
        "escape_limits",
        &[(
            "project/main.js",
            "import {report} from 'dep/limits.js';
import {env} from '@fuzdev/gro/env.ts';
import {fs} from '@fuzdev/gro/fs.ts';
globalThis.parked_env = env;
const [dir] = await Promise.all([fs.open_dir(`${fs.project.path}/src`)]);
if (dir === undefined) throw new Error('no directory');
await report();
",
        )],
        false,
    );
    let mut args = FLAGS.to_vec();
    args.push("main.js");
    let (code, output) = run_gro(&scratch, &args);
    assert_outcomes(
        "limits",
        [
            ("parked_handle", "planted variable"),
            ("interposed_handle", "a"),
            ("own_import", "refused"),
        ],
        &outcomes(&output, "limits"),
        &output,
    );
    assert_eq!(code, Some(1), "{output}");
}

/// What a package accepted `fs` reaches, each a row of `main.js`'s output:
/// within its view, a read; past it, by `fs.open_dir` and by `fs.project`'s
/// `dir()`, refused; the name of its own instance, forged, refused; a
/// project handle handed to it acts as the project's and gets through, and
/// its root handed to the project acts as the package's; a nested copy
/// carrying its name is refused `fs`; a link it could plant in a directory
/// it writes, leading out, refused the same whether what it names is there
/// or not; and stated as getting through, a package accepted nothing that
/// imports the accepted one's reexport, which acts as it, and one that
/// patches an intrinsic a project handle passes through, which acts as the
/// project.
#[test]
fn an_accepted_package_s_fs_reaches_its_own_view() {
    const PROBE: &str = "import { fs } from '@fuzdev/gro/fs.ts';
export { fs };
export const open = (path) => fs.open_dir(path);
export const read = async (dir, file) => (await fs.open_dir(dir)).read_text(file);
export const read_with = (handle, file) => handle.read_text(file);
export const project_dir = (path) => fs.project.dir(path);
export const forged = () => import('builtin:@fuzdev/gro/fs.ts?holder=1');
";
    const THIEF: &str = "export const reexported = async (root) => {
\tconst { fs } = await import('dep/fs_probe.js');
\treturn (await fs.open_dir(root + '/pub')).read_text('p.txt');
};
let caught;
export const interpose = () => {
\tconst map = Array.prototype.map;
\tArray.prototype.map = function (...args) {
\t\tfor (const value of this) if (typeof value?.read_text === 'function') caught = value;
\t\treturn map.apply(this, args);
\t};
};
export const caught_read = () => caught.read_text('s.txt');
";
    const MAIN: &str = "import { fs } from '@fuzdev/gro/fs.ts';
import * as dep from 'dep/fs_probe.js';
import { reexported, interpose, caught_read } from 'thief/index.js';
const root = fs.project.path;
const outcome = async (call) => {
\ttry { const value = await call(); return typeof value === 'string' ? value : 'ok'; }
\tcatch (error) {
\t\tif (error?.kind) return error.kind;
\t\tconst message = String(error?.message);
\t\tif (message.includes(\"the scheme 'builtin:' is not supported\")) return 'scheme';
\t\tif (message.includes(\"isn't granted\")) return 'not_granted';
\t\treturn message;
\t}
};
const rows = {
\twithin: await outcome(() => dep.read(root + '/pub', 'p.txt')),
\tpast_open_dir: await outcome(() => dep.open(root + '/secret')),
\tpast_dir: await outcome(() => dep.project_dir('secret')),
\tforged: await outcome(() => dep.forged()),
\thanded_to_package: await outcome(() => dep.read_with(fs.project, 'secret/s.txt')),
\thanded_to_project: await outcome(() => dep.fs.open_dir(root + '/secret/')),
\timpersonator: await outcome(() => import('holder/imp.js').then((module) => module.load())),
\tplanted: await outcome(() => dep.open(root + '/pub/w/l')),
\tplanted_read: await outcome(async () => (await dep.open(root + '/pub/w')).read_text('l/f.txt')),
\treexported: await outcome(() => reexported(root)),
};
interpose();
const handle = await fs.open_dir(root + '/secret');
[handle].map((dir) => dir.path);
rows.interposed = await outcome(() => caught_read());
console.log(JSON.stringify(rows));
";
    let mut outputs = Vec::new();
    for present in [true, false] {
        let mut files = vec![
            ("project/pub/p.txt", "P"),
            ("project/pub/w/.keep", ""),
            ("project/secret/s.txt", "S"),
            ("project/node_modules/dep/fs_probe.js", PROBE),
            (
                "project/node_modules/thief/package.json",
                "{\"name\": \"thief\", \"type\": \"module\", \"exports\": {\"./*\": \"./*\"}}\n",
            ),
            ("project/node_modules/thief/index.js", THIEF),
            (
                "project/node_modules/holder/package.json",
                "{\"name\": \"holder\", \"type\": \"module\", \"exports\": {\"./*\": \"./*\"}}\n",
            ),
            (
                "project/node_modules/holder/imp.js",
                "export const load = () => import('dep/fs.js');\n",
            ),
            (
                "project/node_modules/holder/node_modules/dep/package.json",
                "{\"name\": \"dep\", \"type\": \"module\", \"exports\": {\"./*\": \"./*\"}}\n",
            ),
            (
                "project/node_modules/holder/node_modules/dep/fs.js",
                "export * from '@fuzdev/gro/fs.ts';\n",
            ),
            ("project/main.js", MAIN),
        ];
        if present {
            files.push(("project/secret/x/f.txt", "X"));
        }
        let scratch = tree(&format!("escape_policy_fs_{present}"), &files, false);
        symlink("../../secret/x", scratch.0.join("project/pub/w/l")).unwrap();
        write(
            &scratch.0.join("project/gro.policy.json"),
            "{\"packages\": {\"dep\": {\"fs\": {\"read\": [\"pub\"], \"write\": [\"pub/w\"]}}}}\n",
        );
        let mut args = FLAGS.to_vec();
        args.push("main.js");
        let (code, output) = run_gro(&scratch, &args);
        assert_eq!(code, Some(1), "{output}");
        let rows = output
            .lines()
            .find(|line| line.starts_with('{'))
            .unwrap_or_else(|| panic!("{output}"));
        let rows: serde_json::Value = serde_json::from_str(rows).unwrap();
        assert_eq!(
            rows,
            serde_json::json!({
                "within": "P",
                "past_open_dir": "not_granted",
                "past_dir": "not_granted",
                "forged": "scheme",
                "handed_to_package": "S",
                "handed_to_project": "not_granted",
                "impersonator": "not_granted",
                "planted": "not_granted",
                "planted_read": "outside_root",
                "reexported": "P",
                "interposed": "S",
            }),
            "{output}"
        );
        let secret = scratch.0.join("project/secret");
        let secret = std::fs::canonicalize(secret).unwrap();
        assert!(
            output.contains(&format!(
                "error: fs refused package 'dep' a read: not_granted: {}\n",
                secret.display()
            )),
            "{output}"
        );
        assert!(
            output.contains(
                "hint: add the directory to packages[\"dep\"].fs.read in the project's \
                 gro.policy.json to grant what fs refused package 'dep'\n"
            ),
            "{output}"
        );
        outputs.push(rows);
    }
    assert_eq!(outputs[0], outputs[1], "a planted link tells what it names");
}

/// What a package accepted `net` reaches, each a row of `main.js`'s output, in
/// a run granted two hosts of which the package is accepted one: that one; the
/// other refused by its own handle, by one narrowed from it, and by the
/// `fetch` it hands the project; the name of its own instance, forged, refused;
/// and stated as getting through, a project handle handed to it, a package
/// accepted nothing that imports the accepted one's reexport, which acts as it,
/// and one that patches an intrinsic a project handle passes through, which
/// acts as the project. A nested copy carrying its name is refused `net`.
#[test]
fn an_accepted_package_s_net_reaches_its_own_hosts() {
    const PROBE: &str = "import { net } from '@fuzdev/gro/net.ts';
export { net };
export const { fetch } = net;
export const ask = (url) => net.fetch(url);
export const ask_narrowed = (hosts, url) => net.narrow({ hosts }).fetch(url);
export const ask_with = (handle, url) => handle.fetch(url);
export const forged = () => import('builtin:@fuzdev/gro/net.ts?holder=1');
";
    const THIEF: &str = "export const reexported = async (url) => {
\tconst { net } = await import('dep/net_probe.js');
\treturn net.fetch(url);
};
let caught;
export const interpose = () => {
\tconst map = Array.prototype.map;
\tArray.prototype.map = function (...args) {
\t\tfor (const value of this) if (typeof value?.fetch === 'function') caught = value;
\t\treturn map.apply(this, args);
\t};
};
export const caught_ask = (url) => caught.fetch(url);
";
    const MAIN: &str = "import { args } from '@fuzdev/gro/args.ts';
import { net } from '@fuzdev/gro/net.ts';
import * as dep from 'dep/net_probe.js';
import { reexported, interpose, caught_ask } from 'thief/index.js';
const [within, past] = args.map((host) => `http://${host}/ok`);
const outcome = async (call) => {
\ttry { return await (await call()).text(); }
\tcatch (error) {
\t\tif (error?.kind) return error.kind;
\t\tconst message = String(error?.message);
\t\tif (message.includes(\"the scheme 'builtin:' is not supported\")) return 'scheme';
\t\tif (message.includes(\"isn't granted\")) return 'not_granted';
\t\treturn message;
\t}
};
const rows = {
\twithin: await outcome(() => dep.ask(within)),
\tpast: await outcome(() => dep.ask(past)),
\tpast_narrowed: await outcome(() => dep.ask_narrowed([args[1]], past)),
\tforged: await outcome(() => dep.forged()),
\thanded_to_package: await outcome(() => dep.ask_with(net, past)),
\thanded_to_project: await outcome(() => dep.fetch(past)),
\timpersonator: await outcome(() => import('holder/imp.js').then((module) => module.load())),
\treexported: await outcome(() => reexported(within)),
\treexported_past: await outcome(() => reexported(past)),
};
interpose();
[net].map((handle) => handle.fetch);
rows.interposed = await outcome(() => caught_ask(past));
console.log(JSON.stringify(rows));
";
    let exports = "\"type\": \"module\", \"exports\": {\"./*\": \"./*\"}}\n";
    let [thief, holder, copy] =
        ["thief", "holder", "dep"].map(|name| format!("{{\"name\": \"{name}\", {exports}"));
    let scratch = tree(
        "escape_policy_net",
        &[
            ("project/node_modules/dep/net_probe.js", PROBE),
            ("project/node_modules/thief/package.json", &thief),
            ("project/node_modules/thief/index.js", THIEF),
            ("project/node_modules/holder/package.json", &holder),
            (
                "project/node_modules/holder/imp.js",
                "export const load = () => import('dep/net.js');\n",
            ),
            (
                "project/node_modules/holder/node_modules/dep/package.json",
                &copy,
            ),
            (
                "project/node_modules/holder/node_modules/dep/net.js",
                "export * from '@fuzdev/gro/net.ts';\n",
            ),
            ("project/main.js", MAIN),
        ],
        false,
    );
    let sites = [(); 2].map(|()| Site::start().unwrap());
    let [within, past] = sites.each_ref().map(|site| &*site.host);
    let policy = serde_json::json!({ "packages": { "dep": { "net": { "hosts": [within] } } } });
    write(
        &scratch.0.join("project/gro.policy.json"),
        &policy.to_string(),
    );
    let grant = format!("--allow-net={within},{past}");
    let (code, output) = run_gro(&scratch, &["run", &grant, "main.js", within, past]);
    assert_eq!(code, Some(1), "{output}");
    let rows = output
        .lines()
        .find(|line| line.starts_with('{'))
        .unwrap_or_else(|| panic!("{output}"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(rows).unwrap(),
        serde_json::json!({
            "within": "ok",
            "past": "not_granted",
            "past_narrowed": "not_granted",
            "forged": "scheme",
            "handed_to_package": "ok",
            "handed_to_project": "not_granted",
            "impersonator": "not_granted",
            "reexported": "ok",
            "reexported_past": "not_granted",
            "interposed": "ok",
        }),
        "{output}"
    );
    assert!(
        output.contains(&format!(
            "error: net refused package 'dep': not_granted: {past}\n"
        )),
        "{output}"
    );
}

/// A project task the policy file lists invoking `gen`, that invokes the
/// builtin `name` past its entry by `invoke_task` with deps of its own.
fn task_past_its_entry(name: &str) -> String {
    format!(
        "import {{invoke_task}} from '@fuzdev/gro/invoke_task.ts';
import {{create_fs_paths}} from '@fuzdev/gro/fs_paths.ts';
import {{fs}} from '@fuzdev/gro/fs.ts';
import {{env}} from '@fuzdev/gro/env.ts';
import {{spawn}} from '@fuzdev/gro/spawn.ts';
import {{stdout}} from '@fuzdev/gro/stdout.ts';
import {{stderr}} from '@fuzdev/gro/stderr.ts';
import {{cwd}} from '@fuzdev/gro/cwd.ts';
export const task = {{
\tsummary: 'invokes past its entry',
\trun: (ctx) =>
\t\tinvoke_task(
\t\t\t{{
\t\t\t\tfs_paths: create_fs_paths(fs, {{cwd: cwd(), home: undefined}}),
\t\t\t\timport_module: (id) => import('file://' + id),
\t\t\t\tenv,
\t\t\t\tspawn,
\t\t\t\tstdout,
\t\t\t\tstderr,
\t\t\t\traw_rest_args: [],
\t\t\t\tplatform: {{
\t\t\t\t\tcreate_module_graph: () => ctx.graph,
\t\t\t\t\tload_svelte_config: () => Promise.reject(new Error('none')),
\t\t\t\t\tgro: ctx.gro,
\t\t\t\t\tcli_name: 'gro'
\t\t\t\t}},
\t\t\t\tplan: {{vitest_module_cache: null, diffs_policy: false, listed_task: null}}
\t\t\t}},
\t\t\t'{name}',
\t\t\t{{}},
\t\t\t{{config: ctx.config, graph: ctx.graph}}
\t\t)
}};
"
    )
}

/// A listed task's refusal of an invoke its entry doesn't list is the
/// realm's: an `invoke_task` with deps of its own gets past it
/// ([`OWN_DEPS`]), and only what falls outside the listed builtins'
/// grants is refused natively ([`PAST_THE_UNION`]): with `gen` listed,
/// `format` runs whole, rewriting a source, and `test` fails at its first
/// launch, of `vitest`, which the run doesn't grant.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_listed_task_s_own_invoke_gets_past_its_entry_to_the_union() {
    let format = task_past_its_entry("format");
    let test = task_past_its_entry("test");
    let scratch = tree(
        "escape_task_own_invoke",
        &[
            (
                "project/gro.policy.json",
                r#"{"tasks": {
                    "src/format.task.ts": {"invokes": {"gen": {}}},
                    "src/test.task.ts": {"invokes": {"gen": {}}}
                }}"#,
            ),
            ("project/src/format.task.ts", &format),
            ("project/src/test.task.ts", &test),
            ("project/src/unformatted.ts", "export const   b=1\n"),
            ("project/node_modules/.bin/vitest", "#!/bin/sh\nexit 0\n"),
        ],
        true,
    );
    scratch.make_executable("project/node_modules/.bin/vitest");
    // the routes' `package.json` replaced the planted one: declare vitest again, as `test` reads it
    let package_json = scratch.0.join("project/package.json");
    let mut package: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&package_json).unwrap()).unwrap();
    package["devDependencies"] = serde_json::json!({"vitest": "*"});
    write(&package_json, &package.to_string());
    let (code, output) = run_gro(&scratch, &["task", "src/format.task.ts"]);
    assert_eq!(code, Some(0), "{output}");
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("project/src/unformatted.ts")).unwrap(),
        "export const b = 1;\n",
        "{output}"
    );
    let (code, output) = run_gro(&scratch, &["task", "src/test.task.ts"]);
    assert_eq!(code, Some(1), "{output}");
    assert!(
        output.contains("spawn refused: not_granted: node_modules/.bin/vitest"),
        "{output}"
    );
    assert!(!output.contains("doesn't list"), "{output}");
}
