//! `spawn`'s grants: each granted program pinned as the run starts, an
//! exec root for `program_in`, a missing grant, and a narrowed `spawn`.

use serde_json::Value;

use crate::support::{
    Scratch, fgro_command, past_network_note, run_may_start_a_program, spawn, without_unboxed_note,
};

/// The entry of [`spawn_pins_each_granted_program_as_the_run_starts`]:
/// rewrites `bin/tool` as text, makes `bin/late` a program, then asks for
/// each, printing what each call made or threw.
const SPAWN_PINS: &str = "import { spawn } from '@fuzdev/gro/spawn.ts';
import { fs } from '@fuzdev/gro/fs.ts';
const bin = await fs.open_dir(`${fs.project.path}/bin`);
await bin.write('tool', 'not a program\\n');
await bin.write('late', '#!/bin/sh\\nexit 0\\n', { mode: 0o755 });
const how = (call) => {
	try {
		const made = call();
		return made === null ? null : made.name;
	} catch (error) {
		return `${error.message} (${error.cause.message})`;
	}
};
console.log(JSON.stringify([
	how(() => spawn.program('./bin/tool')),
	how(() => spawn.find('./bin/late')),
]));
";

/// A confined run pins each program it grants as it starts, before any
/// module evaluates, so what changes on disk after doesn't change what a
/// handle is made of: a program rewritten as text is still made, and one
/// made since is still missing, where an unconfined run, which finds a
/// program when it's asked for, as Node does, sees each change.
#[test]
fn spawn_pins_each_granted_program_as_the_run_starts() {
    let files = [
        (
            "package.json",
            "{\"name\": \"spawn_pins\", \"type\": \"module\"}\n",
        ),
        ("main.js", SPAWN_PINS),
        ("bin/tool", "#!/bin/sh\nexit 0\n"),
    ];
    let run = |flags: &[&str]| {
        let project = Scratch::new("spawn_pins", &files);
        project.make_executable("bin/tool");
        let mut args = vec!["run"];
        args.extend(flags);
        args.push("main.js");
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
        if run_may_start_a_program(flags) {
            assert_eq!(past_network_note(&stderr), "", "{flags:?}");
        } else {
            assert_eq!(stderr, "", "{flags:?}");
        }
        assert_eq!(output.status.code(), Some(0), "{flags:?}");
        let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
        (printed, project.path("bin/tool"))
    };
    let (printed, _) = run(&["--allow-run=./bin/tool,./bin/late", "--allow-write=bin"]);
    assert_eq!(printed, serde_json::json!(["./bin/tool", null]));
    let (printed, tool) = run(&["-A"]);
    assert_eq!(
        printed,
        serde_json::json!([
            format!(
                "not_executable: ./bin/tool (./bin/tool at {tool} starts with neither #! nor a \
                 native binary's magic)"
            ),
            "./bin/late"
        ])
    );
}

/// The entry of [`spawn_program_in_needs_an_exec_root`]: `program_in` and
/// `find_in` on the run's root and on a narrowed one, printing what each
/// threw.
const SPAWN_PROGRAM_IN: &str = "import { spawn } from '@fuzdev/gro/spawn.ts';
import { fs } from '@fuzdev/gro/fs.ts';
const how = (call) => {
	try {
		call();
		return 'made';
	} catch (error) {
		return `${error.constructor.name}: ${error.message}`;
	}
};
console.log(JSON.stringify([
	how(() => spawn.program_in(fs.project, 'bin/tool')),
	how(() => spawn.find_in(fs.project, 'bin/tool')),
	how(() => spawn.program_in({ path: fs.project.path }, 'bin/tool')),
	how(() => spawn.narrow(['tool']).find_in(fs.project, 'bin/tool')),
]));
";

/// `program_in` and `find_in` check their directory, a handle `fs` made,
/// then refuse what no exec root holds: in a confined run that grants
/// none, `not_granted`, listed and failing the run, with the hint naming
/// the flag that grants one and no path; under `-A`, where every directory
/// is beneath one, the name resolves, here to nothing. A narrowed root
/// refuses it either way, as the Node module's does.
#[test]
fn spawn_program_in_needs_an_exec_root() {
    let project = Scratch::new(
        "spawn_program_in",
        &[
            (
                "package.json",
                "{\"name\": \"spawn_program_in\", \"type\": \"module\"}\n",
            ),
            ("main.js", SPAWN_PROGRAM_IN),
        ],
    );
    let run = |flags: &[&str]| {
        let mut args = vec!["run"];
        args.extend(flags);
        args.push("main.js");
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        let output = spawn(command, b"");
        let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
        let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
        let stderr = if run_may_start_a_program(flags) {
            past_network_note(&stderr)
        } else {
            stderr
        };
        (output.status.code(), stderr, printed)
    };
    let not_granted = "SpawnError: not_granted: bin/tool";
    let type_error = "TypeError: expected an fs directory handle from this copy of Gro";
    let (code, stderr, printed) = run(&["--allow-run=tool"]);
    assert_eq!(
        printed,
        serde_json::json!([not_granted, not_granted, type_error, not_granted])
    );
    assert_eq!(
        stderr,
        "error: spawn refused: not_granted: bin/tool\n\
         error: a refusal fails the run, whether or not the program caught it\n\
         hint: add --allow-run-in naming the directory to grant what spawn refused\n\
         hint: grant flags go right after the command word, before any path or other arg\n"
    );
    assert_eq!(code, Some(1));
    let (code, stderr, printed) = run(&["-A"]);
    assert_eq!(
        printed,
        serde_json::json!([
            "SpawnError: not_found: bin/tool",
            "made",
            type_error,
            not_granted
        ])
    );
    assert_eq!(
        stderr,
        "error: spawn refused: not_granted: bin/tool\n\
         error: a refusal fails the run, whether or not the program caught it\n"
    );
    assert_eq!(code, Some(1));
}

/// A run that imports the spawn host module without `--allow-run=` is
/// refused it, and one granting a program that runs nothing but imports it
/// pins nothing it can't find: a granted name that's missing is no error
/// until it's asked for, and then `find` returns `null`.
#[test]
fn spawn_needs_its_grant_and_a_missing_grant_is_no_error() {
    let project = Scratch::new(
        "spawn_grant",
        &[
            (
                "package.json",
                "{\"name\": \"spawn_grant\", \"type\": \"module\"}\n",
            ),
            (
                "main.js",
                "import { spawn } from '@fuzdev/gro/spawn.ts';\n\
                 console.log(JSON.stringify(spawn.find('gro_no_such_program')));\n",
            ),
        ],
    );
    let run = |flags: &[&str]| {
        let mut args = vec!["run"];
        args.extend(flags);
        args.push("main.js");
        let mut command = fgro_command(&args);
        command.env_clear().current_dir(&project.0);
        spawn(command, b"")
    };
    let refused = run(&[]);
    assert_eq!(refused.status.code(), Some(1));
    let stderr = String::from_utf8(refused.stderr).unwrap();
    assert!(
        stderr.contains("@fuzdev/gro/spawn.ts") && stderr.contains("spawn"),
        "{stderr}"
    );
    let found = run(&["--allow-run=gro_no_such_program"]);
    let stderr = String::from_utf8(without_unboxed_note(found.stderr)).unwrap();
    assert_eq!(past_network_note(&stderr), "");
    assert_eq!(found.status.code(), Some(0));
    assert_eq!(String::from_utf8(found.stdout).unwrap(), "null\n");
}

/// The entry of [`a_narrowed_spawn_keeps_the_run_s_pins_and_forwarding`]:
/// a root narrowed from the run's, asked for a granted program with a
/// variable `--allow-run-env=` doesn't forward, then with none, after the
/// program's file is replaced by text.
const SPAWN_NARROWED: &str = "import { spawn } from '@fuzdev/gro/spawn.ts';
import { fs } from '@fuzdev/gro/fs.ts';
const narrowed = spawn.narrow(['tool']);
const how = (call) => {
	try {
		return call().name;
	} catch (error) {
		return `${error.message} (${error.cause.message})`;
	}
};
const forwarded = how(() => narrowed.program('tool', { pass_env: ['GRO_SECRET'] }));
const bin = await fs.open_dir(`${fs.project.path}/bin`);
await bin.remove('tool');
await bin.write('tool', 'not a program\\n');
console.log(JSON.stringify([forwarded, how(() => narrowed.program('tool'))]));
";

/// A root narrowed in a confined run decides as the run's root does for
/// what it holds: a program's forwarding is still its grant's, refused and
/// hinted, since `--allow-run-env=` widens it, and a program is still the
/// one pinned as the run started, whatever its path holds since.
#[test]
fn a_narrowed_spawn_keeps_the_run_s_pins_and_forwarding() {
    let project = Scratch::new(
        "spawn_narrowed",
        &[
            (
                "package.json",
                "{\"name\": \"spawn_narrowed\", \"type\": \"module\"}\n",
            ),
            ("main.js", SPAWN_NARROWED),
            ("bin/tool", "#!/bin/sh\nexit 0\n"),
        ],
    );
    project.make_executable("bin/tool");
    let mut command = fgro_command(&["run", "--allow-run=tool", "--allow-write=bin", "main.js"]);
    command
        .env_clear()
        .env("GRO_SECRET", "s")
        .env("PATH", project.0.join("bin"))
        .current_dir(&project.0);
    let output = spawn(command, b"");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        printed,
        serde_json::json!([
            "not_granted: tool (tool isn't granted GRO_SECRET to be passed: --allow-run-env names \
             what a program may be passed)",
            "tool"
        ])
    );
    let stderr = String::from_utf8(without_unboxed_note(output.stderr)).unwrap();
    assert_eq!(
        past_network_note(&stderr),
        "error: spawn refused: not_granted: tool\n\
         error: a refusal fails the run, whether or not the program caught it\n\
         hint: add --allow-run-env=GRO_SECRET to grant what spawn refused\n\
         hint: grant flags go right after the command word, before any path or other arg\n"
    );
    assert_eq!(output.status.code(), Some(1));
}
