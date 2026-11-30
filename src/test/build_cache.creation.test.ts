import { describe, test, expect, vi, beforeEach } from 'vitest';

import { BUILD_CACHE_VERSION, create_build_cache_metadata } from '#lib/build_cache.ts';

import { create_mock_logger } from './test_helpers.ts';
import { MOCK_BUILD_CACHE_DEPENDENCIES } from './build_cache_dependencies_mocks.ts';
import { create_mock_project_fs_paths, mock_tree } from './fs_mocks.ts';
import { create_mock_git_program, git_ops } from './git_mocks.ts';

vi.mock('@fuzdev/fuz_util/hash_blake3.js', () => ({
	hash_blake3: vi.fn()
}));

const fs_paths = create_mock_project_fs_paths();
const git = create_mock_git_program();

const dependencies = MOCK_BUILD_CACHE_DEPENDENCIES;

describe('create_build_cache_metadata', () => {
	beforeEach(async () => {
		vi.resetAllMocks();
		mock_tree(fs_paths.project, {});
	});

	test('creates complete metadata object', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		vi.mocked(hash_blake3).mockReturnValue('hash123');

		const build_cache_config_hash = 'hash123';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		expect(result).toMatchObject({
			version: BUILD_CACHE_VERSION,
			git_commit: 'abc123',
			...MOCK_BUILD_CACHE_DEPENDENCIES
		});
		expect(result.timestamp).toBeTruthy();
		expect(new Date(result.timestamp).getTime()).toBeGreaterThan(0);
	});

	test('creates metadata with actual build outputs', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		mock_tree(fs_paths.project, {
			'build/index.html': { size: 1024 },
			'build/bundle.js': { size: 1024 }
		});

		let hash_count = 0;
		vi.mocked(hash_blake3).mockImplementation(() => `hash${++hash_count}`);

		const build_cache_config_hash = 'config_hash';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		expect(result.outputs).toHaveLength(2);
		expect(result.outputs[0]).toMatchObject({
			path: 'build/bundle.js',
			hash: 'hash1',
			size: 1024
		});
		expect(result.outputs[1]).toMatchObject({
			path: 'build/index.html',
			hash: 'hash2',
			size: 1024
		});
	});

	test('creates metadata with multiple build directories', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		mock_tree(fs_paths.project, {
			'build/app.js': '',
			'dist/lib.js': '',
			'dist_artifacts/server.js': '',
			'src/': '',
			'node_modules/': ''
		});

		let hash_count = 0;
		vi.mocked(hash_blake3).mockImplementation(() => `hash${++hash_count}`);

		const build_cache_config_hash = 'config_hash';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should have files from all three directories
		expect(result.outputs.map((o) => o.path)).toEqual([
			'build/app.js',
			'dist/lib.js',
			'dist_artifacts/server.js'
		]);
	});

	test('handles empty build directories', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		mock_tree(fs_paths.project, { 'build/': '' });
		vi.mocked(hash_blake3).mockReturnValue('hash123');

		const build_cache_config_hash = 'hash123';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should succeed with empty outputs
		expect(result.outputs).toEqual([]);
		expect(result.git_commit).toBe('abc123');
	});

	test('creates metadata with deeply nested file structures', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		mock_tree(fs_paths.project, {
			'build/assets/js/lib/utils/helper.js': { size: 256 }
		});
		vi.mocked(hash_blake3).mockReturnValue('deep_hash');

		const build_cache_config_hash = 'deep_hash';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should find the deeply nested file
		expect(result.outputs).toHaveLength(1);
		expect(result.outputs[0]!.path).toBe('build/assets/js/lib/utils/helper.js');
		expect(result.outputs[0]!.size).toBe(256);
	});

	test('handles build directories with many files', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		const tree: Record<string, string> = {};
		for (let i = 0; i < 15; i++) tree[`build/file${i}.js`] = '';
		mock_tree(fs_paths.project, tree);

		let hash_count = 0;
		vi.mocked(hash_blake3).mockImplementation(() => `hash${++hash_count}`);

		const build_cache_config_hash = 'config_hash';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should hash all 15 files in parallel
		expect(result.outputs).toHaveLength(15);
		// Verify all files are present
		for (let i = 0; i < 15; i++) {
			expect(result.outputs.find((o) => o.path === `build/file${i}.js`)).toBeDefined();
		}
	});

	test('creates metadata with null git commit', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue(null);
		vi.mocked(hash_blake3).mockReturnValue('hash123');

		const build_cache_config_hash = 'hash123';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should have null git commit
		expect(result.git_commit).toBeNull();
		expect(result.version).toBe(BUILD_CACHE_VERSION);
		expect(result.timestamp).toBeTruthy();
		expect(log.warn).toHaveBeenCalledWith(expect.stringContaining('Not in a git repository'));
	});

	test('uses pre-passed build_dirs and skips discovery', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');
		const project = fs_paths.project;

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		mock_tree(project, { 'custom_out/app.js': '', 'build/other.js': '' });
		vi.mocked(hash_blake3).mockReturnValue('hash_val');

		const build_cache_config_hash = 'hash_val';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies,
				git_commit: 'abc123',
				build_dirs: ['custom_out']
			}
		);

		expect(result.outputs).toHaveLength(1);
		expect(result.outputs[0]!.path).toBe('custom_out/app.js');
		// listing the project is for discovery, which pre-passed build_dirs skip
		expect(project.list).not.toHaveBeenCalledWith('');
	});

	test('includes correct build_cache_config_hash', async () => {
		const { git_current_commit_hash } = git_ops;
		const { hash_blake3 } = await import('@fuzdev/fuz_util/hash_blake3.ts');

		vi.mocked(git_current_commit_hash).mockResolvedValue('abc123');
		vi.mocked(hash_blake3).mockReturnValue('custom_config_hash');

		const build_cache_config_hash = 'custom_config_hash';
		const log = create_mock_logger();

		const result = await create_build_cache_metadata(
			{ fs_paths, log, git },
			{
				build_cache_config_hash,
				dependencies
			}
		);

		// Should include the hashed config
		expect(result.build_cache_config_hash).toBe('custom_config_hash');
		expect(result.git_commit).toBe('abc123');
	});
});
