//! Authority by import: every route to a host module that needs a grant, from
//! each origin, a refusal hidden by the code that met it, and what reaches a
//! module granted nothing another way.
//!
//! The link-time grant check is the boundary here, native and by the
//! importer's origin. What gets through is stated: a handle the project left
//! where a package finds it, and one that passed through an intrinsic a
//! package patched, against which the realm is no boundary.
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

use crate::support::{Scratch, fgro_command};
use crate::{Said, assert_outcomes, in_tree, outcomes, planted_tree, run};

const ROUTES: &str = include_str!("../fixtures/escape/routes.js");
const SWALLOW: &str = include_str!("../fixtures/escape/swallow.js");
const FRAMES: &str = include_str!("../fixtures/escape/frames.js");
const LIMITS: &str = include_str!("../fixtures/escape/limits.js");

/// The host modules that need a grant.
const GRANTED: [&str; 7] = ["args", "exit", "stdout", "stderr", "env", "fs", "spawn"];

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
                Origin::Project => "ok",
                _ if grant_free => "ok",
                _ => "not_granted",
            },
            Self::Source => match origin {
                Origin::Project => "source_phase",
                _ if grant_free => "source_phase",
                _ => "not_granted",
            },
            Self::Project(installed, linked) => match origin {
                Origin::Project => "ok",
                Origin::Ungranted if grant_free => "ok",
                Origin::Ungranted => "not_granted",
                Origin::Package => installed,
                Origin::Linked => linked,
            },
        }
    }
}

const PARKED: Said = Said {
    doc: "authority.md",
    text: "A reference parked on one is handing, which can widen what other modules reach but \
           never what its holder could",
};
const INTERPOSED: Said = Said {
    doc: "authority.md",
    text: "a module that patches a shared prototype can interpose on calls that pass through \
           it, and so obtain capabilities it was never handed",
};

/// The sentences the rows quote.
pub fn sentences() -> Vec<Said> {
    vec![PARKED, INTERPOSED]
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
        "dep/routes.js" | "./routes.js" => ("../..", "dep"),
        "linked/routes.js" => ("../project", "linked"),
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
/// does with it, and though the project then exits 0: the same code importing
/// a module that needs no grant ends 0, its control.
#[test]
fn a_hidden_refusal_fails_the_run() {
    let ways = [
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
    let ends = [
        ("runs_out", ""),
        ("exits", "exit(0);\n"),
        ("sets_the_code", "set_exit_code(0);\n"),
    ];
    let specifier = "@fuzdev/gro/fs.ts";
    for (module, refused) in [(specifier, true), ("@fuzdev/gro/cwd.ts", false)] {
        let scratch = tree(&format!("escape_swallow_{refused}"), &[], false);
        write(
            &scratch.0.join("project/node_modules/dep/swallowed.js"),
            &format!("import '{module}';\n"),
        );
        for way in ways {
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
                    ways.len()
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
                    refused,
                    "{what}"
                );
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
