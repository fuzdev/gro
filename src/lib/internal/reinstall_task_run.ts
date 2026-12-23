import type { TaskContext } from '../task.ts';
import type { Args } from '../reinstall.task.ts';
import {
	install_with_cache_healing_or_throw,
	to_install_programs
} from '../npm_install_helpers.ts';
import { stderr } from '../stderr.ts';
import { LOCKFILE_FILENAME, NODE_MODULES_DIRNAME } from '../constants.ts';
import { fs } from '../fs.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { env } from '../env.ts';
import { spawn } from '../spawn.ts';

/**
 * Runs `gro reinstall`, the body `reinstall.task.ts` imports when the task runs.
 */
export const run_reinstall_task = async ({ log }: TaskContext<Args>): Promise<void> => {
	const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') });

	log.info('running the initial `npm install`');
	await install_with_cache_healing_or_throw(to_install_programs(spawn), {
		log,
		stderr,
		context: '(initial)'
	});

	// Deleting both the lockfile and node_modules upgrades to the latest minor/patch versions.
	// npm makes no lockfile under `package-lock=false`, and no node_modules for a project with no deps.
	await Promise.all([
		fs_paths.remove_path(LOCKFILE_FILENAME, { missing_ok: true }),
		fs_paths.remove_path(NODE_MODULES_DIRNAME, { recursive: true, missing_ok: true })
	]);
	log.info(
		`running \`npm install\` after deleting ${LOCKFILE_FILENAME} and ${
			NODE_MODULES_DIRNAME
		}, this can take a while...`
	);
	await install_with_cache_healing_or_throw(to_install_programs(spawn), {
		log,
		stderr,
		context: `after deleting ${LOCKFILE_FILENAME} and ${NODE_MODULES_DIRNAME}`
	});

	// TODO @many this relies on npm behavior that changed in v11
	// Deleting the lockfile and reinstalling cleans the lockfile of unnecessary dep noise,
	// like a native tool's many packages for each platform.
	await fs_paths.remove_path(LOCKFILE_FILENAME, { missing_ok: true });
	log.info(`running \`npm install\` one last time to clean ${LOCKFILE_FILENAME}`);
	await install_with_cache_healing_or_throw(to_install_programs(spawn), {
		log,
		stderr
	});
};
