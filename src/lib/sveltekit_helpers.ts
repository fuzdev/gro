import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { PackageJson } from '@fuzdev/fuz_util/package_json.ts';
import type { Result } from '@fuzdev/fuz_util/result.ts';

import { has_forwarded_flag } from './forwarded_args.ts';
import {
	find_local_cli,
	spawn_cli,
	spawn_result_is_ok,
	to_spawn_result_message,
	type CliFinder
} from './cli.ts';
import {
	SVELTE_PACKAGE_CLI,
	SVELTE_PACKAGE_DEP_NAME,
	SVELTEKIT_CLI,
	SVELTEKIT_DEP_NAME,
	SVELTEKIT_ROUTE_META_DATA_PATH,
	SVELTEKIT_TSCONFIG_PATH,
	SVELTEKIT_TSCONFIG_SPECIFIER,
	TSCONFIG_FILENAME,
	LIB_PATH,
	NODE_MODULES_DIRNAME
} from './constants.ts';
import { package_json_has_dependency, package_json_load } from './package_json.ts';
import { TaskError } from './task_error.ts';
import type { FsPaths } from './fs_paths.ts';
import type { Spawn, SpawnProgram } from './spawn.ts';
import type { BuiltinProgramGrant } from './builtin_host.ts';
import { posix_join } from '@fuzdev/fuz_util/path.ts';

/**
 * Whether the project is a SvelteKit app, by `@sveltejs/kit` in the dependencies or dev dependencies
 * of its `package.json`. A peer dependency doesn't count, since a library that has one may have
 * no app to build.
 */
export const has_sveltekit_app = (
	package_json: PackageJson
): Result<object, { message: string }> => {
	if (!package_json_has_dependency(SVELTEKIT_DEP_NAME, package_json)) {
		return { ok: false, message: `no dependency found in package.json for ${SVELTEKIT_DEP_NAME}` };
	}
	return { ok: true };
};

/**
 * Whether the project is a SvelteKit app, as `has_sveltekit_app` detects one, reading its
 * `package.json` without the schema, as only the dependencies matter.
 * @throws `TaskError` - when `package.json` isn't valid JSON or holds no object
 * @throws `FsError` - when `package.json` is there but can't be read
 */
export const project_has_sveltekit_app = async (fs_paths: FsPaths): Promise<boolean> =>
	has_sveltekit_app(await package_json_load(fs_paths, undefined, undefined, false)).ok;

/**
 * Whether the project is a SvelteKit library: a SvelteKit app, as `has_sveltekit_app` detects one,
 * with `@sveltejs/package` in its dependencies or dev dependencies and a `src/lib` directory.
 */
export const has_sveltekit_library = async (
	fs_paths: FsPaths,
	package_json: PackageJson
): Promise<Result<object, { message: string }>> => {
	const has_sveltekit_app_result = has_sveltekit_app(package_json);
	if (!has_sveltekit_app_result.ok) {
		return has_sveltekit_app_result;
	}

	if (!package_json_has_dependency(SVELTE_PACKAGE_DEP_NAME, package_json)) {
		return {
			ok: false,
			message: `no dependency found in package.json for ${SVELTE_PACKAGE_DEP_NAME}`
		};
	}

	if (!(await path_exists(fs_paths, LIB_PATH))) {
		return { ok: false, message: `no SvelteKit lib directory found at ${LIB_PATH}` };
	}

	return { ok: true };
};

/**
 * The SvelteKit CLI's environment: `svelte-kit sync` loads the project's Vite config,
 * code whose environment Gro can't know.
 */
export const SVELTEKIT_PROGRAM_OPTIONS = { pass_env: 'all' } as const;

/**
 * The SvelteKit CLI's grant, the one each builtin with grants that syncs declares:
 * the project's own install, its whole environment as `SVELTEKIT_PROGRAM_OPTIONS` says,
 * and the tool directories `svelte-kit sync` writes, all of `.svelte-kit`, which `vite build` reads,
 * its generated tsconfig and types in `node_modules/$app`, and Vite's bundled config.
 */
export const SVELTEKIT_CLI_GRANT = {
	name: SVELTEKIT_CLI,
	local: true,
	pass_env: 'all',
	write: ['.svelte-kit', 'node_modules/$app', 'node_modules/.vite-temp']
} as const satisfies BuiltinProgramGrant;

/**
 * Runs `svelte-kit sync`. It doesn't check that the project uses SvelteKit
 * (`project_has_sveltekit_app`).
 * @throws `TaskError` - when the CLI isn't found or fails
 */
export const sveltekit_sync = async (finder: CliFinder): Promise<void> => {
	const found_sveltekit_cli = finder.find(SVELTEKIT_CLI);
	if (!found_sveltekit_cli) {
		throw new TaskError(
			`Failed to find SvelteKit CLI \`${SVELTEKIT_CLI}\`, do you need to run \`npm install\`?`
		);
	}
	await run_sveltekit_sync(found_sveltekit_cli);
};

const run_sveltekit_sync = async (found_sveltekit_cli: SpawnProgram): Promise<void> => {
	const result = await spawn_cli(found_sveltekit_cli, ['sync']);
	if (!spawn_result_is_ok(result)) {
		throw new TaskError(`\`${SVELTEKIT_CLI} sync\` failed: ${to_spawn_result_message(result)}`);
	}
};

/**
 * Runs `svelte-kit sync` for a SvelteKit app (`has_sveltekit_app`) that's missing either of two
 * files a sync writes: `SVELTEKIT_ROUTE_META_DATA_PATH`, and `SVELTEKIT_TSCONFIG_PATH`, which
 * reinstalling the dependencies wipes. A project without TypeScript syncs on every run, as its sync
 * doesn't write the first.
 *
 * When the CLI isn't found, it does nothing, so `gro sync --install` runs on a fresh clone, and
 * warns if the project has a `node_modules`, an install missing SvelteKit.
 * @throws `TaskError` - when the CLI fails, or `package.json` isn't valid JSON or holds no object
 * @throws `FsError` - such as when `package.json` is there but can't be read
 */
export const sveltekit_sync_if_obviously_needed = async (
	fs_paths: FsPaths,
	finder: CliFinder,
	log: Pick<Logger, 'warn'>
): Promise<void> => {
	if (
		(await path_exists(fs_paths, SVELTEKIT_ROUTE_META_DATA_PATH)) &&
		(await path_exists(fs_paths, SVELTEKIT_TSCONFIG_PATH))
	) {
		return;
	}
	if (!(await project_has_sveltekit_app(fs_paths))) return;
	const found_sveltekit_cli = finder.find(SVELTEKIT_CLI);
	if (found_sveltekit_cli) {
		await run_sveltekit_sync(found_sveltekit_cli);
	} else if (await path_exists(fs_paths, NODE_MODULES_DIRNAME)) {
		log.warn(
			`${SVELTEKIT_DEP_NAME} is declared but \`${SVELTEKIT_CLI}\` isn't in node_modules/.bin,` +
				" so SvelteKit's files weren't synced - run `npm i`"
		);
	}
};

/**
 * Whether the project in `dir` needs `svelte-kit sync`: its `tsconfig.json` extends SvelteKit's
 * `$app/tsconfig`, whose generated `node_modules/$app/tsconfig.json` is missing, because the project
 * was never synced or a reinstall wiped it. TypeScript doesn't fail on an unresolved `extends`,
 * so tools reading such a tsconfig silently run on default compiler options and read external
 * types as `any`.
 *
 * Only `dir`'s own `tsconfig.json` is checked, not configs it extends. A missing one gives `false`,
 * and so does one so broken that TypeScript's tolerant parser reads no `extends` in it.
 * @param dir - the project root, absolute or relative to the project of `fs_paths`
 * @throws `FsError` - when reading either file fails other than by its absence
 */
export const sveltekit_tsconfig_is_unsynced = async (
	fs_paths: FsPaths,
	dir: string
): Promise<boolean> => {
	const tsconfig = await fs_paths.open_path(posix_join(dir, TSCONFIG_FILENAME));
	const contents = await tsconfig.dir.read_text_if_exists(tsconfig.path);
	if (contents === null) return false;
	// lazy because this module loads on every `gro` invocation and few need TypeScript
	const { default: ts } = await import('typescript');
	const { config } = ts.parseConfigFileTextToJson(TSCONFIG_FILENAME, contents);
	const extended: unknown = config?.extends;
	const specifiers = Array.isArray(extended) ? extended : [extended];
	const extends_sveltekit = specifiers.some(
		(s) => s === SVELTEKIT_TSCONFIG_SPECIFIER || s === SVELTEKIT_TSCONFIG_SPECIFIER + '.json'
	);
	if (!extends_sveltekit) return false;
	return !(await path_exists(fs_paths, posix_join(dir, SVELTEKIT_TSCONFIG_PATH)));
};

/**
 * Options to the SvelteKit packaging CLI.
 * @see https://svelte.dev/docs/kit/packaging#options
 */
export interface SveltePackageOptions {
	/** Whether to watch the input directory and rebuild the package on a change. */
	watch?: boolean;
	/** Alias for `watch`. */
	w?: boolean;
	/**
	 * The input directory which contains all the files of the package.
	 * @default 'src/lib'
	 */
	input?: string;
	/** Alias for `input`. */
	i?: string;
	/**
	 * The output directory where the processed files are written to.
	 * The `exports` of the `package.json` should point to files in it, and `files` should include it.
	 * @default 'dist'
	 */
	output?: string;
	/** Alias for `output`. */
	o?: string;
	/**
	 * Whether to create type definitions (`.d.ts` files).
	 * @default true
	 */
	types?: boolean;
	/** Alias for `types`. */
	t?: boolean;
	/** The path to a tsconfig or jsconfig, by default the nearest one upward in the workspace. */
	tsconfig?: string;
}

export interface RunSveltePackageOptions {
	package_json: PackageJson;
	/**
	 * The options serialized as `svelte-package` flags, each dropped when the forwarded args name it.
	 */
	svelte_package_options?: SveltePackageOptions;
	/** The verbatim args forwarded to the CLI, from `to_forwarded_argv`. */
	forwarded_argv: Array<string>;
	log: Logger;
}

/**
 * Runs the project's own install of `svelte-package`, in `node_modules/.bin`.
 * @throws `TaskError` - when the project isn't a SvelteKit library (`has_sveltekit_library`),
 * the CLI isn't installed locally or is older than `SVELTE_PACKAGE_MAJOR_MIN`, or it fails
 */
export const run_svelte_package = async (
	fs_paths: FsPaths,
	spawn: Spawn,
	{ package_json, svelte_package_options, forwarded_argv, log }: RunSveltePackageOptions
): Promise<void> => {
	const has_sveltekit_library_result = await has_sveltekit_library(fs_paths, package_json);
	if (!has_sveltekit_library_result.ok) {
		throw new TaskError(
			'Failed to find SvelteKit library: ' + has_sveltekit_library_result.message
		);
	}
	// a local install only, with the whole environment, as the project's other SvelteKit CLIs have
	const found_svelte_package_cli = find_local_cli(spawn, SVELTE_PACKAGE_CLI, { pass_env: 'all' });
	if (!found_svelte_package_cli) {
		throw new TaskError(
			`Failed to find SvelteKit packaging CLI \`${SVELTE_PACKAGE_CLI}\`, do you need to run \`npm install\`?`
		);
	}
	await assert_svelte_package_version(fs_paths);
	const serialized_args = [
		...serialize_svelte_package_options(svelte_package_options, forwarded_argv),
		...forwarded_argv
	];
	const result = await spawn_cli(found_svelte_package_cli, serialized_args, log);
	if (!spawn_result_is_ok(result)) {
		throw new TaskError(`\`${SVELTE_PACKAGE_CLI}\` failed: ${to_spawn_result_message(result)}`);
	}
};

/**
 * Refuses a `@sveltejs/package` that writes another layout than the `exports` Gro generates name,
 * or whose version can't be read: the older one exits 0, and every export names a missing file.
 */
const assert_svelte_package_version = async (fs_paths: FsPaths): Promise<void> => {
	const dir = posix_join(fs_paths.project.path, NODE_MODULES_DIRNAME, SVELTE_PACKAGE_DEP_NAME);
	const { version } = await package_json_load(fs_paths, dir, undefined, false);
	if (version && Number.parseInt(version, 10) >= SVELTE_PACKAGE_MAJOR_MIN) return;
	throw new TaskError(
		`Gro needs ${SVELTE_PACKAGE_DEP_NAME} ${SVELTE_PACKAGE_MAJOR_MIN} or later, and ` +
			(version ? `found ${version}` : "couldn't read the version of the installed one") +
			`: npm i -D ${SVELTE_PACKAGE_DEP_NAME}@latest`
	);
};

/** The first major of `@sveltejs/package` that writes `dist/src/` and `dist/types/`. */
const SVELTE_PACKAGE_MAJOR_MIN = 4;

/** The long names of the boolean short aliases in `SveltePackageOptions`. */
const SVELTE_PACKAGE_BOOLEAN_ALIASES: Record<string, string | undefined> = {
	w: 'watch',
	t: 'types'
};

/**
 * Serializes the configured `svelte-package` options by their spelling,
 * a `false` boolean as `--no-x` with a short alias's long name,
 * as `svelte-package` negates only long names (`--no-watch`, not `--no-w`),
 * dropping each option that the verbatim `forwarded_argv` names, which overrides it.
 * @returns the args for the configured options, to precede `forwarded_argv`
 */
const serialize_svelte_package_options = (
	options: SveltePackageOptions | undefined,
	forwarded_argv: Array<string>
): Array<string> => {
	const serialized: Array<string> = [];
	if (!options) return serialized;
	for (const [key, value] of Object.entries(options)) {
		if (value === undefined || has_forwarded_flag(forwarded_argv, key)) continue;
		if (value === false) {
			serialized.push('--no-' + (SVELTE_PACKAGE_BOOLEAN_ALIASES[key] ?? key));
			continue;
		}
		const name = (key.length === 1 ? '-' : '--') + key;
		if (value === true) serialized.push(name);
		else serialized.push(name, String(value));
	}
	return serialized;
};

/** Whether anything is at an absolute or project-relative path, following symlinks. */
const path_exists = async (fs_paths: FsPaths, path: string): Promise<boolean> => {
	const opened = await fs_paths.open_path(path);
	return opened.dir.exists(opened.path);
};
