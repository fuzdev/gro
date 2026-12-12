import { describe, test, expect, vi, afterEach } from 'vitest';

import * as s from '@fuzdev/fuz_schema/schema.ts';

import { Args, task } from '#lib/test.task.ts';
import { create_paths } from '#lib/paths.ts';
import { cwd } from '#lib/cwd.ts';
import { SpawnError } from '#lib/spawn_error.ts';
import { is_task_error } from '#lib/task_error.ts';
import { create_mock_builtin_context } from './test_helpers.ts';
import { get_mock_spawn } from './spawn_mocks.ts';

vi.mock('#lib/spawn.ts', async () => (await import('./spawn_mocks.ts')).create_mock_spawn_module());

vi.mock('#lib/package_json.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/package_json.ts')>()),
	package_json_load: vi.fn(async () => ({
		name: 'a',
		version: '0',
		devDependencies: { vitest: '4' }
	}))
}));

afterEach(async () => {
	vi.clearAllMocks();
	(await get_mock_spawn()).reset();
});

// the flag turning off Vitest's module cache, passed unless a forwarded flag names it
const CACHE_OFF = '--fsModuleCache=false';

// the directory a platform names for Vitest's module cache, as gro's box gives one
const CACHE = '/p/node_modules/.vite/vitest/boxed-module-cache';
const CACHE_AT = `--fsModuleCachePath=${CACHE}`;

// the vitest args after the ones the test task always passes
const run_test = async (
	cli: Array<string>,
	vitest_module_cache: string | null = null
): Promise<Array<string>> => {
	await task.run(
		await create_mock_builtin_context(
			task,
			{ _: ['.test.'], dir: 'src', fail_without_tests: true },
			{ name: 'test', cli_args: cli, vitest_module_cache }
		)
	);
	const { calls } = await get_mock_spawn();
	expect(calls).toHaveLength(1);
	expect(calls[0]!.program_options).toEqual({ pass_env: 'all' });
	const vitest_args = [...calls[0]!.args];
	expect(vitest_args.slice(0, 4)).toEqual(['run', '.test.', '--dir', 'src']);
	return vitest_args.slice(4);
};

describe('test task with a missing or broken vitest', () => {
	const CTX_ARGS = { _: ['.test.'], dir: 'src', fail_without_tests: true };

	test('a missing vitest says so', async () => {
		(await get_mock_spawn()).available = () => false;
		await expect(task.run(await create_mock_builtin_context(task, CTX_ARGS))).rejects.toThrow(
			'vitest is a dependency but not installed; run `npm i`?'
		);
	});

	test("a vitest that can't run is a `TaskError`", async () => {
		const spawn_error = new SpawnError('not_executable', 'vitest');
		(await get_mock_spawn()).find_error = () => spawn_error;
		await expect(task.run(await create_mock_builtin_context(task, CTX_ARGS))).rejects.toSatisfy(
			(error) => is_task_error(error) && error.message === spawn_error.message
		);
	});
});

describe("test task passes vitest's exit code on", () => {
	const CTX_ARGS = { _: ['.test.'], dir: 'src', fail_without_tests: true };

	test("a failing vitest's code, or `128` plus the signal's number, as the `TaskError`'s `exit_code`", async () => {
		for (const [result, message, exit_code] of [
			// a failing suite
			[{ kind: 'exited', code: 1 }, 'vitest failed: code 1', 1],
			// a watch mode quit by Ctrl-C, which vitest reads from the terminal and exits with itself
			[{ kind: 'exited', code: 130 }, 'vitest failed: code 130', 130],
			[
				{ kind: 'signaled', signal: 'SIGTERM', signal_number: 15 },
				'vitest failed: signal SIGTERM',
				143
			],
			// no code of vitest's
			[
				{ kind: 'timed_out', code: null, signal: null, signal_number: null },
				'vitest failed: timed out',
				undefined
			]
		] as const) {
			(await get_mock_spawn()).result = result;
			await expect(task.run(await create_mock_builtin_context(task, CTX_ARGS))).rejects.toSatisfy(
				(error) =>
					is_task_error(error) && error.message === message && error.exit_code === exit_code
			);
		}
	});
});

describe('test task forwarded args', () => {
	test('implicit: the first section verbatim when the CLI invoked `test`', async () => {
		expect(
			await run_test(['test', '--', '--no-cache', '--testTimeout', '0123', '-t', '-foo', '--x='])
		).toEqual([CACHE_OFF, '--no-cache', '--testTimeout', '0123', '-t', '-foo', '--x=']);
	});

	test('implicit: only the first section', async () => {
		expect(await run_test(['test', '--', '--watch', '--', 'eslint', '--fix'])).toEqual([
			CACHE_OFF,
			'--watch'
		]);
	});

	test('implicit: none for a nested `test`', async () => {
		// `check`'s first section isn't `test`'s; a flag-first one, `gro check -- --watch`,
		// the CLI refuses before `check` runs (`invoke_task.invoke_cli.test.ts`)
		expect(await run_test(['check', '--', 'tsgo', '--watch'])).toEqual([CACHE_OFF]);
		(await get_mock_spawn()).reset();
		expect(await run_test(['check', '--', 'gro', 'test', '--coverage'])).toEqual([CACHE_OFF]);
	});

	test('implicit: none for a first section of a gro task', async () => {
		expect(await run_test(['test', '--', 'gro', 'test', '--coverage'])).toEqual([CACHE_OFF]);
	});

	test('implicit: what a caller passes, but for a section naming `vitest`, the explicit one', async () => {
		const run_given = async (implicit_rest_args: Array<string>): Promise<Array<string>> => {
			const ctx = await create_mock_builtin_context(task, {
				_: ['.test.'],
				dir: 'src',
				fail_without_tests: true
			});
			const mock_spawn = await get_mock_spawn();
			mock_spawn.reset();
			// the section `test` reads is its context's, whoever passed it
			await task.run({ ...ctx, implicit_rest_args });
			return mock_spawn.calls[0]!.args.slice(4);
		};
		expect(await run_given(['gro', '--x'])).toEqual([CACHE_OFF, 'gro', '--x']);
		expect(await run_given(['vitest', '--x'])).toEqual([CACHE_OFF]);
		expect(await run_given(['--x', 'vitest'])).toEqual([CACHE_OFF, '--x', 'vitest']);
	});

	test('explicit `vitest` sections at any depth, after the implicit section', async () => {
		expect(await run_test(['test', '--', 'vitest', '--watch'])).toEqual([CACHE_OFF, '--watch']);
		(await get_mock_spawn()).reset();
		expect(await run_test(['check', '--', 'vitest', '--bail', '01'])).toEqual([
			CACHE_OFF,
			'--bail',
			'01'
		]);
		(await get_mock_spawn()).reset();
		expect(await run_test(['test', '--', '--watch', '--', 'vitest', '--bail', '1'])).toEqual([
			CACHE_OFF,
			'--watch',
			'--bail',
			'1'
		]);
	});
});

describe("test task and vitest's module cache", () => {
	test("a plain run turns vitest's module cache off", async () => {
		expect(await run_test(['test'])).toEqual([CACHE_OFF]);
	});

	test("the flag goes before the forwarded args, which don't name it", async () => {
		expect(await run_test(['test', '--', '--watch', '--', 'vitest', '--bail', '1'])).toEqual([
			CACHE_OFF,
			'--watch',
			'--bail',
			'1'
		]);
	});

	test('a forwarded flag in camel or kebab case replaces it, in either section', async () => {
		for (const flag of [
			'--fsModuleCache',
			'--fsModuleCache=true',
			'--fsModuleCache=false',
			'--no-fsModuleCache',
			'--fs-module-cache',
			'--fs-module-cache=true',
			'--no-fs-module-cache'
		]) {
			for (const cli of [
				['test', '--', flag],
				['test', '--', 'vitest', flag],
				['check', '--', 'vitest', flag]
			]) {
				(await get_mock_spawn()).reset();
				expect(await run_test(cli), cli.join(' ')).toEqual([flag]);
			}
		}
	});

	test("a flag vitest doesn't read as `fsModuleCache` keeps Gro's", async () => {
		for (const flag of [
			// vitest's flags are case-sensitive
			'--fsmodulecache',
			// deprecated, and its `=false` would turn the cache on
			'--experimental.fsModuleCache=true',
			// a path alone doesn't turn the cache on
			'--fsModuleCachePath=x'
		]) {
			(await get_mock_spawn()).reset();
			expect(await run_test(['test', '--', flag]), flag).toEqual([CACHE_OFF, flag]);
		}
	});
});

describe('test task with a module cache directory', () => {
	test('names it as the cache path, the cache left on', async () => {
		expect(await run_test(['test'], CACHE)).toEqual([CACHE_AT]);
		(await get_mock_spawn()).reset();
		expect(await run_test(['test', '--', '--watch', '--', 'vitest', '--bail', '1'], CACHE)).toEqual(
			[CACHE_AT, '--watch', '--bail', '1']
		);
	});

	test('a forwarded path in camel or kebab case replaces it, in either section', async () => {
		for (const flag of [
			'--fsModuleCachePath=x',
			'--fs-module-cache-path=x',
			'--no-fsModuleCachePath'
		]) {
			for (const cli of [
				['test', '--', flag],
				['test', '--', 'vitest', flag],
				['check', '--', 'vitest', flag]
			]) {
				(await get_mock_spawn()).reset();
				expect(await run_test(cli, CACHE), cli.join(' ')).toEqual([flag]);
			}
		}
	});

	test('a forwarded `fsModuleCache` flag decides beside it', async () => {
		for (const flag of ['--no-fs-module-cache', '--fsModuleCache=false', '--fsModuleCache']) {
			(await get_mock_spawn()).reset();
			expect(await run_test(['test', '--', flag], CACHE), flag).toEqual([CACHE_AT, flag]);
		}
	});
});

test("`dir` defaults to the working directory's `src/`", () => {
	expect(s.parse_or_throw(Args, {}).dir).toBe(create_paths(cwd()).source);
});

describe('test task help and version flags', () => {
	const run_cli = async (cli: Array<string>): Promise<unknown> => {
		try {
			await run_test(cli);
			return null;
		} catch (error) {
			return error;
		}
	};

	test('a help flag for vitest is refused, in its section or the implicit one', async () => {
		for (const cli of [
			['test', '--', 'vitest', '--help'],
			// a filter before it names no tool, the args all being Vitest's
			['test', '--', 'foo', '-h']
		]) {
			const error = await run_cli(cli);
			expect(is_task_error(error) && error.message).toMatch(
				/^`-?-h(elp)?` forwarded to vitest asks/
			);
		}
		expect((await get_mock_spawn()).calls).toHaveLength(0);
	});

	test('a version flag after `run` is left to vitest, which ignores it and runs the tests', async () => {
		expect(await run_test(['test', '--', 'vitest', '--version'])).toEqual([CACHE_OFF, '--version']);
		(await get_mock_spawn()).reset();
		expect(await run_test(['test', '--', '-v'])).toEqual([CACHE_OFF, '-v']);
	});
});
