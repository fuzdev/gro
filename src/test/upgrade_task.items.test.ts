import { test, assert, vi } from 'vitest';
import * as s from '@fuzdev/fuz_schema/schema.ts';

import { run_upgrade, type UpgradeDeps } from '#lib/internal/upgrade_task_run.ts';
import { Args } from '#lib/upgrade.task.ts';

import { create_mock_logger } from './test_helpers.ts';
import { create_mock_fs_dir, create_mock_project_fs_paths, mock_tree } from './fs_mocks.ts';

// the args of the one install a run with neither deletion makes
const to_install_args = async (
	dependencies: Record<string, string>
): Promise<ReadonlyArray<string> | undefined> => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, {
		'package.json': JSON.stringify({ name: 'p', version: '0.0.0', dependencies })
	});
	const install: UpgradeDeps['install'] = vi.fn(async () => undefined);
	await run_upgrade(
		s.parse_or_throw(Args, { pull: false }),
		{ forwarded_npm_argv: [] },
		{
			fs_paths: create_mock_project_fs_paths(project),
			git_pull: vi.fn(async () => undefined),
			install,
			sync: vi.fn(async () => undefined),
			log: create_mock_logger()
		}
	);
	assert.strictEqual(vi.mocked(install).mock.calls.length, 1);
	return vi.mocked(install).mock.calls[0]![0].install_args;
};

test('installs a dep no registry resolves as declared, never a tag or `latest`', async () => {
	const declared = {
		a: 'file:../fuz-util',
		b: 'link:../b-lib',
		c: 'workspace:*',
		d: 'git+ssh://git@github.com/user/d-repo.git',
		e: 'github:user/e-repo',
		f: 'user/f-repo',
		g: 'npm:other@^1.0.0',
		h: '../h-dir'
	};
	assert.deepEqual(
		await to_install_args(declared),
		Object.entries(declared).map(([name, version]) => name + '@' + version)
	);
});

test("installs a registry dep at `latest` or its prerelease's tag", async () => {
	assert.deepEqual(await to_install_args({ a: '^1.0.0', b: '^2.0.0-next.3', c: '*' }), [
		'a@latest',
		'b@next',
		'c@latest'
	]);
});

test('installs a dep declared by a tag as declared, whatever the tag holds', async () => {
	const tags = ['next', 'canary-dev', 'release-1.x', 'v17-lts', 'latest-v18'];
	const declared = Object.fromEntries(tags.map((tag, i) => ['dep' + i, tag]));
	assert.deepEqual(
		await to_install_args(declared),
		tags.map((tag, i) => 'dep' + i + '@' + tag)
	);
});

test('installs a dep declared by a range at `latest`, not read as a tag', async () => {
	const ranges = ['x', 'X', 'x.x', 'v1', 'v1.x', '1.2.3 - 2.3.4', '1.0.0-0', '1.0.0+build-x'];
	const declared = Object.fromEntries(ranges.map((range, i) => ['dep' + i, range]));
	assert.deepEqual(
		await to_install_args(declared),
		ranges.map((_, i) => 'dep' + i + '@latest')
	);
});

test("reads the tag from the words of a prerelease, not its numbers or a range's operators", async () => {
	assert.deepEqual(
		await to_install_args({
			a: '>=1.2.3-rc1',
			b: '1.0.0-beta+build.5',
			c: '19.0.0-rc-66855b96-20241106',
			d: '1.0.0-rc-abcdef12-20241106',
			e: '^1.0.0-rc||^2',
			f: '1.0.0-pre-release.2',
			g: '1.0.0-next14.2'
		}),
		['a@rc', 'b@beta', 'c@rc', 'd@rc', 'e@rc', 'f@pre-release', 'g@next14']
	);
});
