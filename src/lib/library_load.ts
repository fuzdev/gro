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

// the cache's filename in a repo's `.gro` directory
const LIBRARY_CACHE_FILENAME = 'library.json';

/**
 * Format version for the `.gro/library.json` cache. The cache key is the git
 * commit hash, which does NOT change when the cached *shape* changes — so bump
 * this whenever `LibraryCache`'s shape changes (e.g. the `LibraryJson` /
 * `PkgJson` split, then slimming `LibraryJson` to the raw `pkg_json`/`source_json`
 * pair) to self-invalidate stale caches across the ecosystem rather than serve
 * old-shaped data at an unchanged commit. Upstream analyzer changes need no
 * bump: each record also stamps `SVELTE_DOCINFO_VERSION` and self-invalidates
 * when the installed `svelte-docinfo` moves.
 */
export const LIBRARY_CACHE_VERSION = 2;

/**
 * The installed `svelte-docinfo` version — read from the same copy that
 * `analyzeFromFiles` resolves to. Stamped into each cache record and compared
 * on read, so caches analyzed by a different `svelte-docinfo` self-invalidate:
 * `source_json.modules` is cached verbatim, and the cache key (the analyzed
 * repo's commit hash) doesn't move when the *analyzer's* dependency changes
 * its output shape.
 */
export const SVELTE_DOCINFO_VERSION: string = svelte_docinfo_package_json.version;

/**
 * Result of loading a repo's library metadata: the curated `LibraryJson`
 * (carrying the publish-safe `pkg_json`) plus the repo's full `package.json`.
 *
 * The full `package_json` is kept alongside — not folded into `LibraryJson` —
 * because tooling like fuz_gitops needs `dependencies`/`devDependencies`, which
 * the curated `LibraryJson.pkg_json` deliberately omits.
 */
export interface LibraryLoadResult {
	library_json: LibraryJson;
	package_json: PackageJson;
}

/**
 * On-disk shape of the `.gro/library.json` cache file.
 * The `hash` is the git-based cache key the result was computed at; `version`
 * is the `LIBRARY_CACHE_VERSION` it was written under;
 * `svelte_docinfo_version` is the `SVELTE_DOCINFO_VERSION` that analyzed it.
 */
export interface LibraryCache extends LibraryLoadResult {
	hash: string;
	version: number;
	svelte_docinfo_version: string;
}

/**
 * What loading a repo's library reaches: its files, and git to read its cache key.
 */
export interface LibraryLoadDeps {
	fs_paths: FsPaths;
	/**
	 * Reads only, so `to_git_program(spawn, {pass_env: GIT_LOCAL_PASS_ENV})` is enough.
	 */
	git: SpawnProgram;
}

export interface LibraryLoadOptions {
	log?: Logger;
	/** Set to `false` to bypass the `.gro` cache (always re-analyze, but still write the result). */
	cache?: boolean;
}

/**
 * Opens `repo_dir` as a handle, `null` for a directory that isn't there,
 * a repo elsewhere than the project included, as `FsPaths` opens any path.
 */
const open_repo_dir = async (fs_paths: FsPaths, repo_dir: string): Promise<FsDir | null> => {
	try {
		const opened = await fs_paths.open_dir_path(repo_dir);
		if (opened === null) return null;
		return opened.path ? opened.dir.dir(opened.path) : opened.dir;
	} catch (error) {
		if (is_fs_error(error, 'not_found') || is_fs_error(error, 'not_a_directory')) return null;
		throw error;
	}
};

/**
 * Computes the cache key for a repo at `repo_dir`: the git `HEAD` commit hash.
 *
 * Returns `null` (uncacheable — analysis still runs, caching is skipped) when
 * the dir is missing, or not a git repo, OR when the working tree is dirty. A dirty tree is
 * deliberately uncacheable: the commit hash doesn't capture uncommitted edits,
 * so a single `-dirty` key would serve a stale analysis across successive edits.
 * Skipping the cache while dirty guarantees fresh metadata; clean commits cache.
 *
 * A repo git can't read (a corrupt index, dubious ownership) or a stopped read is also
 * `null`: the status isn't known, so its analysis runs fresh, and one unreadable sibling
 * repo in a scan doesn't fail the scan.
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
 * Reads and validates the `.gro/library.json` cache at `cache_path`.
 *
 * Returns the cached `{library_json, package_json}` only when the file exists,
 * its stored `hash` matches `key`, and its `version` and
 * `svelte_docinfo_version` stamps match the current `LIBRARY_CACHE_VERSION`
 * and `SVELTE_DOCINFO_VERSION`. Returns `null` on every miss - absent, stale
 * (different `hash` or stamps), or unreadable/corrupt - signalling the caller
 * to re-analyze.
 *
 * @param fs_paths - opens the cache file, following its symlinks
 * @param cache_path - absolute path to the cache file
 * @param key - the expected cache key (a clean git commit hash)
 * @returns the cached result, or `null` on any miss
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
 * Writes `result` to the `.gro/library.json` cache at `cache_path`, keyed by
 * `key` and stamped with the current `LIBRARY_CACHE_VERSION` and
 * `SVELTE_DOCINFO_VERSION`, creating the parent directory as needed.
 *
 * Best effort: caching is optional, so write failures are logged as a warning
 * and swallowed rather than thrown.
 *
 * @param fs_paths - makes the cache's directory and writes the file, following their symlinks
 * @param cache_path - absolute path to the cache file
 * @param key - the cache key to store (a clean git commit hash)
 * @param result - the `{library_json, package_json}` to cache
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
 * Loads a repo's library metadata via `svelte-docinfo`, with a `.gro` cache
 * keyed by git hash.
 *
 * Analyzes `repo_dir` with `analyzeFromFiles` and combines the result with the
 * repo's `package.json` into a `LibraryJson`, returned alongside the full
 * `package.json`. Results are cached at `<repo_dir>/.gro/library.json` keyed by
 * the current git `HEAD`, so repeated loads at the same commit skip the
 * (potentially slow) analysis. A dirty working tree (or a non-git dir) is
 * uncacheable, so analysis re-runs on every load until the changes are
 * committed - see `library_cache_key`.
 *
 * Refuses to analyze a repo whose `tsconfig.json` extends `$app/tsconfig` but
 * that hasn't been synced (see `sveltekit_tsconfig_is_unsynced`): its analysis
 * would read external types as `any`. The check runs only on a cache miss - a
 * cache hit is served as written. `svelte-docinfo` logs to a child of `log`
 * labelled with the repo dir's name: its diagnostics as warnings and errors,
 * its progress at debug level.
 *
 * The repo's files are read through `fs_paths` by path, not beneath a handle on the repo,
 * so a `package.json`, `tsconfig.json`, or `.gro` symlinked from outside the repo is followed.
 *
 * @param deps - `fs_paths` reads the repo's files and the cache, from the caller's root,
 *   and `git` reads the commit and status of the repo for the cache key
 * @param repo_dir - absolute path to the repo to analyze
 * @returns the repo's `LibraryLoadResult` (`library_json` + full `package_json`)
 * @throws Error if the repo extends `$app/tsconfig` without
 *   `node_modules/$app/tsconfig.json` - install its dependencies if needed, then
 *   run `gro sync` in it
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

	// Try the cache first. A `null` key (not a git repo, or a dirty tree) is never cacheable.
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

	// Cache the result (best effort). Skip when there's no usable key, e.g. not a
	// git repo or a dirty working tree.
	if (key !== null) {
		await library_cache_write(fs_paths, cache_path, key, result, log);
	}

	return result;
};
