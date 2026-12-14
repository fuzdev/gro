import { strip_end } from '@fuzdev/fuz_util/string.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { st } from '@fuzdev/fuz_util/print.ts';
import { to_error_message } from '@fuzdev/fuz_util/error.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import type { PackageJson, PackageJsonExports } from '@fuzdev/fuz_util/package_json.ts';

import {
	PACKAGE_JSON_FILENAME,
	SVELTEKIT_DIST_DIRNAME,
	TS_MATCHER,
	JS_MATCHER,
	SVELTE_MATCHER,
	JSON_MATCHER,
	CSS_MATCHER,
	LIB_PATH
} from './constants.ts';
import { has_sveltekit_library } from './sveltekit_helpers.ts';
import { posix_join } from '@fuzdev/fuz_util/path.ts';
import { is_fs_error } from './fs_error.ts';
import type { FsPaths } from './fs_paths.ts';
import { print_path } from './paths.ts';
import { TaskError } from './task_error.ts';

export type PackageJsonMapper = (
	package_json: PackageJson
) => PackageJson | null | Promise<PackageJson | null>;

export const PACKAGE_JSON_EMPTY: PackageJson = { name: '', version: '' };

/**
 * Matches a GitHub repo URL, capturing its owner and repo name.
 */
export const GITHUB_REPO_MATCHER = /.+github.com\/(.+)\/(.+)/;

/**
 * Loads the `package.json` in `dir`, or `PACKAGE_JSON_EMPTY` when there is none.
 * Without `parse`, one that can't be read, isn't JSON, or holds no object is empty too.
 * @param fs_paths - opens `dir`'s `package.json`
 * @param dir - absolute, or relative to the project; defaults to the project of `fs_paths`
 * @param cache - keyed by `dir` as given
 * @param parse - whether to validate it against the `PackageJson` schema, and fail on one that
 * can't be read, so a broken `package.json` never passes for a project with none
 * @param log - logs a failure to load that `parse` being `false` reads as empty
 * @throws `TaskError` - when `parse` and the file isn't valid JSON or fails the schema
 * @throws `FsError` - when `parse` and a file that's there can't be read
 */
export const package_json_load = async (
	fs_paths: FsPaths,
	dir: string = fs_paths.project.path,
	cache?: Record<string, PackageJson>,
	parse = true, // TODO pass `false` here in more places, especially anything perf-sensitive like work on startup
	log?: Logger
): Promise<PackageJson> => {
	let package_json: PackageJson;
	if (cache && dir in cache) {
		return cache[dir]!;
	}
	try {
		package_json = parse_json_contents(
			fs_paths,
			dir,
			await package_json_load_contents(fs_paths, dir)
		) as PackageJson;
	} catch (error) {
		if (is_fs_error(error, 'not_found')) return PACKAGE_JSON_EMPTY;
		if (parse) throw error;
		log?.error(st('yellow', `Failed to load ${print_package_json_path(fs_paths, dir)}`), error);
		return PACKAGE_JSON_EMPTY;
	}
	if (parse) {
		package_json = await parse_package_json_from(
			print_package_json_path(fs_paths, dir),
			package_json
		);
	} else if (typeof package_json !== 'object' || package_json === null) {
		return PACKAGE_JSON_EMPTY; // valid JSON that callers still read fields from
	}
	if (cache) {
		cache[dir] = package_json;
	}
	return package_json;
};

/**
 * What `package_json_sync` found, for its caller to report.
 */
export interface PackageJsonSyncResult {
	/**
	 * The updated `package.json` when it changed, otherwise the one the sync loaded,
	 * on which it sets a library's regenerated `exports` before mapping, so when
	 * `map_package_json` returns `null` this holds those `exports`, though nothing writes them.
	 */
	package_json: PackageJson | null;
	/**
	 * Whether the file's contents differ from what the sync makes of it.
	 */
	changed: boolean;
	/**
	 * Whether the `exports` differ, so a change with this `false` is to other fields or formatting.
	 */
	exports_changed: boolean;
}

/**
 * Updates the `exports` of a SvelteKit library's `package.json` from the files in its lib directory,
 * then applies `map_package_json`, writing only when the contents change.
 * The caller reports the outcome, since only it knows whether anything was written.
 * @param fs_paths - opens `package.json`, the lib directory, and the directories the paths name
 * @param map_package_json - maps the updated `package.json`, or returns `null` to leave it unchanged
 * @param write - when `false`, reports whether it would change without writing
 * @param dir - the directory holding `package.json`, absolute or relative to the project;
 * defaults to the project of `fs_paths`
 * @param exports_dir - the directory whose files become the `exports`, relative to the project
 * (not to `dir`), defaults to `LIB_PATH`; the library check also reads the project's lib directory
 * @throws `TaskError` - when `package.json` isn't valid JSON or fails the schema
 */
export const package_json_sync = async (
	fs_paths: FsPaths,
	map_package_json: PackageJsonMapper,
	write = true,
	dir: string = fs_paths.project.path,
	exports_dir?: string
): Promise<PackageJsonSyncResult> => {
	let original_exports: string | undefined;
	const updated = await package_json_update(
		fs_paths,
		async (package_json, original_json) => {
			// the file's own, since the schema reads some, like `{}`, as none
			original_exports = JSON.stringify((original_json as { exports?: unknown }).exports);
			if ((await has_sveltekit_library(fs_paths, package_json)).ok) {
				const exported_files = await fs_paths.search_path(exports_dir ?? LIB_PATH);
				package_json.exports = package_json_to_exports(exported_files.map((f) => f.path));
			}
			const mapped = await map_package_json(package_json);
			return mapped
				? parse_package_json_from(
						"the config's `map_package_json` returned a package.json that",
						mapped
					)
				: mapped;
		},
		dir,
		write
	);
	return {
		...updated,
		exports_changed:
			updated.changed && JSON.stringify(updated.package_json?.exports) !== original_exports
	};
};

/**
 * The Gro that's running, as the composition root finds it and passes it down,
 * so nothing imports Gro's `package.json`, and beside the Node-only bootstrap and loader,
 * only the Node root's `internal/node_platform.ts` reads its own module's URL, to find Gro.
 */
export interface GroPackage {
	/**
	 * The `version` of Gro's `package.json`, `''` when it has none.
	 */
	readonly version: string;
	/**
	 * Gro's package directory, absolute with a trailing slash,
	 * `null` when the running Gro isn't a directory on disk.
	 */
	readonly dir: string | null;
}

/**
 * Reads the text of the `package.json` in `dir`.
 * @param fs_paths - opens the file
 * @param dir - absolute, or relative to the project
 * @throws `FsError` - when the file can't be read
 */
// TODO probably make this nullable and make callers handle failures
const package_json_load_contents = async (fs_paths: FsPaths, dir: string): Promise<string> => {
	const opened = await fs_paths.open_path(posix_join(dir, PACKAGE_JSON_FILENAME));
	return opened.dir.read_text(opened.path);
};

/**
 * Parses `contents`, the text of the `package.json` in `dir`, as JSON, without the schema.
 * @throws `TaskError` - when it isn't valid JSON, naming the file
 */
const parse_json_contents = (fs_paths: FsPaths, dir: string, contents: string): unknown => {
	try {
		return JSON.parse(contents);
	} catch (error) {
		throw new TaskError(
			`${print_package_json_path(fs_paths, dir)} isn't valid JSON: ${to_error_message(error)}`,
			{ cause: error }
		);
	}
};

/**
 * Writes the `package.json` in `dir`.
 * @param fs_paths - opens the file
 * @param serialized_package_json - the file's contents, as `package_json_serialize` makes them
 * @param dir - absolute, or relative to the project; defaults to the project of `fs_paths`
 */
export const package_json_write = async (
	fs_paths: FsPaths,
	serialized_package_json: string,
	dir: string = fs_paths.project.path
): Promise<void> => {
	const opened = await fs_paths.open_path(posix_join(dir, PACKAGE_JSON_FILENAME));
	await opened.dir.write(opened.path, serialized_package_json);
};

/**
 * Serializes a `package.json` as its file's contents, validating it against the `PackageJson` schema
 * and keeping the order of its keys.
 * Async because the schema's module loads on first use, so a command that never validates
 * a `package.json` doesn't load it.
 * @param package_json - the object to serialize
 * @returns the file's contents, indented by two spaces with a trailing newline
 * @throws `Error` - when `package_json` fails the schema, listing every issue
 */
export const package_json_serialize = async (package_json: PackageJson): Promise<string> =>
	JSON.stringify(await parse_package_json(package_json), null, 2) + '\n';

/**
 * Updates the `package.json` in `dir`. Writes to the filesystem only when contents change.
 * @param fs_paths - opens the file
 * @param update - maps the loaded `package.json`, or returns `null` to leave it unchanged;
 * its second argument is the file's JSON as read, before the schema parsed it,
 * which shares its nested objects with the first, so mutating one in place,
 * like `package_json.exports['.']`, changes the other too
 * @param dir - absolute, or relative to the project; defaults to the project of `fs_paths`
 * @param write - when `false`, reports whether it would change without writing
 * @throws `TaskError` - when `package.json` isn't valid JSON or fails the schema
 */
export const package_json_update = async (
	fs_paths: FsPaths,
	update: (
		package_json: PackageJson,
		original_json: unknown
	) => PackageJson | null | Promise<PackageJson | null>,
	dir: string = fs_paths.project.path,
	write = true
): Promise<{ package_json: PackageJson | null; changed: boolean }> => {
	const original_contents = await package_json_load_contents(fs_paths, dir);
	const original_json = parse_json_contents(fs_paths, dir, original_contents);
	const original = await parse_package_json_from(
		print_package_json_path(fs_paths, dir),
		original_json
	);
	const updated = await update(original, original_json);
	if (updated === null) {
		return { package_json: original, changed: false };
	}
	const updated_contents = await package_json_serialize(updated);
	if (updated_contents === original_contents) {
		return { package_json: original, changed: false };
	}
	if (write) await package_json_write(fs_paths, updated_contents, dir);
	return { package_json: updated, changed: true };
};

const is_index = (path: string): boolean => path === 'index.ts' || path === 'index.js';

/**
 * The `internal/` convention: modules under an `internal/` directory ship in
 * dist so public modules can import them, but they're not part of the public
 * surface. Each internal directory gets a `"./<dir>/internal/*": null` exports
 * entry blocking consumer imports (Node's explicit-exclusion form: the null
 * key best-matches the directory's subpaths ahead of the broader wildcards;
 * exports keys allow a single `*`, hence one key per directory rather than an
 * any-depth pattern). Tooling honors the same signal: `svelte-docinfo` skips
 * null-blocked subpaths during exports discovery and excludes `internal/`
 * directories from analysis at any depth by default.
 *
 * Returns the blocking key for the path's outermost `internal` directory
 * segment (which covers any nested ones), or `null` for a public path; a
 * file merely *named* `internal` is public.
 */
const internal_export_key = (path: string): string | null => {
	const segments = path.split('/');
	const index = segments.indexOf('internal');
	if (index === -1 || index === segments.length - 1) return null;
	return './' + segments.slice(0, index + 1).join('/') + '/*';
};

/**
 * The `exports` of a SvelteKit library whose exported directory holds `paths`.
 * Every value is a fixed shape the schema accepts, so this doesn't validate;
 * `package_json_sync` validates the whole `package.json` that holds them.
 * @param paths - the files of the exported directory, relative to it
 */
export const package_json_to_exports = (paths: Array<string>): PackageJsonExports => {
	// wildcard flags come from the public files only, as internal files can't
	// justify a wildcard whose internal subpaths the null keys then block
	const internal_keys: Set<string> = new Set();
	const public_paths: Array<string> = [];
	for (const path of paths) {
		const internal_key = internal_export_key(path);
		if (internal_key === null) {
			public_paths.push(path);
		} else {
			internal_keys.add(internal_key);
		}
	}
	const has_index = public_paths.some(is_index);
	const has_js = public_paths.some((p) => TS_MATCHER.test(p) || JS_MATCHER.test(p));
	const has_svelte = public_paths.some((p) => SVELTE_MATCHER.test(p));
	const has_json = public_paths.some((p) => JSON_MATCHER.test(p));
	const has_css = public_paths.some((p) => CSS_MATCHER.test(p));

	const exports: PackageJsonExports = {
		'./package.json': './package.json'
	};

	for (const internal_key of [...internal_keys].sort()) {
		exports[internal_key] = null;
	}

	if (has_index) {
		exports['.'] = {
			types: IMPORT_PREFIX + 'index.d.ts',
			default: IMPORT_PREFIX + 'index.js'
		};
	}

	if (has_js) {
		exports['./*.js'] = {
			types: IMPORT_PREFIX + '*.d.ts',
			default: IMPORT_PREFIX + '*.js'
		};
		exports['./*.ts'] = {
			types: IMPORT_PREFIX + '*.d.ts',
			default: IMPORT_PREFIX + '*.js'
		};
	}

	if (has_svelte) {
		exports['./*.svelte'] = {
			types: IMPORT_PREFIX + '*.svelte.d.ts',
			svelte: IMPORT_PREFIX + '*.svelte',
			default: IMPORT_PREFIX + '*.svelte'
		};
	}

	if (has_json) {
		exports['./*.json'] = {
			types: IMPORT_PREFIX + '*.json.d.ts',
			default: IMPORT_PREFIX + '*.json'
		};
	}

	if (has_css) {
		exports['./*.css'] = {
			default: IMPORT_PREFIX + '*.css'
		};
	}

	return exports;
};

const IMPORT_PREFIX = './' + SVELTEKIT_DIST_DIRNAME + '/';

export const package_json_parse_repo_url = (
	package_json: PackageJson
): { owner: string; repo: string } | undefined => {
	const { repository } = package_json;
	const repo_url = repository
		? typeof repository === 'string'
			? repository
			: repository.url
		: undefined;
	if (!repo_url) {
		return;
	}
	const parsed_repo_url = GITHUB_REPO_MATCHER.exec(strip_end(strip_end(repo_url, '/'), '.git'));
	if (!parsed_repo_url) {
		return;
	}
	const [, owner, repo] = parsed_repo_url;
	return { owner: owner!, repo: repo! };
};

// the `package.json` in `dir` for display, relative to the project
const print_package_json_path = (fs_paths: FsPaths, dir: string): string =>
	print_path(posix_join(dir, PACKAGE_JSON_FILENAME), fs_paths.project.path);

/**
 * Parses a `package.json` value, preserving the order of its keys, refusing one that fails
 * the schema as the mistake of whatever `source` names.
 * @param source - what the value came from, printed before "fails the package.json schema"
 * @throws `TaskError` - when `value` fails the schema
 */
const parse_package_json_from = async (source: string, value: unknown): Promise<PackageJson> => {
	const parsed = s.parse(await import_package_json_schema(), value);
	if (!parsed.ok) {
		const error = new s.SchemaError(parsed.issues);
		throw new TaskError(`${source} fails the package.json schema:\n${error.message}`, {
			cause: error
		});
	}
	return to_original_key_order(parsed.value, value);
};

/**
 * Parses a `PackageJson` object but preserves the order of the original keys.
 */
const parse_package_json = async (value: any): Promise<PackageJson> =>
	to_original_key_order(
		parse_or_throw_formatted_error(
			PACKAGE_JSON_FILENAME,
			await import_package_json_schema(),
			value
		),
		value
	);

// the schema's module, loaded on first use: most commands read a `package.json` without validating it
const import_package_json_schema = async (): Promise<typeof PackageJson> =>
	(await import('@fuzdev/fuz_util/package_json.ts')).PackageJson;

// `parsed` with its keys in the order `value`, what it was parsed from, has them
const to_original_key_order = (parsed: PackageJson, value: any): PackageJson => {
	const keys = Object.keys(value);
	return Object.fromEntries(
		Object.entries(parsed).sort(([a], [b]) => keys.indexOf(a) - keys.indexOf(b))
	) as any;
};

const parse_or_throw_formatted_error = <T extends s.AnySchema>(
	name: string,
	schema: T,
	value: unknown
): s.Infer<T> => {
	const parsed = s.parse(schema, value);
	if (!parsed.ok) {
		let msg = st('red', `Failed to parse ${name}:\n`);
		for (const issue of parsed.issues) {
			msg += st('red', `\n\t${s.format_issue(issue)}\n`);
		}
		throw Error(msg);
	}
	return parsed.value;
};

/**
 * Whether `dep_name` is a direct dependency, in `dependencies` or `devDependencies`.
 * A `peerDependencies` entry doesn't count, since a peer dep declares what a package
 * works alongside - a plugin package peered on `@sveltejs/kit` isn't itself a SvelteKit app.
 */
export const package_json_has_dependency = (dep_name: string, package_json: PackageJson): boolean =>
	!!package_json.devDependencies?.[dep_name] || !!package_json.dependencies?.[dep_name];

/**
 * Whether the project's `package.json` declares `dep_name` as a direct dependency,
 * the rule a builtin follows before running a tool, so what runs is what `package.json` names.
 * Peer deps don't count - a package peered on a tool is built to work with one,
 * which says nothing about whether the package runs the tool on itself.
 * Read without the schema, as only its dependencies matter, and one that can't be read declares nothing.
 * @param fs_paths - reads the project's `package.json`
 * @param dep_name - the package name, like `vitest` or `eslint`
 * @param log - reports a `package.json` that exists but can't be read or parsed; with none, stays silent
 * @returns whether the project declares `dep_name`
 */
export const project_has_dependency = async (
	fs_paths: FsPaths,
	dep_name: string,
	log?: Logger
): Promise<boolean> =>
	package_json_has_dependency(
		dep_name,
		await package_json_load(fs_paths, undefined, undefined, false, log)
	);

export interface PackageJsonDep {
	name: string;
	version: string;
}

export const package_json_extract_dependencies = (
	package_json: PackageJson
): Array<PackageJsonDep> => {
	const deps_by_name: Map<string, PackageJsonDep> = new Map();
	// Earlier versions override later ones, so peer deps goes last.
	const add_deps = (deps: Record<string, string> | undefined) => {
		if (!deps) return;
		for (const [name, version] of Object.entries(deps)) {
			if (!deps_by_name.has(name)) {
				deps_by_name.set(name, { name, version });
			}
		}
	};
	add_deps(package_json.dependencies);
	add_deps(package_json.devDependencies);
	add_deps(package_json.peerDependencies);
	return Array.from(deps_by_name.values());
};
