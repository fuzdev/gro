import { vi, type Mock } from 'vitest';
import { isAbsolute, relative, resolve } from 'node:path';

import type { DirEntry, FileInfo, FsDir, FsStatOptions } from '#lib/fs.ts';
import { FsError, is_fs_error } from '#lib/fs_error.ts';
import type { FsOpenedPath, FsRemovablePaths } from '#lib/fs_paths.ts';
import { fs_search } from '#lib/fs_search.ts';
import { compare_code_points } from '#lib/internal/code_points.ts';

/**
 * An `FsDir` whose ops are all `vi.fn` mocks.
 */
export type MockFsDir = {
	[K in keyof FsDir]: FsDir[K] extends (...args: infer A) => infer R
		? Mock<(...args: A) => R>
		: FsDir[K];
};

const OPS = [
	'dir',
	'readonly',
	'stat',
	'exists',
	'read',
	'read_text',
	'read_if_exists',
	'read_text_if_exists',
	'open_read',
	'list',
	'read_link',
	'stat_sync',
	'exists_sync',
	'read_text_sync',
	'write',
	'open_write',
	'mkdir',
	'remove',
	'rename',
	'copy',
	'set_times',
	'set_mode',
	'symlink',
	'sync'
] as const;

/**
 * Creates a mock `FsDir` whose every op throws until a test sets it,
 * so code reaching an op the test didn't expect fails loudly.
 * `vi.resetAllMocks` restores the throwing stubs.
 */
export const create_mock_fs_dir = (path: string): MockFsDir => {
	const dir: Record<string, unknown> = { path };
	for (const op of OPS) {
		dir[op] = vi.fn(() => {
			throw Error(`mock FsDir.${op} not set`);
		});
	}
	return dir as MockFsDir;
};

// the ops whose first argument is a path, and the two that take two
const PATH_OPS = OPS.filter(
	(op) => op !== 'readonly' && op !== 'sync' && op !== 'rename' && op !== 'copy'
);

/**
 * A handle on the directory at `path` beneath the mock `project`, each op run on `project`
 * with its paths beneath `path`, so a test sees every op on the project's mock, as it would
 * with `path` reached through `project`.
 */
const create_mock_fs_subdir = (project: MockFsDir, path: string): FsDir => {
	const beneath = (p: string = ''): string => (p ? path + '/' + p : path);
	const dir: Record<string, unknown> = { path: project.path + '/' + path };
	for (const op of PATH_OPS) {
		dir[op] = (p: string, ...rest: Array<unknown>) =>
			(project[op] as (...args: Array<unknown>) => unknown)(beneath(p), ...rest);
	}
	for (const op of ['rename', 'copy'] as const) {
		dir[op] = (from: string, to: string, ...rest: Array<unknown>) =>
			(project[op] as (...args: Array<unknown>) => unknown)(beneath(from), beneath(to), ...rest);
	}
	dir.readonly = () => dir;
	// the project's mock syncs the project, so a subdirectory's sync has none to run on
	dir.sync = () => {
		throw Error(`a mock subdirectory has no sync of its own (${path}): sync the project's mock`);
	};
	return dir as unknown as FsDir;
};

/**
 * Opens the directory at `path` beneath the mock `project` as `create_mock_fs_subdir` does,
 * after the project's `stat`, which the test sets, finds one there, as `fs.open_dir` does:
 * `not_found` for nothing, `not_a_directory` for anything else.
 * @throws `FsError` - `not_found` or `not_a_directory`, naming `requested`
 */
const open_mock_fs_subdir = async (
	project: MockFsDir,
	path: string,
	requested: string
): Promise<FsDir> => {
	const info = await project.stat(path);
	if (info === null) throw new FsError('not_found', requested);
	if (info.kind !== 'directory') throw new FsError('not_a_directory', requested);
	return create_mock_fs_subdir(project, path);
};

/**
 * The fs host module with `fs.project` a mock directory on the cwd,
 * for a test of a task, the composition root that imports it:
 * `vi.mock('#lib/fs.ts', async () => (await import('./fs_mocks.ts')).create_mock_fs_module())`.
 * `open_dir` opens a directory beneath the project as a view of its mock, and throws for any
 * other, as `temp_dir` does, so a path outside the project fails loudly, and `real_path` returns
 * the path as given, so an `FsPaths` over the mock follows no symlink and reads nothing on disk.
 * Unlike the real `open_dir`, it opens a directory whether or not the mock holds one,
 * so its `FsPaths`' `open_dir_path` is never `null` and a `remove_path` with a missing parent
 * reaches the mock's `remove`: the task tests built on it leave their `stat` unset.
 */
export const create_mock_fs_module = async (): Promise<typeof import('#lib/fs.ts')> => {
	const actual = await vi.importActual<typeof import('#lib/fs.ts')>('#lib/fs.ts');
	const project = create_mock_fs_dir(process.cwd());
	return {
		...actual,
		fs: {
			project: project as unknown as FsDir,
			open_dir: vi.fn(async (path: string) => {
				const beneath = relative(project.path, path);
				if (!beneath || beneath === '..' || beneath.startsWith('../') || isAbsolute(beneath)) {
					throw Error(`the mock fs opens no directory outside the project: ${path}`);
				}
				return create_mock_fs_subdir(project, beneath);
			}),
			// every path its own real path, so nothing on disk decides a mocked task's paths
			real_path: vi.fn(async (path: string) => path),
			temp_dir: vi.fn(async () => {
				throw Error('the mock fs makes no temp directory');
			})
		}
	};
};

/**
 * The mocked `fs.project`, in a test that mocks `#lib/fs.ts` with `create_mock_fs_module`.
 */
export const get_mock_project = async (): Promise<MockFsDir> =>
	(await import('#lib/fs.ts')).fs.project as unknown as MockFsDir;

/**
 * A listing for a mocked `list`, every entry a file unless named in `directories`.
 */
export const to_mock_listing = (
	names: Array<string>,
	directories: Array<string> = []
): AsyncIterable<DirEntry> =>
	(async function* () {
		for (const name of names) {
			yield { name, kind: directories.includes(name) ? 'directory' : 'file' };
		}
	})();

/**
 * A file's info for a mocked `stat`.
 */
export const to_mock_file_info = (size = 1024): FileInfo => ({
	kind: 'file',
	size,
	mtime_ms: 1729512000000,
	mode: 0o644,
	nlink: 1
});

/**
 * A file in a `mock_tree`, its text and info, defaulting to `'content'` and `to_mock_file_info`,
 * or with `target` a symlink to that path in the tree, absent for a dangling one.
 */
export interface MockTreeFile {
	content?: string;
	size?: number;
	target?: string;
}

/**
 * Sets a mock directory's read ops to serve a virtual tree keyed by relative path,
 * each directory implied by the paths beneath it, or named with a trailing `/` when empty.
 * As in the real module, `stat` follows a final symlink unless `follow` is `false`,
 * a read follows it, `list` reports it as a symlink, `list` on a file throws `not_a_directory`,
 * and reading a directory throws `is_a_directory`. Unlike the real module, a path through
 * a symlinked directory (`link/x`) isn't resolved, and a path through a file is missing.
 */
export const mock_tree = (dir: MockFsDir, tree: Record<string, string | MockTreeFile>): void => {
	const files: Map<string, { content: string; size: number; target: string | null }> = new Map();
	const dirs: Set<string> = new Set(['']);
	for (const [key, value] of Object.entries(tree)) {
		const file = typeof value === 'string' ? { content: value } : value;
		const path = key.endsWith('/') ? key.slice(0, -1) : key;
		const parts = path.split('/');
		for (let i = 1; i < parts.length; i++) dirs.add(parts.slice(0, i).join('/'));
		if (key.endsWith('/')) {
			dirs.add(path);
		} else {
			const content = file.content ?? 'content';
			files.set(path, {
				content,
				size: file.size ?? content.length,
				target: file.target === undefined ? null : file.target.replace(/\/+$/, '')
			});
		}
	}
	const normalize = (path: string): string => path.replace(/\/+$/, '');
	// a final symlink followed to what it points at, `null` when dangling
	const resolve_link = (path: string, follow: boolean): string | null => {
		let p = normalize(path);
		if (!follow) return p;
		for (let i = 0; i < 40; i++) {
			const target = files.get(p)?.target;
			if (target === null || target === undefined) return p;
			if (!dirs.has(target) && !files.has(target)) return null;
			p = target;
		}
		return p;
	};
	const stat = (path: string, options?: FsStatOptions): FileInfo | null => {
		const p = resolve_link(path, options?.follow ?? true);
		if (p === null) return null;
		if (dirs.has(p)) return { ...to_mock_file_info(), kind: 'directory' };
		const file = files.get(p);
		if (!file) return null;
		return { ...to_mock_file_info(file.size), kind: file.target === null ? 'file' : 'symlink' };
	};
	const read_text = (path: string): string | null => {
		const p = resolve_link(path, true);
		if (p === null) return null;
		if (dirs.has(p)) throw new FsError('is_a_directory', path);
		return files.get(p)?.content ?? null;
	};
	const read_or_throw = (path: string): string => {
		const text = read_text(path);
		if (text === null) throw new FsError('not_found', path);
		return text;
	};
	dir.stat.mockImplementation(async (path, options) => stat(path, options));
	dir.stat_sync.mockImplementation((path, options) => stat(path, options));
	dir.exists.mockImplementation(async (path) => stat(path) !== null);
	dir.exists_sync.mockImplementation((path) => stat(path) !== null);
	dir.read_text_if_exists.mockImplementation(async (path) => read_text(path));
	dir.read_if_exists.mockImplementation(async (path) => {
		const text = read_text(path);
		return text === null ? null : new TextEncoder().encode(text);
	});
	dir.read_text.mockImplementation(async (path) => read_or_throw(path));
	dir.read_text_sync.mockImplementation((path) => read_or_throw(path));
	dir.read.mockImplementation(async (path) => new TextEncoder().encode(read_or_throw(path)));
	dir.list.mockImplementation((path = '') =>
		(async function* () {
			yield* list(path);
		})()
	);
	const list = (path: string): Array<DirEntry> => {
		const base = resolve_link(path, true);
		if (base === null || (!dirs.has(base) && !files.has(base))) {
			throw new FsError('not_found', path);
		}
		if (!dirs.has(base)) throw new FsError('not_a_directory', path);
		const prefix = base ? base + '/' : '';
		const entries: Array<DirEntry> = [];
		for (const d of dirs) {
			if (d !== base && d.startsWith(prefix) && !d.slice(prefix.length).includes('/')) {
				entries.push({ name: d.slice(prefix.length), kind: 'directory' });
			}
		}
		for (const [p, file] of files) {
			if (p.startsWith(prefix) && !p.slice(prefix.length).includes('/')) {
				entries.push({
					name: p.slice(prefix.length),
					kind: file.target === null ? 'file' : 'symlink'
				});
			}
		}
		// in the contract's order, code point order of the names
		return entries.sort((a, b) => compare_code_points(a.name, b.name));
	};
};

/**
 * An `FsRemovablePaths` whose ops are all `vi.fn` mocks, over a mock project.
 */
export type MockFsPaths = FsRemovablePaths & {
	[K in Exclude<keyof FsRemovablePaths, 'project'>]: FsRemovablePaths[K] extends (
		...args: infer A
	) => infer R
		? Mock<(...args: A) => R>
		: FsRemovablePaths[K];
} & { readonly project: FsDir & MockFsDir };

const FS_PATHS_OPS = [
	'open_path',
	'open_dir_path',
	'search_path',
	'copy_path',
	'empty_dir_path',
	'remove_path'
] as const;

/**
 * Creates a mock `FsPaths` over `project` whose every op is a `vi.fn` of its override,
 * or else throws, so code reaching an op the test didn't expect fails loudly.
 * `vi.resetAllMocks` restores each op's override or throwing stub.
 * @param project - the mock project directory, defaults to one at `/project`
 * @param overrides - implementations for some ops
 */
export const create_mock_fs_paths = (
	project: MockFsDir = create_mock_fs_dir('/project'),
	overrides: Partial<Omit<FsRemovablePaths, 'project'>> = {}
): MockFsPaths => {
	const fs_paths: Record<string, unknown> = { project };
	for (const op of FS_PATHS_OPS) {
		fs_paths[op] = vi.fn(
			overrides[op] ??
				(() => {
					throw Error(`mock FsPaths.${op} not set`);
				})
		);
	}
	return fs_paths as unknown as MockFsPaths;
};

/**
 * Creates a mock `FsPaths` whose ops resolve every path beneath its project,
 * lexically, following no symlink, a relative path against the project's `path`,
 * each op then run on the mock project with its path beneath it, and `open_dir_path`
 * opening a directory as the mock `fs.open_dir` does, `null` when the mock's `stat` finds
 * nothing there. A path outside the project throws, since the mock opens no other directory.
 * `search_path` runs `fs_search` on the project, its ids starting with the path as named.
 * `vi.resetAllMocks` keeps the ops resolving.
 * @param project - the mock project directory, defaults to one at `/project`
 */
export const create_mock_project_fs_paths = (
	project: MockFsDir = create_mock_fs_dir('/project')
): MockFsPaths => {
	const to_relative = (path: string): string => {
		const r = relative(project.path, resolve(project.path, path));
		if (r === '..' || r.startsWith('../')) {
			throw Error(`the mock FsPaths opens no path outside the project: ${path}`);
		}
		return r && path.endsWith('/') ? r + '/' : r;
	};
	const dir = project as unknown as FsDir;
	const open = (path: string): FsOpenedPath => ({ dir, path: to_relative(path) });
	const join_beneath = (path: string, name: string): string => (path ? path + '/' + name : name);
	return create_mock_fs_paths(project, {
		open_path: async (path) => open(path),
		open_dir_path: async (path) => {
			const r = to_relative(path).replace(/\/$/, '');
			if (!r) return dir;
			try {
				return await open_mock_fs_subdir(project, r, path);
			} catch (error) {
				if (is_fs_error(error, 'not_found')) return null;
				throw error;
			}
		},
		search_path: async (path, options) =>
			fs_search(dir, { ...options, path: to_relative(path), id_dir: resolve(project.path, path) }),
		copy_path: async (from, to, options) =>
			project.copy(to_relative(from), to_relative(to), options),
		remove_path: async (path, options) => project.remove(to_relative(path), options),
		empty_dir_path: async (path) => {
			const dir_path = to_relative(path);
			const names: Array<string> = [];
			for await (const { name } of project.list(dir_path)) names.push(name);
			await Promise.all(
				names.map((name) => project.remove(join_beneath(dir_path, name), { recursive: true }))
			);
		}
	});
};
