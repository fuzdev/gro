import { ensure_end } from '@fuzdev/fuz_util/string.ts';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { extname, join } from 'node:path';
import type { LoadHookSync, ResolveHookSync } from 'node:module';
import { readFileSync } from 'node:fs';
import { strip_typescript } from '@fuzdev/tsv';

import { SVELTEKIT_APP_ENV_VARS_MATCHER } from './sveltekit_shim_app_env_vars.ts';
import { SVELTEKIT_SHIM_APP_SPECIFIERS } from './sveltekit_shim_app.ts';
import { request_loader_worker } from './internal/loader_worker_client.ts';
import { to_checked_cwd } from './internal/cwd.ts';
import { TS_MATCHER, SVELTE_MATCHER, SVELTE_RUNES_MATCHER } from './constants.ts';
import {
	is_path_specifier,
	RAW_QUERY,
	resolve_specifier,
	to_sibling_hint
} from './resolve_specifier.ts';

/*

Usage via `register.ts`:

```bash
node --import @fuzdev/gro/register.js foo.ts
```

Usage via `run.task.ts`:

```bash
gro run foo.ts
```

Direct usage without register, the args `spawn_with_loader_args` in `gro_helpers.ts` builds,
which percent-encode the `data:` URL's source and import the loader by its file URL:

```bash
node --import 'data:text/javascript,import%20%7BregisterHooks%7D%20from%20%22node%3Amodule%22%3B%20import%20%7Bresolve%2C%20load%7D%20from%20%22file%3A%2F%2F%2Fpath%2Fto%2Fgro%2Floader.js%22%3B%20registerHooks(%7Bresolve%2C%20load%7D)%3B' --experimental-import-meta-resolve foo.ts
```

The hooks are sync, registered with `registerHooks` in the thread that loads,
so they see `require()` too, which they hand to Node untouched:
CommonJS resolution and formats, as `require()` gets without the loader.

*/

// the project root, the working directory, with a trailing slash
const dir = ensure_end(to_checked_cwd(), '/');

// The shims resolve to the loader's own sibling modules rather than `@fuzdev/gro/*`,
// so they work in projects that run a global Gro without installing it.
// The loader runs from `src/lib` as `.ts` or from `dist` as `.js`.
const sibling_ext = import.meta.url.endsWith('.ts') ? '.ts' : '.js';
const to_sibling_url = (name: string): string => new URL(name + sibling_ext, import.meta.url).href;

const shim_app_urls = new Map(
	Array.from(SVELTEKIT_SHIM_APP_SPECIFIERS, ([specifier, name]) => [
		specifier,
		to_sibling_url(name)
	])
);
// rendered from the Svelte config when loaded, in place of their placeholder source
const shim_app_paths_url = shim_app_urls.get('$app/paths');
const shim_app_env_url = shim_app_urls.get('$app/env');

/*

`resolve` needs no config - SvelteKit 3's `#lib/*` subpath imports resolve natively,
and the deprecated `alias` option isn't supported.

Everything `load` does with the Svelte config, it does on the loader's worker
(`internal/loader_worker_client.ts`), blocking until the worker answers:
compiling `.svelte` components, after Svelte's async preprocess, and runes modules,
and rendering the `$app/paths`, `$app/env`, and `$app/env/*` shims.
The worker starts on the first module that needs the config, which most invocations
never load - tasks and genfiles are TypeScript, and `gro test` hands its files to Vitest
rather than to this loader - so the config is read lazily, and its errors surface there.
The worker reads the project in the cwd, which it shares with the thread that started it.

A Vite config that imports a module `load` needs the config for - a `.svelte`, `.svelte.ts`,
`$app/env`, or `$app/paths` import reached from the config graph - is refused with an error
naming the module, as there's no config to load it with while the config is what's loading.

*/

const RAW_MATCHER = /(\?raw|\.css|\.svg)$/; // TODO others? configurable?

// the `require()` condition, which Node gives a `require()`'s hooks and never an import's
const is_require = (conditions: ReadonlyArray<string> | undefined): boolean =>
	!!conditions?.includes('require');

/** @nodocs */
export const load: LoadHookSync = (url, context, nextLoad) => {
	if (is_require(context.conditions)) return nextLoad(url, context);

	// SvelteKit `$app/env/public` and `$app/env/private`, by the format the resolve hook gives them
	if (context.format === 'sveltekit-env') {
		const virtual = context.importAttributes?.virtual;
		const matches = typeof virtual === 'string' && SVELTEKIT_APP_ENV_VARS_MATCHER.exec(virtual);
		if (!matches) throw Error(`Unknown $app/env import: ${virtual}`);
		const source = request_loader_worker({
			kind: 'app_env_vars',
			specifier: virtual,
			visibility: matches[1] as 'public' | 'private'
		});
		return { format: 'module', shortCircuit: true, source };
	}

	if (url === shim_app_paths_url) {
		// SvelteKit `$app/paths` shim
		const source = request_loader_worker({ kind: 'app_paths' });
		return { format: 'module', shortCircuit: true, source };
	} else if (url === shim_app_env_url) {
		// SvelteKit `$app/env` shim
		const source = request_loader_worker({ kind: 'app_env' });
		return { format: 'module', shortCircuit: true, source };
	} else if (SVELTE_RUNES_MATCHER.test(url)) {
		// Svelte runes in js/ts, `.svelte.ts`
		const filename = fileURLToPath(url);
		const loaded = nextLoad(url, { ...context, format: 'module-typescript' });
		const raw_source = loaded.source?.toString(); // eslint-disable-line @typescript-eslint/no-base-to-string
		if (raw_source == null) throw Error(`Failed to load ${url}`);
		// blanks types in place, so positions match the source without a sourcemap
		const stripped = strip_typescript(raw_source, { sourceType: 'module' });
		if (!stripped.ok) {
			const { error } = stripped;
			throw new Error(`${filename}: ${error.message}\n${error.frame}`, { cause: error });
		}
		const source = request_loader_worker({
			kind: 'svelte_module',
			filename,
			source: stripped.code
		});
		return { format: 'module', shortCircuit: true, source };
	} else if (TS_MATCHER.test(url)) {
		// ts but not `.svelte.ts`
		return nextLoad(url, { ...context, format: 'module-typescript' });
	} else if (SVELTE_MATCHER.test(url)) {
		// Svelte, `.svelte`
		const loaded = nextLoad(url, { ...context, format: 'module' });
		const raw_source = loaded.source?.toString(); // eslint-disable-line @typescript-eslint/no-base-to-string
		if (raw_source == null) throw Error(`Failed to load ${url}`);
		const source = request_loader_worker({
			kind: 'svelte',
			filename: fileURLToPath(url),
			source: raw_source
		});
		return { format: 'module', shortCircuit: true, source };
	} else if (context.importAttributes?.type === 'json') {
		// json - any file extension
		// TODO probably follow esbuild and also export every top-level property for objects from the module for good treeshaking - https://esbuild.github.io/content-types/#json (type generation?)
		// read as a module's source, which the default load hands back unparsed, as it would refuse
		// a `json` format without the attribute and the attribute on any other format
		const loaded = nextLoad(url, { ...context, format: 'module', importAttributes: {} });
		const raw_source = loaded.source?.toString(); // eslint-disable-line @typescript-eslint/no-base-to-string
		if (raw_source == null) throw Error(`Failed to load ${url}`);
		const source = `export default ` + raw_source;
		return { format: 'module', shortCircuit: true, source };
	} else if (RAW_MATCHER.test(url)) {
		// raw text imports like `?raw`, `.css`, `.svg`
		const filename = fileURLToPath(url); // without the `?raw` query
		const raw_source = readFileSync(filename, 'utf8');
		// a string literal, so the text is data, its `${}` never run and its CRLFs kept
		const source = 'export default ' + JSON.stringify(raw_source) + ';';
		return { format: 'module', shortCircuit: true, source };
	}

	// fallback to default behavior
	return nextLoad(url, context);
};

/** @nodocs */
export const resolve: ResolveHookSync = (specifier, context, nextResolve) => {
	if (is_require(context.conditions)) return nextResolve(specifier, context);

	const s = specifier;

	// Support SvelteKit `$app/env/public` and `$app/env/private` imports
	if (SVELTEKIT_APP_ENV_VARS_MATCHER.test(s)) {
		// The returned `url` is validated before `load` is called,
		// so we need a slightly roundabout strategy to pass through the specifier for virtual files.
		return {
			url: pathToFileURL(join(dir, 'src/lib', s)).href,
			format: 'sveltekit-env',
			// carries the specifier to `load`, since the `url` is a placeholder
			importAttributes: { virtual: s },
			shortCircuit: true
		};
	}

	// Support SvelteKit `$app` imports, including from node_modules
	const shimmed = shim_app_urls.get(s);
	if (shimmed !== undefined) {
		return nextResolve(shimmed, context);
	}

	// Subpath imports like `#lib/*` resolve only through package.json `imports`;
	// a missing file with a sibling, like `#lib/x.js` for `x.ts`, gets the fix appended, never a retry
	if (s[0] === '#') {
		try {
			return nextResolve(s, context);
		} catch (error) {
			const { code, url } = (error ?? {}) as { code?: unknown; url?: unknown };
			if (code === 'ERR_MODULE_NOT_FOUND' && typeof url === 'string' && url.startsWith('file:')) {
				const missing_id = fileURLToPath(url);
				const sibling = to_sibling_hint(missing_id, s);
				if (sibling !== null) {
					// the corrected specifier names the sibling only if `imports` maps it there,
					// unlike `#cfg.ts` for a lone `"#cfg.js"` entry, so otherwise name the file
					let corrected_url: string | null = null;
					try {
						corrected_url = nextResolve(sibling.sibling_specifier, context).url;
					} catch {
						// unmapped
					}
					const missing_ext = extname(missing_id);
					(error as Error).message +=
						corrected_url?.startsWith('file:') &&
						fileURLToPath(corrected_url) === sibling.sibling_id
							? `; ${sibling.hint}`
							: `; the file ${sibling.sibling_id} exists, but '${s}' maps to ${missing_id} (${
									missing_ext
										? `${missing_ext} never maps to ${extname(sibling.sibling_id)}`
										: 'nothing is probed'
								})`;
				}
			}
			throw error;
		}
	}

	// Bare specifiers (not `./`, `../`, `/`, `.`, or `..`, so `'.hidden.ts'` is bare)
	// use Node's default resolution
	if (!is_path_specifier(s)) {
		return nextResolve(s, context);
	}

	// Relative and absolute paths from a file resolve to exactly the file they name;
	// a parent like a `data:` URL has no directory to resolve from
	const parent_url = context.parentURL;
	if (!parent_url?.startsWith('file:')) {
		return nextResolve(s, context);
	}

	// Fast path: parent inside `node_modules`.
	// Defer to Node's default resolution and format detection — skips the fs.stat work in
	// `resolve_specifier` and preserves CJS/ESM interop. e.g. `ws/wrapper.mjs` statically
	// imports `./lib/permessage-deflate.js` (CJS) and reads its `default` export, which Node
	// only synthesizes when the file is loaded as CommonJS.
	if (parent_url.includes('/node_modules/')) {
		return nextResolve(s, context);
	}

	const resolved = resolve_specifier(s, fileURLToPath(parent_url));
	// `?raw` is a real query, as Node gives it, not part of the path
	const url = pathToFileURL(resolved.path_id).href + (resolved.raw ? RAW_QUERY : '');

	// Safety net for project code doing `import './node_modules/...'`:
	// same CJS interop reason as above.
	if (url.includes('/node_modules/')) {
		return { url, shortCircuit: true };
	}

	return {
		url,
		format: 'module',
		shortCircuit: true
	};
};
