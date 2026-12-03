# build

> these docs are for production builds, for development see [dev.md](dev.md)

> Where it's going: on the [runtime](runtime.md), builds keep this command and its cache,
> with Vite as a confined subprocess until Gro bundles on its own host.

## usage

The `gro build` task produces outputs for production:

```bash
gro build
```

This runs the configured Gro plugins, `setup -> adapt -> teardown`, in production mode.

If your project has a SvelteKit frontend,
[the default plugin](../lib/gro_plugin_sveltekit_app.ts) calls `vite build`,
forwarding any [`-- vite [...]` args](https://vitejs.dev/config/):

```bash
gro build -- vite --config my-config.js
```

### sync, install, and gen

By default, `gro build` runs `gro sync` before building
(an install unless `--no-install`, `svelte-kit sync` for a SvelteKit project, and `package.json` exports),
then `gro gen`:

```bash
gro build                         # runs sync + install + gen + build
gro build --no-sync --no-install  # skip sync and the install that implies it
gro build --no-install            # skip package install
gro build --no-gen                # skip gen
```

Note: `--no-sync` is ignored if install runs (install requires sync to generate exports).

If the install changes the installed version of Gro or any of its dependencies,
the build stops with an error naming them, and re-running the command continues
with the new versions. The running process already loaded the old versions,
so carrying on would mix old and new modules.

## build caching

Gro caches builds to skip expensive rebuilds when nothing has changed.

### cache key

The cache key has these components:

- **git commit hash** - tracks committed code, `package.json`, the lockfile, and config files
- **`build_cache_config` hash** - optional, for tracking external inputs like environment variables
  or feature flags (see [cache configuration](#cache-configuration))
- **Gro version** - from the running Gro's `package.json`
- **runtime version** - the running runtime's name and version, `runtime_version` from `@fuzdev/gro/runtime_version.ts`
- **installed packages** - a hash of `node_modules/.package-lock.json`,
  the hidden lockfile npm rewrites when it changes what's installed

The cache invalidates when any component changes.

The installed-packages hash catches a re-resolved `npm install` that leaves
the committed lockfile alone. It misses:

- setups without `node_modules/.package-lock.json` in the project root, like other package
  managers or an npm workspace member (npm writes the file at the workspace root);
  without the file the component is `null` and installed-package drift goes undetected
- edits made directly inside `node_modules`, like copying a locally built package over an installed one
- a Gro rebuilt in place without a version change, like a linked development checkout

Use `--force_build` after any of these.

When the cache is valid:

```bash
gro build
# Build cache valid (from 2025-10-21T10:30:00.000Z)
# skipping build, cache is valid (use --force_build to rebuild)
```

Force a rebuild:

```bash
gro build --force_build
```

## workspace requirements

The build cache requires a clean git workspace to function correctly.
This section covers workspace behavior, best practices, and CI/CD integration.

### dirty workspace behavior

The build cache only works with a clean git workspace.
With uncommitted changes, the git commit hash doesn't reflect your actual code state,
so Gro disables caching to ensure builds always match your working directory.

With no commit to key on, in a directory that isn't a repo or one with no commits yet,
a build never reuses the cache for the same reason.

This conservative approach prevents a subtle issue:
uncommitted changes could be reverted after building,
leaving cached outputs from code that no longer exists in your workspace.

Behavior with uncommitted changes:

- cache checking is skipped - builds always run
- cache is not saved - no `.gro/build.json` written
- all build outputs are deleted before building - cache file,
  `build/`, `dist/`, and `dist_*/` removed to prevent stale state
- you'll see: `workspace has uncommitted changes - skipping build cache`

Outputs are deleted directly before running plugins.

### best practices

For reliable caching:

- **commit before building for production** - cache requires a clean workspace
- **use `build_cache_config` for external inputs** - environment variables,
  remote configs, or feature flags that affect the build but aren't in git
- **use `--force_build` after editing `node_modules` by hand** - the cache key
  sees npm's record of what's installed, not the files
- **use `gro check --workspace --lint` in CI** - enforces clean git state before building,
  and fails without git or outside a git repo, as a workspace check it can't run doesn't pass;
  `--lint` runs the lint step, which the local `gro check` leaves to CI
- **avoid concurrent builds** - multiple simultaneous `gro build` processes can conflict

During development, uncommitted changes automatically disable caching,
so builds always reflect your working directory.

### post-build verification

After plugins finish building, Gro verifies that a build that started with a clean workspace
left it clean. If tracked files were modified or untracked files were created, the build fails:

```
Error: Build process modified tracked files or created untracked files.

Git status after build:
git has unstaged changes

Builds should only write to output directories (build/, dist/, etc.).
This usually indicates a plugin or build step is incorrectly modifying source files.
```

This ensures build reproducibility and prevents plugins from corrupting source code.
`gro build --allow_dirty` turns the failure off, and the build's cache isn't saved.

A build that starts with uncommitted changes isn't verified,
because someone is likely still editing. `gro publish` and `gro deploy` start from a clean
workspace by default, so a build step that changes source files is caught before anything ships.

### CI/CD integration

> Don't commit `.gro/build.json` - keep it in `.gitignore`.

Caching `.gro/build.json` between CI runs is not beneficial - each commit has a unique cache key.

Basic CI workflow:

```bash
gro check --workspace --lint  # ensure clean workspace, and lint
gro build              # build (uses cache if valid)
```

## troubleshooting

Cache not working as expected?

- **workspace must be clean** - check `git status`
- **enable debug logging** - `PUBLIC_LOG_LEVEL=debug gro build`
- **corrupted cache** - delete `.gro/build.json` and rebuild
- **platform differences** - add platform/arch to `build_cache_config`
- **non-deterministic builds** - builds with timestamps/UUIDs/random data invalidate cache every run
  - diagnostic: if cache never hits, run `gro build` twice and compare outputs:
    ```bash
    gro build && cp -r build build_1
    gro build && diff -r build build_1
    ```
  - if files differ, your build is non-deterministic
  - common causes: `new Date()`, `Math.random()`, `process.pid` in build-time code
  - solution: use `import.meta.env.MODE` checks or build-time constants

> ⚠️ the cache is conservative - when in doubt, it rebuilds

For implementation details, see [cache implementation](#cache-implementation).

## advanced topics

For advanced use cases, you can customize cache behavior or extend it for plugins.

### cache configuration

If your build depends on external factors (environment variables, data files, feature flags),
use `build_cache_config` in `gro.config.ts` to invalidate the cache when they change:

```typescript
// gro.config.ts
import type {RawGroConfig} from '@fuzdev/gro';
import {env} from '@fuzdev/gro/env.ts';
import {fs} from '@fuzdev/gro/fs.ts';

export default {
	build_cache_config: {
		api_endpoint: env.get('PUBLIC_API_URL'),
		data_version: fs.project.read_text_sync('data/version.txt'),
		features: {analytics: true, beta_ui: false},
	},
} satisfies RawGroConfig;
```

A static object's expressions evaluate when the config loads, which is every command that runs Gro's CLI,
so on gro each variable it reads takes `--allow-env=NAME` after the command word;
a function form runs only during a build
(see [async function usage](config.md#async-function-usage)).
The config is hashed and never logged, and only the hash is stored.
The hash hides only high-entropy values, so see
[security considerations](config.md#security-considerations) before including secrets.
Any change triggers a rebuild.

See [config.md](config.md#build_cache_config) for more details on `build_cache_config`.

### extending the cache

To influence the cache, plugins should contribute configuration
in `gro.config.ts` before config normalization.
Since config normalization moves `build_cache_config` out of the config
and the build hashes it before any plugin runs, plugins cannot modify it.

Instead, include any plugin-specific cache factors in your `gro.config.ts`:

```ts
// gro.config.ts
import {env} from '@fuzdev/gro/env.ts';

export default {
	build_cache_config: {
		my_plugin_version: '1.0.0', // plugin version affects cache
		other_factor: env.get('MY_BUILD_FACTOR'),
	},
};
```

See [`internal/build_task_run.ts`](../lib/internal/build_task_run.ts) for integration with the build pipeline.

## cache implementation

> implementation details for advanced debugging

The build cache ([`src/lib/build_cache.ts`](../lib/build_cache.ts)) validates builds are current
by tracking git commits, optional user config, the Gro and runtime versions, and the installed packages.

### how caching works

```mermaid
flowchart TD
    Start([gro build]) --> Dirty{workspace clean?}
    Dirty -->|no| Clean[delete cache & outputs]
    Clean --> Build[run build]
    Dirty -->|yes| Force{--force_build?}
    Force -->|yes| Build
    Force -->|no| Valid{cache exists, key matches,<br/>files valid?}
    Valid -->|yes| Skip[use cached build]
    Valid -->|no| Build
    Build --> Started{started clean?}
    Started -->|no| Done[done, cache not saved]
    Started -->|yes| Changed{workspace changed?}
    Changed -->|yes| AllowDirty{--allow_dirty?}
    AllowDirty -->|no| ThrowError[throw error]
    AllowDirty -->|yes| SkipSave[warn, skip save]
    Changed -->|no| Commit{git commit changed?}
    Commit -->|yes| WarnSkip[warn, skip save]
    Commit -->|no| SaveCache[save cache]
    style Skip fill:#90EE90
    style Build fill:#FFB6C1
```

### cache storage

Cache metadata is stored at `.gro/build.json`.
This location is independent of build outputs, so the cache survives manual deletion of `build/`.
Running `gro clean` deletes the cache along with the `.gro/` directory.

To keep `.gro/` off disk, link it to a path on a tmpfs that doesn't exist yet,
like `ln -s /tmp/my-project-gro .gro`.
Gro creates the target when it first writes there and marks it with `.gro/.gro_marker`,
and `gro clean` then empties the target and keeps the link.
After a reboot clears the tmpfs, `gro clean` leaves the dangling link alone,
and Gro creates and marks the target again on its next write.
`gro clean` empties only a target that holds the marker and is outside any git work tree:
a target that already existed, even empty, or was recreated by something other than Gro,
is unlinked, its contents untouched, with a warning saying why.

The `.gro/build.json` file stores:

```json
{
	"version": "4", // schema version
	"git_commit": "abc123...", // commit at build time
	"build_cache_config_hash": "...", // BLAKE3 of user config
	"gro_version": "...", // version of the Gro that ran the build
	"runtime_version": "node/v24.0.0", // runtime_version
	"package_lock_hash": "...", // BLAKE3 of node_modules/.package-lock.json, null when missing
	"timestamp": "ISO-8601", // build completion time
	"outputs": [
		// all output files with hashes and stats
		{
			"path": "build/index.html",
			"hash": "...", // BLAKE3 of file contents
			"size": 1024, // file size in bytes
			"mtime": 1729512000000, // modification time (ms since epoch)
			"mode": 420 // permission bits without the file type, 0o644
		},
		{
			"path": "dist/index.js",
			"hash": "...",
			"size": 2048,
			"mtime": 1729512001000,
			"mode": 420 // stored but not validated
		}
	]
}
```

### validation process

The cache validates builds through several checks:

1. load `.gro/build.json` - missing/corrupt = rebuild
2. check version = "4" - mismatch = rebuild
3. compare git commit - different = rebuild
4. compare config hash - different = rebuild
5. compare Gro version, runtime version, and installed-packages hash - different = rebuild
6. verify files exist - missing = rebuild
7. check file sizes - mismatch = rebuild (fast path optimization)
8. hash files in parallel - mismatch = rebuild
9. all pass = use cache

The hashing is usually fast but adds overhead proportional to output size.

**Output discovery:**

The cache automatically discovers all build output directories:

- `build/` - SvelteKit app output
- `dist/` - SvelteKit library output
- `dist_*` - plugin outputs

Within these directories:

- **regular files** - hashed with BLAKE3 and validated on cache checks
- **symlinks** - skipped (not hashed or tracked)
- **directories** - recursively scanned for regular files

This ensures cache validation is comprehensive
while avoiding issues with symlink handling across platforms.

### security

The cache uses BLAKE3 hashing for:

- **output file integrity** - detects corruption and edits to outputs
- **config change detection** - `build_cache_config` is stored only as a hash and never logged raw;
  the hash is unkeyed, so it hides only high-entropy values
  (see [security considerations](config.md#security-considerations))
- **cache key stability** - deterministic hashes ensure consistent cache behavior

Hashes are BLAKE3: the config's through Gro's blake3 host module (`blake3.ts`),
the rest with `hash_blake3` from `@fuzdev/fuz_util`, the same digest for the same bytes.

## plugins

`Plugin`s are objects that customize the behavior of `gro build` and `gro dev`.
They try to defer to underlying tools as much as possible, and exist to glue everything together.
For example, the library plugin internally uses
[`svelte-package`](https://svelte.dev/docs/kit/packaging).
See [gro_plugin_sveltekit_library.md](gro_plugin_sveltekit_library.md) to learn more.

## deploying and publishing

Now that we can produce builds, how do we share them with the world?

The [`gro deploy`](deploy.md) task outputs builds to a branch,
like for static publishing to GitHub pages.

The [`gro publish`](publish.md) task publishes packages to npm.

Both of these tasks call `gro build` internally,
and you can always run it manually if you're curious.
