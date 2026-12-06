import { test, assert, vi } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { run_gen_task } from '#lib/gen.task.ts';
import type { GenResults } from '#lib/gen.ts';
import { run_gen } from '#lib/run_gen.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';

import { create_mock_logger, create_mock_timings } from './test_helpers.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';

vi.mock('#lib/gen.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/gen.ts')>()),
	find_genfiles: vi.fn(async () => ({ ok: true, value: { resolved_input_files: [] } })),
	load_genfiles: vi.fn(async () => ({ ok: true, value: { modules: [] } }))
}));

vi.mock('#lib/run_gen.ts', () => ({ run_gen: vi.fn() }));

// the temp project has no SvelteKit to sync
vi.mock('#lib/sveltekit_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/sveltekit_helpers.ts')>()),
	sveltekit_sync_if_obviously_needed: vi.fn(async () => {})
}));

/**
 * Runs the task in `dir` to one genfile writing `content` to `a.ts`,
 * returning the results table it logged, uncolored as the tests' printer leaves it.
 */
const gen_once = async (dir: string, content: string): Promise<string> => {
	const id = join(dir, 'a.gen.ts');
	const success = {
		ok: true as const,
		id,
		files: [{ id: join(dir, 'a.ts'), content, origin_id: id, format: false }],
		elapsed: 1
	};
	vi.mocked(run_gen).mockResolvedValue({
		results: [success],
		successes: [success],
		failures: [],
		input_count: 1,
		output_count: 1,
		elapsed: 1
	} satisfies GenResults);
	const log = create_mock_logger();
	await run_gen_task(
		{ _: [], root_dirs: [dir], check: false },
		{ config: create_empty_gro_config() },
		{
			fs_paths: await create_project_fs_paths(dir),
			import_module: vi.fn(),
			programs: { find: vi.fn(() => null) },
			load_svelte_config: vi.fn(),
			log,
			timings: create_mock_timings()
		}
	);
	const table = vi
		.mocked(log.info)
		.mock.calls.flat()
		.map(String)
		.find((line) => line.startsWith('gen results:'));
	assert.ok(table);
	return table;
};

test('the results table marks a new, a changed, and an unchanged output by its symbol, with an arrow to it', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_gen_task_results_'));
	try {
		for (const [content, line] of [
			['a', '\t●  1.0ms  ./a.gen.ts → ./a.ts'],
			['b', '\t◐  1.0ms  ./a.gen.ts → ./a.ts'],
			['b', '\t○  1.0ms  ./a.gen.ts → ./a.ts']
		] as const) {
			const table = await gen_once(dir, content);
			assert.strictEqual(table.split('\n')[1], line, table);
		}
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
