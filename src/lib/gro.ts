#!/usr/bin/env -S node --experimental-import-meta-resolve

// @sync Node options to `gro_helpers.ts`

import { spawn_with_loader_args } from './gro_helpers.ts';
import { exec_node } from './internal/node_exec.ts';
import { resolve_gro_module_path } from './internal/node_gro_module_path.ts';
import { args } from './args.ts';
import { env } from './env.ts';
import { set_exit_code } from './exit.ts';
import { stderr } from './stderr.ts';
import { is_task_error } from './task_error.ts';

/*

This file is a loader for the Gro CLI.
Its only purpose is to become the `invoke.js` script in the correct directory.
By using `resolve_gro_module_path` it lets the global Gro CLI defer
to a local installation of Gro if one is available,
and it also provides special handling for the case
where we're running Gro inside Gro's own repo for development.

*/

try {
	const invoke_path = resolve_gro_module_path('invoke.js');
	const loader_path = resolve_gro_module_path('loader.js');
	exec_node(spawn_with_loader_args(loader_path, invoke_path, args, env.get('NODE_ENV')));
} catch (error) {
	if (!is_task_error(error)) throw error;
	// no stack, as it's a known failure before any task
	await stderr.write(`${error.message}\n`);
	set_exit_code(1);
}
