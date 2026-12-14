import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';

/**
 * Runs a TypeScript file with Gro's loader, forwarding all args to the script.
 * Useful for scripts that need SvelteKit shims (`$app/env`, `$app/paths`, etc).
 * From the CLI, `gro run <path> ...rest` passes everything after the path verbatim,
 * unparsed and including any `--`, like `node`, so `gro run x.ts --help` is the script's `--help`;
 * the CLI puts it all in the positionals; a `--` before the path ends Gro's flags,
 * so `gro run -- -a.ts` runs `-a.ts`.
 * Also like `node`, `gro run` prints no timings and exits with the script's exit code,
 * or for a script killed by a signal, `128` plus the signal's number, like a shell.
 * On Node, a `SIGTERM` of the `gro run` command is passed to the script and waited out
 * (`internal/run_until_child_ends.ts`), though a task that invokes `run` dies by one.
 * `invoke_task('run', {_: [path, ...positionals], ...named})` has no raw text,
 * so it serializes the named args after the positionals.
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
	summary: 'execute a file with the loader, like `node` but works for TypeScript',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx) => (await import('./internal/run_task_run.ts')).run_run_task(ctx)
};
