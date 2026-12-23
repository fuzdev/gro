import type { TaskContext } from './task.ts';
import type { Env } from './env.ts';
import type { FsPaths } from './fs_paths.ts';
import type { ImportModule } from './modules.ts';
import type { Spawn } from './spawn.ts';

/**
 * Custom behavior for `gro dev` and `gro build`.
 *
 * Each hook runs for every plugin before the next hook starts, one plugin at a time, in the order the
 * config returns them. An error fails the task and skips every call after it, `teardown` included.
 */
export interface Plugin<TPluginContext extends PluginContext = PluginContext> {
	name: string;
	setup?: (ctx: TPluginContext) => void | Promise<void>;
	/** Runs only in `gro build`, to produce final artifacts from what the `setup` hooks built. */
	adapt?: (ctx: TPluginContext) => void | Promise<void>;
	/** Runs in `gro build` and `gro dev --no-watch`, never in `gro dev`'s watch mode. */
	teardown?: (ctx: TPluginContext) => void | Promise<void>;
}

export type PluginsCreateConfig<TPluginContext extends PluginContext = PluginContext> = (
	ctx: TPluginContext
) => Array<Plugin<TPluginContext>> | Promise<Array<Plugin<TPluginContext>>>;

/**
 * The handles `gro dev` or `gro build` opens for its plugins, so a plugin module needn't import a
 * host module or `node:`, which every command that loads the config would then load too.
 * They're the task's own, not cut per plugin.
 */
export interface PluginHost {
	readonly fs_paths: FsPaths;
	readonly env: Env;
	readonly spawn: Spawn;
	/** Loads the project's modules, like the genfiles `gro_plugin_gen` checks. */
	readonly import_module: ImportModule;
	/**
	 * The absolute path of the running Gro's Node loader, for a plugin that runs a file as `gro run`
	 * does (`spawn_with_loader_args`).
	 */
	readonly loader_path: string;
}

export interface PluginContext<TArgs = object> extends TaskContext<TArgs> {
	dev: boolean;
	watch: boolean;
	host: PluginHost;
}

/**
 * Widens a `TaskContext` to a `PluginContext` by adding `host`, `dev`, and `watch`.
 * Copies property descriptors rather than spreading, because `svelte_config` is a getter, and
 * spreading would load the Svelte config even when no plugin reads it.
 */
export const to_plugin_context = <TArgs>(
	ctx: TaskContext<TArgs>,
	host: PluginHost,
	dev: boolean,
	watch: boolean
): PluginContext<TArgs> =>
	Object.defineProperties(
		{ dev, watch, host },
		Object.getOwnPropertyDescriptors(ctx)
	) as PluginContext<TArgs>;

/** The config's plugins. */
export class Plugins<TPluginContext extends PluginContext> {
	readonly ctx: TPluginContext;
	readonly instances: Array<Plugin<TPluginContext>>;

	constructor(ctx: TPluginContext, instances: Array<Plugin>) {
		this.ctx = ctx;
		this.instances = instances;
	}

	/** Creates the plugins with the config's `plugins`, running none of their hooks. */
	static async create<TPluginContext extends PluginContext>(
		ctx: TPluginContext
	): Promise<Plugins<TPluginContext>> {
		const { timings } = ctx;
		const timing_to_create = timings.start('plugins.create');
		const instances: Array<Plugin> = await ctx.config.plugins(ctx);
		const plugins = new Plugins(ctx, instances);
		timing_to_create();
		return plugins;
	}

	async setup(): Promise<void> {
		const { ctx, instances } = this;
		if (!instances.length) return;
		const { timings, log } = ctx;
		const timing_to_setup = timings.start('plugins.setup');
		for (const plugin of instances) {
			if (!plugin.setup) continue;
			log.debug('setup plugin', plugin.name);
			const timing = timings.start(`setup:${plugin.name}`);
			await plugin.setup(ctx);
			timing();
		}
		timing_to_setup();
	}

	async adapt(): Promise<void> {
		const { ctx, instances } = this;
		const { timings } = ctx;
		const timing_to_run_adapters = timings.start('plugins.adapt');
		for (const plugin of instances) {
			if (!plugin.adapt) continue;
			const timing = timings.start(`adapt:${plugin.name}`);
			await plugin.adapt(ctx);
			timing();
		}
		timing_to_run_adapters();
	}

	async teardown(): Promise<void> {
		const { ctx, instances } = this;
		if (!instances.length) return;
		const { timings, log } = ctx;
		const timing_to_teardown = timings.start('plugins.teardown');
		for (const plugin of instances) {
			if (!plugin.teardown) continue;
			log.debug('teardown plugin', plugin.name);
			const timing = timings.start(`teardown:${plugin.name}`);
			await plugin.teardown(ctx);
			timing();
		}
		timing_to_teardown();
	}
}
