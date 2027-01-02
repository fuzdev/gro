//! The failure kinds of an envelope: `link`, `module_threw`, `export_missing`,
//! `serialize`, late work, and the hints that name a fix.

use serde_json::json;

use crate::support::Scratch;
use crate::{driven, eval, fixtures_frame_url, fixtures_url, spawn_eval};

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_static_import_that_does_not_resolve_is_a_resolve_exiting_1() {
    let run = eval(&["import_missing.js"]);
    run.assert_failed("resolve", 1);
    assert_eq!(run.envelope["error"]["specifier"], "./missing.js");
    assert_eq!(
        run.envelope["error"]["importer"],
        format!("{}/import_missing.js", fixtures_url())
    );
}

/// Eval imports no builtin module, so a host module's import is refused at link
/// time, naming the grant, as a `resolve`; with an import attribute it is
/// refused first, as a `link`, as a file's attribute is.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_host_module_import_is_a_resolve_naming_the_grant_or_a_link_with_attributes() {
    let run = eval(&["import_args.js"]);
    run.assert_failed("resolve", 1);
    let importer = format!("{}/import_args.js", fixtures_url());
    assert_eq!(
        run.message(),
        format!(
            "cannot import '@fuzdev/gro/args.ts' from {importer}: it needs the grant 'args', \
             and eval imports no builtin module"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "@fuzdev/gro/args.ts");
    assert_eq!(run.envelope["error"]["importer"], importer);
    // the exit module's too, so no eval ends its process by it
    let run = eval(&["import_exit.js"]);
    run.assert_failed("resolve", 1);
    let importer = format!("{}/import_exit.js", fixtures_url());
    assert_eq!(
        run.message(),
        format!(
            "cannot import '@fuzdev/gro/exit.ts' from {importer}: it needs the grant 'exit', \
             and eval imports no builtin module"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "@fuzdev/gro/exit.ts");
    let run = eval(&["import_args_attribute.js"]);
    run.assert_failed("link", 1);
    let importer = format!("{}/import_args_attribute.js", fixtures_url());
    assert_eq!(
        run.message(),
        format!(
            "cannot import '@fuzdev/gro/args.ts' from {importer}: a builtin module takes no \
             import attributes"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "@fuzdev/gro/args.ts");
    assert_eq!(run.envelope["error"]["importer"], importer);
}

/// Eval imports no builtin module, a grant-free one included: a static
/// import of each grant-free row of the table is refused at link time as a
/// `resolve` whose message names no grant, the envelope's error naming the
/// specifier and the importer and carrying nothing else; and an `import()`
/// of any builtin is refused by eval's own rule first, as every `import()`
/// is.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_grant_free_builtin_is_a_resolve_and_its_dynamic_import_eval_s_own_refusal() {
    use gro_runtime::resolver::BUILTINS;

    let grant_free: Vec<&str> = BUILTINS
        .iter()
        .filter(|builtin| builtin.grant.is_none())
        .map(|builtin| builtin.specifier)
        .collect();
    assert!(grant_free.contains(&"@fuzdev/gro/cwd.ts"), "{grant_free:?}");
    let sources: Vec<(String, String)> = grant_free
        .iter()
        .enumerate()
        .map(|(i, specifier)| {
            (
                format!("static_{i}.js"),
                format!("import * as ns from '{specifier}';\nexport default Object.keys(ns);\n"),
            )
        })
        .collect();
    let specifiers: Vec<&str> = BUILTINS.iter().map(|builtin| builtin.specifier).collect();
    let dynamic = format!(
        "const caught = [];\n\
         for (const specifier of {}) {{\n\
         \ttry {{\n\t\tawait import(specifier);\n\t\tcaught.push('imported');\n\t}} catch (error) {{\n\
         \t\tcaught.push(`${{error instanceof TypeError}} ${{error.message}}`);\n\t}}\n}}\n\
         export default caught;\n",
        serde_json::to_string(&specifiers).unwrap()
    );
    let mut files = vec![
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("dynamic.js", dynamic.as_str()),
    ];
    files.extend(
        sources
            .iter()
            .map(|(file, source)| (file.as_str(), source.as_str())),
    );
    let scratch = Scratch::new("grant_free", &files);
    let root_url = scratch.url();
    for (specifier, (file, _)) in grant_free.iter().zip(&sources) {
        let run = eval(&[&scratch.path(file)]);
        run.assert_failed("resolve", 1);
        let importer = format!("{root_url}/{file}");
        assert_eq!(
            run.envelope["error"],
            json!({
                "kind": "resolve",
                "message": format!(
                    "cannot import '{specifier}' from {importer}: eval imports no builtin module"
                ),
                "specifier": specifier,
                "importer": importer,
            }),
            "{specifier}"
        );
        assert_eq!(run.envelope["access"], json!({"dynamic": []}));
        let mut keys: Vec<&str> = run
            .envelope
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["access", "entry", "error", "eval_protocol", "ok", "runtime"],
            "{specifier}"
        );
        assert!(run.stderr.is_empty(), "{}", run.stderr);
    }
    let run = eval(&[&scratch.path("dynamic.js")]);
    let importer = format!("{root_url}/dynamic.js");
    let refusals: Vec<String> = specifiers
        .iter()
        .map(|specifier| {
            format!(
                "true cannot import '{specifier}' from {importer}: import() is refused in eval, \
                 whatever it names. Fix: import the module with a static import"
            )
        })
        .collect();
    run.assert_value(&json!(refusals));
    // the envelope lists them by specifier, whatever the table's order
    let mut sorted = specifiers.clone();
    sorted.sort_unstable();
    let listed: Vec<_> = sorted
        .iter()
        .map(|specifier| json!({"specifier": specifier, "importer": importer}))
        .collect();
    assert_eq!(run.envelope["access"], json!({"dynamic": listed}));
}

/// An import attribute under any key but `type` is refused before the
/// specifier resolves, as a `link` naming the key, a file's and a builtin
/// module's alike.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn an_attribute_under_another_key_is_a_link_naming_it() {
    for (fixture, specifier) in [
        ("import_attribute_key.js", "./value.js"),
        ("import_args_attribute_key.js", "@fuzdev/gro/args.ts"),
    ] {
        let run = eval(&[fixture]);
        run.assert_failed("link", 1);
        let importer = format!("{}/{fixture}", fixtures_url());
        assert_eq!(
            run.message(),
            format!(
                "cannot import '{specifier}' from {importer}: the import attribute 'x' is not \
                 supported; only 'type' is"
            )
        );
        assert_eq!(run.envelope["error"]["specifier"], specifier);
        assert_eq!(run.envelope["error"]["importer"], importer);
    }
}

/// A `.json` file imported `with {type: 'json'}` loads as a JSON module,
/// its value the parsed data; one imported with no `type`, or `type: 'json'`
/// on a JS file, is a `link` refused before it's read, the error naming the
/// module and its importer; and one that fails to parse is a `link` naming
/// its path.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_json_module_loads_and_a_mismatched_type_is_a_link() {
    eval(&["import_json.js"]).assert_value(&json!({"a": 1}));
    let url = fixtures_url();
    let frame = fixtures_frame_url();
    for (fixture, module, refusal) in [
        (
            "import_json_untyped.js",
            "data.json",
            "a .json file loads only as a JSON module. Fix: import it with {type: 'json'}",
        ),
        (
            "import_attribute_mapped_dep.js",
            "value.js",
            "it is imported with {type: 'json'}, and only a .json file loads as a JSON module. \
             Fix: drop the type to import it as a module, or rename the data file to .json",
        ),
    ] {
        let run = eval(&[fixture]);
        run.assert_failed("link", 1);
        assert_eq!(
            run.message(),
            format!("cannot load {frame}/{module}: {refusal}"),
            "{fixture}"
        );
        assert_eq!(
            run.envelope["error"]["specifier"],
            format!("{url}/{module}"),
            "{fixture}"
        );
        assert_eq!(
            run.envelope["error"]["importer"],
            format!("{url}/{fixture}"),
            "{fixture}"
        );
    }
    let scratch = Scratch::new(
        "json_parse",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "config.js",
                "import data from './bad.json' with { type: 'json' };\nexport default data;\n",
            ),
            ("bad.json", "{\"a\": 1,,}\n"),
        ],
    );
    let run = eval(&[&scratch.path("config.js")]);
    run.assert_failed("link", 1);
    assert_eq!(
        run.message(),
        format!(
            "Uncaught SyntaxError: {}: Expected double-quoted property name in JSON at position \
             8 (line 1 column 9)",
            scratch.path("bad.json")
        )
    );
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_graph_that_does_not_link_is_a_link() {
    let run = eval(&["syntax_error.mjs"]);
    run.assert_failed("link", 1);
    assert!(
        run.message().starts_with("Uncaught SyntaxError: "),
        "{}",
        run.message()
    );
    let run = eval(&["enum.ts"]);
    run.assert_failed("link", 1);
    assert!(
        run.message().starts_with("cannot strip an enum."),
        "{}",
        run.message()
    );
    let url = format!("{}/enum.ts", fixtures_url());
    assert_eq!(run.envelope["error"]["specifier"], url);
    assert_eq!(run.envelope["error"]["at"], format!("{url}:1:1"));
}

/// A strip's position in the message, which a person reads, spells the
/// module percent-decoded, as a frame does, while the fields a caller
/// parses, `at` and `specifier`, keep its URL, which a decoded `#` would
/// cut short.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_link_s_message_prints_its_position_decoded_and_its_fields_encoded() {
    let scratch = Scratch::new(
        "sp ace#hash%25",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            ("enum.ts", "export enum Color {\n\tRed\n}\n"),
        ],
    );
    let run = eval(&[&scratch.path("enum.ts")]);
    run.assert_failed("link", 1);
    let (url, frame) = (
        format!("{}/enum.ts", scratch.url()),
        format!("{}/enum.ts", scratch.frame_url()),
    );
    assert!(url.contains("sp%20ace%23hash%2525"), "{url}");
    assert!(
        run.message().ends_with(&format!("\n    at {frame}:1:1")),
        "{}",
        run.message()
    );
    assert_eq!(run.envelope["error"]["specifier"], url);
    assert_eq!(run.envelope["error"]["at"], format!("{url}:1:1"));
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_throw_is_module_threw() {
    let run = eval(&["throw.js"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.message(),
        format!(
            "Uncaught (in promise) Error: boom\n    at {}/throw.js:3:7",
            fixtures_frame_url()
        )
    );
    // the driver's call throwing
    let run = driven("value.js", "throws.js");
    run.assert_failed("module_threw", 1);
    assert!(
        run.message()
            .starts_with("Uncaught Error: driver boom\n    at default (gro:driver:2:8)"),
        "{}",
        run.message()
    );
}

/// A module's own throw is its `module_threw` over the rejections of the
/// jobs that ran in the drain it threw in, as on Node: as it runs, after an
/// `await` that settles in that drain, or in a later turn; a rejection of
/// an earlier drain is the error, reported before the turn that would
/// resume the module.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_module_s_throw_is_module_threw_over_its_jobs_rejections() {
    let url = fixtures_frame_url();
    for (file, line) in [
        ("throw_after_jobs.js", 8),
        ("throw_after_jobs_await.js", 8),
        ("throw_after_jobs_later_turn.js", 10),
    ] {
        let run = eval(&[file, "--jit"]);
        run.assert_failed("module_threw", 1);
        assert_eq!(
            run.message(),
            format!("Uncaught (in promise) Error: top\n    at {url}/{file}:{line}:7"),
            "{file}"
        );
    }
    let run = eval(&["reject_before_throw.js", "--jit"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.message(),
        format!("Uncaught (in promise) TypeError: early\n    at {url}/reject_before_throw.js:6:8")
    );
}

/// The first rejection no one handled is the error however many came with it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_first_of_very_many_rejections_is_the_error() {
    let run = eval(&["reject_many.js", "--jit"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.message(),
        format!(
            "Uncaught (in promise) Error: e2\n    at {}/reject_many.js:4:49",
            fixtures_frame_url()
        )
    );
}

/// A listener's throw fails the evaluation with the program's own error,
/// reported once the dispatch has finished, the listeners after it run,
/// and the code that dispatched has run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_listener_s_throw_is_module_threw() {
    let run = eval(&["listener_throw.js"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(run.stderr, "second listener\nafter dispatch\n");
    assert!(
        run.message().starts_with(&format!(
            "Uncaught Error: mine\n    at EventTarget.<anonymous> ({}/listener_throw.js:5:8)\n",
            fixtures_frame_url()
        )),
        "{}",
        run.message()
    );
}

/// A listener's throw in the module's evaluation fails it once the
/// microtask queue is empty, the microtasks queued after the dispatch run,
/// as Node reports it; the module's own throw is its failure over the
/// listener's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_listener_s_throw_fails_the_evaluation_once_its_jobs_ran() {
    let url = fixtures_frame_url();
    let order = eval(&["listener_throw_order.js"]);
    order.assert_failed("module_threw", 1);
    assert_eq!(
        order.stderr,
        "sync after dispatch\nmicrotask queued before dispatch\nmicrotask queued after dispatch\n"
    );
    assert!(
        order.message().starts_with(&format!(
            "Uncaught Error: listener\n    at EventTarget.<anonymous> ({url}/listener_throw_order.js:5:8)\n"
        )),
        "{}",
        order.message()
    );
    let top = eval(&["listener_throw_before_throw.js"]);
    top.assert_failed("module_threw", 1);
    assert_eq!(
        top.message(),
        format!(
            "Uncaught (in promise) Error: top\n    at {url}/listener_throw_before_throw.js:7:7"
        )
    );
}

/// A thrown `AggregateError`'s message holds its members in the form
/// `gro run`'s report prints them, after its frames: each member, its
/// frames, and its `cause`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_thrown_aggregate_s_message_holds_its_members() {
    let run = eval(&["aggregate.js"]);
    run.assert_failed("module_threw", 1);
    let url = format!("{}/aggregate.js", fixtures_frame_url());
    assert_eq!(
        run.message(),
        format!(
            "Uncaught (in promise) AggregateError: all\n    at {url}:3:7 {{\n  [errors]: [\n    \
             Error: a\n        at {url}:2:18,\n    TypeError: b\n        at {url}:2:34 {{\n      \
             [cause]: RangeError: c\n          at {url}:2:62\n    }}\n  ]\n}}"
        )
    );
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_missing_export_is_export_missing() {
    let run = eval(&["value.js", "--export", "nope"]);
    run.assert_failed("export_missing", 1);
    assert_eq!(
        run.message(),
        "the module has no export named `nope` to evaluate"
    );
    let run = driven("value.js", "no_default.js");
    run.assert_failed("export_missing", 1);
    // an export that holds `undefined` is present, and doesn't serialize
    let run = eval(&["value.js", "--export", "missing_value"]);
    run.assert_failed("serialize", 1);
    assert_eq!(run.envelope["error"]["at"], "$");
}

#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_value_that_is_not_data_is_serialize() {
    let run = eval(&["function.js"]);
    run.assert_failed("serialize", 1);
    assert_eq!(run.envelope["error"]["at"], "$.a[0].f");
    assert_eq!(
        run.message(),
        "$.a[0].f is a function; the value is data, so call it or write what it returns"
    );
}

/// With no timers, work left after the evaluation is promise jobs, which all
/// run before the value is taken: an error in one, however long the chain
/// before it, fails the evaluation.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn late_work_runs_before_the_value_is_taken() {
    let run = eval(&["late.js"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.message(),
        format!(
            "Uncaught (in promise) Error: late\n    at {}/late.js:7:8",
            fixtures_frame_url()
        )
    );
}

/// A value inside the depth cap serializes even when the walk allocates
/// enough near its deepest level to start a garbage collection.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_deep_value_serializes_through_a_garbage_collection() {
    // nested past what `serde_json` parses, so checked as text
    let run = spawn_eval(&["deep_gc.js"], None, &[]);
    assert_eq!(run.code, 0, "{}\n{}", run.stdout, run.stderr);
    assert!(run.stdout.starts_with(r#"{"eval_protocol":3,"ok":true,"#));
    let value = format!(
        "{}[{}]{}",
        "[".repeat(995),
        vec!["{}"; 100_000].join(","),
        "]".repeat(995)
    );
    assert!(
        run.stdout
            .contains(&format!(r#","value":{value},"access":"#))
    );
}

/// `WebAssembly` undefined in a jitless eval hints at `--jit`, and an
/// uncaught `EvalError` that code generation from strings is off.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn the_hints_name_the_fix() {
    let run = eval(&["wasm_global.js"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.envelope["error"]["hint"],
        "eval runs jitless unless asked, and WebAssembly comes only with V8's JIT: pass --jit to \
         turn it on"
    );
    eval(&["wasm_global.js", "--jit"]).assert_value(&json!("function"));
    let run = eval(&["codegen_uncaught.js"]);
    run.assert_failed("module_threw", 1);
    assert!(
        run.message()
            .starts_with("Uncaught (in promise) EvalError: Code generation from strings"),
        "{}",
        run.message()
    );
    assert_eq!(
        run.envelope["error"]["hint"],
        "eval turns code generation from strings off, with or without --jit: eval(), new \
         Function(), and the other function constructors throw an EvalError; write the code in \
         the module instead"
    );
    // keyed on the class, never the message: an error that only reads like
    // the refusal gets none
    let run = eval(&["codegen_text.js"]);
    run.assert_failed("module_threw", 1);
    assert!(
        run.envelope["error"].get("hint").is_none(),
        "{}",
        run.stdout
    );
    // no hint where there's nothing to add
    let run = eval(&["throw.js"]);
    assert!(
        run.envelope["error"].get("hint").is_none(),
        "{}",
        run.stdout
    );
}

/// gro applies no source map: a throw in a module with an inline map, and a
/// failed import's position in one, are at the positions in the code that
/// ran, never the map's (`original.ts:10:5`).
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn no_source_map_applies() {
    let url = fixtures_url();
    let run = eval(&["mapped.js"]);
    run.assert_failed("module_threw", 1);
    assert_eq!(
        run.message(),
        format!(
            "Uncaught (in promise) Error: mapped\n    at fail ({frame}/mapped_lib.js:2:8)\n    at {frame}/mapped.js:3:1",
            frame = fixtures_frame_url(),
        )
    );
    let run = eval(&["import_attribute_mapped.js"]);
    run.assert_failed("link", 1);
    assert_eq!(
        run.envelope["error"]["at"],
        format!("{url}/import_attribute_mapped_dep.js:1:19")
    );
}

/// A package's bare import of the project's own module, through the
/// project linked into `node_modules`, is a `resolve` naming the package,
/// and `import.meta.resolve` of it from the package throws the same
/// refusal; the project imports the module by that link and by
/// self-reference.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_package_importing_the_project_by_name_is_a_resolve() {
    let scratch = Scratch::new(
        "project_by_name",
        &[
            (
                "package.json",
                r#"{"name": "app", "type": "module", "exports": {"./config.js": "./config.js"}}"#,
            ),
            ("config.js", "export default {name: 'app'};\n"),
            (
                "own.js",
                "import a from 'self/config.js';\nimport b from 'app/config.js';\n\
                 export default {same: a === b, name: a.name};\n",
            ),
            ("hop.js", "import x from 'pkg/hop.js';\nexport default x;\n"),
            (
                "where.js",
                "import {where} from 'pkg/where.js';\nlet message = null;\n\
                 try { where(); } catch (error) { message = error.message; }\n\
                 export default {message};\n",
            ),
            (
                "node_modules/pkg/package.json",
                r#"{"name": "pkg", "type": "module", "exports": {"./hop.js": "./hop.js", "./where.js": "./where.js"}}"#,
            ),
            (
                "node_modules/pkg/hop.js",
                "import config from 'self/config.js';\nexport default config;\n",
            ),
            (
                "node_modules/pkg/where.js",
                "export const where = () => import.meta.resolve('self/config.js');\n",
            ),
        ],
    );
    std::os::unix::fs::symlink("..", scratch.0.join("node_modules/self")).unwrap();
    let root = scratch.0.display();
    let root_url = scratch.url();
    eval(&[&scratch.path("own.js")]).assert_value(&json!({"same": true, "name": "app"}));
    let refusal = format!(
        "cannot resolve 'self/config.js' from {root_url}/node_modules/pkg/hop.js: package \
         'pkg' imports it by name, and it resolves to {root}/config.js, a module of the project \
         at {root}: a package can't import the project's own modules by name, since through one \
         it would reach the grants the project's modules hold"
    );
    let run = eval(&[&scratch.path("hop.js")]);
    run.assert_failed("resolve", 1);
    assert_eq!(run.message(), refusal);
    assert_eq!(run.envelope["error"]["specifier"], "self/config.js");
    let run = eval(&[&scratch.path("where.js")]);
    run.assert_value(&json!({"message": refusal.replace("pkg/hop.js", "pkg/where.js")}));
}

/// A specifier the builtin table reserves, or a respelling of one or of a
/// builtin's, is a `resolve`, with the message `gro run` gives, ahead of
/// eval's refusal of every builtin module, and `import.meta.resolve` of one
/// throws it. (Eval refuses every `import()` before it resolves.)
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_reserved_specifier_is_a_resolve() {
    let scratch = Scratch::new(
        "reserved",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "js_spelling.js",
                "import {args} from '@fuzdev/gro/args.js';\nexport default args;\n",
            ),
            (
                "where.js",
                "let message = null;\n\
                 try { import.meta.resolve('@fuzdev/gro/watch.js'); } catch (error) { message = error.message; }\n\
                 export default {message};\n",
            ),
            (
                "respelled.js",
                "import {args} from '@fuzdev/gro/arg%73.ts';\nexport default args;\n",
            ),
            (
                "split.js",
                "import {process} from '@fuzdev/gro/process.ts';\nexport default process;\n",
            ),
            (
                "where_respelled.js",
                "let message = null;\n\
                 try { import.meta.resolve('@fuzdev/gro/watch.js?.ts'); } catch (error) { message = error.message; }\n\
                 export default {message};\n",
            ),
        ],
    );
    let root_url = scratch.url();
    let run = eval(&[&scratch.path("js_spelling.js")]);
    run.assert_failed("resolve", 1);
    assert_eq!(
        run.message(),
        format!(
            "cannot resolve '@fuzdev/gro/args.js' from {root_url}/js_spelling.js: it is the \
             .js spelling of the builtin module '@fuzdev/gro/args.ts', reserved so it never \
             resolves to a package. Fix: import '@fuzdev/gro/args.ts'"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "@fuzdev/gro/args.js");
    eval(&[&scratch.path("where.js")]).assert_value(&json!({
        "message": format!(
            "cannot resolve '@fuzdev/gro/watch.js' from {root_url}/where.js: it is the .js \
             spelling of the builtin module '@fuzdev/gro/watch.ts', reserved so it never resolves \
             to a package. Fix: import '@fuzdev/gro/watch.ts'"
        )
    }));
    let run = eval(&[&scratch.path("respelled.js")]);
    run.assert_failed("resolve", 1);
    assert_eq!(
        run.message(),
        format!(
            "cannot resolve '@fuzdev/gro/arg%73.ts' from {root_url}/respelled.js: it \
             respells the builtin module '@fuzdev/gro/args.ts', reserved so no spelling of it \
             resolves to a package. Fix: import '@fuzdev/gro/args.ts'"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "@fuzdev/gro/arg%73.ts");
    let run = eval(&[&scratch.path("split.js")]);
    run.assert_failed("resolve", 1);
    assert!(
        run.message().starts_with(&format!(
            "cannot resolve '@fuzdev/gro/process.ts' from {root_url}/split.js: it names \
             '@fuzdev/gro/process.ts', which isn't one of Gro's modules: its members are modules \
             of their own, and its specifier never resolves to a package. Fix: import what you \
             use from '@fuzdev/gro/env.ts', '@fuzdev/gro/args.ts',"
        )),
        "{}",
        run.message()
    );
    eval(&[&scratch.path("where_respelled.js")]).assert_value(&json!({
        "message": format!(
            "cannot resolve '@fuzdev/gro/watch.js?.ts' from {root_url}/where_respelled.js: it \
             is the .js spelling of the builtin module '@fuzdev/gro/watch.ts', reserved so it \
             never resolves to a package. Fix: import '@fuzdev/gro/watch.ts'"
        )
    }));
}

/// A Node built-in's refusal is a `resolve` whose fix offers neither a host
/// module, which eval refuses, nor the Node gro, which has no `eval`: the
/// project's module is told to do without the built-in, a package's to use
/// another version of the package.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a confined eval needs a snapshot build"
)]
fn a_node_builtin_s_fix_names_no_host_module_or_node_gro() {
    let scratch = Scratch::new(
        "node_builtin",
        &[
            ("package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "prefixed.js",
                "import fs from 'node:fs';\nexport default typeof fs;\n",
            ),
            (
                "bare.js",
                "import fs from 'fs';\nexport default typeof fs;\n",
            ),
            (
                "package.js",
                "import x from 'uses_fs';\nexport default x;\n",
            ),
            (
                "node_modules/uses_fs/package.json",
                r#"{"name": "uses_fs", "type": "module", "exports": "./index.js"}"#,
            ),
            (
                "node_modules/uses_fs/index.js",
                "import fs from 'node:fs';\nexport default typeof fs;\n",
            ),
        ],
    );
    let root_url = scratch.url();
    let project_fix = "Fix: an eval's module imports neither a Node built-in nor a host module, \
                       so compute the value without 'node:fs'";
    for (file, specifier, refusal) in [
        (
            "prefixed.js",
            "node:fs",
            "a node: specifier names a Node built-in, and there is no Node compat",
        ),
        (
            "bare.js",
            "fs",
            "it names the Node built-in 'node:fs', which Node resolves ahead of any package \
             named 'fs', and there is no Node compat",
        ),
    ] {
        let run = eval(&[&scratch.path(file)]);
        run.assert_failed("resolve", 1);
        assert_eq!(
            run.message(),
            format!(
                "cannot resolve '{specifier}' from {root_url}/{file}: {refusal}. {project_fix}"
            )
        );
        assert_eq!(run.envelope["error"]["specifier"], specifier);
    }
    let run = eval(&[&scratch.path("package.js")]);
    run.assert_failed("resolve", 1);
    assert_eq!(
        run.message(),
        format!(
            "cannot resolve 'node:fs' from {root_url}/node_modules/uses_fs/index.js: a node: \
             specifier names a Node built-in, and there is no Node compat. Fix: use a version of \
             'uses_fs' that doesn't import it"
        )
    );
    assert_eq!(run.envelope["error"]["specifier"], "node:fs");
}
