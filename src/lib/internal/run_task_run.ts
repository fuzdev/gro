import { args_serialize } from '@fuzdev/fuz_util/args.ts';

import type { TaskContext } from '../task.ts';
import type { Args } from '../run.task.ts';
import { spawn_with_loader } from '../gro_helpers.ts';
import { resolve_gro_module_path } from './node_gro_module_path.ts';
import { args as cli_args } from '../args.ts';
import { env } from '../env.ts';
import { RUN_TASK_NAME } from '../task_args.ts';
import { TaskError } from '../task_error.ts';
import { fs } from '../fs.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { spawn, type SpawnResult } from '../spawn.ts';
import { is_spawn_error } from '../spawn_error.ts';
import { spawn_result_is_ok, to_spawn_result_exit_code, to_spawn_result_message } from '../cli.ts';
import { format_error_detail } from '../error_detail.ts';
import { escape_controls } from '../escape_controls.ts';
import { run_until_child_ends } from './run_until_child_ends.ts';
import { shell_quote } from './shell_quote.ts';

/**
 * Runs `gro run`, the body `run.task.ts` imports when the task runs.
 */
export const run_run_task = async ({ task_args }: TaskContext<Args>): Promise<void> => {
	const { _, ...named_args } = task_args;
	const [path, ...positional_argv] = _;

	// a usage error, exit 2, as on gro
	if (!path) {
		throw new TaskError('a file to run is required: gro run <file> [<args...>]', { exit_code: 2 });
	}

	const file = await create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') }).open_path(path);
	if (!(await file.dir.exists(file.path))) {
		throw new TaskError('Cannot find file to run at path: ' + escape_controls(path));
	}

	// the CLI's verbatim script args are all positionals, and a programmatic call's named args follow
	const full_argv = [...positional_argv, ...args_serialize(named_args)];

	const loader_path = resolve_gro_module_path('loader.js');

	let spawned: SpawnResult;
	try {
		// the script is the user's, so it gets the whole environment
		const node = spawn.program('node', { pass_env: 'all' });
		// a path starting with `-`, like `-a.js` after `gro run --`, is a file, never Node's option
		const invoke_path = path.startsWith('-') ? './' + path : path;
		spawned = await spawn_with_loader(
			// only as the command itself: a task that invokes `run` still dies by a `SIGTERM`
			// rather than going on once the script has ended
			// @sync the test in `../gro.ts`
			cli_args[0] === RUN_TASK_NAME
				? { run: (node_args) => run_until_child_ends(node, node_args) }
				: node,
			loader_path,
			invoke_path,
			full_argv,
			env.get('NODE_ENV')
		);
	} catch (error) {
		if (is_spawn_error(error)) throw new TaskError(format_error_detail(error), { cause: error });
		throw error;
	}
	if (!spawn_result_is_ok(spawned)) {
		throw new TaskError(
			`\`gro run ${shell_quote(path)}\` failed: ${to_spawn_result_message(spawned)}`,
			{ exit_code: to_spawn_result_exit_code(spawned) }
		);
	}
};
