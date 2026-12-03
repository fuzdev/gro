import { identity } from '@fuzdev/fuz_util/function.ts';
import { posix_join, posix_resolve, to_file_url, type PathFilter } from '@fuzdev/fuz_util/path.ts';

import { hash } from './blake3.ts';
import type { FsPaths } from './fs_paths.ts';
import type { ImportModule } from './modules.ts';
import { TaskError } from './task_error.ts';
import { print_path } from './paths.ts';
import {
	GRO_CONFIG_FILENAME,
	NODE_MODULES_DIRNAME,
	SOURCE_DIR,
	SVELTEKIT_BUILD_DIRNAME,
	SVELTEKIT_DIST_DIRNAME
} from './constants.ts';
import create_default_config from './gro.config.default.ts';
import type { PluginsCreateConfig } from './plugin.ts';
import type { PackageJsonMapper } from './package_json.ts';
import type { WatchOptions } from './module_graph.ts';

/**
 * BLAKE3 hash of empty string, used for configs without `build_cache_config`.
 * This ensures consistent cache behavior when no custom config is provided.
 */
export const EMPTY_BUILD_CACHE_CONFIG_HASH =
	'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

/**
 * The config that users can extend via `gro.config.ts`.
 * This is exposed to users in places like tasks and genfiles.
 * @see https://github.com/fuzdev/gro/blob/main/src/docs/config.md
 */
export interface GroConfig extends RawGroConfig {
	/**
	 * @see https://github.com/fuzdev/gro/blob/main/src/docs/plugin.md
	 */
	plugins: PluginsCreateConfig;
	/**
	 * Maps the project's `package.json` before writing it to the filesystem.
	 * The `package_json` argument may be mutated, but the return value is what's used by the caller.
	 * Returning `null` is a no-op for the caller.
	 */
	map_package_json: PackageJsonMapper | null;
	/**
	 * When searching the filesystem for tasks, genfiles, and files to format,
	 * directories and files are included if they pass all of these filters.
	 * Each filter gets the path relative to the project root, like `src/lib/foo.ts`,
	 * whichever directory a search starts in, so the directories above the root
	 * never exclude anything; a path outside the root gets its absolute id.
	 */
	search_filters: Array<PathFilter>;
	/**
	 * Resolves the user's `build_cache_config` from `gro.config.ts` and returns its BLAKE3 hash
	 * as deterministic JSON, the hash of an empty string when none was provided.
	 * Gro calls it only in a build, once, before its plugins run,
	 * so a function form runs on no other command.
	 * The first call's promise is kept, so every later call in the run gets the same hash
	 * and the function runs at most once.
	 * Config normalization holds the raw value only in this closure, dropping it from the config.
	 * @see `RawGroConfig.build_cache_config`
	 */
	load_build_cache_config_hash: () => Promise<string>;
	/**
	 * What the task context's `graph` watches.
	 * Defaults to `src/` with no filter.
	 * Its `dir` may be relative to the project root until the config is cooked
	 * (`cook_gro_config`), as in `create_empty_gro_config`'s, and is absolute after,
	 * as in the config tasks, genfiles, plugins, and a `CreateGroConfig` function get.
	 */
	watch: WatchOptions;
}

/**
 * The relaxed variant of `GroConfig` that users can provide via `gro.config.ts`.
 * Superset of `GroConfig`.
 * @see https://github.com/fuzdev/gro/blob/main/src/docs/config.md
 */
export interface RawGroConfig {
	plugins?: PluginsCreateConfig;
	map_package_json?: PackageJsonMapper | null;
	search_filters?: PathFilter | Array<PathFilter> | null;
	/**
	 * Optional object defining custom build inputs for cache invalidation.
	 * A build hashes this value for its cache key, to detect
	 * when it needs to regenerate outputs due to non-source changes.
	 *
	 * Use cases:
	 * - Environment variables baked into build: `{api_url: env.get('PUBLIC_API_URL')}`,
	 *   with `env` from the env host module, `@fuzdev/gro/env.ts`
	 * - External data files: `{data: fs.project.read_text_sync('data.json')}`,
	 *   with `fs` from the fs host module, `@fuzdev/gro/fs.ts`
	 * - Build feature flags: `{enable_analytics: true}`
	 *
	 * Can be a static object or an async function that returns an object.
	 * A function runs only during a build, once per build.
	 * A static object's expressions evaluate when the config module loads, on every command.
	 *
	 * Gro stores only an unkeyed hash of the value in `.gro/build.json` and never logs the raw value.
	 * The hash hides only high-entropy values: when every value in the object is short or
	 * guessable, such as flags and known URLs, hashing candidates recovers them.
	 * The process still holds the raw values it read, as in `process.env`.
	 */
	build_cache_config?:
		Record<string, unknown> | (() => Record<string, unknown> | Promise<Record<string, unknown>>);
	/**
	 * What the task context's `graph` watches, each field defaulting separately;
	 * a relative `dir` resolves against the project root.
	 */
	watch?: Partial<WatchOptions>;
}

export type CreateGroConfig = (base_config: GroConfig) => RawGroConfig | Promise<RawGroConfig>;

/**
 * The config with every option at its empty value,
 * a plain declaration that reads nothing of the process:
 * `watch.dir` is the relative `src/`, which `cook_gro_config` resolves against the project root.
 */
export const create_empty_gro_config = (): GroConfig => ({
	plugins: () => [],
	map_package_json: identity,
	search_filters: [(id) => !SEARCH_EXCLUDER_DEFAULT.test(id)],
	load_build_cache_config_hash: () => Promise.resolve(EMPTY_BUILD_CACHE_CONFIG_HASH),
	watch: { dir: SOURCE_DIR, filter: null }
});

/**
 * The regexp used by default to exclude directories and files
 * when searching the filesystem for tasks and genfiles,
 * tested against paths relative to the project root.
 * Customize via `search_filters` in the `GroConfig`.
 * See the test cases for the exact behavior.
 */
export const SEARCH_EXCLUDER_DEFAULT = new RegExp(
	`(${
		'(^|/)\\.[^/]+' + // exclude all `.`-prefixed directories
		`|(^|/)${NODE_MODULES_DIRNAME}` +
		`|(^|/)${SVELTEKIT_BUILD_DIRNAME}` + // exclude the SvelteKit build directory
		`|(^|/)${SVELTEKIT_DIST_DIRNAME}` // exclude the SvelteKit dist directory
	})($|/)`,
	'u'
);

/**
 * Transforms a `RawGroConfig` to the more strict `GroConfig`.
 * This allows users to provide a more relaxed config.
 * Moves the `build_cache_config` into `load_build_cache_config_hash`, without calling or hashing it,
 * and drops the raw value from the config.
 * @param root - the absolute project root a relative `watch.dir` resolves against
 */
export const cook_gro_config = (raw_config: RawGroConfig, root: string): GroConfig => {
	const empty_config = create_empty_gro_config();

	// All of the raw config properties are optional,
	// so fall back to the empty values when `undefined`.
	const {
		plugins = empty_config.plugins,
		map_package_json = empty_config.map_package_json,
		search_filters = empty_config.search_filters,
		build_cache_config,
		watch
	} = raw_config;

	// the raw value lives on only in the closure, so it isn't passed around with the config
	const load_build_cache_config_hash = build_cache_config
		? to_build_cache_config_hash_loader(build_cache_config)
		: empty_config.load_build_cache_config_hash;

	// `delete` drops the reference, it doesn't scrub memory
	delete (raw_config as any).build_cache_config;

	return {
		plugins,
		map_package_json,
		search_filters: Array.isArray(search_filters)
			? search_filters
			: search_filters
				? [search_filters]
				: [],
		load_build_cache_config_hash,
		watch: {
			dir: posix_resolve(root, watch?.dir ?? empty_config.watch.dir),
			filter: watch?.filter ?? empty_config.watch.filter
		}
	};
};

/**
 * A memoized `load_build_cache_config_hash` over `build_cache_config`:
 * the first call resolves and hashes it, and every call returns that one promise,
 * a rejection included.
 */
const to_build_cache_config_hash_loader = (
	build_cache_config: NonNullable<RawGroConfig['build_cache_config']>
): (() => Promise<string>) => {
	let hashed: Promise<string> | undefined;
	return () => (hashed ??= hash_build_cache_config(build_cache_config));
};

const hash_build_cache_config = async (
	build_cache_config: NonNullable<RawGroConfig['build_cache_config']>
): Promise<string> => {
	const resolved =
		typeof build_cache_config === 'function' ? await build_cache_config() : build_cache_config;
	// imported here, so a command that hashes no `build_cache_config` loads none of them
	const [{ json_stringify_deterministic }, { to_bytes }, { to_hex }] = await Promise.all([
		import('@fuzdev/fuz_util/json.ts'),
		import('@fuzdev/fuz_util/bytes.ts'),
		import('@fuzdev/fuz_util/hex.ts')
	]);
	// the JSON with deterministic key ordering,
	// hashed through the blake3 host module, the native hash on the runtime
	return to_hex(hash(to_bytes(json_stringify_deterministic(resolved))));
};

export interface GroConfigModule {
	readonly default: RawGroConfig | CreateGroConfig;
}

/**
 * Loads the project's `gro.config.ts`, or the default config when there's none.
 * @param fs_paths - checks for the config file
 * @param import_module - loads the config file
 * @param dir - the directory holding `gro.config.ts`, defaults to the project of `fs_paths`
 * @throws `TaskError` - when loading the config fails on a module missing from the project's
 * own `dist/`, as for a config that imports its own package by name before a build,
 * naming the fix, and when its default export isn't a config object or a function,
 * or the function returns no config object, naming the config file
 */
export const load_gro_config = async (
	fs_paths: FsPaths,
	import_module: ImportModule,
	dir: string = fs_paths.project.path
): Promise<GroConfig> => {
	const root = fs_paths.project.path;
	const default_config = cook_gro_config(
		await create_default_config(create_empty_gro_config()),
		root
	);

	const config_path = posix_join(dir, GRO_CONFIG_FILENAME);
	const config_file = await fs_paths.open_path(config_path);
	if (!(await config_file.dir.exists(config_file.path))) {
		// No user config file found, so return the default.
		return default_config;
	}

	// Import the user's `gro.config.ts`.
	let config_module;
	try {
		config_module = await import_module(config_path);
	} catch (error) {
		const missing = to_missing_dist_module(error, root);
		if (missing === null) throw error;
		throw new TaskError(
			`\`${GRO_CONFIG_FILENAME}\` reaches \`${missing}\`, which is missing, ` +
				`since Node resolves a project's imports of its own package by name to its \`${SVELTEKIT_DIST_DIRNAME}/\`. ` +
				`Build the project first, like \`npm run bootstrap\` in Gro's checkout.`,
			{ cause: error }
		);
	}

	validate_gro_config_module(config_module, config_path, root);

	if (typeof config_module.default !== 'function') {
		return cook_gro_config(config_module.default, root);
	}
	const created: unknown = await config_module.default(default_config);
	if (!is_config_object(created)) {
		throw new TaskError(
			`${print_path(config_path, root)}'s default export returned ${describe_value(created)}, ` +
				'expected a config object'
		);
	}
	return cook_gro_config(created, root);
};

/**
 * The path, relative to the project root, of a module missing from the project's own `dist/`
 * that `error` failed to find, as Node's not-found error names it by its `url`,
 * or `null` for any other failure, and for any value it can't read,
 * like a getter that throws or a `url` no decode reads, so the error is rethrown as it was.
 */
const to_missing_dist_module = (error: unknown, root: string): string | null => {
	try {
		const { code, url } = (error ?? {}) as { code?: unknown; url?: unknown };
		if (code !== 'ERR_MODULE_NOT_FOUND' || typeof url !== 'string') return null;
		const root_url = to_file_url(posix_join(root, '/'));
		const dist_url = to_file_url(posix_join(root, SVELTEKIT_DIST_DIRNAME, '/'));
		return url.startsWith(dist_url) ? decodeURIComponent(url.slice(root_url.length)) : null;
	} catch {
		return null;
	}
};

/**
 * Asserts that a loaded `gro.config.ts` default-exports a config object or a function.
 * @param config_module - the module's namespace
 * @param config_path - the config file, absolute or relative to `root`
 * @param root - the absolute project root, which the refusal names the file relative to
 * @throws `TaskError` - when the default export is neither, naming the file
 */
export const validate_gro_config_module: (
	config_module: any,
	config_path: string,
	root: string
) => asserts config_module is GroConfigModule = (config_module, config_path, root) => {
	const config = config_module.default;
	if (!(typeof config === 'function' || is_config_object(config))) {
		throw new TaskError(
			`${print_path(config_path, root)}'s default export is ${describe_value(config)}, ` +
				'expected a config object or a function returning one'
		);
	}
};

const is_config_object = (value: unknown): value is RawGroConfig =>
	typeof value === 'object' && value !== null && !Array.isArray(value);

// what a refusal calls a value that isn't a config, naming no contents
const describe_value = (value: unknown): string =>
	value === undefined
		? 'undefined'
		: value === null
			? 'null'
			: Array.isArray(value)
				? 'an array'
				: `a ${typeof value}`;
