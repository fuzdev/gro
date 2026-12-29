import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';
import { GitBranch, GitOrigin } from './git.ts';

/** @nodocs */
export const Args = s.object({
	branch: s.with_default(meta(GitBranch, { description: 'branch to publish from' }), 'main'),
	origin: s.with_default(meta(GitOrigin, { description: 'git origin to publish from' }), 'origin'),
	changelog: s.with_default(
		meta(s.string, { description: 'file name and path of the changelog' }),
		'CHANGELOG.md'
	),
	preserve_changelog: s.with_default(
		meta(s.boolean, {
			description:
				'opt out of linkifying and formatting the changelog from @changesets/changelog-git'
		}),
		false
	),
	optional: s.with_default(
		meta(s.boolean, { description: 'exit gracefully if there are no changesets' }),
		false
	),
	dry: s.with_default(
		meta(s.boolean, { description: 'build and prepare to publish without actually publishing' }),
		false
	),
	check: s.with_default(meta(s.boolean, { description: 'dual of no-check' }), true),
	'no-check': s.with_default(
		meta(s.boolean, { description: 'opt out of checking before publishing' }),
		false
	),
	build: s.with_default(meta(s.boolean, { description: 'dual of no-build' }), true),
	'no-build': s.with_default(meta(s.boolean, { description: 'opt out of building' }), false),
	pull: s.with_default(meta(s.boolean, { description: 'dual of no-pull' }), true),
	'no-pull': s.with_default(meta(s.boolean, { description: 'opt out of git pull' }), false),
	sync: s.with_default(meta(s.boolean, { description: 'dual of no-sync' }), true),
	'no-sync': s.with_default(
		meta(s.boolean, { description: 'opt out of gro sync, ignored unless install is off' }),
		false
	),
	install: s.with_default(meta(s.boolean, { description: 'dual of no-install' }), true),
	'no-install': s.with_default(
		meta(s.boolean, { description: 'opt out of installing packages before publishing' }),
		false
	),
	force_build: s.with_default(
		meta(s.boolean, { description: 'force a fresh build, ignoring the cache' }),
		false
	)
});
export type Args = s.Infer<typeof Args>;

/** @nodocs */
export const task: Task<Args> = {
	summary: 'bump version, publish to the configured registry, and git push',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/publish_task_run.ts')).run_publish_task(ctx)
};
