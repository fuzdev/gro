/**
 * Finds the Gro that the CLI and the tasks that spawn `node` with Gro's loader run.
 *
 * Node-only: it reads the filesystem synchronously, and finds the running Gro from this
 * module's own URL.
 *
 * @module
 */

import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import {
	NODE_MODULES_DIRNAME,
	PACKAGE_JSON_FILENAME,
	SVELTE_PACKAGE_SRC_PATH
} from '../constants.ts';
import { escape_controls } from '../escape_controls.ts';
import { TaskError } from '../task_error.ts';

const GRO_PACKAGE_NAME = '@fuzdev/gro';

/** Whether the cwd is a checkout of Gro, by the name in its `package.json`. */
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
 * The absolute path of a file in Gro's `dist/src/`, preferring a local installation of Gro and falling
 * back to the running CLI's. Only a checkout's file is checked for existence.
 *
 * The cwd decides, and the first case that applies wins:
 *
 * 1. a local install at `node_modules/.bin/gro`, followed through its symlink,
 *    so a project runs its own Gro rather than the global one
 * 2. a checkout of Gro, its `package.json` named `@fuzdev/gro`, with a `dist/src/gro.js`,
 *    so Gro's own repo runs its own build
 * 3. the Gro of the running CLI, which for the global CLI is the global installation
 *
 * @param path - relative to `dist/src/`, which the default gives
 * @throws `TaskError` - in a checkout of Gro whose `dist/src/` holds `gro.js` but not `path`, rather
 * than fall back to the running Gro, which could be another version
 */
export const resolve_gro_module_path = (path = ''): string => {
	const gro_bin_path = resolve(NODE_MODULES_DIRNAME, '.bin/gro');
	// case 1
	// This is really confusing if Gro is installed inside Gro itself,
	// so avoid that when developing Gro.
	if (existsSync(gro_bin_path)) {
		return join(realpathSync(gro_bin_path), '..', path);
	}
	// case 2
	if (existsSync(join(SVELTE_PACKAGE_SRC_PATH, 'gro.js')) && cwd_is_gro_checkout()) {
		const dist_path = resolve(SVELTE_PACKAGE_SRC_PATH, path);
		if (existsSync(dist_path)) return dist_path;
		throw new TaskError(
			`${escape_controls(dist_path)} is missing, so this checkout of ${GRO_PACKAGE_NAME} is partly built:` +
				' rebuild it with `npm run bootstrap`'
		);
	}
	// case 3
	return join(fileURLToPath(import.meta.url), '../..', path);
};
