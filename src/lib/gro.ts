#!/usr/bin/env -S node --experimental-import-meta-resolve

// @sync Node options to `gro_helpers.ts`

import { spawn_with_loader } from './gro_helpers.ts';
import { resolve_gro_module_path } from './internal/node_gro_module_path.ts';
import { run_until_child_ends } from './internal/run_until_child_ends.ts';
import { args } from './args.ts';
import { env } from './env.ts';
import { set_exit_code } from './exit.ts';
import { stderr } from './stderr.ts';
import { spawn } from './spawn.ts';
import { is_spawn_error } from './spawn_error.ts';
import { format_error_detail } from './error_detail.ts';
import { is_task_error } from './task_error.ts';

/*

This file is a loader for the Gro CLI.
Its only purpose is to import the `invoke.js` script in the correct directory.
By using `resolve_gro_module_path` it lets the global Gro CLI defer
to a local installation of Gro if one is available,
and it also provides special handling for the case
where we're running Gro inside Gro's own repo for development.

*/

try {
	const invoke_path = resolve_gro_module_path('invoke.js');
	const loader_path = resolve_gro_module_path('loader.js');
	// the CLI forwards the whole environment to the process that runs the task
	const node = spawn.program('node', { pass_env: 'all' });
	// `gro run` ends with its script, a `SIGTERM` included, and so must the process over it
	// @sync the test in `internal/run_task_run.ts`
	const is_run = args[0] === 'run';
	const spawned = await spawn_with_loader(
		is_run ? { run: (node_args) => run_until_child_ends(node, node_args) } : node,
		loader_path,
		invoke_path,
		args,
		env.get('NODE_ENV')
	);
	if (spawned.kind !== 'exited' || spawned.code !== 0) {
		// a signal exits like a shell, `128` plus its number
		set_exit_code(
			spawned.kind === 'exited'
				? spawned.code
				: spawned.kind === 'signaled'
					? 128 + spawned.signal_number
					: 1
		);
	}
} catch (error) {
	// no stack, as each is a known failure before any task
	if (is_task_error(error)) {
		await stderr.write(`${error.message}\n`);
	} else if (is_spawn_error(error)) {
		const hint = is_spawn_error(error, 'not_found')
			? ' (Gro needs `node` on an absolute PATH entry)'
			: '';
		await stderr.write(`${format_error_detail(error)}${hint}\n`);
	} else {
		throw error;
	}
	set_exit_code(1);
}
