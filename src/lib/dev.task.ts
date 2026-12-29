import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';

/** @nodocs */
export const Args = s.object({
	watch: s.with_default(meta(s.boolean, { description: 'dual of no-watch' }), true),
	'no-watch': s.with_default(
		meta(s.boolean, {
			description: 'opt out of running a long-lived process to watch files and rebuild on changes'
		}),
		false
	),
	sync: s.with_default(meta(s.boolean, { description: 'dual of no-sync' }), true),
	'no-sync': s.with_default(
		meta(s.boolean, { description: 'opt out of gro sync, ignored unless install is off' }),
		false
	),
	install: s.with_default(meta(s.boolean, { description: 'opt into installing packages' }), false)
});
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: 'start SvelteKit and other dev plugins',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx) => (await import('./internal/dev_task_run.ts')).run_dev_task(ctx)
};
