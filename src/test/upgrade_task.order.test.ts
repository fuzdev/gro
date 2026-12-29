import { describe, test, assert, vi } from 'vitest';

import { run_upgrade, type UpgradeDeps } from '#lib/internal/upgrade_task_run.ts';
import { Args } from '#lib/upgrade.task.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { is_task_error } from '#lib/task_error.ts';
import type { FsDir } from '#lib/fs.ts';

import { create_mock_logger } from './test_helpers.ts';
import { create_mock_fs_dir, create_mock_project_fs_paths, mock_tree } from './fs_mocks.ts';

const PACKAGE_JSON = JSON.stringify({
	name: 'p',
	version: '0.0.0',
	dependencies: { a: '^1.0.0' },
	devDependencies: { b: '^2.0.0' }
});

// every effect `run_upgrade` has, recorded in order on `calls`
const create_upgrade = (
	package_json: string = PACKAGE_JSON
): {
	deps: UpgradeDeps;
	calls: Array<Array<unknown>>;
	project: ReturnType<typeof create_mock_fs_dir>;
} => {
	const calls: Array<Array<unknown>> = [];
	const project = create_mock_fs_dir('/project');
	mock_tree(project, { 'package.json': package_json });
	project.remove.mockImplementation(async (path: string) => {
		calls.push(['remove', path]);
	});
	const deps: UpgradeDeps = {
		fs_paths: create_mock_project_fs_paths(project),
		git_pull: vi.fn(async (origin) => {
			calls.push(['git_pull', origin]);
		}),
		install: vi.fn(async (options) => {
			calls.push(['install', options]);
		}),
		sync: vi.fn(async () => {
			calls.push(['sync']);
		}),
		log: create_mock_logger()
	};
	return { deps, calls, project };
};

const to_args = (args: Record<string, unknown>): Args => s.parse_or_throw(Args, args);

const upgrade = async (deps: UpgradeDeps, args: Record<string, unknown>): Promise<unknown> => {
	try {
		await run_upgrade(to_args(args), { forwarded_npm_argv: [] }, deps);
	} catch (error) {
		return error;
	}
	return null;
};

// every flag that pulls or deletes, so a refusal shows it comes before them all
const DESTRUCTIVE = { pull: true, delete_node_modules: true, delete_lockfile: true };

describe('run_upgrade', () => {
	test('refuses an `--only` naming an undeclared dep after pulling, before deleting', async () => {
		const { deps, calls } = create_upgrade();
		const error = await upgrade(deps, { ...DESTRUCTIVE, only: ['a', 'c'] });
		assert(is_task_error(error));
		assert.strictEqual(error.message, 'Some deps to upgrade were not found: c');
		assert.deepEqual(calls, [['git_pull', 'origin']]);
	});

	test('the refusal of an `--only` prints each name with its controls escaped', async () => {
		const { deps } = create_upgrade();
		const error = await upgrade(deps, { ...DESTRUCTIVE, only: ['a', 'c\u001b', 'd'] });
		assert(is_task_error(error));
		assert.strictEqual(error.message, 'Some deps to upgrade were not found: c\\u{1b}, d');
	});

	test('refuses an `--only` naming an undeclared dep before anything, with no pull or a dry run', async () => {
		for (const args of [
			{ ...DESTRUCTIVE, pull: false },
			{ ...DESTRUCTIVE, dry: true }
		]) {
			const { deps, calls } = create_upgrade();
			const error = await upgrade(deps, { ...args, only: ['a', 'c'] });
			assert(is_task_error(error));
			assert.strictEqual(error.message, 'Some deps to upgrade were not found: c');
			assert.deepEqual(calls, []);
		}
	});

	test('upgrades an `--only` dep the pull added', async () => {
		const { deps, calls, project } = create_upgrade(
			JSON.stringify({ name: 'p', version: '0.0.0', dependencies: { a: '^1.0.0' } })
		);
		vi.mocked(deps.git_pull).mockImplementation(async (origin) => {
			calls.push(['git_pull', origin]);
			mock_tree(project, { 'package.json': PACKAGE_JSON });
			project.remove.mockImplementation(async (path: string) => {
				calls.push(['remove', path]);
			});
		});
		assert.strictEqual(await upgrade(deps, { ...DESTRUCTIVE, only: 'b' }), null);
		assert.deepEqual(calls, [
			['git_pull', 'origin'],
			['remove', 'node_modules'],
			['remove', 'package-lock.json'],
			['install', { install_args: ['b@latest'], heal_cache: true }],
			['install', {}],
			['sync']
		]);
	});

	test('refuses an `--only` naming a dep the pull removed, before deleting', async () => {
		const { deps, calls, project } = create_upgrade();
		vi.mocked(deps.git_pull).mockImplementation(async (origin) => {
			calls.push(['git_pull', origin]);
			mock_tree(project, { 'package.json': JSON.stringify({ name: 'p', version: '0.0.0' }) });
			project.remove.mockImplementation(async (path: string) => {
				calls.push(['remove', path]);
			});
		});
		const error = await upgrade(deps, { ...DESTRUCTIVE, only: 'a' });
		assert(is_task_error(error));
		assert.strictEqual(error.message, 'Some deps to upgrade were not found: a');
		assert.deepEqual(calls, [['git_pull', 'origin']]);
	});

	test('refuses rest args with `--only` before anything', async () => {
		const { deps, calls } = create_upgrade();
		const error = await upgrade(deps, { ...DESTRUCTIVE, _: ['a'], only: 'b' });
		assert(is_task_error(error));
		assert.strictEqual(error.message, 'Cannot call `gro upgrade` with both rest args and --only.');
		assert.deepEqual(calls, []);
	});

	test('refuses a path to delete outside the project before pulling or deleting', async () => {
		for (const flag of ['node_modules_path', 'lockfile_path']) {
			const { deps, calls } = create_upgrade();
			const outside = create_mock_fs_dir('/elsewhere') as unknown as FsDir;
			const fs_paths = deps.fs_paths;
			deps.fs_paths = {
				...fs_paths,
				open_path: async (path: string) =>
					path === '/elsewhere' ? { dir: outside, path: '' } : fs_paths.open_path(path)
			};
			const error = await upgrade(deps, { ...DESTRUCTIVE, [flag]: '/elsewhere/x' });
			assert(is_task_error(error), flag);
			assert.include(
				error.message,
				`\`--${flag} /elsewhere/x\` is the project or resolves outside it`
			);
			assert.deepEqual(calls, [], flag);
		}
	});

	test('upgrades a dep named twice by `--only` once', async () => {
		const { deps, calls } = create_upgrade();
		assert.strictEqual(await upgrade(deps, { pull: false, only: ['a', 'a'] }), null);
		assert.deepEqual(calls, [
			['install', { install_args: ['a@latest'], heal_cache: true }],
			['sync']
		]);
	});

	test('pulls, deletes, installs twice, then syncs, in that order', async () => {
		const { deps, calls } = create_upgrade();
		assert.strictEqual(await upgrade(deps, { ...DESTRUCTIVE, _: ['b'] }), null);
		assert.deepEqual(calls, [
			['git_pull', 'origin'],
			['remove', 'node_modules'],
			['remove', 'package-lock.json'],
			['install', { install_args: ['a@latest'], heal_cache: true }],
			['install', {}],
			['sync']
		]);
	});

	test('a dry run pulls, deletes, and syncs nothing', async () => {
		const { deps, calls } = create_upgrade();
		assert.strictEqual(await upgrade(deps, { ...DESTRUCTIVE, dry: true }), null);
		assert.deepEqual(calls, [
			['install', { install_args: ['a@latest', 'b@latest', '--dry-run'], heal_cache: false }]
		]);
	});
});
