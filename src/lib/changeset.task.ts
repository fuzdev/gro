import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';
import { GitOrigin } from './git.ts';
import { CHANGESET_DIR, ChangesetAccess } from './changeset_helpers.ts';

/** @nodocs */
export const Args = s.object({
	/**
	 * The optional `message`, a single rest arg, so a message with spaces is quoted.
	 */
	_: s.with_default_fn(
		s.pipe(
			meta(s.array(s.string), { description: 'the message for the changeset and commit' }),
			s.max_length(1)
		),
		() => []
	),
	minor: s.with_default(meta(s.boolean, { description: 'bump the minor version' }), false),
	major: s.with_default(meta(s.boolean, { description: 'bump the major version' }), false),
	dir: s.with_default(meta(s.string, { description: 'changeset dir' }), CHANGESET_DIR),
	access: s.optional(
		meta(ChangesetAccess, {
			description:
				"changeset 'access' config value when initing, the default depends on package.json#private"
		})
	),
	changelog: s.with_default(
		meta(s.string, {
			description:
				'changelog dep package name, used as changeset\'s "changelog" config when initing'
		}),
		'@changesets/changelog-git'
	),
	dep: s.with_default(meta(s.boolean, { description: 'dual of no-dep' }), true),
	'no-dep': s.with_default(
		meta(s.boolean, { description: 'opt out of installing the changelog package when initing' }),
		false
	),
	origin: s.with_default(meta(GitOrigin, { description: 'git origin to push to' }), 'origin')
});
export type Args = s.Infer<typeof Args>;

/**
 * Calls the `changeset` CLI with some simple automations.
 * This API is designed for convenient manual usage, not clarity or normality.
 *
 * Usage:
 * - gro changeset "some commit message"
 * - gro changeset "some commit message" --minor
 *
 * @nodocs
 */
export const task: Task<Args> = {
	summary: 'call changeset with gro patterns',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/changeset_task_run.ts')).run_changeset_task(ctx)
};
