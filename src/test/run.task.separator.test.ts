import { test, expect, vi, afterEach } from 'vitest';

import { invoke_cli } from '#lib/invoke_task.ts';
import { to_raw_rest_args, to_run_script, to_task_args } from '#lib/task_args.ts';
import { spawn_with_loader } from '#lib/gro_helpers.ts';
import { create_mock_config, create_test_deps } from './test_helpers.ts';
import { create_mock_fs_paths } from './fs_mocks.ts';

// every path `gro run` is given names a file, whatever it's named
vi.mock('#lib/fs_paths.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/fs_paths.ts')>()),
	create_fs_paths: () => ({
		open_path: async (path: string) => ({ dir: { exists: async () => true }, path })
	})
}));
vi.mock('#lib/gro_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/gro_helpers.ts')>()),
	spawn_with_loader: vi.fn(async () => ({ kind: 'exited', code: 0 }))
}));
vi.mock('#lib/internal/node_gro_module_path.ts', () => ({
	resolve_gro_module_path: vi.fn(() => '/loader.js')
}));

afterEach(() => {
	vi.clearAllMocks();
});

// the path and script args `gro run` spawns Node with for the CLI args after `gro`
const run_cli = async (argv: Array<string>): Promise<[string, Array<string>]> => {
	await invoke_cli(
		create_test_deps({
			fs_paths: create_mock_fs_paths(),
			raw_rest_args: to_raw_rest_args(argv)
		}),
		to_task_args(argv),
		await create_mock_config()
	);
	expect(vi.mocked(spawn_with_loader)).toHaveBeenCalledTimes(1);
	const [, , path, script_argv] = vi.mocked(spawn_with_loader).mock.calls[0]!;
	return [path, [...script_argv]];
};

test("`gro run -- <path>` runs the path whatever it's named, as the gro binary does", async () => {
	// the rows of the gro binary's `run` table (`run_parses_its_options_up_to_the_file`)
	for (const [argv, expected] of [
		[
			['--', '-a.js'],
			['-a.js', []]
		],
		[
			['--', '--'],
			['--', []]
		],
		[
			['--', 'help'],
			['help', []]
		],
		[
			['--', 'a.js', '--', 'x'],
			['a.js', ['--', 'x']]
		]
	] as const) {
		vi.clearAllMocks();
		expect(await run_cli(['run', ...argv])).toEqual(expected);
		const [path, script_argv] = expected;
		expect(to_run_script(['run', ...argv])).toEqual({ path, argv: script_argv, grant_flags: [] });
	}
});
