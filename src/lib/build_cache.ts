import { st } from '@fuzdev/fuz_util/print.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { map_concurrent } from '@fuzdev/fuz_util/async.ts';
import { hash_blake3 } from '@fuzdev/fuz_util/hash_blake3.ts';

import { SVELTEKIT_BUILD_DIRNAME, SVELTEKIT_DIST_DIRNAME, GRO_DIRNAME } from './constants.ts';
import type { BuildCacheDependencies } from './build_cache_dependencies.ts';
import { posix_join, posix_normalize } from '@fuzdev/fuz_util/path.ts';
import type { FsDir } from './fs.ts';
import { FsError, is_fs_error } from './fs_error.ts';
import type { FsOpenedPath, FsPaths, FsRemovablePaths } from './fs_paths.ts';
import { fs_search } from './fs_search.ts';
import { git_current_commit_hash } from './git.ts';
import type { SpawnProgram } from './spawn.ts';
import { gro_dir_ensure } from './internal/gro_dir.ts';
import { discover_dist_dirs } from './clean_fs.ts';
import { format_error_detail } from './error_detail.ts';

export const BUILD_CACHE_METADATA_FILENAME = 'build.json';
export const BUILD_CACHE_VERSION = '4';

/**
 * The build cache metadata's path, relative to the project.
 */
export const BUILD_CACHE_METADATA_PATH = GRO_DIRNAME + '/' + BUILD_CACHE_METADATA_FILENAME;

export interface BuildCacheKeyDeps {
	git: SpawnProgram;
	log: Logger;
}

export interface BuildCacheSaveDeps {
	fs_paths: FsPaths;
	log: Logger;
}

export interface BuildCacheDeps extends BuildCacheKeyDeps, BuildCacheSaveDeps {
	/** Removable, since checking the cache deletes an invalid cache file. */
	fs_paths: FsRemovablePaths;
}

export interface BuildCacheKeyOptions {
	/**
	 * The hash of the config's `build_cache_config`, from `GroConfig.load_build_cache_config_hash`,
	 * loaded once by the caller so one build checks and saves the same value.
	 */
	build_cache_config_hash: string;
	/**
	 * The Gro and Node versions and the installed-package hash, loaded once by the caller
	 * (`load_build_cache_dependencies`) so one build checks and saves the same values.
	 */
	dependencies: BuildCacheDependencies;
	/**
	 * The current git commit's hash, `null` for none, for a caller that has read it already;
	 * read from git when omitted.
	 */
	git_commit?: string | null;
}

/**
 * A build output file, as `collect_build_outputs` found it. `validate_build_cache` compares
 * its `size` and `hash`; `mtime` and `mode` are recorded and never compared.
 */
export const BuildOutputEntry = s.object({
	path: meta(s.string, {
		description: "relative path from project root (e.g., 'build/index.html')."
	}),
	hash: meta(s.string, { description: 'BLAKE3 hash of file contents' }),
	size: meta(s.number, { description: 'file size in bytes' }),
	mtime: meta(s.number, { description: 'modification time in milliseconds since epoch' }),
	mode: meta(s.number, {
		description: 'unix permission bits, without the file type bits (e.g., 420 = 0o644)'
	})
});
export type BuildOutputEntry = s.Infer<typeof BuildOutputEntry>;

/**
 * What the build cache file (`BUILD_CACHE_METADATA_PATH`) holds: the key of the cached build
 * and its output files.
 */
export const BuildCacheMetadata = s.object({
	version: meta(s.string, {
		description: 'schema version; a file of another version is discarded'
	}),
	git_commit: meta(s.nullable(s.string), { description: 'git commit hash at time of build' }),
	build_cache_config_hash: meta(s.string, {
		description: "hash of user's custom build_cache_config from gro.config.ts."
	}),
	gro_version: meta(s.string, { description: 'version of the Gro that ran the build' }),
	runtime_version: meta(s.string, {
		description: 'name and version of the runtime that ran the build, `runtime_version`'
	}),
	package_lock_hash: meta(s.nullable(s.string), {
		description: 'BLAKE3 hash of node_modules/.package-lock.json, null when missing'
	}),
	timestamp: meta(s.string, { description: 'timestamp when build completed' }),
	outputs: meta(s.array(BuildOutputEntry), {
		description: 'build output files with hashes and filesystem stats'
	})
});
export type BuildCacheMetadata = s.Infer<typeof BuildCacheMetadata>;

/**
 * The build cache key. A cached build is reused only when every field matches.
 */
export interface BuildCacheKey extends BuildCacheDependencies {
	git_commit: string | null;
	build_cache_config_hash: string;
}

/**
 * Computes the build cache key, logging a warning when there is no git commit, without which
 * the cache is never reused.
 */
export const compute_build_cache_key = async (
	{ git, log }: BuildCacheKeyDeps,
	{ build_cache_config_hash, dependencies: deps, git_commit }: BuildCacheKeyOptions
): Promise<BuildCacheKey> => {
	const commit = git_commit !== undefined ? git_commit : await git_current_commit_hash(git);
	if (!commit) {
		log.warn('Not in a git repository or no commits yet - the build cache will not be reused');
	}
	if (deps.package_lock_hash === null) {
		log.debug(
			'No node_modules/.package-lock.json - build cache will not detect installed package changes'
		);
	}

	return {
		git_commit: commit,
		build_cache_config_hash,
		gro_version: deps.gro_version,
		runtime_version: deps.runtime_version,
		package_lock_hash: deps.package_lock_hash
	};
};

/**
 * Loads the build cache metadata, `null` when the file is missing, can't be read, or is invalid:
 * corrupt, the wrong shape, or another version. An invalid file is deleted, the entry itself,
 * never what a symlink there points at. One that can't be read is left in place.
 */
export const load_build_cache_metadata = async (
	fs_paths: FsRemovablePaths
): Promise<BuildCacheMetadata | null> => {
	let contents: string | null;
	try {
		const metadata_file = await fs_paths.open_path(BUILD_CACHE_METADATA_PATH);
		contents = await metadata_file.dir.read_text_if_exists(metadata_file.path);
	} catch (error) {
		// unreadable, so there's nothing known to be invalid to delete
		if (is_fs_error(error)) return null;
		throw error;
	}
	if (contents === null) return null;

	try {
		// Validate structure against the schema
		const metadata = s.parse_or_throw(BuildCacheMetadata, JSON.parse(contents));
		// Validate version
		if (metadata.version === BUILD_CACHE_VERSION) return metadata;
	} catch {
		// corrupt JSON or the wrong shape, deleted below like an old version
	}

	// Clean up the invalid or stale cache file
	try {
		await fs_paths.remove_path(BUILD_CACHE_METADATA_PATH, { missing_ok: true });
	} catch {
		// Ignore cleanup errors
	}
	return null;
};

/**
 * Saves the build cache metadata, making `.gro/` when it's missing.
 * A failure is logged as a warning and never thrown, since a build doesn't need its cache.
 */
export const save_build_cache_metadata = async (
	{ fs_paths, log }: BuildCacheSaveDeps,
	metadata: BuildCacheMetadata
): Promise<void> => {
	try {
		await gro_dir_ensure(fs_paths);

		const metadata_file = await fs_paths.open_path(BUILD_CACHE_METADATA_PATH);
		await metadata_file.dir.write(metadata_file.path, JSON.stringify(metadata, null, '\t'));
	} catch (error) {
		log.warn(
			st('yellow', 'Failed to save build cache'),
			st('gray', `(${format_error_detail(error)})`)
		);
	}
};

/** Whether `path` is relative and stays in the project, by its text, before any symlink. */
const is_project_relative = (path: string): boolean => {
	if (path.startsWith('/')) return false;
	const normalized = posix_normalize(path);
	return normalized !== '..' && !normalized.startsWith('../');
};

/**
 * Whether every output file in `metadata` is still there with the same size and contents.
 * A file added to an output directory, a changed mode, and a removed symlink aren't detected.
 */
export const validate_build_cache = async (
	fs_paths: FsPaths,
	metadata: BuildCacheMetadata
): Promise<boolean> => {
	// sizes first, as they're far cheaper to compare than contents;
	// each opened file is kept for the hashing below, so each path is resolved once
	const opened_outputs: Array<FsOpenedPath> = [];
	for (const output of metadata.outputs) {
		// a tampered path naming something outside the project is an invalid cache
		if (!is_project_relative(output.path)) return false;
		let info;
		try {
			const opened = await fs_paths.open_path(output.path);
			info = await opened.dir.stat(opened.path);
			opened_outputs.push(opened);
		} catch (error) {
			// unreadable is an invalid cache
			if (is_fs_error(error)) return false;
			throw error;
		}
		if (info === null || info.size !== output.size) {
			return false;
		}
	}

	const results = await map_concurrent(metadata.outputs, 20, async (output, i) => {
		const opened = opened_outputs[i]!;
		try {
			const contents = await opened.dir.read(opened.path);
			const actual_hash = hash_blake3(contents);
			return actual_hash === output.hash;
		} catch {
			// File deleted/inaccessible between checks = cache invalid
			return false;
		}
	});
	return results.every((valid) => valid);
};

/**
 * Whether the cached build can be reused: the cache file is valid, its key matches the current
 * one with a git commit, and its outputs pass `validate_build_cache`. An invalid cache file
 * is deleted, as `load_build_cache_metadata` does. Uncommitted changes aren't looked for:
 * the caller checks that the workspace is clean.
 */
export const is_build_cache_valid = async (
	{ fs_paths, log, git }: BuildCacheDeps,
	options: BuildCacheKeyOptions
): Promise<boolean> => {
	const metadata = await load_build_cache_metadata(fs_paths);
	if (!metadata) {
		log.debug('No build cache metadata found');
		return false;
	}

	const current = await compute_build_cache_key({ git, log }, options);

	// with no commit nothing ties the outputs to the source, so they can't be reused
	if (current.git_commit === null) {
		log.debug('Build cache invalid: no git commit');
		return false;
	}

	if (metadata.git_commit !== current.git_commit) {
		log.debug('Build cache invalid: git commit changed');
		return false;
	}

	if (metadata.build_cache_config_hash !== current.build_cache_config_hash) {
		log.debug('Build cache invalid: build_cache_config changed');
		return false;
	}

	if (metadata.gro_version !== current.gro_version) {
		log.debug('Build cache invalid: Gro version changed');
		return false;
	}

	if (metadata.runtime_version !== current.runtime_version) {
		log.debug('Build cache invalid: runtime version changed');
		return false;
	}

	if (metadata.package_lock_hash !== current.package_lock_hash) {
		log.debug('Build cache invalid: installed packages changed');
		return false;
	}

	// last, as it reads every output
	const outputs_valid = await validate_build_cache(fs_paths, metadata);
	if (!outputs_valid) {
		log.debug('Build cache invalid: output files missing or corrupted');
		return false;
	}

	log.info(st('green', 'Build cache valid'), st('gray', `(from ${metadata.timestamp})`));
	return true;
};

/**
 * Reads and hashes the regular files beneath each build output directory. A symlink inside one is
 * skipped, one that is the directory itself is followed, and a missing directory adds nothing.
 * @param build_dirs - relative to the project, as `discover_build_output_dirs` returns them
 * @throws `FsError` - when a directory can't be listed, or a file can't be read, as one removed since
 * the listing
 */
export const collect_build_outputs = async (
	fs_paths: FsPaths,
	build_dirs: Array<string>
): Promise<Array<BuildOutputEntry>> => {
	const files_to_hash: Array<{
		dir: FsDir;
		/** Beneath `dir`. */
		path: string;
		cache_key: string;
	}> = [];

	for (const build_dir of build_dirs) {
		const dir = await fs_paths.open_dir_path(build_dir);
		if (dir === null) continue;
		for (const { path, kind } of await fs_search(dir)) {
			if (kind !== 'file') continue;
			files_to_hash.push({ dir, path, cache_key: posix_join(build_dir, path) });
		}
	}

	return map_concurrent(
		files_to_hash,
		20,
		async ({ dir, path, cache_key }): Promise<BuildOutputEntry> => {
			const info = await dir.stat(path);
			// a file removed since the listing fails here with `not_found`
			const contents = await dir.read(path);
			// read but not found by the stat before it, so replaced between the two
			if (info === null) {
				const target = posix_join(dir.path, path);
				throw new FsError('io_error', target, {
					cause: new Error(`${target} was replaced while it was hashed`)
				});
			}
			const hash = hash_blake3(contents);

			return {
				path: cache_key,
				hash,
				size: contents.length,
				mtime: info.mtime_ms,
				mode: info.mode
			};
		}
	);
};

/**
 * The names of the project's build output directories: `build`, `dist`, and any `dist_*`.
 * A symlink to a directory counts, and a file of one of these names doesn't.
 */
export const discover_build_output_dirs = async (fs_paths: FsPaths): Promise<Array<string>> => {
	const build_dirs: Array<string> = [];

	const [build_exists, dist_exists] = await Promise.all(
		[SVELTEKIT_BUILD_DIRNAME, SVELTEKIT_DIST_DIRNAME].map(async (dirname) => {
			const opened = await fs_paths.open_path(dirname);
			return (await opened.dir.stat(opened.path))?.kind === 'directory';
		})
	);

	if (build_exists) {
		build_dirs.push(SVELTEKIT_BUILD_DIRNAME);
	}
	if (dist_exists) {
		build_dirs.push(SVELTEKIT_DIST_DIRNAME);
	}

	build_dirs.push(...(await discover_dist_dirs(fs_paths)));

	return build_dirs;
};

/**
 * Creates the build cache metadata from the outputs now on disk, so call it after a successful build.
 * @throws `FsError` - when an output can't be read, as `collect_build_outputs` does
 */
export const create_build_cache_metadata = async (
	{ fs_paths, log, git }: BuildCacheDeps,
	options: BuildCacheKeyOptions
): Promise<BuildCacheMetadata> => {
	const cache_key = await compute_build_cache_key({ git, log }, options);
	const outputs = await collect_build_outputs(fs_paths, await discover_build_output_dirs(fs_paths));

	return {
		version: BUILD_CACHE_VERSION,
		...cache_key,
		timestamp: new Date().toISOString(),
		outputs
	};
};
