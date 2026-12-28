//! The web-platform-tests of `Headers`, `Request`, `Response`,
//! `ReadableStream`, `TransformStream`, `structuredClone`, and
//! `WebAssembly`'s streaming functions, upstream's own files at the commit
//! `wpt/pin.json` names, each run whole by `gro run`.
//!
//! None of them is in the repo: `cargo xtask fetch-wpt`, which `check-rust`
//! and `build --verify` run first, puts them in `target/wpt/`, and without
//! them, or with another pin's, this fails naming that command. Each `.any.js`
//! file is run in a process of its own, as one module: upstream's harness
//! (`testharness.js`), the helpers the file's `META: script` lines name, and
//! the file, none of them edited, between a prologue and an epilogue that
//! print each case's result (`wpt/suite.rs`). The tests the pin names as
//! `served` need upstream's server, and are `net_helper`'s to run
//! (`net_helper/served.rs`).
//!
//! Every case must pass but those `wpt/expectations.json` lists, each with
//! its reason, by file: under `cases`, by name; as `every_case`, for a file
//! none of whose cases can pass; or as `load`, for one that ends before it
//! reports any. The list is held to the run both ways: a listed case that
//! passes or no longer exists fails, as does a listed file that isn't pinned,
//! a file that runs no case, and one that ends early and isn't listed.
//!
//! Upstream's lists of MIME types are run apart, by [`MIME_TYPES`]: the tests
//! that read them there need `fetch`, `Request`, or a window.

#![expect(clippy::panic, reason = "a test's setup fails by panicking")]

#[path = "wpt/suite.rs"]
mod suite;
mod support;

use serde_json::Value;
use suite::{Case, Expected, cases, failed_first, module, problems, require_files};
use support::{Scratch, fgro_command, spawn};

/// What makes a blob of a response for each entry of upstream's lists of MIME
/// types, `parsed` and `extracted`, bound ahead of it, and prints how many it
/// made and those whose type isn't the entry's: the header, the blob's type,
/// and the one expected. A blob's type is what `Blob`'s constructor makes of
/// the one the header gives: in lower case, and empty when it holds a
/// character that isn't printable ASCII.
const MIME_TYPES: &str = r"
let count = 0;
const wrong = [];
const check = async (values, type) => {
	const headers = values.map((value) => ['content-type', value]);
	const blob = await new Response(null, {headers}).blob();
	const expected = /^[\x20-\x7e]*$/.test(type ?? '') ? (type ?? '').toLowerCase() : '';
	count++;
	if (blob.type !== expected) wrong.push([values, blob.type, expected]);
};
for (const entry of parsed) {
	// a heading
	if (typeof entry === 'string') continue;
	const value = entry.input.replace(/^[\t\n\r ]+|[\t\n\r ]+$/g, '');
	// what no header can hold
	if (/[\0\n\r]|[^\0-\xff]/.test(value)) continue;
	await check([entry.input], entry.output);
}
for (const {contentType, mimeType} of extracted) {
	await check(contentType, mimeType);
	await check([contentType.join(', ')], mimeType);
}
console.log(JSON.stringify({count, wrong}));
";

/// The entries of `mimesniff`'s lists a header can't hold as one type, each as
/// [`MIME_TYPES`] prints it: a comma outside a quoted string ends a value, so
/// the header holds two, the first of them a type.
const TWO_VALUES: [&str; 2] = [
    r#"[["x/x;,=x;bonus=x"],"x/x","x/x;bonus=x"]"#,
    r#"[["x/x;x=,;bonus=x"],"x/x","x/x;x=\",\";bonus=x"]"#,
];

/// The fetched file at `path`, a path of upstream's tree.
fn read(path: &str) -> String {
    let path = suite::files().join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Every pinned test that needs no server passes but what's listed, and
/// everything listed fails.
#[test]
fn the_web_platform_tests_pass_but_the_ones_listed() {
    let scratch = Scratch::new("wpt", &[]);
    suite::hold(false, |path| {
        let file = scratch.0.join(path.replace('/', "_") + ".mjs");
        let module = module(path, "http://web-platform.test/fetch/api/", "", read);
        std::fs::write(&file, module).unwrap();
        let output = spawn(fgro_command(&["run", file.to_str().unwrap()]), b"");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (text(&output.stdout), text(&output.stderr))
    });
}

/// The type of a response's blob is the one upstream's lists give for its
/// `Content-Type`: `mimesniff`'s, how one type is parsed and written, but for
/// [`TWO_VALUES`], and `fetch`'s, which of several counts, in a header each and
/// in one together.
#[test]
fn a_blob_s_type_is_the_one_the_lists_of_mime_types_give() {
    require_files();
    let list = |path: &str| -> Vec<Value> { serde_json::from_str(&read(path)).unwrap() };
    let mut parsed = list("mimesniff/mime-types/resources/mime-types.json");
    parsed.extend(list(
        "mimesniff/mime-types/resources/generated-mime-types.json",
    ));
    let extracted = list("fetch/content-type/resources/content-types.json");
    let module = format!(
        "const parsed = {};\nconst extracted = {};\n{MIME_TYPES}",
        Value::from(parsed),
        Value::from(extracted)
    );
    let scratch = Scratch::new("mime_types", &[("types.mjs", &module)]);
    let output = spawn(fgro_command(&["run", &scratch.path("types.mjs")]), b"");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let made: Value = serde_json::from_slice(&output.stdout).unwrap();
    let wrong: Vec<String> = made["wrong"]
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    assert_eq!(wrong, TWO_VALUES, "{}", wrong.join("\n"));
    assert_ne!(made["count"], 0);
}

/// Each way a run can differ from the list is a problem, and nothing else.
#[test]
fn a_run_is_held_to_the_list_both_ways() {
    let report = |cases: &str| {
        cases_of(&format!(
            "printed\n{{\"cases\":[{cases}],\"status\":0,\"message\":null}}\n"
        ))
    };
    let ran = || {
        report(r#"{"name":"a","status":0,"message":null},{"name":"b","status":1,"message":"why"}"#)
    };
    let listed =
        |names: &[&str]| Expected::Cases(names.iter().map(|name| (*name).to_owned()).collect());
    let none: [String; 0] = [];
    assert_eq!(problems(&listed(&["b"]), ran(), ""), none);
    assert_eq!(problems(&Expected::Load, cases_of("printed\n"), ""), none);
    let came = r#"{"name":"a","status":0,"message":null}
{"name":"b","status":1,"message":"why"}
printed"#;
    assert_eq!(failed_first(came), [r#"failed: "b": "why""#]);
    for (expected, reported, problem) in [
        (Expected::Pass, ran(), r#"failed: b: "why""#),
        (listed(&["a", "b"]), ran(), "is listed, and passes: a"),
        (listed(&["b", "c"]), ran(), "is listed, and isn't a case: c"),
        (Expected::EveryCase, ran(), "is listed, and passes: a"),
        (
            Expected::Load,
            ran(),
            "is listed as `load`, and reports its cases",
        ),
        (Expected::Pass, report(""), "ran no case"),
        (Expected::EveryCase, report(""), "ran no case"),
        (
            Expected::Pass,
            None,
            "didn't end with a report of its cases: stderr",
        ),
        (
            Expected::EveryCase,
            None,
            "didn't end with a report of its cases: stderr",
        ),
        (
            Expected::Pass,
            cases_of("{\"cases\":[],\"status\":1,\"message\":\"no\"}"),
            r#"the harness failed: "no""#,
        ),
    ] {
        assert_eq!(problems(&expected, reported, "stderr"), [problem]);
    }
}

/// [`cases`], under a name a closure's parameter doesn't take.
fn cases_of(stdout: &str) -> Option<Result<Vec<Case>, String>> {
    cases(stdout)
}
