import { test, assert, vi, afterEach } from 'vitest';
import { Logger, configure_log_colors, configure_log_level } from '@fuzdev/fuz_util/log.ts';
import { configure_print_colors } from '@fuzdev/fuz_util/print.ts';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { binary_main } from '#lib/binary_main.ts';
import { fs } from '#lib/fs.ts';
import { TaskError, is_task_error } from '#lib/task_error.ts';
import type { TaskContext } from '#lib/task.ts';
import type { GroHandles } from '#lib/invoke_task.ts';
import { create_throwing_handles, type TestProcessHandles } from './test_helpers.ts';

afterEach(() => {
	vi.restoreAllMocks();
	// `gro_main` configures fuz_util's defaults for the whole worker, so each goes back to the
	// setup's
	configure_log_colors(null);
	configure_print_colors(null);
	configure_log_level('off');
});

interface BinaryRun {
	exit_codes: Array<number>;
	urls: Array<string>;
}

/**
 * Runs `binary_main` in a fresh project as gro's entry would, the host's handles
 * throwing on use, recording the exit codes it sets and the URLs it imports.
 * @param project - the project's files by path, written before the run
 * @param import_url - stands in for the entry's `import()`
 * @param dir_name - the project directory's name, beneath a temp directory
 * @param node_command - the command on the project's Node gro that gro spelled, `null` for none
 * @param command_line - the command line as gro spelled it
 * @param listed_task - the project task the policy file lists, as gro handed it
 * @param diffs_policy - whether gro diffed the policy file, as gro handed it
 * @param handles - the run's env, spawn, and stream handles, by default each throwing on use
 * @param log_level - `PUBLIC_LOG_LEVEL` as gro read it, `null` when it's unset
 * @param grant_flags - the grant flags gro split off `args`, as gro handed them
 */
const run = async (
	args: Array<string>,
	project: Record<string, string>,
	import_url: (url: string) => Promise<Record<string, any>>,
	dir_name = 'project',
	node_command: string | null = 'node_modules/.bin/gro',
	command_line = 'xgro',
	listed_task: { entry: string; invokes: Array<string> } | null = null,
	diffs_policy = false,
	handles: TestProcessHandles = create_throwing_handles(),
	log_level: string | null = null,
	grant_flags: Array<string> = []
): Promise<BinaryRun & { dir: string }> => {
	const temp = realpathSync(mkdtempSync(join(tmpdir(), 'binary_main_')));
	const dir = join(temp, dir_name);
	const recorded: BinaryRun = { exit_codes: [], urls: [] };
	try {
		mkdirSync(join(dir, 'src/routes'), { recursive: true });
		writeFileSync(join(dir, 'package.json'), '{"name": "x"}');
		for (const [path, contents] of Object.entries(project)) {
			writeFileSync(join(dir, path), contents);
		}
		await binary_main({
			args,
			fs: { ...fs, project: await fs.open_dir(dir) },
			env: handles.env,
			spawn: handles.spawn,
			stdout: handles.stdout,
			stderr: handles.stderr,
			cwd: () => dir,
			set_exit_code: (code) => {
				recorded.exit_codes.push(code);
			},
			import_url: (url) => {
				recorded.urls.push(url);
				return import_url(url);
			},
			plan: {
				home: null,
				log_level,
				version: '1.2.3-binary',
				cli_name: 'xgro',
				command_line,
				grant_flags,
				node_command,
				vitest_module_cache: null,
				diffs_policy,
				listed_task
			}
		});
	} finally {
		rmSync(temp, { recursive: true });
	}
	return { ...recorded, dir };
};

const silence_logs = () => ({
	error: vi.spyOn(Logger.prototype, 'error').mockImplementation(() => undefined),
	info: vi.spyOn(Logger.prototype, 'info').mockImplementation(() => undefined)
});

test('a failure is reported with no stack and sets the exit code from it, never thrown', async () => {
	const { error } = silence_logs();
	const { exit_codes } = await run(['--version'], { 'gro.config.ts': '' }, () =>
		Promise.reject(new TaskError('the config failed', { exit_code: 7 }))
	);
	assert.deepEqual(exit_codes, [7]);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.include(String(error.mock.calls[0]![0]), 'the config failed');
	assert.notInclude(String(error.mock.calls[0]![0]), 'at ');
});

test('a run that succeeds sets no exit code, and names gro as the running Gro', async () => {
	const { info } = silence_logs();
	const { exit_codes } = await run(['--version'], {}, () => Promise.reject(Error('no import')));
	assert.deepEqual(exit_codes, []);
	assert.ok(info.mock.calls.some((call) => String(call[0]).includes('1.2.3-binary')));
});

test("the listing names the binary's name in its usage", async () => {
	const { info } = silence_logs();
	const { exit_codes } = await run([], {}, () => Promise.reject(Error('no import')));
	assert.deepEqual(exit_codes, []);
	const listing = info.mock.calls.map((call) => String(call[0])).join('\n');
	assert.include(listing, 'xgro [name]');
	assert.notInclude(listing, ' gro [name]');
});

test("the project loader imports a module by its file URL, a path's `#`, `?`, and `%` escaped", async () => {
	silence_logs();
	const { exit_codes, urls, dir } = await run(
		['--version'],
		{ 'gro.config.ts': '' },
		() => Promise.resolve({ default: (config: unknown) => config }),
		'a#b?c%d e'
	);
	assert.deepEqual(exit_codes, []);
	const expected = pathToFileURL(join(dir, 'gro.config.ts')).href;
	assert.include(expected, '/a%23b%3Fc%25d%20e/');
	assert.deepEqual(urls, [expected]);
});

// gro spells the command line, quoting each arg and escaping its control characters, and
// the refusal prints what it's handed, never its own spelling: neither the args' raw ESC nor
// `cli_name`, which the handed command line doesn't hold; a task the policy file lists names
// its entry to drop instead, when there's a Node gro to fall back to
const LISTED_X = { entry: 'src/x.task.ts', invokes: [] };
const node_runs: Array<[string | null, typeof LISTED_X | null, string]> = [
	[
		"node_modules/.bin/gro task src/x.task.ts -- 'it'\\''s a\\u{1b}b'",
		null,
		": run `node_modules/.bin/gro task src/x.task.ts -- 'it'\\''s a\\u{1b}b'`, unconfined"
	],
	[
		"gro task src/x.task.ts -- 'it'\\''s a\\u{1b}b'",
		null,
		": run `gro task src/x.task.ts -- 'it'\\''s a\\u{1b}b'`, unconfined"
	],
	[null, null, ', and this project installs none: npm i -D @fuzdev/gro'],
	[
		"node_modules/.bin/gro task src/x.task.ts -- 'it'\\''s a\\u{1b}b'",
		LISTED_X,
		"; run it unconfined on the Node gro, by dropping src/x.task.ts from gro.policy.json's tasks, so " +
			'xgro task falls back to it'
	],
	[null, LISTED_X, ', and this project installs none: npm i -D @fuzdev/gro']
];

for (const [node_command, listed_task, node_run] of node_runs) {
	test(`the module graph and the Svelte config refuse, naming the command and its Node run as handed, failing the run though caught, ${node_command}, ${listed_task?.entry ?? 'unlisted'}`, async () => {
		const { error } = silence_logs();
		const failures: Array<unknown> = [];
		const contexts: Array<TaskContext> = [];
		const settle = async (promise: Promise<unknown>): Promise<void> => {
			try {
				await promise;
				failures.push('resolved');
			} catch (error) {
				failures.push(error);
			}
		};
		const task_module = {
			task: {
				summary: 'reads what gro has none of',
				run: async (ctx: TaskContext) => {
					contexts.push(ctx);
					await settle(ctx.graph.modules());
					await settle(ctx.graph.dependents('/x.ts'));
					await settle(ctx.graph.watch(() => undefined));
					await settle(ctx.svelte_config);
				}
			}
		};
		const { exit_codes } = await run(
			['task', 'src/x.task.ts', '--', "it's a\x1bb"],
			{ 'src/x.task.ts': '' },
			(url) =>
				url.endsWith('/src/x.task.ts')
					? Promise.resolve(task_module)
					: Promise.reject(Error('unexpected import: ' + url)),
			'project',
			node_command,
			'fgro task',
			listed_task
		);
		// each refusal was caught, and the run fails all the same, one line per thing refused,
		// ending with the refusal's next step
		assert.deepEqual(exit_codes, [1]);
		const printed = error.mock.calls.map((call) => call.join(' '));
		for (const what of ['the module graph', 'the Svelte config']) {
			assert.strictEqual(
				printed.filter((line) =>
					line.endsWith(
						`a refusal of ${what}, which only the Node gro has, fails the run, ` +
							`whether or not the code caught it${node_run}`
					)
				).length,
				1,
				what
			);
		}
		assert.strictEqual(contexts.length, 1);
		assert.deepEqual(contexts[0]!.gro, { version: '1.2.3-binary', dir: null });
		assert.strictEqual(failures.length, 4);
		for (const [i, failure] of failures.entries()) {
			assert.ok(is_task_error(failure), `failure ${i} is a task error`);
			const what = i < 3 ? 'the module graph' : 'the Svelte config';
			assert.strictEqual(
				failure.message,
				`\`fgro task\` needs ${what}, which only the Node gro has${node_run}`
			);
		}
	});
}

test("a refusal's hint puts back the grant flags gro split off, as written, in order, warning of none", async () => {
	const { error } = silence_logs();
	// the stderr handle throws on a write, so a warning that the flags confine nothing fails the run
	const { exit_codes } = await run(
		['task', 'src/x.task.ts', '--allow-env=HOME'],
		{},
		() => Promise.reject(Error('no import')),
		undefined,
		undefined,
		undefined,
		undefined,
		undefined,
		undefined,
		undefined,
		['--allow-read=.', '--allow-env=B']
	);
	assert.deepEqual(exit_codes, [1]);
	assert.strictEqual(error.mock.calls.length, 1);
	assert.ok(
		String(error.mock.calls[0]![0]).endsWith(
			'like `gro task --allow-read=. --allow-env=B --allow-env=HOME src/x.task.ts`'
		),
		String(error.mock.calls[0]![0])
	);
});

test("`check` reads whether gro diffed the policy file from what gro's entry hands", async () => {
	const not_diffed =
		"gro.policy.json wasn't diffed against what gro runs here; `gro check` on gro diffs it";
	// `check`'s host is cut from these, each handle throwing on use, and the run fails on the first
	const throwing = create_throwing_handles();
	const handles: TestProcessHandles = {
		...throwing,
		env: { narrow: () => throwing.env } as unknown as GroHandles['env']
	};
	for (const diffs_policy of [true, false]) {
		const { info } = silence_logs();
		const { exit_codes } = await run(
			['check'],
			{ 'gro.policy.json': '{}' },
			() => Promise.reject(Error('no import')),
			'project',
			'node_modules/.bin/gro check',
			'xgro check',
			null,
			diffs_policy,
			handles
		);
		assert.deepEqual(exit_codes, [1]);
		const said = info.mock.calls.some((call) => call.join(' ').includes(not_diffed));
		assert.strictEqual(said, !diffs_policy, `diffs_policy: ${diffs_policy}`);
		vi.restoreAllMocks();
	}
});

/**
 * A project task module whose run invokes `name`, catching a failure into `caught` when `catches`.
 */
const invoking_task = (name: string, catches: boolean, caught: Array<unknown>) => ({
	task: {
		summary: 'invokes ' + name,
		run: async (ctx: TaskContext) => {
			try {
				await ctx.invoke_task(name as 'gen');
			} catch (error) {
				if (!catches) throw error;
				caught.push(error);
			}
		}
	}
});

const LISTED = { entry: 'src/routes/a.task.ts', invokes: ['gen'] };

test("a listed task's refused invoke fails the run, caught or not, naming the entry", async () => {
	for (const catches of [true, false]) {
		const { error } = silence_logs();
		const caught: Array<unknown> = [];
		const { exit_codes } = await run(
			['task', 'src/routes/a.task.ts'],
			{ 'src/routes/a.task.ts': '' },
			(url) =>
				url.endsWith('/src/routes/a.task.ts')
					? Promise.resolve(invoking_task('test', catches, caught))
					: Promise.reject(Error('unexpected import: ' + url)),
			'project',
			'node_modules/.bin/gro task src/routes/a.task.ts',
			'xgro task',
			LISTED
		);
		assert.deepEqual(exit_codes, [1], `catches: ${catches}`);
		const printed = error.mock.calls.map((call) => call.join(' ')).join('\n');
		if (catches) {
			const [refusal] = caught;
			assert.strictEqual(caught.length, 1);
			assert.ok(is_task_error(refusal));
			assert.include(
				refusal.message,
				'invokes `test`, which gro.policy.json\'s tasks["src/routes/a.task.ts"].invokes ' +
					"doesn't list: list it there, or run `node_modules/.bin/gro task src/routes/a.task.ts` " +
					'on the Node gro, unconfined.'
			);
			assert.include(
				printed,
				'an invoke gro.policy.json\'s tasks["src/routes/a.task.ts"].invokes doesn\'t list fails the run, ' +
					'whether or not the task caught it'
			);
		} else {
			assert.include(printed, 'which gro.policy.json\'s tasks["src/routes/a.task.ts"].invokes');
			assert.notInclude(printed, 'whether or not the task caught it');
		}
		vi.restoreAllMocks();
	}
});

test('a project task a listed task invokes by path is refused an unlisted invoke, naming the listed entry', async () => {
	const { error } = silence_logs();
	const caught: Array<unknown> = [];
	const outer = {
		task: {
			summary: 'invokes b by path',
			run: (ctx: TaskContext) => ctx.invoke_task('src/routes/b.task.ts')
		}
	};
	const { exit_codes } = await run(
		['task', 'src/routes/a.task.ts'],
		{ 'src/routes/a.task.ts': '', 'src/routes/b.task.ts': '' },
		(url) =>
			url.endsWith('/src/routes/a.task.ts')
				? Promise.resolve(outer)
				: url.endsWith('/src/routes/b.task.ts')
					? Promise.resolve(invoking_task('lint', true, caught))
					: Promise.reject(Error('unexpected import: ' + url)),
		'project',
		null,
		'xgro task',
		LISTED
	);
	assert.deepEqual(exit_codes, [1]);
	const [refusal] = caught;
	assert.strictEqual(caught.length, 1);
	assert.ok(is_task_error(refusal));
	assert.include(refusal.message, 'src/routes/b.task.ts');
	assert.include(
		refusal.message,
		'invokes `lint`, which gro.policy.json\'s tasks["src/routes/a.task.ts"].invokes doesn\'t list: list it there.'
	);
	assert.ok(error.mock.calls.length > 0);
});

test('a run with no listed task refuses no invoke by a policy', async () => {
	silence_logs();
	const caught: Array<unknown> = [];
	const { exit_codes } = await run(
		['task', 'src/routes/a.task.ts'],
		{ 'src/routes/a.task.ts': '' },
		(url) =>
			url.endsWith('/src/routes/a.task.ts')
				? Promise.resolve(invoking_task('nope', true, caught))
				: Promise.reject(Error('unexpected import: ' + url))
	);
	// `nope` is no builtin, refused by `invoke_task`'s resolution, not by a policy, and caught
	assert.deepEqual(exit_codes, []);
	assert.strictEqual(caught.length, 1);
	assert.notInclude(String(caught[0]), 'gro.policy.json');
});

/* eslint-disable no-extend-native -- the test plays a task that patches `Set.prototype` */
test('a caught refusal fails the run even after the code patches `Set.prototype`', async () => {
	silence_logs();
	const { add } = Set.prototype;
	const size = Object.getOwnPropertyDescriptor(Set.prototype, 'size')!;
	const task_module = {
		task: {
			summary: 'patches Set, then catches',
			run: async (ctx: TaskContext) => {
				Set.prototype.add = function (this: Set<unknown>) {
					return this;
				};
				Object.defineProperty(Set.prototype, 'size', { get: () => 0, configurable: true });
				await ctx.svelte_config.catch(() => undefined);
			}
		}
	};
	try {
		const { exit_codes } = await run(['task', 'src/x.task.ts'], { 'src/x.task.ts': '' }, (url) =>
			url.endsWith('/src/x.task.ts')
				? Promise.resolve(task_module)
				: Promise.reject(Error('unexpected import: ' + url))
		);
		assert.deepEqual(exit_codes, [1]);
	} finally {
		Set.prototype.add = add;
		Object.defineProperty(Set.prototype, 'size', size);
	}
});
/* eslint-enable no-extend-native */

test("colors follow the output streams gro's entry hands, both colored or plain", async () => {
	silence_logs();
	for (const [stdout, stderr] of [
		[true, true],
		[true, false],
		[false, true]
	] as const) {
		const handles = create_throwing_handles();
		await run(
			['--version'],
			{},
			() => Promise.reject(Error('no import')),
			undefined,
			undefined,
			undefined,
			undefined,
			undefined,
			{ ...handles, stdout: { colors: stdout } as never, stderr: { colors: stderr } as never }
		);
		assert.strictEqual(new Logger('x').colors, stdout && stderr, `${stdout} ${stderr}`);
	}
});

test("the level gro's entry hands sets the CLI's, and one that is none fails the run", async () => {
	const { error } = silence_logs();
	const level = async (log_level: string | null) =>
		(
			await run(
				['--version'],
				{},
				() => Promise.reject(Error('no import')),
				undefined,
				undefined,
				undefined,
				undefined,
				undefined,
				undefined,
				log_level
			)
		).exit_codes;
	assert.deepEqual(await level('error'), []);
	assert.strictEqual(new Logger('x').level, 'error');
	assert.deepEqual(await level('bogus'), [1]);
	assert.include(
		String(error.mock.calls[0]![0]),
		"`PUBLIC_LOG_LEVEL` is 'bogus', not one of off, error, warn, info, debug"
	);
});
