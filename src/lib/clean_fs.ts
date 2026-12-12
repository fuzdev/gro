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
import type { FsOpenedPath, FsPaths } from './fs_paths.ts';
import { posix_basename, posix_dirname, posix_join, posix_resolve } from '@fuzdev/fuz_util/path.ts';
import {
	GRO_DIR_MARKER_FILENAME,
	gro_dir_has_marker,
	gro_dir_is_in_git_work_tree,
	gro_dir_mark
} from './internal/gro_dir.ts';

/**
 * What `clean_fs` reaches: the project's paths, and a log for a linked `.gro/`.
 */
export interface CleanFsDeps {
	/**
	 * Opens and removes each cleaned path, relative to the project.
	 */
	fs_paths: FsPaths;
	/**
	 * Warned when a linked `.gro/` is unlinked rather than emptied, saying why.
	 */
	log?: Logger;
}

export interface CleanFsOptions {
	/**
	 * Delete the `.gro/` directory.
	 */
	gro_dir?: boolean;
	/**
	 * Delete the `dist_*` plugin output directories at the project root.
	 */
	dist_dirs?: boolean;
	/**
	 * Delete the SvelteKit directory, its build and dist outputs, and the Vite cache.
	 */
	sveltekit?: boolean;
	/**
	 * Delete `node_modules/`.
	 */
	nodemodules?: boolean;
}

/**
 * Deletes the selected temporary and build directories, each independently.
 * A symlink at one of their paths is removed itself, never followed,
 * except a `.gro/` linked to a directory outside the project that holds Gro's marker
 * (`internal/gro_dir.ts`) and isn't inside a git work tree, like one on a tmpfs,
 * which keeps its link and has the directory it points at emptied.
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
			SVELTEKIT_BUILD_DIRNAME,
			SVELTEKIT_DIST_DIRNAME,
			SVELTEKIT_VITE_CACHE_PATH
		);
	}
	if (nodemodules) paths_to_rm.push(NODE_MODULES_DIRNAME);
	await Promise.all([
		gro_dir ? clean_gro_dir(fs_paths, GRO_DIRNAME, log) : null,
		...paths_to_rm.map((p) => remove_path(fs_paths, p))
	]);
};

// whether the real path `real` is the project directory or beneath it
const is_in_project = (fs_paths: FsPaths, real: string): boolean => {
	const project = fs_paths.project.path;
	return real === project || real.startsWith(project === '/' ? '/' : project + '/');
};

// without a trailing `/`, which would refuse a symlink rather than remove it
const remove_path = (fs_paths: FsPaths, path: string): Promise<void> =>
	fs_paths.remove_path(strip_end(path, '/'), { recursive: true, missing_ok: true });

/**
 * Removes `.gro/`, or when it's a symlink to a directory outside the project that holds
 * Gro's marker and isn't inside a git work tree, keeps the link and empties the directory,
 * marker rewritten. A dangling symlink is left alone, with nothing to clean. A symlink to
 * anything else, inside the project, to an unmarked directory like a sibling repo, to one
 * in a git work tree, to a file, or in a loop, is removed itself, as any other cleaned path
 * is, its target untouched, with a warning when the target is a directory outside the
 * project, unmarked or in a git work tree.
 */
const clean_gro_dir = async (
	fs_paths: FsPaths,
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
		// dangling, like a link to a tmpfs path gone after a reboot: nothing to clean,
		// and Gro creates and marks the target on its next write through the link
		// followed wherever it points, as `open_path` follows, not confined beneath the project
		let dangling = false;
		try {
			const opened = await fs_paths.open_path(resolved);
			dangling = (await opened.dir.stat(opened.path)) === null;
		} catch (error) {
			// a loop, a path through a file, or unreadable, all unlinked below
			if (!is_fs_error(error)) throw error;
		}
		if (dangling) return;
		let target: FsOpenedPath | null = null;
		try {
			target = await fs_paths.open_dir_path(resolved);
		} catch (error) {
			// a loop, a link to a file, or unreadable, all unlinked below
			if (!is_fs_error(error)) throw error;
		}
		if (target !== null) {
			const target_path = posix_join(target.dir.path, target.path);
			if (!is_in_project(fs_paths, target_path)) {
				const why = !(await gro_dir_has_marker(target.dir, target.path))
					? `it has no \`${GRO_DIR_MARKER_FILENAME}\`, so Gro didn't create it` +
						' - Gro marks a `.gro/` target only when it creates it, so link `.gro/`' +
						' to a path that does not exist yet, like a fresh one on a tmpfs'
					: (await gro_dir_is_in_git_work_tree(fs_paths, target_path))
						? 'it is inside a git work tree, where its marker could be a committed file' +
							' - link `.gro/` to a path outside any git work tree'
						: null;
				if (why === null) {
					await fs_paths.empty_dir_path(resolved);
					await gro_dir_mark(target.dir, target.path);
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
 * Discovers the `dist_*` plugin output directories in the project.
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
	// sorted, since a listing's order is volatile
	return dist_dirs.filter((p): p is string => p !== null).sort();
};
