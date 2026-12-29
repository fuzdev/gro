import { describe, test, assert, vi, beforeEach, afterEach } from 'vitest';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { task as changeset_task, type Args } from '#lib/changeset.task.ts';
import { fs, type FsDir } from '#lib/fs.ts';
import { TaskError } from '#lib/task_error.ts';
import { SpawnError } from '#lib/spawn_error.ts';
import type { SpawnOutput, SpawnResult } from '#lib/spawn.ts';

import { create_mock_task_context } from './test_helpers.ts';
import { get_mock_spawn, type MockSpawn } from './spawn_mocks.ts';

vi.mock('#lib/spawn.ts', async () => (await import('./spawn_mocks.ts')).create_mock_spawn_module());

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

const to_version_output = (stdout: string, code = 0): SpawnOutput => ({
	kind: 'exited',
	code,
	stdout,
	stderr: '',
	truncated: false
});

/**
 * A project with its own Changesets 3 and no other program, git included, that fails the CLI call
 * `failing` names with code `3`, and whose `changeset init` writes a config as the real one does.
 */
const install_cli_mocks = async (
	failing: ReadonlyArray<string> | null,
	init_access = 'restricted'
): Promise<MockSpawn> => {
	const mock_spawn = await get_mock_spawn();
	mock_spawn.reset();
	mock_spawn.out_result = () => to_version_output('3.0.3\n');
	mock_spawn.result = async (call) => {
		if (failing && failing.join(' ') === call.args.join(' ')) return { kind: 'exited', code: 3 };
		if (call.args[0] === 'init')
			await dir.write('config.json', JSON.stringify({ access: init_access }));
		return OK;
	};
	return mock_spawn;
};

/** The args of each command the task ran, in order. */
const to_calls = async (): Promise<Array<ReadonlyArray<string>>> =>
	(await get_mock_spawn()).calls.map(({ args }) => args);

describe('gro changeset with a message', () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		dir = await fs.temp_dir('gro-changeset-task-');
		await dir.write('config.json', '{}');
	});

	afterEach(async () => {
		await dir[Symbol.asyncDispose]();
	});

	test('has Changesets write it, with the bump of the package, and looks for no git', async () => {
		for (const [args, bump] of [
			[{}, 'patch'],
			[{ minor: true }, 'minor'],
			[{ major: true }, 'major']
		] as const) {
			const mock_spawn = await install_cli_mocks(null);
			await run_changeset(args);
			assert.deepEqual(await to_calls(), [
				['--version'],
				['add', '--message=the message', `--${bump}=pkg`]
			]);
			assert.deepEqual(mock_spawn.finds, ['node_modules/.bin/changeset']);
		}
	});

	test('passes whole a message that looks like a flag, spans lines, or is a plain number', async () => {
		for (const message of [
			'--minor=x',
			'-m',
			'--',
			'fix: a\n\n- b = c',
			'42',
			'v1.0',
			'Infinity'
		]) {
			await install_cli_mocks(null);
			await run_changeset({ _: [message] });
			assert.deepEqual((await to_calls())[1], ['add', `--message=${message}`, '--patch=pkg']);
		}
	});

	test('refuses a message Changesets would read as another number, running nothing', async () => {
		for (const [message, printed, number] of [
			['007', '007', '7'],
			['1.0', '1.0', '1'],
			['0x10', '0x10', '16'],
			['-0', '-0', '0'],
			[' ', "' '", '0']
		] as const) {
			await install_cli_mocks(null);
			const error = await to_task_error({ _: [message] });
			assert.strictEqual(
				error.message,
				`Changesets reads the message ${printed} as a number and would write ${number}: reword it`
			);
			assert.deepEqual(await to_calls(), []);
		}
	});

	test('refuses a Changesets older than 3 before it inits, naming the install that replaces it', async () => {
		await dir.remove('config.json');
		for (const [is_local, flag] of [
			[true, '-D'],
			[false, '-g']
		] as const) {
			const mock_spawn = await install_cli_mocks(null);
			mock_spawn.available = (name) => name.startsWith('node_modules/') === is_local;
			mock_spawn.out_result = () => to_version_output('2.30.0\n');
			const error = await to_task_error();
			assert.strictEqual(
				error.message,
				`gro changeset with a message needs Changesets 3 or later, and found 2.30.0: npm i ${flag} @changesets/cli@latest`
			);
			assert.deepEqual(await to_calls(), [['--version']]);
		}
	});

	test('takes a later major version and a prerelease', async () => {
		for (const version of ['10.0.0', '3.0.0-next.8']) {
			const mock_spawn = await install_cli_mocks(null);
			mock_spawn.out_result = () => to_version_output(version + '\n');
			await run_changeset();
			assert.lengthOf(await to_calls(), 2);
		}
	});

	test('refuses a Changesets whose version it cannot read', async () => {
		for (const output of [
			to_version_output(''),
			to_version_output('changeset 3.0.3\n'),
			to_version_output('3.0.3\n', 1)
		]) {
			const mock_spawn = await install_cli_mocks(null);
			mock_spawn.out_result = () => output;
			const error = await to_task_error();
			assert.strictEqual(
				error.message,
				"gro changeset with a message needs Changesets 3 or later, and couldn't read the version of the one it found: npm i -D @changesets/cli@latest"
			);
			assert.deepEqual(await to_calls(), [['--version']]);
		}
	});

	test('a Changesets that cannot be started for its version is a TaskError', async () => {
		const mock_spawn = await install_cli_mocks(null);
		mock_spawn.out_result = () => {
			throw new SpawnError('not_executable', 'changeset');
		};
		assert.include((await to_task_error()).message, 'not_executable: changeset');
	});

	test('a failed `changeset add` is a TaskError, its command quoted', async () => {
		await install_cli_mocks(['add', '--message=the message', '--patch=pkg']);
		const error = await to_task_error();
		assert.include(
			error.message,
			"`changeset add '--message=the message' --patch=pkg` failed: code 3"
		);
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

	test('prompts on any version of Changesets, and looks for no git', async () => {
		const mock_spawn = await install_cli_mocks(null);
		mock_spawn.out_result = () => to_version_output('2.30.0\n');
		await run_changeset({ _: [] });
		assert.deepEqual(await to_calls(), [[]]);
		assert.deepEqual(mock_spawn.finds, ['node_modules/.bin/changeset']);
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

	test('inits, then writes the changeset or prompts, and looks for no git', async () => {
		const cases: Array<[_: Args['_'], calls: Array<Array<string>>]> = [
			[['the message'], [['--version'], ['init'], ['add', '--message=the message', '--patch=pkg']]],
			[[], [['init'], []]]
		];
		for (const [_, calls] of cases) {
			const mock_spawn = await install_cli_mocks(null);
			await run_changeset({ _ });
			assert.deepEqual(await to_calls(), calls);
			assert.deepEqual(mock_spawn.finds, ['node_modules/.bin/changeset']);
			await dir.remove('config.json');
		}
	});

	test('a `changeset init` that writes no config, as when cancelled, is a TaskError', async () => {
		const mock_spawn = await install_cli_mocks(null);
		mock_spawn.result = OK;
		const error = await to_task_error();
		assert.strictEqual(
			error.message,
			`\`changeset init\` wrote no ${join(dir.path, 'config.json')}`
		);
		assert.deepEqual(await to_calls(), [['--version'], ['init']]);
		const escaped = await to_task_error({ dir: join(dir.path, 'a\u001bb') });
		assert.include(escaped.message, 'a\\u{1b}b/config.json');
	});

	const read_config = async (): Promise<Record<string, unknown>> =>
		JSON.parse(await readFile(join(dir.path, 'config.json'), 'utf8'));

	test('restricted access writes the changelog and stays restricted', async () => {
		await install_cli_mocks(null);
		await run_changeset({ _: [], access: 'restricted', changelog: 'my-changelog' });
		assert.deepEqual(await read_config(), { access: 'restricted', changelog: 'my-changelog' });
	});

	test('restricted access overrides a public default from init', async () => {
		await install_cli_mocks(null, 'public');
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
