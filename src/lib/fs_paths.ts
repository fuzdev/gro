/**
 * Gro's boundary from paths that arrive from outside to the fs host module's handles.
 *
 * A path from a CLI arg, a config, or one of Gro's well-known paths names a file by
 * absolute or project-relative path, while a handle takes only relative paths beneath it.
 * An `FsPaths` converts one into the other where the path enters code that reaches the
 * filesystem. It follows symlinks the way `fs.open_dir` does, the same inside and outside
 * the project, so the confinement of a handle applies only to the paths code resolves
 * beneath a handle it already holds.
 *
 * It opens any path, so it's built from the root `Fs` and never from a handle:
 * a composition root that imports the host modules builds one with `create_fs_paths(fs)`
 * and passes it down, and code given one reaches what the root's `fs` reaches.
 * Code that holds a handle gets narrower handles from it, never wider ones by path.
 * It removes nothing unless the root passes the directories its removals refuse,
 * `create_fs_paths(fs, {cwd: cwd(), home: env.get('HOME')})`, which builds an `FsRemovablePaths`.
 * The root reads both, so this module reads nothing of the process and imports no host module.
 *
 * @module
 */

import type { Fs, FsCopyOptions, FsDir, FsRemoveOptions } from './fs.ts';
import type { FsSearchOptions, FsSearchResult } from './fs_search.ts';
import { create_fs_boundary, create_removable_fs_boundary } from './internal/fs_boundary.ts';
import { posix_resolve } from '@fuzdev/fuz_util/path.ts';

/** A path resolved to a handle and the relative path beneath it. */
export interface FsOpenedPath {
	dir: FsDir;
	/** Relative to `dir`, `''` for `dir` itself, keeping a requested trailing `/`. */
	path: string;
}

/**
 * Opens paths from outside as handles. A path is absolute, or relative to `project`.
 *
 * A path's `..` segments resolve by its text, before any symlink is followed, as Node's
 * `path.resolve` does. Then every symlink in it is followed wherever it leads, so one out of the
 * project reaches what it points at. A dangling one leads to its missing target, and a missing part
 * is appended to the real path of its nearest existing ancestor.
 *
 * On gro, a handle holds the scope of the run's root it was opened in, and `project` holds only
 * what the run grants the project's own root. So a directory a narrower flag grants, like
 * `--allow-write=out`, is written through `open_dir_path`, never through `project` or an
 * `open_path` result beneath the project.
 */
export interface FsPaths {
	/** The project directory, the `fs.project` of the `Fs` this was built from. */
	readonly project: FsDir;
	/**
	 * Converts a path into a handle and the relative path beneath it. The handle is `project` for a
	 * real path at or beneath the project, and otherwise one on its parent, or on the parent's
	 * nearest existing ancestor. An op on the result follows no symlink but ones created since.
	 * @param path - a trailing `/` is kept, and a trailing `/.` or `/..` is resolved away
	 * @throws `FsError` - `not_a_directory` when, outside the project, an ancestor of the path is a
	 * file (beneath the project, the op on the result throws it instead); `io_error` for a symlink
	 * loop; and on gro `not_granted` where `fs.real_path` throws it, or for a directory whose parent
	 * the run doesn't reach, which `open_dir_path` opens
	 */
	open_path(path: string): Promise<FsOpenedPath>;
	/**
	 * Opens a directory as its own handle, so what's found beneath it reaches nothing above, and on
	 * gro it holds what the run grants there. The project directory itself is `project`.
	 * @returns the directory's handle; `null` when nothing is at `path`
	 * @throws `FsError` - `not_a_directory` when `path` is a file, or beneath one;
	 * otherwise as `open_path` does
	 */
	open_dir_path(path: string): Promise<FsDir | null>;
	/**
	 * Searches a directory as `fs_search` does, with ids that start with the path as named, made
	 * absolute against the project. The search reaches nothing above the directory, as with
	 * `open_dir_path`.
	 * @returns the found paths, or an empty array when nothing is at `path`
	 * @throws `FsError` - when `path` isn't a directory, or a listing fails
	 */
	search_path(
		path: string,
		options?: Omit<FsSearchOptions, 'path' | 'id_dir'>
	): Promise<Array<FsSearchResult>>;
	/**
	 * Copies a file, or with `recursive` a directory tree, as `FsDir.copy` does. Unlike there, a
	 * symlink at either end is resolved first, so a dangling one at `from` is `not_found` even with
	 * `recursive`. Unlike in `open_path`, a trailing `/.` or `/..` still asks for a directory.
	 *
	 * The copy runs beneath the nearest common directory of both paths, opened by its own path, so on
	 * gro that handle must both read `from` and write `to`.
	 * @throws `FsError` - as `open_path` and `FsDir.copy` do
	 */
	copy_path(from: string, to: string, options?: FsCopyOptions): Promise<void>;
}

/**
 * An `FsPaths` that also removes, which `create_fs_paths` builds only for a root that says what its
 * removals refuse (`FsPathsOptions`). Code that removes nothing takes an `FsPaths`, which one of
 * these is.
 *
 * A removal is refused with `io_error` for the project, the working directory, `$HOME`, or an
 * ancestor of one. When the real path of `$HOME` can't be read, unless it's missing, the removal
 * fails as `fs.real_path` does. Either way nothing has been removed.
 */
export interface FsRemovablePaths extends FsPaths {
	/**
	 * Removes everything in a directory but never the directory itself. A symlink to one is followed
	 * and kept. When nothing is at `path` it does nothing.
	 * @throws `FsError` - `io_error` for a protected directory (`FsRemovablePaths`);
	 * `not_a_directory` when it's a file; otherwise as `open_dir_path` and `FsDir.remove` do
	 */
	empty_dir_path(path: string): Promise<void>;
	/**
	 * Removes the entry at a path as `FsDir.remove` does. Symlinks on the way to it are followed, but
	 * a final one is removed itself, never what it points at. A trailing `/`, `/.`, or `/..` removes
	 * only a directory, never a symlink to one.
	 * @throws `FsError` - `io_error` for a protected directory (`FsRemovablePaths`); `not_found` for
	 * a missing parent, unless `missing_ok`; otherwise as `open_dir_path` and `FsDir.remove` do
	 */
	remove_path(path: string, options?: FsRemoveOptions): Promise<void>;
}

/**
 * The directories an `FsRemovablePaths` refuses to remove or empty beside its project, with their
 * ancestors and `/`. A root reads both from the host modules, so leaving one out fails to
 * typecheck.
 */
export interface FsPathsOptions {
	/**
	 * The process's working directory, an absolute real path, as `cwd()` from the cwd host module
	 * returns. It's protected as given.
	 */
	cwd: string;
	/**
	 * `$HOME`, `env.get('HOME')` from the env host module, protected as given and as its real path.
	 * `undefined`, empty, or relative, as an unset or malformed `HOME` reads, protects nothing.
	 *
	 * The first removal or emptying resolves the real path through `fs.real_path`. On gro that takes
	 * `--allow-read` on `$HOME`, or on its nearest existing ancestor when it's missing, without which
	 * every removal fails before it acts.
	 */
	home: string | undefined;
}

/**
 * Builds the boundary over the fs root, resolving relative paths against `fs.project`.
 * Without `options` it has no removals, and with them it's an `FsRemovablePaths`.
 * @param fs - the fs host module's `fs`, from `fs.ts`, or a mock of it
 * @throws `TypeError` - when `options` are given and their `cwd` isn't an absolute path
 */
export function create_fs_paths(fs: Fs): FsPaths;
export function create_fs_paths(fs: Fs, options: FsPathsOptions): FsRemovablePaths;
export function create_fs_paths(fs: Fs, options?: FsPathsOptions): FsPaths {
	const project_path = fs.project.path;
	const to_absolute = (path: string): string => posix_resolve(project_path, path);
	return options === undefined
		? create_fs_boundary(fs, to_absolute)
		: create_removable_fs_boundary(fs, options, to_absolute);
}
