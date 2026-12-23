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

/** The BLAKE3 hash of the empty string, which stands for a config without `build_cache_config`. */
export const EMPTY_BUILD_CACHE_CONFIG_HASH =
	'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

/**
 * The project's config with every option filled in, as tasks, genfiles, and plugins get it.
 * @see https://github.com/fuzdev/gro/blob/main/src/docs/config.md
 */
export interface GroConfig extends RawGroConfig {
	/** @see https://github.com/fuzdev/gro/blob/main/src/docs/plugin.md */
	plugins: PluginsCreateConfig;
	/**
	 * Maps the project's `package.json` before writing it to the filesystem.
	 * It may mutate its argument, but only what it returns is used. `null`, returned or in place of
	 * the function, leaves the file as it is.
	 */
	map_package_json: PackageJsonMapper | null;
	/**
	 * When searching the filesystem for tasks, genfiles, and files to format,
	 * directories and files are included if they pass all of these filters.
	 * Each filter gets the path relative to the project root, like `src/lib/foo.ts`,
	 * whichever directory a search starts in, so the directories above the root
	 * never exclude anything. For a file outside the root it's relative to the directory searched
	 * (`to_search_filters_relative`).
	 */
	search_filters: Array<PathFilter>;
	/**
	 * Resolves the project's `RawGroConfig.build_cache_config` to the BLAKE3 hash of its
	 * deterministic JSON, `EMPTY_BUILD_CACHE_CONFIG_HASH` without one.
	 * The first call's promise is kept, a rejection included, so a function form runs at most once.
	 * The raw value stays in this closure, never on this config.
	 */
	load_build_cache_config_hash: () => Promise<string>;
	/**
	 * What the task context's `graph` watches, `src/` with no filter by default. Its `dir` is absolute
	 * once the config is cooked (`cook_gro_config`).
	 */
	watch: WatchOptions;
}

/**
 * The config a project exports from `gro.config.ts`, or returns from a `CreateGroConfig` function.
 * An option it leaves out takes its value from `create_empty_gro_config`, not from the default config.
 * @see https://github.com/fuzdev/gro/blob/main/src/docs/config.md
 */
export interface RawGroConfig {
	plugins?: PluginsCreateConfig;
	map_package_json?: PackageJsonMapper | null;
	/** With `null` nothing is filtered, so a search enters `node_modules` too. */
	search_filters?: PathFilter | Array<PathFilter> | null;
	/**
	 * Inputs to the build that git doesn't track. A build hashes this value into its cache key,
	 * so a change to it causes a fresh build:
	 *
	 * - Environment variables baked into build: `{api_url: env.get('PUBLIC_API_URL')}`,
	 *   with `env` from the env host module, `@fuzdev/gro/env.ts`
	 * - External data files: `{data: fs.project.read_text_sync('data.json')}`,
	 *   with `fs` from the fs host module, `@fuzdev/gro/fs.ts`
	 * - Build feature flags: `{enable_analytics: true}`
	 *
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
 * The config with every option at its empty value: no plugins, a `map_package_json` that
 * returns its argument, and the default `search_filters` (`SEARCH_EXCLUDER_DEFAULT`) and `watch`.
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
 * What `GroConfig.search_filters` excludes by default: files and directories at any depth whose name
 * begins with `.`, or is `node_modules`, `build`, or `dist`.
 */
export const SEARCH_EXCLUDER_DEFAULT = new RegExp(
	`(${
		'(^|/)\\.[^/]+' + // names that begin with `.`
		`|(^|/)${NODE_MODULES_DIRNAME}` +
		`|(^|/)${SVELTEKIT_BUILD_DIRNAME}` + // the name SvelteKit's build directory has
		`|(^|/)${SVELTEKIT_DIST_DIRNAME}` // the name SvelteKit's dist directory has
	})($|/)`,
	'u'
);

/**
 * Normalizes a `RawGroConfig` to a `GroConfig`, filling in what it leaves out from
 * `create_empty_gro_config`. A `build_cache_config` is neither called nor hashed yet
 * (`GroConfig.load_build_cache_config_hash`).
 * @param root - the absolute project root a relative `watch.dir` resolves against
 */
export const cook_gro_config = (raw_config: RawGroConfig, root: string): GroConfig => {
	const empty_config = create_empty_gro_config();

	const {
		plugins = empty_config.plugins,
		map_package_json = empty_config.map_package_json,
		search_filters = empty_config.search_filters,
		build_cache_config,
		watch
	} = raw_config;

	const load_build_cache_config_hash = build_cache_config
		? to_build_cache_config_hash_loader(build_cache_config)
		: empty_config.load_build_cache_config_hash;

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
 * What importing the config throws is rethrown, except for a module missing from `dist/`.
 * @param dir - the directory holding `gro.config.ts`, defaults to the project of `fs_paths`
 * @throws `TaskError` - on Node, when the config needs a module missing from the project's own
 * `dist/`, as one that imports its own package by name does before a build
 * @throws `TaskError` - when its default export isn't a config object or a function,
 * or the function doesn't return a config object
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
		return default_config;
	}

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
 * @param config_path - the config file, absolute or relative to `root`
 * @param root - the absolute project root, which the error names the file relative to
 * @throws `TaskError` - when the default export is neither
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

/** What an error calls a value that isn't a config, naming no contents. */
const describe_value = (value: unknown): string =>
	value === undefined
		? 'undefined'
		: value === null
			? 'null'
			: Array.isArray(value)
				? 'an array'
				: `a ${typeof value}`;
