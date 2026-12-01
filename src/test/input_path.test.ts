import { test, expect } from 'vitest';
import { resolve } from 'node:path';
import type { ResolvedPath } from '@fuzdev/fuz_util/path.ts';

import {
	to_input_path,
	to_input_paths,
	resolve_input_files,
	get_possible_paths,
	type ResolvedInputPath,
	type ResolvedInputFile
} from '#lib/input_path.ts';
import type { FileInfo } from '#lib/fs.ts';
import {
	create_mock_fs_dir,
	create_mock_fs_paths,
	create_mock_project_fs_paths,
	type MockFsPaths
} from './fs_mocks.ts';
import { paths } from './test_helpers.ts';

// a mock project on the cwd where `stat` finds `info` at every path
const create_stat_fs_paths = (info: FileInfo | null = null): MockFsPaths => {
	const project = create_mock_fs_dir(process.cwd());
	project.stat.mockResolvedValue(info);
	return create_mock_project_fs_paths(project);
};

test('to_input_path', () => {
	expect(to_input_path(resolve('foo.ts'), process.cwd())).toBe(resolve('foo.ts'));
	expect(to_input_path('./foo.ts', process.cwd())).toBe(resolve('foo.ts'));
	expect(to_input_path('foo.ts', process.cwd())).toBe('foo.ts');
	expect(to_input_path('gro/foo', process.cwd())).toBe('gro/foo'); // no special prefix
	// trailing slashes are preserved:
	expect(to_input_path(resolve('foo/bar/'), process.cwd())).toBe(resolve('foo/bar/'));
	expect(to_input_path('./foo/bar/', process.cwd())).toBe(resolve('foo/bar/'));
	expect(to_input_path('foo/bar/', process.cwd())).toBe('foo/bar/');
});

test('to_input_paths', () => {
	expect(to_input_paths([resolve('foo/bar.ts'), './baz', 'foo'], process.cwd())).toEqual([
		resolve('foo/bar.ts'),
		resolve('baz'),
		'foo'
	]);
});

test('get_possible_paths with an implicit relative path', async () => {
	const input_path = 'src/foo/bar';
	expect(
		// a relative input path is never statted, so the mock's ops all throw
		await get_possible_paths(
			create_mock_fs_paths(),
			input_path,
			[resolve('src/foo'), resolve('src/baz'), resolve('src'), resolve('.')],
			['.ext.ts']
		)
	).toEqual([
		{
			id: resolve('src/foo/src/foo/bar'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src/foo')
		},
		{
			id: resolve('src/foo/src/foo/bar.ext.ts'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src/foo')
		},
		{
			id: resolve('src/baz/src/foo/bar'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src/baz')
		},
		{
			id: resolve('src/baz/src/foo/bar.ext.ts'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src/baz')
		},
		{
			id: resolve('src/src/foo/bar'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src')
		},
		{
			id: resolve('src/src/foo/bar.ext.ts'),
			input_path: 'src/foo/bar',
			root_dir: resolve('src')
		},
		{
			id: resolve('src/foo/bar'),
			input_path: 'src/foo/bar',
			root_dir: resolve('.')
		},
		{
			id: resolve('src/foo/bar.ext.ts'),
			input_path: 'src/foo/bar',
			root_dir: resolve('.')
		}
	]);
});

test('get_possible_paths in the gro directory', async () => {
	const input_path = resolve('src/foo/bar');
	const fs_paths = create_stat_fs_paths();
	expect(await get_possible_paths(fs_paths, input_path, [], ['.ext.ts'])).toEqual([
		{ id: input_path, input_path: resolve('src/foo/bar'), root_dir: resolve('src/foo') },
		{ id: input_path + '.ext.ts', input_path: resolve('src/foo/bar'), root_dir: resolve('src/foo') }
	]);
	expect(fs_paths.project.stat).toHaveBeenCalledWith('src/foo/bar');
});

test('get_possible_paths roots an absolute directory at itself', async () => {
	const input_path = resolve('src/foo/bar');
	const fs_paths = create_stat_fs_paths({ kind: 'directory' } as FileInfo);
	expect(await get_possible_paths(fs_paths, input_path, [], ['.ext.ts'])).toEqual([
		{ id: input_path, input_path, root_dir: input_path },
		{ id: input_path + '.ext.ts', input_path, root_dir: input_path }
	]);
});

test('get_possible_paths does not repeat the extension', async () => {
	const input_path = resolve('src/foo/bar.ext.ts');
	expect(await get_possible_paths(create_stat_fs_paths(), input_path, [], ['.ext.ts'])).toEqual([
		{ id: input_path, input_path: resolve('src/foo/bar.ext.ts'), root_dir: resolve('src/foo') }
	]);
});

test('get_possible_paths does not repeat with the same root directory', async () => {
	const input_path = 'src/foo/bar';
	expect(
		// a relative input path is never statted, so the mock's ops all throw
		await get_possible_paths(
			create_mock_fs_paths(),
			input_path,
			[paths.root, paths.root, resolve('src')],
			['.ext.ts', '.ext.ts']
		)
	).toEqual([
		{ id: resolve('src/foo/bar'), input_path, root_dir: paths.root },
		{ id: resolve('src/foo/bar.ext.ts'), input_path, root_dir: paths.root },
		{ id: resolve('src/src/foo/bar'), input_path, root_dir: resolve('src') },
		{ id: resolve('src/src/foo/bar.ext.ts'), input_path, root_dir: resolve('src') }
	]);
});

test('get_possible_paths keeps the first root directory that gives an id', async () => {
	// two spellings of one directory give the same ids
	const input_path = 'foo/bar.ext.ts';
	expect(
		await get_possible_paths(
			create_mock_fs_paths(),
			input_path,
			[resolve('src') + '/', resolve('src')],
			['.ext.ts']
		)
	).toEqual([{ id: resolve('src/foo/bar.ext.ts'), input_path, root_dir: resolve('src') + '/' }]);
});

test('get_possible_paths implied to be a directory by trailing slash', async () => {
	const input_path = resolve('src/foo/bar') + '/';
	expect(await get_possible_paths(create_stat_fs_paths(), input_path, [], ['.ext.ts'])).toEqual([
		{ id: input_path, input_path: resolve('src/foo/bar') + '/', root_dir: resolve('src/foo') }
	]);
});

test('resolve_input_files', async () => {
	const test_files: Record<string, Array<ResolvedPath>> = {
		'fake/test1.ext.ts': [
			{ id: 'fake/test1.ext.ts', path: 'fake/test1.ext.ts', is_directory: false }
		],
		'fake/test2.ext.ts': [
			{ id: 'fake/test2.ext.ts', path: 'fake/test2.ext.ts', is_directory: false }
		],
		'fake/test3': [
			{ id: 'fake/test3', path: 'fake/test3', is_directory: true },
			{ id: 'a.ts', path: 'a.ts', is_directory: false },
			{ id: 'b.ts', path: 'b.ts', is_directory: false }
		],
		// duplicate
		'fake/': [
			{ id: 'fake/test3', path: 'fake/test3', is_directory: true },
			{ id: 'test3/a.ts', path: 'test3/a.ts', is_directory: false }
		],
		// duplicate and not
		fake: [
			{ id: 'fake/test3', path: 'fake/test3', is_directory: true },
			{ id: 'test3/a.ts', path: 'test3/a.ts', is_directory: false },
			{ id: 'test3/c.ts', path: 'test3/c.ts', is_directory: false }
		],
		'fake/nomatches': [{ id: 'fake/nomatches', path: 'fake/nomatches', is_directory: true }],
		fake2: [{ id: 'test.ext.ts', path: 'test.ext.ts', is_directory: false }]
	};
	const a: ResolvedInputPath = {
		id: 'fake/test1.ext.ts',
		is_directory: false,
		input_path: 'fake/test1.ext.ts',
		root_dir: process.cwd()
	};
	const b: ResolvedInputPath = {
		id: 'fake/test2.ext.ts',
		is_directory: false,
		input_path: 'fake/test2',
		root_dir: process.cwd()
	};
	const c: ResolvedInputPath = {
		id: 'fake/test3',
		is_directory: true,
		input_path: 'fake/test3',
		root_dir: process.cwd()
	};
	const d: ResolvedInputPath = {
		id: 'fake',
		is_directory: true,
		input_path: 'fake',
		root_dir: process.cwd()
	};
	const e: ResolvedInputPath = {
		id: 'fake/nomatches',
		is_directory: true,
		input_path: 'fake/nomatches',
		root_dir: process.cwd()
	};
	// These two have the same id from different directory input paths.
	const f: ResolvedInputPath = {
		id: 'fake2',
		is_directory: true,
		input_path: 'fake2',
		root_dir: process.cwd()
	};
	const g: ResolvedInputPath = {
		id: 'fake2',
		is_directory: true,
		input_path: './fake2/',
		root_dir: process.cwd()
	};
	// These two have the same id from different file input paths.
	const h: ResolvedInputPath = {
		id: 'fake3/test.ext.ts',
		is_directory: false,
		input_path: 'fake3/test.ext.ts',
		root_dir: process.cwd()
	};
	const i: ResolvedInputPath = {
		id: 'fake3/test.ext.ts',
		is_directory: false,
		input_path: 'fake3/test',
		root_dir: process.cwd()
	};
	const result = await resolve_input_files([a, b, c, d, e, f, g, h, i], (dir) =>
		Promise.resolve(test_files[dir]!)
	);
	const resolved_input_files: Array<ResolvedInputFile> = [
		{ id: a.id, input_path: a.input_path, resolved_input_path: a },
		{ id: b.id, input_path: b.input_path, resolved_input_path: b },
		{ id: 'fake/test3/a.ts', input_path: c.input_path, resolved_input_path: c },
		{ id: 'fake/test3/b.ts', input_path: c.input_path, resolved_input_path: c },
		{ id: 'fake/test3/c.ts', input_path: d.input_path, resolved_input_path: d },
		{ id: 'fake2/test.ext.ts', input_path: f.input_path, resolved_input_path: f },
		{ id: 'fake3/test.ext.ts', input_path: h.input_path, resolved_input_path: h }
	];
	expect(result).toEqual({
		resolved_input_files,
		input_directories_with_no_files: [e.input_path]
	});
});
