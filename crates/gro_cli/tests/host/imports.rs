//! Every builtin's first import started short of stack
//! (`tests/fixtures/host/forced/`), and every builtin imported in one turn
//! and around an `import defer`: each import gets the one module. A first
//! import from a timer runs none of its caller's queued jobs inside the call.

use gro_runtime::resolver::BUILTINS;
use serde_json::Value;

use crate::support::{Scratch, fgro_command, past_network_note, run_takes_a_proc_grant, spawn};
use crate::{GRANT_ENV, GRANT_NET, GRANT_RUN, fixtures};

/// A project named `name` of the first-import fixtures
/// (`tests/fixtures/host/forced/`), with `modules.js` listing the table's
/// specifiers.
fn forced_project(name: &str) -> Scratch {
    let specifiers: Vec<&str> = BUILTINS.iter().map(|builtin| builtin.specifier).collect();
    let modules = format!(
        "export const SPECIFIERS = {};\n",
        serde_json::to_string(&specifiers).unwrap()
    );
    let read = |file: &str| std::fs::read_to_string(fixtures().join("forced").join(file)).unwrap();
    let sources = FORCED_FILES.map(read);
    let mut files = vec![
        (
            "package.json",
            "{\"name\": \"forced\", \"type\": \"module\"}\n",
        ),
        ("w/.keep", ""),
        ("modules.js", modules.as_str()),
    ];
    files.extend(
        FORCED_FILES
            .into_iter()
            .zip(sources.iter().map(String::as_str)),
    );
    Scratch::new(name, &files)
}

/// The files of `tests/fixtures/host/forced/`.
const FORCED_FILES: [&str; 5] = [
    "sweep.js",
    "forced.js",
    "hostile.js",
    "race.js",
    "static_env_error.js",
];

/// `gro run` of `entry` in `project`, granted [`GRANT_ENV`], [`GRANT_NET`], and
/// [`GRANT_RUN`], in an empty environment: what it printed, parsed as
/// JSON, once it exited `0` with nothing on stderr.
fn run_printing(project: &Scratch, entry: &str) -> Value {
    let mut command = fgro_command(&["run", GRANT_ENV, GRANT_NET, GRANT_RUN, entry]);
    command.env_clear().current_dir(&project.0);
    let output = spawn(command, b"");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let stderr = past_network_note(&stderr);
    let stdout = String::from_utf8(output.stdout).unwrap();
    // the status first: a run a signal ended has no code, and says so
    assert_eq!(
        output.status.code(),
        Some(0),
        "{entry}, {}: {stderr}",
        output.status
    );
    assert_eq!(stderr, "", "{entry}");
    serde_json::from_str(&stdout).unwrap_or_else(|error| panic!("{entry}: {error}: {stdout}"))
}

/// A first import short of stack runs whole, for every row of the table, in
/// a realm nothing patched and in one patched against the host's report of
/// a failure: an `import()` of a builtin nothing has imported runs its
/// backing script on the caller's stack, so with less stack left than that
/// needs `deno_core` builds the module from the event loop instead. Swept
/// up from near the stack's limit a frame at a time, in one turn, every
/// import gets the module, with the row's exports, the same module a later
/// import gets, but nearest the limit, where the engine's own `RangeError`
/// rejects an import whose promise `deno_core` can't make its handler on.
/// Some settle after imports started above them, which built the module on
/// the spot, so those were built from the event loop; none is cut short
/// partway, which would fail with the host's report of the `RangeError`.
/// Nothing is printed on stderr, and the run ends with 0. The sweep starts
/// the first import with every amount of stack left a frame apart, so a
/// build whose builtins need more than the loader leaves them fails here.
#[test]
fn a_first_import_short_of_stack_is_built_from_the_event_loop() {
    if !run_takes_a_proc_grant("a_first_import_short_of_stack") {
        return;
    }
    let project = forced_project("forced");
    for entry in ["forced.js", "hostile.js"] {
        let rows = run_printing(&project, entry);
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(), BUILTINS.len(), "{entry}");
        for (row, builtin) in rows.iter().zip(BUILTINS) {
            assert_eq!(row["specifier"], builtin.specifier, "{entry}");
            assert_eq!(row["other"], serde_json::json!([]), "{entry}: {row}");
            assert!(row["late"].as_u64().unwrap() > 0, "{entry}: {row}");
            let mut exports: Vec<&str> = builtin.exports.to_vec();
            exports.push("default");
            exports.sort_unstable();
            assert_eq!(row["exports"], serde_json::json!(exports), "{entry}: {row}");
            assert_eq!(row["same"], true, "{entry}: {row}");
        }
    }
}

/// Every import of a builtin gets the one module, however its first
/// imports interleave in a turn (`race.js`): ones deep enough in the stack
/// that the module is built from the event loop and one near the top, which
/// builds it on the spot, in either order and three times over; deep ones
/// twice and no shallow one; deep ones and a module importing the builtin
/// statically, loaded in the same turn; a builtin whose module holds the
/// run's handle; and source-phase imports, refused deep and shallow alike,
/// before deep and shallow ones. A host-made class and a handle are the same through
/// every namespace, and in each case where a shallow import started after
/// deep ones, some deep ones settled after it, built from the event loop.
#[test]
fn every_import_of_a_builtin_in_a_turn_gets_one_module() {
    if !run_takes_a_proc_grant("every_import_of_a_builtin_in_a_turn_gets_one_module") {
        return;
    }
    let project = forced_project("race");
    let rows = run_printing(&project, "race.js");
    let rows = rows.as_array().unwrap();
    for row in rows {
        assert_eq!(row["same"], true, "{row}");
        assert_eq!(row["errors"], serde_json::json!([]), "{row}");
        if let Some(late) = row["late"].as_u64() {
            assert!(late > 0, "{row}");
        }
    }
    let case = |name: &str| {
        rows.iter()
            .find(|row| row["case"] == name)
            .unwrap_or_else(|| panic!("{name}: {rows:?}"))
    };
    assert_eq!(case("deep, static")["classes"], true);
    assert_eq!(case("deep, shallow, a handle")["handles"], true);
    assert_eq!(
        case("source phase, then deep, shallow")["sources"],
        serde_json::json!({"imported": 0, "errors": ["ReferenceError"]})
    );
    assert_eq!(rows.len(), 7, "{rows:?}");
}

/// A first `import()` of a builtin runs none of its caller's queued jobs:
/// for every row of the table, each in a timer of its own, a job queued
/// just before the call hasn't run when the call returns, and runs after
/// it, before the import settles, as Node orders an `import()` of one of
/// its builtins. `deno_core` builds and evaluates the module inside the
/// call, and checked its promise after a microtask checkpoint there, which
/// ran the job first (`deno_core` patched, `vendor/README.md`).
#[test]
fn a_first_import_of_a_builtin_runs_no_queued_job_inside_the_call() {
    let specifiers: Vec<&str> = BUILTINS.iter().map(|builtin| builtin.specifier).collect();
    let main = format!(
        "const specifiers = {};
const rows = [];
const next = (i) => {{
\tif (i === specifiers.length) {{
\t\tconsole.log(JSON.stringify(rows));
\t\treturn;
\t}}
\tsetTimeout(() => {{
\t\tconst specifier = specifiers[i];
\t\tconst order = [];
\t\tPromise.resolve().then(() => order.push('job'));
\t\tconst imported = import(specifier);
\t\torder.push('returned');
\t\timported.then(() => {{
\t\t\torder.push('imported');
\t\t\trows.push({{ specifier, order }});
\t\t\tnext(i + 1);
\t\t}});
\t}}, 0);
}};
next(0);
",
        serde_json::to_string(&specifiers).unwrap()
    );
    let project = Scratch::new(
        "queued",
        &[
            (
                "package.json",
                "{\"name\": \"queued\", \"type\": \"module\"}\n",
            ),
            ("main.js", &main),
        ],
    );
    let rows = run_printing(&project, "main.js");
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), BUILTINS.len(), "{rows:?}");
    for (row, builtin) in rows.iter().zip(BUILTINS) {
        assert_eq!(row["specifier"], builtin.specifier, "{row}");
        assert_eq!(
            row["order"],
            serde_json::json!(["returned", "job", "imported"]),
            "{row}"
        );
    }
}

/// Every import of a builtin gets one module, an `import.defer()` between
/// them included: for every row of the table, `import()`, then
/// `import.defer()`, then `import()` again, each awaited, and the last
/// import gets the first one's namespace, and the deferred one the same
/// values. `deno_core` answers only an evaluation-phase `import()` of a
/// module it built already from its map, so the deferred import loads the
/// builtin again, and that load builds no second module of it (`deno_core`
/// patched, `vendor/README.md`), which the next import would have got.
#[test]
fn an_import_defer_between_imports_of_a_builtin_gets_its_one_module() {
    let specifiers: Vec<&str> = BUILTINS.iter().map(|builtin| builtin.specifier).collect();
    let main = format!(
        "const rows = [];
for (const specifier of {}) {{
\tconst first = await import(specifier);
\tconst deferred = await import.defer(specifier);
\tconst later = await import(specifier);
\tconst values = Object.keys(first).every((key) => deferred[key] === first[key]);
\trows.push({{ specifier, same: later === first, values }});
}}
console.log(JSON.stringify(rows));
",
        serde_json::to_string(&specifiers).unwrap()
    );
    let project = Scratch::new(
        "deferred",
        &[
            (
                "package.json",
                "{\"name\": \"deferred\", \"type\": \"module\"}\n",
            ),
            ("main.js", &main),
        ],
    );
    let rows = run_printing(&project, "main.js");
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), BUILTINS.len(), "{rows:?}");
    for (row, builtin) in rows.iter().zip(BUILTINS) {
        assert_eq!(row["specifier"], builtin.specifier, "{row}");
        assert_eq!(row["same"], true, "{row}");
        assert_eq!(row["values"], true, "{row}");
    }
}
