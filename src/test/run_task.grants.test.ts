import type { Args } from '@fuzdev/fuz_util/args.ts';
import { test, assert, vi } from 'vitest';
import * as s from '@fuzdev/fuz_schema/schema.ts';

import { run_task } from '#lib/run_task.ts';
import { TaskError } from '#lib/task_error.ts';
import { GRO_BUILTIN_TASK_SUMMARIES } from '#lib/gro_builtin_tasks.ts';

import { create_mock_run_task_options, create_test_deps } from './test_helpers.ts';

test('run_task refuses a builtin invoking a task its grants do not name', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: async (ctx) => {
						await ctx.invoke_task('gen');
						await ctx.invoke_task('lint');
					}
				}
			}
		},
		{},
		{
			...(await create_mock_run_task_options()),
			invoke_task,
			grants: { invokes: { gen: {} } }
		}
	);
	assert(!result.ok);
	assert.instanceOf(result.error, TaskError);
	assert.include(result.reason, "invokes `lint`, which its grants don't name");
	assert.deepEqual(
		invoke_task.mock.calls.map((c) => c[1]),
		['gen']
	);
});

test('run_task refuses an invoke its grants mark `when` an arg the task was run without', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const options = await create_mock_run_task_options();
	const run_with = (build: boolean) =>
		run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: {
					task: {
						Args: s.object({ build: s.with_default(s.boolean, false) }),
						run: async (ctx) => {
							await ctx.invoke_task('gen');
							await ctx.invoke_task('build');
						}
					}
				}
			},
			{ build },
			{
				...options,
				invoke_task,
				grants: { invokes: { gen: {}, build: { when: 'build' } } }
			}
		);
	const refused = await run_with(false);
	assert(!refused.ok);
	assert.instanceOf(refused.error, TaskError);
	assert.include(
		refused.reason,
		"invokes `build` with its `build` arg off, and its grants invoke `build` only when it's on"
	);
	assert.deepEqual(
		invoke_task.mock.calls.map((c) => c[1]),
		['gen']
	);
	invoke_task.mockClear();
	const ran = await run_with(true);
	assert(ran.ok);
	assert.deepEqual(
		invoke_task.mock.calls.map((c) => c[1]),
		['gen', 'build']
	);
});

test('run_task reads a `when` arg as parsed, its default and its `no-` dual applied', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const options = await create_mock_run_task_options();
	const run_with = (args: Args) =>
		run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: {
					task: {
						Args: s.object({
							test: s.with_default(s.boolean, true),
							'no-test': s.with_default(s.boolean, false)
						}),
						run: async (ctx) => {
							await ctx.invoke_task('test');
						}
					}
				}
			},
			args,
			{
				...options,
				invoke_task,
				grants: { invokes: { test: { when: 'test' } } }
			}
		);
	// on by default
	assert((await run_with({})).ok);
	assert.deepEqual(
		invoke_task.mock.calls.map((c) => c[1]),
		['test']
	);
	invoke_task.mockClear();
	// off by its dual
	const refused = await run_with({ 'no-test': true });
	assert(!refused.ok);
	assert.include(
		refused.reason,
		"invokes `test` with its `test` arg off, and its grants invoke `test` only when it's on"
	);
	assert.deepEqual(invoke_task.mock.calls, []);
});

test("run_task reads a `when` arg as the task's own, never one added to `Object.prototype`", async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const polluted = Object.prototype as unknown as Record<string, unknown>;
	polluted.build = true;
	try {
		const result = await run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: { task: { run: (ctx) => ctx.invoke_task('build') } }
			},
			{},
			{
				...(await create_mock_run_task_options()),
				invoke_task,
				grants: { invokes: { build: { when: 'build' } } }
			}
		);
		assert(!result.ok);
		assert.include(result.reason, 'with its `build` arg off');
	} finally {
		delete polluted.build;
	}
	assert.strictEqual(invoke_task.mock.calls.length, 0);
});

test('run_task grants no invoke by a name added to `Object.prototype`', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const polluted = Object.prototype as unknown as Record<string, unknown>;
	polluted.lint = {};
	try {
		const result = await run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: { task: { run: (ctx) => ctx.invoke_task('lint') } }
			},
			{},
			{
				...(await create_mock_run_task_options()),
				invoke_task,
				grants: { invokes: {} }
			}
		);
		assert(!result.ok);
		assert.include(result.reason, "invokes `lint`, which its grants don't name");
	} finally {
		delete polluted.lint;
	}
	assert.strictEqual(invoke_task.mock.calls.length, 0);
});

test('run_task refuses every invoke of a builtin whose grants name no `invokes`', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: { task: { run: (ctx) => ctx.invoke_task('gen') } }
		},
		{},
		{
			...(await create_mock_run_task_options()),
			invoke_task,
			grants: {}
		}
	);
	assert(!result.ok);
	assert.include(result.reason, "invokes `gen`, which its grants don't name");
	assert.strictEqual(invoke_task.mock.calls.length, 0);
});

test('run_task refuses a task with grants run without its builtin grants, naming the builtin', async () => {
	const run = vi.fn();
	const run_with = async (summary: string) =>
		run_task(
			create_test_deps(),
			{
				name: 'src/lib/x.task.ts',
				id: '/p/src/lib/x.task.ts',
				mod: { task: { summary, grants: {}, run } as never }
			},
			{},
			await create_mock_run_task_options()
		);
	const named = await run_with(GRO_BUILTIN_TASK_SUMMARIES.check);
	assert(!named.ok);
	assert.instanceOf(named.error, TaskError);
	assert.include(named.reason, 'declares `grants`, so it runs only as a builtin, by name');
	assert.include(named.reason, "`gro check`, or `invoke_task('check')`");
	const unnamed = await run_with('no builtin has this summary');
	assert(!unnamed.ok);
	assert.include(unnamed.reason, 'runs only as a builtin, by name.');
	assert.strictEqual(run.mock.calls.length, 0);
});
test('run_task refuses a builtin invoking a builtin its `invokes` leaves out', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const run_invoking = async (name: string) =>
		run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: { task: { run: (ctx) => ctx.invoke_task(name) } }
			},
			{},
			{
				...(await create_mock_run_task_options()),
				invoke_task,
				grants: { invokes: { gen: {} } }
			}
		);
	assert((await run_invoking('gen')).ok);
	for (const name of ['publish', 'deploy', 'check']) {
		const result = await run_invoking(name);
		assert(!result.ok);
		assert.include(result.reason, `invokes \`${name}\`, which its grants don't name`);
	}
	assert.deepEqual(
		invoke_task.mock.calls.map((call) => call[1]),
		['gen']
	);
});
