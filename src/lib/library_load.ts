import { st } from '@fuzdev/fuz_util/print.ts';
import { analyzeFromFiles } from 'svelte-docinfo';
import svelte_docinfo_package_json from 'svelte-docinfo/package.json' with { type: 'json' };
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { PackageJson } from '@fuzdev/fuz_util/package_json.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { library_json_from_modules, type LibraryJson } from '@fuzdev/fuz_util/library_json.ts';

import {
	GRO_DIRNAME,
	SVELTEKIT_TSCONFIG_PATH,
	SVELTEKIT_TSCONFIG_SPECIFIER,
	TSCONFIG_FILENAME
} from './constants.ts';
import { sveltekit_tsconfig_is_unsynced } from './sveltekit_helpers.ts';
import type { FsDir } from './fs.ts';
import { is_fs_error } from './fs_error.ts';
import type { FsPaths } from './fs_paths.ts';
import { git_check_workspace, git_current_commit_hash, git_workspace_is_clean } from './git.ts';
import { gro_dir_ensure } from './internal/gro_dir.ts';
import { posix_basename, posix_dirname, posix_join } from '@fuzdev/fuz_util/path.ts';
import type { SpawnProgram } from './spawn.ts';
import { format_error_detail } from './error_detail.ts';

/** The cache's filename in a repo's `.gro/`. */
const LIBRARY_CACHE_FILENAME = 'library.json';

/**
 * The format version of the `.gro/library.json` cache. Bump it whenever the shape of `LibraryCache`
 * changes, since the cache key is the git commit hash, which doesn't change with the shape.
 * A new `svelte-docinfo` version needs no bump (`SVELTE_DOCINFO_VERSION`).
 */
export const LIBRARY_CACHE_VERSION = 2;

/**
 * The version of the installed `svelte-docinfo`, the copy `analyzeFromFiles` comes from.
 * Each cache record holds it, and one from another version isn't used, since the analyzer can
 * change its output while the analyzed repo's commit stays the same.
 */
export const SVELTE_DOCINFO_VERSION: string = svelte_docinfo_package_json.version;

/**
 * A repo's library metadata and its full `package.json`, whose fields such as `dependencies`
 * the publish-safe `LibraryJson.pkg_json` omits.
 */
export interface LibraryLoadResult {
	library_json: LibraryJson;
	package_json: PackageJson;
}

/** What the `.gro/library.json` cache file holds: a result and what it was computed at. */
export interface LibraryCache extends LibraryLoadResult {
	/** The `library_cache_key`. */
	hash: string;
	/** The `LIBRARY_CACHE_VERSION` it was written under. */
	version: number;
	/** The `SVELTE_DOCINFO_VERSION` that analyzed it. */
	svelte_docinfo_version: string;
}

export interface LibraryLoadDeps {
	fs_paths: FsPaths;
	/** Reads only, so `to_git_program(spawn, {pass_env: GIT_LOCAL_PASS_ENV})` is enough. */
	git: SpawnProgram;
}

export interface LibraryLoadOptions {
	log?: Logger;
	/**
	 * Whether to read the cache. With `false` the repo is always analyzed, and a result that can be
	 * cached is still written.
	 * @default true
	 */
	cache?: boolean;
}

/** Opens `repo_dir` as a handle, `null` when nothing is there or it isn't a directory. */
const open_repo_dir = async (fs_paths: FsPaths, repo_dir: string): Promise<FsDir | null> => {
	try {
		return await fs_paths.open_dir_path(repo_dir);
	} catch (error) {
		if (is_fs_error(error, 'not_found') || is_fs_error(error, 'not_a_directory')) return null;
		throw error;
	}
};

/**
 * The cache key for the repo at `repo_dir`: the hash of its `HEAD` commit, or `null` when its
 * analysis can't be cached:
 *
 * - the directory is missing or isn't one, isn't in a git repo, or has no commit
 * - the working tree is dirty, since the hash doesn't capture uncommitted edits
 * - git can't read the repo (a corrupt index, dubious ownership) or was stopped
 *
 * @throws `FsError` - when opening `repo_dir` fails, other than for being missing or not a
 * directory
 */
export const library_cache_key = async (
	{ fs_paths, git }: LibraryLoadDeps,
	repo_dir: string
): Promise<string | null> => {
	const cwd = await open_repo_dir(fs_paths, repo_dir);
	if (cwd === null) return null;
	const options = { cwd };
	try {
		const commit = await git_current_commit_hash(git, options);
		if (!commit) return null;
		const status = await git_check_workspace(git, options);
		return status && git_workspace_is_clean(status) ? commit : null;
	} catch {
		return null;
	}
};

/**
 * Reads the cached result at `cache_path`, or `null` on a miss: the file is missing, unreadable, or
 * corrupt, or its `hash` isn't `key` or its versions aren't the current ones (`LibraryCache`).
 * @param cache_path - absolute path to the cache file
 * @param key - from `library_cache_key`
 */
export const library_cache_read = async (
	fs_paths: FsPaths,
	cache_path: string,
	key: string,
	log?: Logger
): Promise<LibraryLoadResult | null> => {
	try {
		const cache_file = await fs_paths.open_path(cache_path);
		const contents = await cache_file.dir.read_text_if_exists(cache_file.path);
		if (contents === null) return null;
		const parsed: LibraryCache = JSON.parse(contents);
		if (
			parsed.hash === key &&
			parsed.version === LIBRARY_CACHE_VERSION &&
			parsed.svelte_docinfo_version === SVELTE_DOCINFO_VERSION
		) {
			log?.debug('library cache hit', st('gray', `(${cache_path} @ ${key})`));
			return { library_json: parsed.library_json, package_json: parsed.package_json };
		}
		log?.debug('library cache stale', st('gray', `(${cache_path})`));
	} catch {
		// Corrupted or unreadable cache - fall through to re-analyze.
		log?.debug('library cache unreadable, re-analyzing', st('gray', `(${cache_path})`));
	}
	return null;
};

/**
 * Writes `result` to the cache at `cache_path`, making its directory when it's missing.
 * A failure is logged as a warning and never thrown, since caching is optional.
 * @param cache_path - absolute path to the cache file
 * @param key - from `library_cache_key`
 */
export const library_cache_write = async (
	fs_paths: FsPaths,
	cache_path: string,
	key: string,
	result: LibraryLoadResult,
	log?: Logger
): Promise<void> => {
	try {
		await gro_dir_ensure(fs_paths, posix_dirname(cache_path));
		const data: LibraryCache = {
			hash: key,
			version: LIBRARY_CACHE_VERSION,
			svelte_docinfo_version: SVELTE_DOCINFO_VERSION,
			...result
		};
		const cache_file = await fs_paths.open_path(cache_path);
		await cache_file.dir.write(cache_file.path, JSON.stringify(data, null, '\t') + '\n');
		log?.debug('library cache written', st('gray', `(${cache_path})`));
	} catch (error) {
		log?.warn(
			st('yellow', 'failed to write library cache'),
			st('gray', `(${format_error_detail(error)})`)
		);
	}
};

/**
 * Loads a repo's library metadata, by its `package.json` and an analysis of its source with
 * `svelte-docinfo`.
 *
 * The result is cached at `<repo_dir>/.gro/library.json`, so loading the same commit again skips
 * the analysis. A repo with uncommitted changes is analyzed on every load (`library_cache_key`),
 * and so is one that doesn't gitignore `.gro/`, as the cache file itself is then a change.
 *
 * `svelte-docinfo` logs to a child of `log` labelled with the repo directory's name: its diagnostics
 * as warnings and errors, its progress at debug level.
 * @param deps - `fs_paths` opens the `package.json`, `tsconfig.json`, and cache by path, so one
 * symlinked from outside the repo is followed; `svelte-docinfo` reads the source itself
 * @param repo_dir - absolute path to the repo
 * @throws `Error` - on a cache miss, when the repo's `tsconfig.json` extends `$app/tsconfig` and the
 * repo hasn't been synced (`sveltekit_tsconfig_is_unsynced`), as its external types would
 * be read as `any`, when its `package.json` is invalid or has no `name` or `version`, or when
 * `svelte-docinfo` can't analyze it, such as with no `tsconfig.json` in it or a parent directory
 * @throws `FsError` - when its `package.json` is missing, or the repo, its `package.json`, or its
 * `tsconfig.json` can't be read
 */
export const library_load_from_repo = async (
	deps: LibraryLoadDeps,
	repo_dir: string,
	options?: LibraryLoadOptions
): Promise<LibraryLoadResult> => {
	const { fs_paths } = deps;
	const { log, cache = true } = options ?? {};

	const cache_path = posix_join(repo_dir, GRO_DIRNAME, LIBRARY_CACHE_FILENAME);

	const key = await library_cache_key(deps, repo_dir);

	if (cache && key !== null) {
		const cached = await library_cache_read(fs_paths, cache_path, key, log);
		if (cached !== null) return cached;
	}

	if (await sveltekit_tsconfig_is_unsynced(fs_paths, repo_dir)) {
		throw Error(
			`library_load_from_repo: ${posix_join(repo_dir, TSCONFIG_FILENAME)} extends` +
				` \`${SVELTEKIT_TSCONFIG_SPECIFIER}\` but ${posix_join(repo_dir, SVELTEKIT_TSCONFIG_PATH)} is missing,` +
				` so external types would analyze as \`any\` - run \`npm install\` if its dependencies` +
				` aren't installed, then \`gro sync\`, in ${repo_dir}`
		);
	}

	log?.info('analyzing library', st('gray', `(${repo_dir})`));

	// Read and validate the repo's package.json directly (not the CWD's).
	const package_json_path = posix_join(repo_dir, 'package.json');
	const package_json_file = await fs_paths.open_path(package_json_path);
	const package_json_contents = await package_json_file.dir.read_text(package_json_file.path);
	const package_json = s.parse_or_throw(PackageJson, JSON.parse(package_json_contents));
	if (!package_json.name) {
		throw Error(`library_load_from_repo: missing \`name\` in ${package_json_path}`);
	}
	if (!package_json.version) {
		throw Error(`library_load_from_repo: missing \`version\` in ${package_json_path}`);
	}

	// svelte-docinfo's progress lines are debug-level noise across many repos; keep its warnings
	const analysis_log = log?.child(posix_basename(repo_dir));
	const { modules } = await analyzeFromFiles({
		projectRoot: repo_dir,
		log: analysis_log && {
			info: (msg) => analysis_log.debug(msg),
			warn: (msg) => analysis_log.warn(msg),
			error: (msg) => analysis_log.error(msg)
		}
	});

	const library_json = library_json_from_modules(package_json, modules);

	const result: LibraryLoadResult = { library_json, package_json };

	if (key !== null) {
		await library_cache_write(fs_paths, cache_path, key, result, log);
	}

	return result;
};
