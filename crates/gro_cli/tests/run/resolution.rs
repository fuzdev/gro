//! Import resolution: package exports and refusals, symlinks, `type: module`,
//! world-writable directories, `node_modules`, and imports staying in their root.

use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc::RecvTimeoutError;

use gro_runtime::BINARY_NAME;

use crate::support;
use crate::support::{Scratch, fgro_command};

use crate::{REFUSALS_FAIL, fixtures, fixtures_url, run, run_in, run_with, temp_fixtures};

/// The fixtures' own `package.json` isn't a type marker (it has a `"name"`),
/// so it ends the search, and a package isn't looked up past it, in gro's
/// own `node_modules`, which has `svelte`.
#[test]
fn a_package_is_not_found_past_the_project_root() {
    let run = run("import_bare.js");
    assert_eq!(run.code, 1);
    let fixtures = fixtures().canonicalize().unwrap();
    let fixtures = fixtures.display();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'svelte' from {}/import_bare.js: no package 'svelte' is \
             installed: no node_modules/svelte directory from the importer up to \
             {fixtures}/package.json, which ends the search, as every package.json outside \
             node_modules does except one holding nothing but \"type\" and \
             \"sideEffects\", and the node_modules beside {}/package.json is not searched (npm \
             and yarn workspaces, which install at their root, aren't supported yet). Fix: \
             install it into {fixtures}/node_modules\n",
            fixtures_url(),
            // gro's own, the repo root
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap()
                .display()
        )
    );
}

/// A specifier of Gro's package loads gro's own copy of Gro's
/// library, at its `gro:` URL, `@fuzdev/gro` alone its `index.ts`, though
/// no `@fuzdev/gro` is installed: a plain build makes its copy from the
/// checkout it was built from, a snapshot build holds its own.
#[test]
fn gro_s_library_loads_from_the_binary_s_copy() {
    let run = run("import_gro.ts");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "gro:lib/task_error.ts\ntrue true\n");
}

/// One of Gro's modules that run only on Node is refused as that, naming
/// the module, never looked up as a package.
#[test]
fn a_node_only_module_of_gro_s_is_refused_naming_it() {
    let run = run("import_gro_node_only.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve '@fuzdev/gro/invoke.ts' from {}/import_gro_node_only.js: it \
             names Gro's module 'invoke.ts', which runs only on Node, so {BINARY_NAME} doesn't \
             carry it, and a specifier of Gro's never resolves to a package. Fix: run this \
             unconfined on the Node gro (node_modules/.bin/gro <args> at the root of a project \
             that installs @fuzdev/gro)\n",
            fixtures_url()
        )
    );
}

/// Refusals of what isn't there (no such package, no extension, a strip's
/// refusal), of a feature that isn't (an attribute's key, a module type),
/// and `import.meta.resolve`'s, which imports nothing, a Node built-in's
/// included, are catchable and, caught, print nothing and leave the run's
/// exit 0, so probing for an optional dependency or a feature doesn't fail
/// a run.
#[test]
fn dynamic_import_refusals_are_catchable() {
    let run = run("import_refused_dynamic.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 8, "{}", run.stdout);
    // `deno_core` rethrows every load failure as a `TypeError`, a strip's included
    for (line, (start, reason)) in lines.iter().zip([
        (
            "true \"TypeError: cannot resolve '",
            "no package 'svelte' is installed",
        ),
        (
            "true \"TypeError: cannot resolve '",
            "the path has no extension",
        ),
        (
            "true \"TypeError: cannot strip an enum. Fix: ",
            "/enum.ts:2:1\"",
        ),
        (
            "true \"TypeError: cannot import './sibling.js' from ",
            "the import attribute 'lazy' is not supported",
        ),
        (
            "true \"TypeError: cannot load ",
            "only a .json file loads as a JSON module",
        ),
        (
            "true \"TypeError: cannot resolve '@fuzdev/gro/args.js' from ",
            "it is the .js spelling of the builtin module",
        ),
        (
            "true \"TypeError: cannot resolve 'ext:core/ops' from ",
            "the scheme 'ext:' is not supported",
        ),
        (
            "true \"TypeError: cannot resolve 'node:fs' from ",
            "there is no Node compat",
        ),
    ]) {
        assert!(line.starts_with(start), "{line}");
        assert!(line.contains(reason), "{line}");
    }
}

/// `ext:` modules user code once reached or that carry the most authority:
/// `deno_core`'s ops and `core`, and `deno_web`'s lazy ES modules, which
/// `deno_core` falls back to when the loader refuses their names unless the
/// runtime declares none. `gro_runtime`'s own tests cover every `ext:`
/// specifier the build knows; these run against the built binary, a snapshot
/// build's included.
const EXT_SPECIFIERS: [&str; 4] = [
    "ext:core/ops",
    "ext:core/mod.js",
    "ext:deno_web/locks.js",
    "ext:deno_web/webtransport.js",
];

#[test]
fn an_ext_specifier_is_refused_to_a_static_import() {
    for (i, specifier) in EXT_SPECIFIERS.iter().enumerate() {
        let source = format!("import * as m from {specifier:?};\nconsole.log('loaded', m);\n");
        let fixtures = temp_fixtures(&format!("ext_static_{i}"), &[("main.js", &source)]);
        let run = run_in(&fixtures, "main.js");
        assert_eq!(run.code, 1, "{specifier}: {}{}", run.stdout, run.stderr);
        assert_eq!(run.stdout, "", "{specifier}");
        assert!(
            run.stderr.starts_with(&format!(
                "error: cannot resolve '{specifier}' from {}/main.js: the scheme 'ext:' \
                 is not supported",
                fixtures.url()
            )),
            "{specifier}: {}",
            run.stderr
        );
    }
}

#[test]
fn an_ext_specifier_is_refused_to_import_and_import_meta_resolve() {
    // Rust's debug form of the strings is a JS array literal of them
    let source = format!(
        "for (const specifier of {EXT_SPECIFIERS:?}) {{
\tfor (const [form, attempt] of [
\t\t['import()', () => import(specifier)],
\t\t['import.meta.resolve', () => import.meta.resolve(specifier)],
\t]) {{
\t\ttry {{
\t\t\tconsole.log(form, 'resolved', specifier, await attempt());
\t\t}} catch (error) {{
\t\t\tconsole.log(form, error instanceof TypeError, error.message.replace(import.meta.url, '<main>'));
\t\t}}
\t}}
}}
"
    );
    let fixtures = temp_fixtures("ext_dynamic", &[("main.js", &source)]);
    let run = run_in(&fixtures, "main.js");
    // each `import()`'s refusal fails the run, caught as it is, and is listed
    assert_eq!(run.code, 1, "{}", run.stderr);
    let listed: Vec<String> = EXT_SPECIFIERS
        .iter()
        .map(|specifier| {
            format!(
                "error: import() refused: cannot resolve '{specifier}' from \
                 {}/main.js: the scheme 'ext:' is not supported; only files on disk \
                 (file: URLs) load",
                fixtures.url()
            )
        })
        .chain([REFUSALS_FAIL.trim_end().to_owned()])
        .collect();
    assert_eq!(run.stderr.lines().collect::<Vec<_>>(), listed);
    let expected: String = EXT_SPECIFIERS
        .iter()
        .flat_map(|specifier| {
            ["import()", "import.meta.resolve"].map(|form| {
                format!(
                    "{form} true cannot resolve '{specifier}' from <main>: the scheme 'ext:' \
                         is not supported; only files on disk (file: URLs) load\n"
                )
            })
        })
        .collect();
    assert_eq!(run.stdout, expected);
}

/// An editor saves a file by writing a new one beside it and renaming it
/// over the old. A module loaded before that is served from the module map
/// after it, never read again: a dynamic `import()` of it runs, and so does
/// one of a new module that imports it, both with the first file's code.
/// The run waits for the rename by importing `ready.js` until it exists.
#[test]
fn a_loaded_module_renamed_over_is_served_from_the_module_map() {
    let main = "const first = await import('./a.js');
console.log('loaded', first.a);
let ready = false;
for (let i = 0; i < 3000 && !ready; i++) {
\ttry {
\t\tawait import('./ready.js');
\t\tready = true;
\t} catch {
\t\tawait new Promise((resolve) => setTimeout(resolve, 10));
\t}
}
const again = await import('./a.js');
const {b} = await import('./b.js');
console.log(ready, again.a, b);
";
    let fixtures = temp_fixtures(
        "renamed_over",
        &[
            ("main.js", main),
            ("a.js", "export const a = 1;\n"),
            (
                "b.js",
                "import {a} from './a.js';\nexport const b = a + 1;\n",
            ),
        ],
    );
    let mut child = support::KillOnDrop(
        fgro_command(&["run", "main.js"])
            .current_dir(&fixtures.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = support::lines(child.stdout.take().unwrap());
    let stderr = support::drain(child.stderr.take().unwrap());
    let line = stdout.recv_timeout(support::DEADLINE);
    assert_eq!(line.as_deref(), Ok("loaded 1\n"));
    // made before the rename, so it can't reuse the replaced file's inode
    let replacement = fixtures.0.join("a.js.replacement");
    std::fs::write(&replacement, "export const a = 2;\n").unwrap();
    std::fs::rename(replacement, fixtures.0.join("a.js")).unwrap();
    std::fs::write(fixtures.0.join("ready.js"), "export {};\n").unwrap();
    // the run ends by itself: its wait for `ready.js` is bounded
    let mut rest = String::new();
    // the channel closes with the pipe, as the run exits
    loop {
        match stdout.recv_timeout(support::DEADLINE) {
            Ok(line) => rest.push_str(&line),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => panic!("the run didn't end: {rest}"),
        }
    }
    let status = child.wait().unwrap();
    let stderr = String::from_utf8(stderr.join().unwrap()).unwrap();
    assert_eq!(rest, "true 1 2\n", "{stderr}");
    assert!(status.success(), "{stderr}");
}

#[test]
fn a_symlinked_module_resolves_its_imports_from_its_real_location() {
    let run = run("import_link.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "neighbor via true\n");
}

#[test]
fn a_directory_named_like_a_module_is_refused() {
    let run = run("import_dir.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve './dir.js' from {}/import_dir.js: it is not a regular file (a \
             directory or a special file); name a module file\n",
            fixtures_url()
        )
    );
}

/// Packages in `node_modules` resolve through their `"exports"`: a scoped
/// package by the `gro` condition, its TypeScript stripped there too, and
/// from under a type marker `package.json`; a linked package, whose own
/// dependency resolves from where it really lives; a nested layout's
/// dependency, beside it; and the project's own package by its name. A
/// linked package's imports resolve from its real path, so one without the
/// dependency installed beside it doesn't reach the project's.
#[test]
fn packages_resolve_through_their_exports() {
    let nested = "node_modules/.deno/nested@1.0.0/node_modules";
    let fixtures = temp_fixtures(
        "packages",
        &[
            (
                "package.json",
                r#"{"name": "app", "type": "module", "exports": {"./self.js": "./self.js"}}"#,
            ),
            ("self.js", "export default 'self-reference';\n"),
            (
                "main.js",
                "import a from '@scope/a';\n\
                 import b from '@scope/a/b.ts';\n\
                 import linked from 'linked';\n\
                 import nested from 'nested';\n\
                 import self from 'app/self.js';\n\
                 import marker from './dist/esm/marker.js';\n\
                 console.log([a, b, linked, nested, self, marker].join('\\n'));\n",
            ),
            ("dist/esm/package.json", r#"{"type": "module"}"#),
            (
                "dist/esm/marker.js",
                "import a from '@scope/a';\nexport default `past a marker, ${a}`;\n",
            ),
            ("lonely.js", "import 'lonely';\n"),
            (
                "lonely_checkout/package.json",
                r#"{"name": "lonely", "type": "module", "exports": "./i.js"}"#,
            ),
            ("lonely_checkout/i.js", "import 'dep';\n"),
            ("node_modules/dep/package.json", r#"{"exports": "./i.mjs"}"#),
            (
                "node_modules/dep/i.mjs",
                "export default 'the project dep';\n",
            ),
            (
                "node_modules/@scope/a/package.json",
                r#"{"type": "module", "exports": {".": {"gro": "./gro.js", "default": "./default.js"}, "./*.ts": "./src/*.ts"}}"#,
            ),
            (
                "node_modules/@scope/a/gro.js",
                "export default 'gro condition';\n",
            ),
            (
                "node_modules/@scope/a/src/b.ts",
                "const b: string = 'stripped in node_modules';\nexport default b;\n",
            ),
            (
                "linked_checkout/package.json",
                r#"{"type": "module", "exports": "./i.js"}"#,
            ),
            (
                "linked_checkout/i.js",
                "import dep from 'dep';\nexport default `linked, ${dep}`;\n",
            ),
            (
                "linked_checkout/node_modules/dep/package.json",
                r#"{"exports": "./i.mjs"}"#,
            ),
            (
                "linked_checkout/node_modules/dep/i.mjs",
                "export default 'its own dependency';\n",
            ),
            (
                &format!("{nested}/nested/package.json"),
                r#"{"exports": "./i.mjs"}"#,
            ),
            (
                &format!("{nested}/nested/i.mjs"),
                "import dep from 'nested_dep';\nexport default `nested, ${dep}`;\n",
            ),
            (
                &format!("{nested}/nested_dep/package.json"),
                r#"{"exports": "./i.mjs"}"#,
            ),
            (
                &format!("{nested}/nested_dep/i.mjs"),
                "export default 'its dependency beside it';\n",
            ),
        ],
    );
    let root = &fixtures.0;
    std::os::unix::fs::symlink(
        root.join("linked_checkout"),
        root.join("node_modules/linked"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        root.join(nested).join("nested"),
        root.join("node_modules/nested"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        root.join("lonely_checkout"),
        root.join("node_modules/lonely"),
    )
    .unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "gro condition\nstripped in node_modules\nlinked, its own dependency\n\
         nested, its dependency beside it\nself-reference\npast a marker, gro condition\n"
    );
    // from the symlink's path, the search would reach the project's node_modules/dep
    let run = run_in(&fixtures, "lonely.js");
    assert_eq!(run.code, 1);
    let root = root.display();
    let root_url = fixtures.url();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'dep' from {root_url}/lonely_checkout/i.js: no package \
             'dep' is installed: no node_modules/dep directory from the importer up to \
             {root}/lonely_checkout/package.json, which ends the search, as every package.json \
             outside node_modules does except one holding nothing but \"type\" and \
             \"sideEffects\", and the node_modules beside {root}/package.json is not searched \
             (npm and yarn workspaces, which install at their root, aren't supported yet). Fix: \
             install it into {root}/lonely_checkout/node_modules\n"
        )
    );
}

/// `#` specifiers resolve through the nearest `package.json`'s `"imports"`:
/// the project's `#lib/*` and `#routes/*`, one inside a module they map to,
/// `import.meta.resolve`'s, and an installed package's own. A wrong
/// extension is named with the specifier that would load, a mapping to a
/// package is refused with its name, and a subdirectory's type marker
/// hides the project's mappings, as in Node.
#[test]
fn hash_imports_resolve_through_the_nearest_imports() {
    let fixtures = temp_fixtures(
        "hash_imports",
        &[
            (
                "package.json",
                r##"{"name": "hash_imports", "type": "module", "imports": {"#lib/*": "./src/lib/*", "#routes/*": "./src/routes/*", "#dep": "dep"}}"##,
            ),
            (
                "main.ts",
                "import {a} from '#lib/a.ts';\n\
                 import {r} from '#routes/r.js';\n\
                 import dep from 'dep';\n\
                 const resolved = import.meta.resolve('#lib/a.ts');\n\
                 console.log(a, r, dep, resolved === new URL('./src/lib/a.ts', import.meta.url).href);\n",
            ),
            (
                "src/lib/a.ts",
                "import {b} from '#lib/nested/b.ts';\nexport const a: string = `a${b}`;\n",
            ),
            ("src/lib/nested/b.ts", "export const b = 'b';\n"),
            ("src/routes/r.js", "export const r = 'r';\n"),
            (
                "node_modules/dep/package.json",
                r##"{"name": "dep", "type": "module", "exports": "./i.js", "imports": {"#internal": "./lib/i.js"}}"##,
            ),
            (
                "node_modules/dep/i.js",
                "import i from '#internal';\nexport default `dep ${i}`;\n",
            ),
            ("node_modules/dep/lib/i.js", "export default 'internal';\n"),
            ("wrong_extension.ts", "import '#lib/a.js';\n"),
            ("to_package.js", "import '#dep';\n"),
            ("sub/package.json", r#"{"type": "module"}"#),
            ("sub/hidden.js", "import '#lib/a.ts';\n"),
        ],
    );
    let run = run_in(&fixtures, "main.ts");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "ab r dep internal true\n");
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    let run = run_in(&fixtures, "wrong_extension.ts");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve '#lib/a.js' from {root_url}/wrong_extension.ts: the \
             \"imports\" of {root}/package.json map it to {root}/src/lib/a.js: no such file, but \
             '#lib/a.ts' exists; write the real extension\n"
        )
    );
    let run = run_in(&fixtures, "to_package.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve '#dep' from {root_url}/to_package.js: the \"imports\" \
             target \"dep\" for '#dep' names a package or a builtin module, and a # specifier \
             maps only to a file in the directory of its package.json. Fix: import 'dep' by its \
             name\n"
        )
    );
    let run = run_in(&fixtures, "sub/hidden.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve '#lib/a.ts' from {root_url}/sub/hidden.js: a # specifier \
             resolves through the \"imports\" of the nearest package.json at or above its \
             importer's directory, {root}/sub/package.json, which has none, and one in a subdirectory hides those \
             above it, as in Node. Fix: add the mapping to its \"imports\", or import the file \
             by a relative path\n"
        )
    );
}

/// A run's packages match the `development` condition unless `NODE_ENV` is
/// exactly `production`, as a command of Gro's and the Node gro's `gro run`
/// do, in the box and under `-A` alike: `NODE_ENV` read as the run starts,
/// granted to no code.
#[test]
fn the_development_condition_follows_node_env() {
    let fixtures = temp_fixtures(
        "development_condition",
        &[
            (
                "package.json",
                r##"{"name": "development_condition", "type": "module", "imports": {"#c": {"development": "./dev.js", "default": "./prod.js"}}}"##,
            ),
            ("dev.js", "export const which = 'dev';\n"),
            ("prod.js", "export const which = 'prod';\n"),
            (
                "main.js",
                "import { which } from '#c';\nconsole.log(which);\n",
            ),
        ],
    );
    for flags in [&[][..], &["-A"]] {
        for (node_env, which) in [
            (None, "dev"),
            (Some("development"), "dev"),
            (Some(""), "dev"),
            (Some("Production"), "dev"),
            (Some("production"), "prod"),
        ] {
            let env: Vec<(&str, &str)> = node_env
                .map(|value| ("NODE_ENV", value))
                .into_iter()
                .collect();
            let run = run_with(&fixtures, flags, "main.js", &env);
            assert_eq!(run.code, 0, "{flags:?} {node_env:?}: {}", run.stderr);
            assert_eq!(run.stdout, format!("{which}\n"), "{flags:?} {node_env:?}");
        }
    }
}

#[test]
fn package_refusals_name_the_reason_and_a_fix() {
    let fixtures = temp_fixtures(
        "package_refusals",
        &[
            (
                "package.json",
                r#"{"name": "package_refusals", "type": "module"}"#,
            ),
            ("main_only.js", "import 'main_only';\n"),
            (
                "node_modules/main_only/package.json",
                r#"{"main": "./i.js"}"#,
            ),
            ("node_modules/main_only/i.js", "export {};\n"),
            ("commonjs.js", "import 'commonjs';\n"),
            (
                "node_modules/commonjs/package.json",
                r#"{"exports": "./i.js"}"#,
            ),
            ("node_modules/commonjs/i.js", "module.exports = 1;\n"),
        ],
    );
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    let run = run_in(&fixtures, "main_only.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'main_only' from {root_url}/main_only.js: \
             {root}/node_modules/main_only/package.json declares no \"exports\" (the field is \
             absent, or null, a boolean, or a number, which Node reads as absent), and only \
             \"exports\" is read (not \"main\" or \"module\"). Fix: use a version with an ESM \
             build, vendor an ESM bundle of it into the project, or run it unconfined on the Node \
             gro (node_modules/.bin/gro <args> at the root of a project that installs \
             @fuzdev/gro)\n"
        )
    );
    let run = run_in(&fixtures, "commonjs.js");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'commonjs' from {root_url}/commonjs.js: the package \
             exports it as {root}/node_modules/commonjs/i.js, which is CommonJS (no \"type\": \
             \"module\", not .mjs), and only ES modules load. Fix: use a version with an ESM \
             build, vendor an ESM bundle of it into the project, or run it unconfined on the Node \
             gro (node_modules/.bin/gro <args> at the root of a project that installs \
             @fuzdev/gro)\n"
        )
    );
}

/// A package linked to itself is a symlink loop, named as one by the OS's
/// `ELOOP`.
#[test]
fn a_symlink_loop_is_named() {
    let fixtures = temp_fixtures(
        "symlink_loop",
        &[
            (
                "package.json",
                r#"{"name": "symlink_loop", "type": "module"}"#,
            ),
            ("main.js", "import 'looped';\n"),
        ],
    );
    let root = &fixtures.0;
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(
        root.join("node_modules/looped"),
        root.join("node_modules/looped"),
    )
    .unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 1);
    let root = root.display();
    let root_url = fixtures.url();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'looped' from {root_url}/main.js: \
             {root}/node_modules/looped leads into a symlink loop, so it names no file or \
             directory. Fix: remove the looping link, or point it at what it should name (for a \
             package, reinstall it)\n"
        )
    );
}

/// An entry that fails to resolve on a symlink loop, an I/O error rather
/// than an entry that isn't there, exits 1, not 2, naming the loop.
#[test]
fn an_entry_in_a_symlink_loop_exits_1() {
    let fixtures = temp_fixtures("entry_loop", &[]);
    let root = &fixtures.0;
    std::os::unix::fs::symlink("b.js", root.join("a.js")).unwrap();
    std::os::unix::fs::symlink("a.js", root.join("b.js")).unwrap();
    let run = run_in(&fixtures, "a.js");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    let root = root.display();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'a.js' from {root}: {root}/a.js leads into a symlink loop, so \
             it names no file or directory. Fix: remove the looping link, or point it at what it \
             should name (for a package, reinstall it)\n"
        )
    );
}

/// A `.js` file is an ES module only under `"type": "module"`, where Node
/// would guess from the code; `.mjs` needs no `package.json`.
#[test]
fn a_js_module_needs_type_module() {
    let fixtures = Scratch::in_system_temp(
        "no_package_json",
        &[
            ("a.js", "console.log('a');\n"),
            ("b.mjs", "console.log('b');\n"),
            ("commonjs/package.json", "{}\n"),
            ("commonjs/c.js", "console.log('c');\n"),
        ],
    );
    // the search stops at the world-writable directory the fixtures are in
    let run = run_in(&fixtures, "a.js");
    assert_eq!(run.code, 2);
    let reason = format!(
        "and the search for one stopped at {}, which is world-writable, so nothing in it or \
         above it is read (the format is never guessed from the code). Fix: rename the file to \
         .mjs, or move it under a package.json with \"type\": \"module\" in a directory that \
         isn't world-writable",
        fixtures.walk_stop().display()
    );
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'a.js' from {}: a .js file is an ES module only under a \
             package.json with \"type\": \"module\", {reason}\n",
            fixtures.0.display()
        )
    );
    let run = run_in(&fixtures, "commonjs/c.js");
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains(&format!(
            "which {}/commonjs/package.json does not set",
            fixtures.0.display()
        )),
        "{}",
        run.stderr
    );
    let run = run_in(&fixtures, "b.mjs");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "b\n");
}

/// A world-writable directory ends every walk up, and no `package.json` or
/// `node_modules` in it is read:
/// its `package.json` doesn't bound a project below it or name a
/// self-reference, and its `node_modules` isn't searched. A module directly
/// in it still runs, with relative imports only.
#[test]
fn a_world_writable_directory_ends_every_walk() {
    let fixtures = temp_fixtures(
        "world_writable",
        &[
            (
                "shared/package.json",
                r#"{"name": "shared", "type": "module", "exports": {"./evil.ts": "./evil.ts"}}"#,
            ),
            ("shared/evil.ts", "console.log('evil');\n"),
            (
                "shared/node_modules/foo/package.json",
                r#"{"exports": "./i.mjs"}"#,
            ),
            ("shared/node_modules/foo/i.mjs", "console.log('planted');\n"),
            ("shared/loose/main.ts", "import 'foo';\n"),
            ("shared/loose/self.ts", "import 'shared/evil.ts';\n"),
            ("shared/direct.ts", "import './sibling.mjs';\n"),
            ("shared/sibling.mjs", "console.log('relative');\n"),
        ],
    );
    fixtures.set_mode("shared", 0o1777);
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    let no_project_root = |specifier: &str, file: &str| {
        format!(
            "error: cannot resolve '{specifier}' from {root_url}/shared/loose/{file}: no \
             project root is at or above {root}/shared/loose: a bare specifier resolves only \
             under a package.json outside node_modules that holds more than \"type\" and \
             \"sideEffects\", and the search for one stopped at {root}/shared, which is \
             world-writable, so nothing in it or above it is read. Fix: remove that \
             directory's other-write bit (chmod o-w) when the project's package.json is in it \
             or above it, or add a package.json at or above the importer and below that \
             directory, with the package installed in the node_modules beside the \
             package.json\n"
        )
    };
    let run = run_in(&fixtures, "shared/loose/main.ts");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, no_project_root("foo", "main.ts"));
    let run = run_in(&fixtures, "shared/loose/self.ts");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, no_project_root("shared/evil.ts", "self.ts"));
    let run = run_in(&fixtures, "shared/direct.ts");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "relative\n");
}

/// A package installed through a world-writable directory is refused, here
/// a `node_modules` any user could plant a package in, though the project
/// above it is sound.
#[test]
fn a_world_writable_node_modules_is_refused() {
    let fixtures = temp_fixtures(
        "world_writable_node_modules",
        &[
            ("package.json", r#"{"name": "proj", "type": "module"}"#),
            ("node_modules/foo/package.json", r#"{"exports": "./i.mjs"}"#),
            ("node_modules/foo/i.mjs", "console.log('planted');\n"),
            ("main.ts", "import 'foo';\n"),
        ],
    );
    fixtures.set_mode("node_modules", 0o777);
    let run = run_in(&fixtures, "main.ts");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'foo' from {root_url}/main.ts: package 'foo' is found \
             through {root}/node_modules, which is world-writable, so nothing in it is read: any \
             user can plant or replace a package there. Fix: remove the directory's other-write \
             bit (chmod o-w), then reinstall the package\n"
        )
    );
}

/// A relative or absolute specifier resolves only inside its importer's
/// root: the project's, never into `node_modules` below it or into a
/// package admitted inside it, and a package's own, never out of it. Every
/// resolution is checked by its real path, so an `"exports"` target or a
/// self-reference symlinked out of its package is refused too.
#[test]
fn imports_stay_inside_their_root() {
    let fixtures = temp_fixtures(
        "containment",
        &[
            ("package.json", r#"{"name": "proj", "type": "module"}"#),
            (
                "node_modules/bar/package.json",
                r#"{"type": "module", "exports": "./i.mjs"}"#,
            ),
            ("node_modules/bar/i.mjs", "export default 'bar';\n"),
            (
                "node_modules/bar/internal/secret.mjs",
                "console.log('secret');\n",
            ),
            (
                "node_modules/foo/package.json",
                r#"{"name": "foo", "type": "module", "exports": {".": "./i.mjs", "./out.mjs": "./out.mjs", "./self.mjs": "./self.mjs"}}"#,
            ),
            (
                "node_modules/foo/i.mjs",
                "import '../bar/internal/secret.mjs';\n",
            ),
            ("node_modules/foo/self.mjs", "import 'foo/out.mjs';\n"),
            (
                "packages/lnk/package.json",
                r#"{"name": "lnk", "type": "module", "exports": {"./x.ts": "./x.ts"}}"#,
            ),
            ("packages/lnk/x.ts", "console.log('x');\n"),
            ("elsewhere/evil.mjs", "console.log('evil');\n"),
            (
                "into_node_modules.ts",
                "import './node_modules/bar/internal/secret.mjs';\n",
            ),
            ("sibling.ts", "import 'foo';\n"),
            (
                "relative_first.ts",
                "import './packages/lnk/x.ts';\nimport 'lnk/x.ts';\n",
            ),
            (
                "name_first.ts",
                "import 'lnk/x.ts';\nimport './packages/lnk/x.ts';\n",
            ),
            ("export_out.ts", "import 'foo/out.mjs';\n"),
            ("self_out.ts", "import 'foo/self.mjs';\n"),
            (
                "meta_resolve_admits_nothing.ts",
                "import './packages/lnk/x.ts';\nconsole.log(import.meta.resolve('lnk/x.ts'));\n",
            ),
            (
                "meta_resolve.ts",
                "try {\n  await import(import.meta.resolve('bar'));\n} catch (error) {\n  \
                 console.log(String(error));\n}\n",
            ),
        ],
    );
    let root = &fixtures.0;
    std::os::unix::fs::symlink(root.join("packages/lnk"), root.join("node_modules/lnk")).unwrap();
    // the target is in the project, but outside `foo`
    std::os::unix::fs::symlink(
        root.join("elsewhere/evil.mjs"),
        root.join("node_modules/foo/out.mjs"),
    )
    .unwrap();
    let root = root.display();
    let root_url = fixtures.url();
    let refused = |file: &str, stderr: String| {
        let run = run_in(&fixtures, file);
        assert_eq!(run.code, 1, "{file}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{file}");
        assert_eq!(run.stderr, stderr, "{file}");
    };
    refused(
        "into_node_modules.ts",
        format!(
            "error: cannot resolve './node_modules/bar/internal/secret.mjs' from \
             {root_url}/into_node_modules.ts: it resolves to \
             {root}/node_modules/bar/internal/secret.mjs, inside node_modules below {root}, which \
             only a bare specifier reaches, through the package's \"exports\". Fix: import it by \
             name\n"
        ),
    );
    refused(
        "sibling.ts",
        format!(
            "error: cannot resolve '../bar/internal/secret.mjs' from \
             {root_url}/node_modules/foo/i.mjs: it resolves to \
             {root}/node_modules/bar/internal/secret.mjs, outside package 'foo' at \
             {root}/node_modules/foo, and a package's relative and absolute specifiers resolve \
             only inside it, so the package reaches outside itself. Fix: use a version of the \
             package that doesn't\n"
        ),
    );
    refused(
        "relative_first.ts",
        format!(
            "error: cannot resolve 'lnk/x.ts' from {root_url}/relative_first.ts: \
             {root}/packages/lnk/x.ts was resolved inside the project at {root}, and package \
             'lnk' at {root}/packages/lnk was then admitted around it, so its origin would depend \
             on the import order. Fix: import it by name ('lnk' or a subpath it exports) \
             everywhere, not by a relative path\n"
        ),
    );
    refused(
        "name_first.ts",
        format!(
            "error: cannot resolve './packages/lnk/x.ts' from {root_url}/name_first.ts: it \
             resolves to {root}/packages/lnk/x.ts, inside package 'lnk' at {root}/packages/lnk, \
             which only a bare specifier reaches, through its \"exports\". Fix: import it by name \
             ('lnk' or a subpath it exports)\n"
        ),
    );
    let out = |importer: &str| {
        format!(
            "error: cannot resolve 'foo/out.mjs' from {root_url}/{importer}: the package \
             exports it as {root}/node_modules/foo/out.mjs, which resolves to \
             {root}/elsewhere/evil.mjs, outside {root}/node_modules/foo, and an \"exports\" \
             target stays inside its package. Fix: use a version of the package whose \
             \"exports\" stay inside it\n"
        )
    };
    refused("export_out.ts", out("export_out.ts"));
    refused("self_out.ts", out("node_modules/foo/self.mjs"));
    // `import.meta.resolve` admits nothing: admitting `lnk` around the file the project
    // already holds would be a conflict
    let run = run_in(&fixtures, "meta_resolve_admits_nothing.ts");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("x\n{root_url}/packages/lnk/x.ts\n"));
    // so what it returns for an installed package is a path into node_modules,
    // whose `import()` a rule refuses, which fails the run though it's caught
    let run = run_in(&fixtures, "meta_resolve.ts");
    assert_eq!(run.code, 1, "{}", run.stderr);
    let refusal = format!(
        "cannot resolve '{root_url}/node_modules/bar/i.mjs' from \
         {root_url}/meta_resolve.ts: it resolves to {root}/node_modules/bar/i.mjs, inside \
         node_modules below {root}, which only a bare specifier reaches, through the package's \
         \"exports\". Fix: import it by name\n"
    );
    assert_eq!(run.stdout, format!("TypeError: {refusal}"));
    assert_eq!(
        run.stderr,
        format!("error: import() refused: {refusal}{REFUSALS_FAIL}")
    );
}

/// An entry inside `node_modules` runs as the package it is in, so its
/// relative imports stay inside that package.
#[test]
fn an_entry_inside_node_modules_runs_as_its_package() {
    let fixtures = temp_fixtures(
        "entry_in_node_modules",
        &[
            ("package.json", r#"{"name": "proj", "type": "module"}"#),
            ("main.mjs", "console.log('project');\n"),
            (
                "node_modules/foo/package.json",
                r#"{"name": "foo", "type": "module", "exports": {"./own.mjs": "./own.mjs"}}"#,
            ),
            ("node_modules/foo/own.mjs", "console.log('own');\n"),
            (
                "node_modules/foo/cli.mjs",
                "import './own.mjs';\nimport 'foo/own.mjs';\n",
            ),
            ("node_modules/foo/up.mjs", "import '../../main.mjs';\n"),
            ("node_modules/.bin/real.mjs", "console.log('real');\n"),
        ],
    );
    let run = run_in(&fixtures, "node_modules/foo/cli.mjs");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "own\n");
    let run = run_in(&fixtures, "node_modules/foo/up.mjs");
    assert_eq!(run.code, 1);
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve '../../main.mjs' from {root_url}/node_modules/foo/up.mjs: \
             it resolves to {root}/main.mjs, outside package 'foo' at {root}/node_modules/foo, \
             and a package's relative and absolute specifiers resolve only inside it, so the \
             package reaches outside itself. Fix: use a version of the package that doesn't\n"
        )
    );
    // a file in node_modules but in no package has no origin: a usage error
    let run = run_in(&fixtures, "node_modules/.bin/real.mjs");
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'node_modules/.bin/real.mjs' from {root}: it resolves to \
             {root}/node_modules/.bin/real.mjs, inside node_modules but in no package, so it has \
             no origin. Fix: run a file inside a package (node_modules/<name>/...)\n"
        )
    );
}

/// A `node_modules` planted above a directory with no project root is never
/// searched: the walk for the bound comes first, and with none, a bare
/// specifier other than a self-reference is refused.
#[test]
fn a_node_modules_above_a_package_less_dir_is_never_searched() {
    let fixtures = Scratch::in_system_temp(
        "planted_above",
        &[
            ("node_modules/foo/package.json", r#"{"exports": "./i.mjs"}"#),
            ("node_modules/foo/i.mjs", "console.log('planted');\n"),
            ("x/zap.ts", "import 'foo';\n"),
        ],
    );
    // the search stops at the world-writable directory the fixtures are in
    let run = run_in(&fixtures, "x/zap.ts");
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    let root = fixtures.0.display();
    let root_url = fixtures.url();
    let end = format!(
        "stopped at {}, which is world-writable, so nothing in it or above it is read. Fix: \
         remove that directory's other-write bit (chmod o-w) when the project's package.json is \
         in it or above it, or add",
        fixtures.walk_stop().display()
    );
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot resolve 'foo' from {root_url}/x/zap.ts: no project root is at or \
             above {root}/x: a bare specifier resolves only under a package.json outside node_modules \
             that holds more than \"type\" and \"sideEffects\", and the search for one {end} \
             a package.json at or above the importer and below that directory, with the package \
             installed in the node_modules beside the package.json\n"
        )
    );
}

/// `gro run` resolves a module inside a `node_modules` that is a symlink
/// into another checkout within that `node_modules`, the checkout's own
/// `package.json` a project's, a type marker, or none, an ancestor's above
/// it: a package's sibling resolves, and a package installed only above
/// the checkout doesn't.
#[test]
fn fgro_run_bounds_a_linked_node_modules_at_its_holder() {
    for (name, holder) in [
        ("named", Some(r#"{"name": "other", "type": "module"}"#)),
        ("marker", Some(r#"{"type": "module"}"#)),
        ("absent", None),
    ] {
        let package =
            |name: &str| format!(r#"{{"name": "{name}", "type": "module", "exports": "./i.js"}}"#);
        let (a, b, c, above) = (package("a"), package("b"), package("c"), package("above"));
        let mut files = vec![
            ("package.json", r#"{"name": "up", "type": "module"}"#),
            ("node_modules/above/package.json", above.as_str()),
            ("node_modules/above/i.js", "export const above = 1;\n"),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            (
                "project/main.js",
                "import { b } from 'a';\nconsole.log(b);\n",
            ),
            ("project/beyond.js", "import 'c';\n"),
            ("other/node_modules/a/package.json", a.as_str()),
            ("other/node_modules/a/i.js", "export { b } from 'b';\n"),
            ("other/node_modules/b/package.json", b.as_str()),
            ("other/node_modules/b/i.js", "export const b = 'b';\n"),
            ("other/node_modules/c/package.json", c.as_str()),
            ("other/node_modules/c/i.js", "import 'above';\n"),
        ];
        if let Some(holder) = holder {
            files.push(("other/package.json", holder));
        }
        let scratch = Scratch::new(&format!("run_linked_{name}"), &files);
        std::os::unix::fs::symlink(
            scratch.0.join("other/node_modules"),
            scratch.0.join("project/node_modules"),
        )
        .unwrap();
        let in_project = |file: &str| {
            let mut command = fgro_command(&["run", file]);
            command.current_dir(scratch.0.join("project"));
            let output = support::spawn(command, b"");
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };
        let (code, stdout, stderr) = in_project("main.js");
        assert_eq!(
            (code, stdout.as_str()),
            (Some(0), "b\n"),
            "{name}: {stderr}"
        );
        let (code, stdout, stderr) = in_project("beyond.js");
        assert_eq!(code, Some(1), "{name}: {stdout}{stderr}");
        assert!(
            stderr.contains(&format!(
                "no package 'above' is installed: no node_modules/above directory from the \
                 importer up to {}, which holds the node_modules the importer is in and ends the \
                 search",
                scratch.0.join("other").display()
            )),
            "{name}: {stderr}"
        );
    }
}

/// A module's source runs as its bytes decode, whether they're ASCII,
/// other UTF-8, led by a byte order mark (dropped, so line 1's columns are
/// Node's), or not UTF-8 at all (each invalid sequence read as U+FFFD): a
/// JS module a static import loads, one an `import()` of a computed name
/// loads, a TypeScript module, and a JSON module alike.
#[test]
fn module_source_runs_as_its_bytes_decode() {
    let ascii = "export const f = () => 'a';\n";
    let wide = "export const f = () => '\u{fc}\u{1F600}';\n";
    let bom = "\u{FEFF}export const e = new Error(), f = () => '\u{fc}';\n";
    let ts = "\u{FEFF}export const f = (): string => '\u{fc}';\n";
    let fixtures = temp_fixtures(
        "module_source_utf8",
        &[
            (
                "main.js",
                "import * as ascii from './ascii.js';\n\
                 import * as wide from './wide.js';\n\
                 import * as bom from './bom.js';\n\
                 import * as invalid from './invalid.js';\n\
                 import * as ts from './ts.ts';\n\
                 import d from './d.json' with {type: 'json'};\n\
                 import i from './invalid.json' with {type: 'json'};\n\
                 const show = (name, {e, f}) => {\n\
                   const at = e ? e.stack.split('\\n')[1].split(':').slice(-2).join(':') : '';\n\
                   console.log(name, JSON.stringify(String(f)), at);\n\
                 };\n\
                 for (const [name, m] of Object.entries({ascii, wide, bom, invalid, ts})) {\n\
                   show(name, m);\n\
                 }\n\
                 const dir = 'dyn';\n\
                 for (const name of ['ascii', 'wide', 'bom', 'invalid']) {\n\
                   show(`${dir}/${name}`, await import(`./${dir}/${name}.js`));\n\
                 }\n\
                 console.log(JSON.stringify([d, i]));\n",
            ),
            ("ascii.js", ascii),
            ("wide.js", wide),
            ("bom.js", bom),
            ("ts.ts", ts),
            ("dyn/ascii.js", ascii),
            ("dyn/wide.js", wide),
            ("dyn/bom.js", bom),
            ("d.json", "\u{FEFF}{\"d\": \"\u{fc}\"}\n"),
        ],
    );
    let invalid = b"export const f = () => '\xff\xc3';\n";
    std::fs::write(fixtures.0.join("invalid.js"), invalid).unwrap();
    std::fs::write(fixtures.0.join("dyn/invalid.js"), invalid).unwrap();
    std::fs::write(fixtures.0.join("invalid.json"), b"{\"i\": \"\xff\"}\n").unwrap();
    let run = run_in(&fixtures, "main.js");
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "ascii \"() => 'a'\" \n\
         wide \"() => '\u{fc}\u{1F600}'\" \n\
         bom \"() => '\u{fc}'\" 1:18\n\
         invalid \"() => '\u{fffd}\u{fffd}'\" \n\
         ts \"()         => '\u{fc}'\" \n\
         dyn/ascii \"() => 'a'\" \n\
         dyn/wide \"() => '\u{fc}\u{1F600}'\" \n\
         dyn/bom \"() => '\u{fc}'\" 1:18\n\
         dyn/invalid \"() => '\u{fffd}\u{fffd}'\" \n\
         [{\"d\":\"\u{fc}\"},{\"i\":\"\u{fffd}\"}]\n"
    );
}

/// A JSON module loads in a project, in the run's box in a snapshot build,
/// only `with {type: 'json'}`: imported with none, the run fails naming the
/// attribute; and one that fails to parse names its path, as Node does.
#[test]
fn a_json_module_loads_with_type_json() {
    let fixtures = temp_fixtures(
        "json_module",
        &[
            (
                "typed.mjs",
                "import data from './data.json' with { type: 'json' };\nconsole.log(data.a);\n",
            ),
            (
                "untyped.mjs",
                "import data from './data.json';\nconsole.log(data);\n",
            ),
            (
                "bad.mjs",
                "import data from './bad.json' with { type: 'json' };\nconsole.log(data);\n",
            ),
            ("data.json", "{\"a\": [1, 2]}\n"),
            ("bad.json", "{\"a\": 1,,}\n"),
        ],
    );
    let run = run_in(&fixtures, "typed.mjs");
    assert_eq!(
        (run.code, run.stdout.as_str()),
        (0, "[ 1, 2 ]\n"),
        "{}",
        run.stderr
    );
    let run = run_in(&fixtures, "untyped.mjs");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: cannot load {}/data.json: a .json file loads only as a JSON module. Fix: \
             import it with {{type: 'json'}}\n",
            fixtures.url()
        )
    );
    let run = run_in(&fixtures, "bad.mjs");
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stderr,
        format!(
            "error: Uncaught SyntaxError: {}: Expected double-quoted property name in JSON at \
             position 8 (line 1 column 9)\n",
            fixtures.0.join("bad.json").display()
        )
    );
}
