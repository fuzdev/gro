//! The code cache of Gro's embedded library and of the peer files it
//! loads, end to end: in a snapshot build, every embedded module a run
//! loads, through a command of Gro's or `gro run`, is handed the cache the
//! build made of it, each peer file the library loads is handed its own,
//! and V8 accepts each, so none is compiled from its source; a file is
//! handed a peer's cache only when its code is that file's byte for byte,
//! and only once the run has loaded Gro's library; in a plain build, which
//! embeds no cache, none is handed one. The snapshot's residual web
//! scripts have a cache per engine, holding each of them, and a run's
//! holds each builtin backing template once, which every backing script a
//! run loads is handed. `gro_runtime`'s `testing` feature, on in the `fgro` these tests
//! run, reports each to stderr when the variable
//! `code_cache::testing::REPORT_ENV` is set.
//!
//! The snapshot build's cases run from `cargo xtask build --verify`. Their
//! project links the checkout's `node_modules` whole, where Gro's embedded
//! library finds its peers, so they need it installed, as `verb.rs`'s do.

#![expect(clippy::unwrap_used, reason = "a test's setup fails by panicking")]

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

use gro_runtime::code_cache::testing::{REPORT_ENV, REPORT_PREFIX};
use support::{Scratch, fgro_command, spawn};

/// The variables the verb reads, cleared so the harness's own don't leak in;
/// `GRO_FALLBACK` and `GRO_TEST_UNBOXED` are `support::take_unboxed`'s.
const VERB_VARS: [&str; 2] = ["NODE_ENV", "FAKE_NODE_RECORD"];

/// A program that imports a module of Gro's library, which imports others
/// and a peer.
const IMPORTS_GRO: &str = "import * as paths from '@fuzdev/gro/paths.ts';\n\
                           console.log(typeof paths.create_paths);\n";

/// What a run reported of the code cache: the embedded modules handed a
/// cache, those handed none, the files handed a peer's, the lazily loaded
/// scripts handed their engine's cache and those handed none, and the
/// modules and scripts whose cache V8 rejected, and any report line of
/// another form.
#[derive(Debug, Default)]
struct Reported {
    handed: Vec<String>,
    none: Vec<String>,
    peer: Vec<String>,
    script: Vec<String>,
    unscripted: Vec<String>,
    rejected: Vec<String>,
    unknown: Vec<String>,
}

/// The report lines in `stderr`.
fn reported(stderr: &str) -> Reported {
    let mut reported = Reported::default();
    for line in stderr.lines() {
        let Some(rest) = line.strip_prefix(REPORT_PREFIX) else {
            continue;
        };
        let (list, entry) = match rest.trim_start().split_once(' ') {
            Some(("handed", specifier)) => (&mut reported.handed, specifier),
            Some(("none", specifier)) => (&mut reported.none, specifier),
            Some(("peer", specifier)) => (&mut reported.peer, specifier),
            Some(("script", specifier)) => (&mut reported.script, specifier),
            Some(("unscripted", specifier)) => (&mut reported.unscripted, specifier),
            Some(("rejected", specifier)) => (&mut reported.rejected, specifier),
            _ => (&mut reported.unknown, line),
        };
        list.push(entry.to_owned());
    }
    reported
}

/// The checkout's `node_modules`, at its real path.
fn node_modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules")
        .canonicalize()
        .unwrap()
}

/// A project with `main.ts` importing Gro's library, and `files`, linking
/// the checkout's `node_modules` whole.
fn project_with(name: &str, files: &[(&str, &str)]) -> Scratch {
    let mut all = vec![
        ("package.json", r#"{"name": "p", "type": "module"}"#),
        ("main.ts", IMPORTS_GRO),
    ];
    all.extend_from_slice(files);
    let project = Scratch::new(name, &all);
    std::os::unix::fs::symlink(node_modules(), project.0.join("node_modules")).unwrap();
    project
}

/// A project with `main.ts` importing Gro's library, linking the
/// checkout's `node_modules` whole.
fn project(name: &str) -> Scratch {
    project_with(name, &[])
}

/// `fgro` with `args` in `dir`, the report on and the verb's variables
/// cleared, run to its end: its exit code and stderr, with stdout.
fn run_reporting(dir: &Path, args: &[&str]) -> (Option<i32>, String, Reported) {
    let mut command: Command = fgro_command(args);
    command.current_dir(dir).env(REPORT_ENV, "1");
    for name in VERB_VARS {
        command.env_remove(name);
    }
    let output = spawn(command, b"");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let reported = reported(&stderr);
    (output.status.code(), format!("{stdout}{stderr}"), reported)
}

/// The listing and `-v`, answered without JS, load no embedded module;
/// `--v`, a command of Gro's that runs on JS, `format --check`, and `gro run`
/// of a program importing Gro's library load some, and none of them goes
/// without its cache or has it rejected; each loads peer files from
/// `node_modules`, each handed its cache, none rejected; and each builtin
/// the two commands import has its backing script handed its template's
/// cache, accepted, no lazily loaded script going without.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the code cache"
)]
fn every_embedded_module_loaded_is_handed_its_cache_and_v8_accepts_it() {
    let project = project("code_cache_accepted");
    for (args, loads) in [
        (&[][..], false),
        (&["-v"], false),
        (&["--v"], true),
        (&["format", "--check"], true),
        (&["run", "main.ts"], true),
    ] {
        let (code, output, reported) = run_reporting(&project.0, args);
        assert_eq!(code, Some(0), "{args:?}: {output}");
        assert_eq!(loads, !reported.handed.is_empty(), "{args:?}: {output}");
        assert_eq!(loads, !reported.peer.is_empty(), "{args:?}: {output}");
        assert!(
            reported
                .handed
                .iter()
                .all(|url| url.starts_with("gro:lib/")),
            "{args:?}: {reported:?}"
        );
        let installed = format!("file://{}/", node_modules().display());
        assert!(
            reported.peer.iter().all(|url| url.starts_with(&installed)),
            "{args:?}: {reported:?}"
        );
        assert_eq!(reported.none, Vec::<String>::new(), "{args:?}: {output}");
        if matches!(args, ["--v"] | ["format", "--check"]) {
            assert!(
                reported
                    .script
                    .iter()
                    .any(|script| script.starts_with("ext:gro/builtin/@fuzdev/gro/")),
                "{args:?}: {output}"
            );
        }
        assert_eq!(
            reported.unscripted,
            Vec::<String>::new(),
            "{args:?}: {output}"
        );
        assert_eq!(
            reported.rejected,
            Vec::<String>::new(),
            "{args:?}: {output}"
        );
        assert_eq!(reported.unknown, Vec::<String>::new(), "{args:?}: {output}");
    }
}

/// The pinned peer file whose bytes the hand-off test copies: one that
/// imports nothing, whose `lerp` shows which code ran.
const PEER_FILE: &str = "@fuzdev/fuz_util/dist/maths.js";

/// A peer's cache is handed by the code alone: a project file whose bytes
/// are a pinned file's gets that file's cache and runs it; one changed by a
/// byte at the same length, whose stale bytecode V8 would accept, and one a
/// byte longer, get none and run their own code; and a run that never loads
/// Gro's library hands none, nothing rejected in any.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the code cache"
)]
fn a_peer_s_cache_is_handed_only_to_its_own_bytes() {
    let pinned = std::fs::read_to_string(node_modules().join(PEER_FILE)).unwrap();
    let from = "(1 - amount) * a";
    assert_eq!(pinned.matches(from).count(), 1, "{PEER_FILE}");
    let off = pinned.replace(from, "(2 - amount) * a");
    assert_eq!(off.len(), pinned.len());
    let longer = format!("{pinned}\n");
    // each imported once the line above it ran, Gro's library before them
    let lerps = "const same = await import('./same.js');\n\
                 const off = await import('./off.js');\n\
                 const longer = await import('./longer.js');\n\
                 console.log([same, off, longer].map((m) => m.lerp(2, 10, 0.5)).join(' '));\n";
    let project = project_with(
        "code_cache_peer_bytes",
        &[
            ("same.js", &pinned),
            ("off.js", &off),
            ("longer.js", &longer),
            ("lerps.ts", &format!("{IMPORTS_GRO}{lerps}")),
            ("plain.ts", lerps),
        ],
    );
    let url = |file: &str| {
        format!(
            "file://{}/{file}",
            project.0.canonicalize().unwrap().display()
        )
    };
    let (code, output, reported) = run_reporting(&project.0, &["run", "lerps.ts"]);
    assert_eq!(code, Some(0), "{output}");
    // the original's lerp, the changed one's, and the original's again
    assert!(output.contains("function\n6 8 6\n"), "{output}");
    // the project's own files handed a peer's cache, beside the peers
    // Gro's library loads
    let own: Vec<&String> = reported
        .peer
        .iter()
        .filter(|peer| peer.starts_with(&url("")))
        .collect();
    assert_eq!(own, [&url("same.js")], "{output}");
    assert_eq!(reported.rejected, Vec::<String>::new(), "{output}");
    assert_eq!(reported.unknown, Vec::<String>::new(), "{output}");
    // no library loaded, so no peer's cache
    let (code, output, reported) = run_reporting(&project.0, &["run", "plain.ts"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains("6 8 6\n"), "{output}");
    assert_eq!(reported.peer, Vec::<String>::new(), "{output}");
    assert_eq!(reported.handed, Vec::<String>::new(), "{output}");
    assert_eq!(reported.rejected, Vec::<String>::new(), "{output}");
}

/// A plain build embeds no cache, so `gro run` hands none to the modules
/// it makes from the build tree, and nothing is rejected.
#[test]
#[cfg_attr(feature = "snapshot", ignore = "a plain build embeds no code cache")]
fn a_plain_build_hands_no_cache() {
    let project = project("code_cache_plain");
    let (code, output, reported) = run_reporting(&project.0, &["run", "main.ts"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(
        reported.none.iter().any(|url| url == "gro:lib/paths.ts"),
        "{output}"
    );
    assert_eq!(reported.handed, Vec::<String>::new(), "{output}");
    assert_eq!(reported.peer, Vec::<String>::new(), "{output}");
    assert_eq!(reported.rejected, Vec::<String>::new(), "{output}");
    assert_eq!(reported.unknown, Vec::<String>::new(), "{output}");
}

/// The snapshot the binary under test embeds, and the script caches beside
/// it, which `make-script-cache` wrote and the binary's own build embeds.
#[cfg(feature = "snapshot")]
mod embedded {
    include!(concat!(env!("GRO_SNAPSHOT_DIR"), "/residual.rs"));

    /// The directory the build wrote them in.
    pub const DIR: &str = env!("GRO_SNAPSHOT_DIR");
}

/// Each engine's script cache holds a cache of each of the snapshot's
/// residual web scripts, found by its specifier and source as the build
/// embeds them, its entries keyed, every residual script being a web
/// script or a backing script; a run's also holds each builtin backing
/// template once, found for every backing script, and an eval's none.
#[test]
#[cfg(feature = "snapshot")]
fn each_engine_s_script_cache_holds_every_residual_web_script() {
    use gro_runtime::code_cache::scripts::{ScriptCache, ScriptEngine, is_cached};
    const CLASSES: [&str; 3] = [
        "ext:gro/fetch_classes.js",
        "ext:gro/form_data.js",
        "ext:gro/printing.js",
    ];
    let is_backing = |specifier: &str| specifier.starts_with("ext:gro/builtin/");
    let is_own = |specifier: &str| is_backing(specifier) || CLASSES.contains(&specifier);
    let scripts = embedded::RESIDUAL_LAZY_JS;
    let web = scripts
        .iter()
        .filter(|(specifier, _)| is_cached(specifier))
        .count();
    assert!(web > 0, "{web} of {}", scripts.len());
    for (specifier, _) in scripts {
        assert!(is_cached(specifier) != is_own(specifier), "{specifier}");
    }
    let mut templates: Vec<&str> = scripts
        .iter()
        .filter(|(specifier, _)| is_backing(specifier))
        .map(|(_, source)| *source)
        .collect();
    templates.sort_unstable();
    templates.dedup();
    assert_eq!(templates.len(), 2, "{templates:?}");
    for engine in ScriptEngine::ALL {
        let run = engine == ScriptEngine::Run;
        let blob = std::fs::read(Path::new(embedded::DIR).join(engine.file())).unwrap();
        let cache = ScriptCache::decode(&blob).unwrap();
        assert!(cache.is_keyed(), "{engine:?}");
        // each template once, and each class script
        let held = if run {
            web + templates.len() + CLASSES.len()
        } else {
            web
        };
        assert_eq!(cache.len(), held, "{engine:?}");
        for (specifier, source) in scripts {
            assert_eq!(
                cache.find(specifier, source).is_some(),
                is_cached(specifier) || run && is_own(specifier),
                "{engine:?} {specifier}"
            );
        }
    }
}

/// A program that uses each lazily loaded global's group, printing what
/// each made; `eval`'s module does the same but for `Blob` and `Response`,
/// which eval deletes, and exports it.
const USES_LAZY: &str = "const made = [\n\
    \ttypeof new URLPattern({ pathname: '/a' }),\n\
    \ttypeof new ReadableStream(),\n\
    \ttypeof new CompressionStream('gzip'),\n\
    \ttypeof (globalThis.Blob && new Blob(['b'])),\n\
    \ttypeof (globalThis.Response && new Response('r')),\n\
    ];\n\
    console.log(made.join(' '));\n\
    export default made;\n";

/// The scripts a run of [`USES_LAZY`] loads, and an eval's, without
/// `Blob`'s and `Response`'s.
const LAZY_SCRIPTS: [&str; 5] = [
    "ext:deno_web/01_urlpattern.js",
    "ext:deno_web/06_streams.js",
    "ext:deno_web/09_file.js",
    "ext:deno_web/14_compression.js",
    "ext:gro/fetch_classes.js",
];

/// What [`USES_LAZY`] made, eval's `Blob` and `Response` absent.
const MADE: [&str; 5] = ["object"; 5];

/// What a run of [`USES_LAZY`] with `args` made, as it printed it on
/// `stdout` or eval exported it, `Blob`'s and `Response`'s left out of
/// eval's, which has neither, and put as a run's.
fn made(args: &[&str], stdout: &str) -> [String; 5] {
    let mut made: Vec<String> = if args[0] == "eval" {
        let envelope: serde_json::Value = serde_json::from_str(stdout).unwrap();
        let value = envelope["value"].as_array().unwrap();
        assert_eq!(value[3], "undefined", "{stdout}");
        assert_eq!(value[4], "undefined", "{stdout}");
        value[..3]
            .iter()
            .map(|made| made.as_str().unwrap().to_owned())
            .chain(["object".to_owned(), "object".to_owned()])
            .collect()
    } else {
        stdout.split_whitespace().map(ToOwned::to_owned).collect()
    };
    made.resize(5, String::new());
    made.try_into().unwrap()
}

/// The engines' commands of [`USES_LAZY`]'s file, and the scripts each
/// loads: `gro run`, eval, and eval with `--jit`.
fn lazy_runs() -> [(&'static [&'static str], Vec<String>); 3] {
    // whether the engine keeps `Blob` and `Response`
    let scripts = |file: bool| -> Vec<String> {
        LAZY_SCRIPTS
            .iter()
            .filter(|script| {
                file || !(script.ends_with("09_file.js") || script.ends_with("fetch_classes.js"))
            })
            .map(|script| (*script).to_owned())
            .collect()
    };
    [
        (&["run", "lazy.js"], scripts(true)),
        (&["eval", "lazy.js"], scripts(false)),
        (&["eval", "lazy.js", "--jit"], scripts(false)),
    ]
}

/// Each engine hands each web script a run loads after it starts the
/// cache the build made of it on that engine, and V8 accepts it: `gro run`,
/// eval, and eval with `--jit`, each a blob of its own, since V8 rejects a
/// cache made under another engine's flags.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the script caches"
)]
fn each_engine_hands_each_lazily_loaded_script_its_own_cache() {
    let project = project_with("script_cache_accepted", &[("lazy.js", USES_LAZY)]);
    for (args, scripts) in lazy_runs() {
        let (code, output, reported) = run_reporting(&project.0, args);
        assert_eq!(code, Some(0), "{args:?}: {output}");
        let stdout = output.lines().next().unwrap_or_default();
        assert_eq!(made(args, stdout), MADE, "{args:?}: {output}");
        let mut handed = reported.script.clone();
        handed.sort_unstable();
        assert_eq!(handed, scripts, "{args:?}: {output}");
        assert_eq!(
            reported.unscripted,
            Vec::<String>::new(),
            "{args:?}: {output}"
        );
        assert_eq!(
            reported.rejected,
            Vec::<String>::new(),
            "{args:?}: {output}"
        );
        assert_eq!(reported.unknown, Vec::<String>::new(), "{args:?}: {output}");
    }
}

/// A response with a body in memory loads the fetch classes' script alone,
/// however it's made and read, and a run that names neither class loads
/// nothing: the streams' script comes with `body`, the blobs' with
/// `blob()`, a form's with a use of `FormData`, and the printing's with the
/// console's first print of one, of a `URL`, or of a `URLSearchParams`.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the script caches"
)]
fn a_response_loads_only_what_its_body_needs() {
    const FETCH_CLASSES: &str = "ext:gro/fetch_classes.js";
    const FORM_DATA: &str = "ext:gro/form_data.js";
    const PRINTING: &str = "ext:gro/printing.js";
    let cases: [(&str, &str, &[&str]); 13] = [
        ("none.js", "console.log(typeof fetch);", &[]),
        (
            "url.js",
            "const url = new URL('https://a:b@x.test/?c=d');\n\
             url.searchParams.set('pass', 'e');\n\
             console.log(String(url), JSON.stringify([url, [...url.searchParams]]));\n",
            &[],
        ),
        (
            "print_url.js",
            "console.log(new URL('https://a:b@x.test/'));",
            &[PRINTING],
        ),
        (
            "print_params.js",
            "console.table(new URLSearchParams('a=b'));",
            &[PRINTING],
        ),
        (
            "print_response.js",
            "console.log(new Response('a'));",
            &[FETCH_CLASSES, PRINTING],
        ),
        (
            "glue.js",
            "typeof Response === 'function';",
            &[FETCH_CLASSES],
        ),
        (
            "memory.js",
            "const params = new URLSearchParams({ a: 'b' });\n\
             for (const body of ['a', new Uint8Array(1), params, {}, null]) {\n\
             \tconst response = new Response(body, { headers: { a: '1' } });\n\
             \tawait response.clone().text();\n\
             \tawait response.bytes();\n\
             }\n\
             await Response.json([]).json();\n",
            &[FETCH_CLASSES],
        ),
        (
            "stream.js",
            "new Response('a').body;",
            &["ext:deno_web/06_streams.js", FETCH_CLASSES],
        ),
        (
            "blob.js",
            "await new Response('a').blob();",
            &["ext:deno_web/09_file.js", FETCH_CLASSES],
        ),
        (
            "form.js",
            "const form = new FormData();\n\
             form.append('a', 'b');\n\
             await new Response(form).clone().text();\n",
            &[FETCH_CLASSES, FORM_DATA],
        ),
        (
            "form_file.js",
            "const form = new FormData();\n\
             form.append('a', new Blob(['b']));\n\
             await new Response(form).clone().text();\n",
            &["ext:deno_web/09_file.js", FETCH_CLASSES, FORM_DATA],
        ),
        // a file that was read is made when it's asked for
        (
            "read_form.js",
            "import { form } from './form_read.js';\n\
             form.has('f') && form.get('a');\n",
            &[FETCH_CLASSES, FORM_DATA],
        ),
        (
            "read_form_file.js",
            "import { form } from './form_read.js';\n\
             form.get('f');\n",
            &["ext:deno_web/09_file.js", FETCH_CLASSES, FORM_DATA],
        ),
    ];
    let mut files: Vec<(&str, &str)> = cases.iter().map(|(file, code, _)| (*file, *code)).collect();
    files.push((
        "form_read.js",
        "const part = '--B\\r\\nContent-Disposition: form-data; name=';\n\
         export const form = await new Response(\n\
         \t`${part}a\\r\\n\\r\\n1\\r\\n${part}f; filename=f\\r\\n\\r\\n2\\r\\n--B--`,\n\
         \t{ headers: { 'content-type': 'multipart/form-data; boundary=B' } }\n\
         ).formData();\n",
    ));
    let project = project_with("response_scripts", &files);
    for (file, _, scripts) in cases {
        let (code, output, reported) = run_reporting(&project.0, &["run", file]);
        assert_eq!(code, Some(0), "{file}: {output}");
        let mut handed = reported.script;
        handed.sort_unstable();
        assert_eq!(handed, scripts, "{file}: {output}");
        assert_eq!(
            reported.unscripted,
            Vec::<String>::new(),
            "{file}: {output}"
        );
        assert_eq!(reported.rejected, Vec::<String>::new(), "{file}: {output}");
    }
}

/// A request with a body in memory loads the fetch classes' script alone, as
/// a response does, however it's made: of a URL, of another, or as a clone,
/// with a signal or none.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the script caches"
)]
fn a_request_loads_only_what_its_body_needs() {
    let project = project_with(
        "request_scripts",
        &[(
            "memory.js",
            "const { signal } = new AbortController();\n\
             const params = new URLSearchParams({ a: 'b' });\n\
             for (const body of ['a', new Uint8Array(1), params, null]) {\n\
             \tconst init = { method: 'POST', headers: { a: '1' }, body, signal };\n\
             \tconst request = new Request(new Request('https://x.test/', init));\n\
             \tawait request.clone().text();\n\
             \tawait request.bytes();\n\
             \tvoid request.signal;\n\
             }\n",
        )],
    );
    let (code, output, reported) = run_reporting(&project.0, &["run", "memory.js"]);
    assert_eq!(code, Some(0), "{output}");
    assert_eq!(reported.script, ["ext:gro/fetch_classes.js"], "{output}");
}

/// Another engine's script cache is rejected, loudly: with the testing
/// report's variable naming an engine other than each run's, the loader
/// hands that engine's cache, V8 rejects each, the report names every
/// script it rejected, and the run compiles each from its source and does
/// what it does with its own. An eval's holds none of gro's own scripts, so
/// the fetch classes' is handed none.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a snapshot build embeds the script caches"
)]
fn another_engine_s_script_cache_is_rejected_loudly() {
    use gro_runtime::code_cache::testing::ENGINE_ENV;
    let project = project_with("script_cache_rejected", &[("lazy.js", USES_LAZY)]);
    let others = ["eval", "eval-jit", "run"];
    for ((args, scripts), other) in lazy_runs().into_iter().zip(others) {
        let (own, web): (Vec<String>, Vec<String>) = scripts
            .into_iter()
            .partition(|script| script.starts_with("ext:gro/"));
        let mut command: Command = fgro_command(args);
        command
            .current_dir(&project.0)
            .env(REPORT_ENV, "1")
            .env(ENGINE_ENV, other);
        for name in VERB_VARS {
            command.env_remove(name);
        }
        let output = spawn(command, b"");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let reported = reported(&stderr);
        assert_eq!(output.status.code(), Some(0), "{args:?} {other}: {stderr}");
        assert_eq!(made(args, &stdout), MADE, "{args:?} {other}: {stdout}");
        let mut handed = reported.script.clone();
        handed.sort_unstable();
        assert_eq!(handed, web, "{args:?} {other}: {stderr}");
        assert_eq!(reported.unscripted, own, "{args:?} {other}: {stderr}");
        let mut rejected = reported.rejected;
        rejected.sort_unstable();
        assert_eq!(rejected, web, "{args:?} {other}: {stderr}");
    }
}
