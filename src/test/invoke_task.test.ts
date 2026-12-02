import { describe, test, assert, vi, afterEach, beforeEach } from 'vitest';
import { chmodSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { Logger } from '@fuzdev/fuz_util/log.ts';
import { dirname, join, relative } from 'node:path';

import {
	BUILTIN_OWN_SECTION_READERS,
	BUILTIN_PLUGIN_RUNNERS,
	BUILTIN_TOOL_SECTION_READERS,
	invoke_cli,
	invoke_task,
	resolve_task,
	type InvokeTaskOptions
} from '#lib/invoke_task.ts';
import { run_task } from '#lib/run_task.ts';
import { log_builtin_tasks, log_error_reasons, log_tasks } from '#lib/task_logging.ts';
import { create_empty_gro_config, type GroConfig } from '#lib/gro_config.ts';
import { ReportedError } from '#lib/task_error.ts';
import { GRO_BUILTIN_TASK_GRANTS, GRO_BUILTIN_TASK_SUMMARIES } from '#lib/gro_builtin_tasks.ts';
import { to_task_args, type CliTaskArgs } from '#lib/task_args.ts';
import type { ImportModule } from '#lib/modules.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_throwing_builtin_host_root, paths, create_test_platform } from './test_helpers.ts';

vi.mock('#lib/run_task.ts', () => ({
	run_task: vi.fn(async () => ({ ok: true }))
}));

vi.mock('#lib/task_logging.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/task_logging.ts')>()),
	log_builtin_tasks: vi.fn(),
	log_tasks: vi.fn(),
	log_error_reasons: vi.fn()
}));

let dir: string;

beforeEach(() => {
	dir = mkdtempSync(join(tmpdir(), 'gro_invoke_task_'));
});

afterEach(() => {
	rmSync(dir, { recursive: true, force: true });
	vi.clearAllMocks();
});

const write_tasks = (files: Array<string>): void => {
	for (const file of files) {
		const id = join(dir, file);
		mkdirSync(dirname(id), { recursive: true });
		writeFileSync(id, `export const task = {summary: 'does ${file}', run: () => {}};\n`);
	}
};

const config: GroConfig = create_empty_gro_config();

const cli_task_args = (
	task_name: string,
	task_path: string | null = null,
	args: CliTaskArgs['args'] = {}
): CliTaskArgs => ({ task_name, task_path, args });

// resolves through a real `FsPaths` whose project is `root`, the temp project by default
const resolve = async (task_name: string, root: string = dir) =>
	resolve_task(await create_project_fs_paths(root), task_name);

// invokes the CLI with a real `FsPaths` whose project is the cwd when called, as the CLI's is
const cli = async (
	task_args: CliTaskArgs,
	cli_config: GroConfig,
	raw_rest_args: ReadonlyArray<string> = []
): Promise<void> =>
	invoke_cli(
		await create_project_fs_paths(process.cwd()),
		task_args,
		cli_config,
		raw_rest_args,
		import_module_node,
		create_throwing_builtin_host_root(),
		create_test_platform()
	);

const error_text = (): string =>
	vi
		.mocked(log_error_reasons)
		.mock.calls.flatMap((c) => c[1])
		.join('\n');

describe('resolve_task', () => {
	test.skipIf(process.getuid?.() === 0)(
		'a task path that can not be read is a reason naming the error',
		async () => {
			mkdirSync(join(dir, 'locked'));
			chmodSync(join(dir, 'locked'), 0o000);
			try {
				const resolved = await resolve('locked/x.task.ts');
				assert.ok(!resolved.ok);
				assert.match(
					resolved.reasons.join('\n'),
					/Can't read `locked\/x\.task\.ts`: permission_denied/
				);
			} finally {
				chmodSync(join(dir, 'locked'), 0o700);
			}
		}
	);

	test('a bare name is a builtin', async () => {
		const resolved = await resolve('check');
		assert.deepEqual(resolved, { ok: true, id: null, name: 'check' });
	});

	test('a bare name is never a project task, even when one exists by that name', async () => {
		write_tasks(['src/lib/check.task.ts', 'src/lib/greet.task.ts', 'greet.task.ts']);
		const resolved = await resolve('check');
		assert.ok(resolved.ok);
		assert.strictEqual(resolved.id, null);
		assert.ok(!(await resolve('greet')).ok);
	});

	test('an unknown name lists the builtins and hints the path, saying the file is missing', async () => {
		const resolved = await resolve('greet');
		assert.ok(!resolved.ok);
		assert.strictEqual(resolved.reasons[0], 'No builtin `greet`.');
		assert.include(resolved.reasons[1], 'Builtins: build, changeset, check,');
		assert.strictEqual(
			resolved.reasons[2],
			'Project tasks run by path, like `gro task src/lib/greet.task.ts` (no file there).'
		);
	});

	test('an unknown name says when the hinted file exists', async () => {
		write_tasks(['src/lib/greet.task.ts']);
		const resolved = await resolve('greet');
		assert.ok(!resolved.ok);
		assert.strictEqual(
			resolved.reasons[2],
			'`src/lib/greet.task.ts` exists, run it by path: `gro task src/lib/greet.task.ts`'
		);
	});

	test('a name that could not be a file stem gets no path hint', async () => {
		const resolved = await resolve('task.ts');
		assert.deepEqual(resolved, {
			ok: false,
			reasons: [
				'No builtin `task.ts`.',
				`Builtins: ${Object.keys(GRO_BUILTIN_TASK_SUMMARIES).join(', ')}`
			]
		});
	});

	test('`task` is the CLI verb, not a builtin, naming the path form', async () => {
		assert.deepEqual(await resolve('task'), {
			ok: false,
			reasons: [
				'`task` is the CLI verb `gro task <path>`, not a builtin: ' +
					'invoke a project task by its path, like `src/lib/foo.task.ts`.'
			]
		});
	});

	test('the `gro/` prefix errors naming the plain builtin', async () => {
		const resolved = await resolve('gro/check');
		assert.deepEqual(resolved, {
			ok: false,
			reasons: [
				'The `gro/` prefix is removed, builtins are plain names: use `check`, as in `gro check`.'
			]
		});
		const unknown = await resolve('gro/greet');
		assert.deepEqual(unknown, {
			ok: false,
			reasons: ["The `gro/` prefix is removed, and there's no builtin `greet`."]
		});
		assert.deepEqual(await resolve('gro/'), {
			ok: false,
			reasons: ['The `gro/` prefix is removed, builtins are plain names: run `gro` to list them.']
		});
	});

	test('a path needs a task suffix, with no probing, hinting what exists', async () => {
		write_tasks(['src/lib/greet.task.ts', 'src/lib/hi.task.js', 'src/lib/hi/a.task.ts']);
		const not_a_task_path = (input: string) =>
			`\`${input}\` is not a task path: task paths end in \`.task.ts\` or \`.task.js\`.`;
		assert.deepEqual(await resolve('src/lib/greet'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/greet'),
				'Run the task file with `gro task src/lib/greet.task.ts`.'
			]
		});
		assert.deepEqual(await resolve('src/lib/hi'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/hi'),
				'Run the task file with `gro task src/lib/hi.task.js`. ' +
					"List the directory's tasks with `gro task src/lib/hi`."
			]
		});
		write_tasks(['src/lib/ok.task.ts']);
		assert.deepEqual(await resolve('src/lib/ok.task'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/ok.task'),
				'Run the task file with `gro task src/lib/ok.task.ts`.'
			]
		});
		assert.deepEqual(await resolve('src/lib/no.task'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/no.task'),
				'Nothing is at `src/lib/no.task`, `src/lib/no.task.ts`, or `src/lib/no.task.js`.'
			]
		});
		assert.deepEqual(await resolve('src/lib/hi/'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/hi/'),
				"List the directory's tasks with `gro task src/lib/hi/`."
			]
		});
		assert.deepEqual(await resolve('src/lib/missing'), {
			ok: false,
			reasons: [
				not_a_task_path('src/lib/missing'),
				'Nothing is at `src/lib/missing`, `src/lib/missing.task.ts`, or `src/lib/missing.task.js`.'
			]
		});
		// a file without a task suffix needs no more than the suffix rule
		writeFileSync(join(dir, 'src/lib/plain.ts'), '');
		assert.deepEqual(await resolve('src/lib/plain.ts'), {
			ok: false,
			reasons: [not_a_task_path('src/lib/plain.ts')]
		});
	});

	test('a task path naming a directory is not a task file', async () => {
		mkdirSync(join(dir, 'src/lib/x.task.ts'), { recursive: true });
		assert.deepEqual(await resolve('src/lib/x.task.ts'), {
			ok: false,
			reasons: ["`src/lib/x.task.ts` is not a task file: it's a directory or a special file."]
		});
	});

	test('a path is relative to the root, `./` optional, absolute accepted, normalized', async () => {
		write_tasks(['src/lib/greet.task.ts', 'top.task.js']);
		const id = join(dir, 'src/lib/greet.task.ts');
		const expected = { ok: true as const, id, name: 'src/lib/greet.task.ts' };
		assert.deepEqual(await resolve('src/lib/greet.task.ts'), expected);
		assert.deepEqual(await resolve('./src/lib/greet.task.ts'), expected);
		assert.deepEqual(await resolve('src/lib/../lib/greet.task.ts'), expected);
		assert.deepEqual(await resolve(id), expected);
		assert.deepEqual(await resolve('top.task.js'), {
			ok: true,
			id: join(dir, 'top.task.js'),
			name: 'top.task.js'
		});
	});

	test("a name or path the input names alone prints its controls escaped, a command's path quoted", async () => {
		assert.deepEqual(await resolve('src/a b\u001b/x'), {
			ok: false,
			reasons: [
				'`src/a b\\u{1b}/x` is not a task path: task paths end in `.task.ts` or `.task.js`.',
				'Nothing is at `src/a b\\u{1b}/x`, `src/a b\\u{1b}/x.task.ts`, or `src/a b\\u{1b}/x.task.js`.'
			]
		});
		assert.deepEqual(await resolve('./src/a b\u001b.task.ts'), {
			ok: false,
			reasons: ['No task file at `src/a b\\u{1b}.task.ts`.']
		});
		mkdirSync(join(dir, 'src/d\u001b.task.ts'), { recursive: true });
		assert.deepEqual(await resolve('src/d\u001b.task.ts'), {
			ok: false,
			reasons: ["`src/d\\u{1b}.task.ts` is not a task file: it's a directory or a special file."]
		});
		const unknown = await resolve('gr\u001beet');
		assert.ok(!unknown.ok);
		assert.strictEqual(unknown.reasons[0], 'No builtin `gr\\u{1b}eet`.');
		assert.deepEqual(await resolve('gro/gr\u001beet'), {
			ok: false,
			reasons: ["The `gro/` prefix is removed, and there's no builtin `gr\\u{1b}eet`."]
		});
	});

	// root reads through the mode, so nothing fails
	test.skipIf(process.getuid?.() === 0)(
		"a task path that can't be read prints its controls escaped",
		async () => {
			const locked = join(dir, 'src/lo\u001bcked');
			mkdirSync(locked, { recursive: true });
			chmodSync(locked, 0o000);
			try {
				const resolved = await resolve('src/lo\u001bcked/x.task.ts');
				assert.ok(!resolved.ok);
				assert.match(
					resolved.reasons[0]!,
					/^Can't read `src\/lo\\u\{1b\}cked\/x\.task\.ts`: permission_denied/
				);
			} finally {
				chmodSync(locked, 0o700);
			}
		}
	);

	test('a missing task file errors with its normalized path', async () => {
		const resolved = await resolve('./src/lib/missing.task.ts');
		assert.deepEqual(resolved, {
			ok: false,
			reasons: ['No task file at `src/lib/missing.task.ts`.']
		});
	});
});

describe('invoke_cli', () => {
	test('`gro` lists the builtins', async () => {
		await cli(cli_task_args(''), config);
		assert.strictEqual(vi.mocked(log_builtin_tasks).mock.calls.length, 1);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0);
	});

	test('the listing names the CLI the platform runs as', async () => {
		await invoke_cli(
			await create_project_fs_paths(process.cwd()),
			cli_task_args(''),
			config,
			[],
			import_module_node,
			create_throwing_builtin_host_root(),
			{ ...create_test_platform(), cli_name: 'fgro' }
		);
		assert.strictEqual(vi.mocked(log_builtin_tasks).mock.calls[0]![1], 'fgro');
	});

	test('`gro <name>` runs the builtin, given the first section after `--` as its own', async () => {
		await cli(cli_task_args('typecheck'), config, ['--', 'tsgo', '--watch', '--', 'vitest', 'x']);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 1);
		assert.strictEqual(vi.mocked(run_task).mock.calls[0]![0].name, 'typecheck');
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![2].implicit_rest_args, ['tsgo', '--watch']);
	});

	// the refusal of a flag-first section `name` doesn't read, as the CLI prints it,
	// offering a tool's section only to a builtin that reads one,
	// on the condition that a plugin reads it when only its plugins can
	const unread_refusal = (
		name: string,
		section: string,
		reads = BUILTIN_OWN_SECTION_READERS.has(name as keyof typeof GRO_BUILTIN_TASK_SUMMARIES)
			? `reads no section after \`--\` but a \`-- gro ${name} …\` one`
			: 'reads no section starting with a flag'
	): string =>
		`\`gro ${name}\` ${reads}, so it refuses \`-- ${section}\` rather than drop it: ` +
		`put the args before the \`--\` (\`gro ${name} ${section}\`)` +
		(BUILTIN_TOOL_SECTION_READERS.has(name as keyof typeof GRO_BUILTIN_TASK_SUMMARIES)
			? `, forward them as \`-- gro ${name} ${section}\`, ` +
				(BUILTIN_PLUGIN_RUNNERS.has(name as keyof typeof GRO_BUILTIN_TASK_SUMMARIES)
					? `or name the tool, when a plugin reads its section (\`-- <tool> ${section}\`)`
					: `or name the tool that reads them (\`-- <tool> ${section}\`)`)
			: ` or forward them as \`-- gro ${name} ${section}\``);

	// a builtin's source: its task module and its `*_task_run` module, where a body may live
	const read_builtin_source = (name: string): string => {
		const read_source = (path: string): string => {
			try {
				return readFileSync(path, 'utf8');
			} catch (error) {
				if ((error as NodeJS.ErrnoException).code === 'ENOENT') return '';
				throw error;
			}
		};
		return (
			read_source(join(paths.lib, `${name}.task.ts`)) +
			read_source(join(paths.lib, `internal/${name}_task_run.ts`))
		);
	};

	// a builtin reads a tool's section in its own run when its module or its `*_task_run` module
	// calls `to_forwarded_argv`, or runs the project's plugins, which can read any;
	// this fails naming a builtin that gains or loses one, so the set can't drift silently
	// (a reader moved into another helper module escapes the scan)
	test('`BUILTIN_TOOL_SECTION_READERS` is the builtins whose run reads a tool section', () => {
		const readers = Object.keys(GRO_BUILTIN_TASK_SUMMARIES).filter((name) => {
			const source = read_builtin_source(name);
			assert.ok(source, name);
			const runs_plugins = source.includes('Plugins.create(');
			// a builtin reaching sections only through plugins gets the conditional offer
			assert.strictEqual(
				runs_plugins && !source.includes('to_forwarded_argv('),
				BUILTIN_PLUGIN_RUNNERS.has(name as keyof typeof GRO_BUILTIN_TASK_SUMMARIES),
				name
			);
			return source.includes('to_forwarded_argv(') || runs_plugins;
		});
		assert.deepEqual([...BUILTIN_TOOL_SECTION_READERS].sort(), readers.sort());
	});

	// a builtin that refuses any first section in its run gives the CLI's refusal its reason,
	// so the two phrase one fact; this fails naming a builtin that gains or loses the refusal
	test('`BUILTIN_OWN_SECTION_READERS` is the builtins whose run refuses any first section', () => {
		const refusers = Object.keys(GRO_BUILTIN_TASK_SUMMARIES).filter((name) =>
			read_builtin_source(name).includes('assert_no_implicit_rest_args(')
		);
		assert.deepEqual([...BUILTIN_OWN_SECTION_READERS].sort(), refusers.sort());
		assert.strictEqual(
			unread_refusal('format', '--check'),
			'`gro format` reads no section after `--` but a `-- gro format …` one, ' +
				'so it refuses `-- --check` rather than drop it: ' +
				'put the args before the `--` (`gro format --check`) or forward them as `-- gro format --check`'
		);
	});

	test("the refusal quotes each of the section's args for a shell and escapes its controls", async () => {
		await assert_reported(
			cli(cli_task_args('publish'), config, ['--', '--x\u001b[7mINV', 'a b', "it's", '$y'])
		);
		const section = "'--x\\u{1b}[7mINV' 'a b' 'it'\\''s' '$y'";
		assert.strictEqual(error_text(), unread_refusal('publish', section));
		assert.include(error_text(), `(\`gro publish ${section}\`)`);
		assert.notInclude(error_text(), '\u001b');
	});

	test('only a builtin that reads a tool section is offered one, both ways', async () => {
		await assert_reported(cli(cli_task_args('check'), config, ['--', '--watch']));
		assert.strictEqual(
			error_text(),
			'`gro check` reads no section starting with a flag, so it refuses `-- --watch` rather than drop it: ' +
				'put the args before the `--` (`gro check --watch`), forward them as `-- gro check --watch`, ' +
				'or name the tool that reads them (`-- <tool> --watch`)'
		);
		// a builtin whose plugins alone read a tool's section, which a project's may not
		for (const name of ['build', 'dev']) {
			vi.clearAllMocks();
			await assert_reported(cli(cli_task_args(name), config, ['--', '--x']));
			assert.strictEqual(
				error_text(),
				`\`gro ${name}\` reads no section starting with a flag, so it refuses \`-- --x\` rather than drop it: ` +
					`put the args before the \`--\` (\`gro ${name} --x\`), forward them as \`-- gro ${name} --x\`, ` +
					'or name the tool, when a plugin reads its section (`-- <tool> --x`)',
				name
			);
		}
		for (const name of ['publish', 'sync']) {
			vi.clearAllMocks();
			await assert_reported(cli(cli_task_args(name), config, ['--', '--dry']));
			assert.strictEqual(
				error_text(),
				`\`gro ${name}\` reads no section starting with a flag, so it refuses \`-- --dry\` rather than drop it: ` +
					`put the args before the \`--\` (\`gro ${name} --dry\`) or forward them as \`-- gro ${name} --dry\``,
				name
			);
		}
	});

	test('a builtin refuses a section starting with a flag, which it would drop, running nothing', async () => {
		const cases: Array<[string, Array<string>, Array<string>]> = [
			// would run for real
			['publish', ['--', '--dry'], ['--dry']],
			['deploy', ['--', '--dry'], ['--dry']],
			['release', ['--', '--dry'], ['--dry']],
			['upgrade', ['--', '--dry'], ['--dry']],
			// would install
			['build', ['--', '--no-install'], ['--no-install']],
			['sync', ['--', '--install'], ['--install']],
			// would pass nothing to the `test` it invokes
			['check', ['--', '--watch'], ['--watch']],
			// would pass nothing to the tool it runs
			['dev', ['--', '--host'], ['--host']],
			['typecheck', ['--', '-p', 'x', '--', 'tsc', '--noEmit'], ['-p x']],
			// an empty first section moves the flag-first one past it
			['format', ['--', '--', '--check'], ['--check']],
			['gen', ['--', 'gro', 'gen', '--', '--check'], ['--check']],
			['lint', ['--', '-'], ['-']]
		];
		for (const [name, raw_rest_args, sections] of cases) {
			vi.clearAllMocks();
			await assert_reported(cli(cli_task_args(name), config, raw_rest_args));
			assert.strictEqual(
				error_text(),
				sections.map((section) => unread_refusal(name, section)).join('\n'),
				name
			);
			assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0, name);
		}
	});

	test('every unread section is named, in order', async () => {
		await assert_reported(
			cli(cli_task_args('publish'), config, ['--', '--dry', '--', 'vite', '-x', '--', '-y', 'z'])
		);
		assert.strictEqual(
			error_text(),
			[unread_refusal('publish', '--dry'), unread_refusal('publish', '-y z')].join('\n')
		);
	});

	test('`gro test` reads its first section, so only a later flag-first one is refused', async () => {
		const test_refusal = (section: string): string =>
			unread_refusal(
				'test',
				section,
				'reads a section starting with a flag only right after the first `--`'
			);
		for (const [raw_rest_args, section] of [
			[['--', '--watch', '--', '--bail', '1'], '--bail 1'],
			[['--', '--', '--watch'], '--watch'],
			[['--', 'vitest', '--x', '--', '-u'], '-u']
		] as const) {
			vi.clearAllMocks();
			await assert_reported(cli(cli_task_args('test'), config, raw_rest_args));
			assert.strictEqual(error_text(), test_refusal(section));
			assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0);
		}
	});

	test("a tool's section, a Gro task's, and `test`'s first section run the builtin", async () => {
		const cases: Array<[string, Array<string>]> = [
			['build', ['--', 'vite', '--mode', 'x', '--', 'svelte-package', '--types']],
			['publish', ['--', 'gro', 'publish', '--dry']],
			['check', ['--', 'eslint', '--fix', '--', 'gro', 'test', '--coverage', '--', 'vitest', '-u']],
			['format', ['--', 'gro', 'format', '--check']],
			['dev', ['--', 'vite', '--host']],
			['test', ['--', '--watch', '--', 'vitest', '--bail', '1']],
			['test', ['--', '-u']],
			['deploy', ['--']],
			['release', []]
		];
		for (const [name, raw_rest_args] of cases) {
			vi.clearAllMocks();
			await cli(cli_task_args(name), config, raw_rest_args);
			assert.strictEqual(vi.mocked(run_task).mock.calls.length, 1, name);
			assert.strictEqual(vi.mocked(log_error_reasons).mock.calls.length, 0, name);
		}
	});

	test('a project task by path owns its sections, a flag-first one included', async () => {
		write_tasks(['src/lib/greet.task.ts']);
		await cli(cli_task_args('task', join(dir, 'src/lib/greet.task.ts')), config, [
			'--',
			'--dry',
			'--',
			'-x'
		]);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 1);
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![2].implicit_rest_args, ['--dry']);
	});

	test('`gro run` runs with a flag-first section, its usage printed with no path before the `--`', async () => {
		for (const raw_rest_args of [
			['--', '-a.ts'],
			['--', '--y']
		]) {
			vi.clearAllMocks();
			await cli(cli_task_args('run'), config, raw_rest_args);
			assert.strictEqual(vi.mocked(run_task).mock.calls.length, 1);
			assert.strictEqual(vi.mocked(run_task).mock.calls[0]![0].name, 'run');
			assert.strictEqual(vi.mocked(log_error_reasons).mock.calls.length, 0);
		}
	});

	test('a name that is no builtin says so, not that a section would be dropped', async () => {
		await assert_reported(cli(cli_task_args('greet'), config, ['--', '--dry']));
		assert.include(error_text(), 'No builtin `greet`.');
		assert.notInclude(error_text(), 'drop');
	});

	test("a first section starting with `gro` is a Gro task's, so the CLI's task gets none", async () => {
		await cli(cli_task_args('test'), config, ['--', 'gro', 'test', 'x']);
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![2].implicit_rest_args, []);
	});

	test('`gro task <path>` runs the task file, named by its root-relative path', async () => {
		write_tasks(['src/lib/greet.task.ts']);
		const id = join(dir, 'src/lib/greet.task.ts');
		await cli(cli_task_args('task', id, { a: 1 }), config);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 1);
		const [task_meta, args] = vi.mocked(run_task).mock.calls[0]!;
		assert.strictEqual(task_meta.id, id);
		assert.strictEqual(task_meta.name, relative(process.cwd(), id));
		assert.strictEqual(task_meta.mod.task.summary, 'does src/lib/greet.task.ts');
		assert.deepEqual(args, { a: 1 });
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![2].implicit_rest_args, []);
		await cli(cli_task_args('task', id), config, ['--', 'x']);
		assert.deepEqual(vi.mocked(run_task).mock.calls[1]![2].implicit_rest_args, ['x']);
	});

	test('`gro task <dir>` lists the tasks under it, without running them', async () => {
		write_tasks(['src/lib/b.task.ts', 'src/a.task.js', 'top.task.ts']);
		await cli(cli_task_args('task', join(dir, 'src')), config);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0);
		const calls = vi.mocked(log_tasks).mock.calls;
		assert.strictEqual(calls.length, 1);
		assert.deepEqual(
			calls[0]![1].map((m) => m.name),
			['src/a.task.js', 'src/lib/b.task.ts'].map((p) => relative(process.cwd(), join(dir, p)))
		);
	});

	// root reads through the mode, so nothing fails
	test.skipIf(process.getuid?.() === 0)(
		'`gro task <dir>` with an unreadable subdirectory reports it, with no stack',
		async () => {
			write_tasks(['src/lib/greet.task.ts']);
			const locked = join(dir, 'src/locked');
			mkdirSync(locked);
			chmodSync(locked, 0o000);
			try {
				await assert_reported(cli(cli_task_args('task', join(dir, 'src')), config));
				assert.match(error_text(), /^Can't read `.*src`: permission_denied/);
				assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 0);
			} finally {
				chmodSync(locked, 0o700);
			}
		}
	);

	test('`gro task` with no path lists `src/`', async () => {
		await cli(cli_task_args('task'), { ...config, search_filters: [() => false] });
		const calls = vi.mocked(log_tasks).mock.calls;
		assert.strictEqual(calls.length, 1);
		assert.include(calls[0]![2], 'src');
	});

	test('`gro task <path>` that is neither a directory nor a task file errors, naming the task file', async () => {
		write_tasks(['src/lib/greet.task.ts']);
		const path = join(dir, 'src/lib/greet');
		await assert_reported(cli(cli_task_args('task', path), config));
		assert.strictEqual(
			error_text(),
			`\`${path}\` is not a directory or a task file: task paths end in \`.task.ts\` or \`.task.js\`.\n` +
				`Run the task file with \`gro task ${path}.task.ts\`.`
		);
		vi.clearAllMocks();
		const missing = join(dir, 'src/lib/missing');
		await assert_reported(cli(cli_task_args('task', missing), config));
		assert.include(
			error_text(),
			`Nothing is at \`${missing}\`, \`${missing}.task.ts\`, or \`${missing}.task.js\`.`
		);
	});

	test('`gro task <path>` prints a path it names alone escaped and quotes it in a command', async () => {
		const path = join(dir, 'src/a b\u001b');
		await assert_reported(cli(cli_task_args('task', path), config));
		assert.strictEqual(
			error_text(),
			`\`${dir}/src/a b\\u{1b}\` is not a directory or a task file: task paths end in \`.task.ts\` or \`.task.js\`.\n` +
				`Nothing is at \`${dir}/src/a b\\u{1b}\`, \`${dir}/src/a b\\u{1b}.task.ts\`, or \`${dir}/src/a b\\u{1b}.task.js\`.`
		);
	});

	// root reads through the mode, so nothing fails
	test.skipIf(process.getuid?.() === 0)(
		"`gro task <dir>` that can't be read or searched prints the path escaped",
		async () => {
			const parent = join(dir, 's r\u001bc');
			const locked = join(parent, 'locked');
			mkdirSync(locked, { recursive: true });
			chmodSync(locked, 0o000);
			try {
				// the listing can't search beneath it
				await assert_reported(cli(cli_task_args('task', parent), config));
				assert.match(error_text(), /^Can't read `.*s r\\u\{1b\}c`: permission_denied/);
				// nor stat a path through it
				vi.clearAllMocks();
				await assert_reported(cli(cli_task_args('task', join(locked, 'x\u001b')), config));
				assert.match(
					error_text(),
					/^Can't read `.*s r\\u\{1b\}c\/locked\/x\\u\{1b\}`: permission_denied/
				);
			} finally {
				chmodSync(locked, 0o700);
			}
		}
	);

	test("a forwarded `--help` names the task's command with its path quoted", async () => {
		write_tasks(['src/a b.task.ts']);
		const path = join(dir, 'src/a b.task.ts');
		await assert_reported(
			cli(cli_task_args('task', path), config, ['--', 'gro', 'task', path, '--help'])
		);
		const command = `gro task '${relative(process.cwd(), path)}'`;
		assert.strictEqual(
			error_text(),
			`\`--help\` forwarded to \`${command}\` asks it for its help, not a run, ` +
				`so the step could pass without one - run \`${command} --help\``
		);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0);
	});

	test('`gro task <dir>` with no tasks beside a task file of its name hints running it', async () => {
		write_tasks(['src/fixtures/update.task.ts']);
		mkdirSync(join(dir, 'src/fixtures/update'));
		const info = vi.spyOn(Logger.prototype, 'info');
		try {
			await in_dir(dir, () => cli(cli_task_args('task', 'src/fixtures/update'), config));
			assert.deepEqual(info.mock.calls, [
				['Run the task file with `gro task src/fixtures/update.task.ts`.']
			]);
		} finally {
			info.mockRestore();
		}
		assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 1);
	});

	test('`gro task <builtin>` says how to run the builtin', async () => {
		await assert_reported(cli(cli_task_args('task', 'check'), config));
		assert.strictEqual(
			error_text(),
			'`check` is not a directory or a task file: task paths end in `.task.ts` or `.task.js`.\n' +
				'`check` is a builtin: run it with `gro check`.'
		);
	});

	test('`gro task <dir>` lists the tasks that load, then reports each that fails', async () => {
		write_tasks(['src/a.task.ts', 'src/c.task.ts']);
		writeFileSync(join(dir, 'src/b.task.ts'), 'export const task = {};\n');
		writeFileSync(join(dir, 'src/d.task.ts'), 'throw new Error("broken");\n');
		await assert_reported(cli(cli_task_args('task', join(dir, 'src')), config));
		const calls = vi.mocked(log_tasks).mock.calls;
		assert.strictEqual(calls.length, 1);
		assert.deepEqual(
			calls[0]![1].map((m) => m.name),
			['src/a.task.ts', 'src/c.task.ts'].map((p) => relative(process.cwd(), join(dir, p)))
		);
		const reasons = vi.mocked(log_error_reasons).mock.calls.flatMap((c) => c[1]);
		assert.strictEqual(reasons.length, 2);
		assert.include(reasons[0], 'b.task.ts');
		assert.include(reasons[1], 'd.task.ts');
	});

	test('`gro task <dir>` with only broken tasks reports them without an empty listing', async () => {
		mkdirSync(join(dir, 'src'));
		writeFileSync(join(dir, 'src/b.task.ts'), 'export const task = {};\n');
		await assert_reported(cli(cli_task_args('task', join(dir, 'src')), config));
		assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 0);
		assert.include(error_text(), 'b.task.ts');
	});

	test('`gro task <dir>` finds tasks in a project under a dot-directory', async () => {
		const project = join(dir, '.cache/project');
		write_tasks(['.cache/project/src/lib/a.task.ts', '.cache/project/src/.hidden/b.task.ts']);
		const cwd = process.cwd();
		try {
			process.chdir(project); // the CLI's cwd is the project root
			await cli(cli_task_args('task', 'src'), config);
		} finally {
			process.chdir(cwd);
		}
		const calls = vi.mocked(log_tasks).mock.calls;
		assert.deepEqual(
			calls[0]![1].map((m) => m.name),
			['src/lib/a.task.ts']
		);
	});

	test('a path without `gro task` errors with the hint', async () => {
		await assert_reported(cli(cli_task_args('src/lib/greet.task.ts'), config));
		assert.strictEqual(
			error_text(),
			'`src/lib/greet.task.ts` is a path: run a task file with `gro task src/lib/greet.task.ts`.'
		);
		vi.clearAllMocks();
		await assert_reported(cli(cli_task_args('greet.task.ts'), config));
		assert.include(error_text(), 'run a task file with `gro task greet.task.ts`');
		vi.clearAllMocks();
		await assert_reported(cli(cli_task_args('src/lib'), config));
		assert.strictEqual(
			error_text(),
			"`src/lib` is a path, not a builtin name. List the directory's tasks with `gro task src/lib`."
		);
		vi.clearAllMocks();
		write_tasks(['src/fixtures/update.task.ts']);
		await in_dir(dir, () => assert_reported(cli(cli_task_args('src/fixtures/update'), config)));
		assert.strictEqual(
			error_text(),
			'`src/fixtures/update` is a path, not a builtin name. ' +
				'Run the task file with `gro task src/fixtures/update.task.ts`.'
		);
		vi.clearAllMocks();
		await in_dir(dir, () => assert_reported(cli(cli_task_args('src/fixtures/none'), config)));
		assert.strictEqual(
			error_text(),
			'`src/fixtures/none` is a path, not a builtin name. ' +
				'Nothing is at `src/fixtures/none`, `src/fixtures/none.task.ts`, or `src/fixtures/none.task.js`.'
		);
		assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 0);
		assert.strictEqual(vi.mocked(run_task).mock.calls.length, 0);
	});

	test('`gro gro/<name>` errors naming the plain builtin', async () => {
		await assert_reported(cli(cli_task_args('gro/check'), config));
		assert.include(error_text(), 'use `check`, as in `gro check`');
	});

	test('`gro <unknown>` errors with no listing fallthrough', async () => {
		await assert_reported(cli(cli_task_args('greet'), config));
		assert.include(error_text(), 'No builtin `greet`.');
		assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 0);
		assert.strictEqual(vi.mocked(log_builtin_tasks).mock.calls.length, 0);
	});

	test('`gro task` is the verb, never a builtin name', async () => {
		assert.ok(!(await resolve('task', paths.root)).ok);
		write_tasks(['src/lib/a.task.ts']);
		await in_dir(dir, async () => {
			await cli(to_task_args(['task']), config);
			await cli(to_task_args(['task', 'src/lib/a.task.ts', '--x']), config);
		});
		const listed = vi.mocked(log_tasks).mock.calls;
		assert.strictEqual(listed.length, 1);
		assert.deepEqual(
			listed[0]![1].map((m) => m.name),
			['src/lib/a.task.ts']
		);
		const ran = vi.mocked(run_task).mock.calls;
		assert.strictEqual(ran.length, 1);
		assert.strictEqual(ran[0]![0].name, 'src/lib/a.task.ts');
		assert.deepEqual(ran[0]![1], { x: true });
	});

	test('`gro task` in a project with no `src/` says so, blaming no path', async () => {
		await in_dir(dir, () => assert_reported(cli(cli_task_args('task'), config)));
		assert.strictEqual(
			error_text(),
			"`gro task` lists the tasks under `src/`, and there's no `src/` directory here: " +
				"run a task file with `gro task <path>` or list a directory's with `gro task <dir>`."
		);
		assert.strictEqual(vi.mocked(log_tasks).mock.calls.length, 0);
	});
});

/**
 * Runs `fn` with `cwd` as the process cwd, the CLI's project root.
 */
const in_dir = async (cwd: string, fn: () => Promise<unknown>): Promise<void> => {
	const original = process.cwd();
	try {
		process.chdir(cwd);
		await fn();
	} finally {
		process.chdir(original);
	}
};

const assert_reported = async (promise: Promise<unknown>): Promise<void> => {
	try {
		await promise;
	} catch (error) {
		assert.instanceOf(error, ReportedError);
		return;
	}
	assert.fail('expected a ReportedError');
};

describe('the `import_module` option', () => {
	const fake_task = { task: { summary: 'fake', run: () => {} } };
	const create_fake = (): { import_module: ImportModule; ids: Array<string> } => {
		const ids: Array<string> = [];
		return {
			ids,
			import_module: (id) => {
				ids.push(id);
				return Promise.resolve(fake_task);
			}
		};
	};

	test('invoke_task loads the task through it and passes it to the run', async () => {
		write_tasks(['src/x.task.ts']);
		const { import_module, ids } = create_fake();
		await invoke_task(
			'src/x.task.ts',
			{},
			{
				config,
				fs_paths: await create_project_fs_paths(dir),
				raw_rest_args: [],
				import_module,
				host_root: create_throwing_builtin_host_root(),
				platform: create_test_platform()
			}
		);
		assert.deepEqual(ids, [join(dir, 'src/x.task.ts')]);
		const [task_meta, , options] = vi.mocked(run_task).mock.calls[0]!;
		assert.strictEqual(task_meta.mod, fake_task);
		assert.strictEqual(options.import_module, import_module);
	});

	test('`gro task` lists the tasks it loads through it', async () => {
		write_tasks(['src/a.task.ts', 'src/b.task.ts']);
		const { import_module, ids } = create_fake();
		await invoke_cli(
			await create_project_fs_paths(dir),
			cli_task_args('task'),
			config,
			[],
			import_module,
			create_throwing_builtin_host_root(),
			create_test_platform()
		);
		assert.deepEqual(ids, [join(dir, 'src/a.task.ts'), join(dir, 'src/b.task.ts')]);
		const listed = vi.mocked(log_tasks).mock.calls[0]![1];
		assert.deepEqual(
			listed.map((t) => t.mod),
			[fake_task, fake_task]
		);
	});
});

describe('the grants `run_task` gets', () => {
	const fake_task = { task: { run: () => {} } };
	const import_module: ImportModule = () => Promise.resolve(fake_task);
	const invoke = async (
		task_name: string,
		options?: Pick<InvokeTaskOptions, 'implicit_rest_args'>
	): Promise<void> =>
		invoke_task(
			task_name,
			{},
			{
				config,
				fs_paths: await create_project_fs_paths(dir),
				raw_rest_args: ['--', '--watch'],
				import_module,
				host_root: create_throwing_builtin_host_root(),
				platform: create_test_platform(),
				...options
			}
		);

	test("a builtin runs with its generated grants, a project task of a builtin's file name with none", async () => {
		write_tasks(['check.task.ts']);
		await invoke('check');
		await invoke('check.task.ts');
		await invoke('lint');
		const calls = vi.mocked(run_task).mock.calls;
		assert.deepEqual(
			calls.map(([task_meta]) => task_meta.name),
			['check', 'check.task.ts', 'lint']
		);
		assert.ok(GRO_BUILTIN_TASK_GRANTS.check);
		assert.strictEqual(calls[0]![2].grants, GRO_BUILTIN_TASK_GRANTS.check);
		assert.strictEqual(calls[1]![2].grants, null);
		assert.strictEqual(calls[2]![2].grants, GRO_BUILTIN_TASK_GRANTS.lint);
		// `invoke_task` without `implicit_rest_args`, as a task invokes another, gets none
		assert.deepEqual(
			calls.map(([, , options]) => options.implicit_rest_args),
			[[], [], []]
		);
	});

	test('a caller passing `implicit_rest_args` means them, passed as given', async () => {
		await invoke('test', { implicit_rest_args: ['gro', 'x'] });
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![2].implicit_rest_args, ['gro', 'x']);
	});
});
