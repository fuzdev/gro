import { describe, test, assert, vi, beforeEach, afterEach } from 'vitest';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { task as changeset_task, type Args } from '#lib/changeset.task.ts';
import { fs, type FsDir } from '#lib/fs.ts';
import { TaskError } from '#lib/task_error.ts';
import type { SpawnResult } from '#lib/spawn.ts';

import { create_mock_task_context } from './test_helpers.ts';
import { get_mock_spawn } from './spawn_mocks.ts';
import { answer_git_call, git_ops, install_mock_git } from './git_mocks.ts';

vi.mock('#lib/spawn.ts', async () =>
	(await import('./git_mocks.ts')).create_mock_git_spawn_module()
);

vi.mock('#lib/package_json.ts', async (import_original) => {
	const actual = await import_original<typeof import('#lib/package_json.ts')>();
	return { ...actual, package_json_load: vi.fn(async () => ({ name: 'pkg', private: false })) };
});

vi.mock('#lib/npm_install_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/npm_install_helpers.ts')>()),
	install_with_cache_healing_or_throw: vi.fn(async () => undefined)
}));

vi.mock('#lib/sveltekit_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/sveltekit_helpers.ts')>()),
	has_sveltekit_library: vi.fn(async () => ({ ok: true }))
}));

const OK: SpawnResult = { kind: 'exited', code: 0 };

let dir: FsDir & AsyncDisposable;

const to_context = (args: Partial<Args> = {}) =>
	create_mock_task_context<Args>({
		_: ['the message'],
		minor: false,
		major: false,
		dir: dir.path,
		changelog: '@changesets/changelog-git',
		dep: false,
		...args
	});

const run_changeset = (args?: Partial<Args>) => changeset_task.run(to_context(args));

const to_task_error = async (args?: Partial<Args>): Promise<TaskError> => {
	let error: unknown;
	try {
		await run_changeset(args);
	} catch (e) {
		error = e;
	}
	assert.instanceOf(error, TaskError);
	return error;
};

/**
 * Fails the changeset CLI call `failing` names with code `3`, and every `git add` when `add_code`
 * is given, while `changeset init` writes a config as the real one does.
 */
const install_cli_mocks = async (
	failing: ReadonlyArray<string> | null,
	add_code = 0,
	init_access = 'restricted'
): Promise<void> => {
	const mock_spawn = await get_mock_spawn();
	mock_spawn.reset();
	install_mock_git(mock_spawn);
	mock_spawn.result = async (call) => {
		if (call.name === 'git') return answer_git_call(call);
		if (failing && failing.join(' ') === call.args.join(' ')) return { kind: 'exited', code: 3 };
		if (call.args[0] === 'init')
			await dir.write('config.json', JSON.stringify({ access: init_access }));
		if (call.args[0] === 'add') await dir.write('new-changeset.md', '---\n---\n');
		return OK;
	};
	git_ops.git_command.mockImplementation(async (_name, args: Array<string>) =>
		args[0] === 'add' ? { kind: 'exited', code: add_code } : OK
	);
};

/** The args of each `git` command the task ran. */
const to_git_calls = async (): Promise<Array<ReadonlyArray<string>>> =>
	(await get_mock_spawn()).calls.filter(({ name }) => name === 'git').map(({ args }) => args);

/** Hides git from the task, as on a machine without it. */
const uninstall_git = async (): Promise<void> => {
	const mock_spawn = await get_mock_spawn();
	const { available } = mock_spawn;
	mock_spawn.available = (name) => name !== 'git' && available(name);
};

const read_changeset = (): Promise<string> => readFile(join(dir.path, 'new-changeset.md'), 'utf8');

describe('gro changeset with a message', () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		dir = await fs.temp_dir('gro-changeset-task-');
		await dir.write('config.json', '{}');
	});

	afterEach(async () => {
		await dir[Symbol.asyncDispose]();
	});

	test('writes the changeset and runs no git', async () => {
		for (const [args, bump] of [
			[{}, 'patch'],
			[{ minor: true }, 'minor'],
			[{ major: true }, 'major']
		] as const) {
			await install_cli_mocks(null);
			await run_changeset(args);
			assert.strictEqual(await read_changeset(), `---\n"pkg": ${bump}\n---\n\nthe message\n`);
			assert.deepEqual(await to_git_calls(), []);
			await dir.remove('new-changeset.md');
		}
	});

	test('needs no git installed', async () => {
		await install_cli_mocks(null);
		await uninstall_git();
		await run_changeset();
		assert.include(await read_changeset(), 'the message');
	});

	test('a failed `changeset add --empty` is a TaskError', async () => {
		await install_cli_mocks(['add', '--empty']);
		const error = await to_task_error();
		assert.include(error.message, '`changeset add --empty` failed: code 3');
	});

	test('throws when `changeset add --empty` adds no file or more than one, and writes neither', async () => {
		for (const [names, message] of [
			[[], 'expected to find a new changeset file'],
			[['one.md', 'two.md'], 'expected to find exactly one new changeset file']
		] as const) {
			await install_cli_mocks(null);
			(await get_mock_spawn()).result = async () => {
				for (const name of names) await dir.write(name, '---\n---\n');
				return OK;
			};
			let error: unknown;
			try {
				await run_changeset();
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, Error);
			assert.strictEqual(error.message, message);
			for (const name of names) {
				assert.strictEqual(await readFile(join(dir.path, name), 'utf8'), '---\n---\n');
			}
		}
	});
});

describe('gro changeset with no message', () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		dir = await fs.temp_dir('gro-changeset-task-');
		await dir.write('config.json', '{}');
	});

	afterEach(async () => {
		await dir[Symbol.asyncDispose]();
	});

	test('a failed interactive `changeset` is a TaskError', async () => {
		await install_cli_mocks([]);
		const error = await to_task_error({ _: [] });
		assert.include(error.message, '`changeset` failed: code 3');
	});

	test('stages the changeset directory after the prompt, and commits nothing', async () => {
		await install_cli_mocks(null);
		await run_changeset({ _: [] });
		const { calls } = await get_mock_spawn();
		assert.deepEqual(
			calls.map(({ args }) => args),
			[[], ['add', '--', dir.path]]
		);
	});

	test('fails before the prompt without git', async () => {
		await install_cli_mocks(null);
		await uninstall_git();
		const error = await to_task_error({ _: [] });
		assert.include(error.message, 'git not found on PATH');
		assert.deepEqual((await get_mock_spawn()).calls, []);
	});

	test('a failed `git add` after the prompt is a TaskError', async () => {
		await install_cli_mocks(null, 1);
		const error = await to_task_error({ _: [] });
		assert.include(error.message, 'failed: code 1');
	});
});

describe('gro changeset initing', () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		dir = await fs.temp_dir('gro-changeset-task-');
	});

	afterEach(async () => {
		await dir[Symbol.asyncDispose]();
	});

	test('a failed `changeset init` is a TaskError', async () => {
		await install_cli_mocks(['init']);
		const error = await to_task_error({ _: [] });
		assert.include(error.message, '`changeset init` failed: code 3');
	});

	test('a message inits and writes the changeset with no git run or installed', async () => {
		await install_cli_mocks(null);
		await uninstall_git();
		await run_changeset();
		const { calls } = await get_mock_spawn();
		assert.deepEqual(
			calls.map(({ args }) => args),
			[['init'], ['add', '--empty']]
		);
		assert.include(await read_changeset(), 'the message');
	});

	test('a message on a first run leaves git alone when it is installed', async () => {
		await install_cli_mocks(null);
		await run_changeset();
		assert.deepEqual(await to_git_calls(), []);
	});

	test('with no message stages once, after the prompt', async () => {
		await install_cli_mocks(null);
		await run_changeset({ _: [] });
		const { calls } = await get_mock_spawn();
		assert.deepEqual(
			calls.map(({ args }) => args),
			[['init'], [], ['add', '--', dir.path]]
		);
	});

	test('with no message and no git fails before it inits', async () => {
		await install_cli_mocks(null);
		await uninstall_git();
		const error = await to_task_error({ _: [] });
		assert.include(error.message, 'git not found on PATH');
		assert.deepEqual((await get_mock_spawn()).calls, []);
	});

	const read_config = async (): Promise<Record<string, unknown>> =>
		JSON.parse(await readFile(join(dir.path, 'config.json'), 'utf8'));

	test('restricted access writes the changelog and stays restricted', async () => {
		await install_cli_mocks(null);
		await run_changeset({ _: [], access: 'restricted', changelog: 'my-changelog' });
		assert.deepEqual(await read_config(), { access: 'restricted', changelog: 'my-changelog' });
	});

	test('restricted access overrides a public default from init', async () => {
		await install_cli_mocks(null, 0, 'public');
		await run_changeset({ _: [], access: 'restricted', changelog: 'my-changelog' });
		assert.deepEqual(await read_config(), { access: 'restricted', changelog: 'my-changelog' });
	});

	test("`--dep` installs the changelog, checking Gro's packages only when Gro is on disk", async () => {
		const { install_with_cache_healing_or_throw } = vi.mocked(
			await import('#lib/npm_install_helpers.ts')
		);
		await install_cli_mocks(null);
		const ctx = to_context({ _: [], dep: true });
		await changeset_task.run(ctx);
		const [, checked] = install_with_cache_healing_or_throw.mock.calls[0]!;
		assert.ok(checked.throw_if_gro_packages_changed);
		assert.strictEqual(checked.gro_dir, ctx.gro.dir);
		vi.clearAllMocks();
		// not inited again, so `--dep` installs again
		await dir.remove('config.json');
		await install_cli_mocks(null);
		await changeset_task.run({
			...to_context({ _: [], dep: true }),
			gro: { version: '0.0.0-test', dir: null }
		});
		const [, unchecked] = install_with_cache_healing_or_throw.mock.calls[0]!;
		assert.deepEqual(Object.keys(unchecked).sort(), ['install_args', 'log', 'stderr']);
	});

	test('public access writes both', async () => {
		await install_cli_mocks(null);
		await run_changeset({ _: [], access: 'public', changelog: 'my-changelog' });
		assert.deepEqual(await read_config(), { access: 'public', changelog: 'my-changelog' });
	});
});
