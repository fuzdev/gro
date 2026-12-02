import { args_serialize } from '@fuzdev/fuz_util/args.ts';
import { styleText as st } from 'node:util';

import type { TaskContext } from '../task.ts';
import type { Args } from '../run.task.ts';
import { spawn_with_loader } from '../gro_helpers.ts';
import { resolve_gro_module_path } from './node_gro_module_path.ts';
import { env } from '../env.ts';
import { TaskError } from '../task_error.ts';
import { fs } from '../fs.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { spawn, type SpawnResult } from '../spawn.ts';
import { is_spawn_error } from '../spawn_error.ts';
import { spawn_result_is_ok, to_spawn_result_message } from '../cli.ts';
import { format_error_detail } from '../error_detail.ts';
import { escape_controls } from '../escape_controls.ts';
import { shell_quote } from './shell_quote.ts';

/**
 * Runs `gro run`, the body `run.task.ts` imports when the task runs.
 */
export const run_run_task = async ({ task_args, log }: TaskContext<Args>): Promise<void> => {
	const { _, ...named_args } = task_args;
	const [path, ...positional_argv] = _;

	if (!path) {
		log.info(st('green', '\n\nUsage: ') + st('cyan', 'gro run path/to/file.ts [...args]\n'));
		return;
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
			node,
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
		// the CLI exits with the script's own code, like `node`,
		// or for a signal `128` plus its number, like a shell (`143` for `SIGTERM`)
		throw new TaskError(
			`\`gro run ${shell_quote(path)}\` failed: ${to_spawn_result_message(spawned)}`,
			{
				exit_code:
					spawned.kind === 'exited'
						? spawned.code
						: spawned.kind === 'signaled'
							? 128 + spawned.signal_number
							: undefined
			}
		);
	}
};
