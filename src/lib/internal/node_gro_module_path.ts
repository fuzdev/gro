/**
 * Finds the Gro that the CLI and the tasks that spawn `node` with Gro's loader run.
 *
 * Node-only: it reads the filesystem synchronously, before any task, and finds the running
 * Gro from this module's own URL.
 *
 * @module
 */

import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import {
	NODE_MODULES_DIRNAME,
	PACKAGE_JSON_FILENAME,
	SVELTEKIT_DIST_DIRNAME
} from '../constants.ts';
import { escape_controls } from '../escape_controls.ts';
import { TaskError } from '../task_error.ts';

const GRO_PACKAGE_NAME = '@fuzdev/gro';

// whether the cwd's `package.json` names Gro, so the cwd is a checkout of Gro;
// one that can't be read or parsed names nothing
const cwd_is_gro_checkout = (): boolean => {
	let parsed: unknown;
	try {
		parsed = JSON.parse(readFileSync(PACKAGE_JSON_FILENAME, 'utf8'));
	} catch {
		return false;
	}
	return (
		typeof parsed === 'object' &&
		parsed !== null &&
		(parsed as { name?: unknown }).name === GRO_PACKAGE_NAME
	);
};

/**
 * Resolves a path to an internal Gro file, preferring a local installation of Gro
 * and falling back to the running CLI's. Used by the CLI, `gro run`, and `gro dev` and `gro build`
 * for their plugins' `loader_path`.
 *
 * Paths resolve against the cwd, and the first case that applies wins:
 *
 * 1. a local install at `node_modules/.bin/gro`, followed through its symlink,
 *    so a project runs its own Gro rather than the global one
 * 2. a checkout of Gro, its `package.json` named `@fuzdev/gro`, with a `dist/gro.js`,
 *    so Gro's own repo runs its own build: `dist/` must hold `path`, or it's partly built
 *    and this throws, rather than run the global Gro's copy of the file; an unbuilt checkout,
 *    with no `dist/gro.js`, and any other project, a library shipping a `gro.js` among them,
 *    fall through
 * 3. the Gro of the running CLI, which for the global CLI is the global installation
 *
 * @throws `TaskError` - in a checkout of Gro whose `dist/` holds `gro.js` but not `path`
 */
export const resolve_gro_module_path = (path = ''): string => {
	const gro_bin_path = resolve(NODE_MODULES_DIRNAME, '.bin/gro');
	// case 1
	// Prefer any locally installed version of Gro.
	// This is really confusing if Gro is installed inside Gro itself,
	// so avoid that when developing Gro.
	if (existsSync(gro_bin_path)) {
		return join(realpathSync(gro_bin_path), '..', path);
	}
	// case 2
	// Gro's own repo, built; `package.json` is read only once `dist/gro.js` exists
	if (existsSync(join(SVELTEKIT_DIST_DIRNAME, 'gro.js')) && cwd_is_gro_checkout()) {
		const dist_path = resolve(SVELTEKIT_DIST_DIRNAME, path);
		if (existsSync(dist_path)) return dist_path;
		throw new TaskError(
			`${escape_controls(dist_path)} is missing, so this checkout of ${GRO_PACKAGE_NAME} is partly built:` +
				' rebuild it with `npm run bootstrap`, which also links the global `gro` to this checkout'
		);
	}
	// case 3
	// Fall back to the version associated with the running CLI.
	return join(fileURLToPath(import.meta.url), '../..', path);
};
