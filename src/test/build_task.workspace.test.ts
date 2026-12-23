import { describe, test, expect, vi, beforeEach, afterEach } from 'vitest';

import { task as build_task, GIT_SHORT_HASH_LENGTH } from '#lib/build.task.ts';

import { create_mock_build_task_context, create_mock_plugins } from './build_task_test_helpers.ts';
import { get_mock_project, to_mock_file_info, to_mock_listing } from './fs_mocks.ts';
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

describe('build_task workspace state', () => {
	beforeEach(async () => {
		vi.clearAllMocks();

		// a dirty workspace removes the build cache, and no build output exists unless a test says so
		const { remove, stat } = await get_mock_project();
		vi.mocked(remove).mockResolvedValue(undefined);
		vi.mocked(stat).mockResolvedValue(null);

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

	test('GIT_SHORT_HASH_LENGTH constant matches git convention', () => {
		// Verify the constant is set to standard git short hash length
		expect(GIT_SHORT_HASH_LENGTH).toBe(7);
	});

	test('deletes cache and dist outputs when workspace is dirty', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { remove, stat } = await get_mock_project();
		const { list } = await get_mock_project();

		// workspace has uncommitted changes
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');

		// all build dirs exist (for discover_build_output_dirs)
		vi.mocked(stat).mockResolvedValue({ ...to_mock_file_info(), kind: 'directory' });

		// Mock discover_build_output_dirs() internals - the project listing for the dist_* checks
		vi.mocked(list).mockImplementation(() =>
			to_mock_listing(
				['dist_artifacts', 'dist_worker', 'other'],
				['dist_artifacts', 'dist_worker', 'other']
			)
		);

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// Should delete cache file
		expect(remove).toHaveBeenCalledWith('.gro/build.json', { missing_ok: true });

		// Should delete build/ directory (via discover_build_output_dirs)
		expect(remove).toHaveBeenCalledWith('build', { recursive: true, missing_ok: true });

		// Should delete dist/ directory
		expect(remove).toHaveBeenCalledWith('dist', { recursive: true, missing_ok: true });

		// Should delete all dist_* directories
		expect(remove).toHaveBeenCalledWith('dist_artifacts', { recursive: true, missing_ok: true });
		expect(remove).toHaveBeenCalledWith('dist_worker', { recursive: true, missing_ok: true });

		// Should not delete non-build directories
		expect(remove).not.toHaveBeenCalledWith('other', expect.anything());

		// Should log dirty workspace message
		expect(ctx.log.info).toHaveBeenCalledWith(
			expect.stringContaining('workspace has uncommitted changes')
		);
	});

	test('runs full build when workspace is dirty', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));
		const { list } = await get_mock_project();
		const { Plugins } = vi.mocked(await import('#lib/plugin.ts'));
		const mock_plugins = create_mock_plugins();
		vi.mocked(Plugins.create).mockResolvedValue(mock_plugins as any);

		// workspace has uncommitted changes
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');
		vi.mocked(list).mockImplementation(() => to_mock_listing([]));

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// Should NOT check cache (skipped due to dirty workspace)
		expect(is_build_cache_valid).not.toHaveBeenCalled();

		// Should run full plugin lifecycle
		expect(mock_plugins.setup).toHaveBeenCalled();
		expect(mock_plugins.adapt).toHaveBeenCalled();
		expect(mock_plugins.teardown).toHaveBeenCalled();
	});

	test('does not save cache when workspace is dirty', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { save_build_cache_metadata } = vi.mocked(await import('#lib/build_cache.ts'));
		const { list } = await get_mock_project();

		// workspace has uncommitted changes
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');
		vi.mocked(list).mockImplementation(() => to_mock_listing([]));

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// Should NOT save cache after build
		expect(save_build_cache_metadata).not.toHaveBeenCalled();
	});

	test('handles missing cache file gracefully when workspace is dirty', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { remove, stat } = await get_mock_project();
		const { list } = await get_mock_project();
		const { Plugins } = vi.mocked(await import('#lib/plugin.ts'));
		const mock_plugins = create_mock_plugins();
		vi.mocked(Plugins.create).mockResolvedValue(mock_plugins as any);

		// workspace has uncommitted changes
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');

		// Cache file does not exist, which removing with `missing_ok` returns normally for, but build dirs do
		vi.mocked(remove).mockResolvedValue(undefined);
		vi.mocked(stat).mockResolvedValue({ ...to_mock_file_info(), kind: 'directory' });
		vi.mocked(list).mockImplementation(() => to_mock_listing([]));

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// removes the cache file without requiring it to exist
		expect(remove).toHaveBeenCalledWith('.gro/build.json', { missing_ok: true });

		// Should still delete build outputs (since they exist via discover_build_output_dirs)
		expect(remove).toHaveBeenCalledWith('build', { recursive: true, missing_ok: true });
		expect(remove).toHaveBeenCalledWith('dist', { recursive: true, missing_ok: true });

		// Should not throw
		expect(mock_plugins.setup).toHaveBeenCalled();
	});

	test('handles missing dist directories gracefully when workspace is dirty', async () => {
		const { git_check_clean_workspace } = git_ops;
		const { remove, stat } = await get_mock_project();
		const { list } = await get_mock_project();
		const { Plugins } = vi.mocked(await import('#lib/plugin.ts'));
		const mock_plugins = create_mock_plugins();
		vi.mocked(Plugins.create).mockResolvedValue(mock_plugins as any);

		// workspace has uncommitted changes
		vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified files:\n  src/foo.ts');

		// No build directories exist
		vi.mocked(stat).mockResolvedValue(null);
		vi.mocked(list).mockImplementation(() => to_mock_listing([])); // No dist_* directories

		const ctx = create_mock_build_task_context();

		await build_task.run(ctx);

		// Should delete cache file
		expect(remove).toHaveBeenCalledWith('.gro/build.json', { missing_ok: true });

		// Should NOT delete build/dist since they don't exist (discover_build_output_dirs returns empty)
		expect(remove).not.toHaveBeenCalledWith('build', expect.anything());
		expect(remove).not.toHaveBeenCalledWith('dist', expect.anything());

		// Should not throw
		expect(mock_plugins.setup).toHaveBeenCalled();
	});

	describe('post-build workspace verification', () => {
		test('throws TaskError when plugin modifies source files during build', async () => {
			const { git_check_clean_workspace } = git_ops;
			const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));

			// Workspace starts clean, but becomes dirty after build
			let call_count = 0;
			vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
				call_count++;
				// First call: workspace is clean
				// Second call (after build): workspace is dirty!
				return call_count === 1 ? null : 'Modified files:\n  src/lib/foo.ts';
			});
			vi.mocked(is_build_cache_valid).mockResolvedValue(false);

			const ctx = create_mock_build_task_context();

			// Should throw TaskError with the status after the build
			await expect(build_task.run(ctx)).rejects.toThrow(
				/Build process modified tracked files.*git has unstaged changes/s
			);
		});

		test('throws TaskError when clean workspace becomes dirty with untracked files', async () => {
			const { git_check_clean_workspace } = git_ops;
			const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));

			// Workspace starts clean, but has untracked files after build
			let call_count = 0;
			vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
				call_count++;
				return call_count === 1 ? null : '?? src/generated_file.ts\0';
			});
			vi.mocked(is_build_cache_valid).mockResolvedValue(false);

			const ctx = create_mock_build_task_context();

			// Should throw TaskError mentioning untracked files
			await expect(build_task.run(ctx)).rejects.toThrow(
				/Build process modified tracked files.*git has untracked files/s
			);
		});

		test('succeeds when workspace stays clean throughout build', async () => {
			const { git_check_clean_workspace } = git_ops;
			const { is_build_cache_valid } = vi.mocked(await import('#lib/build_cache.ts'));

			// Workspace stays clean throughout
			vi.mocked(git_check_clean_workspace).mockResolvedValue(null);
			vi.mocked(is_build_cache_valid).mockResolvedValue(false);

			const ctx = create_mock_build_task_context();

			// Should complete successfully
			await expect(build_task.run(ctx)).resolves.toBeUndefined();
		});

		test('a dirty start skips the check, even when the status changes', async () => {
			const { git_check_clean_workspace } = git_ops;
			const { list } = await get_mock_project();

			let call_count = 0;
			vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
				call_count++;
				return call_count === 1 ? 'git has unstaged changes' : 'git has untracked files';
			});
			vi.mocked(list).mockImplementation(() => to_mock_listing([]));

			const ctx = create_mock_build_task_context();

			await expect(build_task.run(ctx)).resolves.toBeUndefined();
			expect(git_check_clean_workspace).toHaveBeenCalledTimes(1);
		});

		test('--allow_dirty passes a clean start that changed, without caching it', async () => {
			const { git_check_clean_workspace } = git_ops;
			const { is_build_cache_valid, save_build_cache_metadata } = vi.mocked(
				await import('#lib/build_cache.ts')
			);

			let call_count = 0;
			vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
				call_count++;
				return call_count === 1 ? null : 'git has unstaged changes';
			});
			vi.mocked(is_build_cache_valid).mockResolvedValue(false);

			const ctx = create_mock_build_task_context({ allow_dirty: true });

			await expect(build_task.run(ctx)).resolves.toBeUndefined();
			expect(save_build_cache_metadata).not.toHaveBeenCalled();
		});
	});
});
