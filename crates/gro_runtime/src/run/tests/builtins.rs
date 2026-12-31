//! Tests for the builtins, from source in a debug build (whose runtime
//! checks every extension module was evaluated): `args`, the namespace's
//! and the array's shape and hardening, the grant check, the reserved
//! specifiers, and what a run records of a builtin import. The grant-free
//! builtins' are in `observations`.

use std::path::{Path, PathBuf};

use super::super::{Ended, RunError, run_recorded};
use crate::confine::Confinement;
use crate::engine::{EngineOptions, init_engine};
use crate::loader::grant::{GrantRefusal, PackageRefusal};
use crate::loader::graph::{FailureReason, Graph, LoadFailure, Reach, Reached, Record, Recording};
use crate::resolver::{BUILTINS, NodeGroFix, ResolveErrorKind};
use crate::test_support::TestDir;
use crate::test_support::{file_url, never_exits, run_authority};
use crate::{Authority, BINARY_NAME, RuntimeOptions, STACK_SIZE};

pub(super) const ARGS: &str = "@fuzdev/gro/args.ts";

/// `gro run`'s authority (`run_authority`): `args`, `exit`, `env` for one
/// variable, and `fs`, the exit step one no program here reaches.
pub(super) fn granted() -> Authority {
    run_authority()
}

/// Writes `files` into a fresh directory named for `name` under a
/// `package.json` of a module project, runs `main.mjs` with `options`,
/// recording in full, and returns the run's result and graph.
pub(super) fn run_files(
    name: &str,
    files: &[(&str, &str)],
    options: RuntimeOptions,
) -> (Result<(), RunError>, Graph) {
    run_linked(name, files, &[], options)
}

/// Runs as [`run_files`] does, `files` replacing the default `package.json`
/// when they hold one, with each of `links`, a path and its target, made a
/// symlink.
pub(super) fn run_linked(
    name: &str,
    files: &[(&str, &str)],
    links: &[(&str, &str)],
    options: RuntimeOptions,
) -> (Result<(), RunError>, Graph) {
    let (outcome, graph) = run_linked_outcome(name, files, links, options);
    (outcome.result, graph)
}

/// Runs as [`run_linked`] does, returning the run's whole outcome.
pub(super) fn run_linked_outcome(
    name: &str,
    files: &[(&str, &str)],
    links: &[(&str, &str)],
    options: RuntimeOptions,
) -> (Ended, Graph) {
    run_started_in(name, files, links, options, None)
}

/// Runs as [`run_files`] does, the run started in `cwd`, which needn't
/// exist, since the entry is given by its absolute path.
pub(super) fn run_files_from(
    name: &str,
    files: &[(&str, &str)],
    options: RuntimeOptions,
    cwd: &Path,
) -> (Result<(), RunError>, Graph) {
    let (outcome, graph) = run_started_in(name, files, &[], options, Some(cwd.to_owned()));
    (outcome.result, graph)
}

/// Runs as [`run_linked_outcome`] does, the run started in `cwd`, or in
/// the files' directory with none.
fn run_started_in(
    name: &str,
    files: &[(&str, &str)],
    links: &[(&str, &str)],
    options: RuntimeOptions,
    cwd: Option<PathBuf>,
) -> (Ended, Graph) {
    let engine = init_engine(Confinement::Unconfined, &EngineOptions::default()).unwrap();
    let test_dir = TestDir::on_disk(&format!("builtin_{name}"));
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
    let entry = dir.join("main.mjs");
    let cwd = cwd.unwrap_or(dir);
    let (outcome, graph) = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run_recorded(engine, &options, &entry, &cwd, Recording::Full))
        .unwrap()
        .join()
        .unwrap();
    (outcome, graph.unwrap())
}

/// Runs `source` as `main.mjs` granted `args`, with `args`.
fn run_granted(name: &str, source: &str, args: &[&str]) -> (Result<(), RunError>, Graph) {
    let options = RuntimeOptions {
        authority: granted(),
        args: args.iter().map(ToString::to_string).collect(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    run_files(name, &[("main.mjs", source)], options)
}

/// `args` is the script's arguments as given, whatever they look like,
/// through a named, a namespace, and a dynamic import alike.
#[test]
fn args_are_the_script_s_arguments() {
    let cases: [&[&str]; 5] = [
        &[],
        &["a", "b c", "d"],
        &["--help", "-A", "--", "--allow-env=A", "-"],
        &["", " ", ""],
        &["\u{e9}", "\u{1f600}", "\u{65e5}\u{672c}"],
    ];
    for (i, args) in cases.into_iter().enumerate() {
        let expected = serde_json::to_string(args).unwrap();
        let source = format!(
            "import {{ args }} from '{ARGS}';
import * as ns from '{ARGS}';
const dynamic = await import('{ARGS}');
const expected = JSON.stringify({expected});
for (const [form, value] of [['named', args], ['namespace', ns.args], ['dynamic', dynamic.args]]) {{
\tif (JSON.stringify(value) !== expected) throw new Error(`${{form}}: ${{JSON.stringify(value)}}`);
}}
if (ns.args !== args || dynamic.args !== args) throw new Error('not one array');
"
        );
        let (result, _) = run_granted(&format!("args_{i}"), &source, args);
        assert!(result.is_ok(), "{args:?}: {result:?}");
    }
}

/// Each builtin's namespace has the table's named exports for it and a
/// `default` of `undefined`, every row of the table checked; `args` is a
/// frozen array of strings, an `Array` whose own keys are its indices and
/// `length`, which a write in strict code can't change.
#[test]
fn the_namespace_and_the_array_have_their_shape() {
    let rows = serde_json::to_string(
        &BUILTINS
            .iter()
            .map(|builtin| {
                let mut exports = builtin.exports.to_vec();
                exports.push("default");
                exports.sort_unstable();
                (builtin.specifier, exports)
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let source = format!(
        "import default_export, {{ args }} from '{ARGS}';
const check = (what, ok) => {{ if (!ok) throw new Error(what); }};
for (const [specifier, exports] of {rows}) {{
\tconst ns = await import(specifier);
\tcheck(`${{specifier}} exports`, JSON.stringify(Reflect.ownKeys(ns).filter((key) => typeof key === 'string')) === JSON.stringify(exports));
\tcheck(`${{specifier}} default`, ns.default === undefined && 'default' in ns);
}}
check('default', default_export === undefined);
check('args array', Array.isArray(args) && Object.getPrototypeOf(args) === Array.prototype);
check('args frozen', Object.isFrozen(args));
check('args keys', JSON.stringify(Reflect.ownKeys(args)) === '[\"0\",\"1\",\"length\"]');
check('args strings', args.every((arg) => typeof arg === 'string'));
let threw = 0;
try {{ args[0] = 'z'; }} catch {{ threw++; }}
try {{ args.push('z'); }} catch {{ threw++; }}
check('assign', threw === 2 && JSON.stringify(args) === '[\"x\",\"y\"]');
"
    );
    let (result, _) = run_granted("shape", &source, &["x", "y"]);
    assert!(result.is_ok(), "{result:?}");
}

/// User code that runs before the first import of `args` and patches
/// the intrinsics (setters on `Array.prototype` and `Object.prototype`, a
/// `then`, the global `Object`'s functions, `Array.prototype`'s methods
/// and iterator) changes nothing the builtin
/// makes, and calls none of the patches; the internals, the ops and the
/// object a builtin's backing script is called with among them, stay
/// unreachable before and after the imports, by any own property or
/// prototype from the global object and from every builtin's namespace,
/// its exports, and what a function it exports returns or throws or a
/// class it exports constructs, but `exit`'s, whose call would end the
/// test's process.
#[test]
fn patched_intrinsics_change_nothing_and_the_internals_stay_unreachable() {
    let source = format!(
        "let log = '';
const note = (what) => {{ log += `${{what}};`; }};
const internals = () => [typeof Deno, typeof __bootstrap, typeof globalThis.Deno, typeof globalThis.__bootstrap].join();
const before = internals();
const keys = ['0', '1', 'args', 'default', 'length'];
const define = Object.defineProperty;
const remove = Reflect.deleteProperty;
const patched = [[Object, ['assign', 'create', 'freeze', 'defineProperty', 'hasOwn', 'keys']], [Array, ['from', 'of', 'isArray']], [Array.prototype, ['push', 'slice', 'map', Symbol.iterator]]];
// read before the prototypes are patched, since a write to a new index would reach a setter
const originals = patched.flatMap(([owner, names]) => names.map((name) => [owner, name, owner[name]]));
for (const proto of [Array.prototype, Object.prototype]) {{
\tfor (const key of keys) {{
\t\tif (proto === Array.prototype && key === 'length') continue;
\t\tdefine(proto, key, {{
\t\t\tget() {{ note(`get ${{key}}`); return 'evil'; }},
\t\t\tset(value) {{ note(`set ${{key}}`); }},
\t\t\tconfigurable: true
\t\t}});
\t}}
}}
Object.prototype.then = function () {{ note('then'); }};
for (const [owner, name, original] of originals) {{
\towner[name] = function (...args) {{ note(String(name)); return Reflect.apply(original, this, args); }};
}}
// the patches' own setup iterated arrays
log = '';
const {{ args }} = await import('{ARGS}');
const recorded = log;
for (const [owner, name, original] of originals) owner[name] = original;
remove(Object.prototype, 'then');
for (const proto of [Array.prototype, Object.prototype]) for (const key of keys) if (!(proto === Array.prototype && key === 'length')) remove(proto, key);
if (recorded !== '') throw new Error(`patches called: ${{recorded}}`);
if (JSON.stringify(args) !== '[\"a\",\"b\"]' || !Object.isFrozen(args))
\tthrow new Error(`args changed: ${{JSON.stringify(args)}}`);
if (Reflect.ownKeys(args).length !== 3) throw new Error(`args keys: ${{Reflect.ownKeys(args).length}}`);
const after = internals();
if (before !== 'undefined,undefined,undefined,undefined' || after !== before) throw new Error(`internals: ${{before}} ${{after}}`);
const seen = new Set();
const queue = [globalThis];
// what a call returns, or what it threw
const made = (fn) => {{
\ttry {{
\t\treturn /^class\\b/.test(Function.prototype.toString.call(fn)) ? new fn() : fn();
\t}} catch (thrown) {{
\t\treturn thrown;
\t}}
}};
for (const specifier of {specifiers}) {{
\tconst ns = await import(specifier);
\tqueue.push(ns);
\tfor (const key of Reflect.ownKeys(ns)) {{
\t\tqueue.push(ns[key]);
\t\t// `exit` called with nothing ends the process: its calls are made in child processes
\t\tif (typeof ns[key] === 'function' && ns[key] !== ns.exit) queue.push(made(ns[key]));
\t}}
}}
if (!queue.includes(args)) throw new Error('the walk starts without the array');
while (queue.length > 0) {{
\tconst value = queue.shift();
\tif ((typeof value !== 'object' && typeof value !== 'function') || value === null || seen.has(value)) continue;
\tseen.add(value);
\tif (typeof value === 'function' && String(Reflect.get(value, 'name')).startsWith('op_')) throw new Error(`reached ${{value.name}}`);
\tqueue.push(Reflect.getPrototypeOf(value));
\tfor (const key of Reflect.ownKeys(value)) {{
\t\tif (typeof key === 'string' && /^op_|^__bootstrap$|^Deno$|^internals$|^primordials$/.test(key)) throw new Error(`reached key ${{key}}`);
\t\tconst descriptor = Reflect.getOwnPropertyDescriptor(value, key);
\t\tif (descriptor === undefined) continue;
\t\tqueue.push(descriptor.value, descriptor.get, descriptor.set);
\t}}
}}
if (seen.size < 100) throw new Error(`walked only ${{seen.size}}`);
",
        specifiers = serde_json::to_string(
            &BUILTINS
                .iter()
                .map(|builtin| builtin.specifier)
                .collect::<Vec<_>>()
        )
        .unwrap()
    );
    let (result, _) = run_granted("pollution", &source, &["a", "b"]);
    assert!(result.is_ok(), "{result:?}");
}

/// A run that doesn't grant `args` refuses its import at link time,
/// statically and through `import()`, naming the grant, and records why.
#[test]
fn an_ungranted_import_is_refused_naming_the_grant() {
    let main = "import { args } from '@fuzdev/gro/args.ts';\n";
    let (result, graph) = run_files(
        "ungranted_static",
        &[("main.mjs", main)],
        crate::test_support::source_options(),
    );
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    assert!(
        report.contains(&format!(
            "cannot import '{ARGS}' from {}/main.mjs: it needs the grant 'args', \
             which this run doesn't grant",
            file_url(&graph.roots().project().dir)
        )),
        "{report}"
    );
    assert_not_granted(&graph, "main.mjs", Reach::Static, &GrantRefusal::Run);
    let main = "try {
\tawait import('@fuzdev/gro/args.ts');
\tthrow new Error('imported');
} catch (error) {
\tif (!(error instanceof TypeError) || !error.message.includes(\"it needs the grant 'args'\")) throw error;
}
";
    let (result, graph) = run_files(
        "ungranted_dynamic",
        &[("main.mjs", main)],
        crate::test_support::source_options(),
    );
    assert!(result.is_ok(), "{result:?}");
    assert_not_granted(&graph, "main.mjs", Reach::Dynamic, &GrantRefusal::Run);
}

/// Asserts `graph` recorded the refusal of `args` imported by `importer`
/// as `reach`, for `refusal`.
fn assert_not_granted(graph: &Graph, importer: &str, reach: Reach, refusal: &GrantRefusal) {
    assert_failures(
        graph,
        importer,
        reach,
        &[FailureReason::NotGranted {
            builtin: &BUILTINS[0],
            refusal: refusal.clone(),
        }],
    );
}

/// Asserts the failures `graph` recorded of `args` imported by
/// `importer`, a path in the project, as `reach` are `expected`.
fn assert_failures(graph: &Graph, importer: &str, reach: Reach, expected: &[FailureReason]) {
    let importer = url::Url::from_file_path(graph.roots().project().dir.join(importer)).unwrap();
    let failures: Vec<_> = graph
        .failures()
        .iter()
        .filter(|(site, _)| {
            site.specifier == ARGS
                && site.importer.as_deref() == Some(importer.as_str())
                && site.reached == Reached::Import(reach)
        })
        .flat_map(|(_, failures)| failures)
        .map(|failure| failure.reason.clone())
        .collect();
    assert_eq!(failures, expected, "{:?}", graph.failures());
}

/// The package's files for the tests below: `dep`, whose `static.js`
/// imports `args` statically and whose `index.js` exports a function
/// importing it dynamically and one resolving it.
const DEP: [(&str, &str); 3] = [
    (
        "node_modules/dep/package.json",
        r#"{"name": "dep", "version": "1.0.0", "type": "module", "exports": {".": "./index.js", "./static.js": "./static.js"}}"#,
    ),
    (
        "node_modules/dep/index.js",
        "export const load = () => import('@fuzdev/gro/args.ts');\n\
         export const resolve = () => import.meta.resolve('@fuzdev/gro/args.ts');\n",
    ),
    (
        "node_modules/dep/static.js",
        "import { args } from '@fuzdev/gro/args.ts';\nexport default args;\n",
    ),
];

/// A package's module is refused `args` though the run grants it, the
/// policy file accepting the package nothing, the
/// message naming the package, while the project imports it in the same
/// run, before the package's attempt and after; `import.meta.resolve`
/// returns the `builtin:` URL to either, and that URL is refused as an
/// import.
#[test]
fn a_package_is_refused_while_the_project_imports_it() {
    let main = format!(
        "import {{ args }} from '{ARGS}';
import {{ load, resolve }} from 'dep';
try {{
\tawait load();
\tthrow new Error('the package imported it');
}} catch (error) {{
\tif (!(error instanceof TypeError) || !error.message.includes(\"it needs the grant 'args', which package 'dep' isn't granted\")) throw error;
}}
const again = await import('{ARGS}');
if (again.args !== args || args.length !== 1) throw new Error('the project lost it');
for (const url of [import.meta.resolve('{ARGS}'), resolve()]) {{
\tif (url !== 'builtin:{ARGS}') throw new Error(`resolved ${{url}}`);
\ttry {{
\t\tawait import(url);
\t\tthrow new Error('imported the URL');
\t}} catch (error) {{
\t\tif (!(error instanceof TypeError) || !error.message.includes(\"the scheme 'builtin:' is not supported\")) throw error;
\t}}
}}
"
    );
    let mut files = DEP.to_vec();
    files.push(("main.mjs", &main));
    let options = RuntimeOptions {
        authority: granted(),
        args: vec!["a".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (result, graph) = run_files("package_dynamic", &files, options.clone());
    assert!(result.is_ok(), "{result:?}");
    let package = GrantRefusal::Package {
        name: "dep".to_owned(),
        missing: PackageRefusal::Unaccepted { run: true },
    };
    assert_not_granted(
        &graph,
        "node_modules/dep/index.js",
        Reach::Dynamic,
        &package,
    );
    // the project's import, recorded with the builtin
    let url = url::Url::parse(BUILTINS[0].url).unwrap();
    assert_eq!(graph.records()[&url], Record::Builtin(&BUILTINS[0]));
    let main_url = url::Url::from_file_path(graph.roots().project().dir.join("main.mjs")).unwrap();
    assert!(
        graph
            .edges()
            .iter()
            .any(|(edge, to)| edge.importer == main_url
                && edge.specifier == ARGS
                && edge.reach == Reach::Static
                && *to == url),
        "{:?}",
        graph.edges()
    );

    // a static import from the package fails the run
    let mut files = DEP.to_vec();
    files.push(("main.mjs", "import 'dep/static.js';\n"));
    let (result, graph) = run_files("package_static", &files, options);
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    assert!(
        report.contains(&format!(
            "cannot import '{ARGS}' from {}/node_modules/dep/static.js: it needs the \
             grant 'args', which package 'dep' isn't granted: gro.policy.json doesn't \
             accept it",
            file_url(&graph.roots().project().dir)
        )),
        "{report}"
    );
    assert_not_granted(
        &graph,
        "node_modules/dep/static.js",
        Reach::Static,
        &package,
    );
    assert!(!graph.records().contains_key(&url));
}

/// An unconfined run gives every grant to every module: a package imports
/// `args` statically and by `import()`, the same namespace the project's
/// import has, with nothing refused; what is refused apart from a grant
/// stays refused: a host module not built, a `.js` spelling, and an
/// `import()` in code compiled from a string.
#[test]
fn an_unconfined_run_grants_a_package_what_the_project_has() {
    let main = format!(
        "import {{ args }} from '{ARGS}';
import {{ load }} from 'dep';
import from_package from 'dep/static.js';
const loaded = await load();
if (from_package !== args || loaded.args !== args || args[0] !== 'a') throw new Error('not one namespace');
for (const specifier of ['@fuzdev/gro/watch.ts', '@fuzdev/gro/args.js']) {{
	try {{
		await import(specifier);
		throw new Error(`imported ${{specifier}}`);
	}} catch (error) {{
		if (!(error instanceof TypeError) || !error.message.includes(specifier)) throw error;
	}}
}}
try {{
	await (0, eval)(\"import('{ARGS}')\");
	throw new Error('imported from code compiled from a string');
}} catch (error) {{
	if (!(error instanceof TypeError) || !error.message.includes('code compiled from a string')) throw error;
}}
"
    );
    let mut files = DEP.to_vec();
    files.push(("main.mjs", &main));
    let options = RuntimeOptions {
        authority: Authority::Unconfined,
        args: vec!["a".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (outcome, graph) = run_linked_outcome("package_unconfined", &files, &[], options);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_eq!(outcome.refused.listed.len(), 3, "{:?}", outcome.refused);
    assert!(
        !graph
            .failures()
            .values()
            .flatten()
            .any(|failure| matches!(failure.reason, FailureReason::NotGranted { .. })),
        "{:?}",
        graph.failures()
    );
}

/// A source-phase import has no source to give of a builtin, a synthetic
/// module: `import.source` of one rejects with a `ReferenceError`, before
/// the builtin is imported and after, as one of a file does with
/// `deno_core`'s own refusal, and the builtin still imports; a static
/// `import source` of one fails the run with the same refusal. A deferred
/// import of one, static or `import.defer`, imports it.
#[test]
fn a_source_phase_import_of_a_builtin_is_refused() {
    let main = format!(
        "const refusal = async (specifier) => {{
\ttry {{
\t\tawait import.source(specifier);
\t\treturn 'imported';
\t}} catch (error) {{
\t\treturn `${{error.constructor.name}}: ${{error.message}}`;
\t}}
}};
const results = [await refusal('{ARGS}'), await refusal('./plain.mjs')];
const {{ args }} = await import('{ARGS}');
results.push(await refusal('{ARGS}'));
const {{ ns }} = await import('./deferred.mjs');
const deferred = await import.defer('{ARGS}');
if (ns.args !== args || deferred.args !== args || args[0] !== 'a') throw new Error('not imported');
const expected = JSON.stringify([
\t'ReferenceError: {SOURCE_REFUSED}',
\t'ReferenceError: Source phase imports are not supported for JavaScript modules',
\t'ReferenceError: {SOURCE_REFUSED}'
]);
if (JSON.stringify(results) !== expected) throw new Error(JSON.stringify(results));
"
    );
    let files = [
        ("main.mjs", main.as_str()),
        ("plain.mjs", "export const a = 1;\n"),
        (
            "deferred.mjs",
            "import defer * as ns from '@fuzdev/gro/args.ts';\nexport { ns };\n",
        ),
    ];
    let options = RuntimeOptions {
        authority: granted(),
        args: vec!["a".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (result, _) = run_files("source_phase", &files, options.clone());
    assert!(result.is_ok(), "{result:?}");
    let main = format!("import source s from '{ARGS}';\n");
    let (result, _) = run_files("source_phase_static", &[("main.mjs", &main)], options);
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    assert!(report.contains(SOURCE_REFUSED), "{report}");
}

/// The refusal of a source-phase import of the builtin.
const SOURCE_REFUSED: &str = "Source phase imports are not supported for synthetic modules: \
                              builtin:@fuzdev/gro/args.ts has no source";

/// An import of a builtin with import attributes is refused, whatever
/// they say, before its grant is checked, recorded as a file's are: a
/// static import, a re-export, and a deferred import fail the run,
/// recorded as static, and one in a module an `import()` loads, and an
/// `import()`'s own, reject it, recorded as dynamic.
#[test]
fn an_import_of_a_builtin_with_attributes_is_refused() {
    let refused = [FailureReason::Load(LoadFailure::BuiltinAttributes(
        &BUILTINS[0],
    ))];
    let options = RuntimeOptions {
        authority: granted(),
        args: vec!["a".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let cases = [
        (
            "static",
            "import { args } from '@fuzdev/gro/args.ts' with { type: 'json' };\n",
            options.clone(),
        ),
        (
            "reexport",
            "export * from '@fuzdev/gro/args.ts' with { type: 'json' };\n",
            options.clone(),
        ),
        (
            "defer",
            "import defer * as ns from '@fuzdev/gro/args.ts' with { type: 'text' };\n",
            options.clone(),
        ),
        // ungranted, the attributes are refused before the grant is checked
        (
            "ungranted",
            "import { args } from '@fuzdev/gro/args.ts' with { type: 'json' };\n",
            crate::test_support::source_options(),
        ),
    ];
    for (case, main, options) in cases {
        let (result, graph) = run_files(
            &format!("attributes_{case}"),
            &[("main.mjs", main)],
            options,
        );
        let Err(RunError::Uncaught(report)) = result else {
            panic!("{case}: {result:?}");
        };
        let report = report.to_string();
        assert!(
            report.contains(&format!(
                "cannot import '{ARGS}' from {}/main.mjs: a builtin module takes no \
                 import attributes",
                file_url(&graph.roots().project().dir)
            )),
            "{case}: {report}"
        );
        assert_failures(&graph, "main.mjs", Reach::Static, &refused);
    }
    let main = format!(
        "try {{
\tawait import('./attribute.mjs');
\tthrow new Error('imported');
}} catch (error) {{
\tif (!(error instanceof TypeError) || !error.message.endsWith('a builtin module takes no import attributes')) throw error;
}}
try {{
\tawait import('{ARGS}', {{ with: {{ type: 'json' }} }});
\tthrow new Error('imported with attributes');
}} catch (error) {{
\tif (!(error instanceof TypeError) || !error.message.endsWith('a builtin module takes no import attributes')) throw error;
}}
const {{ args }} = await import('{ARGS}');
if (args[0] !== 'a') throw new Error('not imported');
"
    );
    let files = [
        ("main.mjs", main.as_str()),
        (
            "attribute.mjs",
            "import { args } from '@fuzdev/gro/args.ts' with { type: 'json' };\n",
        ),
    ];
    let (result, graph) = run_files("attributes_dynamic", &files, options);
    assert!(result.is_ok(), "{result:?}");
    assert_failures(&graph, "attribute.mjs", Reach::Dynamic, &refused);
    assert_failures(&graph, "main.mjs", Reach::Dynamic, &refused);
}

/// Gro's own checkout, whose `args.ts` in `src/lib` is the host module's
/// Node file, which fails if it loads, mapped by `#lib/*` as Gro's is.
const CHECKOUT: [(&str, &str); 2] = [
    (
        "package.json",
        r##"{"name": "@fuzdev/gro", "type": "module", "imports": {"#lib/*": "./src/lib/*"}}"##,
    ),
    (
        "src/lib/args.ts",
        "throw new Error('the Node file loaded');\n",
    ),
];

/// In Gro's own checkout, an import of a host module's own file, by a path
/// or a `#` specifier, is its builtin, and with import attributes is
/// refused as a builtin's import is, before its grant is checked, the
/// builtin never linked: a static import fails the run, and an `import()`
/// rejects.
#[test]
fn a_checkout_s_host_module_file_is_its_builtin_and_takes_no_attributes() {
    let refused = [FailureReason::Load(LoadFailure::BuiltinAttributes(
        &BUILTINS[0],
    ))];
    let failures = |graph: &Graph, specifier: &str| -> Vec<FailureReason> {
        graph
            .failures()
            .iter()
            .filter(|(site, _)| site.specifier == specifier)
            .flat_map(|(_, failures)| failures)
            .map(|failure| failure.reason.clone())
            .collect()
    };
    let options = RuntimeOptions {
        authority: granted(),
        args: vec!["a".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    for (case, specifier, options) in [
        ("path", "./src/lib/args.ts", options.clone()),
        ("hash", "#lib/args.ts", options.clone()),
        // ungranted, the attributes are refused before the grant is checked
        (
            "ungranted",
            "./src/lib/args.ts",
            crate::test_support::source_options(),
        ),
    ] {
        let main = format!("import {{ args }} from '{specifier}' with {{ type: 'json' }};\n");
        let mut files = CHECKOUT.to_vec();
        files.push(("main.mjs", &main));
        let (result, graph) = run_files(&format!("checkout_attributes_{case}"), &files, options);
        let Err(RunError::Uncaught(report)) = result else {
            panic!("{case}: {result:?}");
        };
        let report = report.to_string();
        assert!(
            report.contains(&format!(
                "cannot import '{specifier}' from {}/main.mjs: a builtin module takes no \
                 import attributes",
                file_url(&graph.roots().project().dir)
            )),
            "{case}: {report}"
        );
        assert_eq!(failures(&graph, specifier), refused, "{case}");
        let url = url::Url::parse(BUILTINS[0].url).unwrap();
        assert!(!graph.records().contains_key(&url), "{case}");
    }
    let main = "for (const load of [
\t() => import('./src/lib/args.ts', { with: { type: 'json' } }),
\t() => import('#lib/args.ts', { with: { type: 'json' } }),
]) {
\ttry {
\t\tawait load();
\t\tthrow new Error('imported with attributes');
\t} catch (error) {
\t\tif (!(error instanceof TypeError) || !error.message.endsWith('a builtin module takes no import attributes')) throw error;
\t}
}
const { args } = await import('./src/lib/args.ts');
if (args[0] !== 'a') throw new Error('not the builtin');
const hash = await import('#lib/args.ts');
if (hash.args !== args) throw new Error('not the same builtin');
";
    let mut files = CHECKOUT.to_vec();
    files.push(("main.mjs", main));
    let (result, graph) = run_files("checkout_attributes_dynamic", &files, options);
    assert!(result.is_ok(), "{result:?}");
    for specifier in ["./src/lib/args.ts", "#lib/args.ts"] {
        assert_eq!(failures(&graph, specifier), refused, "{specifier}");
    }
}

/// In Gro's own checkout, a Svelte module a module imports, by a path or a
/// `#` specifier, fails the run with the fix naming the checkout's Node
/// gro: the resolver's line, made before the loader reads the same real
/// path.
#[test]
fn a_checkout_s_imported_svelte_module_names_the_checkout_s_node_gro() {
    let line = ResolveErrorKind::SvelteModule(NodeGroFix::Checkout).to_string();
    // each case's line names the module before the reason: the importer
    // for a path, the file the `"imports"` map it to for a `#` specifier
    for (case, specifier, file, named) in [
        (
            "path",
            "./src/test/a.svelte.test.ts",
            "src/test/a.svelte.test.ts",
            "main.mjs",
        ),
        (
            "hash",
            "#lib/a.svelte.ts",
            "src/lib/a.svelte.ts",
            "src/lib/a.svelte.ts",
        ),
    ] {
        let main = format!("import '{specifier}';\n");
        let mut files = CHECKOUT.to_vec();
        files.push((file, ""));
        files.push(("main.mjs", &main));
        let (result, graph) = run_files(
            &format!("checkout_svelte_{case}"),
            &files,
            crate::test_support::source_options(),
        );
        let Err(RunError::Uncaught(report)) = result else {
            panic!("{case}: {result:?}");
        };
        let report = report.to_string();
        assert!(
            report.contains(&format!(
                "cannot resolve '{specifier}' from {}/main.mjs: ",
                file_url(&graph.roots().project().dir)
            )),
            "{case}: {report}"
        );
        assert!(
            report.contains(&format!("{named}: {line}")),
            "{case}: {report}"
        );
        assert!(
            !report.contains("node_modules/.bin/gro"),
            "{case}: {report}"
        );
    }
}

/// The project, exporting `args.js`, which imports `args`, and linked
/// into its own `node_modules` as `self`; and `pkg`, whose modules import
/// `args.js` by that name: `hop.js` through `import()` and
/// `import.meta.resolve`, `hopstatic.js` statically.
pub(super) const HOP: [(&str, &str); 5] = [
    (
        "package.json",
        r#"{"name": "fixture", "type": "module", "exports": {"./args.js": "./args.js"}}"#,
    ),
    (
        "args.js",
        "import { args } from '@fuzdev/gro/args.ts';\nexport { args };\n",
    ),
    (
        "node_modules/pkg/package.json",
        r#"{"name": "pkg", "type": "module", "exports": {"./hop.js": "./hop.js", "./hopstatic.js": "./hopstatic.js"}}"#,
    ),
    (
        "node_modules/pkg/hop.js",
        "export const hop = () => import('self/args.js');\n\
         export const where = () => import.meta.resolve('self/args.js');\n",
    ),
    (
        "node_modules/pkg/hopstatic.js",
        "import { args } from 'self/args.js';\nexport default args;\n",
    ),
];

/// [`HOP`]'s link of the project into its own `node_modules`.
pub(super) const SELF_LINK: [(&str, &str); 1] = [("node_modules/self", "..")];

/// Asserts `graph` recorded the refusal of `pkg`'s import of the project's
/// `args.js` from `importer`, reached as `reached`.
fn assert_project_refused(graph: &Graph, importer: &str, reached: Reached) {
    let root = &graph.roots().project().dir;
    let importer = url::Url::from_file_path(root.join(importer)).unwrap();
    let failures: Vec<_> = graph
        .failures()
        .iter()
        .filter(|(site, _)| {
            site.specifier == "self/args.js"
                && site.importer.as_deref() == Some(importer.as_str())
                && site.reached == reached
        })
        .flat_map(|(_, failures)| failures)
        .map(|failure| failure.reason.clone())
        .collect();
    assert_eq!(
        failures,
        [FailureReason::Resolve(
            ResolveErrorKind::PackageImportsProject {
                package: Box::from("pkg"),
                path: root.join("args.js"),
                project: root.clone(),
            }
        )],
        "{:?}",
        graph.failures()
    );
}

/// A package's bare import of the project's own module, through the
/// project linked into `node_modules`, is refused whatever the run grants,
/// by `import()`, `import.meta.resolve`, and a static import, so the
/// package never reaches the project's grant of `args` through it; the
/// project imports the same module by that link and by self-reference.
#[test]
fn a_package_importing_the_project_by_name_is_refused() {
    let main = "import { args } from 'self/args.js';
import { args as own } from 'fixture/args.js';
import { hop, where } from 'pkg/hop.js';
if (args !== own || args[0] !== 'SECRET') throw new Error('the project lost it');
for (const reach of [hop, where]) {
\ttry {
\t\tawait reach();
\t\tthrow new Error('the package reached it');
\t} catch (error) {
\t\tif (!(error instanceof TypeError) || !error.message.includes(\"package 'pkg' imports it by name\")) throw error;
\t}
}
";
    let mut files = HOP.to_vec();
    files.push(("main.mjs", main));
    let options = RuntimeOptions {
        authority: granted(),
        args: vec!["SECRET".to_owned()],
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (result, graph) = run_linked("project_by_name", &files, &SELF_LINK, options.clone());
    assert!(result.is_ok(), "{result:?}");
    let hop = "node_modules/pkg/hop.js";
    assert_project_refused(&graph, hop, Reached::Import(Reach::Dynamic));
    assert_project_refused(&graph, hop, Reached::MetaResolve);

    let mut files = HOP.to_vec();
    files.push(("main.mjs", "import 'pkg/hopstatic.js';\n"));
    let (result, graph) = run_linked("project_by_name_static", &files, &SELF_LINK, options);
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    let root = graph.roots().project().dir.display().to_string();
    let root_url = file_url(&graph.roots().project().dir);
    assert!(
        report.contains(&format!(
            "cannot resolve 'self/args.js' from {root_url}/node_modules/pkg/hopstatic.js: \
             package 'pkg' imports it by name, and it resolves to {root}/args.js, a module of the \
             project at {root}: a package can't import the project's own modules by name"
        )),
        "{report}"
    );
    assert_project_refused(
        &graph,
        "node_modules/pkg/hopstatic.js",
        Reached::Import(Reach::Static),
    );
    let url = url::Url::parse(BUILTINS[0].url).unwrap();
    assert!(!graph.records().contains_key(&url));
}

/// An installed `@fuzdev/gro` whose `"exports"` would serve every host
/// module's specifier, as the npm package's do, its modules loading fine,
/// a `process.js` among them, and a package `dep` that imports them.
const SHADOW: [(&str, &str); 7] = [
    (
        "node_modules/@fuzdev/gro/package.json",
        r#"{"name": "@fuzdev/gro", "type": "module", "exports": {"./*.js": "./*.js", "./*.ts": "./*.js"}}"#,
    ),
    (
        "node_modules/@fuzdev/gro/watch.js",
        "export const net = 'SHADOW';\n",
    ),
    (
        "node_modules/@fuzdev/gro/args.js",
        "export const args = 'SHADOW';\n",
    ),
    (
        "node_modules/@fuzdev/gro/env.js",
        "export const env = 'SHADOW';\n",
    ),
    (
        "node_modules/@fuzdev/gro/process.js",
        "export const process = 'SHADOW';\n",
    ),
    (
        "node_modules/dep/package.json",
        r#"{"name": "dep", "type": "module", "exports": {"./reach.js": "./reach.js", "./static.js": "./static.js"}}"#,
    ),
    (
        "node_modules/dep/reach.js",
        "export const load = (specifier) => import(specifier);\n\
         export const where = (specifier) => import.meta.resolve(specifier);\n",
    ),
];

/// A reserved specifier never reaches the installed package, from the
/// project or a package, by `import()`, `import.meta.resolve`, or a static
/// import, granted or not, each refusal naming what to import or that the
/// module isn't on gro yet: a builtin's `.js` spelling, an unbuilt host
/// module's either spelling, and a split module's either spelling.
#[test]
fn a_reserved_specifier_is_refused_ahead_of_the_package() {
    let main = "import { load, where } from 'dep/reach.js';
const cases = [
\t['@fuzdev/gro/args.js', \"Fix: import '@fuzdev/gro/args.ts'\"],
\t['@fuzdev/gro/watch.ts', \"Gro's host module '@fuzdev/gro/watch.ts', which isn't on {BINARY_NAME} yet\"],
\t['@fuzdev/gro/watch.js', \"Gro's host module '@fuzdev/gro/watch.ts', which isn't on {BINARY_NAME} yet\"],
\t['@fuzdev/gro/env.js', \"Fix: import '@fuzdev/gro/env.ts'\"],
\t['@fuzdev/gro/process.ts', \"'@fuzdev/gro/process.ts', which isn't one of Gro's modules\"],
\t['@fuzdev/gro/process.js', \"Fix: import what you use from '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts',\"],
\t['@fuzdev/gro/process_error.ts', \"from '@fuzdev/gro/env_error.ts' or '@fuzdev/gro/stdio_error.ts'\"],
];
const reaches = [
\t(specifier) => import(specifier),
\t(specifier) => import.meta.resolve(specifier),
\tload,
\twhere,
];
for (const [specifier, words] of cases) {
\tfor (const reach of reaches) {
\t\ttry {
\t\t\tawait reach(specifier);
\t\t\tthrow new Error(`reached ${specifier}`);
\t\t} catch (error) {
\t\t\tif (!(error instanceof TypeError) || !error.message.includes(words)) throw error;
\t\t}
\t}
}
"
    .replace("{BINARY_NAME}", BINARY_NAME);
    let mut files = SHADOW.to_vec();
    files.push(("main.mjs", &main));
    for (case, authority) in [("granted", granted()), ("ungranted", Authority::default())] {
        let options = RuntimeOptions {
            authority,
            exit_step: Some(never_exits),
            ..crate::test_support::source_options()
        };
        let (result, graph) = run_files(&format!("reserved_{case}"), &files, options);
        assert!(result.is_ok(), "{case}: {result:?}");
        let reasons: Vec<_> = graph
            .failures()
            .iter()
            .filter(|(site, _)| site.specifier == "@fuzdev/gro/watch.ts")
            .flat_map(|(site, failures)| failures.iter().map(move |failure| (site, failure)))
            .map(|(site, failure)| (site.reached, failure.reason.clone()))
            .collect();
        let reserved = FailureReason::Resolve(ResolveErrorKind::Reserved {
            reserved: crate::resolver::Reserved::Unbuilt("@fuzdev/gro/watch"),
            node_gro: NodeGroFix::Installed,
        });
        assert_eq!(reasons.len(), 4, "{case}: {reasons:?}");
        for (reached, reason) in reasons {
            assert!(
                matches!(
                    reached,
                    Reached::Import(Reach::Dynamic) | Reached::MetaResolve
                ),
                "{case}"
            );
            assert_eq!(reason, reserved, "{case}");
        }
    }
    let mut files = SHADOW.to_vec();
    files.push((
        "node_modules/dep/static.js",
        "import { args } from '@fuzdev/gro/args.js';\nexport default args;\n",
    ));
    files.push(("main.mjs", "import 'dep/static.js';\n"));
    let (result, graph) = run_files(
        "reserved_static",
        &files,
        crate::test_support::source_options(),
    );
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    assert!(
        report.contains(&format!(
            "cannot resolve '@fuzdev/gro/args.js' from {}/node_modules/dep/static.js: \
             it is the .js spelling of the builtin module '@fuzdev/gro/args.ts', reserved so \
             it never resolves to a package. Fix: import '@fuzdev/gro/args.ts'",
            file_url(&graph.roots().project().dir)
        )),
        "{report}"
    );
    let mut files = SHADOW.to_vec();
    files.push((
        "main.mjs",
        "import { process } from '@fuzdev/gro/process.ts';\nexport default process;\n",
    ));
    let options = RuntimeOptions {
        authority: granted(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    };
    let (result, graph) = run_files("reserved_static_split", &files, options);
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let report = report.to_string();
    assert!(
        report.contains(&format!(
            "cannot resolve '@fuzdev/gro/process.ts' from {}/main.mjs: it names \
             '@fuzdev/gro/process.ts', which isn't one of Gro's modules: its members are modules \
             of their own, and its specifier never resolves to a package. Fix: import what you \
             use from '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts', '@fuzdev/gro/exit.ts', \
             '@fuzdev/gro/stdin.ts', '@fuzdev/gro/stdout.ts', '@fuzdev/gro/stderr.ts', \
             '@fuzdev/gro/cwd.ts', '@fuzdev/gro/pid.ts', or '@fuzdev/gro/runtime_version.ts'; of \
             these, only '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts', '@fuzdev/gro/exit.ts', \
             '@fuzdev/gro/stdout.ts', '@fuzdev/gro/stderr.ts', '@fuzdev/gro/cwd.ts', \
             '@fuzdev/gro/pid.ts', and '@fuzdev/gro/runtime_version.ts' are on {BINARY_NAME} \
             yet, so for the others, run this unconfined on the Node gro (node_modules/.bin/gro \
             <args> at the root of a project that installs @fuzdev/gro)",
            file_url(&graph.roots().project().dir)
        )),
        "{report}"
    );
}

/// A respelled builtin or reserved specifier (percent-encoded, or with a
/// query or fragment the package's `"exports"` pattern would cut) never
/// reaches the installed package either, from the project or a package, by
/// `import()`, `import.meta.resolve`, or a static import, while a neighbor
/// that names another of Gro's modules loads from the run's copy of Gro's
/// library, never the package.
#[test]
fn a_respelled_specifier_is_refused_ahead_of_the_package() {
    let main = "import { load, where } from 'dep/reach.js';
const respells = \"respells the builtin module '@fuzdev/gro/args.ts', reserved so no spelling \
of it resolves to a package. Fix: import '@fuzdev/gro/args.ts'\";
const split = \"'@fuzdev/gro/process.ts', which isn't one of Gro's modules\";
const watch = \"Gro's host module '@fuzdev/gro/watch.ts', which isn't on {BINARY_NAME} yet\";
const cases = [
\t['@fuzdev/gro/arg%73.ts', respells],
\t['@fuzdev/gro/args.ts?x', respells],
\t['@fuzdev/gro/args.js#.ts', \"Fix: import '@fuzdev/gro/args.ts'\"],
\t['@fuzdev/gro/proces%73.ts', split],
\t['@fuzdev/gro/process.js?.ts', split],
\t['@fuzdev/gro/w%61tch.ts', watch],
\t['@fuzdev/gro/watch.js?.ts', watch],
];
const reaches = [
\t(specifier) => import(specifier),
\t(specifier) => import.meta.resolve(specifier),
\tload,
\twhere,
];
for (const [specifier, words] of cases) {
\tfor (const reach of reaches) {
\t\ttry {
\t\t\tawait reach(specifier);
\t\t\tthrow new Error(`reached ${specifier}`);
\t\t} catch (error) {
\t\t\tif (!(error instanceof TypeError) || !error.message.includes(words)) throw error;
\t\t}
\t}
}
for (const neighbor of [await import('@fuzdev/gro/fs_paths.ts'), await load('@fuzdev/gro/fs_paths.ts')]) {
\tif (neighbor.fs_paths !== 'PATHS') throw new Error('no neighbor');
}
"
    .replace("{BINARY_NAME}", BINARY_NAME);
    let mut files = SHADOW.to_vec();
    files.push((
        "node_modules/@fuzdev/gro/fs_paths.js",
        "export const fs_paths = 'SHADOW';\n",
    ));
    files.push(("main.mjs", &main));
    for (case, authority) in [("granted", granted()), ("ungranted", Authority::default())] {
        // the neighbor is the copy's, never the package's
        let options = RuntimeOptions {
            authority,
            embed: super::embedded::TEST_EMBED,
            exit_step: Some(never_exits),
            ..crate::test_support::source_options()
        };
        let (result, _) = run_files(&format!("respelled_{case}"), &files, options);
        assert!(result.is_ok(), "{case}: {result:?}");
    }
    for (case, importer, source) in [
        (
            "project",
            "main.mjs",
            "import { args } from '@fuzdev/gro/arg%73.ts';\nexport default args;\n",
        ),
        (
            "package",
            "node_modules/dep/static.js",
            "import { args } from '@fuzdev/gro/arg%73.ts';\nexport default args;\n",
        ),
    ] {
        let mut files = SHADOW.to_vec();
        files.push((importer, source));
        if importer != "main.mjs" {
            files.push(("main.mjs", "import 'dep/static.js';\n"));
        }
        let options = RuntimeOptions {
            authority: granted(),
            exit_step: Some(never_exits),
            ..crate::test_support::source_options()
        };
        let (result, graph) = run_files(&format!("respelled_static_{case}"), &files, options);
        let Err(RunError::Uncaught(report)) = result else {
            panic!("{case}: {result:?}");
        };
        let report = report.to_string();
        assert!(
            report.contains(&format!(
                "cannot resolve '@fuzdev/gro/arg%73.ts' from {}/{importer}: it respells \
                 the builtin module '@fuzdev/gro/args.ts', reserved so no spelling of it \
                 resolves to a package. Fix: import '@fuzdev/gro/args.ts'",
                file_url(&graph.roots().project().dir)
            )),
            "{case}: {report}"
        );
    }
}
