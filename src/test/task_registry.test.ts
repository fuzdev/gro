import { describe, test, assert, afterEach, vi } from 'vitest';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import type { PathFilter } from '@fuzdev/fuz_util/path.ts';

import {
	task_registry_find,
	task_registry_find_builtins,
	task_registry_render_builtins,
	task_registry_render_project,
	gen_task_registry,
	type TaskRegistryEntry
} from '#lib/task_registry.ts';
import { create_gen_context } from '#lib/gen.ts';
import { gen_inputs_match } from '#lib/gen_helpers.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';
import type { InvokeTask } from '#lib/task.ts';
import { GRO_BUILTIN_TASK_IMPORTS } from '#lib/gro_builtin_task_imports.ts';
import { GRO_BUILTIN_TASK_GRANTS, GRO_BUILTIN_TASK_SUMMARIES } from '#lib/gro_builtin_tasks.ts';
import { fs } from '#lib/fs.ts';
import { LIB_PATH } from '#lib/constants.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';

import { create_mock_logger, create_mock_timings, paths } from './test_helpers.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_mock_fs_paths } from './fs_mocks.ts';

let dirs: Array<string> = [];

afterEach(() => {
	for (const dir of dirs) rmSync(dir, { recursive: true, force: true });
	dirs = [];
});

const create_project = (files: Array<string>): string => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_task_registry_'));
	dirs.push(dir);
	for (const file of files) {
		const id = join(dir, file);
		mkdirSync(dirname(id), { recursive: true });
		writeFileSync(id, 'export const task = {run: () => {}};\n');
	}
	return dir;
};

const to_names = (entries: Array<TaskRegistryEntry>): Array<string> => entries.map((e) => e.name);

// searches `dir` through a real `FsPaths` whose project is `root`
const find_tasks = async (
	dir: string,
	search_filters: Array<PathFilter>,
	root: string
): Promise<Array<TaskRegistryEntry>> =>
	task_registry_find(await create_project_fs_paths(root), dir, search_filters, root);

describe('task_registry_find', () => {
	const { search_filters } = create_empty_gro_config();

	test('names tasks by their paths relative to the root, sorted', async () => {
		const dir = create_project([
			'src/lib/greet.task.ts',
			'src/lib/db/migrate.task.ts',
			'src/lib/not_a_task.ts',
			'src/test/fixtures/update.task.ts',
			'outside.task.ts'
		]);
		const entries = await find_tasks(join(dir, 'src'), search_filters, dir);
		assert.deepEqual(to_names(entries), [
			'src/lib/db/migrate.task.ts',
			'src/lib/greet.task.ts',
			'src/test/fixtures/update.task.ts'
		]);
	});

	test("sorts by code point, not the machine's locale", async () => {
		const dir = create_project(['src/lib/a.task.ts', 'src/lib/B.task.ts', 'src/lib/_c.task.ts']);
		const entries = await find_tasks(join(dir, 'src'), search_filters, dir);
		assert.deepEqual(to_names(entries), [
			'src/lib/B.task.ts',
			'src/lib/_c.task.ts',
			'src/lib/a.task.ts'
		]);
	});

	test('a subdirectory keeps names relative to the root', async () => {
		const dir = create_project(['src/lib/greet.task.ts', 'src/test/x.task.ts']);
		const entries = await find_tasks(join(dir, 'src/lib/'), search_filters, dir);
		assert.deepEqual(entries, [
			{ name: 'src/lib/greet.task.ts', id: join(dir, 'src/lib/greet.task.ts') }
		]);
	});

	test('finds `.task.js` files', async () => {
		const dir = create_project(['src/lib/a.task.js', 'src/lib/b.task.ts']);
		const entries = await find_tasks(join(dir, 'src'), search_filters, dir);
		assert.deepEqual(entries, [
			{ name: 'src/lib/a.task.js', id: join(dir, 'src/lib/a.task.js') },
			{ name: 'src/lib/b.task.ts', id: join(dir, 'src/lib/b.task.ts') }
		]);
	});

	test('skips tasks in node_modules and build output', async () => {
		const dir = create_project([
			'node_modules/@fuzdev/gro/dist/src/check.task.js',
			'dist/b.task.js',
			'build/c.task.js',
			'.svelte-kit/e.task.js',
			'a.task.ts'
		]);
		const entries = await find_tasks(dir, search_filters, dir);
		assert.deepEqual(to_names(entries), ['a.task.ts']);
	});

	test('skips dot-directories inside the project', async () => {
		const dir = create_project(['src/.hidden/a.task.ts', 'src/b.task.ts']);
		const entries = await find_tasks(join(dir, 'src'), search_filters, dir);
		assert.deepEqual(to_names(entries), ['src/b.task.ts']);
	});

	test('finds tasks in a project under a dot-directory', async () => {
		const dir = join(create_project(['.cache/project/src/lib/a.task.ts']), '.cache/project');
		const entries = await find_tasks(join(dir, 'src'), search_filters, dir);
		assert.deepEqual(to_names(entries), ['src/lib/a.task.ts']);
	});

	test('finds tasks in a directory outside the root under a dot-directory', async () => {
		const tmp = create_project([
			'project/src/lib/a.task.ts',
			'.cache/other/src/b.task.ts',
			'.cache/other/src/.hidden/c.task.ts',
			'.cache/other/src/node_modules/d.task.ts'
		]);
		const root = join(tmp, 'project');
		const entries = await find_tasks(join(tmp, '.cache/other/src'), search_filters, root);
		assert.deepEqual(
			entries.map((e) => e.id),
			[join(tmp, '.cache/other/src/b.task.ts')]
		);
	});

	test('searches a relative directory as its absolute path', async () => {
		const tmp = create_project([
			'project/src/lib/a.task.ts',
			'.cache/other/src/b.task.ts',
			'.cache/other/src/.hidden/c.task.ts'
		]);
		const root = join(tmp, 'project');
		for (const [dir, expected] of [
			['src', ['src/lib/a.task.ts']],
			// outside the root, where the filters get paths relative to the searched directory
			['../.cache/other/src', ['../.cache/other/src/b.task.ts']]
		] as const) {
			const entries = await find_tasks(dir, search_filters, root);
			assert.deepEqual(to_names(entries), [...expected]);
			assert.deepEqual(entries, await find_tasks(join(root, dir), search_filters, root));
		}
	});

	test('filters relative to the root, whichever directory it searches', async () => {
		const dir = create_project(['src/lib/a.task.ts', 'src/lib/fixtures/b.task.ts']);
		const filters = [(p: string) => !p.startsWith('src/lib/fixtures')];
		for (const start of ['src', 'src/lib']) {
			const entries = await find_tasks(join(dir, start), filters, dir);
			assert.deepEqual(to_names(entries), ['src/lib/a.task.ts']);
		}
	});
});

describe('task_registry_find_builtins', () => {
	test("finds Gro's builtins with their summaries and grants, matching the generated ones", async () => {
		const entries = await task_registry_find_builtins(
			fs.project.dir(LIB_PATH).readonly(),
			import_module_node,
			paths.root
		);
		assert.deepEqual(
			Object.fromEntries(entries.map((e) => [e.name, e.summary])),
			GRO_BUILTIN_TASK_SUMMARIES
		);
		assert.deepEqual(
			Object.fromEntries(entries.map((e) => [e.name, e.grants])),
			GRO_BUILTIN_TASK_GRANTS
		);
		assert.deepEqual(
			entries.map((e) => e.id),
			entries.map((e) => join(paths.lib, e.name + '.task.ts'))
		);
		// the literal imports load the same modules the genfile found by listing
		assert.deepEqual(
			Object.keys(GRO_BUILTIN_TASK_IMPORTS),
			entries.map((e) => e.name)
		);
		for (const entry of entries) {
			const name = entry.name as keyof typeof GRO_BUILTIN_TASK_IMPORTS;
			assert.ok(
				Object.is(await GRO_BUILTIN_TASK_IMPORTS[name](), await import_module_node(entry.id)),
				name
			);
		}
	});
});

test("the builtins' summaries are non-empty and unique, as a refusal by path names a builtin by its summary", () => {
	const summaries = Object.values(GRO_BUILTIN_TASK_SUMMARIES);
	assert.deepEqual(
		summaries.filter((summary) => summary.trim() === ''),
		[]
	);
	assert.strictEqual(new Set(summaries).size, summaries.length);
});

describe('task_registry_render', () => {
	const entries: Array<TaskRegistryEntry> = [
		{ name: 'src/lib/greet.task.ts', id: '/p/src/lib/greet.task.ts' },
		{ name: 'src/lib/db/migrate.task.ts', id: '/p/src/lib/db/migrate.task.ts' },
		{ name: 'src/lib/db_migrate.task.js', id: '/p/src/lib/db_migrate.task.js' }
	];

	test('renders the ProjectTasks augmentation keyed by path', () => {
		const rendered = task_registry_render_project(entries, '/p/src', 'src/gro_tasks.gen.ts');
		assert.include(rendered, "import type * as src_lib_greet_task from './lib/greet.task.ts';");
		assert.include(
			rendered,
			"import type * as src_lib_db_migrate_task from './lib/db/migrate.task.ts';"
		);
		assert.include(
			rendered,
			"import type * as src_lib_db_migrate_task2 from './lib/db_migrate.task.js';"
		);
		assert.include(rendered, "declare module '@fuzdev/gro/task_registry.ts' {");
		assert.include(rendered, '\nexport {};', 'always a module, even with no tasks to import');
		assert.include(rendered, '\t\t"src/lib/greet.task.ts": typeof src_lib_greet_task;');
		assert.include(rendered, '\t\t"src/lib/db/migrate.task.ts": typeof src_lib_db_migrate_task;');
		assert.include(rendered, '\t\t"src/lib/db_migrate.task.js": typeof src_lib_db_migrate_task2;');
	});

	test('renders valid identifiers and quotes keys that need it', () => {
		const rendered = task_registry_render_project(
			[
				{ name: '2fa', id: '/p/src/lib/2fa.task.ts' },
				{ name: 'some-task', id: '/p/src/lib/some-task.task.ts' }
			],
			'/p/src',
			'src/gro_tasks.gen.ts'
		);
		assert.include(rendered, "import type * as _2fa_task from './lib/2fa.task.ts';");
		assert.include(rendered, '\t\t"2fa": typeof _2fa_task;');
		assert.include(rendered, "import type * as some_task_task from './lib/some-task.task.ts';");
		assert.include(rendered, '\t\t"some-task": typeof some_task_task;');
	});

	test('imports a task under a dot-directory by a path specifier, not a bare one', () => {
		const rendered = task_registry_render_project(
			[
				{ name: 'src/.hidden/a.task.ts', id: '/p/src/.hidden/a.task.ts' },
				{ name: 'b.task.ts', id: '/p/b.task.ts' }
			],
			'/p/src',
			'src/gro_tasks.gen.ts'
		);
		assert.include(rendered, "from './.hidden/a.task.ts';");
		assert.include(rendered, "from '../b.task.ts';");
	});

	test("escapes a quote, a backslash, and a line break in a task's path", () => {
		const rendered = task_registry_render_project(
			[{ name: "src/it's\\a\nb.task.ts", id: "/p/src/it's\\a\nb.task.ts" }],
			'/p/src',
			'src/gro_tasks.gen.ts'
		);
		assert.include(rendered, "from './it\\'s\\\\a\\nb.task.ts';\n");
	});

	test('renders the GroBuiltinTasks interface and the summaries', () => {
		const rendered = task_registry_render_builtins(
			[
				{
					name: 'greet',
					id: '/p/src/lib/greet.task.ts',
					summary: "says 'hi'",
					grants: {
						env: ['CI'],
						programs: { git_cli: { name: 'git', pass_env: ['GIT_*'] } },
						invokes: { gen: {}, build: { when: 'build' } }
					},
					Args: undefined
				},
				{
					name: 'quiet',
					id: '/p/src/lib/quiet.task.ts',
					summary: '',
					grants: null,
					Args: undefined
				}
			],
			{ programs: { a_cli: { name: 'a', local: true } }, stderr: true },
			'/p/src/lib',
			'x.gen.ts'
		);
		assert.include(rendered, "import type * as greet_task from './greet.task.ts';");
		assert.include(rendered, 'export interface GroBuiltinTasks {');
		assert.include(rendered, '\tgreet: typeof greet_task;');
		assert.include(
			rendered,
			'export const GRO_BUILTIN_TASK_SUMMARIES: Record<keyof GroBuiltinTasks, string> = {'
		);
		assert.include(rendered, `\tgreet: "says 'hi'",\n`);
		assert.include(rendered, '\tquiet: "",\n');
		assert.include(
			rendered,
			'export const GRO_BUILTIN_TASK_GRANTS: Record<keyof GroBuiltinTasks, BuiltinTaskGrants | null> =\n\tto_frozen_record({\n'
		);
		assert.include(
			rendered,
			'\tgreet: {"env":["CI"],"programs":{"git_cli":{"name":"git","pass_env":["GIT_*"]}},"invokes":{"gen":{},"build":{"when":"build"}}},\n'
		);
		assert.include(rendered, '\tquiet: null,\n');
		assert.notInclude(rendered, './gro_main.ts');
		assert.include(
			rendered,
			'export const GRO_CLI_GRANTS = to_frozen_record({"programs":{"a_cli":{"name":"a","local":true}},"stderr":true} as const);\n'
		);
	});
});

describe('gen_task_registry', () => {
	test("generates the augmentation from the project's `src/` with specifiers relative to the genfile", async () => {
		const ctx = create_gen_context(
			{
				config: create_empty_gro_config(),
				log: create_mock_logger(),
				timings: create_mock_timings(),
				load_svelte_config: vi.fn()
			},
			join(paths.source, 'gro_tasks.gen.ts'),
			paths.root
		);
		const rendered = await gen_task_registry(await create_project_fs_paths(paths.root)).generate(
			ctx
		);
		assert.ok(typeof rendered === 'string');
		// Gro's own `src/` stands in for a project's
		assert.include(rendered, "import type * as src_lib_check_task from './lib/check.task.ts';");
		assert.include(rendered, '\t\t"src/lib/check.task.ts": typeof src_lib_check_task;');
		assert.notInclude(rendered, '\t\tcheck:');
	});

	test('searches the project of the `FsPaths` it was created with', async () => {
		const dir = create_project(['src/lib/a.task.ts', 'outside.task.ts']);
		const ctx = create_gen_context(
			{
				config: create_empty_gro_config(),
				log: create_mock_logger(),
				timings: create_mock_timings(),
				load_svelte_config: vi.fn()
			},
			join(dir, 'src/gro_tasks.gen.ts'),
			paths.root
		);
		const rendered = await gen_task_registry(await create_project_fs_paths(dir)).generate(ctx);
		assert.ok(typeof rendered === 'string');
		assert.include(rendered, "import type * as src_lib_a_task from './lib/a.task.ts';");
		assert.include(rendered, '\t\t"src/lib/a.task.ts": typeof src_lib_a_task;');
		assert.notInclude(rendered, 'check.task.ts');
		assert.notInclude(rendered, 'outside');
	});

	test('regenerates when a task file changes', () => {
		const { inputs } = gen_task_registry(create_mock_fs_paths());
		assert.ok(inputs);
		const matches = (id: string) => gen_inputs_match(inputs, id, '/p/');
		assert.ok(matches('/p/src/lib/a.task.ts'));
		assert.ok(matches('/p/src/lib/a.task.js'));
		assert.ok(!matches('/p/src/lib/a.ts'));
	});
});

describe('InvokeTask', () => {
	test('checks names and args at the type level', () => {
		// enforced by `gro typecheck` through the `@ts-expect-error` directives, never called
		const invoke_task_types = async (invoke_task: InvokeTask): Promise<void> => {
			await invoke_task('check');
			await invoke_task('check', { lockfile: false, workspace: true });
			await invoke_task('check', { 'no-lockfile': true });
			// @ts-expect-error the `gro/` prefix is removed
			await invoke_task('gro/check', { lockfile: false });
			await invoke_task('gen', { _: ['src/lib'], check: true });
			// @ts-expect-error unknown task name
			await invoke_task('chekc');
			// @ts-expect-error unknown arg
			await invoke_task('check', { synk: true });
			// @ts-expect-error wrong arg type
			await invoke_task('check', { lockfile: 'no' });
			await invoke_task('reinstall');
			await invoke_task('reinstall', {});
			// @ts-expect-error an arg for a task whose `Args` has no keys
			await invoke_task('reinstall', { x: 1 });
			// @ts-expect-error a path without a task suffix
			await invoke_task('src/lib/foo');
			// a task path not in the registry takes loose `Args`
			await invoke_task('src/lib/foo.task.ts', { anything: 1 });
			await invoke_task('./foo.task.js');
			const dynamic: string = 'some/path';
			await invoke_task(dynamic, { anything: 1 });
			for (const name of ['check', 'gen'] as const) await invoke_task(name, {});
		};
		assert.ok(invoke_task_types);
	});

	test('checks project tasks from the `ProjectTasks` augmentation', () => {
		// augmented by `fixtures/task_registry/project_tasks.ts`, never called
		const invoke_task_types = async (invoke_task: InvokeTask): Promise<void> => {
			await invoke_task('fixture/required_args.task.ts', { name: 'a' });
			await invoke_task('fixture/required_args.task.ts', { name: 'a', loud: true });
			// @ts-expect-error args are required when the schema has required fields
			await invoke_task('fixture/required_args.task.ts');
			// @ts-expect-error missing required arg
			await invoke_task('fixture/required_args.task.ts', { loud: true });
			// a leading `./` keys the registry like the path without it
			await invoke_task('./fixture/required_args.task.ts', { name: 'a' });
			// @ts-expect-error unknown arg through a leading `./`
			await invoke_task('./fixture/required_args.task.ts', { name: 'a', bad: 1 });
			// @ts-expect-error args are required through a leading `./`
			await invoke_task('./fixture/required_args.task.ts');
			// a union keeps each option's keys
			await invoke_task('fixture/union_args.task.ts', { a: 'x' });
			await invoke_task('fixture/union_args.task.ts', { b: 'y' });
			// @ts-expect-error an arg in no option of a union
			await invoke_task('fixture/union_args.task.ts', { c: 1 });
			// a module without an `Args` export accepts any args
			await invoke_task('fixture/no_args.task.ts', { anything: 1 });
			// a project task named like a builtin never shadows it
			await invoke_task('clean', { build_dist: true });
			// @ts-expect-error the project task's args don't apply to the builtin
			await invoke_task('clean', { deep: true });
			await invoke_task('fixture/clean.task.ts', { deep: true });
			// @ts-expect-error the builtin's args don't apply to the project task
			await invoke_task('fixture/clean.task.ts', { build_dist: true });
			// @ts-expect-error a project task's name without its path is no builtin
			await invoke_task('fixture/no_args');
		};
		assert.ok(invoke_task_types);
	});
});
