import type { CreateGroConfig } from './gro_config.ts';

// TODO hacky, maybe extract utils?

/**
 * The default config, which a project without a `gro.config.ts` gets, and which is passed to the
 * function one exports. Its plugins are:
 *
 * - `gro_plugin_gen`, always
 * - `gro_plugin_sveltekit_library`, when `has_sveltekit_library` finds a SvelteKit library
 * - `gro_plugin_sveltekit_app`, when `has_sveltekit_app` finds a SvelteKit app
 */
const config: CreateGroConfig = (cfg) => {
	// Detection is deferred into `plugins` because every Gro invocation loads the config,
	// but only `dev` and `build` create plugins - this keeps reading `package.json`
	// and loading the plugins' modules off the path of every other task.
	cfg.plugins = async ({ host: { fs_paths } }) => {
		const { package_json_load } = await import('./package_json.ts');
		const { has_sveltekit_app, has_sveltekit_library } = await import('./sveltekit_helpers.ts');

		const package_json = await package_json_load(fs_paths); // TODO gets wastefully loaded by some plugins, maybe put in plugin/task context? how does that interact with `map_package_json`?

		const has_sveltekit_app_result = has_sveltekit_app(package_json);
		const has_sveltekit_library_result = await has_sveltekit_library(fs_paths, package_json);

		// put things that generate files before SvelteKit so it can see them
		return [
			(await import('./gro_plugin_gen.ts')).gro_plugin_gen(),
			has_sveltekit_library_result.ok
				? (await import('./gro_plugin_sveltekit_library.ts')).gro_plugin_sveltekit_library()
				: null,
			has_sveltekit_app_result.ok
				? (await import('./gro_plugin_sveltekit_app.ts')).gro_plugin_sveltekit_app()
				: null
		].filter((v) => v !== null);
	};

	return cfg;
};

export default config;
