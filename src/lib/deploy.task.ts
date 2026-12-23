import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import type { Task } from './task.ts';
import { GitOrigin, GitBranch } from './git.ts';
import { GRO_DIRNAME, SVELTEKIT_BUILD_DIRNAME } from './constants.ts';

// docs at ../docs/deploy.md

// terminal command for testing:
// npm run bootstrap && rm -rf .gro && clear && ./dist/gro.js deploy --source no-git-workspace --no-build --dry

const DEPLOY_DIR = GRO_DIRNAME + '/deploy';
/**
 * The branch `gro deploy` builds from by default, and one it never destroys without `--dangerous`.
 */
export const DEPLOY_SOURCE_BRANCH = 'main';

/**
 * The branch `gro deploy` pushes the build to by default; another takes `--force`.
 */
export const DEPLOY_TARGET_BRANCH = 'deploy';

/** @nodocs */
export const Args = s.object({
	source: s.with_default(
		meta(GitBranch, { description: 'git source branch to build and deploy from' }),
		DEPLOY_SOURCE_BRANCH
	),
	target: s.with_default(
		meta(GitBranch, { description: 'git target branch to deploy to' }),
		DEPLOY_TARGET_BRANCH
	),
	origin: s.with_default(meta(GitOrigin, { description: 'git origin to deploy to' }), 'origin'),
	deploy_dir: s.with_default(
		meta(s.string, { description: 'the deploy output directory' }),
		DEPLOY_DIR
	),
	build_dir: s.with_default(
		meta(s.string, { description: 'the SvelteKit build directory' }),
		SVELTEKIT_BUILD_DIRNAME
	),
	dry: s.with_default(
		meta(s.boolean, {
			description: 'build and prepare to deploy without actually deploying'
		}),
		false
	),
	force: s.with_default(
		meta(s.boolean, {
			description: `caution!! allows a target branch other than \`${DEPLOY_TARGET_BRANCH}\`, which the deploy overwrites`
		}),
		false
	),
	dangerous: s.with_default(
		meta(s.boolean, {
			description: 'caution!! enables destruction of branches like main and master'
		}),
		false
	),
	reset: s.with_default(
		meta(s.boolean, {
			description: 'if true, resets the target branch back to the first commit before deploying'
		}),
		false
	),
	build: s.with_default(meta(s.boolean, { description: 'dual of no-build' }), true),
	'no-build': s.with_default(meta(s.boolean, { description: 'opt out of building' }), false),
	sync: s.with_default(meta(s.boolean, { description: 'dual of no-sync' }), true),
	'no-sync': s.with_default(
		meta(s.boolean, { description: 'opt out of gro sync in build' }),
		false
	),
	gen: s.with_default(meta(s.boolean, { description: 'dual of no-gen' }), true),
	'no-gen': s.with_default(meta(s.boolean, { description: 'opt out of gro gen in build' }), false),
	install: s.with_default(meta(s.boolean, { description: 'dual of no-install' }), true),
	'no-install': s.with_default(
		meta(s.boolean, { description: 'opt out of installing packages before building' }),
		false
	),
	force_build: s.with_default(
		meta(s.boolean, { description: 'force a fresh build, ignoring the cache' }),
		false
	),
	pull: s.with_default(meta(s.boolean, { description: 'dual of no-pull' }), true),
	'no-pull': s.with_default(meta(s.boolean, { description: 'opt out of git pull' }), false)
});
export type Args = s.Infer<typeof Args>;

/**
 * The local git config key `clone_deploy_dir` sets to `true` in each deploy clone it makes,
 * so an ordinary checkout of the project, with the same `origin`, is never taken for one.
 * @nodocs
 */
export const DEPLOY_CLONE_CONFIG_KEY = 'gro.deploy-clone';

/** @nodocs */
export const task: Task<Args> = {
	summary: 'deploy to a branch',
	Args,
	// its body loads only when it runs, so reading its summary and `Args` runs none of it
	run: async (ctx): Promise<void> =>
		(await import('./internal/deploy_task_run.ts')).run_deploy_task(ctx)
};
