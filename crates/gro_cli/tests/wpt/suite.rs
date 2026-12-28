//! What the two runs of the web-platform-tests share, `tests/wpt.rs`'s and
//! `tests/net_helper/served.rs`'s: the pinned files, the module that runs a
//! test, and the list its cases are held to.

// clippy's test allowance covers `#[test]` functions, not their helpers
#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]
#![expect(clippy::panic, reason = "a test's setup fails by panicking")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

/// The files' pin, as [`require_files`] compares it with what was fetched.
const PIN: &str = include_str!("pin.json");

/// The cases that don't pass, each with its reason.
const EXPECTATIONS: &str = include_str!("expectations.json");

/// What runs before the harness: the printers a case can't replace, `self`,
/// which gro has no global for, what upstream's server defines ahead of an
/// `.any.js` file; the base URL upstream's server gives a page, which gro
/// has none of, for a `Request` of a relative URL alone, so any other URL is
/// gro's own to take or refuse; and the globals a helper and a test make by
/// assigning to them with no declaration, which a module refuses unless they
/// exist. The base is put in place of `BASE`.
const PROLOGUE: &str = "const print = console.log;
const to_json = JSON.stringify;
globalThis.self = globalThis;
self.GLOBAL = {isWindow: () => false, isWorker: () => false, isShadowRealm: () => false};
const to_absolute = (url) => {
	const base = 'BASE';
	const is_relative =
		!(url instanceof Request) && !URL.canParse(url) && URL.canParse(url, base);
	return is_relative ? new URL(url, base).href : url;
};
self.Request = new Proxy(Request, {
	construct(target, args, new_target) {
		const [url, ...rest] = args;
		// with no arguments there's no URL, which is gro's to refuse
		return Reflect.construct(
			target,
			args.length > 0 ? [to_absolute(url), ...rest] : args,
			new_target
		);
	}
});
for (const name of ['idx', 'result', 'structuredCloneBatteryOfTests']) self[name] = undefined;
";

/// What runs after the harness: its own timeout off, since `spawn` has one,
/// each case's result printed as it comes, for a run that ends before the rest,
/// and the results' collection.
const COLLECT: &str = "
setup({explicit_timeout: true});
add_result_callback(({name, status, message}) => print(to_json({name, status, message})));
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

/// The fetched files' directory.
pub fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wpt/files")
}

/// What `ready.json` says of the pinned files, which are in place, or this fails
/// naming the command that puts them there.
pub fn require_files() -> Value {
    const FIX: &str = "run `cargo xtask fetch-wpt`";
    let ready = files().with_file_name("ready.json");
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
    ready
}

/// The module that runs the test `path`, whose page's URL is `base`: each file
/// is what `read` gives for its path, and `setup` runs ahead of the harness.
pub fn module(path: &str, base: &str, setup: &str, read: impl Fn(&str) -> String) -> String {
    let test = read(path);
    let (parent, _) = path.rsplit_once('/').unwrap();
    let mut module = format!(
        "{}{setup}{}{COLLECT}",
        PROLOGUE.replace("BASE", base),
        read("resources/testharness.js")
    );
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
pub enum Expected {
    /// Nothing: every case passes.
    #[default]
    Pass,
    /// It ends before it reports its cases, none of which had failed.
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
pub type Case = (String, Option<String>);

/// The cases `stdout`, a run's, reports, or `None` when it reports none.
pub fn cases(stdout: &str) -> Option<Result<Vec<Case>, String>> {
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

/// The cases that failed, by the lines `stdout` has for each as its result came:
/// what a file listed as `load` is still held to.
pub fn failed_first(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|case| case["name"].is_string() && case["status"] != 0)
        .map(|case| format!("failed: {}: {}", case["name"], case["message"]))
        .collect()
}

/// What's wrong with a run of a file that `expected` describes, a line each:
/// `reported` is what it reported, and `stderr` what it printed.
pub fn problems(
    expected: &Expected,
    reported: Option<Result<Vec<Case>, String>>,
    stderr: &str,
) -> Vec<String> {
    let cases = match (reported, expected) {
        (None, Expected::Load) => return Vec::new(),
        (None, _) => return vec![format!("didn't end with a report of its cases: {stderr}")],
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

/// The pinned tests, by path: those that need no server, each `.any.js` file the
/// pin doesn't name as `served`, and those it does.
fn tests() -> (Vec<String>, Vec<String>) {
    let ready = require_files();
    let pin: Value = serde_json::from_str(PIN).unwrap();
    let served: Vec<String> = pin["served"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| path.as_str().unwrap().to_owned())
        .collect();
    let alone = ready["files"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|path| path.ends_with(".any.js") && !served.contains(path))
        .cloned()
        .collect();
    (alone, served)
}

/// Runs each pinned test, the served ones or the others, several at once, by
/// `run`, which gives what it printed and why it ended, and fails unless each
/// passes but for what's listed, and everything listed fails.
pub fn hold(is_served: bool, run: impl Fn(&str) -> (String, String) + Sync) {
    let (alone, served) = tests();
    let expectations = expectations();
    let unpinned: Vec<&String> = expectations
        .keys()
        .filter(|file| !alone.contains(file) && !served.contains(file))
        .collect();
    assert!(unpinned.is_empty(), "listed, and not pinned: {unpinned:?}");
    let ran = if is_served { served } else { alone };
    assert!(!ran.is_empty(), "no test is pinned");
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|threads| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            threads.spawn(|| {
                while let Some(path) = ran.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (printed, ended) = run(path);
                    let expected = expectations.get(path).unwrap_or(&Expected::Pass);
                    let mut problems = problems(expected, cases(&printed), &ended);
                    if matches!(expected, Expected::Load) {
                        problems.extend(failed_first(&printed));
                    }
                    found.lock().unwrap().extend(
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
