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
//! print each case's result ([`PROLOGUE`], [`COLLECT`], [`EPILOGUE`]).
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

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]
#![expect(clippy::panic, reason = "a test's setup fails by panicking")]

mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;
use support::{Scratch, fgro_command, spawn};

/// The files' pin, as [`pinned`] compares it with what was fetched.
const PIN: &str = include_str!("wpt/pin.json");

/// The cases that don't pass, each with its reason.
const EXPECTATIONS: &str = include_str!("wpt/expectations.json");

/// What runs before the harness: the printers a case can't replace, `self`,
/// which gro has no global for, what upstream's server defines ahead of an
/// `.any.js` file, a stand-in for `FormData`, which gro has none of: it
/// only constructs, so a file that makes one for a few of its cases loads and
/// those alone fail; the base URL upstream's server gives a page, which gro
/// has none of, for a `Request` of a relative URL alone, so any other URL is
/// gro's own to take or refuse; and the globals a helper and a test make by
/// assigning to them with no declaration, which a module refuses unless they
/// exist.
const PROLOGUE: &str = "const print = console.log;
const to_json = JSON.stringify;
globalThis.self = globalThis;
self.GLOBAL = {isWindow: () => false, isWorker: () => false, isShadowRealm: () => false};
self.FormData = class FormData {
	append() {}
	toString() {
		throw new Error('gro has no FormData');
	}
};
self.Request = new Proxy(Request, {
	construct(target, args, new_target) {
		const [url, ...rest] = args;
		const base = 'http://web-platform.test/fetch/api/';
		// with no arguments there's no URL, which is gro's to refuse
		const is_relative =
			args.length > 0 &&
			!(url instanceof target) &&
			!URL.canParse(url) &&
			URL.canParse(url, base);
		return Reflect.construct(
			target,
			is_relative ? [new URL(url, base).href, ...rest] : args,
			new_target
		);
	}
});
self.structuredCloneBatteryOfTests = undefined;
self.idx = undefined;
";

/// What runs after the harness: its own timeout off, since `spawn` has one,
/// and the results' collection.
const COLLECT: &str = "
setup({explicit_timeout: true});
const finished = new Promise((resolve) => {
	add_completion_callback((tests, harness) => {
		resolve({
			__proto__: null,
			cases: tests.map(({name, status, message}) => ({name, status, message})),
			status: harness.status,
			message: harness.message
		});
	});
});
";

/// What runs last: every result, on one line.
const EPILOGUE: &str = "
done();
print(to_json(await finished));
";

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

/// The fetched files' directory.
fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wpt")
}

/// The pinned files, by path, relative to `files/` in [`dir`].
fn pinned() -> Vec<String> {
    const FIX: &str = "run `cargo xtask fetch-wpt`";
    let ready = dir().join("ready.json");
    let text = std::fs::read_to_string(&ready).unwrap_or_else(|error| {
        panic!(
            "no web-platform-tests files ({}: {error}): {FIX}",
            ready.display()
        )
    });
    let ready: Value = serde_json::from_str(&text).unwrap();
    assert!(
        ready["pin"].as_str() == Some(PIN),
        "the web-platform-tests files are another pin's: {FIX}"
    );
    ready["files"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn read(path: &str) -> String {
    let path = dir().join("files").join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The module that runs the test `path`.
fn module(path: &str) -> String {
    let test = read(path);
    let (parent, _) = path.rsplit_once('/').unwrap();
    let mut module = format!("{PROLOGUE}{}{COLLECT}", read("resources/testharness.js"));
    for script in test
        .lines()
        .filter_map(|line| line.strip_prefix("// META: script="))
    {
        // `/` is the root of upstream's tree
        let script = script
            .strip_prefix('/')
            .map_or_else(|| join(parent, script), ToOwned::to_owned);
        write!(module, "\n{}", read(&script)).unwrap();
    }
    write!(module, "\n{test}{EPILOGUE}").unwrap();
    module
}

/// `relative` from the directory `parent`, both `/`-separated.
fn join(parent: &str, relative: &str) -> String {
    let mut parts: Vec<&str> = parent.split('/').collect();
    for part in relative.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// What a file is listed for in [`EXPECTATIONS`].
#[derive(Debug, Default)]
enum Expected {
    /// Nothing: every case passes.
    #[default]
    Pass,
    /// It ends before it reports a case.
    Load,
    /// No case of it passes.
    EveryCase,
    /// The cases named don't pass.
    Cases(Vec<String>),
}

/// [`EXPECTATIONS`], by file, each entry of one form and every reason given.
fn expectations() -> BTreeMap<String, Expected> {
    let listed: Value = serde_json::from_str(EXPECTATIONS).unwrap();
    let has_reason = |reason: &Value| reason.as_str().is_some_and(|reason| !reason.is_empty());
    listed
        .as_object()
        .unwrap()
        .iter()
        .map(|(file, entry)| {
            let entry = entry.as_object().unwrap();
            let forms: Vec<(&str, &Value)> = entry
                .iter()
                .map(|(form, value)| (form.as_str(), value))
                .collect();
            let expected = match forms[..] {
                [("load", reason)] if has_reason(reason) => Expected::Load,
                [("every_case", reason)] if has_reason(reason) => Expected::EveryCase,
                [("cases", cases)] => {
                    let cases = cases.as_object().unwrap();
                    assert!(
                        !cases.is_empty() && cases.values().all(has_reason),
                        "{file}: a case with no reason"
                    );
                    Expected::Cases(cases.keys().cloned().collect())
                }
                _ => panic!("{file}: not one of `load`, `every_case`, and `cases`, with a reason"),
            };
            (file.clone(), expected)
        })
        .collect()
}

/// A case's name and, when it didn't pass, the harness's message.
type Case = (String, Option<String>);

/// The cases `stdout`, a run's, reports, or `None` when it reports none.
fn cases(stdout: &str) -> Option<Result<Vec<Case>, String>> {
    let report: Value = serde_json::from_str(stdout.lines().last()?).ok()?;
    let cases = report.get("cases")?.as_array()?;
    if report["status"] != 0 {
        return Some(Err(report["message"].to_string()));
    }
    Some(Ok(cases
        .iter()
        .map(|case| {
            let failed = (case["status"] != 0).then(|| case["message"].to_string());
            (case["name"].as_str().unwrap().to_owned(), failed)
        })
        .collect()))
}

/// What's wrong with a run of a file that `expected` describes, a line each:
/// `reported` is what it reported, and `stderr` what it printed.
fn problems(
    expected: &Expected,
    reported: Option<Result<Vec<Case>, String>>,
    stderr: &str,
) -> Vec<String> {
    let cases = match (reported, expected) {
        (None, Expected::Load) => return Vec::new(),
        (None, _) => return vec![format!("ended before it reported a case: {stderr}")],
        (Some(_), Expected::Load) => {
            return vec!["is listed as `load`, and reports its cases".to_owned()];
        }
        (Some(Err(message)), _) => return vec![format!("the harness failed: {message}")],
        (Some(Ok(cases)), _) if cases.is_empty() => return vec!["ran no case".to_owned()],
        (Some(Ok(cases)), _) => cases,
    };
    let is_listed = |name: &str| match expected {
        Expected::Pass | Expected::Load => false,
        Expected::EveryCase => true,
        Expected::Cases(names) => names.iter().any(|listed| listed == name),
    };
    let mut problems: Vec<String> = cases
        .iter()
        .filter_map(|(name, failed)| match (failed, is_listed(name)) {
            (Some(message), false) => Some(format!("failed: {name}: {message}")),
            (None, true) => Some(format!("is listed, and passes: {name}")),
            _ => None,
        })
        .collect();
    if let Expected::Cases(names) = expected {
        problems.extend(
            names
                .iter()
                .filter(|name| !cases.iter().any(|(case, _)| case == *name))
                .map(|name| format!("is listed, and isn't a case: {name}")),
        );
    }
    problems
}

/// Every pinned test passes but what's listed, and everything listed fails.
#[test]
fn the_web_platform_tests_pass_but_the_ones_listed() {
    let tests: Vec<String> = pinned()
        .into_iter()
        .filter(|path| path.ends_with(".any.js"))
        .collect();
    let expectations = expectations();
    let unpinned: Vec<&String> = expectations
        .keys()
        .filter(|file| !tests.contains(file))
        .collect();
    assert!(unpinned.is_empty(), "listed, and not pinned: {unpinned:?}");
    let scratch = Scratch::new("wpt", &[]);
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|threads| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            threads.spawn(|| {
                while let Some(path) = tests.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let file = scratch.0.join(path.replace('/', "_") + ".mjs");
                    std::fs::write(&file, module(path)).unwrap();
                    let output = spawn(fgro_command(&["run", file.to_str().unwrap()]), b"");
                    let problems = problems(
                        expectations.get(path).unwrap_or(&Expected::Pass),
                        cases(&String::from_utf8_lossy(&output.stdout)),
                        &String::from_utf8_lossy(&output.stderr),
                    );
                    let mut found = found.lock().unwrap();
                    found.extend(
                        problems
                            .into_iter()
                            .map(|problem| format!("{path}: {problem}")),
                    );
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort_unstable();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The type of a response's blob is the one upstream's lists give for its
/// `Content-Type`: `mimesniff`'s, how one type is parsed and written, but for
/// [`TWO_VALUES`], and `fetch`'s, which of several counts, in a header each and
/// in one together.
#[test]
fn a_blob_s_type_is_the_one_the_lists_of_mime_types_give() {
    pinned();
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
            "ended before it reported a case: stderr",
        ),
        (
            Expected::EveryCase,
            None,
            "ended before it reported a case: stderr",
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
