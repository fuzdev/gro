//! Tests for JSON modules: a `.json` file imported `with {type: 'json'}`
//! loads through the same resolution, identity, and record as any module,
//! its one export the `default` V8's JSON parse makes; one imported with no
//! `type` or another value is refused when it loads, before it's read.

use super::builtins::run_files;
use crate::loader::graph::{FailureReason, LoadFailure, ModuleTypeMismatch, Reached, Record};
use crate::resolver::{ModuleFormat, ResolveErrorKind};
use crate::test_support::{file_url, never_exits, run_authority};
use crate::{RunError, RuntimeOptions};

/// `gro run`'s options.
fn options() -> RuntimeOptions {
    RuntimeOptions {
        authority: run_authority(),
        exit_step: Some(never_exits),
        ..crate::test_support::source_options()
    }
}

/// A JSON module loads by a static import and `import()` alike, one object
/// per URL, a query making another, a leading byte order mark dropped, a
/// package's by its `"exports"`, its namespace holding only `default`, and
/// `import.meta.resolve` names its URL; the graph records its format and
/// the hash of its bytes.
#[test]
fn a_json_module_loads_with_type_json() {
    let main = "import data from './d.json' with { type: 'json' };
import * as namespace from './d.json' with { type: 'json' };
import marked from './bom.json' with { type: 'json' };
import packaged from 'pkg/data.json' with { type: 'json' };
const failures = [];
const check = (name, ok) => { if (!ok) failures.push(name); };
check('value', JSON.stringify(data) === '{\"a\":[1,true,null],\"b\":\"\\u00e9\"}');
check('namespace', JSON.stringify(Object.keys(namespace)) === '[\"default\"]' && namespace.default === data);
check('one object per URL', (await import('./d.json', { with: { type: 'json' } })).default === data);
check('a query is another module', (await import('./d.json?v=2', { with: { type: 'json' } })).default !== data);
check('a byte order mark', marked === 7);
check('a package', packaged.from === 'pkg');
check('resolve', import.meta.resolve('./d.json') === new URL('./d.json', import.meta.url).href);
if (failures.length > 0) throw new Error(failures.join(', '));
";
    let files = [
        ("main.mjs", main),
        ("d.json", "{\"a\": [1, true, null], \"b\": \"\u{e9}\"}\n"),
        ("bom.json", "\u{feff}7"),
        (
            "node_modules/pkg/package.json",
            r#"{"name": "pkg", "exports": {"./data.json": "./data.json"}}"#,
        ),
        ("node_modules/pkg/data.json", r#"{"from": "pkg"}"#),
    ];
    let (result, graph) = run_files("json_loads", &files, options());
    assert!(result.is_ok(), "{result:?}");
    let url = url::Url::from_file_path(graph.roots().project().dir.join("d.json")).unwrap();
    let Some(Record::Module(module)) = graph.records().get(&url) else {
        panic!("{:?}", graph.records());
    };
    let loaded = module.loaded.unwrap();
    assert_eq!(loaded.format, ModuleFormat::Json);
    assert_eq!(
        loaded.hash,
        blake3::hash("{\"a\": [1, true, null], \"b\": \"\u{e9}\"}\n".as_bytes())
    );
    assert!(graph.failures().is_empty(), "{:?}", graph.failures());
}

/// A `.json` file imported with no `type`, or another value, is refused
/// when it loads, a static import failing the run and `import()` a
/// `TypeError` the program catches; a name it doesn't export fails to
/// link; and only `.json` exactly is a JSON module.
#[test]
fn a_json_module_is_refused_without_type_json() {
    let refusals = [
        (
            "untyped",
            "import './d.json';\n",
            "a .json file loads only as a JSON module. Fix: import it with {type: 'json'}",
            ModuleTypeMismatch::Untyped,
        ),
        (
            "text",
            "import './d.json' with { type: 'text' };\n",
            "the import attribute type 'text' is not supported; only 'json' is, for a .json file",
            ModuleTypeMismatch::Unsupported,
        ),
    ];
    for (case, main, refusal, mismatch) in refusals {
        let files = [("main.mjs", main), ("d.json", "{}")];
        let (result, graph) = run_files(&format!("json_refused_{case}"), &files, options());
        let Err(RunError::Uncaught(report)) = result else {
            panic!("{case}: {result:?}");
        };
        let report = report.to_string();
        let dir = file_url(&graph.roots().project().dir);
        assert!(
            report.contains(&format!("cannot load {dir}/d.json: {refusal}")),
            "{case}: {report}"
        );
        let reasons: Vec<_> = graph.failures().values().flatten().collect();
        assert_eq!(reasons.len(), 1, "{case}: {reasons:?}");
        assert_eq!(
            reasons[0].reason,
            FailureReason::Load(LoadFailure::ModuleType(mismatch)),
            "{case}"
        );
    }
    let main = "const failures = [];
const refused = async (name, f, expected) => {
\ttry {
\t\tawait f();
\t\tfailures.push(`${name}: imported`);
\t} catch (error) {
\t\tif (!(error instanceof TypeError) || !String(error.message).includes(expected)) failures.push(`${name}: ${error}`);
\t}
};
await refused('untyped', () => import('./d.json'), 'a .json file loads only as a JSON module');
await refused('bytes', () => import('./d.json', { with: { type: 'bytes' } }), \"the import attribute type 'bytes' is not supported\");
await refused('upper case', () => import('./d.JSON', { with: { type: 'json' } }), \"the extension '.JSON' does not load as a module\");
try {
\tawait import('./named.mjs');
\tfailures.push('named: imported');
} catch (error) {
\tif (!(error instanceof SyntaxError) || !String(error.message).includes(\"'a'\")) failures.push(`named: ${error}`);
}
if (failures.length > 0) throw new Error(failures.join('\\n'));
";
    let files = [
        ("main.mjs", main),
        ("d.json", "{\"a\": 1}"),
        ("d.JSON", "{\"a\": 1}"),
        (
            "named.mjs",
            "import { a } from './d.json' with { type: 'json' };\nexport default a;\n",
        ),
    ];
    let (result, graph) = run_files("json_refused_dynamic", &files, options());
    assert!(result.is_ok(), "{result:?}");
    let reasons: Vec<_> = graph
        .failures()
        .iter()
        .filter(|(site, _)| site.reached != Reached::MetaResolve)
        .flat_map(|(_, failures)| failures)
        .map(|failure| failure.reason.clone())
        .collect();
    assert!(
        reasons.contains(&FailureReason::Resolve(
            ResolveErrorKind::UnsupportedExtension("JSON".to_owned())
        )),
        "{reasons:?}"
    );
}

/// A JSON module that fails to parse fails with V8's `SyntaxError`, its
/// message led by the module's path, percent-decoded, as Node's is: a
/// static import failing the run and `import()` the error the program
/// catches, its `stack` led by the same text.
#[test]
fn a_json_module_that_fails_to_parse_names_its_path() {
    let parse = "Expected double-quoted property name in JSON at position 8 (line 1 column 9)";
    let files = [
        ("main.mjs", "import './bad.json' with { type: 'json' };\n"),
        ("bad.json", "{\"a\": 1,,}\n"),
    ];
    let (result, graph) = run_files("json_parse_static", &files, options());
    let Err(RunError::Uncaught(report)) = result else {
        panic!("{result:?}");
    };
    let path = graph.roots().project().dir.join("bad.json");
    assert!(
        report
            .to_string()
            .contains(&format!("SyntaxError: {}: {parse}", path.display())),
        "{report}"
    );
    let main = format!(
        "let error;
try {{
\tawait import('./sp%20ace/b%2525.json', {{ with: {{ type: 'json' }} }});
}} catch (caught) {{
\terror = caught;
}}
const expected = decodeURIComponent(new URL('./sp%20ace/b%2525.json', import.meta.url).pathname) + ': {parse}';
if (!(error instanceof SyntaxError)) throw new Error(`not a SyntaxError: ${{error}}`);
if (error.message !== expected) throw new Error(`message: ${{error.message}}`);
if (!error.stack.startsWith(`SyntaxError: ${{expected}}`)) throw new Error(`stack: ${{error.stack}}`);
"
    );
    let files = [
        ("main.mjs", main.as_str()),
        ("sp ace/b%25.json", "{\"a\": 1,,}\n"),
    ];
    let (result, _) = run_files("json_parse_dynamic", &files, options());
    assert!(result.is_ok(), "{result:?}");
}
