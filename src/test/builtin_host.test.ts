import { describe, test, assert, vi } from 'vitest';

import { create_builtin_host } from '#lib/builtin_host.ts';
import type { GroHandles } from '#lib/invoke_task.ts';
import { is_env_error } from '#lib/env_error.ts';
import { is_spawn_error, SpawnError } from '#lib/spawn_error.ts';
import { env } from '#lib/env.ts';
import type { Spawn, SpawnProgram } from '#lib/spawn.ts';
import type { ProcessOutput } from '#lib/stdout.ts';
import { TaskError } from '#lib/task_error.ts';
import { task as check_task } from '#lib/check.task.ts';

import { create_mock_fs_paths } from './fs_mocks.ts';
import { assert_throws_matching } from './test_helpers.ts';

const program = { name: 'git' } as SpawnProgram;

const stdout = { is_terminal: false, colors: false } as ProcessOutput;
const stderr = { is_terminal: false, colors: false } as ProcessOutput;

// the run's handles, the spawn's `program` and `find` spies beside them
const create_handles = (
	overrides: Partial<GroHandles> = {}
): GroHandles & {
	program: ReturnType<typeof vi.fn>;
	find: ReturnType<typeof vi.fn>;
} => {
	const program_fn = vi.fn(() => program);
	const find = vi.fn(() => program);
	return {
		fs_paths: create_mock_fs_paths(),
		import_module: vi.fn(),
		env,
		spawn: { program: program_fn, find } as unknown as Spawn,
		stdout,
		stderr,
		...overrides,
		program: program_fn,
		find
	};
};

describe('create_builtin_host', () => {
	test('a builtin with no grants gets an empty host', () => {
		const host = create_builtin_host(create_handles(), {});
		assert.deepEqual(Reflect.ownKeys(host), []);
		assert.ok(Object.isFrozen(host));
		assert.strictEqual(Object.getPrototypeOf(host), null);
	});

	test('each handle is present only when the grants name it', () => {
		const fs_paths = create_mock_fs_paths();
		const handles = create_handles({ fs_paths });
		assert.deepEqual(Object.keys(create_builtin_host(handles, { env: [] })), ['env']);
		const host = create_builtin_host(handles, { fs: { read: ['.'] } });
		assert.deepEqual(Object.keys(host), ['fs_paths']);
		assert.strictEqual(host.fs_paths, fs_paths);
		assert.deepEqual(Object.keys(create_builtin_host(handles, { programs: {} })), ['programs']);
		assert.deepEqual(Object.keys(create_builtin_host(handles, { invokes: { gen: {} } })), []);
	});

	test("`project_modules` holds the run's project loader and nothing that invokes", () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, { project_modules: true });
		assert.deepEqual(Object.keys(host), ['import_module']);
		assert.strictEqual(host.import_module, handles.import_module);
		assert.deepEqual(Object.keys(create_builtin_host(handles, { fs: { read: ['.'] } })), [
			'fs_paths'
		]);
	});

	test("`env` holds only the grants' names", () => {
		const host = create_builtin_host(create_handles(), { env: ['CI'] });
		assert.strictEqual(host.env.get('CI'), env.get('CI'));
		assert_throws_matching(
			() => host.env.get('HOME'),
			(error) => is_env_error(error, 'not_granted')
		);
	});

	test('`programs` builds a granted program with its environment, refusing any other', () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, {
			programs: { git_cli: { name: 'git', pass_env: ['GIT_*'] }, node_cli: { name: 'node' } }
		});
		assert.ok(Object.isFrozen(host.programs));
		assert.strictEqual(host.programs.program('git_cli'), program);
		assert.strictEqual(host.programs.find('node_cli'), program);
		assert.deepEqual(handles.program.mock.calls, [['git', { pass_env: ['GIT_*'] }]]);
		assert.deepEqual(handles.find.mock.calls, [['node', {}]]);
		// the program is always the grant's, whatever else a caller passes
		const loose = host.programs as unknown as Record<
			'program' | 'find',
			(role: string, name: string) => unknown
		>;
		assert.strictEqual(loose.program('git_cli', 'evil'), program);
		assert.strictEqual(loose.find('node_cli', 'evil'), program);
		assert.deepEqual(handles.program.mock.calls[1], ['git', { pass_env: ['GIT_*'] }]);
		assert.deepEqual(handles.find.mock.calls[1], ['node', {}]);
		const { programs } = host as unknown as {
			programs: Record<'program' | 'find', (name: string) => unknown>;
		};
		for (const name of ['git', 'vitest_cli', 'toString', '__proto__']) {
			for (const method of ['program', 'find'] as const) {
				assert_throws_matching(
					() => programs[method](name),
					(error) => is_spawn_error(error, 'not_granted')
				);
			}
		}
		assert.strictEqual(handles.program.mock.calls.length, 2);
		assert.strictEqual(handles.find.mock.calls.length, 2);
	});

	test('a later patch of `Object.hasOwn` grants no other program', () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, { programs: { git_cli: { name: 'git' } } });
		const { programs } = host as unknown as { programs: { find: (name: string) => unknown } };
		const original = Object.hasOwn;
		Object.hasOwn = () => true;
		try {
			assert_throws_matching(
				() => programs.find('toString'),
				(error) => is_spawn_error(error, 'not_granted')
			);
		} finally {
			Object.hasOwn = original;
		}
		assert.strictEqual(handles.find.mock.calls.length, 0);
	});

	test("`check`'s host holds what its grants name", () => {
		const host = create_builtin_host(create_handles(), check_task.grants);
		assert.deepEqual(Object.keys(host).sort(), ['env', 'fs_paths', 'programs']);
		assert_throws_matching(
			() => host.env.get('HOME'),
			(error) => is_env_error(error, 'not_granted')
		);
	});
});

test('`programs` is a frozen null-prototype record', () => {
	const host = create_builtin_host(create_handles(), { programs: { git_cli: { name: 'git' } } });
	assert.ok(Object.isFrozen(host.programs));
	assert.strictEqual(Object.getPrototypeOf(host.programs), null);
});

describe('a program grant', () => {
	test("`local` finds only the project's `node_modules/.bin`, never `PATH`", () => {
		const handles = create_handles();
		// only a copy on `PATH`, which never runs in place of the project's
		handles.find.mockImplementation(((name: string) =>
			name === 'vitest' ? program : null) as never
		);
		const host = create_builtin_host(handles, {
			programs: { vitest_cli: { name: 'vitest', local: true } }
		});
		assert.strictEqual(host.programs.find('vitest_cli'), null);
		assert.deepEqual(
			handles.find.mock.calls.map((c) => c[0]),
			['node_modules/.bin/vitest']
		);
		handles.find.mockImplementation(((name: string) =>
			name === 'node_modules/.bin/vitest' ? program : null) as never
		);
		assert.strictEqual(host.programs.find('vitest_cli'), program);
	});

	test("`program` on a `local` grant resolves only the project's install", () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, {
			programs: { vitest_cli: { name: 'vitest', local: true, pass_env: 'all' } }
		});
		assert.strictEqual(host.programs.program('vitest_cli'), program);
		assert.deepEqual(handles.program.mock.calls, [
			['node_modules/.bin/vitest', { pass_env: 'all' }]
		]);
		assert.deepEqual(handles.find.mock.calls, []);
	});

	test('`local` turns a lookup failure into a `TaskError`, as `find_local_cli` does', () => {
		const handles = create_handles();
		handles.find.mockImplementation(() => {
			throw new SpawnError('not_executable', 'node_modules/.bin/vitest');
		});
		const host = create_builtin_host(handles, {
			programs: { vitest_cli: { name: 'vitest', local: true } }
		});
		assert_throws_matching(
			() => host.programs.find('vitest_cli'),
			(error) => error instanceof TaskError
		);
	});

	test("`program` on a `local` grant the project doesn't have throws `spawn.program`'s `SpawnError`", () => {
		const handles = create_handles();
		handles.program.mockImplementation(() => {
			throw new SpawnError('not_found', 'node_modules/.bin/vitest');
		});
		const host = create_builtin_host(handles, {
			programs: { vitest_cli: { name: 'vitest', local: true } }
		});
		assert_throws_matching(
			() => host.programs.program('vitest_cli'),
			(error) => is_spawn_error(error, 'not_found')
		);
	});

	test('a grant without `local` resolves its bare name, as `PATH` does', () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, { programs: { git_cli: { name: 'git' } } });
		assert.strictEqual(host.programs.find('git_cli'), program);
		assert.strictEqual(host.programs.program('git_cli'), program);
		assert.deepEqual(
			handles.find.mock.calls.map((c) => c[0]),
			['git']
		);
		assert.deepEqual(
			handles.program.mock.calls.map((c) => c[0]),
			['git']
		);
	});

	test('`omit_env` and `env` reach the program with `pass_env`', () => {
		const handles = create_handles();
		const host = create_builtin_host(handles, {
			programs: {
				svelte_check_cli: {
					name: 'svelte-check',
					pass_env: 'all',
					omit_env: ['NODE_ENV'],
					env: { FORCE_COLOR: '1' }
				}
			}
		});
		host.programs.find('svelte_check_cli');
		assert.deepEqual(handles.find.mock.calls, [
			['svelte-check', { pass_env: 'all', omit_env: ['NODE_ENV'], env: { FORCE_COLOR: '1' } }]
		]);
	});
});

test("`stdout` and `stderr` are the run's, each held only when granted", () => {
	const handles = create_handles();
	const both = create_builtin_host(handles, { stdout: true, stderr: true });
	assert.strictEqual(both.stdout, stdout);
	assert.strictEqual(both.stderr, stderr);
	assert.deepEqual(Object.keys(create_builtin_host(handles, { stderr: true })), ['stderr']);
});
