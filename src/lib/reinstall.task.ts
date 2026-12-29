import * as s from '@fuzdev/fuz_schema/schema.ts';

import type { Task } from './task.ts';
import { LOCKFILE_FILENAME } from './constants.ts';

/** @nodocs */
export const Args = s.object({});
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: `refreshes ${LOCKFILE_FILENAME} with the latest deps its ranges allow`,
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/reinstall_task_run.ts')).run_reinstall_task(ctx)
};
