import { test, expect, vi } from 'vitest';

import { gro_plugin_sveltekit_library } from '#lib/gro_plugin_sveltekit_library.ts';
import { create_mock_plugin_context } from './test_helpers.ts';
import { create_mock_spawn } from './spawn_mocks.ts';

vi.mock('#lib/sveltekit_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/sveltekit_helpers.ts')>()),
	run_svelte_package: vi.fn(async () => undefined)
}));

vi.mock('#lib/package_json.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/package_json.ts')>()),
	package_json_load: vi.fn(async () => ({ name: 'a', version: '0' }))
}));

// a build's plugin context, its forwarded args the CLI's after the first `--`,
// with no fs or spawn of its own, since what reaches them is mocked
const to_ctx = (raw_rest_args: ReadonlyArray<string>) =>
	create_mock_plugin_context({
		dev: false,
		watch: false,
		host: { fs_paths: {} as never, spawn: create_mock_spawn() },
		raw_rest_args
	});

test('a forwarded help or version flag is refused before `svelte-package` runs', async () => {
	const { run_svelte_package } = vi.mocked(await import('#lib/sveltekit_helpers.ts'));
	for (const flag of ['-h', '--version']) {
		await expect(
			gro_plugin_sveltekit_library().setup!(to_ctx(['--', 'svelte-package', flag]))
		).rejects.toThrow(`\`${flag}\` forwarded to svelte-package asks it for its `);
	}
	expect(run_svelte_package).not.toHaveBeenCalled();
});
