import { describe, test, assert, vi } from 'vitest';
import { chmodSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { invoke_cli, invoke_task, type InvokeTaskOptions } from '#lib/invoke_task.ts';
import { run_task } from '#lib/run_task.ts';
import { log_tasks } from '#lib/task_logging.ts';
import { GRO_BUILTIN_TASK_GRANTS, GRO_BUILTIN_TASK_SUMMARIES } from '#lib/gro_builtin_tasks.ts';
import type { ImportModule } from '#lib/modules.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_test_deps } from './test_helpers.ts';
import {
	cli_task_args,
	config,
	dir,
	resolve,
	setup_invoke_task_dir,
	write_tasks
} from './invoke_task_test_helpers.ts';

vi.mock('#lib/run_task.ts', () => ({
	run_task: vi.fn(async () => ({ ok: true }))
}));

vi.mock('#lib/task_logging.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/task_logging.ts')>()),
	log_builtin_tasks: vi.fn(),
	log_tasks: vi.fn(),
	log_error_reasons: vi.fn()
}));

setup_invoke_task_dir();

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

	test('an unknown name is reported as missing when `src` or `src/lib` is a file', async () => {
		const missing =
			'Project tasks run by path, like `gro task src/lib/greet.task.ts` (no file there).';
		writeFileSync(join(dir, 'src'), '');
		const under_src = await resolve('greet');
		assert.ok(!under_src.ok);
		assert.strictEqual(under_src.reasons[2], missing);
		rmSync(join(dir, 'src'));
		mkdirSync(join(dir, 'src'));
		writeFileSync(join(dir, 'src/lib'), '');
		const under_lib = await resolve('greet');
		assert.ok(!under_lib.ok);
		assert.strictEqual(under_lib.reasons[2], missing);
	});

	test.skipIf(process.getuid?.() === 0)(
		"an unknown name says when the hinted path can't be read",
		async () => {
			write_tasks(['src/lib/greet.task.ts']);
			chmodSync(join(dir, 'src/lib'), 0o000);
			try {
				const resolved = await resolve('greet');
				assert.ok(!resolved.ok);
				assert.match(
					resolved.reasons[2]!,
					/^Can't read `src\/lib\/greet\.task\.ts`: permission_denied/
				);
			} finally {
				chmodSync(join(dir, 'src/lib'), 0o700);
			}
		}
	);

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
			create_test_deps({
				fs_paths: await create_project_fs_paths(dir),
				raw_rest_args: [],
				import_module
			}),
			'src/x.task.ts',
			{},
			{
				config
			}
		);
		assert.deepEqual(ids, [join(dir, 'src/x.task.ts')]);
		const [deps, task_meta] = vi.mocked(run_task).mock.calls[0]!;
		assert.strictEqual(task_meta.mod, fake_task);
		assert.strictEqual(deps.import_module, import_module);
	});

	test('`gro task` lists the tasks it loads through it', async () => {
		write_tasks(['src/a.task.ts', 'src/b.task.ts']);
		const { import_module, ids } = create_fake();
		await invoke_cli(
			create_test_deps({
				fs_paths: await create_project_fs_paths(dir),
				import_module
			}),
			cli_task_args('task'),
			config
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
			create_test_deps({
				fs_paths: await create_project_fs_paths(dir),
				raw_rest_args: ['--', '--watch'],
				import_module
			}),
			task_name,
			{},
			{
				config,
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
			calls.map(([, task_meta]) => task_meta.name),
			['check', 'check.task.ts', 'lint']
		);
		assert.ok(GRO_BUILTIN_TASK_GRANTS.check);
		assert.strictEqual(calls[0]![3].grants, GRO_BUILTIN_TASK_GRANTS.check);
		assert.strictEqual(calls[1]![3].grants, null);
		assert.strictEqual(calls[2]![3].grants, GRO_BUILTIN_TASK_GRANTS.lint);
		// `invoke_task` without `implicit_rest_args`, as a task invokes another, gets none
		assert.deepEqual(
			calls.map(([, , , options]) => options.implicit_rest_args),
			[[], [], []]
		);
	});

	test('a caller passing `implicit_rest_args` means them, passed as given', async () => {
		await invoke('test', { implicit_rest_args: ['gro', 'x'] });
		assert.deepEqual(vi.mocked(run_task).mock.calls[0]![3].implicit_rest_args, ['gro', 'x']);
	});
});
