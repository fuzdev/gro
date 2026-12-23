import { describe, test, assert, vi, beforeEach, afterEach } from 'vitest';
import {
	existsSync,
	lstatSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readdirSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { clean_fs, discover_dist_dirs } from '#lib/clean_fs.ts';
import { is_fs_error } from '#lib/fs_error.ts';
import type { FsRemovablePaths } from '#lib/fs_paths.ts';
import {
	GRO_DIR_MARKER_CONTENT,
	GRO_DIR_MARKER_FILENAME,
	gro_dir_ensure
} from '#lib/internal/gro_dir.ts';

import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_mock_logger } from './test_helpers.ts';
import { create_mock_fs_paths } from './fs_mocks.ts';

/*

Hermetic: the `FsPaths` is on a sandbox project, and `clean_fs` names every path it cleans
relative to it, so cleaning never reaches the repo.

*/

let base: string;
let project: string;
let outside: string;
let fs_paths: FsRemovablePaths;

beforeEach(async () => {
	base = realpathSync(mkdtempSync(join(tmpdir(), 'gro-clean-fs-')));
	project = join(base, 'project');
	outside = join(base, 'outside');
	mkdirSync(project);
	mkdirSync(join(outside, 'sub'), { recursive: true });
	writeFileSync(join(outside, 'build.json'), '{}');
	writeFileSync(join(outside, 'sub/a.txt'), 'a');
	fs_paths = await create_project_fs_paths(project);
	// the sandbox, so no op reaches the repo
	assert.strictEqual(fs_paths.project.path, project);
});

afterEach(() => {
	rmSync(base, { recursive: true, force: true });
});

const is_link = (path: string): boolean => {
	try {
		return lstatSync(path).isSymbolicLink();
	} catch {
		return false;
	}
};

describe('clean_fs', () => {
	test('removes the cleaned directories, skipping missing ones', async () => {
		mkdirSync(join(project, '.svelte-kit'));
		mkdirSync(join(project, 'build'));
		writeFileSync(join(project, 'build/index.html'), '');
		mkdirSync(join(project, '.gro'));
		writeFileSync(join(project, '.gro/build.json'), '{}');

		await clean_fs({ fs_paths }, { gro_dir: true, sveltekit: true });

		assert.deepEqual(readdirSync(project), []);
	});

	test('leaves a file named `build` or `dist`, and removes a link there to a directory or to nothing', async () => {
		writeFileSync(join(project, 'build'), 'a script');
		writeFileSync(join(project, 'script'), 'another');
		symlinkSync('script', join(project, 'dist'));
		await clean_fs({ fs_paths }, { sveltekit: true });
		assert.deepEqual(readdirSync(project).sort(), ['build', 'dist', 'script']);
		assert.strictEqual(readFileSync(join(project, 'build'), 'utf8'), 'a script');

		rmSync(join(project, 'build'));
		rmSync(join(project, 'dist'));
		symlinkSync(outside, join(project, 'build'));
		symlinkSync('missing', join(project, 'dist'));
		await clean_fs({ fs_paths }, { sveltekit: true });
		assert.deepEqual(readdirSync(project), ['script']);
		assert.ok(existsSync(join(outside, 'build.json')));
	});

	test('a `.gro/` linked to a marked directory outside the project keeps its link and has its target emptied', async () => {
		writeFileSync(join(outside, GRO_DIR_MARKER_FILENAME), GRO_DIR_MARKER_CONTENT);
		symlinkSync(outside, join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(is_link(join(project, '.gro')));
		assert.ok(lstatSync(outside).isDirectory());
		// emptied, the marker rewritten, so the next clean empties it too
		assert.deepEqual(readdirSync(outside), [GRO_DIR_MARKER_FILENAME]);
		assert.strictEqual(
			readFileSync(join(outside, GRO_DIR_MARKER_FILENAME), 'utf8'),
			GRO_DIR_MARKER_CONTENT
		);
	});

	test('a `.gro/` linked to an unmarked directory outside the project is unlinked, its target untouched', async () => {
		symlinkSync(outside, join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.deepEqual(readdirSync(outside).sort(), ['build.json', 'sub']);
		assert.ok(existsSync(join(outside, 'sub/a.txt')));
	});

	test('a `.gro/` linked to a sibling repo is unlinked, the repo untouched', async () => {
		const sibling = join(base, 'sibling');
		mkdirSync(join(sibling, '.git'), { recursive: true });
		writeFileSync(join(sibling, 'index.html'), 'sibling');
		symlinkSync(sibling, join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.deepEqual(readdirSync(sibling).sort(), ['.git', 'index.html']);
		assert.strictEqual(readFileSync(join(sibling, 'index.html'), 'utf8'), 'sibling');
	});

	test('a `.gro/` linked to an empty unmarked directory is unlinked with a warning, never marked', async () => {
		const empty = join(base, 'empty');
		mkdirSync(empty);
		symlinkSync(empty, join(project, '.gro'));
		const log = create_mock_logger();

		await clean_fs({ fs_paths, log }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.deepEqual(readdirSync(empty), []);
		assert.strictEqual(vi.mocked(log.warn).mock.calls.length, 1);
		const message = String(vi.mocked(log.warn).mock.calls[0]![0]);
		assert.include(message, `has no \`${GRO_DIR_MARKER_FILENAME}\``);
		assert.include(message, 'a path that does not exist yet');
	});

	test("the unlink warning prints its paths' control characters escaped", async () => {
		const empty = join(base, 'e\x1b[2Jmpty');
		mkdirSync(empty);
		symlinkSync(empty, join(project, '.gro'));
		const log = create_mock_logger();

		await clean_fs({ fs_paths, log }, { gro_dir: true });

		const message = String(vi.mocked(log.warn).mock.calls[0]![0]);
		assert.include(message, `which points at ${base}/e\\u{1b}[2Jmpty,`);
		assert.notInclude(message, '\x1b[2J');
	});

	test('a dangling `.gro/` link is left alone, and Gro recreates and marks its target', async () => {
		// a tmpfs target gone after a reboot
		const gone = join(base, 'tmpfs/gone');
		mkdirSync(join(base, 'tmpfs'));
		for (const target of [gone, 'missing_inside']) {
			rmSync(join(project, '.gro'), { force: true });
			symlinkSync(target, join(project, '.gro'));
			const log = create_mock_logger();

			await clean_fs({ fs_paths, log }, { gro_dir: true });

			assert.ok(is_link(join(project, '.gro')), target);
			assert.strictEqual(vi.mocked(log.warn).mock.calls.length, 0, target);
		}
		rmSync(join(project, '.gro'));
		symlinkSync(gone, join(project, '.gro'));
		await gro_dir_ensure(fs_paths);
		assert.deepEqual(readdirSync(gone), [GRO_DIR_MARKER_FILENAME]);
	});

	test('a `.gro/` linked to a missing path is made and marked by Gro, then emptied by clean', async () => {
		const fresh = join(base, 'tmpfs/fresh');
		mkdirSync(join(base, 'tmpfs'));
		symlinkSync(fresh, join(project, '.gro'));
		await gro_dir_ensure(fs_paths);
		writeFileSync(join(fresh, 'build.json'), '{}');

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(is_link(join(project, '.gro')));
		assert.deepEqual(readdirSync(fresh), [GRO_DIR_MARKER_FILENAME]);
	});

	test('a marked target inside a git work tree is unlinked with a warning, never emptied', async () => {
		const repo = join(base, 'repo');
		mkdirSync(join(repo, '.git'), { recursive: true });
		mkdirSync(join(repo, 'cache'));
		writeFileSync(join(repo, 'cache', GRO_DIR_MARKER_FILENAME), GRO_DIR_MARKER_CONTENT);
		writeFileSync(join(repo, 'cache/tracked.txt'), 'tracked');
		symlinkSync(join(repo, 'cache'), join(project, '.gro'));
		const log = create_mock_logger();

		await clean_fs({ fs_paths, log }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.strictEqual(readFileSync(join(repo, 'cache/tracked.txt'), 'utf8'), 'tracked');
		const message = String(vi.mocked(log.warn).mock.calls[0]![0]);
		assert.include(message, 'inside a git work tree');
		assert.include(message, 'outside any git work tree');
	});

	test('a marker that is a symlink marks nothing', async () => {
		writeFileSync(join(base, 'marker'), GRO_DIR_MARKER_CONTENT);
		symlinkSync(join(base, 'marker'), join(outside, GRO_DIR_MARKER_FILENAME));
		symlinkSync(outside, join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.ok(existsSync(join(outside, 'sub/a.txt')));
	});

	test('a `.gro/` linked inside the project, to a file, or in a loop is unlinked', async () => {
		mkdirSync(join(project, 'inside'));
		writeFileSync(join(project, 'inside/a.txt'), 'a');
		for (const target of ['inside', join(outside, 'build.json'), '.gro']) {
			symlinkSync(target, join(project, '.gro'));

			await clean_fs({ fs_paths }, { gro_dir: true });

			assert.ok(!is_link(join(project, '.gro')), target);
		}
		assert.ok(existsSync(join(project, 'inside/a.txt')));
		assert.ok(existsSync(join(outside, 'build.json')));
	});

	test('a `.gro/` linked to a marked directory inside the project is unlinked, never emptied', async () => {
		mkdirSync(join(project, 'inside/sub'), { recursive: true });
		writeFileSync(join(project, 'inside', GRO_DIR_MARKER_FILENAME), GRO_DIR_MARKER_CONTENT);
		writeFileSync(join(project, 'inside/sub/a.txt'), 'a');
		symlinkSync('inside', join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.ok(existsSync(join(project, 'inside/sub/a.txt')));
	});

	test('any other symlinked path is unlinked, never followed', async () => {
		symlinkSync(join(outside, 'sub'), join(project, 'build'));
		symlinkSync(join(outside, 'sub'), join(project, 'dist_x'));
		symlinkSync('build', join(project, 'dist'));
		symlinkSync('loop', join(project, 'loop'));
		symlinkSync('loop', join(project, '.svelte-kit'));

		await clean_fs({ fs_paths }, { sveltekit: true, dist_dirs: true });

		for (const name of ['build', 'dist', 'dist_x', '.svelte-kit']) {
			assert.ok(!is_link(join(project, name)), name);
		}
		assert.ok(existsSync(join(outside, 'sub/a.txt')));
	});

	test('a `.gro/` linked to an unmarked ancestor of the project is unlinked, emptying nothing', async () => {
		symlinkSync(base, join(project, '.gro'));

		await clean_fs({ fs_paths }, { gro_dir: true });

		assert.ok(!is_link(join(project, '.gro')));
		assert.ok(existsSync(join(project)));
		assert.ok(existsSync(join(outside, 'sub/a.txt')));
	});

	test('a `.gro/` linked to a marked ancestor of the project is refused, emptying nothing', async () => {
		writeFileSync(join(base, GRO_DIR_MARKER_FILENAME), GRO_DIR_MARKER_CONTENT);
		symlinkSync(base, join(project, '.gro'));

		try {
			await clean_fs({ fs_paths }, { gro_dir: true });
			assert.fail('expected a refusal');
		} catch (error) {
			assert.ok(is_fs_error(error, 'io_error'), String(error));
		}

		assert.ok(is_link(join(project, '.gro')));
		assert.ok(existsSync(join(outside, 'sub/a.txt')));
	});
});

test('`discover_dist_dirs` names the `dist_*` directories, not files or others', async () => {
	const listing = [
		{ name: 'build', kind: 'directory' },
		{ name: 'dist_a', kind: 'directory' },
		{ name: 'dist_file', kind: 'file' },
		{ name: 'dist_server', kind: 'directory' }
	];
	const mock_fs_paths = create_mock_fs_paths(undefined, {
		open_path: async () =>
			({
				dir: {
					async *list() {
						yield* listing;
					}
				},
				path: ''
			}) as never
	});
	assert.deepEqual(await discover_dist_dirs(mock_fs_paths), ['dist_a', 'dist_server']);
});
