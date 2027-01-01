import { posix_dirname } from '@fuzdev/fuz_util/path.ts';

import { to_forwarded_argv } from './forwarded_args.ts';
import {
	find_cli,
	spawn_cli,
	spawn_cli_process,
	spawn_result_is_ok,
	to_spawn_result_message
} from './cli.ts';
import { SVELTEKIT_DEV_DIRNAME, VITE_CLI } from './constants.ts';
import { format_error_detail } from './error_detail.ts';
import type { FsDir } from './fs.ts';
import type { Plugin } from './plugin.ts';
import type { SpawnChild } from './spawn.ts';
import { TaskError } from './task_error.ts';
import { assert_no_forwarded_info_flag } from './internal/forwarded_info_flags.ts';

/** The `-- vite` args. Vite ignores a version flag after a command, so only help is refused. */
const to_vite_forwarded_argv = (raw_rest_args: ReadonlyArray<string>): Array<string> => {
	const forwarded_argv = to_forwarded_argv(VITE_CLI, raw_rest_args);
	assert_no_forwarded_info_flag(VITE_CLI, forwarded_argv, false);
	return forwarded_argv;
};

/** Where SvelteKit generates the modules `vite build` bundles. */
const GENERATED_BUILD_PATH = SVELTEKIT_DEV_DIRNAME + '/generated/build';

/**
 * Removes the modules SvelteKit generated for an earlier build. SvelteKit rewrites only the files it
 * generates, so one planted beside them, as a package svelte-check loads could, would ship in
 * the build. A symlink at the directory's own path is removed itself. One on the way to it is
 * refused, since what it leads to can be anything of the project's.
 *
 * It clears the default `outDir` alone, the one svelte-check's box lets it write with no flag.
 * @throws TaskError when the directory can't be removed
 */
const clear_generated_build = async (project: FsDir): Promise<void> => {
	try {
		for (const path of [SVELTEKIT_DEV_DIRNAME, posix_dirname(GENERATED_BUILD_PATH)]) {
			const info = await project.stat(path, { follow: false });
			if (info === null) return;
			if (info.kind === 'symlink') {
				throw new TaskError(`\`${path}\` is a symlink, which Gro doesn't follow to remove files`);
			}
		}
		await project.remove(GENERATED_BUILD_PATH, { recursive: true, missing_ok: true });
	} catch (error) {
		throw new TaskError(
			`Failed to clear \`${GENERATED_BUILD_PATH}\` before \`${VITE_CLI} build\`: ${format_error_detail(error)}`,
			{ cause: error }
		);
	}
};

/**
 * Runs `vite dev` in `gro dev` and `vite build` in `gro build`, with any `-- vite` args forwarded.
 * It starts nothing in `gro dev --no-watch`. Gro logs nothing when `vite dev` exits on its own, and
 * `gro dev` stays up without it if another plugin is watching, as `gro_plugin_gen` does.
 *
 * Before `vite build` it deletes `.svelte-kit/generated/build`, and fails the build when it can't.
 */
export const gro_plugin_sveltekit_app = (): Plugin => {
	let sveltekit_process: SpawnChild | undefined = undefined;
	return {
		name: 'gro_plugin_sveltekit_app',
		setup: async ({ dev, watch, log, raw_rest_args, host }) => {
			const found_vite_cli = find_cli(host.spawn, VITE_CLI, { pass_env: 'all' });
			if (!found_vite_cli) {
				throw new TaskError(
					`Failed to find Vite CLI \`${VITE_CLI}\`, do you need to run \`npm i\`?`
				);
			}
			if (dev) {
				// `vite dev` in development mode
				if (watch) {
					const serialized_args = ['dev', ...to_vite_forwarded_argv(raw_rest_args)];
					sveltekit_process = await spawn_cli_process(found_vite_cli, serialized_args, log);
				} else {
					log.debug(
						`the SvelteKit app plugin is loaded but will not output anything` +
							' because `dev` is true and `watch` is false'
					);
				}
			} else {
				// `vite build` in production mode
				const serialized_args = ['build', ...to_vite_forwarded_argv(raw_rest_args)];
				await clear_generated_build(host.fs_paths.project);
				const result = await spawn_cli(found_vite_cli, serialized_args, log);
				if (!spawn_result_is_ok(result)) {
					throw new TaskError(`${VITE_CLI} build failed: ${to_spawn_result_message(result)}`);
				}
			}
		},
		teardown: async () => {
			if (sveltekit_process) {
				sveltekit_process.kill();
				await sveltekit_process.closed;
			}
		}
	};
};
