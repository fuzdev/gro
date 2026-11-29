import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import { NODE_MODULES_DIRNAME } from './constants.ts';
import { GitOrigin } from './git.ts';
import type { Task } from './task.ts';

/** @nodocs */
export const Args = s.object({
	_: s.with_default_fn(
		meta(s.array(s.string), { description: 'names of deps to exclude from the upgrade' }),
		() => []
	),
	// the default is outside the pipe, already an array, so it skips the transform
	only: s.with_default_fn(
		s.pipe(
			meta(s.union([s.string, s.array(s.string)]), {
				description: 'names of deps to include in the upgrade'
			}),
			s.transform((v: string | Array<string>) => (Array.isArray(v) ? v : [v]))
		),
		() => []
	),
	origin: s.with_default(
		meta(GitOrigin, { description: 'git origin to pull from before upgrading' }),
		'origin'
	),
	force: s.with_default(
		meta(s.boolean, { description: 'if true, passes --force to the package manager install' }),
		false
	),
	pull: s.with_default(meta(s.boolean, { description: 'dual of no-pull' }), true),
	'no-pull': s.with_default(meta(s.boolean, { description: 'opt out of git pull' }), false),
	delete_node_modules: s.with_default(
		meta(s.boolean, { description: 'if true, deletes node_modules before upgrading' }),
		false
	),
	// TODO maybe configured globally instead
	node_modules_path: s.with_default(
		meta(s.string, { description: 'path to modules directory to delete' }),
		NODE_MODULES_DIRNAME
	),
	delete_lockfile: s.with_default(
		meta(s.boolean, { description: 'if true, deletes the lockfile before upgrading' }),
		false
	),
	lockfile_path: s.with_default(
		meta(s.string, { description: 'path to the lockfile to delete' }),
		'package-lock.json'
	),
	dry: s.with_default(
		meta(s.boolean, { description: 'if true, print out the planned upgrades' }),
		false
	)
});
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: 'upgrade deps',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/upgrade_task_run.ts')).run_upgrade_task(ctx)
};
