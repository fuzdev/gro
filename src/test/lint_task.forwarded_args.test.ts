import { describe, test, expect, vi, afterEach } from 'vitest';
import { args_parse } from '@fuzdev/fuz_util/args.ts';

import { Args, task } from '#lib/lint.task.ts';
import { create_mock_builtin_context } from './test_helpers.ts';
import { get_mock_spawn } from './spawn_mocks.ts';

vi.mock('#lib/spawn.ts', async () => (await import('./spawn_mocks.ts')).create_mock_spawn_module());

// the project's SvelteKit sync state is the checkout's, which any `svelte-kit sync` running
// beside the suite rewrites, so the sync step is stubbed out of these tests
vi.mock('#lib/sveltekit_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/sveltekit_helpers.ts')>()),
	sveltekit_sync_if_obviously_needed: vi.fn(async () => {})
}));

afterEach(async () => {
	(await get_mock_spawn()).reset();
});

const run_lint = async (
	forwarded: Array<string>,
	_: Array<string> = []
): Promise<Array<string>> => {
	await task.run(
		await create_mock_builtin_context(
			task,
			{ _ },
			{ name: 'lint', cli_args: ['lint', '--', 'eslint', ...forwarded] }
		)
	);
	const { finds, calls } = await get_mock_spawn();
	expect(finds[0]).toBe('node_modules/.bin/eslint');
	expect(calls).toHaveLength(1);
	expect(calls[0]!.program_options).toEqual({ pass_env: 'all' });
	return [...calls[0]!.args];
};

describe('lint task forwarded args', () => {
	test('forwards the text verbatim after the paths and `--max-warnings 0`', async () => {
		expect(await run_lint(['--no-cache', '--rule', '-foo', '--x='], ['src'])).toEqual([
			'src',
			'--max-warnings',
			'0',
			'--no-cache',
			'--rule',
			'-foo',
			'--x='
		]);
	});

	test('a forwarded `--max-warnings` in any form drops the default', async () => {
		expect(await run_lint(['--max-warnings', '-1'])).toEqual(['--max-warnings', '-1']);
		(await get_mock_spawn()).reset();
		expect(await run_lint(['--max-warnings=10'])).toEqual(['--max-warnings=10']);
	});
});

test('`--eslint_cli` is refused, ESLint being the only linter', () => {
	expect(args_parse({ eslint_cli: 'oxlint' }, Args).ok).toBe(false);
});

test("ESLint gets its own section, not another tool's", async () => {
	await task.run(
		await create_mock_builtin_context(
			task,
			{ _: [] },
			{ name: 'lint', cli_args: ['lint', '--', 'oxlint', '--x', '--', 'eslint', '--y'] }
		)
	);
	const { calls } = await get_mock_spawn();
	expect(calls).toHaveLength(1);
	expect(calls[0]!.name).toBe('node_modules/.bin/eslint');
	expect(calls[0]!.args).toEqual(['--max-warnings', '0', '--y']);
});

test('a forwarded help or version flag is refused before ESLint runs', async () => {
	for (const flag of ['--help', '-v']) {
		await expect(
			task.run(
				await create_mock_builtin_context(
					task,
					{ _: [] },
					{ name: 'lint', cli_args: ['lint', '--', 'eslint', '--cache', flag] }
				)
			)
		).rejects.toThrow(`\`${flag}\` forwarded to eslint asks it for its `);
	}
	expect((await get_mock_spawn()).calls).toHaveLength(0);
});
