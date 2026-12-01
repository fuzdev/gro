import { describe, test, assert } from 'vitest';

import create_default_config from '#lib/gro.config.default.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';
import type { PluginContext } from '#lib/plugin.ts';
import { LIB_PATH, SVELTE_PACKAGE_DEP_NAME, SVELTEKIT_DEP_NAME } from '#lib/constants.ts';

import { create_mock_fs_dir, create_mock_project_fs_paths, mock_tree } from './fs_mocks.ts';

// the names of the plugins the default config creates for a project, as `dev` and `build` call it
const create_plugin_names = async (
	package_json: object,
	tree: Record<string, string> = {}
): Promise<Array<string>> => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, {
		'package.json': JSON.stringify({ name: 'p', version: '0.0.0', ...package_json }),
		...tree
	});
	const config = await create_default_config(create_empty_gro_config());
	const ctx = { host: { fs_paths: create_mock_project_fs_paths(project) } };
	assert(config.plugins);
	const plugins = await config.plugins(ctx as unknown as PluginContext);
	return plugins.map((plugin) => plugin.name);
};

const LIB_TREE = { [`${LIB_PATH}/a.ts`]: '' };

describe("the default config's plugins", () => {
	test('are gen alone in a project without SvelteKit', async () => {
		assert.deepEqual(await create_plugin_names({}, LIB_TREE), ['gro_plugin_gen']);
	});

	test('are gen and the app in a SvelteKit project that packages no library', async () => {
		const app = { devDependencies: { [SVELTEKIT_DEP_NAME]: '3' } };
		assert.deepEqual(await create_plugin_names(app, LIB_TREE), [
			'gro_plugin_gen',
			'gro_plugin_sveltekit_app'
		]);
	});

	test('are gen, the library, and the app, in that order, in a SvelteKit library', async () => {
		const library = {
			devDependencies: { [SVELTEKIT_DEP_NAME]: '3', [SVELTE_PACKAGE_DEP_NAME]: '3' }
		};
		assert.deepEqual(await create_plugin_names(library, LIB_TREE), [
			'gro_plugin_gen',
			'gro_plugin_sveltekit_library',
			'gro_plugin_sveltekit_app'
		]);
	});
});
