//! Tests for what fails a run, refused by rule, an `import()` or a host
//! op's call refused for a grant: listed
//! whether or not the program caught them, each once, the first few, with
//! the graph recording off as `gro run`'s is; a missing optional
//! dependency, an unsupported feature, a static import of the entry's
//! graph, and an uncaught refusal, which the run's error already shows, are
//! not.

use super::super::{Ended, RunError, run_main};
use super::builtins::{HOP, SELF_LINK, granted, run_linked_outcome};
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::test_support::TestDir;
use crate::test_support::{file_url, never_exits};
use crate::{
    FsNeed, MAX_LISTED_MESSAGE, MAX_LISTED_REFUSALS, NeededGrant, Refusal, RefusedBy,
    RuntimeOptions, STACK_SIZE,
};

/// Writes `files` and `links` (a path and its target, made a symlink) into
/// a fresh project named for `name`, runs its `main.mjs` granted `args`
/// as `gro run` does, recording off, and returns the outcome with the
/// project directory's URL ([`file_url`]).
fn run_project(name: &str, files: &[(&str, &str)], links: &[(&str, &str)]) -> (Ended, String) {
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let test_dir = TestDir::on_disk(&format!("refused_{name}"));
    let dir = test_dir.path().to_owned();
    let package_json = [("package.json", r#"{"name": "fixture", "type": "module"}"#)];
    for (file, content) in package_json.iter().chain(files) {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    for (link, target) in links {
        let path = dir.join(link);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    }
    let options = RuntimeOptions {
        authority: granted(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let entry = dir.join("main.mjs");
    let cwd = dir.clone();
    let outcome = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || Ended::from(run_main(engine, &options, &entry, &cwd)))
        .unwrap()
        .join()
        .unwrap();
    (outcome, file_url(&dir))
}

/// Asserts `listed` holds one message per `expected`, in order, each
/// starting with its first text and containing its second.
fn assert_listed(listed: &[&str], expected: &[(String, &str)]) {
    assert_eq!(listed.len(), expected.len(), "{listed:#?}");
    for (message, (start, reason)) in listed.iter().zip(expected) {
        assert!(message.starts_with(start), "{start}: {message}");
        assert!(message.contains(reason), "{reason}: {message}");
    }
}

/// The package `pkg`, whose modules try `args` and the project's
/// `args.js` by name, and the project linked into its `node_modules`
/// ([`HOP`]).
const PKG: [(&str, &str); 2] = [
    (
        "node_modules/pkg/package.json",
        r#"{"name": "pkg", "type": "module", "exports": {"./probe.js": "./probe.js"}}"#,
    ),
    (
        "node_modules/pkg/probe.js",
        "const attempt = async (f) => { try { await f(); } catch {} };
export const probe = async () => {
\tawait attempt(() => import('@fuzdev/gro/args.ts'));
\tawait attempt(() => import('self/args.js'));
};
",
    ),
];

/// The project of [`a_caught_refusal_by_rule_is_listed_once`]: its
/// `main.mjs`, which tries each class three times, and its files.
fn classes() -> Vec<(&'static str, &'static str)> {
    let main = "import { probe } from 'pkg/probe.js';
const attempt = async (f) => { try { await f(); } catch {} };
for (let i = 0; i < 3; i++) {
\tawait probe();
\tawait attempt(() => import('@fuzdev/gro/args.js'));
\tawait attempt(() => import('ext:core/ops'));
\tawait attempt(() => import('./node_modules/pkg/probe.js'));
\tawait attempt(() => import('@fuzdev/gro/args.ts', { with: { type: 'json' } }));
\tawait attempt(() => (0, eval)(\"import('./who.mjs')\"));
\tawait attempt(() => import('node:fs'));
\t// nothing there, or nothing that loads yet
\tawait attempt(() => import('./who.mjs', { with: { x: 'y' } }));
\tawait attempt(() => import('./who.mjs', { with: { type: 'json' } }));
\tawait attempt(() => import('optional-dependency'));
\tawait attempt(() => import('./missing.mjs'));
\tawait attempt(() => import('npm:left-pad'));
\tawait attempt(() => import('./enum.ts'));
\ttry { import.meta.resolve('@fuzdev/gro/args.js'); } catch {}
}
";
    HOP.iter()
        .copied()
        .filter(|(path, _)| !path.starts_with("node_modules/pkg/"))
        .chain(PKG)
        .chain([
            ("main.mjs", main),
            ("who.mjs", "export default 'who';\n"),
            ("enum.ts", "enum E { A }\nexport default E;\n"),
        ])
        .collect()
}

/// Each class of refusal by rule, caught, is listed once, however often it
/// was retried, by its message, in the order each first happened: an
/// ungranted builtin and a package's import of the project (the package's),
/// a reserved specifier, a refused scheme, a path into `node_modules`,
/// attributes on a builtin (the project's), string-compiled code (no
/// importer's), and a Node built-in (the project's again); an optional
/// dependency, a missing file, a registry specifier, an unsupported
/// attribute, a file with a `type`, a strip's refusal, and
/// `import.meta.resolve` are not. The program ran to completion.
#[test]
fn a_caught_refusal_by_rule_is_listed_once() {
    let (outcome, dir) = run_project("caught", &classes(), &SELF_LINK);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let main = format!("{dir}/main.mjs");
    let pkg = format!("{dir}/node_modules/pkg/probe.js");
    assert_listed(
        &outcome.refused.messages(),
        &[
            (
                format!("cannot import '@fuzdev/gro/args.ts' from {pkg}: "),
                "which package 'pkg' isn't granted",
            ),
            (
                format!("cannot resolve 'self/args.js' from {pkg}: "),
                "can't import the project",
            ),
            (
                format!("cannot resolve '@fuzdev/gro/args.js' from {main}: "),
                "it is the .js spelling of the builtin module",
            ),
            (
                format!("cannot resolve 'ext:core/ops' from {main}: "),
                "the scheme 'ext:' is not supported",
            ),
            (
                format!("cannot resolve './node_modules/pkg/probe.js' from {main}: "),
                "node_modules",
            ),
            (
                format!("cannot import '@fuzdev/gro/args.ts' from {main}: "),
                "a builtin module takes no import attributes",
            ),
            (
                "cannot import './who.mjs' from code compiled from a string".to_owned(),
                "gives such code no importer, not even the module that compiled it",
            ),
            (
                format!("cannot resolve 'node:fs' from {main}: "),
                "a node: specifier names a Node built-in",
            ),
        ],
    );
    assert_eq!(outcome.refused.unlisted, 0);
}

/// The refusals listed don't depend on what the graph records: a run
/// recording in full lists the same.
#[test]
fn the_refusals_are_listed_whatever_the_graph_records() {
    let options = RuntimeOptions {
        authority: granted(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (off, off_url) = run_project("recording_off", &classes(), &SELF_LINK);
    let off_dir = url::Url::parse(&off_url).unwrap().to_file_path().unwrap();
    let off_dir = off_dir.display().to_string();
    let (full, graph) =
        run_linked_outcome("refused_recording_full", &classes(), &SELF_LINK, options);
    let full_url = file_url(&graph.roots().project().dir);
    let full_dir = graph.roots().project().dir.display().to_string();
    assert!(full.result.is_ok(), "{:?}", full.result);
    assert!(!graph.failures().is_empty());
    let listed: Vec<String> = full
        .refused
        .messages()
        .iter()
        .map(|message| {
            message
                .replace(&full_url, &off_url)
                .replace(&full_dir, &off_dir)
        })
        .collect();
    assert_eq!(listed, off.refused.messages());
    assert_eq!(full.refused.unlisted, off.refused.unlisted);
}

/// Every distinct refusal by rule of one specifier by one importer is
/// listed, once each however often it's retried, in the order each first
/// happened, so an earlier refusal can't hide a later one: a package's
/// builtin with attributes, then without, is two listings, while an
/// unsupported attribute before them is none, and its `import()` of the
/// same builtin in code compiled from a string is listed under no importer.
#[test]
fn every_distinct_refusal_of_one_import_is_listed() {
    let probe = "const attempt = async (f) => { try { await f(); } catch {} };
export const probe = async () => {
\tfor (let i = 0; i < 3; i++) {
\t\tawait attempt(() => new Function(\"return import('@fuzdev/gro/args.ts')\")());
\t\tawait attempt(() => import('@fuzdev/gro/args.ts', { with: { lazy: 'true' } }));
\t\tawait attempt(() => import('@fuzdev/gro/args.ts', { with: { type: 'json' } }));
\t\tawait attempt(() => import('@fuzdev/gro/args.ts'));
\t}
};
";
    let files = [
        (
            "node_modules/pkg/package.json",
            r#"{"name": "pkg", "type": "module", "exports": {"./probe.js": "./probe.js"}}"#,
        ),
        ("node_modules/pkg/probe.js", probe),
        (
            "main.mjs",
            "import { probe } from 'pkg/probe.js';\nawait probe();\n",
        ),
    ];
    let (outcome, dir) = run_project("every_reason", &files, &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let from_pkg =
        format!("cannot import '@fuzdev/gro/args.ts' from {dir}/node_modules/pkg/probe.js: ");
    assert_listed(
        &outcome.refused.messages(),
        &[
            (
                "cannot import '@fuzdev/gro/args.ts' from code compiled from a string".to_owned(),
                "gives such code no importer, not even the module that compiled it",
            ),
            (
                from_pkg.clone(),
                "a builtin module takes no import attributes",
            ),
            (from_pkg, "which package 'pkg' isn't granted"),
        ],
    );
    assert_eq!(outcome.refused.unlisted, 0);
}

/// A refusal the program didn't catch is the run's error, which its report
/// shows, so it isn't listed, whatever it names, while one caught before
/// it is.
#[test]
fn an_uncaught_refusal_is_the_error_and_not_listed() {
    for (name, caught, uncaught, reason) in [
        (
            "uncaught",
            "ext:core/ops",
            "@fuzdev/gro/args.js",
            "it is the .js spelling",
        ),
        (
            "uncaught_other",
            "@fuzdev/gro/args.js",
            "ext:core/ops",
            "the scheme 'ext:'",
        ),
    ] {
        let main = format!(
            "try {{ await import('{caught}'); }} catch {{}}\nawait import('{uncaught}');\n"
        );
        let (outcome, dir) = run_project(name, &[("main.mjs", main.as_str())], &[]);
        let Err(RunError::Uncaught(report)) = &outcome.result else {
            panic!("{name}: {:?}", outcome.result);
        };
        let report = report.to_string();
        assert!(report.contains(reason), "{name}: {report}");
        let listed = &outcome.refused.messages();
        assert_eq!(listed.len(), 1, "{name}: {listed:?}");
        assert!(
            listed[0].starts_with(&format!("cannot resolve '{caught}' from {dir}/main.mjs: ")),
            "{name}: {listed:?}"
        );
        assert_eq!(outcome.refused.unlisted, 0, "{name}");
    }
}

/// An uncaught refusal is the run's error whether the program awaited the
/// `import()` or left its rejection unhandled, and so is a `TypeError` the
/// program made with the same message, which prints the same text; an
/// error that only quotes a caught refusal's message, or is of another
/// class, is another error, so the refusal is still listed.
#[test]
fn only_an_error_that_is_the_refusal_is_not_listed() {
    let unhandled = "import('ext:core/ops');\n";
    let (outcome, _) = run_project("unhandled", &[("main.mjs", unhandled)], &[]);
    assert!(
        matches!(outcome.result, Err(RunError::Uncaught(_))),
        "{:?}",
        outcome.result
    );
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
    let same = "let message = '';
try { await import('ext:core/ops'); } catch (error) { message = error.message; }
throw new TypeError(message);
";
    let (outcome, _) = run_project("same_text", &[("main.mjs", same)], &[]);
    let Err(RunError::Uncaught(report)) = &outcome.result else {
        panic!("{:?}", outcome.result);
    };
    let report = report.to_string();
    assert!(report.contains("the scheme 'ext:'"), "{report}");
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
    for (name, thrown) in [
        ("quoted", "new Error('failed: ' + message)"),
        ("prefixed", "new TypeError('x' + message)"),
        ("another_class", "new Error(message)"),
    ] {
        let main = format!(
            "let message = '';
try {{ await import('ext:core/ops'); }} catch (error) {{ message = error.message; }}
throw {thrown};
"
        );
        let (outcome, dir) = run_project(name, &[("main.mjs", main.as_str())], &[]);
        let Err(RunError::Uncaught(report)) = &outcome.result else {
            panic!("{name}: {:?}", outcome.result);
        };
        let report = report.to_string();
        assert!(report.contains("the scheme 'ext:'"), "{name}: {report}");
        assert_listed(
            &outcome.refused.messages(),
            &[(
                format!("cannot resolve 'ext:core/ops' from {dir}/main.mjs: "),
                "the scheme 'ext:' is not supported",
            )],
        );
    }
}

/// Past the first [`MAX_LISTED_REFUSALS`] distinct refusals, in the order
/// they happened, the rest are counted, not listed, each time, a retry of
/// one included, while a retry of a listed one isn't counted.
#[test]
fn refusals_past_the_listed_are_counted() {
    let main = "const attempt = async (f) => { try { await f(); } catch {} };
for (let i = 0; i < 12; i++) await attempt(() => import(`ext:${i}`));
for (let i = 0; i < 3; i++) await attempt(() => import('ext:0'));
for (let i = 0; i < 2; i++) await attempt(() => import('ext:11'));
await attempt(() => import('@fuzdev/gro/args.js'));
";
    let (outcome, dir) = run_project("cap", &[("main.mjs", main)], &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let expected: Vec<_> = (0..MAX_LISTED_REFUSALS)
        .map(|i| {
            (
                format!("cannot resolve 'ext:{i}' from {dir}/main.mjs: "),
                "the scheme 'ext:' is not supported",
            )
        })
        .collect();
    assert_listed(&outcome.refused.messages(), &expected);
    // the distinct ones past the listed, the two retries of one, and the last
    assert_eq!(
        outcome.refused.unlisted,
        (12 - MAX_LISTED_REFUSALS as u64) + 2 + 1
    );
}

/// A long refusal's message is listed cut to [`MAX_LISTED_MESSAGE`] bytes,
/// marked with its whole length; a retry is one listing, and an uncaught
/// one is the error, not listed.
#[test]
fn a_long_message_is_cut_in_the_listing() {
    let main = "const long = 'data:,' + 'a'.repeat(1 << 20);
for (let i = 0; i < 2; i++) { try { await import(long); } catch {} }
";
    let (outcome, dir) = run_project("cut", &[("main.mjs", main)], &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let whole = format!(
        "cannot resolve 'data:,{}' from {dir}/main.mjs: it is a remote or inline \
         specifier; only files on disk load. Fix: save the module into the project and import it \
         by a relative path",
        "a".repeat(1 << 20)
    );
    assert_eq!(
        outcome.refused.messages(),
        [format!(
            "{}… ({} bytes)",
            &whole[..MAX_LISTED_MESSAGE],
            whole.len()
        )]
    );
    assert_eq!(outcome.refused.unlisted, 0);
    let uncaught = "await import('data:,' + 'a'.repeat(1 << 20));\n";
    let (outcome, _) = run_project("cut_uncaught", &[("main.mjs", uncaught)], &[]);
    assert!(
        matches!(outcome.result, Err(RunError::Uncaught(_))),
        "{:?}",
        outcome.result
    );
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
}

/// A refusal by rule of an import in a module an `import()` loads is
/// listed, under that module, while the same import in the entry's own
/// graph is the run's error and isn't.
#[test]
fn a_refusal_in_a_graph_an_import_loads_is_listed() {
    let dep = ("dep.mjs", "import '@fuzdev/gro/args.js';\n");
    let main = "try { await import('./dep.mjs'); } catch {}\n";
    let (outcome, dir) = run_project("edge", &[("main.mjs", main), dep], &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_listed(
        &outcome.refused.messages(),
        &[(
            format!("cannot resolve '@fuzdev/gro/args.js' from {dir}/dep.mjs: "),
            "it is the .js spelling of the builtin module",
        )],
    );
    let main = "import './dep.mjs';\n";
    let (outcome, _) = run_project("static_edge", &[("main.mjs", main), dep], &[]);
    let Err(RunError::Uncaught(report)) = &outcome.result else {
        panic!("{:?}", outcome.result);
    };
    let report = report.to_string();
    assert!(report.contains("it is the .js spelling"), "{report}");
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
}

/// A package's module that starts `import()`s near the stack's limit, a
/// frame apart, and settles them all: above the frames where `deno_core`'s
/// handler on the import's promise can't be made, whose rejection is the
/// engine's `RangeError`, and below what a builtin's first import needs to
/// run on the importer's stack (`BUILTIN_IMPORT_STACK`).
const NEAR_THE_LIMIT: [(&str, &str); 2] = [
    (
        "node_modules/pkg/package.json",
        r#"{"name": "pkg", "type": "module", "exports": {"./near.js": "./near.js"}}"#,
    ),
    (
        "node_modules/pkg/near.js",
        "export const near = (specifier) => {
\tconst started = [];
\tlet from_the_limit = 0;
\tconst dive = () => {
\t\ttry {
\t\t\tdive();
\t\t} catch (error) {
\t\t\tif (from_the_limit++ >= 300 && started.length < 50) started.push(import(specifier));
\t\t\tthrow error;
\t\t}
\t};
\ttry { dive(); } catch {}
\treturn Promise.allSettled(started);
};
",
    ),
];

/// An `import()` short of stack that a rule refuses is refused and listed,
/// and one the rules admit imports, its module built from the event loop:
/// a package's imports of `args` near the stack's limit are refused for the
/// grant and listed once, and its first imports of `pid` there all get the
/// module every later import gets.
#[test]
fn a_refusal_by_rule_holds_short_of_stack() {
    let main = "import { near } from 'pkg/near.js';
const reasons = async (specifier) =>
\t(await near(specifier)).map((settled) => settled.status === 'rejected' && settled.reason.message);
const args = await reasons('@fuzdev/gro/args.ts');
if (args.length === 0 || !args.every((reason) => reason && reason.includes(\"which package 'pkg' isn't granted\"))) {
\tthrow new Error(`args: ${args}`);
}
const pid = await near('@fuzdev/gro/pid.ts');
const module = await import('@fuzdev/gro/pid.ts');
if (pid.length === 0 || !pid.every((settled) => settled.status === 'fulfilled' && settled.value === module)) {
\tthrow new Error(`pid: ${pid.map((settled) => settled.status)}`);
}
";
    let files: Vec<(&str, &str)> = NEAR_THE_LIMIT
        .into_iter()
        .chain([("main.mjs", main)])
        .collect();
    let (outcome, dir) = run_project("short_of_stack", &files, &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let pkg = format!("{dir}/node_modules/pkg/near.js");
    assert_listed(
        &outcome.refused.messages(),
        &[(
            format!("cannot import '@fuzdev/gro/args.ts' from {pkg}: "),
            "which package 'pkg' isn't granted",
        )],
    );
    assert_eq!(outcome.refused.unlisted, 0);
}

/// Probing for what isn't there, or for a feature that isn't, lists
/// nothing, nor does a malformed `"imports"` target that reaches nothing,
/// which Node refuses too, and a run with no refusal lists nothing.
#[test]
fn nothing_there_lists_nothing() {
    let main = "for (const specifier of ['optional-dependency', './missing.mjs', 'jsr:@std/x', '#lib/x.js', './x.json', './x', '#names_nothing', '#not_a_target']) {
\ttry { await import(specifier); } catch {}
}
// features: an attribute that doesn't exist, and a module type
try { await import('./main.mjs', { with: { lazy: 'true' } }); } catch {}
try { await import('./main.mjs', { with: { type: 'json' } }); } catch {}
";
    let package_json = r##"{"name": "fixture", "type": "module", "imports": {"#names_nothing": ".x", "#not_a_target": 1}}"##;
    let (outcome, _) = run_project(
        "nothing",
        &[("package.json", package_json), ("main.mjs", main)],
        &[],
    );
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
}

/// A Node built-in's `import()`, caught, is listed, by a `node:` specifier,
/// the bare name, or a `#` specifier the project's `"imports"` maps to the
/// bare name, awaited or not, and by a static import in a module an
/// `import()` loads, so a caught probe for Node fails the run; a `#`
/// specifier mapped to a `node:` URL is listed as any URL target is, and
/// one mapped to another package is not.
#[test]
fn a_caught_node_builtin_import_is_listed() {
    let main = "try { await import('fs'); } catch {}
try { await import('./reaches.mjs'); } catch {}
import('node:path').catch(() => {});
try { await import('#fs'); } catch {}
try { await import('#node'); } catch {}
try { await import('#dep'); } catch {}
";
    let package_json = r##"{"name": "fixture", "type": "module", "imports": {"#fs": "fs/promises", "#node": "node:fs", "#dep": "dep"}}"##;
    let files = [
        ("package.json", package_json),
        ("main.mjs", main),
        ("reaches.mjs", "import 'node:os';\n"),
    ];
    let (outcome, dir) = run_project("node_builtin", &files, &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    let main = format!("{dir}/main.mjs");
    assert_listed(
        &outcome.refused.messages(),
        &[
            (
                format!("cannot resolve 'fs' from {main}: "),
                "it names the Node built-in 'node:fs'",
            ),
            (
                format!("cannot resolve 'node:os' from {dir}/reaches.mjs: "),
                "a node: specifier names a Node built-in",
            ),
            (
                format!("cannot resolve 'node:path' from {main}: "),
                "a node: specifier names a Node built-in",
            ),
            (
                format!("cannot resolve '#fs' from {main}: "),
                "the \"imports\" target \"fs/promises\" for '#fs' names the Node built-in \
                 'node:fs/promises'",
            ),
            (
                format!("cannot resolve '#node' from {main}: "),
                "a target must start with './'",
            ),
        ],
    );
    assert_eq!(outcome.refused.unlisted, 0);
}

/// A Node built-in's `import.meta.resolve`, caught, lists nothing: it
/// imports nothing, so a program can still ask whether Node is there.
#[test]
fn a_caught_node_builtin_resolve_lists_nothing() {
    let main = "try { import.meta.resolve('node:os'); } catch {}
try { import.meta.resolve('fs'); } catch {}
";
    let (outcome, _) = run_project("node_builtin_resolve", &[("main.mjs", main)], &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
}

/// A host function's call refused for a grant is listed as it's thrown, whether
/// or not the program caught it, once however often it's repeated, its
/// message `not_granted: NAME`; what is no refusal stays quiet: an unset
/// granted name, a narrowing to a subset, and a name that is no name (a
/// `TypeError`). One that is the run's uncaught error isn't listed. Each
/// name the root refused records the grant that would have allowed it,
/// the uncaught one's included, and a name a narrowed handle refused
/// records none.
#[test]
fn a_refused_env_name_is_listed_and_an_uncaught_one_is_the_error() {
    let caught = "import { env } from '@fuzdev/gro/env.ts';
const refusals = [];
for (const call of [() => env.get('B'), () => env.narrow(['B']), () => env.get('B'), () => env.narrow(['GRO_TEST_ENV']).get('C')]) {
\ttry {
\t\tcall();
\t} catch (error) {
\t\trefusals.push(error.message);
\t}
}
if (env.get('GRO_TEST_ENV') !== undefined) throw new Error('set');
env.narrow(['GRO_TEST_ENV']).narrow([]);
try {
\tenv.get(1);
} catch {}
if (refusals.join() !== 'not_granted: B,not_granted: B,not_granted: B,not_granted: C') throw new Error(refusals.join());
";
    let (outcome, _) = run_project("env_caught", &[("main.mjs", caught)], &[]);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_eq!(
        outcome.refused.listed,
        [
            Refusal {
                by: RefusedBy::Env,
                message: "not_granted: B".to_owned(),
                package: None,
            },
            Refusal {
                by: RefusedBy::Env,
                message: "not_granted: C".to_owned(),
                package: None,
            },
        ]
    );
    assert_eq!(outcome.refused.unlisted, 0);
    assert_eq!(outcome.refused.needed, [needs("B")]);
    assert!(outcome.refused.more_names.is_empty());
    let uncaught = "import { env } from '@fuzdev/gro/env.ts';
try {
\tenv.get('C');
} catch {}
env.get('B');
";
    let (outcome, _) = run_project("env_uncaught", &[("main.mjs", uncaught)], &[]);
    let Err(RunError::Uncaught(report)) = &outcome.result else {
        panic!("{:?}", outcome.result);
    };
    let report = report.to_string();
    assert!(
        report.starts_with("Uncaught (in promise) EnvError: not_granted: B"),
        "{report}"
    );
    assert_eq!(outcome.refused.messages(), ["not_granted: C"]);
    assert_eq!(outcome.refused.unlisted, 0);
    assert_eq!(outcome.refused.needed, [needs("C"), needs("B")]);
}

/// A host function's refused call is listed with the message of the error
/// it threw, which the record makes apart from the error, for `env` and
/// `fs` alike: a program that throws a plain `Error` of a caught refusal's
/// message reports the listed text, and one whose uncaught error is the
/// refusal itself finds it unlisted, its grant kept.
#[test]
fn a_refused_call_is_listed_with_its_error_s_message() {
    for (name, call, by, needed) in [
        (
            "env",
            "import { env } from '@fuzdev/gro/env.ts';\nconst call = () => env.get('B');\n",
            RefusedBy::Env,
            needs("B"),
        ),
        (
            "fs",
            "import { fs } from '@fuzdev/gro/fs.ts';\nconst call = () => fs.open_dir('/');\n",
            RefusedBy::Fs(Some(FsNeed::Read)),
            NeededGrant::Fs(FsNeed::Read),
        ),
    ] {
        let caught = format!(
            "{call}try {{\n\tawait call();\n}} catch (error) {{\n\tthrow new Error(error.message);\n}}\n"
        );
        let (outcome, _) = run_project(
            &format!("message_{name}_caught"),
            &[("main.mjs", &caught)],
            &[],
        );
        let Err(RunError::Uncaught(report)) = &outcome.result else {
            panic!("{name}: {:?}", outcome.result);
        };
        let [listed] = &outcome.refused.listed[..] else {
            panic!("{name}: {:?}", outcome.refused);
        };
        assert_eq!(listed.by, by, "{name}");
        assert!(
            listed.message.starts_with("not_granted: "),
            "{name}: {listed:?}"
        );
        let report = report.to_string();
        assert_eq!(
            report.lines().next(),
            Some(format!("Uncaught (in promise) Error: {}", listed.message).as_str()),
            "{name}"
        );
        let uncaught = format!("{call}await call();\n");
        let (outcome, _) = run_project(
            &format!("message_{name}_uncaught"),
            &[("main.mjs", &uncaught)],
            &[],
        );
        let Err(RunError::Uncaught(report)) = &outcome.result else {
            panic!("{name}: {:?}", outcome.result);
        };
        assert!(
            report.to_string().starts_with(&format!(
                "Uncaught (in promise) {}: not_granted: ",
                by.error()
            )),
            "{name}: {report}"
        );
        assert!(outcome.refused.is_empty(), "{name}: {:?}", outcome.refused);
        assert_eq!(outcome.refused.needed, [needed], "{name}");
    }
}

/// The grant an env name refused by the root needed.
fn needs(name: &str) -> NeededGrant {
    NeededGrant::Env(name.to_owned())
}

/// An entry with no project's `package.json` at or above it reads and
/// writes its own directory, the project's root, only as a flag naming it
/// grants: `fs.project`'s read and write there are refused, each needing
/// that directory by its own kind, apart from a reach no root holds.
#[test]
fn an_unbounded_entry_s_own_directory_needs_a_flag_naming_it() {
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let test_dir = TestDir::in_system_temp("refused_unbounded");
    let dir = test_dir.path().to_owned();
    std::fs::write(dir.join("d.txt"), "d").unwrap();
    std::fs::write(
        dir.join("main.mjs"),
        "import { fs } from '@fuzdev/gro/fs.ts';
for (const call of [() => fs.project.read_text('d.txt'), () => fs.project.write('o.txt', 'x'), () => fs.open_dir('/')]) {
\ttry {
\t\tawait call();
\t} catch {}
}
",
    )
    .unwrap();
    let options = RuntimeOptions {
        authority: granted(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let entry = dir.join("main.mjs");
    let outcome = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || Ended::from(run_main(engine, &options, &entry, &dir)))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        outcome.refused.needed,
        [
            NeededGrant::Fs(FsNeed::EntryDirRead),
            NeededGrant::Fs(FsNeed::EntryDirWrite),
            NeededGrant::Fs(FsNeed::Read),
        ]
    );
    assert!(!test_dir.path().join("o.txt").exists());
}

/// In the run's box, an op that makes an entry under a new name at the
/// project's root's top level, by its path's first name, needs its own
/// kind, which the box wouldn't let through whatever the flags grant: a
/// write, a recursive `mkdir` beneath the new name, and a rename to it,
/// whose source is there; apart from a write of an entry already there or
/// beneath a directory, and a remove of a name that isn't there, which
/// makes nothing, which a grant would let through. With no box, as below
/// the kernel's floor, there's no such wall, and each needs the grant. The
/// program sees `not_granted` either way. A top-level dot-name itself,
/// made or there but a directory, needs another kind, since neither a flag
/// nor making it first would let it through.
#[test]
fn a_new_top_level_entry_s_write_needs_its_own_kind() {
    // each call refused, within the record's bound on listed refusals
    let script = |calls: &[&str]| {
        let count = calls.len();
        assert!(count <= MAX_LISTED_REFUSALS);
        let calls: String = calls
            .iter()
            .flat_map(|call| ["\t() => ", call, ",\n"])
            .collect();
        format!(
            "import {{ fs }} from '@fuzdev/gro/fs.ts';
const kinds = [];
for (const call of [
{calls}]) {{
\ttry {{
\t\tawait call();
\t}} catch (error) {{
\t\tkinds.push(error.kind);
\t}}
}}
if (kinds.join() !== Array({count}).fill('not_granted').join()) throw Error(kinds.join());
"
        )
    };
    let new_names = script(&[
        "fs.project.write('NEW.md', 'x')",
        "fs.project.write('NEW_DIR/x.txt', 'x')",
        "fs.project.mkdir('NEW_TREE/a/b', { recursive: true })",
        "fs.project.rename('sub/a.txt', 'RENAMED.txt')",
        "fs.project.write('old.txt', 'x')",
        "fs.project.write('sub/new.txt', 'x')",
        "fs.project.remove('ABSENT', { missing_ok: true })",
    ]);
    let dot_names = script(&[
        "fs.project.write('.env.production', 'x')",
        "fs.project.mkdir('.NEW_DOT')",
        "fs.project.write('.env.old', 'x')",
        "fs.project.mkdir('.NEW_DOT_TREE/a', { recursive: true })",
        "fs.project.write('NEW.md', 'x')",
        "fs.project.write('.old/x.txt', 'x')",
        "fs.project.open_write('.env.kept', { create: false })",
    ]);
    let needed = |script: &str, boxed: bool| {
        let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
        let test_dir = TestDir::in_system_temp(if boxed {
            "refused_top_level_boxed"
        } else {
            "refused_top_level"
        });
        let dir = test_dir.path().to_owned();
        std::fs::write(dir.join("package.json"), r#"{"name": "p"}"#).unwrap();
        std::fs::write(dir.join("old.txt"), "o").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "a").unwrap();
        std::fs::create_dir(dir.join(".old")).unwrap();
        std::fs::write(dir.join(".env.old"), "o").unwrap();
        std::fs::write(dir.join(".env.kept"), "o").unwrap();
        std::fs::write(dir.join("main.mjs"), script).unwrap();
        // the embedder's cause for a write its box refuses, which a run in
        // its box has
        let denied_write_cause = boxed.then(|| crate::DeniedWriteCause {
            cause: "the box".to_owned(),
            writable: Vec::new(),
        });
        let options = RuntimeOptions {
            authority: granted(),
            exit_step: Some(never_exits),
            denied_write_cause,
            ..crate::test_support::source_options()
        };
        let entry = dir.join("main.mjs");
        let outcome = std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn(move || Ended::from(run_main(engine, &options, &entry, &dir)))
            .unwrap()
            .join()
            .unwrap();
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);
        for name in [
            "NEW.md",
            "NEW_DIR",
            "NEW_TREE",
            "RENAMED.txt",
            ".env.production",
            ".NEW_DOT",
            ".NEW_DOT_TREE",
        ] {
            assert!(!test_dir.path().join(name).exists(), "{name}");
        }
        for name in [".env.old", ".env.kept"] {
            assert_eq!(
                std::fs::read_to_string(test_dir.path().join(name)).unwrap(),
                "o",
                "{name}"
            );
        }
        // each op's refusal by the kind it needed and the path it names,
        // beneath the project
        let prefix = format!(
            "not_granted: {}",
            std::fs::canonicalize(test_dir.path()).unwrap().display()
        );
        let listed: Vec<(Option<FsNeed>, String)> = outcome
            .refused
            .listed
            .iter()
            .map(|refusal| {
                let RefusedBy::Fs(need) = refusal.by else {
                    panic!("{refusal:?}");
                };
                let path = refusal
                    .message
                    .strip_prefix(&prefix)
                    .unwrap_or(&refusal.message);
                (need, path.to_owned())
            })
            .collect();
        (listed, outcome.refused.needed)
    };
    let top = Some(FsNeed::TopLevelEntry);
    let dot = Some(FsNeed::TopLevelDotEntry);
    let write = Some(FsNeed::Write);
    let rows = |made: Option<FsNeed>| {
        [
            (made, "/NEW.md"),
            (made, "/NEW_DIR/x.txt"),
            (made, "/NEW_TREE/a/b"),
            // a rename names its source, which is there, and is judged by
            // its destination
            (made, "/sub/a.txt"),
            (write, "/old.txt"),
            (write, "/sub/new.txt"),
            (write, "/ABSENT"),
        ]
        .map(|(need, path)| (need, path.to_owned()))
        .to_vec()
    };
    assert_eq!(
        needed(&new_names, true),
        (
            rows(top),
            vec![
                NeededGrant::Fs(FsNeed::TopLevelEntry),
                NeededGrant::Fs(FsNeed::Write),
            ]
        )
    );
    assert_eq!(
        needed(&new_names, false),
        (rows(write), vec![NeededGrant::Fs(FsNeed::Write)])
    );
    // a top-level dot-name itself, a new file's, a new directory's, or a
    // file's already there, is the dot-entry's kind, which no flag lets
    // through; beneath a new dot-name it's the new entry's, since a
    // directory made first is written through a flag naming it, and
    // beneath a dot directory already there, the grant's
    let dot_rows = |made: Option<FsNeed>, dot_made: Option<FsNeed>| {
        [
            (dot_made, "/.env.production"),
            (dot_made, "/.NEW_DOT"),
            (dot_made, "/.env.old"),
            (made, "/.NEW_DOT_TREE/a"),
            (made, "/NEW.md"),
            (write, "/.old/x.txt"),
            // an open that never makes the file is judged as a write of it
            (dot_made, "/.env.kept"),
        ]
        .map(|(need, path)| (need, path.to_owned()))
        .to_vec()
    };
    assert_eq!(
        needed(&dot_names, true),
        (
            dot_rows(top, dot),
            vec![
                NeededGrant::Fs(FsNeed::TopLevelDotEntry),
                NeededGrant::Fs(FsNeed::TopLevelEntry),
                NeededGrant::Fs(FsNeed::Write),
            ]
        )
    );
    assert_eq!(
        needed(&dot_names, false),
        (dot_rows(write, write), vec![NeededGrant::Fs(FsNeed::Write)])
    );
}
