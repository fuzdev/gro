import { test, expect, assert, vi } from 'vitest';
import { resolve } from 'node:path';
import { existsSync } from 'node:fs';
import { styleText } from 'node:util';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import { spawn_with_loader } from '#lib/gro_helpers.ts';
import { spawn } from '#lib/spawn.ts';
import { stdout } from '#lib/stdout.ts';
import { stderr } from '#lib/stderr.ts';
import { run_task, type RunTaskResult } from '#lib/run_task.ts';
import type { Task, TaskContext } from '#lib/task.ts';
import { ReportedError, TaskError } from '#lib/task_error.ts';
import { task as run_task_task } from '#lib/run.task.ts';
import { FsError } from '#lib/fs_error.ts';
import { NetError } from '#lib/net_error.ts';
import { SpawnError } from '#lib/spawn_error.ts';
import { EnvError, is_env_error } from '#lib/env_error.ts';
import { StdioError } from '#lib/stdio_error.ts';
import { env } from '#lib/env.ts';
import { NODE_COMMAND_PLAN } from '#lib/internal/node_platform.ts';
import type { BuiltinTaskContext } from '#lib/builtin_host.ts';
import type { InvokeTaskDeps, ListedTask } from '#lib/invoke_task.ts';

import {
	TEST_TIMEOUT_MD,
	LOADER_SOURCE_PATH,
	create_mock_config,
	create_mock_module_graph,
	create_mock_logger,
	create_mock_timings,
	create_test_deps,
	assert_throws_matching,
	create_mock_run_task_options
} from './test_helpers.ts';
import { create_mock_fs_paths } from './fs_mocks.ts';

const node = spawn.program('node', { pass_env: 'all' });

test(
	'run_task passes args and returns output',
	async () => {
		const testScript = resolve('src/test/fixtures/test_run_task_basic.ts');

		// Log test script path for debugging
		// eslint-disable-next-line no-console
		console.log('Test script path:', testScript);
		// eslint-disable-next-line no-console
		console.log('Test script exists:', existsSync(testScript));

		const result = await spawn_with_loader(node, LOADER_SOURCE_PATH, testScript, [], undefined);

		expect(result).toEqual({ kind: 'exited', code: 0 });
	},
	TEST_TIMEOUT_MD
);

test(
	'run_task invokes sub tasks',
	async () => {
		const testScript = resolve('src/test/fixtures/test_run_task_invoke.ts');

		// Log test script path for debugging
		// eslint-disable-next-line no-console
		console.log('Test script path:', testScript);
		// eslint-disable-next-line no-console
		console.log('Test script exists:', existsSync(testScript));

		const result = await spawn_with_loader(node, LOADER_SOURCE_PATH, testScript, [], undefined);

		expect(result).toEqual({ kind: 'exited', code: 0 });
	},
	TEST_TIMEOUT_MD
);

test(
	'run_task handles failing tasks',
	async () => {
		const testScript = resolve('src/test/fixtures/test_run_task_failure.ts');

		// Log test script path for debugging
		// eslint-disable-next-line no-console
		console.log('Test script path:', testScript);
		// eslint-disable-next-line no-console
		console.log('Test script exists:', existsSync(testScript));

		const result = await spawn_with_loader(node, LOADER_SOURCE_PATH, testScript, [], undefined);

		expect(result).toEqual({ kind: 'exited', code: 0 });
	},
	TEST_TIMEOUT_MD
);

test('run_task returns a `TaskError` failure listing each issue when args fail validation', async () => {
	const run = vi.fn();
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					Args: s.object({ name: s.string, count: s.number }),
					run
				}
			}
		},
		{ name: 1, count: 'x' },
		await create_mock_run_task_options()
	);
	assert(!result.ok);
	assert(result.error instanceof TaskError);
	const message =
		"Failed task args validation for task 'greet':\n" +
		'name: expected string, received number\n' +
		'count: expected number, received string';
	assert.strictEqual(result.error.message, message);
	assert.include(result.reason, message);
	assert.strictEqual(run.mock.calls.length, 0);
});

test("run_task's issue for a boolean arg given a string says to move the flag after the other args", async () => {
	const fail = async (args: Record<string, unknown>): Promise<string> => {
		const result = await run_task(
			create_test_deps(),
			{
				name: 'flags',
				id: '/p/src/lib/flags.task.ts',
				mod: {
					task: {
						Args: s.object({
							_: s.with_default(s.array(s.string), []),
							check: s.with_default(s.boolean, false),
							c: s.optional(s.boolean),
							count: s.optional(s.number),
							verbose: meta(s.optional(s.boolean), { aliases: ['v'] })
						}),
						run: vi.fn()
					}
				}
			},
			args as any,
			await create_mock_run_task_options()
		);
		assert(!result.ok);
		return result.error.message.split('\n').slice(1).join('\n');
	};
	const hint = (flag: string): string =>
		`; a flag takes the arg after it as its value, so put ${flag} after the task's other args`;
	assert.strictEqual(
		await fail({ check: 'src/**/*.ts' }),
		'check: expected boolean, received string' + hint('--check')
	);
	assert.strictEqual(await fail({ c: 'x' }), 'c: expected boolean, received string' + hint('-c'));
	// the parser reads digits as a number, and an alias is named as given
	assert.strictEqual(
		await fail({ check: 2024 }),
		'check: expected boolean, received number' + hint('--check')
	);
	assert.strictEqual(
		await fail({ v: 'src' }),
		'verbose: expected boolean, received string' + hint('-v')
	);
	assert.strictEqual(await fail({ check: 1 }), 'check: expected boolean, received number');
	assert.strictEqual(await fail({ check: 0 }), 'check: expected boolean, received number');
	// a `true` or `false` written as the flag's value, which no move fixes, and an arg not boolean
	assert.strictEqual(await fail({ check: 'true' }), 'check: expected boolean, received string');
	assert.strictEqual(await fail({ check: 'false' }), 'check: expected boolean, received string');
	assert.strictEqual(await fail({ count: 'x' }), 'count: expected number, received string');
});

test("run_task's failures print the controls in a name escaped", async () => {
	const run_named = async (
		task: object,
		options: object = {},
		listed_task: ListedTask | null = null
	): Promise<string> => {
		const result = await run_task(
			create_test_deps({ plan: { ...NODE_COMMAND_PLAN, listed_task } }),
			{ name: 'src/a\u001b.task.ts', id: '/p/src/a\u001b.task.ts', mod: { task: task as Task } },
			{ x: 1 },
			{ ...(await create_mock_run_task_options()), ...options }
		);
		assert(!result.ok);
		return result.reason;
	};
	const name = 'src/a\\u{1b}.task.ts';
	assert.include(await run_named({ Args: s.object({}), run: vi.fn() }), `for task '${name}':`);
	assert.include(await run_named({ grants: {}, run: vi.fn() }), `${name} declares \`grants\``);
	for (const error of [Error('x'), new ReportedError()]) {
		const reason = await run_named({ run: () => Promise.reject(error) });
		assert.include(reason, name);
		assert.notInclude(reason, '\u001b');
	}
	const invoked: string = 'b\u001b';
	const ungranted = await run_named(
		{ run: ({ invoke_task }: TaskContext) => invoke_task(invoked) },
		{ grants: {} }
	);
	assert.include(ungranted, name);
	assert.include(ungranted, "invokes `b\\u{1b}`, which its grants don't name");
	assert.notInclude(ungranted, '\u001b');
	const unlisted = await run_named(
		{ run: ({ invoke_task }: TaskContext) => invoke_task('test') },
		{},
		{ ...create_listed_task(['gen'], null), entry: 'src/a\u202e.task.ts' }
	);
	assert.include(unlisted, `Task ${name} invokes \`test\``);
	assert.include(unlisted, 'tasks["src/a\\u{202e}.task.ts"]');
	for (const raw of ['\u001b', '\u202e']) assert.notInclude(unlisted, raw);
});

test('run_task prints the issue of each bad forwarded arg of `gro run`', async () => {
	const result = await run_task(
		create_test_deps(),
		{ name: 'run', id: '/p/src/lib/run.task.ts', mod: { task: run_task_task as Task<any> } },
		{ _: ['script.ts'], x: { a: 1 }, y: null } as any,
		await create_mock_run_task_options()
	);
	assert(!result.ok);
	assert(result.error instanceof TaskError);
	assert.strictEqual(
		result.error.message,
		"Failed task args validation for task 'run':\n" +
			'x: expected string | number | boolean | array, received object\n' +
			'y: expected string | number | boolean | array, received null'
	);
});

test('run_task reports a failed nested `invoke_task` as a failure, not an unexpected error', async () => {
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: async (ctx) => {
						const task_name: string = 'former_project_task'; // widened, not a registered task
						await ctx.invoke_task(task_name);
					}
				}
			}
		},
		{},
		{
			...(await create_mock_run_task_options()),
			invoke_task: () => Promise.reject(new ReportedError()) // `invoke_task` already logged why
		}
	);
	assert(!result.ok);
	assert(result.error instanceof ReportedError);
	assert.include(result.reason, 'failed.');
	assert.notInclude(result.reason, 'Unexpected error');
});

test('run_task reports a `TaskError` subclass by its message, not as an unexpected error', async () => {
	class SubTaskError extends TaskError {}
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: () => {
						throw new SubTaskError('known failure');
					}
				}
			}
		},
		{},
		await create_mock_run_task_options()
	);
	assert(!result.ok);
	assert.include(result.reason, 'known failure');
	assert.notInclude(result.reason, 'Unexpected error');
});

test('run_task reports a host module error as the task failing', async () => {
	for (const error of [
		new FsError('not_found', '/p/missing.txt'),
		new SpawnError('not_found', 'missing_program'),
		new NetError('not_granted', 'example.com:443'),
		new EnvError('not_granted', 'SECRET'),
		new StdioError('io_error', 'stdout')
	]) {
		const result = await run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: {
					task: {
						run: () => {
							throw error;
						}
					}
				}
			},
			{},
			await create_mock_run_task_options()
		);
		assert(!result.ok);
		assert.strictEqual(result.error, error);
		assert.strictEqual(result.reason, `Task ${styleText('cyan', 'greet')} failed.`, error.name);
	}
});

const run_throwing = async (error: unknown): Promise<RunTaskResult> =>
	run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: () => {
						throw error;
					}
				}
			}
		},
		{},
		await create_mock_run_task_options()
	);

test('run_task reports any other error as unexpected, with no advice', async () => {
	for (const error of [
		new Error('broken'),
		new SyntaxError('Unexpected token } in JSON at position 1'),
		// a module that didn't load, which names its own cause and, on gro, its fix
		Object.assign(new TypeError("cannot resolve 'x' from file:///p/a.ts: no such file"), {
			code: 'ERR_MODULE_NOT_FOUND'
		}),
		new SyntaxError("The requested module './c.ts' does not provide an export named 'nope'"),
		'a string',
		null
	]) {
		const result = await run_throwing(error);
		assert(!result.ok);
		assert.strictEqual(result.error, error);
		assert.strictEqual(
			result.reason,
			`Unexpected error running task ${styleText('cyan', 'greet')}.`,
			String(error)
		);
	}
});

test("run_task passes the graph to the task, and it and the run's deps to the tasks it invokes", async () => {
	const graph = create_mock_module_graph();
	const deps = create_test_deps({ raw_rest_args: ['--', 'x'] });
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const config = await create_mock_config();
	const other_config = await create_mock_config({ search_filters: [] });
	const result = await run_task(
		deps,
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: async (ctx) => {
						const task_name: string = 'other'; // widened, not a registered task
						await ctx.invoke_task(task_name);
						await ctx.invoke_task(task_name, undefined, { config: other_config });
						return ctx;
					}
				}
			}
		},
		{},
		{
			invoke_task,
			config,
			implicit_rest_args: ['x'],
			grants: null,
			graph,
			log: create_mock_logger(),
			timings: create_mock_timings()
		}
	);
	assert(result.ok);
	const ctx = result.output as TaskContext;
	assert.strictEqual(ctx.graph, graph);
	assert.deepEqual(ctx.raw_rest_args, ['--', 'x']);
	assert.ok(!('host' in ctx));
	expect(invoke_task).toHaveBeenNthCalledWith(1, deps, 'other', undefined, {
		config,
		graph,
		timings: expect.anything(),
		parent_log: expect.anything()
	});
	expect(invoke_task).toHaveBeenNthCalledWith(2, deps, 'other', undefined, {
		config: other_config,
		graph,
		timings: expect.anything(),
		parent_log: expect.anything()
	});
	// the same record, never a copy a task could have widened
	assert.strictEqual(invoke_task.mock.calls[0]![0], deps);
});

/**
 * The own keys of a project task's context, which `run_task` builds as a plain object,
 * and the ones a builtin's adds.
 */
const PROJECT_CONTEXT_KEYS = [
	'task_args',
	'config',
	'svelte_config',
	'graph',
	'log',
	'timings',
	'gro',
	'invoke_task',
	'implicit_rest_args',
	'raw_rest_args'
];
const BUILTIN_CONTEXT_KEYS = [
	...PROJECT_CONTEXT_KEYS,
	'host',
	'vitest_module_cache',
	'diffs_policy'
];

/**
 * Asserts that `ctx` holds exactly `keys`, own and inherited from `Object.prototype` alone,
 * and that none holds the run's deps or one of their values by identity;
 * a getter, like `svelte_config`, is left unread, its key pinned by the list.
 */
const assert_holds_no_deps = (
	ctx: object,
	deps: InvokeTaskDeps,
	keys: ReadonlyArray<string>,
	label: string
): void => {
	assert.strictEqual(Object.getPrototypeOf(ctx), Object.prototype, `${label}: the prototype`);
	assert.deepEqual(Reflect.ownKeys(ctx), [...keys], `${label}: the keys`);
	const held = new Set<unknown>([deps, ...Object.values(deps)]);
	for (const key of keys) {
		const descriptor = Object.getOwnPropertyDescriptor(ctx, key)!;
		if ('value' in descriptor) {
			assert.ok(!held.has(descriptor.value), `${label}: the context's \`${key}\` is a dep`);
		}
	}
};

test("no task's context holds the run's deps, a builtin's `host` only what its grants cut", async () => {
	const deps = create_test_deps({
		fs_paths: create_mock_fs_paths(),
		raw_rest_args: ['--', 'x'],
		env,
		spawn,
		stdout,
		stderr
	});
	const run = (ctx: TaskContext) => ctx;
	const options = await create_mock_run_task_options();
	const project = await run_task(
		deps,
		{ name: 'src/lib/x.task.ts', id: '/p/src/lib/x.task.ts', mod: { task: { run } } },
		{},
		options
	);
	assert(project.ok);
	assert_holds_no_deps(project.output as object, deps, PROJECT_CONTEXT_KEYS, 'a project task');
	// a builtin granted nothing holds an empty host, and one granted every handle holds only those
	for (const grants of [
		{},
		{ fs: {}, env: [], stdout: true, stderr: true, project_modules: true }
	] as const) {
		const builtin = await run_task(
			deps,
			{ name: 'greet', id: '/p/src/lib/greet.task.ts', mod: { task: { run } } },
			{},
			{ ...options, grants }
		);
		assert(builtin.ok);
		const ctx = builtin.output as BuiltinTaskContext;
		assert_holds_no_deps(ctx, deps, BUILTIN_CONTEXT_KEYS, 'a builtin');
		const keys = Object.keys(ctx.host);
		assert.deepEqual(
			keys,
			Object.keys(grants).length ? ['fs_paths', 'env', 'stdout', 'stderr', 'import_module'] : []
		);
	}
});

test('run_task gives a builtin with grants a `host` cut by them, and a project task none', async () => {
	const fs_paths = create_mock_fs_paths();
	const run = (ctx: TaskContext) => ctx;
	const deps = create_test_deps({
		fs_paths,
		raw_rest_args: ['--', 'x'],
		env,
		spawn,
		stdout,
		stderr
	});
	const options = { ...(await create_mock_run_task_options()), implicit_rest_args: ['x'] };
	const project = await run_task(
		deps,
		{ name: 'src/lib/check.task.ts', id: '/p/src/lib/check.task.ts', mod: { task: { run } } },
		{},
		options
	);
	assert(project.ok);
	assert.ok(!('host' in (project.output as TaskContext)));
	// the forwarded args are data on every task's context, a frozen copy
	const { raw_rest_args } = project.output as TaskContext;
	assert.deepEqual(raw_rest_args, ['--', 'x']);
	assert.notStrictEqual(raw_rest_args, deps.raw_rest_args);
	assert.ok(Object.isFrozen(raw_rest_args));
	const builtin = await run_task(
		deps,
		{ name: 'greet', id: '/p/src/lib/greet.task.ts', mod: { task: { run } } },
		{},
		{
			...options,
			grants: { fs: { read: ['.'] }, env: ['CI'] }
		}
	);
	assert(builtin.ok);
	const { host } = builtin.output as BuiltinTaskContext<
		object,
		{ fs: { read: ['.'] }; env: ['CI'] }
	>;
	assert.deepEqual(Object.keys(host), ['fs_paths', 'env']);
	assert.strictEqual(host.fs_paths, fs_paths);
	assert.deepEqual((builtin.output as TaskContext).raw_rest_args, ['--', 'x']);
	assert_throws_matching(
		() => host.env.get('HOME'),
		(error: unknown) => is_env_error(error, 'not_granted')
	);
});

test("run_task gives a builtin the plan's `vitest_module_cache`, and a project task none", async () => {
	const cache = '/p/node_modules/.vite/vitest/boxed-module-cache';
	const run = (ctx: TaskContext) => ctx;
	const deps = create_test_deps({
		plan: { ...NODE_COMMAND_PLAN, vitest_module_cache: cache }
	});
	const options = await create_mock_run_task_options();
	const project = await run_task(
		deps,
		{ name: 'src/lib/check.task.ts', id: '/p/src/lib/check.task.ts', mod: { task: { run } } },
		{},
		options
	);
	assert(project.ok);
	assert.ok(!('vitest_module_cache' in (project.output as TaskContext)));
	const builtin = await run_task(
		deps,
		{ name: 'greet', id: '/p/src/lib/greet.task.ts', mod: { task: { run } } },
		{},
		{
			...options,
			grants: { fs: { read: ['.'] } }
		}
	);
	assert(builtin.ok);
	assert.strictEqual((builtin.output as BuiltinTaskContext).vitest_module_cache, cache);
});

test('run_task gives every task its own frozen copy of `implicit_rest_args`', async () => {
	const implicit_rest_args = ['--watch'];
	const options = { ...(await create_mock_run_task_options()), implicit_rest_args };
	const run = (ctx: TaskContext) => ctx;
	for (const grants of [null, { fs: { read: ['.'] } }]) {
		const result = await run_task(
			create_test_deps(),
			{ name: 'greet', id: '/p/src/lib/greet.task.ts', mod: { task: { run } } },
			{},
			{
				...options,
				grants
			}
		);
		assert(result.ok);
		const ctx = result.output as TaskContext;
		assert.deepEqual(ctx.implicit_rest_args, ['--watch']);
		assert.notStrictEqual(ctx.implicit_rest_args, implicit_rest_args);
		assert.ok(Object.isFrozen(ctx.implicit_rest_args));
	}
	implicit_rest_args.push('x');
	const result = await run_task(
		create_test_deps(),
		{ name: 'greet', id: '/p/src/lib/greet.task.ts', mod: { task: { run } } },
		{},
		await create_mock_run_task_options()
	);
	assert(result.ok);
	assert.deepEqual((result.output as TaskContext).implicit_rest_args, []);
});

test("a task's `invoke_task` passes `implicit_rest_args` only when given them", async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const options = {
		...(await create_mock_run_task_options()),
		invoke_task,
		implicit_rest_args: ['--watch']
	};
	for (const grants of [null, { invokes: { test: {} } }]) {
		invoke_task.mockClear();
		const result = await run_task(
			create_test_deps(),
			{
				name: 'greet',
				id: '/p/src/lib/greet.task.ts',
				mod: {
					task: {
						run: async (ctx) => {
							await ctx.invoke_task('test');
							await ctx.invoke_task('test', undefined, { implicit_rest_args: ['--bail', '1'] });
						}
					}
				}
			},
			{},
			{
				...options,
				grants
			}
		);
		assert(result.ok);
		const passed = invoke_task.mock.calls.map((call) => call[3] as Record<string, unknown>);
		assert.ok(!('implicit_rest_args' in passed[0]!));
		assert.deepEqual(passed[1]!.implicit_rest_args, ['--bail', '1']);
	}
});

test('run_task gives a builtin granted `project_modules` its own project loader, which lends no invoke', async () => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const import_module = vi.fn();
	const options = { ...(await create_mock_run_task_options()), invoke_task, import_module };
	const result = await run_task(
		create_test_deps(),
		{
			name: 'greet',
			id: '/p/src/lib/greet.task.ts',
			mod: {
				task: {
					run: async (ctx) => {
						const { host } = ctx as unknown as BuiltinTaskContext<
							object,
							{ project_modules: true }
						>;
						assert.deepEqual(Object.keys(host), ['import_module']);
						await ctx.invoke_task('lint');
						return host;
					}
				}
			}
		},
		{},
		{
			...options,
			grants: { project_modules: true }
		}
	);
	// its `invokes` names none, and `project_modules` adds none
	assert(!result.ok);
	assert.include(result.reason, "which its grants don't name");
	expect(invoke_task).not.toHaveBeenCalled();
});

/**
 * A project task's context, run with `listed_task` as the plan's, whose run
 * invokes each of `names` in turn, catching a failure; the base `invoke_task` mocked.
 */
const run_project_task_invoking = async (
	names: Array<string>,
	listed_task: ListedTask | null
): Promise<{
	invoked: Array<unknown>;
	failures: Array<unknown>;
	ok: boolean;
}> => {
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const failures: Array<unknown> = [];
	const result = await run_task(
		create_test_deps({
			plan: { ...NODE_COMMAND_PLAN, listed_task }
		}),
		{
			name: 'src/routes/b.task.ts',
			id: '/p/src/routes/b.task.ts',
			mod: {
				task: {
					run: async (ctx) => {
						for (const name of names) {
							try {
								await ctx.invoke_task(name as 'gen');
							} catch (error) {
								failures.push(error);
							}
						}
					}
				}
			}
		},
		{},
		{
			...(await create_mock_run_task_options()),
			invoke_task
		}
	);
	return { invoked: invoke_task.mock.calls.map((call) => call[1]), failures, ok: result.ok };
};

const create_listed_task = (
	invokes: Array<string>,
	node_command: string | null = 'node_modules/.bin/gro task src/routes/post.task.ts x'
): ListedTask & { refusals: number } => {
	const listed = {
		entry: 'src/routes/post.task.ts',
		invokes,
		node_command,
		refusals: 0,
		refuse: () => {
			listed.refusals++;
		}
	};
	return listed;
};

test('a project task with no listed task invokes any builtin or path, as on the Node gro', async () => {
	const { invoked, failures } = await run_project_task_invoking(
		['test', 'gen', 'sync', 'src/a.task.ts'],
		null
	);
	assert.deepEqual(invoked, ['test', 'gen', 'sync', 'src/a.task.ts']);
	assert.deepEqual(failures, []);
});

test("a listed task's project task invokes a builtin its entry lists, and any path", async () => {
	const listed = create_listed_task(['gen', 'format']);
	const { invoked, failures } = await run_project_task_invoking(
		['gen', 'format', 'src/a.task.ts', './b.task.js', 'nope'],
		listed
	);
	// a name no builtin has goes on to `invoke_task`, which refuses it as any run does
	assert.deepEqual(invoked, ['gen', 'format', 'src/a.task.ts', './b.task.js', 'nope']);
	assert.deepEqual(failures, []);
	assert.strictEqual(listed.refusals, 0);
});

test("a listed task's project task invoking a builtin its entry doesn't list is refused before it runs", async () => {
	for (const node_command of ['node_modules/.bin/gro task src/routes/post.task.ts x', null]) {
		const listed = create_listed_task(['gen'], node_command);
		const { invoked, failures, ok } = await run_project_task_invoking(
			['test', 'gen', 'sync', 'run'],
			listed
		);
		assert.ok(ok, 'the task caught each refusal');
		assert.deepEqual(invoked, ['gen']);
		assert.strictEqual(failures.length, 3);
		assert.strictEqual(listed.refusals, 3);
		for (const [i, name] of ['test', 'sync', 'run'].entries()) {
			const failure = failures[i];
			assert.ok(failure instanceof TaskError, name);
			assert.strictEqual(
				failure.message,
				`Task ${styleText('cyan', 'src/routes/b.task.ts')} invokes \`${name}\`, which gro.policy.json's ` +
					`tasks["src/routes/post.task.ts"].invokes doesn't list: list it there` +
					(node_command === null
						? '.'
						: `, or run \`${node_command}\` on the Node gro, unconfined.`)
			);
		}
	}
});

test("a builtin's own invokes are its grants', whatever task is listed", async () => {
	const listed = create_listed_task([]);
	const invoke_task = vi.fn((..._args: Array<unknown>) => Promise.resolve());
	const result = await run_task(
		create_test_deps({
			plan: { ...NODE_COMMAND_PLAN, listed_task: listed }
		}),
		{
			name: 'gen',
			id: '/p/gen.task.ts',
			mod: { task: { run: (ctx) => ctx.invoke_task('format') } }
		},
		{},
		{
			...(await create_mock_run_task_options()),
			invoke_task,
			grants: { invokes: { format: {} } }
		}
	);
	assert.ok(result.ok);
	assert.deepEqual(
		invoke_task.mock.calls.map((call) => call[1]),
		['format']
	);
	assert.strictEqual(listed.refusals, 0);
});
