import { describe, test, expect, vi, beforeEach, afterEach } from 'vitest';
import { create_deferred } from '@fuzdev/fuz_util/async.ts';

import { task as build_task } from '#lib/build.task.ts';
import { fs } from '#lib/fs.ts';

import { create_mock_build_task_context, create_mock_plugins } from './build_task_test_helpers.ts';
import { MOCK_BUILD_CACHE_DEPENDENCIES } from './build_cache_dependencies_mocks.ts';
import { MOCK_BUILD_CACHE_CONFIG_HASH } from './test_helpers.ts';
import { git_ops } from './git_mocks.ts';

// Mock dependencies
vi.mock('#lib/build_cache_dependencies.ts', async () =>
	(
		await import('./build_cache_dependencies_mocks.ts')
	).create_mock_build_cache_dependencies_module()
);

vi.mock('#lib/spawn.ts', async () =>
	(await import('./git_mocks.ts')).create_mock_git_spawn_module()
);

vi.mock('#lib/clean_fs.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/clean_fs.ts')>()),
	clean_fs: vi.fn()
}));

vi.mock('#lib/plugin.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/plugin.ts')>()),
	Plugins: {
		create: vi.fn()
	}
}));

vi.mock('#lib/build_cache.ts', async (import_original) => {
	const original = await import_original<typeof import('#lib/build_cache.ts')>();
	return {
		...original,
		is_build_cache_valid: vi.fn(),
		create_build_cache_metadata: vi.fn(),
		save_build_cache_metadata: vi.fn()
	};
});

vi.mock('@fuzdev/fuz_util/hash_blake3.js', () => ({
	hash_blake3: vi.fn()
}));

describe('build_task optimization', () => {
	beforeEach(async () => {
		vi.clearAllMocks();

		// Setup default mocks
		const mock_plugins = create_mock_plugins();
		const { Plugins } = vi.mocked(await import('#lib/plugin.ts'));
		vi.mocked(Plugins.create).mockResolvedValue(mock_plugins as any);

		const { clean_fs } = vi.mocked(await import('#lib/clean_fs.ts'));
		vi.mocked(clean_fs).mockResolvedValue(undefined);
	});

	afterEach(() => {
		vi.resetAllMocks();
	});

	test('batches initial git calls together', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));
		const { hash_blake3 } = vi.mocked(await import('@fuzdev/fuz_util/hash_blake3.ts'));

		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);
		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		vi.mocked(is_build_cache_valid).mockResolvedValue(false);
		vi.mocked(hash_blake3).mockReturnValue('hash123');

		const ctx = create_mock_build_task_context();

		// each waits for the other, so calling them one after the other hangs in either order
		const clean_called = create_deferred<void>();
		const commit_called = create_deferred<void>();
		vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
			clean_called.resolve();
			await commit_called.promise;
			return null;
		});
		vi.mocked(git_current_commit_hash).mockImplementation(async () => {
			commit_called.resolve();
			await clean_called.promise;
			return 'abc123';
		});

		await build_task.run(ctx);

		expect(git_check_clean_workspace).toHaveBeenCalled();
		expect(git_current_commit_hash).toHaveBeenCalled();
	});

	test('passes pre-computed values to avoid re-reading git', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		const { is_build_cache_valid, create_build_cache_metadata } = vi.mocked(
			await import('#lib/build_cache.ts')
		);
		const { hash_blake3 } = vi.mocked(await import('@fuzdev/fuz_util/hash_blake3.ts'));

		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);
		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		vi.mocked(is_build_cache_valid).mockResolvedValue(false);
		vi.mocked(hash_blake3).mockReturnValue('hash123');

		const mock_metadata = {
			version: '2',
			...MOCK_BUILD_CACHE_DEPENDENCIES,
			git_commit: 'abc123',
			build_cache_config_hash: 'hash123',
			timestamp: '2025-10-21T10:00:00.000Z',
			outputs: []
		};
		vi.mocked(create_build_cache_metadata).mockResolvedValue(mock_metadata);

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// is_build_cache_valid should receive pre-computed commit
		expect(is_build_cache_valid).toHaveBeenCalledWith(
			{
				fs_paths: expect.objectContaining({ project: fs.project }),
				log: ctx.log,
				git: expect.objectContaining({ name: 'git' })
			},
			{
				build_cache_config_hash: MOCK_BUILD_CACHE_CONFIG_HASH,
				dependencies: MOCK_BUILD_CACHE_DEPENDENCIES,
				git_commit: 'abc123'
			} // pre-computed git commit
		);

		// create_build_cache_metadata should receive pre-computed commit
		expect(create_build_cache_metadata).toHaveBeenCalledWith(
			{
				fs_paths: expect.objectContaining({ project: fs.project }),
				log: ctx.log,
				git: expect.objectContaining({ name: 'git' })
			},
			{
				build_cache_config_hash: MOCK_BUILD_CACHE_CONFIG_HASH,
				dependencies: MOCK_BUILD_CACHE_DEPENDENCIES,
				git_commit: 'abc123', // pre-computed git commit
				build_dirs: undefined // build_dirs not pre-discovered in clean workspace path
			}
		);
	});
});
