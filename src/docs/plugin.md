# plugin

During the [`gro dev`](dev.md) and [`gro build`](build.md) tasks,
Gro uses `Plugin`s to support custom usecases outside of the normal build pipeline.

Plugins run one at a time, in the order the config's `plugins` returns them,
and each step runs for every plugin before the next: `setup`, `adapt`, `teardown`.

- `gro dev` passes `{dev: true, watch: true}`, with `watch: false` under `--no-watch`, and `gro build` passes both `false`
- `adapt` runs only in `gro build`
- `teardown` runs in `gro build` and `gro dev --no-watch`; in watch mode the plugins live as long as Gro

Gro's builtin plugins:

- [`@fuzdev/gro/gro_plugin_server.ts`](../lib/gro_plugin_server.ts) - runs a server entry
  beside the Vite dev server and restarts it when the entry or its imports change,
  see [the docs](./gro_plugin_server.md)
- [`@fuzdev/gro/gro_plugin_sveltekit_library.ts`](../lib/gro_plugin_sveltekit_library.ts) -
  see [the docs](./gro_plugin_sveltekit_library.md)
- [`@fuzdev/gro/gro_plugin_sveltekit_app.ts`](../lib/gro_plugin_sveltekit_app.ts) -
  see [the docs](./gro_plugin_sveltekit_app.md)
- [`@fuzdev/gro/gro_plugin_gen.ts`](../lib/gro_plugin_gen.ts) - watch the config's `watch.dir` (default `src/`)
  and efficiently run `gen` when genfiles, their imports, or their `inputs` change,
  see [the gen docs](gen.md)

Also see [`config.plugins` in the config docs](config.md#plugins)
and usage in [the default config](../lib/gro.config.default.ts).
The default config detects which plugins are included by inspecting the current project.

The implementation is at [`src/lib/plugin.ts`](../lib/plugin.ts) with more details.

```ts
export interface Plugin<TPluginContext extends PluginContext = PluginContext> {
	name: string;
	setup?: (ctx: TPluginContext) => void | Promise<void>;
	adapt?: (ctx: TPluginContext) => void | Promise<void>;
	teardown?: (ctx: TPluginContext) => void | Promise<void>;
}

export interface PluginContext<TArgs = object> extends TaskContext<TArgs> {
	dev: boolean;
	watch: boolean;
	host: PluginHost;
}

export interface PluginHost {
	readonly fs_paths: FsPaths;
	readonly env: Env;
	readonly spawn: Spawn;
	readonly import_module: ImportModule;
	readonly loader_path: string;
}
```

`PluginContext` extends the task context, so plugins get the same `task_args`, config, `graph`,
logger, `raw_rest_args`, and `invoke_task` as tasks; see [`TaskContext` in the task docs](task.md#type-taskcontext).
The CLI refuses a section of `gro dev` or `gro build` that starts with a flag
([args forwarding](task.md#task-args-forwarding)), so a plugin reads its args from a section
that names it, like `gro dev -- my_tool --port 4000`, with `to_forwarded_argv`.
A `PluginContext`'s `host` holds the handles `gro dev` or `gro build` opens for its plugins:
the fs boundary, the environment, spawn, and the project loader,
and the path of the Node loader of the Gro the task runs files with, for a plugin that runs one
as `gro run` does, like `gro_plugin_server`.
Gro's own plugins take what they reach from there at `setup`, `adapt`, or `teardown`
rather than by importing a host module, so they and the default config import none when they load,
nor a `node:` builtin, and loading the config, which every command that runs Gro's CLI does, reaches none through them.
That's a convention, which a test of Gro's import closures checks, not a rule a runtime enforces:
on Node a project's plugin or config can still import a host module itself.
The handles are the task's own, not cut per plugin.

## error handling

Plugin errors fail the build immediately, stopping the lifecycle:

- `setup()` error → `adapt` and `teardown` skipped
- `adapt()` error → `teardown` skipped
- `teardown()` error → build fails

This surfaces errors quickly, with no cleanup of what earlier plugins set up.
