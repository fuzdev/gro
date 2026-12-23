/**
 * Reads a project's Svelte config through Vite, never from `svelte.config.js` directly,
 * with the same `resolveConfig` call as SvelteKit's `load_vite_config`, so it sees what SvelteKit
 * sees: the options passed to the `sveltekit()` plugin.
 *
 * It's always the project in the cwd, as with SvelteKit's own CLI. A project with no Vite config,
 * or one that configures no Svelte plugin, reads as having no Svelte config, so one that doesn't use
 * Vite works on the defaults. A Vite config that can't be resolved is an error, since falling back
 * would mean compiling against the wrong config in silence.
 *
 * Without SvelteKit, the options read are `vite-plugin-svelte`'s resolved ones, not the user's:
 * its own `css`, `dev`, and `hmr` are mixed into `compilerOptions`, for a production build. It deletes
 * `generate`, so Gro's server default holds, and what cares about `dev` sets it, as the loader does.
 *
 * The module has few dependencies, to avoid over-imports in the CLI, and imports Vite only to read
 * a config.
 *
 * @module
 */

import type { Config as SvelteConfig } from '@sveltejs/kit/vite';
import type { CompileOptions, ModuleCompileOptions, PreprocessorGroup } from 'svelte/compiler';
import { isAbsolute, join, relative } from 'node:path';
// on `node:fs`: a loader helper, reading the Svelte config through Vite, which runs only on Node
import { existsSync } from 'node:fs';
import { EMPTY_OBJECT } from '@fuzdev/fuz_util/object.ts';
import { Logger } from '@fuzdev/fuz_util/log.ts';

import { VITE_CONFIG_FILENAMES } from './constants.ts';

// SvelteKit deprecates `alias` and `files` but still applies them - Gro reads `files`,
// and warns about `alias`, which it doesn't support
/* eslint-disable @typescript-eslint/no-deprecated */

/**
 * The names of the Vite plugins that carry the resolved Svelte config, most specific first.
 * SvelteKit's `api.options` is its validated config, flat with its defaults filled in.
 * `vite-plugin-svelte`'s lack SvelteKit's options but have `compilerOptions` and `preprocess`,
 * so a plain Svelte project still gets its own.
 */
const CONFIG_PROVIDER_PLUGIN_NAMES = ['vite-plugin-sveltekit-setup', 'vite-plugin-svelte:config'];

const has_vite_config = (dir: string): boolean =>
	VITE_CONFIG_FILENAMES.some((filename) => existsSync(join(dir, filename)));

/**
 * Loads the Svelte config of the project in the cwd by resolving its Vite config.
 * Each call resolves it again (`load_default_svelte_config`).
 * @returns `null` if the project has no Vite config, or one that configures no Svelte plugin
 * @throws `Error` - when the project has a Vite config but Vite isn't installed, or the config fails
 * to resolve
 */
export const load_svelte_config = async (): Promise<SvelteConfig | null> => {
	const dir = process.cwd();
	if (!has_vite_config(dir)) return null;

	let vite;
	try {
		vite = await import('vite');
	} catch (err) {
		throw new Error(`Found a Vite config at ${dir} but failed to import Vite`, { cause: err });
	}

	let resolved;
	// `resolveConfig` writes `process.env.NODE_ENV` when it's unset, and reading the config is
	// not a decision about the process. Left alone, the `development` it writes is inherited by
	// the `vite build` that `gro build` spawns, which builds for production as if for dev.
	// The restore can't cover the await itself, but it bounds the window to this call.
	const node_env = process.env.NODE_ENV;
	try {
		// The same call SvelteKit's `load_vite_config` makes, so Gro reads the config SvelteKit
		// would read. No `root` or `configFile`, so Vite picks its own config the way it does everywhere
		// else; `logLevel` is Gro's, to keep config reads off the CLI's output.
		resolved = await vite.resolveConfig(
			{ logLevel: 'error' },
			'build',
			process.env.MODE ?? 'production'
		);
	} catch (err) {
		throw new Error(`Failed to resolve the Vite config at ${dir}`, { cause: err });
	} finally {
		if (node_env === undefined) {
			delete process.env.NODE_ENV;
		} else {
			process.env.NODE_ENV = node_env;
		}
	}

	for (const name of CONFIG_PROVIDER_PLUGIN_NAMES) {
		const options = resolved.plugins.find((p) => p.name === name)?.api?.options;
		if (options) return options as SvelteConfig;
	}

	return null;
};

/**
 * What Gro uses of a project's Svelte config, flattened, with the full config as `svelte_config`,
 * which is `null` for a project that has none.
 */
export interface ParsedSvelteConfig {
	svelte_config: SvelteConfig | null;
	/** SvelteKit's `paths.base`. */
	base_url: '' | `/${string}` | undefined;
	/** SvelteKit's `paths.assets`. */
	assets_url: '' | `http://${string}` | `https://${string}` | undefined;

	// TODO others, but maybe replace with a fuz_schema schema? https://svelte.dev/docs/kit/configuration
	/**
	 * SvelteKit's `files.routes`, relative to the project directory.
	 * @default 'src/routes'
	 */
	routes_path: string;
	/**
	 * SvelteKit's `files.src`, relative to the project directory.
	 * @default 'src'
	 */
	src_path: string;

	/** SvelteKit's `env.dir`, relative to the project directory. */
	env_dir: string | undefined;
	/** SvelteKit's `version.name`, exposed as `version` by the `$app/env` shim. */
	version_name: string | undefined;
	/** The config's `compilerOptions`, with `generate` defaulting to `'server'`. */
	svelte_compile_options: CompileOptions;
	svelte_compile_module_options: ModuleCompileOptions;
	svelte_preprocessors: PreprocessorGroup | Array<PreprocessorGroup> | undefined;
}

/** An absolute path that SvelteKit resolved against the cwd, made relative to it again. */
const to_project_relative_path = (path: string | undefined): string | undefined =>
	path === undefined || !isAbsolute(path) ? path : relative(process.cwd(), path) || '.';

export interface ParseSvelteConfigOptions {
	/** An already-loaded config to parse instead of resolving the project's Vite config. */
	svelte_config?: SvelteConfig;
}

const log = new Logger('svelte_config');

/**
 * Warns of SvelteKit's deprecated `alias`, which SvelteKit still applies, so a project that sets it
 * resolves differently under Vite than under Gro's loader.
 */
const warn_unsupported_alias = (alias: Record<string, string> | undefined): void => {
	if (!alias) return;
	const keys = Object.keys(alias);
	if (!keys.length) return;
	log.warn(
		`SvelteKit's deprecated \`alias\` is set (${keys.join(', ')}) but Gro doesn't support it,` +
			' so Gro resolves those imports differently than Vite does.' +
			' Use package.json subpath imports like `#lib/*` instead.'
	);
};

/**
 * Parses what Gro uses of a Svelte config, by default the project's (`load_svelte_config`).
 * A project with none gets the defaults. Warns when the config sets SvelteKit's `alias`, which
 * Gro doesn't support.
 */
export const parse_svelte_config = async (
	options: ParseSvelteConfigOptions = EMPTY_OBJECT
): Promise<ParsedSvelteConfig> => {
	const svelte_config = options.svelte_config ?? (await load_svelte_config());

	warn_unsupported_alias(svelte_config?.alias);

	const routes_path = to_project_relative_path(svelte_config?.files?.routes) ?? 'src/routes';
	const src_path = to_project_relative_path(svelte_config?.files?.src) ?? 'src';

	const base_url = svelte_config?.paths?.base;
	const assets_url = svelte_config?.paths?.assets;

	// `env_dir` is serialized into the generated `$app/env/*` modules, which resolve it against the project.
	const env_dir = to_project_relative_path(svelte_config?.env?.dir);
	const version_name = svelte_config?.version?.name;

	const svelte_compile_options: CompileOptions = { ...svelte_config?.compilerOptions };
	// Gro compiles for the server, since SvelteKit handles the client
	svelte_compile_options.generate ??= 'server';
	// TODO will kit have these separately?
	// the loader sets `dev` and `filename` per module
	const { generate, rootDir, warningFilter, experimental } = svelte_compile_options;
	const svelte_compile_module_options: ModuleCompileOptions = {
		generate,
		rootDir,
		warningFilter,
		experimental
	};
	const svelte_preprocessors = svelte_config?.preprocess;

	return {
		svelte_config: svelte_config ?? null,
		base_url,
		assets_url,
		routes_path,
		src_path,
		env_dir,
		version_name,
		svelte_compile_options,
		svelte_compile_module_options,
		svelte_preprocessors
	};
};

let default_svelte_config: Promise<ParsedSvelteConfig> | undefined;

/**
 * The parsed Svelte config for the project in the cwd, memoized until a failure, so the next call
 * after one tries again. The first call costs a full Vite config resolution, which runs every
 * Vite plugin's config hooks.
 */
export const load_default_svelte_config = (): Promise<ParsedSvelteConfig> => {
	if (default_svelte_config === undefined) {
		const loading = (default_svelte_config = parse_svelte_config());
		// Attaching the handler here also keeps the cached promise from being reported
		// as an unhandled rejection when nothing has awaited it yet.
		void loading.catch(() => {
			if (default_svelte_config === loading) {
				default_svelte_config = undefined;
			}
		});
	}
	return default_svelte_config;
};
