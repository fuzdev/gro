import type { TaskContext } from '../task.ts';
import type { Args } from '../dev.task.ts';
import { Plugins, to_plugin_context, type PluginHost } from '../plugin.ts';
import { fs } from '../fs.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { env } from '../env.ts';
import { spawn } from '../spawn.ts';
import { import_module_node } from './node_import_module.ts';
import { resolve_gro_module_path } from './node_gro_module_path.ts';

/**
 * Runs `gro dev`, the body `dev.task.ts` imports when the task runs.
 */
export const run_dev_task = async (ctx: TaskContext<Args>): Promise<void> => {
	const { task_args, invoke_task, log } = ctx;
	const { watch, sync, install } = task_args;

	if (sync || install) {
		if (!sync) log.warn('sync is false but install is true, so ignoring the sync option');
		// `gro_plugin_gen` owns gen in dev, so sync's would run it twice
		await invoke_task('sync', { install, gen: false });
	}

	// a builtin with no grants, so a root: its plugins get the handles it opens,
	// the Node project loader, and the loader of the Gro it runs files with
	const host: PluginHost = {
		fs_paths: create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') }),
		env,
		spawn,
		import_module: import_module_node,
		loader_path: resolve_gro_module_path('loader.js')
	};
	const plugins = await Plugins.create(to_plugin_context(ctx, host, true, watch));
	await plugins.setup();
	if (!watch) {
		await plugins.teardown();
	} else {
		// TODO maybe redesign for this API to be explicitly cancelable?
		// Keep the task running indefinitely in watch mode.
		// This keeps invoke_task from closing the graph it created.
		await new Promise(() => {
			// Never resolves - keeps the graph and listeners alive.
		});
	}
};
