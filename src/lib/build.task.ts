import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';

/** @nodocs */
export const Args = s.object({
	sync: s.with_default(meta(s.boolean, { description: 'dual of no-sync' }), true),
	'no-sync': s.with_default(
		meta(s.boolean, { description: 'opt out of gro sync, ignored unless install is off' }),
		false
	),
	gen: s.with_default(meta(s.boolean, { description: 'dual of no-gen' }), true),
	'no-gen': s.with_default(meta(s.boolean, { description: 'opt out of gro gen' }), false),
	install: s.with_default(meta(s.boolean, { description: 'dual of no-install' }), true),
	// convenience, same as `gro build -- gro sync --no-install` but the latter takes precedence
	'no-install': s.with_default(
		meta(s.boolean, { description: 'opt out of installing packages before building' }),
		false
	),
	force_build: s.with_default(
		meta(s.boolean, { description: 'force a fresh build, ignoring the cache' }),
		false
	),
	allow_dirty: s.with_default(
		meta(s.boolean, {
			description: 'warn instead of failing when the build dirties the workspace'
		}),
		false
	)
});
export type Args = s.Infer<typeof Args>;

/** How many characters of a commit hash the logs show. */
export const GIT_SHORT_HASH_LENGTH = 7;

/** @nodocs */
export const task: Task<Args> = {
	summary: 'build the project',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/build_task_run.ts')).run_build_task(ctx)
};
