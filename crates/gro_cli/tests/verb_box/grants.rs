//! Each program writing by its grant beside the table's, a write flag on a
//! tool directory writing it plain, and vitest's module cache kept only
//! where its box is the table's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::support::{self, Scratch, fgro_command};
use crate::{CLEARED, FAKE_TOOL, checkout_node_modules, copy_tree, probed, python3, run};

/// The genfile of [`each_program_writes_by_its_grant_beside_the_table_s`],
/// `PYDIR` the directory `python3` is found in: a program a flag grants and
/// one found beneath an exec root, each made twice and launched by each
/// handle, write no tool directory, and each keeps one temporary directory
/// across its handles and launches.
const GRANT_GENFILE: &str = "import {fs} from '@fuzdev/gro/fs.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
const lines = (text) => {
\tfor (const line of text.split('\\n')) if (line.startsWith('probe: ')) console.error(line);
};
const script = 'import os, sys\\n' +
\t'try:\\n    open(\"node_modules/.vite/\" + sys.argv[1], \"w\").write(\"x\")\\n    r = \"ok\"\\n' +
\t'except OSError as e:\\n    r = e.strerror\\n' +
\t'print(\"probe:\", sys.argv[1] + \"_vite\", r)\\nprint(\"probe:\", sys.argv[1] + \"_tmpdir\", os.environ[\"TMPDIR\"])\\n';
export const gen = async () => {
\tconst python = spawn.program('python3');
\tconst found = await spawn.find_in(await fs.open_dir('PYDIR'), 'python3');
\tconst python_again = spawn.program('python3');
\tconst found_again = await spawn.find_in(await fs.open_dir('PYDIR'), 'python3');
\tfor (const [name, program] of [['flag', python], ['flag_again', python_again], ['found', found], ['found_again', found_again]]) {
\t\tlines((await program.out(['-I', '-c', script, name])).stdout);
\t}
\treturn '// probed\\n';
};
";

/// Each program writes by its own grant beside the grants table's tools:
/// `vitest`, named by its plain name by `--allow-run-write=`, writes its
/// directory and its own tool directories, `svelte-kit`, a table tool no
/// flag names, its own and not that directory, eslint, one that names
/// none, no tool directory, none writes another's or `src`, no tool
/// writes `node_modules/.vite` beside vitest's own cache, and `$app` is
/// `svelte-kit`'s alone; no tool makes a symlink or a FIFO in a tool
/// directory, even its own, nor moves a directory in from the one its flag
/// names or its own temporary directory, where vitest still makes a symlink
/// in the directory its flag names, unless that directory is in a tool
/// directory;
/// a program a flag grants and one found beneath an exec root write no
/// tool directory, and each program keeps one temporary directory across
/// its handles and launches, apart from every other program's.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn each_program_writes_by_its_grant_beside_the_table_s() {
    let python_dir = python3().parent().unwrap().to_owned();
    let genfile = GRANT_GENFILE.replace("PYDIR", &python_dir.display().to_string());
    let package_json = r#"{"name": "p", "type": "module", "devDependencies": {"vitest": "*", "@sveltejs/kit": "*", "eslint": "*"}}"#;
    let scratch = Scratch::new(
        "verb_box_grant_writes",
        &[
            ("tmp/.keep", ""),
            ("project/package.json", package_json),
            ("project/src/probe.gen.ts", &genfile),
            ("project/src/probe.ts", "// probed\n"),
            ("project/out/.keep", ""),
            ("project/node_modules/.bin/vitest", FAKE_TOOL),
            ("project/node_modules/.bin/svelte-kit", FAKE_TOOL),
            ("project/node_modules/.bin/eslint", FAKE_TOOL),
            (
                "project/node_modules/vitest/package.json",
                r#"{"name": "vitest", "version": "1.0.0"}"#,
            ),
            (
                "project/node_modules/@sveltejs/kit/package.json",
                r#"{"name": "@sveltejs/kit", "version": "1.0.0"}"#,
            ),
        ],
    );
    scratch.make_executable("project/node_modules/.bin/vitest");
    scratch.make_executable("project/node_modules/.bin/svelte-kit");
    scratch.make_executable("project/node_modules/.bin/eslint");
    let project = scratch.0.join("project");
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(
            &checkout_node_modules().join(package),
            &project.join("node_modules").join(package),
        );
    }
    let run_in = format!("--allow-run-in={}", python_dir.display());
    let read = format!("--allow-read={}", python_dir.display());
    let mut command = fgro_command(&[
        "check",
        "--allow-run=python3",
        "--allow-run-write=vitest:out",
        &run_in,
        &read,
        "--no-typecheck",
        "--no-format",
        "--no-package_json",
        "--lint",
    ]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(&project)
        .env("TMPDIR", scratch.0.join("tmp"));
    let (code, stdout, stderr) = run(command);
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{output}");
    let probed = probed(&stdout, &stderr);
    // beneath no directory a rule writes, the run's own mounts refuse it first
    let walled = support::write_refused_outside();
    let walled_words = if walled == "EROFS" {
        "Read-only file system"
    } else {
        "Permission denied"
    };
    for (name, what) in [
        ("vitest_out", "ok"),
        ("vitest_vite", walled),
        ("vitest_src", walled),
        ("vitest_kit", "EACCES"),
        ("vitest_dev", "ok"),
        ("vitest_types", "ok"),
        ("vitest_app", "EACCES"),
        ("vitest_link_dev", "EACCES"),
        ("vitest_link_out", "ok"),
        ("vitest_move_out", "EXDEV"),
        ("vitest_move_tmp", "EXDEV"),
        ("svelte-kit_move_tmp", "EXDEV"),
        ("vitest_fifo_dev", "EACCES"),
        ("svelte-kit_fifo_dev", "EACCES"),
        ("svelte-kit_link_dev", "EACCES"),
        ("eslint_link_dev", "EACCES"),
        ("vitest_temp", "ok"),
        ("vitest_cache", "ok"),
        ("svelte-kit_out", "EACCES"),
        ("svelte-kit_vite", walled),
        ("svelte-kit_src", walled),
        ("svelte-kit_kit", "ok"),
        ("svelte-kit_app", "ok"),
        ("svelte-kit_temp", "ok"),
        ("svelte-kit_cache", "EACCES"),
        ("eslint_out", "EACCES"),
        ("eslint_kit", "EACCES"),
        ("eslint_dev", "EACCES"),
        ("eslint_app", "EACCES"),
        ("eslint_temp", "EACCES"),
        ("eslint_cache", "EACCES"),
        ("flag_vite", walled_words),
        ("found_vite", walled_words),
    ] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    assert_eq!(
        probed["flag_tmpdir"], probed["flag_again_tmpdir"],
        "{output}"
    );
    assert_eq!(
        probed["found_tmpdir"], probed["found_again_tmpdir"],
        "{output}"
    );
    let temps: BTreeSet<&str> = [
        "flag_tmpdir",
        "found_tmpdir",
        "vitest_tmpdir",
        "svelte-kit_tmpdir",
        "eslint_tmpdir",
    ]
    .iter()
    .map(|name| probed[*name].as_str())
    .collect();
    assert_eq!(temps.len(), 5, "{output}");
    // only what some program of the command writes is made, and nothing
    // beside vitest's cache in `node_modules/.vite`
    for (dir, made) in [
        (".svelte-kit/generated/dev", true),
        ("node_modules/.vite/vitest", true),
        ("node_modules/.vite/deps", false),
        (".fuz", false),
    ] {
        assert_eq!(project.join(dir).is_dir(), made, "{dir}: {output}");
    }
    // a flag naming a tool directory gives no symlink, FIFO, or entry moved
    // in there, though its writes, the directory named once in the note
    let mut command = fgro_command(&["test", "--allow-run-write=vitest:.svelte-kit/generated/dev"]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(&project)
        .env("TMPDIR", scratch.0.join("tmp"));
    let (code, stdout, stderr) = run(command);
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{output}");
    let probed = crate::probed(&stdout, &stderr);
    for (name, what) in [
        ("vitest_dev", "ok"),
        ("vitest_link_dev", "EACCES"),
        ("vitest_fifo_dev", "EACCES"),
        ("vitest_move_tmp", "EXDEV"),
    ] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
    // a flag on a directory holding a tool directory, and lying in none,
    // writes it plain too, so the special rights don't come back inside the
    // tool directory by Landlock's union along the path
    let mut command = fgro_command(&["test", "--allow-run-write=vitest:node_modules"]);
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(&project)
        .env("TMPDIR", scratch.0.join("tmp"));
    let (code, stdout, stderr) = run(command);
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{output}");
    let probed = crate::probed(&stdout, &stderr);
    for (name, what) in [
        ("vitest_cache", "ok"),
        ("vitest_nm", "ok"),
        ("vitest_link_cache", "EACCES"),
        ("vitest_link_app", "EACCES"),
    ] {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
}

/// The genfile of [`a_write_flag_on_a_tool_directory_writes_it_plain`]:
/// gro's own code makes a symlink in a tool directory `--allow-write=`
/// names, and in a directory it names elsewhere, `VICTIM` the link's target.
const PLAIN_GENFILE: &str = "import {fs} from '@fuzdev/gro/fs.ts';
const attempt = async (name, dir) => {
\tlet result;
\ttry {
\t\tconst opened = await fs.open_dir(`${fs.project.path}/${dir}`);
\t\tresult = await opened.symlink('realm_l', 'VICTIM');
\t} catch (error) {
\t\tresult = String(error?.kind ?? error?.code ?? error);
\t}
\tconsole.error(`probe: ${name} ${result}`);
};
export const gen = async () => {
\tawait attempt('realm_link_dev', '.svelte-kit/generated/dev');
\tawait attempt('realm_link_out', 'out');
\treturn '// probed\\n';
};
";

/// `gro gen <flags>` in a fresh project: its `package.json`
/// `package_json`, `files` beside it, an `out` directory, the genfile
/// `genfile` (`VICTIM` the path of a file outside the project, which no
/// write may reach), a temporary directory of its own, and the packages
/// gen loads copied into its `node_modules`, each `.bin` script in `files`
/// executable. Returns the run's output, what it probed, and the tree,
/// once the run exits 0 and the victim is as it was.
fn plain_flag_gen(
    name: &str,
    package_json: &str,
    files: &[(&str, &str)],
    genfile: &str,
    flags: &[&str],
) -> (String, BTreeMap<String, String>, Scratch) {
    let mut entries: Vec<(String, &str)> = vec![
        ("tmp/.keep".to_owned(), ""),
        ("victim.txt".to_owned(), "kept\n"),
        ("project/package.json".to_owned(), package_json),
        ("project/out/.keep".to_owned(), ""),
    ];
    entries.extend(
        files
            .iter()
            .map(|&(path, content)| (format!("project/{path}"), content)),
    );
    let entries: Vec<(&str, &str)> = entries
        .iter()
        .map(|(path, content)| (path.as_str(), *content))
        .collect();
    let scratch = Scratch::new(name, &entries);
    for &(path, _) in files {
        if path.starts_with("node_modules/.bin/") {
            scratch.make_executable(&format!("project/{path}"));
        }
    }
    let victim = scratch.0.join("victim.txt");
    std::fs::create_dir_all(scratch.0.join("project/src")).unwrap();
    std::fs::write(
        scratch.0.join("project/src/probe.gen.ts"),
        genfile.replace("VICTIM", &victim.display().to_string()),
    )
    .unwrap();
    let project = scratch.0.join("project");
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(
            &checkout_node_modules().join(package),
            &project.join("node_modules").join(package),
        );
    }
    let mut args = vec!["gen"];
    args.extend_from_slice(flags);
    let mut command = fgro_command(&args);
    for name in CLEARED {
        command.env_remove(name);
    }
    command
        .current_dir(&project)
        .env("TMPDIR", scratch.0.join("tmp"));
    let (code, stdout, stderr) = run(command);
    let output = format!("{stdout}{stderr}");
    assert_eq!(code, Some(0), "{output}");
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept\n");
    let probed = probed(&stdout, &stderr);
    (output, probed, scratch)
}

/// Asserts each probe in `expected` printed what it names.
fn assert_probed(probed: &BTreeMap<String, String>, expected: &[(&str, &str)], output: &str) {
    for &(name, what) in expected {
        assert_eq!(
            probed.get(name).map(String::as_str),
            Some(what),
            "{name}: {output}"
        );
    }
}

/// `--allow-write=` on a tool directory writes it plain, as
/// `--allow-run-write=` does: a genfile under `gro gen` makes no symlink
/// there, where it still makes one in a directory the flag names elsewhere.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_write_flag_on_a_tool_directory_writes_it_plain() {
    let (output, probed, scratch) = plain_flag_gen(
        "verb_box_flag_plain",
        r#"{"name": "p", "type": "module", "devDependencies": {"@sveltejs/kit": "*"}}"#,
        &[
            (".svelte-kit/generated/dev/.keep", ""),
            (".svelte-kit/types/route_meta_data.json", "{}"),
            ("node_modules/$app/tsconfig.json", "{}"),
            ("node_modules/.bin/svelte-kit", FAKE_TOOL),
            (
                "node_modules/@sveltejs/kit/package.json",
                r#"{"name": "@sveltejs/kit", "version": "1.0.0"}"#,
            ),
        ],
        PLAIN_GENFILE,
        &[
            "--allow-write=.svelte-kit/generated/dev",
            "--allow-write=out",
        ],
    );
    assert_probed(
        &probed,
        &[
            ("realm_link_dev", "permission_denied"),
            ("realm_link_out", "created"),
        ],
        &output,
    );
    assert!(
        !scratch
            .0
            .join("project/.svelte-kit/generated/dev/realm_l")
            .exists(),
        "{output}"
    );
}

/// The genfile of
/// [`a_write_flag_on_a_tool_directory_s_path_writes_it_plain_by_whole_names`]:
/// gro's own code makes a symlink in each directory `--allow-write=` names,
/// `VICTIM` the link's target, then moves an entry between two directories
/// of `.svelte-kit2` and from there into `.svelte-kit/generated/dev`,
/// printing a refused move's kind with `_by_kernel` when the kernel
/// refused it, its cause naming both ends first.
const PLAIN_BY_NAME_GENFILE: &str = "import {fs} from '@fuzdev/gro/fs.ts';
const say = (name, what) => console.error(`probe: ${name} ${what}`);
const failed = (error) => {
\tconst by_kernel = / -> .+: the kernel refused/.test(String(error?.cause?.message ?? error?.cause ?? ''));
\treturn `${error?.kind ?? error?.code ?? error}${by_kernel ? '_by_kernel' : ''}`;
};
const link = async (name, dir) => {
\ttry {
\t\tconst opened = await fs.open_dir(`${fs.project.path}/${dir}`);
\t\tsay(name, await opened.symlink('realm_l', 'VICTIM'));
\t} catch (error) {
\t\tsay(name, failed(error));
\t}
};
const move = async (name, from, to) => {
\ttry {
\t\tconst project = await fs.open_dir(fs.project.path);
\t\tawait project.rename(from, to);
\t\tsay(name, 'moved');
\t} catch (error) {
\t\tsay(name, failed(error));
\t}
};
export const gen = async () => {
\tawait link('link_dev', '.svelte-kit/generated/dev');
\tawait link('link_kit2', '.svelte-kit2');
\tawait move('move_kit2', '.svelte-kit2/a/m', '.svelte-kit2/b/m');
\tawait move('move_into_dev', '.svelte-kit2/a/n', '.svelte-kit/generated/dev/n');
\treturn '// probed\\n';
};
";

/// A tool directory's path is written plain by its name, made or not: in
/// a project that declares nothing, so the box makes no tool directory,
/// `--allow-write=` on `.svelte-kit/generated/dev` still writes it plain,
/// no symlink made there and no entry moved in, while `.svelte-kit2`,
/// which neither lies in nor holds `.svelte-kit` by whole names, keeps the
/// whole write: a symlink, and a move between two of its directories.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn a_write_flag_on_a_tool_directory_s_path_writes_it_plain_by_whole_names() {
    let (output, probed, scratch) = plain_flag_gen(
        "verb_box_flag_plain_by_name",
        r#"{"name": "p", "type": "module"}"#,
        &[
            (".svelte-kit/generated/dev/.keep", ""),
            (".svelte-kit2/a/m", "m\n"),
            (".svelte-kit2/a/n", "n\n"),
            (".svelte-kit2/b/.keep", ""),
        ],
        PLAIN_BY_NAME_GENFILE,
        &[
            "--allow-write=.svelte-kit/generated/dev",
            "--allow-write=.svelte-kit2",
        ],
    );
    assert_probed(
        &probed,
        &[
            ("link_dev", "permission_denied"),
            ("link_kit2", "created"),
            ("move_kit2", "moved"),
            ("move_into_dev", "io_error_by_kernel"),
        ],
        &output,
    );
    let project = scratch.0.join("project");
    assert!(
        !project.join(".svelte-kit/generated/dev/realm_l").exists(),
        "{output}"
    );
    assert!(
        !project.join(".svelte-kit/generated/dev/n").exists(),
        "{output}"
    );
    assert!(project.join(".svelte-kit2/b/m").exists(), "{output}");
    assert!(project.join(".svelte-kit2/a/n").exists(), "{output}");
}

/// `gro test` gives vitest its module cache in its own tool directory, by
/// absolute path, which vitest's box lets it make; a grant flag widening
/// vitest's box, `--allow-read=`, `--allow-run=` of a program the table
/// doesn't grant, or `--allow-run-write=vitest:`, turns the cache off
/// instead, so what a test left there never runs with the flag.
#[test]
#[cfg_attr(
    not(feature = "snapshot"),
    ignore = "a command of Gro's runs in its box only from a snapshot build"
)]
fn vitest_keeps_its_module_cache_only_where_its_box_is_the_table_s() {
    let package_json = r#"{"name": "p", "type": "module", "devDependencies": {"vitest": "*"}}"#;
    let scratch = Scratch::new(
        "verb_box_module_cache",
        &[
            ("tmp/.keep", ""),
            ("data/.keep", ""),
            ("project/package.json", package_json),
            ("project/src/probe.ts", "// probed\n"),
            ("project/out/.keep", ""),
            ("project/node_modules/.bin/vitest", FAKE_TOOL),
            (
                "project/node_modules/vitest/package.json",
                r#"{"name": "vitest", "version": "1.0.0"}"#,
            ),
        ],
    );
    scratch.make_executable("project/node_modules/.bin/vitest");
    let project = scratch.0.join("project");
    for package in ["@fuzdev/fuz_util", "@fuzdev/fuz_schema", "esm-env"] {
        copy_tree(
            &checkout_node_modules().join(package),
            &project.join("node_modules").join(package),
        );
    }
    let cache = project
        .canonicalize()
        .unwrap()
        .join("node_modules/.vite/vitest/boxed-module-cache");
    std::fs::create_dir(scratch.0.join("bin")).unwrap();
    scratch.copy_executable(Path::new("/bin/true"), "bin/probe_true");
    let path = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.join("bin")).chain(std::env::split_paths(&path)),
    )
    .unwrap();
    let run_test = |flags: &[&str]| {
        let mut command = fgro_command(&[&["test"], flags].concat());
        for name in CLEARED {
            command.env_remove(name);
        }
        command
            .current_dir(&project)
            .env("PATH", &path)
            .env("TMPDIR", scratch.0.join("tmp"));
        let (code, stdout, stderr) = run(command);
        let output = format!("{stdout}{stderr}");
        assert_eq!(code, Some(0), "{flags:?}: {output}");
        (output, probed(&stdout, &stderr))
    };
    let (output, probed) = run_test(&[]);
    assert_eq!(
        probed.get("vitest_module_cache"),
        Some(&format!("--fsModuleCachePath={}", cache.display())),
        "{output}"
    );
    assert_eq!(
        probed.get("vitest_module_cache_dir").map(String::as_str),
        Some("ok"),
        "{output}"
    );
    assert!(cache.is_dir(), "{output}");
    let read = format!("--allow-read={}", scratch.0.join("data").display());
    for flags in [
        &[read.as_str()][..],
        &["--allow-run=probe_true"],
        &["--allow-run-write=vitest:out"],
    ] {
        let (output, probed) = run_test(flags);
        assert_eq!(
            probed.get("vitest_module_cache").map(String::as_str),
            Some("--fsModuleCache=false"),
            "{flags:?}: {output}"
        );
    }
}
