import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import { GitOrigin } from './git.ts';
import type { Task } from './task.ts';

/** @nodocs */
export const Args = s.object({
	_: s.with_default_fn(
		s.pipe(
			meta(s.array(s.string), {
				description: 'the git commit message, the same as git commit -m or --message'
			}),
			s.min_length(1),
			s.max_length(1)
		),
		() => []
	),
	origin: s.with_default(meta(GitOrigin, { description: 'git origin to commit to' }), 'origin')
});
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: 'commit every tracked change and push the current branch, setting its upstream',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/commit_task_run.ts')).run_commit_task(ctx)
};
