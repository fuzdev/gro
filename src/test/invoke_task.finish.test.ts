import { describe, test, assert, afterEach, beforeEach, vi } from 'vitest';
import { Logger } from '@fuzdev/fuz_util/log.ts';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { format } from 'node:util';

import { invoke_task } from '#lib/invoke_task.ts';
import { create_empty_gro_config, type GroConfig } from '#lib/gro_config.ts';
import type { TaskContext } from '#lib/task.ts';
import { ReportedError } from '#lib/task_error.ts';
import type { FsRemovablePaths } from '#lib/fs_paths.ts';
import {
	create_mock_module_graph,
	create_mock_svelte_config,
	create_test_deps,
	create_test_platform
} from './test_helpers.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';

let dir: string;
let config: GroConfig;
let fs_paths: FsRemovablePaths;
let lines: Array<string>;

beforeEach(async () => {
	dir = mkdtempSync(join(tmpdir(), 'gro_invoke_task_finish_'));
	fs_paths = await create_project_fs_paths(dir);
	// the owned graph watches only the empty temp dir, should it ever load
	config = { ...create_empty_gro_config(), watch: { dir, filter: null } };
	lines = [];
});

afterEach(() => {
	rmSync(dir, { recursive: true, force: true });
	delete (globalThis as any).gro_invoke_task_finish_ctx;
});

// the tasks' loggers are its children, logging at `debug` (where timings print) despite Vitest's default `off`
const create_log = (): Logger =>
	new Logger('test', {
		level: 'debug',
		colors: false,
		console: {
			...console,
			log: (...args: Array<unknown>) => lines.push(format(...args)),
			error: (...args: Array<unknown>) => lines.push(format(...args))
		} as unknown as Console
	});

describe('invoke_task finish', () => {
	test('only the top-level task prints the timings its nested tasks share', async () => {
		const inner = join(dir, 'inner.task.ts');
		const outer = join(dir, 'outer.task.ts');
		writeFileSync(inner, `export const task = {run: () => {}};\n`);
		writeFileSync(
			outer,
			`export const task = {run: ({invoke_task}) => invoke_task(${JSON.stringify(inner)})};\n`
		);

		await invoke_task(
			create_test_deps({
				fs_paths,
				raw_rest_args: []
			}),
			outer,
			{},
			{
				config,
				parent_log: create_log()
			}
		);

		const totals = lines.filter((line) => line.includes('🕒'));
		assert.strictEqual(totals.length, 1, lines.join('\n'));
		// each task's start, with an arrow, and its success, with a check mark
		for (const glyph of ['→', '✓']) {
			for (const file of ['outer.task.ts', 'inner.task.ts']) {
				assert.ok(
					lines.some((line) => line.includes(`] ${glyph} `) && line.includes(file)),
					`${glyph} ${file}\n${lines.join('\n')}`
				);
			}
		}
		assert.notInclude(totals[0], 'inner.task.ts');
		// the shared timings include the nested task's
		assert.ok(lines.some((line) => line.includes('run task ') && line.includes('inner.task.ts')));
	});

	test("a task's name prints its controls escaped, in every line of its run", async () => {
		for (const [file, source] of [
			['ok', '{run: () => {}}'],
			// with a stack of its own, as the engine writes the file's name into one
			['fails', "{run: () => { throw Object.assign(Error('no'), {stack: 'the stack'}); }}"],
			['invokes', "{run: ({invoke_task}) => invoke_task('n\\u001bope')}"]
		] as const) {
			const task = join(dir, `${file}\u001b[2J\u202e.task.ts`);
			writeFileSync(task, `export const task = ${source};\n`);
			lines = [];
			try {
				await invoke_task(create_test_deps({ fs_paths }), task, undefined, {
					config,
					parent_log: create_log()
				});
			} catch (error) {
				assert.instanceOf(error, ReportedError);
			}
			const text = lines.join('\n');
			assert.include(text, `invoking ${file}\\u{1b}[2J\\u{202e}.task.ts`);
			// the timings print only on success
			if (file === 'ok') assert.include(text, `run task ${file}\\u{1b}[2J\\u{202e}.task.ts`);
			for (const raw of ['\u001b', '\u202e']) assert.notInclude(text, raw, file);
		}
	});

	test('a failing task still closes the graph it owns', async () => {
		const failing = join(dir, 'failing.task.ts');
		writeFileSync(
			failing,
			`export const task = {run: (ctx) => {
	globalThis.gro_invoke_task_finish_ctx = ctx;
	throw new Error('boom');
}};\n`
		);

		let error;
		try {
			await invoke_task(
				create_test_deps({
					fs_paths,
					raw_rest_args: []
				}),
				failing,
				{},
				{
					config,
					parent_log: create_log()
				}
			);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, ReportedError);

		const { graph } = (globalThis as any).gro_invoke_task_finish_ctx as TaskContext;
		try {
			let graph_error;
			try {
				await graph.modules();
			} catch (e) {
				graph_error = e;
			}
			assert.instanceOf(graph_error, Error);
			assert.strictEqual(graph_error.message, 'ModuleGraph is closed');
		} finally {
			await graph.close(); // idempotent, cleans up on failure
		}
	});

	test("the graph, the Svelte config, and the running Gro come from the root's platform", async () => {
		const task_path = join(dir, 'reads.task.ts');
		writeFileSync(
			task_path,
			`export const task = {run: async (ctx) => {
	globalThis.gro_invoke_task_finish_ctx = {
		graph: ctx.graph,
		svelte_config: await ctx.svelte_config,
		gro: ctx.gro
	};
}};\n`
		);
		const graph = create_mock_module_graph();
		const svelte_config = create_mock_svelte_config();
		const gro = { version: '5.5.5-test', dir: null };
		const graph_options: Array<unknown> = [];
		await invoke_task(
			create_test_deps({
				fs_paths,
				raw_rest_args: [],
				platform: {
					...create_test_platform(),
					create_module_graph: (options) => {
						graph_options.push(options);
						return graph;
					},
					load_svelte_config: () => Promise.resolve(svelte_config),
					gro
				}
			}),
			task_path,
			{},
			{
				config,
				parent_log: create_log()
			}
		);
		const read = (globalThis as any).gro_invoke_task_finish_ctx;
		assert.strictEqual(read.graph, graph);
		assert.strictEqual(read.svelte_config, svelte_config);
		assert.strictEqual(read.gro, gro);
		assert.strictEqual(graph_options.length, 1);
		assert.strictEqual((graph_options[0] as { watch: unknown }).watch, config.watch);
		// the task owned it, so it closed it
		assert.strictEqual(vi.mocked(graph.close).mock.calls.length, 1);
	});
});
