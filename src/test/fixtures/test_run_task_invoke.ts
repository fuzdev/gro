// Test script to verify run_task invokes sub tasks
// This runs in a separate Node.js process with the loader active

/* eslint-disable */

import { Timings } from '@fuzdev/fuz_util/timings.ts';
import { Logger } from '@fuzdev/fuz_util/log.ts';

import { run_task } from '#lib/run_task.ts';
import { load_gro_config } from '#lib/gro_config.ts';
import { fs } from '#lib/fs.ts';
import { create_fs_paths } from '#lib/fs_paths.ts';
import { cwd } from '#lib/cwd.ts';
import { env } from '#lib/env.ts';
import { create_node_module_graph } from '#lib/module_graph_node.ts';
import { spawn } from '#lib/spawn.ts';
import { stdout } from '#lib/stdout.ts';
import { stderr } from '#lib/stderr.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { create_node_platform, NODE_COMMAND_PLAN } from '#lib/internal/node_platform.ts';

async function runTest() {
	console.log('Testing run_task invokes sub tasks...\n');

	const args = { a: 1, _: [] };
	let invoked_task_name: string | undefined;
	let invoked_args: any | undefined;
	const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') });
	const config = await load_gro_config(fs_paths, import_module_node);
	const graph = create_node_module_graph({ watch: config.watch });
	const log = new Logger('test');
	const result = await run_task(
		{
			fs_paths,
			import_module: import_module_node,
			env,
			spawn,
			stdout,
			stderr,
			raw_rest_args: [],
			platform: await create_node_platform(fs_paths),
			plan: NODE_COMMAND_PLAN
		},
		{
			name: 'testTask',
			id: 'foo/testTask',
			mod: {
				task: {
					run: async ({ task_args, invoke_task }) => {
						const task_name: string = 'bar/testTask'; // widened, not a registered task
						await invoke_task(task_name, task_args);
						return task_args;
					}
				}
			}
		},
		args,
		{
			invoke_task: (_deps: unknown, invoking_task_name: string, invoking_args: any) => {
				invoked_task_name = invoking_task_name;
				invoked_args = invoking_args;
				return Promise.resolve();
			},
			config,
			implicit_rest_args: [],
			grants: null,
			graph,
			log,
			timings: new Timings()
		}
	);
	await graph.close();

	const success =
		result.ok &&
		invoked_task_name === 'bar/testTask' &&
		invoked_args === args &&
		result.output === args;

	if (success) {
		console.log('✓ Test passed: run_task correctly invokes sub tasks');
		process.exit(0);
	} else {
		console.error('✗ Test failed: run_task did not correctly invoke sub tasks');
		console.error('Result:', result);
		console.error('Invoked task name:', invoked_task_name);
		console.error('Invoked args:', invoked_args);
		process.exit(1);
	}
}

runTest().catch((error) => {
	console.error('Test failed with error:', error);
	process.exit(1);
});
