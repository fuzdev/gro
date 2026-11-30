import { assert, describe, test, expect, vi, beforeEach, afterEach } from 'vitest';

import { task as build_task } from '#lib/build.task.ts';
import { cook_gro_config } from '#lib/gro_config.ts';
import { TaskError } from '#lib/task_error.ts';

import { create_mock_build_task_context, create_mock_plugins } from './build_task_test_helpers.ts';
import { get_mock_project, to_mock_listing } from './fs_mocks.ts';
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

vi.mock('#lib/fs.ts', async () => (await import('./fs_mocks.ts')).create_mock_fs_module());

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

describe('build_task error handling', () => {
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

	test('handles git command failures gracefully', async () => {
		const { git_check_clean_workspace } = git_ops;

		// Git command throws an error
		vi.mocked(git_check_clean_workspace).mockRejectedValue(new Error('git command not found'));

		const ctx = create_mock_build_task_context();

		// Should throw - git errors are fatal
		await expect(build_task.run(ctx)).rejects.toThrow('git command not found');
	});

	test('handles file system errors during cache deletion', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { exists, remove } = await get_mock_project();
		const { list } = await get_mock_project();

		// Workspace is dirty
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');
		vi.mocked(exists).mockResolvedValue(true);
		vi.mocked(list).mockImplementation(() => to_mock_listing([]));

		// removing the cache rejects with an error
		vi.mocked(remove).mockRejectedValue(new Error('Permission denied'));

		const ctx = create_mock_build_task_context();

		// Should throw - filesystem errors are fatal
		await expect(build_task.run(ctx)).rejects.toThrow('Permission denied');
	});

	test('handles cache validation errors gracefully', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));

		// Workspace is clean, but cache validation throws
		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);
		vi.mocked(is_build_cache_valid).mockRejectedValue(new Error('Failed to read cache file'));

		const ctx = create_mock_build_task_context();

		// Should throw - cache validation errors are fatal
		await expect(build_task.run(ctx)).rejects.toThrow('Failed to read cache file');
	});

	test('a throwing `build_cache_config` fails with a reason naming it, its stack logged', async () => {
		const { git_check_clean_workspace } = git_ops;
		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);

		const refused = new Error('refused');
		const { load_build_cache_config_hash } = cook_gro_config(
			{
				build_cache_config: () => {
					throw refused;
				}
			},
			'/p'
		);
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		// a task error's message is the reason the CLI prints
		assert.instanceOf(error, TaskError);
		assert.strictEqual(error.message, '`build_cache_config` in `gro.config.ts` failed: refused');
		assert.strictEqual(error.cause, refused);
		expect(ctx.log.error).toHaveBeenCalledWith(refused);
	});

	test('a `TaskError` thrown by `build_cache_config` keeps its exit code, its stack not logged', async () => {
		const { git_check_clean_workspace } = git_ops;
		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);

		const refused = new TaskError('refused', { exit_code: 3 });
		const { load_build_cache_config_hash } = cook_gro_config(
			{
				build_cache_config: () => {
					throw refused;
				}
			},
			'/p'
		);
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.strictEqual(error.message, '`build_cache_config` in `gro.config.ts` failed: refused');
		assert.strictEqual(error.exit_code, 3);
		assert.strictEqual(error.cause, refused);
		expect(ctx.log.error).not.toHaveBeenCalledWith(refused);
	});
});
