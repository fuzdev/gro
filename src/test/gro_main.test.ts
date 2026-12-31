import { test, assert, vi, afterEach } from 'vitest';
import { Logger, configure_log_colors, configure_log_level } from '@fuzdev/fuz_util/log.ts';
import { configure_print_colors, st } from '@fuzdev/fuz_util/print.ts';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
	gro_main,
	log_cli_error,
	to_exit_code,
	to_grant_flags_unenforced_message
} from '#lib/gro_main.ts';
import { GRO_CLI_GRANTS } from '#lib/gro_builtin_tasks.ts';
import type { ImportModule } from '#lib/modules.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { ReportedError, TaskError } from '#lib/task_error.ts';
import type { TaskContext } from '#lib/task.ts';
import { NODE_COMMAND_PLAN } from '#lib/internal/node_platform.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_test_platform, create_throwing_handles, TEST_TIMEOUT_MD } from './test_helpers.ts';

afterEach(() => {
	vi.restoreAllMocks();
	stderr_writes = [];
	// `gro_main` configures fuz_util's defaults for the whole worker, so each goes back to the
	// setup's
	configure_log_colors(null);
	configure_print_colors(null);
	configure_log_level('off');
});

// what a run writes to the root's stderr, the throwing root's other handles left as they are
let stderr_writes: Array<string> = [];

const run = async (
	args: Array<string>,
	version = '0.0.0-test',
	package_json = '{"name": "x"}',
	project: {
		gro_config?: string;
		import_module?: ImportModule;
		colors?: { stdout: boolean; stderr: boolean };
		log_level?: string;
		grant_flags?: ReadonlyArray<string> | null;
	} = {}
): Promise<void> => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_main_'));
	try {
		writeFileSync(join(dir, 'package.json'), package_json);
		if (project.gro_config !== undefined) {
			writeFileSync(join(dir, 'gro.config.ts'), project.gro_config);
		}
		mkdirSync(join(dir, 'src'));
		await gro_main({
			args,
			grant_flags: project.grant_flags ?? null,
			fs_paths: await create_project_fs_paths(dir),
			import_module: project.import_module ?? import_module_node,
			...create_throwing_handles(),
			stdout: { colors: project.colors?.stdout ?? false } as never,
			stderr: {
				colors: project.colors?.stderr ?? false,
				write: (data: string) => {
					stderr_writes.push(data);
					return Promise.resolve(true);
				}
			} as never,
			platform: { ...create_test_platform(), gro: { version, dir: null } },
			plan: NODE_COMMAND_PLAN,
			log_level: project.log_level
		});
	} finally {
		rmSync(dir, { recursive: true });
	}
};

test("`--version` prints the version of the Gro the root's platform names", async () => {
	const info = vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	await run(['--version'], '9.8.7-test');
	assert.ok(info.mock.calls.some((call) => String(call[0]).includes('9.8.7-test')));
});

test('colors the logger and `st` only when both output streams are colored', async () => {
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	for (const [stdout, stderr] of [
		[true, true],
		[true, false],
		[false, true],
		[false, false]
	] as const) {
		// configured the other way first, so each run's own decision is what's read
		configure_log_colors(!(stdout && stderr));
		configure_print_colors(stdout && stderr ? null : (_, text) => `<${text}>`);
		await run(['--version'], undefined, undefined, { colors: { stdout, stderr } });
		const colors = stdout && stderr;
		assert.strictEqual(new Logger('x').colors, colors, `${stdout} ${stderr}`);
		assert.strictEqual(
			st('red', 'a'),
			colors ? '\u001b[31ma\u001b[39m' : 'a',
			`${stdout} ${stderr}`
		);
	}
});

test('colors are configured before the grant flags are read, so their usage error is colored', async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	await run(['--allow-read=.', 'check'], undefined, undefined, {
		colors: { stdout: true, stderr: true }
	}).catch(() => undefined);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), '\u001b[31m`--allow-read=.` comes before');
});

test("the root's log level sets every logger's, unset leaving fuz_util's default", async () => {
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	await run(['--version'], undefined, undefined, { log_level: 'error' });
	assert.strictEqual(new Logger('x').level, 'error');
	await run(['--version'], undefined, undefined, { log_level: 'warn' });
	assert.strictEqual(new Logger('x').level, 'warn');
	const default_level = (configure_log_level(null), new Logger('x').level);
	configure_log_level('off');
	for (const log_level of [undefined, '']) {
		await run(['--version'], undefined, undefined, { log_level });
		assert.strictEqual(new Logger('x').level, default_level, String(log_level));
	}
});

test('a log level that is none is a usage error before the config loads', async () => {
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	const imported: Array<string> = [];
	for (const log_level of ['bogus', 'toString', 'INFO']) {
		let thrown: unknown;
		try {
			await run(['--version'], undefined, undefined, {
				log_level,
				gro_config: 'export default {};\n',
				import_module: (id) => {
					imported.push(id);
					return import_module_node(id);
				}
			});
		} catch (e) {
			thrown = e;
		}
		assert.instanceOf(thrown, TaskError, log_level);
		assert.strictEqual(
			thrown.message,
			`\`PUBLIC_LOG_LEVEL\` is '${log_level}', not one of off, error, warn, info, debug`
		);
	}
	assert.deepEqual(imported, []);
	// the level the setup configured is kept
	assert.strictEqual(new Logger('x').level, 'off');
	// the config loads with a level that is one
	await run(['--version'], undefined, undefined, {
		log_level: 'info',
		gro_config: 'export default {};\n',
		import_module: (id) => {
			imported.push(id);
			return import_module_node(id);
		}
	});
	assert.ok(
		imported.some((id) => id.endsWith('/gro.config.ts')),
		String(imported)
	);
});

test('a usage error is reported once, with no stack, and thrown as reported', async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	let thrown: unknown;
	try {
		await run(['task', '--a', 'x.task.ts']);
	} catch (e) {
		thrown = e;
	}
	assert.instanceOf(thrown, ReportedError);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), 'takes no flags before the path');
});

test('an unknown builtin is reported and thrown as reported', async () => {
	vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	let thrown: unknown;
	try {
		await run(['no_such_builtin']);
	} catch (e) {
		thrown = e;
	}
	assert.instanceOf(thrown, ReportedError);
});

test("to_exit_code reads a task error's code, its own or its cause's, else 1", () => {
	assert.strictEqual(to_exit_code(new TaskError('x', { exit_code: 3 })), 3);
	assert.strictEqual(to_exit_code(new ReportedError(undefined, { cause: { exit_code: 7 } })), 7);
	assert.strictEqual(to_exit_code(Object.assign(Error('x'), { exit_code: 256 })), 1);
	assert.strictEqual(to_exit_code(Object.assign(Error('x'), { exit_code: 1.5 })), 1);
	// a cause's code counts only for a failure `invoke_task` reported
	const inner = new TaskError('inner', { exit_code: 9 });
	assert.strictEqual(to_exit_code(new TaskError('outer', { cause: inner })), 1);
	assert.strictEqual(to_exit_code(new ReportedError(undefined, { cause: inner })), 9);
	assert.strictEqual(to_exit_code(undefined), 1);
	assert.strictEqual(to_exit_code(Error('x')), 1);
});

test('log_cli_error logs a task error without its stack and a reported one not at all', () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	log_cli_error(new ReportedError(), 'origin');
	assert.strictEqual(error.mock.calls.length, 0);
	log_cli_error(new TaskError('the message'), 'origin');
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), 'the message');
	// under `gro`, as the CLI's usage errors print, not the error's class or the origin
	assert.strictEqual((error.mock.contexts[0] as Logger).label, 'gro');
	assert.notInclude(String(error.mock.calls[0]![0]), 'at ');
	log_cli_error(null, 'origin');
	assert.include(String(error.mock.calls[1]![0]), 'Unknown error: null');
	log_cli_error(Error('boom'), 'origin');
	assert.include(String(error.mock.calls[2]![0]), 'boom');
});

test('grant flags warn once on stderr that they confine nothing, and the command runs without them', async () => {
	const warn = vi.spyOn(Logger.prototype, 'warn').mockImplementation(() => undefined);
	const info = vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	await run(['task', '--allow-read=.', '-A']);
	// straight to the root's stderr, never through a logger a log level could quiet
	assert.deepEqual(stderr_writes, [
		to_grant_flags_unenforced_message(['--allow-read=.', '-A']) + '\n'
	]);
	assert.strictEqual(warn.mock.calls.length, 0);
	assert.strictEqual(
		to_grant_flags_unenforced_message(['--allow-read=.', '-A']),
		'grant flags have no effect on the Node gro, which confines nothing: `--allow-read`, `-A`'
	);
	// a flag given twice is named once, where it first comes
	assert.strictEqual(
		to_grant_flags_unenforced_message(['--allow-read=a', '--allow-net=b', '--allow-read=c=d']),
		'grant flags have no effect on the Node gro, which confines nothing: `--allow-read`, `--allow-net`'
	);
	// a name's controls print escaped
	assert.strictEqual(
		to_grant_flags_unenforced_message(['--allow-\u001b=a']),
		'grant flags have no effect on the Node gro, which confines nothing: `--allow-\\u{1b}`'
	);
	// `gro task` with no path, listing the empty `src/`
	assert.ok(info.mock.calls.some((call) => String(call[0]).includes('No tasks found')));
});

test('no part of an `--allow-net` list is printed, warned of or refused, nor of any flag warned of', async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	const secret = '--allow-net=https://u:pw@x/';
	const warning =
		'grant flags have no effect on the Node gro, which confines nothing: `--allow-net`\n';
	for (const [args, warned, refused] of [
		// each grant flag that takes a list, warned of
		...['env', 'read', 'write', 'net', 'run', 'run-in', 'run-env', 'run-write'].map(
			(name) =>
				[
					['task', `--allow-${name}=https://u:pw@x/`],
					warning.replace('--allow-net', `--allow-${name}`),
					null
				] as const
		),
		// and each refusal and hint that names an `--allow-net`
		[
			[secret, 'task'],
			null,
			'`--allow-net=…` comes before the command: grant flags go right after the command word, ' +
				'like `gro task --allow-net=…`'
		],
		[
			['task', 'src/x.task.ts', secret],
			null,
			"`--allow-net=…` is the command's own arg where it is, not a grant: " +
				'grant flags go right after the command word, like `gro task --allow-net=… src/x.task.ts`'
		],
		[
			['task', secret, '--x', 'src/x.task.ts'],
			warning,
			'`gro task` takes no flags before the path, so flags for the task go after it: ' +
				'`gro task --allow-net=… src/x.task.ts --x`'
		],
		[
			['run', secret, '--x', 'x.ts'],
			warning,
			'`gro run` takes no flags before the path, so flags for the script go after it: ' +
				'`gro run --allow-net=… x.ts --x`'
		],
		// a flag the run was given beside it prints as typed
		[
			['task', '--allow-read=.', 'src/x.task.ts', secret],
			warning.replace('--allow-net', '--allow-read'),
			'like `gro task --allow-read=. --allow-net=… src/x.task.ts`'
		],
		// the list typed after a space, which a hint would print whole
		[
			['--allow-net', 'https://u:pw@x/', 'run', 'x.ts'],
			null,
			'`--allow-net` takes a list after `=`, like `--allow-net=example.com`: `--allow-net`'
		],
		[
			['task', '--allow-read=.', 'src/x.task.ts', '--allow-net', 'https://u:pw@x/'],
			warning.replace('--allow-net', '--allow-read'),
			'`--allow-net` takes a list after `=`, like `--allow-net=example.com`: `--allow-net`'
		],
		// a name that starts with it, and one with no `=` before what follows
		[['task', '--allow-nets=https://u:pw@x/'], null, '`--allow-nets=…` is no grant flag'],
		[['task', '--allow-net:https://u:pw@x/'], null, '`--allow-net…` is no grant flag'],
		[['task', '--allow-net\nhttps://u:pw@x/?a=b'], null, '`--allow-net…` is no grant flag']
	] as const) {
		error.mockClear();
		stderr_writes.length = 0;
		let thrown: unknown;
		try {
			await run([...args]);
		} catch (e) {
			thrown = e;
		}
		const errors = error.mock.calls.map((call) => String(call[0]));
		const label = args.join(' ');
		assert.deepEqual(stderr_writes, warned === null ? [] : [warned], label);
		assert.strictEqual(thrown instanceof ReportedError, refused !== null, label);
		assert.strictEqual(errors.length, refused === null ? 0 : 1, label);
		if (refused !== null) assert.include(errors[0]!, refused);
		assert.notMatch([...stderr_writes, ...errors].join(''), /https|u:|pw|@x/, label);
	}
});

test('no grant flags, no warning', async () => {
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	await run(['task']);
	assert.deepEqual(stderr_writes, []);
});

test("a refused task path's hint keeps the grant flags the run was given", async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	let thrown: unknown;
	try {
		await run(['task', '--allow-read=.', '--x', 'x.task.ts']);
	} catch (e) {
		thrown = e;
	}
	assert.instanceOf(thrown, ReportedError);
	assert.include(String(error.mock.calls[0]![0]), '`gro task --allow-read=. x.task.ts --x`');
});

test('grant flags the root split off and enforces are named in a hint, as written and in order, and never warned of', async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	const grant_flags = ['--allow-read=.', '--allow-env=B'];
	for (const [args, hint] of [
		[
			['task', 'src/x.task.ts', '--allow-env=HOME'],
			'like `gro task --allow-read=. --allow-env=B --allow-env=HOME src/x.task.ts`'
		],
		[['task', '--x', 'x.task.ts'], ': `gro task --allow-read=. --allow-env=B x.task.ts --x`']
	] as const) {
		error.mockClear();
		let thrown: unknown;
		try {
			await run([...args], undefined, undefined, {
				grant_flags,
				gro_config: "throw Error('the config loaded');"
			});
		} catch (e) {
			thrown = e;
		}
		assert.instanceOf(thrown, ReportedError);
		assert.strictEqual(error.mock.calls.length, 1);
		assert.ok(String(error.mock.calls[0]![0]).endsWith(hint), String(error.mock.calls[0]![0]));
	}
	assert.deepEqual(stderr_writes, []);
});

test("a grant flag after the command's args is a usage error before the config loads", async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	let thrown: unknown;
	try {
		await run(['task', 'src/x.task.ts', '--allow-env=HOME'], undefined, undefined, {
			gro_config: "throw Error('the config loaded');"
		});
	} catch (e) {
		thrown = e;
	}
	assert.instanceOf(thrown, ReportedError);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), 'like `gro task --allow-env=HOME src/x.task.ts`');
});

test('a misspelled grant flag is a usage error before anything runs', async () => {
	const error = vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined);
	let thrown: unknown;
	try {
		await run(['task', '--allow-reed=.']);
	} catch (e) {
		thrown = e;
	}
	assert.instanceOf(thrown, ReportedError);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), 'is no grant flag');
});

test("an unsynced SvelteKit app's `--version` runs no program, as no sync precedes the command", async () => {
	const info = vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	// the root's spawn throws on any use, and a SvelteKit app never synced would want `svelte-kit`
	await run(
		['--version'],
		'1.2.3-test',
		'{"name": "x", "devDependencies": {"@sveltejs/kit": "*"}}'
	);
	assert.ok(info.mock.calls.some((call) => String(call[0]).includes('1.2.3-test')));
});

test("the CLI's row reads the project and loads its config, frozen", () => {
	assert.deepEqual(JSON.parse(JSON.stringify(GRO_CLI_GRANTS)), {
		fs: { read: ['.'] },
		project_modules: true
	});
	assert.ok(Object.isFrozen(GRO_CLI_GRANTS));
	assert.strictEqual(Object.getPrototypeOf(GRO_CLI_GRANTS), null);
});

test(
	"the project's config loads through the CLI's host, the row's project loader",
	async () => {
		vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
		const import_module = vi.fn<ImportModule>((id) => import_module_node(id));
		await run(['--version'], undefined, undefined, {
			gro_config: 'export default (cfg) => cfg;\n',
			import_module
		});
		assert.ok(import_module.mock.calls.some(([id]) => String(id).endsWith('/gro.config.ts')));
	},
	// Vitest transforms the config on import, slow on a loaded machine
	TEST_TIMEOUT_MD
);

test('on the Node gro a task that catches a failed read of the Svelte config or the module graph passes', async () => {
	vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined);
	const dir = mkdtempSync(join(tmpdir(), 'gro_main_'));
	const caught: Array<unknown> = [];
	const settle = async (promise: Promise<unknown>): Promise<void> => {
		try {
			await promise;
		} catch (error) {
			caught.push(error);
		}
	};
	try {
		writeFileSync(join(dir, 'package.json'), '{"name": "x"}');
		mkdirSync(join(dir, 'src'));
		writeFileSync(join(dir, 'src/x.task.ts'), '');
		const failing = (): Promise<never> => Promise.reject(new TaskError('unavailable'));
		await gro_main({
			args: ['task', 'src/x.task.ts'],
			grant_flags: null,
			fs_paths: await create_project_fs_paths(dir),
			...create_throwing_handles(),
			plan: NODE_COMMAND_PLAN,
			log_level: undefined,
			import_module: (id) =>
				id.endsWith('/src/x.task.ts')
					? Promise.resolve({
							task: {
								summary: 'catches',
								run: async (ctx: TaskContext) => {
									await settle(ctx.svelte_config);
									await settle(ctx.graph.modules());
								}
							}
						})
					: import_module_node(id),
			platform: {
				...create_test_platform(),
				load_svelte_config: failing,
				create_module_graph: () => ({
					modules: failing,
					dependents: failing,
					watch: failing,
					close: () => Promise.resolve()
				})
			}
		});
	} finally {
		rmSync(dir, { recursive: true });
	}
	// both caught, and `gro_main` resolved: the Node gro exits 0
	assert.strictEqual(caught.length, 2);
});
