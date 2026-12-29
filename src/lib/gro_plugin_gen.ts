import { UnreachableError } from '@fuzdev/fuz_util/error.ts';
import { EMPTY_OBJECT } from '@fuzdev/fuz_util/object.ts';
import { throttle } from '@fuzdev/fuz_util/throttle.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

import type { Plugin } from './plugin.ts';
import type { ModuleGraph } from './module_graph.ts';
import { create_paths } from './paths.ts';
import { find_genfiles, is_gen_path } from './gen.ts';
import { should_trigger_gen } from './gen_helpers.ts';
import { find_cli, spawn_cli, spawn_result_is_ok, to_spawn_result_message } from './cli.ts';
import type { Spawn } from './spawn.ts';

const FLUSH_DEBOUNCE_DELAY = 500;

/**
 * Spawns `gro gen` for `files`, a new process so an edited genfile isn't read from the module cache,
 * warning when no Gro is found or the run fails, since nothing else reports the files as stale.
 */
const spawn_gen = async (spawn: Spawn, files: Array<string>, log: Logger): Promise<void> => {
	const gro = find_cli(spawn, 'gro', { pass_env: 'all' });
	if (!gro) {
		log.warn(
			'[gen] found no `gro` in `node_modules/.bin` or on `PATH`, so gen did not run for',
			files.join(', ')
		);
		return;
	}
	const result = await spawn_cli(gro, ['gen', ...files]);
	if (!spawn_result_is_ok(result)) {
		log.warn(
			`[gen] \`gro gen\` for ${files.join(', ')} failed: ${to_spawn_result_message(result)}`
		);
	}
};

export interface GroPluginGenOptions {
	/**
	 * Milliseconds to wait after a change before running `gro gen` for it and the changes since.
	 * A later change doesn't restart the wait. One made while `gro gen` runs waits this long after it.
	 * @default 500
	 */
	flush_debounce_delay?: number;
}

/**
 * Runs `gro gen` in `gro dev`, and does nothing in `gro build`, which runs gen itself.
 *
 * In watch mode it runs every genfile in the module graph (`watch.dir`, default `src/`) at startup,
 * and then each one an added or edited file affects (`should_trigger_gen`). A run that fails is
 * logged, and `gro dev` goes on. With `--no-watch` it runs the genfiles under `src/` once, and a
 * failure fails the task.
 */
export const gro_plugin_gen = ({
	flush_debounce_delay = FLUSH_DEBOUNCE_DELAY
}: GroPluginGenOptions = EMPTY_OBJECT): Plugin => {
	const queued_files: Set<string> = new Set();
	const reported: Set<string> = new Set();

	let cleanup_watch: (() => Promise<void>) | undefined;

	return {
		name: 'gro_plugin_gen',
		setup: async ({ watch, dev, log, config, graph, invoke_task, host }) => {
			// `gro build` runs gen itself before the plugins, unless `--no-gen`
			if (!dev) return;
			const { fs_paths, spawn, import_module } = host;
			const paths = create_paths(fs_paths.project.path);

			if (!watch) {
				// a project with no genfiles skips the task and its log
				const found = await find_genfiles(fs_paths, [paths.source], [paths.source], config);
				if (found.ok && found.value.resolved_input_files.length > 0) {
					// with no watch nothing runs gen again, so a failure fails the task
					await invoke_task('gen');
				}
				return;
			}

			const queue_gen = (gen_file_id: string) => {
				queued_files.add(gen_file_id);
				void flush_gen_queue();
			};

			const flush_gen_queue = throttle(
				async () => {
					const files = Array.from(queued_files);
					// a deletion can empty the queue, and `gro gen` with no files would run every genfile
					if (files.length === 0) return;
					log.info(`[gen] generating ${files.length} file${files.length === 1 ? '' : 's'}`);
					queued_files.clear();
					// a file queued while this runs opens the throttle's next window, which takes it
					try {
						await spawn_gen(spawn, files, log);
					} catch (error) {
						// nothing awaits the flush, and a dev server shouldn't die to a broken `.bin/gro`
						log.error('[gen] failed to run gen', error);
					}
				},
				{ delay: flush_debounce_delay, when: 'trailing' }
			);

			// `graph.watch` calls back with an `add` for each module already there before it resolves.
			// Every genfile gets its own and runs, so none is checked against the other modules,
			// which would import every genfile and do work per module and genfile.
			// A new module's `add` before then needs no check either: the run starts on a later timer.
			let subscribed = false;

			// When a file changes, check every `.gen.` file for whether it needs to run.
			cleanup_watch = await graph.watch(async (change) => {
				if (!subscribed && change.type === 'add') {
					if (is_gen_path(change.id)) queue_gen(change.id);
					return;
				}
				switch (change.type) {
					case 'add':
					case 'update': {
						try {
							// queue each gen file that changed, imports the changed file, or declares it an input
							const gen_file_ids = await graph.modules(is_gen_path);
							if (gen_file_ids.length === 0) break;
							const dependents = await graph.dependents(change.id, is_gen_path);
							for (const gen_file_id of gen_file_ids) {
								if (
									await should_trigger_gen(
										gen_file_id,
										change.id,
										dependents,
										log,
										reported,
										fs_paths.project.path,
										import_module
									)
								) {
									queue_gen(gen_file_id);
								}
							}
						} catch (error) {
							// a query on a closed graph rejects, so a check in flight when it closed,
							// like when a later plugin's setup fails, ends quietly
							if (await graph_is_closed(graph)) return;
							log.error('[gen] failed to check for genfiles to run for', change.id, error);
						}
						break;
					}
					case 'delete': {
						// a deleted genfile can't run, and with nothing queued this is a no-op
						queued_files.delete(change.id);
						break;
					}
					default:
						throw new UnreachableError(change.type);
				}
			});
			subscribed = true;
		},
		teardown: async () => {
			if (cleanup_watch) {
				const c = cleanup_watch;
				cleanup_watch = undefined;
				await c();
			}
		}
	};
};

/**
 * Whether `graph` is closed, which every query on a closed graph rejects to say.
 * Only called after a query failed, once the graph had loaded,
 * since a graph that loaded stays loaded until it closes.
 */
const graph_is_closed = (graph: ModuleGraph): Promise<boolean> =>
	graph
		.modules(() => false)
		.then(
			() => false,
			() => true
		);
