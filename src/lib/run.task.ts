import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';

/**
 * Runs a JS or TypeScript file with Gro's loader, so it can import SvelteKit shims like `$app/env`
 * and `$app/paths`.
 *
 * On the command line everything after the path is the script's, verbatim, `--` and `--help`
 * included. A `--` before the path ends Gro's flags, so `gro run -- -a.ts` runs `-a.ts`.
 * On Node, that command becomes the script (`internal/node_run_script.ts`),
 * so it ends as the script does and the script gets each signal once.
 *
 * The task itself runs the script as a child process, for another task that invokes it.
 * `invoke_task('run', {_: [path, ...positionals], ...named})` passes the named args after the
 * positionals, and a script that exits with a failure throws a `TaskError` with its `exit_code`.
 *
 * @module
 */

const ArgItem = s.union([s.string, s.number, s.boolean]);
const ArgValue = s.union([s.string, s.number, s.boolean, s.array(ArgItem)]);

/** @nodocs */
export const Args = s.object_with_rest(
	{
		_: s.with_default_fn(meta(s.array(s.string), { description: 'the file path to run' }), () => [])
	},
	ArgValue
);
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: "execute a JS or TypeScript file with Gro's loader",
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx) => (await import('./internal/run_task_run.ts')).run_run_task(ctx)
};
