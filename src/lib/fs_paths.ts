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

/**
 * A path resolved to a handle and the relative path beneath it.
 */
export interface FsOpenedPath {
	dir: FsDir;
	/**
	 * Relative to `dir`, `''` for `dir` itself, keeping a requested trailing `/`.
	 */
	path: string;
}

/**
 * Opens paths from outside as handles. A relative path is relative to `project`,
 * resolved lexically, its `..` segments before any symlink is followed, as Node's
 * `path.resolve` does. Then it's resolved to its real path, every symlink in it followed,
 * a dangling final one to its missing target, and a missing part appended to its nearest
 * existing ancestor's real path. `open_path` makes a real path at or beneath the project
 * relative to `project`, and opens any other's parent, or the parent's nearest existing
 * ancestor, with `fs.open_dir`; the other ops open the directory they act in by its own
 * real path, the project's own `project`. So the op on the result follows no symlink but
 * ones created since, and a symlink out of the project, at the end of the path or before it,
 * reaches what it points at.
 *
 * On gro, a handle holds the scope of the run's root it was opened in, and `project` holds
 * only what the run grants the project's own root, so a directory a narrower flag grants,
 * like `--allow-write=out`, is written through a handle opened on it, as `open_dir_path`
 * opens one, never through `project` or an `open_path` result beneath the project.
 */
export interface FsPaths {
	/**
	 * The project directory, the `fs.project` of the `Fs` this was built from,
	 * the `dir` of every `open_path` result beneath it.
	 */
	readonly project: FsDir;
	/**
	 * Converts a path into a handle and the relative path beneath it.
	 * @param path - absolute, or relative to the project; a trailing `/` is kept
	 * @throws `FsError` - `not_a_directory` when, outside the project, an ancestor of the path
	 * is a file (beneath the project, the op on the result throws it instead);
	 * `io_error` for a symlink loop (ELOOP); `permission_denied` or `io_error` when reading
	 * a directory or symlink on the way fails otherwise; on gro, `not_granted` for a path no
	 * root the run reads holds, or one through a symlink that leaves its root, which fails the
	 * run even when caught
	 */
	open_path(path: string): Promise<FsOpenedPath>;
	/**
	 * Opens a directory, resolved as `open_path` resolves it, as its own handle with
	 * `fs.open_dir`, so what's found beneath it reaches nothing above, and on gro it holds
	 * what the run grants there; the project directory itself is `project`.
	 * @param path - absolute, or relative to the project
	 * @returns the directory's handle; `null` when nothing is at `path`
	 * @throws `FsError` - `not_a_directory` when `path` is a file, or beneath one;
	 * otherwise as `open_path` does
	 */
	open_dir_path(path: string): Promise<FsDir | null>;
	/**
	 * Searches a directory as `fs_search` does, with ids that start with the path as named,
	 * made absolute against the project. The directory is opened as `open_dir_path` opens it,
	 * so the search reaches nothing above it.
	 * @param path - absolute, or relative to the project
	 * @returns the found paths, or an empty array when nothing is at `path`
	 * @throws `FsError` - when `path` isn't a directory, or a listing fails
	 */
	search_path(
		path: string,
		options?: Omit<FsSearchOptions, 'path' | 'id_dir'>
	): Promise<Array<FsSearchResult>>;
	/**
	 * Copies a file, or with `recursive` a directory tree, as `FsDir.copy` does,
	 * symlinks in a tree copied as links. Both paths are resolved as `open_path` resolves them,
	 * except that a trailing `/.` or `/..` still asks for a directory, and the copy runs beneath
	 * their nearest common directory, opened by its own path, the project's `project`, so on gro
	 * that handle must both read `from` and write `to`.
	 * @param from - absolute, or relative to the project
	 * @param to - absolute, or relative to the project
	 * @throws `FsError` - as `open_path` and `FsDir.copy` do
	 */
	copy_path(from: string, to: string, options?: FsCopyOptions): Promise<void>;
}

/**
 * An `FsPaths` that also removes: what `create_fs_paths` builds only for a root that says
 * what its removals refuse (`FsPathsOptions`). Code that removes nothing takes an `FsPaths`,
 * which one of these is.
 */
export interface FsRemovablePaths extends FsPaths {
	/**
	 * Empties a directory, its symlinks followed, removing everything in it
	 * but never the directory itself, so a symlink to it is kept.
	 * @param path - absolute, or relative to the project
	 * @throws `FsError` - `io_error` when the directory is the project, the working directory or
	 * `$HOME` it was built with (`FsPathsOptions`), or an ancestor of one; `not_a_directory` when it's a file;
	 * as `fs.real_path` throws for `$HOME`, unless it's missing, before anything is removed;
	 * otherwise as `open_dir_path` and `FsDir.remove` do
	 */
	empty_dir_path(path: string): Promise<void>;
	/**
	 * Removes the entry at a path, never what a final symlink points at:
	 * the parent is opened as `open_dir_path` opens it, symlinks followed,
	 * and the final entry is removed as `FsDir.remove` does, a symlink removed itself.
	 * A trailing `/` or `/.` removes only a directory, as in `FsDir.remove`.
	 * @param path - absolute, or relative to the project
	 * @throws `FsError` - `io_error` for the project, the working directory or `$HOME` it was built
	 * with (`FsPathsOptions`), or an ancestor of one; as `fs.real_path` throws for `$HOME`,
	 * unless it's missing, before anything is removed; `not_found` for a missing parent,
	 * unless `missing_ok`; otherwise as `open_dir_path` and `FsDir.remove` do
	 */
	remove_path(path: string, options?: FsRemoveOptions): Promise<void>;
}

/**
 * What an `FsRemovablePaths` protects beyond its project: the directories its `remove_path`
 * and `empty_dir_path` refuse, with their ancestors and `/`, beside the project.
 * A root reads both from the host modules, so leaving one out fails to typecheck.
 */
export interface FsPathsOptions {
	/**
	 * The process's working directory, an absolute real path, as `cwd()` from the cwd host module
	 * returns, protected as given whatever project the `FsPaths` is over.
	 */
	cwd: string;
	/**
	 * `$HOME`, `env.get('HOME')` from the env host module, protected as given and as its real path,
	 * which the first removal or emptying resolves through `fs.real_path`.
	 * `undefined`, empty, or relative, as an unset or malformed `HOME` reads, protects nothing.
	 * On `gro run`, reading `HOME` takes `--allow-env=HOME`, while `gro <command>` reads it natively
	 * and hands it in. On either, resolving its real path takes
	 * `--allow-read` on `$HOME`, or on its nearest existing ancestor when it's missing,
	 * without which the read is refused and the removal fails before it acts.
	 */
	home: string | undefined;
}

/**
 * Builds the boundary over the fs root, resolving relative paths against `fs.project`.
 * Without `options` it has no removals, and with them it's an `FsRemovablePaths`.
 * @param fs - the fs host module's `fs`, from `fs.ts`, or a mock of it
 * @param options - the working directory and `$HOME`, which its removals refuse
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
