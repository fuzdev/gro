import { strip_end } from '@fuzdev/fuz_util/string.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

import {
	GRO_DIRNAME,
	GRO_DIST_PREFIX,
	NODE_MODULES_DIRNAME,
	SVELTEKIT_DEV_DIRNAME,
	SVELTEKIT_BUILD_DIRNAME,
	SVELTEKIT_VITE_CACHE_PATH,
	SVELTEKIT_DIST_DIRNAME
} from './constants.ts';
import { is_fs_error } from './fs_error.ts';
import { escape_controls } from './escape_controls.ts';
import type { FsDir } from './fs.ts';
import type { FsPaths, FsRemovablePaths } from './fs_paths.ts';
import { posix_basename, posix_dirname, posix_resolve } from '@fuzdev/fuz_util/path.ts';
import {
	GRO_DIR_MARKER_FILENAME,
	gro_dir_has_marker,
	gro_dir_is_in_git_work_tree,
	gro_dir_mark
} from './internal/gro_dir.ts';

export interface CleanFsDeps {
	fs_paths: FsRemovablePaths;
	/**
	 * Warned when a `.gro/` linked to a directory outside the project is unlinked rather than
	 * emptied, saying why.
	 */
	log?: Logger;
}

export interface CleanFsOptions {
	/** Delete the `.gro/` directory. What happens to a linked one is on `clean_fs`. */
	gro_dir?: boolean;
	/** Delete the `dist_*` plugin output directories at the project root. */
	dist_dirs?: boolean;
	/** Delete the SvelteKit directory, its build and dist outputs, and the Vite cache. */
	sveltekit?: boolean;
	/** Delete `node_modules/`. */
	nodemodules?: boolean;
}

/**
 * Deletes the selected temporary and build directories, each one that exists. A file
 * named `build` or `dist` is left. A symlink at one of
 * their paths is removed itself, never followed, with two exceptions for `.gro/`. Linked to a
 * directory outside the project that holds Gro's marker (`internal/gro_dir.ts`) and isn't inside a
 * git work tree, like one on a tmpfs, it keeps its link and the directory is emptied but for the
 * marker. Linked to nothing, it's left as it is.
 */
export const clean_fs = async (
	{ fs_paths, log }: CleanFsDeps,
	{ gro_dir = false, dist_dirs = false, sveltekit = false, nodemodules = false }: CleanFsOptions
): Promise<void> => {
	const paths_to_rm: Array<string> = [];
	if (dist_dirs) paths_to_rm.push(...(await discover_dist_dirs(fs_paths)));
	if (sveltekit) {
		paths_to_rm.push(
			SVELTEKIT_DEV_DIRNAME,
			...(await discover_removable_outputs(fs_paths)),
			SVELTEKIT_VITE_CACHE_PATH
		);
	}
	if (nodemodules) paths_to_rm.push(NODE_MODULES_DIRNAME);
	await Promise.all([
		gro_dir ? clean_gro_dir(fs_paths, GRO_DIRNAME, log) : null,
		...paths_to_rm.map((p) => remove_path(fs_paths, p))
	]);
};

/**
 * SvelteKit's output paths, `build/` and `dist/`, less one that's a file or a link to one, which can
 * be the project's own script. A link to nothing stays in, as cleaning removes it.
 */
const discover_removable_outputs = async (fs_paths: FsPaths): Promise<Array<string>> => {
	const paths = await Promise.all(
		[SVELTEKIT_BUILD_DIRNAME, SVELTEKIT_DIST_DIRNAME].map(async (path) => {
			try {
				const opened = await fs_paths.open_path(path);
				const info = await opened.dir.stat(opened.path);
				return info === null || info.kind === 'directory' ? path : null;
			} catch (error) {
				// a link that can't be followed, like a loop, is removed itself
				if (is_fs_error(error)) return path;
				throw error;
			}
		})
	);
	return paths.filter((p): p is string => p !== null);
};

/** Whether the real path `real` is the project directory or beneath it. */
const is_in_project = (fs_paths: FsPaths, real: string): boolean => {
	const project = fs_paths.project.path;
	return real === project || real.startsWith(project === '/' ? '/' : project + '/');
};

/** Removes `path` without a trailing `/`, which would refuse a symlink rather than remove it. */
const remove_path = (fs_paths: FsRemovablePaths, path: string): Promise<void> =>
	fs_paths.remove_path(strip_end(path, '/'), { recursive: true, missing_ok: true });

/**
 * Cleans `.gro/` as `clean_fs` says. It warns when it removes a link to a directory outside the
 * project.
 */
const clean_gro_dir = async (
	fs_paths: FsRemovablePaths,
	path: string,
	log: Logger | undefined
): Promise<void> => {
	const resolved = posix_resolve(fs_paths.project.path, strip_end(path, '/'));
	const parent = await fs_paths.open_path(posix_dirname(resolved));
	const name = posix_basename(resolved);
	const info = await parent.dir.stat(parent.path ? parent.path + '/' + name : name, {
		follow: false
	});
	if (info === null) return;
	if (info.kind === 'symlink') {
		// followed wherever it points, not confined beneath the project
		let target: FsDir | null = null;
		try {
			target = await fs_paths.open_dir_path(resolved);
			// dangling, like a link to a tmpfs path gone after a reboot: nothing to clean,
			// and Gro creates and marks the target on its next write through the link
			if (target === null) return;
		} catch (error) {
			// a loop, a link to or through a file, or unreadable, all unlinked below
			if (!is_fs_error(error)) throw error;
		}
		if (target !== null) {
			const target_path = target.path;
			if (!is_in_project(fs_paths, target_path)) {
				const why = !(await gro_dir_has_marker(target, ''))
					? `it has no \`${GRO_DIR_MARKER_FILENAME}\`, so Gro didn't create it` +
						' - Gro marks a `.gro/` target only when it creates it, so link `.gro/`' +
						' to a path that does not exist yet, like a fresh one on a tmpfs'
					: (await gro_dir_is_in_git_work_tree(fs_paths, target_path))
						? 'it is inside a git work tree, where its marker could be a committed file' +
							' - link `.gro/` to a path outside any git work tree'
						: null;
				if (why === null) {
					await fs_paths.empty_dir_path(resolved);
					await gro_dir_mark(target, '');
					return;
				}
				log?.warn(
					`unlinking ${escape_controls(resolved)}, which points at ${escape_controls(target_path)}, without emptying it: ${why}`
				);
			}
		}
	}
	await remove_path(fs_paths, resolved);
};

/**
 * The names of the `dist_*` plugin output directories at the project root, a symlink to a directory
 * among them.
 */
export const discover_dist_dirs = async (fs_paths: FsPaths): Promise<Array<string>> => {
	const root = await fs_paths.open_path('.');
	const candidates: Array<Promise<string | null>> = [];
	for await (const { name, kind } of root.dir.list(root.path)) {
		if (!name.startsWith(GRO_DIST_PREFIX)) continue;
		if (kind === 'directory') {
			candidates.push(Promise.resolve(name));
		} else if (kind === 'symlink') {
			// a symlink is followed wherever it points, as Gro follows its own paths
			candidates.push(
				(async () => {
					try {
						const opened = await fs_paths.open_path(name);
						const info = await opened.dir.stat(opened.path);
						return info?.kind === 'directory' ? name : null;
					} catch (error) {
						// unreadable, or deleted or moved during iteration
						if (is_fs_error(error)) return null;
						throw error;
					}
				})()
			);
		}
	}
	const dist_dirs = await Promise.all(candidates);
	return dist_dirs.filter((p): p is string => p !== null);
};
