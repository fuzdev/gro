/**
 * The Node CLI's `gro run <file>`, which becomes its script rather than running it as a task.
 *
 * Node-only. The CLI's entry, `invoke.ts`, calls it first.
 *
 * @module
 */

import { existsSync, writeSync } from 'node:fs';

import { spawn_with_loader_args } from '../gro_helpers.ts';
import { to_grant_flags_unenforced_message } from '../gro_main.ts';
import { to_run_script } from '../task_args.ts';
import { exec_node } from './node_exec.ts';
import { resolve_gro_module_path } from './node_gro_module_path.ts';

/**
 * Replaces this process with the script when `cli_args` run one that exists, so it never returns.
 * Returns for any other command, and for a `gro run` that asks for help or is refused,
 * which the `run` task answers.
 * @param cli_args - the args after the CLI's own path
 * @param node_env - the host's `NODE_ENV`, read by the root
 */
export const exec_run_script = (
	cli_args: ReadonlyArray<string>,
	node_env: string | undefined
): void => {
	const script = to_run_script(cli_args);
	if (script === null || !existsSync(script.path)) return;
	const { path, argv, grant_flags } = script;
	if (grant_flags.length) {
		try {
			// by descriptor, as a write still queued on the stream is lost to the exec
			writeSync(2, to_grant_flags_unenforced_message(grant_flags) + '\n');
		} catch {
			// no reader, so there's no one to warn
		}
	}
	exec_node(spawn_with_loader_args(resolve_gro_module_path('loader.js'), path, argv, node_env));
};
