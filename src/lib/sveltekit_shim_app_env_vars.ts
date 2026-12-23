// on `node:fs`: `resolve_sveltekit_env_entry` runs on the loader's worker, Node-only machinery
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import {
	env_var_has_visibility,
	type EnvVarDeclarations,
	type EnvVisibility,
	type LoadEnvOptions
} from './env_declarations.ts';

/**
 * Matches the SvelteKit env var modules, capturing the visibility.
 * @see https://svelte.dev/docs/kit/environment-variables
 */
export const SVELTEKIT_APP_ENV_VARS_MATCHER = /^\$app\/env\/(public|private)$/;

// TODO SvelteKit reads `moduleExtensions` from the config, and takes a file named `env` before `env.*`
/**
 * The candidates for the env declarations module in `src/`, in SvelteKit's order, with the
 * extensions its `moduleExtensions` has by default. The first that exists wins.
 */
const SVELTEKIT_ENV_ENTRY_FILENAMES = ['env/index.js', 'env/index.ts', 'env.js', 'env.ts'];

/**
 * The project's env var declarations module, like `src/env.ts`, if it has one.
 * SvelteKit has no env vars without one, so neither does the shim.
 * @param src_path - SvelteKit's `files.src`, relative to the cwd
 * @returns the module's absolute path, or `null`
 */
export const resolve_sveltekit_env_entry = (src_path: string): string | null => {
	for (const filename of SVELTEKIT_ENV_ENTRY_FILENAMES) {
		const id = join(process.cwd(), src_path, filename);
		if (existsSync(id)) return id;
	}
	return null;
};

/** Matches the names SvelteKit accepts for env vars, `ENV_VAR_NAMES_RESERVED` aside. */
const ENV_VAR_NAME_MATCHER = /^[a-zA-Z_$][a-zA-Z0-9_$]*$/;

/** The names SvelteKit refuses for env vars, as a module can't declare them. */
const ENV_VAR_NAMES_RESERVED: ReadonlySet<string> = new Set([
	'do',
	'if',
	'in',
	'for',
	'let',
	'new',
	'try',
	'var',
	'case',
	'else',
	'enum',
	'eval',
	'null',
	'this',
	'true',
	'void',
	'with',
	'await',
	'break',
	'catch',
	'class',
	'const',
	'false',
	'super',
	'throw',
	'while',
	'yield',
	'delete',
	'export',
	'import',
	'public',
	'return',
	'static',
	'switch',
	'typeof',
	'default',
	'extends',
	'finally',
	'package',
	'private',
	'continue',
	'debugger',
	'function',
	'arguments',
	'interface',
	'protected',
	'implements',
	'instanceof'
]);

/**
 * Imports the `variables` declared in a project's env entry module.
 * The shims render static exports, so the declared names are needed before rendering -
 * the values aren't, those resolve when the rendered module runs.
 * @param entry_id - the env declarations module, from `resolve_sveltekit_env_entry`
 * @throws `Error` - when the entry doesn't export a `variables` object, or declares an invalid name
 */
export const load_sveltekit_env_declarations = async (
	entry_id: string
): Promise<EnvVarDeclarations> => {
	const { variables } = await import(pathToFileURL(entry_id).href);
	if (!variables || typeof variables !== 'object') {
		throw Error(`Expected ${entry_id} to export a \`variables\` object from \`defineEnvVars\``);
	}
	for (const name of Object.keys(variables)) {
		if (!ENV_VAR_NAME_MATCHER.test(name) || ENV_VAR_NAMES_RESERVED.has(name)) {
			throw Error(`Invalid env var name ${JSON.stringify(name)} in ${entry_id}`);
		}
	}
	return variables;
};

export interface SveltekitEnvEntry {
	/** The module's path, from `resolve_sveltekit_env_entry`. */
	id: string;
	/** From `load_sveltekit_env_declarations`. */
	variables: EnvVarDeclarations;
}

export interface RenderSveltekitShimAppEnvVarsOptions extends Pick<
	LoadEnvOptions,
	'dev' | 'env_dir'
> {
	visibility: EnvVisibility;
	/** The project's env declarations module, `null` if it has none. */
	entry: SveltekitEnvEntry | null;
	/** How the rendered module imports Gro's `env_files` module, a file URL. */
	env_files_module_specifier: string;
	/** How the rendered module imports Gro's fs host module, a file URL. */
	fs_module_specifier: string;
	/** How the rendered module imports Gro's `fs_paths` module, a file URL. */
	fs_paths_module_specifier: string;
	/** How the rendered module imports Gro's env host module, a file URL. */
	env_module_specifier: string;
}

/**
 * Renders the source of the shim for SvelteKit's `$app/env/public` or `$app/env/private`,
 * which exports each declared var of that visibility, or nothing when there is no `entry`.
 *
 * The values are read when the module runs, from the env files and the ambient env, and validated
 * against the declarations, so unlike in SvelteKit's build, static vars aren't inlined.
 * The rendered module imports the fs and env host modules itself, so its imports show what
 * `$app/env/*` reaches, and rendering it, on the loader's worker, never loads one.
 */
export const render_sveltekit_shim_app_env_vars = ({
	visibility,
	entry,
	env_files_module_specifier,
	fs_module_specifier,
	fs_paths_module_specifier,
	env_module_specifier,
	dev,
	env_dir
}: RenderSveltekitShimAppEnvVarsOptions): string => {
	const header = `// shim for $app/env/${visibility}
// @see https://svelte.dev/docs/kit/environment-variables
`;
	if (!entry) return header + 'export {};\n';
	const names = Object.entries(entry.variables)
		.filter(([, config]) => env_var_has_visibility(config, visibility))
		.map(([name]) => name);
	// an absent `env_dir` drops out, so `load_env` applies its default when the module runs
	const load_env_options = JSON.stringify({ dev, env_dir });
	// the prefix of the module's own bindings, lengthened until no exported name starts with it
	let own = '__gro_';
	while (names.some((name) => name.startsWith(own))) own += '_';
	return `${header}
import {variables as ${own}variables} from ${JSON.stringify(pathToFileURL(entry.id).href)};
import {
	load_env as ${own}load_env,
	resolve_env_vars as ${own}resolve_env_vars
} from ${JSON.stringify(env_files_module_specifier)};
import {fs as ${own}fs} from ${JSON.stringify(fs_module_specifier)};
import {create_fs_paths as ${own}create_fs_paths} from ${JSON.stringify(fs_paths_module_specifier)};
import {env as ${own}host_env} from ${JSON.stringify(env_module_specifier)};

const ${own}env = ${own}resolve_env_vars(
	${own}variables,
	${JSON.stringify(visibility)},
	await ${own}load_env(${own}create_fs_paths(${own}fs), {
		...${load_env_options},
		ambient_env: ${own}host_env.get_all()
	})
);

${names.map((name) => `export const ${name} = ${own}env.${name};`).join('\n')}
`;
};
