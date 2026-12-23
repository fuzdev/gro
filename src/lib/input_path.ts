import * as s from '@fuzdev/fuz_schema/schema.ts';
import type { Flavored } from '@fuzdev/fuz_schema/schema.ts';
import {
	posix_dirname,
	posix_join,
	posix_resolve,
	type PathInfo,
	type PathId
} from '@fuzdev/fuz_util/path.ts';

import type { FileInfo } from './fs.ts';
import type { FsPaths } from './fs_paths.ts';

// TODO Flavored doesn't work when used in schemas, `flavor` from fuz_schema could carry it
export const InputPath = s.string;
export type InputPath = Flavored<s.Infer<typeof InputPath>, 'InputPath'>;

export const RawInputPath = s.string;
export type RawInputPath = Flavored<s.Infer<typeof RawInputPath>, 'RawInputPath'>;

/**
 * Resolves a path a user gives Gro to name files for gen. One that starts with `.`, such as
 * `./src/foo`, is resolved against `root_path`. Any other is returned as it is: an absolute path,
 * or an implicit relative one such as `src/foo`, which `resolve_input_paths` looks for in each root
 * directory.
 */
export const to_input_path = (raw_input_path: RawInputPath, root_path: string): InputPath => {
	if (raw_input_path[0] === '.') {
		return posix_resolve(root_path, raw_input_path);
	}
	return raw_input_path as InputPath;
};

export const to_input_paths = (
	raw_input_paths: Array<RawInputPath>,
	root_path: string
): Array<InputPath> => raw_input_paths.map((p) => to_input_path(p, root_path));

export interface PossiblePath {
	id: PathId;
	input_path: InputPath;
	root_dir: PathId;
}

/**
 * The ids an input path could name, in the order to try them: the path as it is, then with each of
 * `extensions`, unless it ends with one or with `/`. A relative path gives them under each of
 * `root_dirs`. An absolute one is looked up only to tell whether it's a directory, which is then
 * its own `root_dir`, else its parent is. Each id appears once, with the first root directory that
 * gives it.
 */
export const get_possible_paths = async (
	fs_paths: FsPaths,
	input_path: InputPath,
	root_dirs: Array<PathId>,
	extensions: Array<string>
): Promise<Array<PossiblePath>> => {
	const possible_paths: Map<PathId, PossiblePath> = new Map();

	const add_possible_path = (id: PathId, root_dir: PathId) => {
		if (!possible_paths.has(id)) possible_paths.set(id, { id, input_path, root_dir });
	};
	const add_possible_paths = (path: string, root_dir: PathId) => {
		add_possible_path(path, root_dir);
		if (!path.endsWith('/') && !extensions.some((e) => path.endsWith(e))) {
			for (const extension of extensions) {
				add_possible_path(path + extension, root_dir);
			}
		}
	};

	if (input_path.startsWith('/')) {
		const is_directory = (await stat_path(fs_paths, input_path))?.kind === 'directory';
		add_possible_paths(input_path, is_directory ? input_path : posix_dirname(input_path));
	} else {
		for (const root_dir of root_dirs) {
			add_possible_paths(posix_join(root_dir, input_path), root_dir);
		}
	}
	return Array.from(possible_paths.values());
};

export interface ResolvedInputPath {
	input_path: InputPath;
	id: PathId;
	is_directory: boolean;
	root_dir: PathId;
}

export interface ResolvedInputFile {
	id: PathId;
	input_path: InputPath;
	resolved_input_path: ResolvedInputPath;
}

export interface ResolvedInputPaths {
	resolved_input_paths: Array<ResolvedInputPath>;
	unmapped_input_paths: Array<InputPath>;
}

/**
 * Finds what each input path names, trying its possible paths in order (`get_possible_paths`): the
 * first that isn't a directory, or when none is found, every directory. An input path that names
 * nothing is added to `unmapped_input_paths`.
 */
export const resolve_input_paths = async (
	fs_paths: FsPaths,
	input_paths: Array<InputPath>,
	root_dirs: Array<PathId>,
	extensions: Array<string>
): Promise<ResolvedInputPaths> => {
	const resolved_input_paths: Array<ResolvedInputPath> = [];
	const unmapped_input_paths: Array<InputPath> = [];
	for (const input_path of input_paths) {
		let found_file: [PathInfo, PossiblePath] | null = null;
		let found_dirs: Array<[PathInfo, PossiblePath]> | null = null;

		const possible_paths = await get_possible_paths(fs_paths, input_path, root_dirs, extensions);

		// Find the first path that isn't a directory, or fall back to every directory.
		for (const possible_path of possible_paths) {
			const info = await stat_path(fs_paths, possible_path.id);
			if (info === null) continue;

			if (info.kind === 'directory') {
				found_dirs ??= [];
				found_dirs.push([{ id: possible_path.id, is_directory: true }, possible_path]);
			} else {
				found_file = [{ id: possible_path.id, is_directory: false }, possible_path];
				break;
			}
		}
		if (found_file) {
			resolved_input_paths.push({
				input_path,
				id: found_file[0].id,
				is_directory: found_file[0].is_directory,
				root_dir: found_file[1].root_dir
			});
		} else if (found_dirs) {
			for (const found_dir of found_dirs) {
				resolved_input_paths.push({
					input_path,
					id: found_dir[0].id,
					is_directory: found_dir[0].is_directory,
					root_dir: found_dir[1].root_dir
				});
			}
		} else {
			unmapped_input_paths.push(input_path);
		}
	}
	return { resolved_input_paths, unmapped_input_paths };
};

export interface ResolvedInputFiles {
	resolved_input_files: Array<ResolvedInputFile>;
	input_directories_with_no_files: Array<InputPath>;
}

/**
 * Finds the files the resolved input paths name, a directory's by `search`. Each file appears once,
 * with the first input path that finds it.
 * @param search - finds the files under an input directory, like `FsPaths.search_path`, with each
 * `path` relative to it
 */
export const resolve_input_files = async (
	resolved_input_paths: Array<ResolvedInputPath>,
	search: (dir: string) => Promise<Array<{ path: string }>>
): Promise<ResolvedInputFiles> => {
	const resolved_input_files: Array<ResolvedInputFile> = [];
	const existing_path_ids: Set<PathId> = new Set();

	// Add all input paths initially, and remove each when resolved to a file.
	let remaining = resolved_input_paths.slice();
	const handle_found = (input_path: InputPath, id: PathId) => {
		remaining = remaining.filter(
			(r) => !(r.id === id || r.input_path === input_path || r.input_path === id) // `r.input_path === id` may be unnecessary
		);
	};

	// TODO parallelize but would need to de-dupe and retain order
	for (const resolved_input_path of resolved_input_paths) {
		const { input_path, id, is_directory } = resolved_input_path;
		if (is_directory) {
			// Handle input paths that resolve to directories.

			const files = await search(id);
			if (!files.length) continue;
			const path_ids: Array<PathId> = [];
			for (const { path } of files) {
				const path_id = posix_join(id, path);
				if (!existing_path_ids.has(path_id)) {
					existing_path_ids.add(path_id);
					path_ids.push(path_id);
				}
				handle_found(input_path, path_id);
			}
			for (const path_id of path_ids) {
				resolved_input_files.push({ id: path_id, input_path, resolved_input_path });
			}
		} else {
			if (!existing_path_ids.has(id)) {
				// Handle input paths that resolve to files.
				existing_path_ids.add(id);
				const resolved_input_file: ResolvedInputFile = { id, input_path, resolved_input_path };
				resolved_input_files.push(resolved_input_file);
			}
			handle_found(input_path, id);
		}
	}
	return {
		resolved_input_files,
		input_directories_with_no_files: remaining.map((r) => r.input_path)
	};
};

/** The info at an absolute or project-relative path, or `null` when nothing is there. */
const stat_path = async (fs_paths: FsPaths, path: string): Promise<FileInfo | null> => {
	const opened = await fs_paths.open_path(path);
	return opened.dir.stat(opened.path);
};
