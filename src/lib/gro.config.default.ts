import type { CreateGroConfig } from './gro_config.ts';

// TODO hacky, maybe extract utils?

/**
 * This is the default config that's passed to `gro.config.ts`
 * if it exists in the current project, and if not, this is the final config.
 * It looks at `package.json` and the filesystem and tries to do the right thing:
 *
 * - if `@sveltejs/kit`, assumes a SvelteKit frontend
 * - if `@sveltejs/package` + the lib directory, assumes a Node library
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
