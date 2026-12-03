# config

Gro supports SvelteKit apps and Node libraries with minimal abstraction
with the help of an optional config file that lives at the root `gro.config.ts`.
If a project does not define a config, Gro imports a default config from
[`src/lib/gro.config.default.ts`](/src/lib/gro.config.default.ts),
which looks at your project for the familiar patterns and tries to do the right thing,
without required deps.

> Where it's going: config stays a TypeScript module.
> On the [runtime](runtime.md) it runs confined like any other,
> and `gro eval` gives any tool a confined, deterministic one-shot eval of a module like this one.

> The [default config](/src/lib/gro.config.default.ts)
> detects two types of projects that can coexist in one repo:
> SvelteKit frontends
> and Node libraries with [`@sveltejs/package`](https://svelte.dev/docs/kit/packaging).
> It inspects `package.json` and the filesystem when `gro dev` or `gro build` creates the plugins,
> not on every task:
>
> - always [`gro_plugin_gen`](plugin.md)
> - `@sveltejs/kit` in dependencies or devDependencies (not peer deps) →
>   [`gro_plugin_sveltekit_app`](gro_plugin_sveltekit_app.md)
> - that plus `@sveltejs/package` and the `src/lib/` directory →
>   [`gro_plugin_sveltekit_library`](gro_plugin_sveltekit_library.md#detection)

See [`src/lib/gro_config.ts`](/src/lib/gro_config.ts) for the config types and implementation.

## examples

[The default config](/src/lib/gro.config.default.ts)
is used for projects that do not define `gro.config.ts`.
It's also passed as the first argument to `CreateGroConfig`.

A simple config that does nothing:

```ts
// gro.config.ts
import type {CreateGroConfig} from '@fuzdev/gro';

const config: CreateGroConfig = async (cfg) => {
	// mutate `cfg` or return a new object
	return cfg;
};

export default config;
```

The default export of a Gro config is `RawGroConfig | CreateGroConfig`:

```ts
export type CreateGroConfig = (base_config: GroConfig) => RawGroConfig | Promise<RawGroConfig>;

// The strict variant that's used internally and exposed to users in tasks and elsewhere.
export interface GroConfig extends RawGroConfig {
	plugins: PluginsCreateConfig;
	map_package_json: PackageJsonMapper | null;
	search_filters: Array<PathFilter>;
	load_build_cache_config_hash: () => Promise<string>;
	watch: WatchOptions;
}

// The relaxed variant that users can provide. Superset of `GroConfig`.
export interface RawGroConfig {
	plugins?: PluginsCreateConfig;
	map_package_json?: PackageJsonMapper | null;
	search_filters?: PathFilter | Array<PathFilter> | null;
	build_cache_config?:
		Record<string, unknown> | (() => Record<string, unknown> | Promise<Record<string, unknown>>);
	watch?: Partial<WatchOptions>;
}
```

To define a user config that overrides the default plugins:

```ts
import type {CreateGroConfig} from '@fuzdev/gro';
import {gro_plugin_sveltekit_app} from '@fuzdev/gro/gro_plugin_sveltekit_app.ts';

const config: CreateGroConfig = async (cfg) => {
	// `cfg`, which has type `GroConfig`, is the default config and
	// can be mutated or you can return your own.
	// A return value is required to avoid potential errors and reduce ambiguity.

	// example setting your own plugins):
	cfg.plugins = async () => [
		gro_plugin_sveltekit_app(),
		(await import('./src/custom_plugin.ts')).plugin(),
	];

	// example extending the default plugins:
	const get_base_plugins = cfg.plugins;
	cfg.plugins = async (ctx) => {
		// drop a base plugin by name and add your own:
		const base_plugins = await get_base_plugins(ctx);
		return base_plugins
			.filter((p) => p.name !== 'gro_plugin_sveltekit_app')
			.concat(create_some_custom_plugin());
		// `return get_base_plugins(ctx)` is the base behavior
	};

	return cfg; // return type is `RawGroConfig`, which is a relaxed superset of `GroConfig`
};

export default config;
```

You can also export a config object.
It isn't merged with the default config: an option it leaves out takes its empty value, as `create_empty_gro_config` returns them,
with no plugins, so a SvelteKit project's object config lists its plugins itself:

```ts
import {create_empty_gro_config} from '@fuzdev/gro/gro_config.ts';

const config = create_empty_gro_config();

// config.plugins = ...;
// config.map_package_json = ...;
// config.search_filters = ...;

export default config;
```

See also [Gro's own internal config](/gro.config.ts).

## `plugins`

The `plugins` property is a function that returns an array of `Plugin` instances.
Read more about plugins and the `Plugin` in
[plugin.md](plugin.md), [dev.md](dev.md#plugin), and [build.md](build.md#plugins).

```ts
export type PluginsCreateConfig<TPluginContext extends PluginContext = PluginContext> = (
	ctx: TPluginContext,
) => Array<Plugin<TPluginContext>> | Promise<Array<Plugin<TPluginContext>>>;
```

## `map_package_json`

The Gro config option `map_package_json` hooks into Gro's `package.json` automations.
The `gro sync` task, which is called during the dev and build tasks among others,
performs several steps to get a project's state ready,
including `svelte-kit sync` for a project with SvelteKit in its dependencies,
and `package.json` automations.

When the `map_package_json` config value is truthy,
`gro sync` writes to the root `package.json` on the filesystem with a mapped version.
To opt out, configure `map_package_json` to `null` or return `null` from it.
A `package.json` that isn't valid JSON or fails the schema is refused, naming the file,
before the hook runs, so even a hook that returns `null` doesn't let it through.

> `gro check` fails when the mapped `package.json` differs from the one on disk,
> naming `gro sync` to update it, and doesn't write it.

The main purpose of `map_package_json` is to automate
the `"exports"` property of your root `package.json`.
The motivation is to streamline package publishing by supplementing
[`@sveltejs/package`](https://svelte.dev/docs/kit/packaging).

By default `package_json.exports` uses subpath wildcard patterns to include everything from `src/lib/`
except for some ignored files like tests and markdown.
Every `internal/` directory is blocked at any depth by a null exports entry
(`"./internal/*": null`, `"./domain/internal/*": null`, Node's explicit-exclusion form;
an exports key allows one `*`, so there's one key per outermost internal directory,
whose `*` covers anything nested below),
so internal modules ship in dist for public modules to import
but can't be imported by consumers,
and internal files don't count toward which wildcard patterns are emitted.
`svelte-docinfo` honors the same signal, excluding `internal/` from analysis at any depth by default.
You can provide your own `map_package_json` hook to
mutate and return the `package_json`, return a new one,
or return `null` to opt out of transforming it completely.

### using `map_package_json`

```ts
// gro.config.ts
const config: GroConfig = {
	// ...other config

	// default behavior is the identity function:
	map_package_json: (p) => p,

	// disable mapping `package.json` with automated `exports`:
	map_package_json: null,

	// mutate anything and return the final config (can be async):
	map_package_json: (package_json) => {
		// example setting `exports`:
		package_json.exports = {
			'.': {
				default: './dist/index.js',
				types: './dist/index.d.ts',
			},
			'./example.js': {
				default: './dist/example.js',
				types: './dist/example.d.ts',
			},
			'./Example.svelte': {
				svelte: './dist/Example.svelte',
				types: './dist/Example.svelte.d.ts',
			},
		};
		// example filtering `exports`:
		package_json.exports = Object.fromEntries(
			Object.entries(package_json.exports).filter(/* ... */),
		);
		return package_json; // returning `null` is a no-op
	},
};

export type PackageJsonMapper = (
	package_json: PackageJson,
) => PackageJson | null | Promise<PackageJson | null>;
```

## `search_filters`

The Gro config option `search_filters` allows customizing
how Gro searches for tasks, genfiles, and files to format on the filesystem.
Directories and files are included if they pass all of these filters,
each given the path relative to the project root, like `src/lib/foo.ts`,
whichever directory a search starts in.
Outside the root, a path is relative to the directory searched
(or a glob's leading literal directory, for `gro format`),
so `gro task ~/.cache/other/src` still finds its tasks,
and any other path is given as its absolute id.

By default, it uses the `SEARCH_EXCLUDER_DEFAULT` to exclude
dot-prefixed directories and files, node_modules,
and SvelteKit's build and dist directories.

## `watch`

What the task context's `graph` watches:
`dir`, the directory holding the project modules (default `src/`),
and `filter`, a `PathFilter` excluding the paths it rejects (default `null`).
Files outside `dir` enter the graph only when a project module imports them.
A relative `dir` resolves against the project root when Gro loads the config,
so the config a task or genfile gets has it absolute.

`filter` is called with absolute paths,
unlike [`search_filters`](#search_filters), which test relative paths (see above).
It filters change events, not the directory walk:
a directory it rejects is still watched, and each path below it is filtered on its own.

## `build_cache_config`

The `build_cache_config` option defines custom build inputs
that invalidate the [build cache](build.md#build-caching) when they change.
Gro's build cache uses the git commit hash to detect when committed code or configs change,
plus the Gro and runtime versions and npm's record of the installed packages
(see [cache key](build.md#cache-key)),
and only works with a clean workspace (see [dirty workspace behavior](build.md#dirty-workspace-behavior)).
Use `build_cache_config` when your build also depends on external
factors like environment variables, remote data, or feature flags.

This value is hashed before being stored in the cache metadata,
and the raw value is never logged or written to disk.
The hash hides only high-entropy values (see [security considerations](#security-considerations)).

### when to use `build_cache_config`

The build cache automatically invalidates on any git commit (source code, `package.json`
and the lockfile, configs -- assuming you commit changes before building in the normal case),
on a Gro or Node upgrade, and when npm changes what's installed.
Use `build_cache_config` when your build also depends on:

- environment variables baked into the build (API endpoints, feature flags)
- external data files that affect the build (content databases, configuration data)
- runtime feature flags that change build behavior
- build-time constants from non-standard sources

### basic usage

```ts
// gro.config.ts
import type {RawGroConfig} from '@fuzdev/gro';
import {env} from '@fuzdev/gro/env.ts';
import {fs} from '@fuzdev/gro/fs.ts';

export default {
	build_cache_config: {
		// Environment variables that affect the build
		api_endpoint: env.get('PUBLIC_API_URL'),
		analytics_key: env.get('PUBLIC_ANALYTICS_KEY'),

		// External data that influences the build
		data_version: fs.project.read_text_sync('data/version.txt'),

		// Feature flags
		features: {
			enable_analytics: true,
			enable_beta_ui: false,
		},
	},
} satisfies RawGroConfig;
```

Any change to these values will trigger a fresh build, even if source code hasn't changed.
A static object's expressions evaluate when the config module loads, which is every command that runs Gro's CLI,
so on gro each variable it reads takes `--allow-env=NAME` after the command word
(`gro check --allow-env=PUBLIC_API_URL,PUBLIC_ANALYTICS_KEY`), and there it has no global `process` and can't import a `node:` module.
To read inputs only when they're needed, use a function (below):
it runs only during a build (`gro build` and the commands that invoke it), and `build` runs on the Node gro.

### async function usage

For complex scenarios, or to read inputs only during a build, you can provide an async function.
Gro calls it once per build, before the build's plugins run, and in no command that doesn't build
(`gro build` and the commands that invoke it: `check --build`, `publish`, `deploy`),
so a function that reads the environment or the filesystem outside the project
costs nothing and needs no grant on `gro check`, `gro test`, or any other command that doesn't build:

```ts
// gro.config.ts
import type {RawGroConfig} from '@fuzdev/gro';
import {net} from '@fuzdev/gro/net.ts';

export default {
	build_cache_config: async () => {
		const config_data = await net.fetch('https://api.fuz.dev/build-config').then((r) => r.json());

		return {
			remote_config_version: config_data.version,
			feature_flags: config_data.flags,
		};
	},
} satisfies RawGroConfig;
```

`gro` has no global `fetch`, and its `net` module isn't built yet, so a config that fetches runs only on the Node gro,
there through `net.fetch` from `@fuzdev/gro/net.ts`. Accepting a host in the policy file is designed.

### security considerations

The `build_cache_config` value is hashed before being written to `.gro/build.json`.
Only the hash is stored, never the raw values.
The hash is an unkeyed BLAKE3 of the object's deterministic JSON, so it hides only
high-entropy values like random API keys. When every value is short or guessable,
like flags, versions, and known URLs, anyone who can read `.gro/build.json`
can recover them by hashing candidates.

Be aware that these values may also appear in:

- Build outputs if your code embeds them
- Build logs if explicitly logged elsewhere
- The config file itself (ensure `gro.config.ts` is not publicly committed if it contains secrets)
- The Gro process, which keeps whatever it read, like `process.env`

### how it works

Config normalization (in `load_gro_config(fs_paths, import_module, dir?)`) neither calls nor hashes
the `build_cache_config`: it moves the value into `GroConfig.load_build_cache_config_hash`
and drops the raw value from the config, so plugins and tasks never see it.

Every build calls `load_build_cache_config_hash` once, before its plugins run,
whether or not it then checks the cache, so a function that throws fails the build.
The first call resolves the function, hashes the result, and keeps the promise,
so the cache check and the save after the build compare the same hash.
A dirty workspace or `--force_build` skips the check,
and otherwise the build checks the config hash with the rest of the cache key and the outputs,
as [validation process](build.md#validation-process) lists.

### common patterns

```ts
// feature flags from environment, with `env` from `@fuzdev/gro/env.ts`
build_cache_config: () => ({
  features: Object.fromEntries(
    Object.entries(env.get_all())
      .filter(([k]) => k.startsWith('FEATURE_'))
  ),
})

// external data version, with `fs` from `@fuzdev/gro/fs.ts`
build_cache_config: async () => ({
  data_version: await fs.project.read_text('data/version.txt'),
  // hash large files instead of including content
  schema_hash: hash_blake3(await fs.project.read('schema.sql')),
})
```

> ⚠️ keep resolution fast - async functions are called once on every build
