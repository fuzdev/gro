//! A project whose `node_modules` links another checkout's: what the realm
//! reads through the link, and what a write flag writes through it.

use gro_runtime::BINARY_NAME;

use crate::support::{Scratch, fgro_command};
use crate::{CLEARED, FAKE_TOOL, checkout_node_modules, copy_tree, probed, run};

/// A project whose `node_modules` links another checkout's reads through it
/// in the realm, as the box does, with a write flag on that checkout's
/// `node_modules` too; a read through any other symlink leaving the root is
/// still refused, failing the run.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_realm_reads_a_linked_node_modules_and_no_other_link_out() {
    let genfile = |path: &str| {
        format!(
            "import {{fs}} from '@fuzdev/gro/fs.ts';\n\
             export const gen = async () => {{\n\
             \tconst real = await fs.real_path(`${{fs.project.path}}/{path}`);\n\
             \tconst dir = await fs.open_dir(real.slice(0, real.lastIndexOf('/')));\n\
             \tconsole.error(`probe: read ${{await dir.exists(real.slice(real.lastIndexOf('/') + 1))}}`);\n\
             \treturn '// read\\n';\n\
             }};\n"
        )
    };
    let linked = genfile("node_modules/esm-env/package.json");
    let out = genfile("src/out/secret.txt");
    let scratch = Scratch::new(
        "verb_box_realm_link",
        &[
            ("outside/secret.txt", "secret"),
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/src/linked.gen.ts", &linked),
        ],
    );
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(checkout_node_modules(), project.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(scratch.0.join("outside"), project.join("src/out")).unwrap();
    let generate = |flags: &[String]| {
        let mut args = vec!["gen".to_owned()];
        args.extend_from_slice(flags);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut command = fgro_command(&args);
        for name in CLEARED {
            command.env_remove(name);
        }
        command.current_dir(&project);
        run(command)
    };
    let write_flag = format!("--allow-write={}", checkout_node_modules().display());
    for flags in [Vec::new(), vec![write_flag]] {
        let (code, stdout, stderr) = generate(&flags);
        assert_eq!(code, Some(0), "{flags:?}: {stdout}{stderr}");
        assert!(stderr.contains("probe: read true"), "{flags:?}: {stderr}");
    }
    std::fs::remove_file(project.join("src/linked.gen.ts")).unwrap();
    std::fs::write(project.join("src/out.gen.ts"), out).unwrap();
    let (code, stdout, stderr) = generate(&[]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("fs refused"), "{stderr}");
    assert!(!stderr.contains("probe: read"), "{stderr}");
}

/// The realm's root on a linked `node_modules` reads only: with no write
/// flag on its target, a write through the link is the realm's refusal,
/// `not_granted`, before the box would refuse it.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_realm_root_on_a_linked_node_modules_reads_only() {
    let genfile = "import {fs} from '@fuzdev/gro/fs.ts';\n\
         export const gen = async () => {\n\
         \tconst dir = await fs.open_dir(`${fs.project.path}/node_modules`);\n\
         \ttry { await dir.write('gro_probe_never_written.txt', 'x', {create_new: true}); console.error('probe: wrote'); }\n\
         \tcatch (e) { console.error(`probe: ${e.kind}`); }\n\
         \treturn '// read\\n';\n\
         };\n";
    let scratch = Scratch::new(
        "verb_box_realm_link_read_only",
        &[
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/src/linked.gen.ts", genfile),
        ],
    );
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(checkout_node_modules(), project.join("node_modules")).unwrap();
    let mut command = fgro_command(&["gen"]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command.current_dir(&project);
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("probe: not_granted"), "{stderr}");
    assert!(
        !checkout_node_modules()
            .join("gro_probe_never_written.txt")
            .exists()
    );
}

/// With `--allow-run-write=vitest:` naming where a linked `node_modules`
/// leads, the run's box writes there too, so the realm's root on the link,
/// read only, is the one wall before the engine: a write through the link
/// is still the realm's refusal, `not_granted`, and nothing lands in the
/// other directory, a copy of the packages Gro's library reads beside a
/// fake vitest, never the checkout's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn the_realm_root_on_a_linked_node_modules_reads_only_under_a_program_s_flag() {
    let genfile = "import {fs} from '@fuzdev/gro/fs.ts';\n\
         export const gen = async () => {\n\
         \tconst dir = await fs.open_dir(`${fs.project.path}/node_modules`);\n\
         \ttry { await dir.write('gro_probe_never_written.txt', 'x', {create_new: true}); console.error('probe: wrote'); }\n\
         \tcatch (e) { console.error(`probe: ${e.kind}`); }\n\
         \treturn '// read\\n';\n\
         };\n";
    let scratch = Scratch::new(
        "verb_box_realm_link_run_write",
        &[
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/src/linked.gen.ts", genfile),
            ("other/node_modules/.bin/vitest", FAKE_TOOL),
        ],
    );
    scratch.make_executable("other/node_modules/.bin/vitest");
    let other = scratch.0.join("other/node_modules").canonicalize().unwrap();
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(&checkout_node_modules().join(package), &other.join(package));
    }
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(&other, project.join("node_modules")).unwrap();
    let flag = format!("--allow-run-write=vitest:{}", other.display());
    let mut command = fgro_command(&["gen", "--allow-run=vitest", &flag]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command.current_dir(&project);
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("probe: not_granted"), "{stdout}{stderr}");
    assert!(
        !other.join("gro_probe_never_written.txt").exists(),
        "{stdout}{stderr}"
    );
}

/// With `--allow-write=` naming where a linked `node_modules` leads, the
/// realm writes through the link's own spelling, the write flag's root and
/// the read root naming one directory; the write lands in the other
/// directory, a copy of the packages Gro's library reads, never the
/// checkout's. Written plain, as a tool directory is: a symlink made
/// there beside the file written is refused, and none is left.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_write_flag_on_a_linked_node_modules_writes_through_the_link() {
    let genfile = "import {fs} from '@fuzdev/gro/fs.ts';\n\
         export const gen = async () => {\n\
         \tconst dir = await fs.open_dir(`${fs.project.path}/node_modules`);\n\
         \tawait dir.write('written_through.txt', 'x');\n\
         \tlet linked = 'made';\n\
         \ttry {\n\
         \t\tawait dir.symlink('linked_through', 'written_through.txt');\n\
         \t} catch (error) {\n\
         \t\tlinked = String(error?.kind ?? error);\n\
         \t}\n\
         \tconsole.error(`probe: symlink ${linked}`);\n\
         \treturn '// wrote\\n';\n\
         };\n";
    let scratch = Scratch::new(
        "verb_box_realm_link_write",
        &[
            ("project/package.json", r#"{"name": "p", "type": "module"}"#),
            ("project/src/write.gen.ts", genfile),
        ],
    );
    let other = scratch.0.join("other/node_modules");
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(&checkout_node_modules().join(package), &other.join(package));
    }
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(&other, project.join("node_modules")).unwrap();
    let flag = format!("--allow-write={}", other.display());
    let mut command = fgro_command(&["gen", &flag]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command.current_dir(&project);
    let (code, stdout, stderr) = run(command);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(other.join("written_through.txt").exists(), "{stderr}");
    assert!(
        stderr.contains("probe: symlink permission_denied"),
        "{stdout}{stderr}"
    );
    assert!(
        std::fs::symlink_metadata(other.join("linked_through")).is_err(),
        "{stderr}"
    );
}

/// A `node_modules` linked from another checkout gets no tool directory,
/// and a tool writes there only what `--allow-run-write=` names for it:
/// `--allow-write=` naming where it leads makes nothing there and lets no
/// tool write it, and `--allow-run-write=vitest:` naming it lets vitest
/// write there and no other tool, the run's note saying which and, where a
/// `package.json` beside the target makes it a checkout's, giving the
/// command again with the flags for the rest. The other directory holds
/// the fake table tools and a copy of the packages Gro's library reads,
/// never the checkout's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_linked_node_modules_is_written_only_by_a_program_s_flag() {
    let package_json = r#"{"name": "p", "type": "module", "devDependencies": {"vitest": "*", "@sveltejs/kit": "*"}}"#;
    let scratch = Scratch::new(
        "verb_box_linked_writes",
        &[
            ("tmp/.keep", ""),
            ("project/package.json", package_json),
            ("project/src/probe.ts", "// probed\n"),
            ("other/package.json", r#"{"name": "other"}"#),
            ("other/node_modules/.bin/vitest", FAKE_TOOL),
            ("other/node_modules/.bin/svelte-kit", FAKE_TOOL),
            ("other/node_modules/$app/.keep", ""),
            (
                "other/node_modules/vitest/package.json",
                r#"{"name": "vitest", "version": "1.0.0"}"#,
            ),
            (
                "other/node_modules/@sveltejs/kit/package.json",
                r#"{"name": "@sveltejs/kit", "version": "1.0.0"}"#,
            ),
        ],
    );
    scratch.make_executable("other/node_modules/.bin/vitest");
    scratch.make_executable("other/node_modules/.bin/svelte-kit");
    let other = scratch.0.join("other/node_modules").canonicalize().unwrap();
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(&checkout_node_modules().join(package), &other.join(package));
    }
    let project = scratch.0.join("project");
    std::os::unix::fs::symlink(&other, project.join("node_modules")).unwrap();
    let run_check = |flag: &str| {
        let mut command = fgro_command(&[
            "check",
            flag,
            "--no-typecheck",
            "--no-lint",
            "--no-format",
            "--no-package_json",
        ]);
        for name in CLEARED {
            command.env_remove(name);
        }
        command
            .current_dir(&project)
            .env("TMPDIR", scratch.0.join("tmp"));
        let (code, stdout, stderr) = run(command);
        let output = format!("{stdout}{stderr}");
        assert_eq!(code, Some(0), "{flag}: {output}");
        let note = stderr
            .lines()
            .find(|line| line.starts_with("note: node_modules is a symlink"))
            .unwrap_or_default()
            .to_owned();
        (output, probed(&stdout, &stderr), note)
    };
    let link = format!(
        "note: node_modules is a symlink to {}, which the box follows to read and execute, and ",
        other.display()
    );
    // gro's own code's flag: no tool directory made there, no tool writing
    let (output, probed, note) = run_check(&format!("--allow-write={}", other.display()));
    for (name, what) in [
        ("vitest_nm", "EACCES"),
        ("vitest_vite", "ENOENT"),
        ("svelte-kit_nm", "EACCES"),
        ("svelte-kit_vite", "ENOENT"),
    ] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    for dir in [".vite", ".vite-temp"] {
        assert!(!other.join(dir).exists(), "{dir}: {output}");
    }
    // no tool directory made, so no module cache for vitest
    assert_eq!(
        probed.get("vitest_module_cache").map(String::as_str),
        Some("--fsModuleCache=false"),
        "{output}"
    );
    // the checkout's own `$app`, which no tool wrote
    assert_eq!(
        std::fs::read_dir(other.join("$app")).unwrap().count(),
        1,
        "{output}"
    );
    assert!(!other.join("vitest_w").exists(), "{output}");
    // no tool's directories but `$app` are there, so each flag names the
    // target itself, in the whole command, after the command's own grant
    // flag and before its args
    let other_text = other.display();
    let args = "--no-typecheck --no-lint --no-format --no-package_json";
    assert_eq!(
        note,
        format!(
            "{link}no tool writes in it; that checkout's own commands run what a tool writes \
             there, and this command's tools write there with: {BINARY_NAME} check \
             --allow-write={other_text} '--allow-run-write=svelte-kit:{other_text}' \
             '--allow-run-write=vitest:{other_text}' {args}"
        ),
        "{output}"
    );
    // vitest's own flag: vitest writes there, and no other tool
    let (output, probed, note) =
        run_check(&format!("--allow-run-write=vitest:{}", other.display()));
    for (name, what) in [
        ("vitest_nm", "ok"),
        ("vitest_vite", "ENOENT"),
        ("svelte-kit_nm", "EACCES"),
    ] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    assert!(other.join("vitest_w").exists(), "{output}");
    assert!(!other.join("svelte-kit_w").exists(), "{output}");
    assert_eq!(
        note,
        format!(
            "{link}of the tools only vitest writes in it, where --allow-run-write= names; that \
             checkout's own commands run what a tool writes there, and the rest of this command's \
             tools write there with: {BINARY_NAME} check --allow-run-write=vitest:{other_text} \
             '--allow-run-write=svelte-kit:{other_text}' {args}"
        ),
        "{output}"
    );
    // no `package.json` beside the target: no checkout's, so the shape
    // alone, no flags to paste
    std::fs::remove_file(scratch.0.join("other/package.json")).unwrap();
    let (output, _, note) = run_check(&format!("--allow-write={}", other.display()));
    assert_eq!(
        note,
        format!(
            "{link}no tool writes in it: --allow-run-write=<program>:<dirs> naming where it \
             leads lets that tool write there"
        ),
        "{output}"
    );
    // svelte-kit's flag on `$app` there, as the linked-worktree spelling
    // names it: its files written, and no symlink made there
    let (output, probed, _) = run_check(&format!(
        "--allow-run-write=svelte-kit:{}",
        other.join("$app").display()
    ));
    for (name, what) in [("svelte-kit_app", "ok"), ("svelte-kit_link_app", "EACCES")] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
}
