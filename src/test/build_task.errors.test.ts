import { assert, describe, test, expect, vi, beforeEach, afterEach } from 'vitest';

import { task as build_task } from '#lib/build.task.ts';
import { cook_gro_config } from '#lib/gro_config.ts';
import { ReportedError, TaskError } from '#lib/task_error.ts';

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

		// Git command throws an error, once, so no later call can throw it in the setup's place
		const not_found = new Error('git command not found');
		vi.mocked(git_check_clean_workspace).mockRejectedValueOnce(not_found);

		const ctx = create_mock_build_task_context();

		// Should throw - git errors are fatal, thrown as is for the task runner to report its stack
		await expect(build_task.run(ctx)).rejects.toBe(not_found);
		expect(ctx.log.error).not.toHaveBeenCalled();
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

	test('failures of several with the config settle before one report, each listed, each stack logged once', async () => {
		const { git_check_clean_workspace } = git_ops;
		// git rejects first, and the config only after
		const broke = new Error('git broke');
		vi.mocked(git_check_clean_workspace).mockRejectedValue(broke);
		const refused = new Error('refused');
		const load_build_cache_config_hash = (): Promise<string> =>
			new Promise((_resolve, reject) => setTimeout(() => reject(refused), 10));
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.strictEqual(
			error.message,
			'`gro build` failed before building:\ngit broke\n' +
				'`build_cache_config` in `gro.config.ts` failed: refused'
		);
		assert.strictEqual(error.exit_code, undefined);
		assert.instanceOf(error.cause, AggregateError);
		const [git_failure, config_failure] = error.cause.errors;
		assert.strictEqual(git_failure, broke);
		assert.instanceOf(config_failure, TaskError);
		assert.strictEqual(config_failure.cause, refused);
		// each unexpected error's stack, as the `TaskError` prints none
		expect(ctx.log.error).toHaveBeenCalledTimes(2);
		expect(ctx.log.error).toHaveBeenNthCalledWith(1, broke);
		expect(ctx.log.error).toHaveBeenNthCalledWith(2, refused);
	});

	test('failures of several with the config keep its exit code, no `TaskError` stack logged', async () => {
		const { git_check_clean_workspace } = git_ops;
		vi.mocked(git_check_clean_workspace).mockRejectedValue(new TaskError('git status failed'));
		const refused = new TaskError('refused', { exit_code: 3 });
		const load_build_cache_config_hash = (): Promise<string> => Promise.reject(refused);
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.strictEqual(
			error.message,
			'`gro build` failed before building:\ngit status failed\n' +
				'`build_cache_config` in `gro.config.ts` failed: refused'
		);
		assert.strictEqual(error.exit_code, 3);
		expect(ctx.log.error).not.toHaveBeenCalled();
	});

	test('a lone failure of the commit read or the cache inputs is thrown as is, nothing logged', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		vi.mocked(git_check_clean_workspace).mockResolvedValue(null);
		const { load_build_cache_dependencies } = vi.mocked(
			await import('#lib/build_cache_dependencies.ts')
		);

		const no_commit = new Error('no commit');
		vi.mocked(git_current_commit_hash).mockRejectedValueOnce(no_commit);
		const ctx = create_mock_build_task_context();
		await expect(build_task.run(ctx)).rejects.toBe(no_commit);
		expect(ctx.log.error).not.toHaveBeenCalled();

		const no_lock = new Error('no lock');
		load_build_cache_dependencies.mockRejectedValueOnce(no_lock);
		const ctx2 = create_mock_build_task_context();
		await expect(build_task.run(ctx2)).rejects.toBe(no_lock);
		expect(ctx2.log.error).not.toHaveBeenCalled();
	});

	test('failures of several with the config neither log nor list a failure already reported', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		vi.mocked(git_check_clean_workspace).mockRejectedValue(new ReportedError('reported'));
		vi.mocked(git_current_commit_hash).mockRejectedValueOnce(new TaskError('no commit'));
		const refused = new Error('refused');
		const load_build_cache_config_hash = (): Promise<string> => Promise.reject(refused);
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.strictEqual(
			error.message,
			'`gro build` failed before building:\nno commit\n' +
				'`build_cache_config` in `gro.config.ts` failed: refused'
		);
		// the reported one is still a cause
		assert.instanceOf(error.cause, AggregateError);
		assert.strictEqual(error.cause.errors.length, 3);
		expect(ctx.log.error).toHaveBeenCalledTimes(1);
		expect(ctx.log.error).toHaveBeenCalledWith(refused);
	});

	test('failures of several without the config throw the first listed as is, logging the other stacks', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		const { load_build_cache_dependencies } = vi.mocked(
			await import('#lib/build_cache_dependencies.ts')
		);
		// the first listed rejects last, so the list's order decides, not the settling order
		const status_failed = new Error('git status failed');
		vi.mocked(git_check_clean_workspace).mockImplementation(
			() => new Promise((_resolve, reject) => setTimeout(() => reject(status_failed), 10))
		);
		const no_commit = new Error('no commit');
		vi.mocked(git_current_commit_hash).mockRejectedValueOnce(no_commit);
		const no_lock = new Error('no lock');
		load_build_cache_dependencies.mockRejectedValueOnce(no_lock);
		const ctx = create_mock_build_task_context();

		await expect(build_task.run(ctx)).rejects.toBe(status_failed);
		expect(ctx.log.error).toHaveBeenCalledTimes(2);
		expect(ctx.log.error).toHaveBeenNthCalledWith(1, no_commit);
		expect(ctx.log.error).toHaveBeenNthCalledWith(2, no_lock);
	});

	test('failures of several without the config log a `TaskError` by its message, no stack, and a reported one not at all', async () => {
		const { git_check_clean_workspace, git_current_commit_hash } = git_ops;
		const { load_build_cache_dependencies } = vi.mocked(
			await import('#lib/build_cache_dependencies.ts')
		);
		const status_failed = new TaskError('git status failed');
		vi.mocked(git_check_clean_workspace).mockRejectedValue(status_failed);
		vi.mocked(git_current_commit_hash).mockRejectedValueOnce(new TaskError('no commit'));
		load_build_cache_dependencies.mockRejectedValueOnce(new ReportedError('reported'));
		const ctx = create_mock_build_task_context();

		await expect(build_task.run(ctx)).rejects.toBe(status_failed);
		// the message as a string, so no stack prints
		assert.deepEqual(vi.mocked(ctx.log.error).mock.calls, [['no commit']]);
	});

	test('failures of several with the config list an unexpected one with its causes', async () => {
		const { git_check_clean_workspace } = git_ops;
		const broke = new Error('git broke', { cause: new Error('EAGAIN') });
		vi.mocked(git_check_clean_workspace).mockRejectedValue(broke);
		const load_build_cache_config_hash = (): Promise<string> =>
			Promise.reject(new TaskError('refused'));
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		await expect(build_task.run(ctx)).rejects.toThrow(
			'`gro build` failed before building:\ngit broke (EAGAIN)\n'
		);
	});

	test("failures of several with the config take no exit code but the config's", async () => {
		const { git_check_clean_workspace } = git_ops;
		vi.mocked(git_check_clean_workspace).mockRejectedValue(
			new TaskError('git status failed', { exit_code: 5 })
		);
		const load_build_cache_config_hash = (): Promise<string> =>
			Promise.reject(new Error('refused'));
		const ctx = create_mock_build_task_context({}, { load_build_cache_config_hash });

		let error: unknown = null;
		try {
			await build_task.run(ctx);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.strictEqual(error.exit_code, undefined);
	});
});
