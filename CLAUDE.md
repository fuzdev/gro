# Gro architecture reference

> security-first JS runtime and toolchain on V8 - today a task runner and toolkit
> extending SvelteKit, conventions over configuration, filesystem as API

Gro (`@fuzdev/gro`) is a dev tool for building TypeScript projects with
SvelteKit, providing: convention-based task runner, Node loader for
TypeScript/Svelte/SvelteKit modules, code generation system, plugin
architecture, and integrations with Vite, Vitest, tsv, ESLint, and
Changesets. It's designed around conventions and the filesystem, not
configuration files.

## Scope

Gro is a **devDependency** - it runs at build time, not in production bundles.

Key responsibilities:

- Task runner and CLI (`gro dev`, `gro build`, `gro test`, etc.)
- Code generation system (`.gen.ts` files)
- Node loader for TypeScript/Svelte without compilation step
- Plugin system for dev/build workflows
- library metadata loading (`library_load.ts`) - analyzes TypeScript/Svelte
  source via `svelte-docinfo` to produce `LibraryJson` consumed by fuz_ui's API
  documentation system, cached in `.gro/` keyed by git commit and revalidated
  against the cache format version and the installed `svelte-docinfo` version;
  on a cache miss it refuses (throws) a repo that extends `$app/tsconfig`
  without having been synced (`sveltekit_tsconfig_is_unsynced` in
  `sveltekit_helpers.ts`), since its external types would analyze as `any`

## Core systems

### Task runner

[src/docs/task.md](src/docs/task.md) owns the behavior: resolution, listing,
`Args`, `TaskContext`, `invoke_task` and its types, args forwarding, `gro run`,
errors and exit codes. Where it lives:

- The CLI's body - `gro_main` (`gro_main.ts`), a package module a root of the CLI calls
  (`invoke.ts`, the Node root) with what it opened (`GroMainDeps`: the args, the grant flags the root's runtime split off and enforces (`null` from the Node root, which enforces none), the run's `GroHandles`,
  the `GroPlatform`, the `CommandPlan`, the root's `PUBLIC_LOG_LEVEL`): it configures fuz_util's
  `Logger` and `st` once, colored when both streams' `colors` are, then parses the args, loads the config through its own
  host cut by `GRO_CLI_GRANTS` (declared in the summaries genfile, emitted beside the builtins'
  grants, held by every command's closure), and calls `invoke_cli` with the run's `InvokeTaskDeps`; the root reports what it throws with
  `log_cli_error` and exits with `to_exit_code`. `invoke.ts` is the Node root: the
  `process` listeners and the exit's flush.
  `binary_main` (`binary_main.ts`, embedded) is the body of gro's CLI root, made for the
  entry gro generates for a command to call with its `BinaryMainDeps`: the granted host
  modules, an `import_url` that imports a project module from the entry's origin, and the
  `plan`, one JSON value gro writes (`BinaryMainPlan`): `HOME` and `PUBLIC_LOG_LEVEL` as gro
  read them, gro's version, the binary's name, the command line and its command on the project's Node gro
  as a refusal names them, the grant flags gro split off and enforces (`grant_flags`), which a usage error's hint puts back, Vitest's module cache in the run's box, whether gro diffed the policy file before the entry ran (`diffs_policy`), and the project task the policy file lists when the command runs one (`listed_task`); it builds the `FsPaths`, the project loader, the `CommandPlan`, and a platform
  whose module graph and Svelte config refuse naming the Node run, and sets the exit code from
  what `gro_main` throws, or to 1 when the code caught such a refusal or a listed task's invoke its entry doesn't list
- Grant flags - a run right after the command word (`gro check --allow-read=. --watch`),
  split off by `to_grant_flags` (`task_args.ts`) in `gro_main`, which warns once that they
  confine nothing on Node; on gro the pre-pass splits them off and the plan hands them over,
  named in hints only ([docs](src/docs/task.md#run-a-task))
- Resolution - `resolve_task` in `invoke_task.ts`; the CLI's forms in
  `invoke_cli`. A name means only a builtin, a path only a file; an input with
  `/` or a task suffix is a path (`invoke_task` takes either by the same rule)
- Hints for a path without `gro task` or without a task suffix -
  `to_task_path_hint` (`internal/task_hints.ts`)
- Listing - `gro` prints the builtins from the generated
  `GRO_BUILTIN_TASK_SUMMARIES` (importing no task module), which the binary
  answers natively from the same summaries in `src/builtin_grants.json`, as it
  does `gro -v`; `gro task` imports the project's tasks under `src/` to read
  their summaries
- Args forwarding - `to_forwarded_argv` (verbatim, never parsed and
  reserialized) and `has_forwarded_flag` (a forwarded flag replaces a task's
  own) in `forwarded_args.ts`; `invoke_cli` passes the task it invokes its first section
  after `--` (`to_implicit_rest_args`) as its `TaskContext`'s `implicit_rest_args`, which
  a task it invokes gets only when its `invoke_task` passes one, and it refuses a section
  starting with a flag that the builtin it invokes wouldn't read (`to_unread_flag_sections`)
  rather than drop it; CLI-forwarded args override args passed to
  `invoke_task` (`gro test --a 1 -- gro test --a 2` → `{a: 2}`). The functions
  take the CLI args after the CLI's own path (`args`, from `args.ts`), and a root or
  the `raw_rest_args` of `invoke_task`'s deps passes them, every task's `TaskContext`
  holding a frozen copy as its `raw_rest_args`; each builtin refuses its tool's exact help and
  version flags where it reads the tool's section (`internal/forwarded_info_flags.ts`), and
  `invoke_task` a forwarded `gro` section's `--help`
- Exit code - `to_exit_code` in `gro_main.ts` reads a `TaskError`'s `exit_code`
  (how `gro run` passes on its script's code) from the CLI-invoked task's
  failure
- Errors - `task_error.ts`, grant-free: `TaskError` suppresses the stack,
  `ReportedError` marks a failure already reported; `is_task_error` /
  `is_reported_error` match subclasses and other copies of Gro, where
  `instanceof` misses
- Typed `invoke_task` - `InvokeTask` checks literals against `TaskRegistry`
  (`task_registry.ts`); builtins from the generated `GroBuiltinTasks`
  (`gro_builtin_tasks.gen.ts`), project tasks from a genfile exporting
  `gen_task_registry(create_fs_paths(fs, options))` (augments `ProjectTasks`)
  ([docs](src/docs/task.md#types-for-invoke_task))
- The run's deps - `invoke_task(deps, task_name, args, options)`, `run_task(deps, ...)`, and
  `invoke_cli(deps, task_args, config)` take the run's `InvokeTaskDeps` (`invoke_task.ts`) first:
  its `GroHandles` (`fs_paths`, `import_module`, `env`, `spawn`, `stdout`, `stderr`), opened by
  the composition root, with `raw_rest_args`, `platform`, and `plan`, passed unchanged to the tasks a
  task invokes and never onto a `TaskContext`, so a project task that reaches fs imports the
  host module itself; `InvokeTaskOptions` and `RunTaskOptions` hold only what differs per
  invocation (`config`, `graph`, `timings`, the logger, `implicit_rest_args`)
- Builtin host - a builtin declares its `task.grants` (`BuiltinTaskGrants` in
  `builtin_host.ts`: fs, env, programs, `stdout`, `stderr`, `project_modules`, and the
  builtins it `invokes`, a program grant's `write` naming the tool directories the
  tool's box on gro holds it to); the summaries genfile emits them as
  `GRO_BUILTIN_TASK_GRANTS` and, with the CLI's row and the summaries, as
  `src/builtin_grants.json`, which `gro_runtime::verb` reads into a command's closure; `run_task`
  cuts the run's handles by them (`create_builtin_host(handles, grants)`) into a
  `BuiltinTaskContext`'s `host`, a guardrail on the Node gro
  and gro alike, never a boundary; `check` verifies the install and `package.json`
  without writing them in `npm_install_check.ts`
  ([docs](src/docs/task.md#a-builtins-host-and-grants))
- Builtin loading - by name: `invoke_task` imports the generated `GRO_BUILTIN_TASK_IMPORTS`
  (`gro_builtin_task_imports.ts`, from the summaries genfile), a literal import per builtin,
  never a path built from `import.meta.url`; a builtin that declares no grants keeps its body in
  `internal/<name>_task_run.ts`, imported only when it runs, so reading its `Args` and summary
  evaluates no Node-only code
- The platform - what differs between the Node gro and gro, a `GroPlatform`
  (`invoke_task.ts`) the root passes as the `platform` of `invoke_task`'s deps, carried to every task it runs;
  what gro decides natively for one command is the deps' `plan`, a `CommandPlan`
  (`vitest_module_cache` and `diffs_policy`, which `run_task` puts on a builtin's context for
  `test` and `check`, and `listed_task`), the Node gro's the constant `NODE_COMMAND_PLAN`
  (`internal/node_platform.ts`)
- The running Gro - the root finds it and passes it in the platform's `gro`, a `GroPackage`
  (`package_json.ts`: its version and package directory, `null` off disk), every task's
  context's `gro`; beside the Node-only bootstrap and loader
  (`internal/node_gro_module_path.ts`, `loader.ts`, and its worker's `internal/loader_worker.ts`
  and `internal/loader_worker_client.ts`), only
  `internal/node_platform.ts` reads its own module's URL, to find the running Gro, and nothing
  imports Gro's `package.json`
- Project loader - every project file Gro loads (tasks, genfiles, `gro.config.ts`) goes
  through an `ImportModule` (`modules.ts`) taken as a parameter: `invoke_task` takes the
  root's as the `import_module` of its deps, and the
  Node roots pass `import_module_node` (`internal/node_import_module.ts`); `gro gen`
  loads genfiles through it, from its `host` (the `project_modules` grant), and a
  genfile's context has no `invoke_task`
- Wrapping a builtin is composition: a project task calls it by name and the
  `package.json` script points at the wrapper's path; nothing shadows a builtin

### Node loader

[Implementation: src/lib/loader.ts, src/lib/register.ts](src/lib/loader.ts)

Custom Node module loader enabling direct execution of TypeScript and Svelte
files without compilation step. Registered by the Node gro's `gro run foo.ts` or
`node --import @fuzdev/gro/register.js foo.ts`, both through `registerHooks`, so its
hooks are sync and run in the thread that loads. They see `require()` too and hand it
to Node untouched (they tell it by its `require` condition).

Capabilities:

- TypeScript files (`.ts`) via Node's type stripping
- Svelte components (`.svelte`) with SSR compilation using `compile()`
- Svelte runes in JS and TypeScript modules (`.svelte.ts`, and `.svelte.` as an infix
  like `.svelte.test.ts`, vite-plugin-svelte's rule) using `compileModule()`
  (types stripped by tsv first)
- JSON imports (any extension with `type: 'json'` import attribute)
- Raw text imports (`.css`, `.svg`, or `?raw` suffix)

Svelte config: read from the options passed to the `sveltekit()` plugin in
`vite.config.ts` (SvelteKit 3 has no `svelte.config.js`), only for a module the
`load` hook needs it for, which most invocations never load. The `resolve` hook needs no
config: package.json subpath imports (`#lib/*`, `#routes/*`) resolve through
Node, and SvelteKit's deprecated `alias` option isn't supported (Gro warns when
it's set).

The loader's worker (`internal/loader_worker.ts`, started by
`internal/loader_worker_client.ts`): everything `load` does with the config runs on a
worker thread, started on the first module that needs it, while the hook blocks on
`Atomics.wait` for its answer, as Vite and Svelte's preprocessors are async. It compiles
`.svelte` components (Svelte's `preprocess` with the config's preprocessors, then
`compile`) and runes modules (`compileModule`, after the main thread's type strip), and
renders the `$app/paths`, `$app/env`, and `$app/env/*` shims, importing `src/env.ts` for
the declared names. Only data crosses: sources one way, a module's source or what its
load threw, as data with its own properties (a compile error's `code` and `frame`), the
other. Node runs a process's `--import` preloads in its file workers too, so under
`--import` the worker loads through the same hooks (hooks a program registers itself with
`registerHooks` cover only its own thread, so the worker runs without them), and a preload of the process's own runs there again, its side
effects included; one there that needs the config is answered from the
loaded config, or refused, naming the module, while the config loads (a Vite config
importing a `.svelte` file or an `$app` shim) or when it needs async work (a component
the env declarations import). The worker is `unref`'d, answers a load its own
`process.exit` or an error nothing caught interrupts, and a dead worker fails later
loads at once; one killed outright, out of memory, fails the load after
`LOADER_WORKER_TIMEOUT_MS`. The loader imports neither `svelte/compiler` nor Vite in the thread it runs in.

Strict specifiers: a relative or absolute import resolves to exactly the file it
names (`resolve_specifier.ts`), matching the extension rules of the runtime's
[resolver](src/docs/resolver.md). Extensions are mandatory, nothing is probed,
and `.js` never maps to `.ts`; a specifier naming no file is refused with the
specifier, the importer, and the fix, carrying Node's `code`
(`ERR_UNSUPPORTED_DIR_IMPORT` for a directory, else `ERR_MODULE_NOT_FOUND`) and
the path's `url`, so `import.meta.resolve` returns the URL as in Node while the
import still fails. A path specifier is `./`, `../`, `/`, `.`, or `..`
(`is_path_specifier`), shared by the loader and the Filer,
so `'.hidden.ts'` is bare, as in Node. The Filer's import graph records the exact
path a specifier names (`to_specifier_path_id`), existing or not, so a file
created later links to its importers; imports from inside `node_modules` keep
Node's own resolution.

SvelteKit module shims: Best-effort shims for tasks and tests, not identical
to actual SvelteKit modules:

- `$app/env/public` / `$app/env/private` → the vars declared in `src/env.ts`
  (`defineEnvVars`), resolved from `.env` files plus `process.env` and
  validated against their schemas when the module runs (not inlined)
- `$app/env` → `{dev: true, browser: false, building: false, version}` with
  `version` from the config's `version.name`
- `$app/paths` → `resolve`/`asset` prefixed with the config's `paths.base`/`paths.assets`
- `$app/forms`, `$app/navigation`, `$app/state` → no-op stubs

The loader resolves these to its own sibling modules, so they work with a
global Gro in a project that doesn't install it.

### Code generation

[src/docs/gen.md](src/docs/gen.md) owns the behavior: naming, return values,
`GenContext`, `inputs`, when gen runs, and `gro gen --check`. Where it lives:

- Task and runner - `gen.task.ts` (`run_gen_task`, over its `host`), `run_gen.ts`,
  `gen.ts`
- `inputs` - `gen_helpers.ts`, patterns matched by tsv's `IgnoreStack`; input
  paths in `input_path.ts`
- Dev regeneration - `gro_plugin_gen`, a throttled queue over the task
  context's `graph`
- After editing a genfile, a task's `summary`, or anything a genfile reads, run
  `gro gen`; `gro check` fails on drift (`gro gen --check`). `gro build` and
  `gro sync` run gen too (`--no-gen` skips).

### Plugin system

[src/docs/plugin.md](src/docs/plugin.md) owns the lifecycle
(`setup` → `adapt` → `teardown`), the `Plugin` and `PluginContext` interfaces,
and error handling; `plugin.ts` implements them. A plugin takes its handles from the
context's `host` (`PluginHost`, opened by `gro dev` and `gro build`, with the path of Gro's
Node loader as `loader_path`), so the default config and the builtin plugins import no host
module and no `node:` builtin when the config loads. Builtin plugins:

- `gro_plugin_gen` - reruns genfiles when they, their imports, or their inputs
  change
- `gro_plugin_sveltekit_app` - `vite dev` / `vite build`
  ([docs](src/docs/gro_plugin_sveltekit_app.md))
- `gro_plugin_sveltekit_library` - `svelte-package`, then `.ts`→`.js`
  specifier rewrites in the emitted `.js`/`.d.ts`/`.svelte`
  ([docs](src/docs/gro_plugin_sveltekit_library.md))
- `gro_plugin_server` - a server entry beside the Vite dev server, run with
  Gro's loader and restarted through `spawn_restartable` when the entry or its
  imports change in the module graph (`internal/server_restarts.ts`)
  ([docs](src/docs/gro_plugin_server.md))

### Configuration

[src/docs/config.md](src/docs/config.md) owns `gro.config.ts`, `GroConfig`
and `CreateGroConfig`, the default config's project detection, and each option
(`map_package_json` and the `internal/` null-exports rule, `search_filters`,
`watch`, `build_cache_config`). Where it lives:

- Types and loading - `gro_config.ts` (`cook_gro_config` moves
  `build_cache_config` into `load_build_cache_config_hash`, which a build
  calls once, and drops the raw value; `load_gro_config` loads and cooks)
- Default config - `gro.config.default.ts`; detection is deferred until `dev`
  or `build` creates plugins (`has_sveltekit_app` / `has_sveltekit_library` in
  `sveltekit_helpers.ts`)
- Exports automation - `package_json_sync` in `package_json.ts`, run by
  `gro sync`

## File conventions

- Task files: `*.task.ts`, run by path (`gro task` lists those under `src/`)
- Gen files: `*.gen.*` anywhere in `src/` (pattern: `.gen.` substring of the file name)
- Test files: `*.test.ts` anywhere (run by Vitest)
- Config: `gro.config.ts` at project root
- Vite config: `vite.config.*` at project root - the Svelte config is read through it

Exclusions (configurable via `search_filters`, which test paths relative to
the project root, or outside it to the searched directory, so a project or a
searched directory under `~/.cache/` still searches):

- Dot-prefixed directories (`.git`, `.svelte-kit`, `.gro`)
- `node_modules/`
- Build directories: `build/`, `dist/`

## Builtin tasks

[Complete list: src/docs/tasks.md](src/docs/tasks.md), generated from the task
files' summaries. Docs per task: [dev](src/docs/dev.md),
[test](src/docs/test.md), [gen](src/docs/gen.md), [build](src/docs/build.md)
(sync, gen, the build cache and its key, post-build verification),
[publish](src/docs/publish.md), [deploy](src/docs/deploy.md); `run` in
[task.md](src/docs/task.md#gro-run). The build cache is `build_cache.ts` and
`build_cache_dependencies.ts`, stored in `.gro/build.json`.

`gro build` with a dirty workspace skips the cache and deletes outputs first;
`--force_build` ignores the cache; a build that started clean fails if it left
the workspace dirty (with `--allow_dirty` it passes, uncached).

## Architecture patterns and design

Filesystem as API - tasks, genfiles, and tests discovered by naming convention
(`.task.ts`, `.gen.*`, `.test.ts`). No registration needed - creating a file
makes it available.

Lazy loading - only invoked tasks and their dependencies get imported. Running
`gro` lists the builtins from generated summaries without importing any task;
`gro task` imports the project's tasks to read their summaries.

Conventions over configuration - file naming patterns define behavior. Minimal
config files (optional `gro.config.ts`). Default config auto-detects project
type by inspecting filesystem.

No shadowing - a name always means a builtin and a path always means a file,
so a local `src/lib/foo.task.ts` runs as `gro task src/lib/foo.task.ts` and
never replaces `gro foo`. Gro's modules in `src/lib` are exported for reuse,
except those under `internal/`.

Plugin lifecycle - setup initializes, adapt handles production finalization
(SvelteKit adapters), teardown cleans up. Watch mode skips teardown to keep
processes alive.

Module graph - the task/plugin context's `graph` (`ModuleGraph`: project
modules, transitive dependents, content-based change events; the gen plugin uses
it to trigger regeneration). The interface lives in `module_graph.ts`, types
only; the Node implementation in `module_graph_node.ts` imports the Filer and
chokidar on first use, so tasks that never use it never load them. The Filer
family (`internal/filer.ts`, `internal/disknode.ts`, `internal/watch_dir.ts`,
`internal/parse_imports.ts`) is internal, not exported. A chokidar error (like
`EACCES` reading a directory) is a warning through the graph's `log` (`console`
with none), not fatal; a file that doesn't parse warns with its location and
keeps the edges it last parsed with; the Filer stats before reading, so a
directory or special file (a FIFO) is a contentless node, and the graph forwards
a change whose read finds no file as one `delete` (`#remove` notifies only a
node that had contents). A package's file is a contentless node, never read, so
its imports aren't edges, while its importer's edge is kept. That's a file a bare
specifier reaches, even when linked, and one whose path from the watched
directory passes through a `node_modules` directory, judged both from the
directory as named and from its real path, like one a `#` mapping such as
`"#dep": "dep"` resolves to. Any other file a path or `#` subpath import
reaches is read.

Timings - performance tracking API.
`const timing = timings.start('name'); await work(); timing();` logs duration.

Minimal abstraction - thin layer over tools (Vite, Vitest), forwarding
args and exposing internals. TypeScript everywhere (tasks, config, genfiles).

## Rust workspace (experimental)

Beside the npm package, `crates/` holds a Cargo workspace for Gro's own JS
runtime, a Rust binary embedding V8. The crates are unpublished and outside the
npm package's `files`. The built file is `fgro`, so a development build never
collides with a `gro` on `PATH`; it prints `gro` (`gro_runtime::BINARY_NAME`),
the name the release workflow gives its asset. `gro_runtime`, `gro_cli`, `gro_sys`,
and `gro_bench` are Linux-only.

**Before editing anything under `crates/`, read
[crates/CLAUDE.md](crates/CLAUDE.md)**: the invariants that live in the code,
each naming its authority file, and the tests, reproducible-build, and
benchmark rules. This section holds what a session not editing `crates/`
needs.

[src/docs/runtime.md](src/docs/runtime.md) is the hub; its index lists the
runtime docs. A new runtime doc joins the index, and a new term joins
[src/docs/glossary.md](src/docs/glossary.md). What `gro run` and `gro eval`
do, their errors and exit codes, the resolver's rules, the type strip, and the
box live there and in each crate's module docs.

Crates (detail in [crates/CLAUDE.md](crates/CLAUDE.md#crates)):

- `gro_runtime` - the JS host over patched `deno_core` and `deno_web`; start at its `lib.rs`
- `gro_cli` - the binary: its own words `run`, `eval`, `policy` (and `policy accept` and `policy revoke`,
  this machine's acceptance of the directories outside a project its boxed runs read), `--version`, `--help` and `help`,
  and the internal `make-snapshot`, `make-embed`, and `make-script-cache`, and a command of Gro's, like `gro check`,
  run in the run's kernel box with every tool it starts
  ([box](src/docs/box.md#what-a-commands-box-admits)); which first argument is which, and where
  grant flags are refused, is `crates/gro_cli/src/main.rs`'s module doc; a bare `gro` lists the
  commands and `gro -v` prints Gro's version, both answered natively, running no JS, and
  `GRO_FALLBACK` governs a fallback
- `gro_sys` - the raw system calls the safe std API lacks, behind a safe API
- `gro_v8` - the V8 calls rusty_v8 exposes only as `unsafe`, behind a safe API
- `gro_bench` - the measurement harness
- `xtask` - dev automation (`cargo xtask`)

**Vendored crates.** `vendor/` holds patched copies of published crates
(`deno_core` and `deno_web`), wired through `[patch.crates-io]` and outside the
workspace and its checks. [vendor/README.md](vendor/README.md) is the index
of every patch and the upgrade procedure; edit vendored code only as a
marked `// gro patch:` ([vendor/CLAUDE.md](vendor/CLAUDE.md)). `check-rust`
proves each tree is its published crate plus its patch, and
`cargo xtask vendor-patch <name>` regenerates a patch.

**Tests and reproducible builds.** Some of the crates' tests run only from
`cargo xtask build --verify`, and the release build is held byte for byte by
`cargo xtask check-reproducible`; [crates/CLAUDE.md](crates/CLAUDE.md) has
both rules.

**V8 archive, fetch first.** Every cargo build links the prebuilt V8 static
library at the path `.cargo/config.toml` sets as `RUSTY_V8_ARCHIVE`, so the
`v8` build script never downloads one. The script checks that file against
the SHA-256 `.cargo/config.toml` pins as `RUSTY_V8_ARCHIVE_SHA256` before it
copies it, failing the build on a mismatch, and reruns only when either value
changes. On a fresh checkout run `cargo xtask fetch-v8` (or any xtask that
builds) before plain cargo, which fails on the missing file; it fetches the
archive and verifies the same pin (`crates/xtask/src/v8_archive.rs`).
`.cargo/config.toml` also links with `-z pack-relative-relocs` and
`--icf=safe`; `RUSTFLAGS` or `CARGO_ENCODED_RUSTFLAGS` in the environment
replaces its flags and drops both.

**Commands.** The toolchain is pinned in `rust-toolchain.toml`. Each
command's steps are its module's doc under `crates/xtask/src/` (`main.rs`
lists them).

- `cargo xtask check` - the one local gate: `check-rust`, `check-js` (the
  JS/TS under `crates/`, which `gro check` doesn't reach), then `gro check`
  on the checkout's own Node gro, `./dist/gro.js`, which `check` and
  `check-js` refuse when it's missing, unexecutable, stale, or would defer to a
  `node_modules/.bin/gro` (`crates/xtask/src/check.rs`'s module doc;
  `npm run bootstrap` builds it); CI runs the first two as jobs of their own
- `cargo xtask build [--release | --profiling] [--verify]` - the snapshot
  `fgro`, at `<target>/gro_snapshot/<profile>/fgro`, with Gro's own code
  embedded and `package.json`'s version stamped, reading the files of Gro's
  peers whose code cache it embeds from `node_modules`, so a fresh checkout
  runs `npm ci` first; `--profiling` builds the
  `profiling` profile, release with symbols and line tables, for profiling
  by hand, which `--verify` doesn't take; a plain `cargo build` makes an
  `fgro` with no snapshot that runs only from its build tree, can't
  `eval` or run a command of Gro's in its box, and names Cargo's `0.0.0`
- `cargo xtask check-reproducible` - two release builds and a clone, so
  `check` leaves it to CI

**The perf rule.** A change to anything the release `fgro` is built from
(`gro_runtime`, `gro_cli`, `gro_sys`, `gro_v8`, `vendor/`, the root
`Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `rust-toolchain.toml`,
`src/peer_cache.json`, and the peers it names as `package-lock.json` locks
them) runs
`cargo xtask bench crates/gro_bench/suites/baseline/suite.json --counters --base <merge-base>`
and the same for `crates/gro_bench/suites/eval/suite.json` and
`crates/gro_bench/suites/verb/suite.json` before commit; a test-only or
doc-only change is outside it. The verb's suite is the only one of them
that runs a command of Gro's, so only it reaches the pre-pass, the
closure, the box's start, and the embed's load; its `workspace`,
`genfiles`, and `genfiles_gen` rows start a program (`git`, for
`--workspace`), pricing a program's box and its launch, and the two
`genfiles` rows alone walk an unpinned package's JS (svelte's server entry)
and load genfiles. The A/B runs alone, with
nothing else loading the machine. It builds the release `fgro` at that revision in a
clone outside the checkout, on that revision's own locked packages (the
checkout's install when the base locks the packages it reads alike, else an
install of the base's lockfile from npm's cache, offline), runs each `fgro`
row beside the base copy interleaved, each on its own packages (so an A/B
across a lock bump counts the bumped peers' own code against the head), prints user and kernel instruction, cycle, and wall medians
against the base's, and records nothing. A user instruction move past 2%
needs a written reason in review, and so does a large kernel move, which the
table prints beside it unflagged (`n/a` where perf can't count the kernel for
this user). The suites read checkouts beside gro's, as their recorded runs do:
`../corpora` (the baseline's module graph and the verb's project),
`../zap` (eval's driver and recipes), and `../fuz_forge` (eval's `forge2`
config); the verb's also copies Gro's peers from the checkout's own
`node_modules`, and its base rows from the base's install.

## Implementation reference

Core systems (src/lib/):

- CLI and task invocation: `gro.ts`, `invoke.ts`, `gro_main.ts`, `binary_main.ts`, `task_args.ts`, `forwarded_args.ts`, `task.ts`,
  `task_registry.ts`, `invoke_task.ts`, `run_task.ts`
- Gen input paths: `input_path.ts`
- Code generation: `gen.ts`, `gen.task.ts`, `run_gen.ts`, `gen_helpers.ts`
- Plugins: `plugin.ts`, `gro_plugin_*.ts` (gen, sveltekit_app,
  sveltekit_library, server)
- Config: `gro_config.ts`, `gro.config.default.ts`
- Loader: `loader.ts`, `register.ts`, `internal/loader_worker.ts`,
  `internal/loader_worker_client.ts`

Key utilities:

- Filesystem: `module_graph.ts`, `module_graph_node.ts`, `internal/filer.ts`, `paths.ts`
- Host modules: `fs.ts`, the fs host module's Node implementation
  ([docs](src/docs/host_modules.md)); `fs_error.ts`, its `FsError` and `is_fs_error`,
  grant-free; `fs_search.ts`, the recursive search over a handle;
  `fs_paths.ts`, `FsPaths`, the boundary where a path from outside (a CLI arg, config, a
  well-known path) becomes a handle, its symlinks followed, built at a composition root with
  `create_fs_paths(fs, {cwd: cwd(), home: env.get('HOME')})` and passed down, its machinery
  in `internal/fs_boundary.ts` with `is_protected_dir` guarding every removal; library code
  takes an `FsPaths` or a narrow handle as a parameter, and only roots (`invoke.ts`, the bodies of the builtins that declare no
  `grants`, project tasks, genfiles, the rendered `$app/env/*` shims) import
  `fs`, as they import the process
  modules, one per kind of authority: `env.ts`, `args.ts`, `exit.ts` (`exit`, `set_exit_code`),
  `stdin.ts`, `stdout.ts` (with `ProcessOutput`, the type `stderr.ts` shares), `stderr.ts`,
  `cwd.ts`, `pid.ts`, `runtime_version.ts`, the two streams' implementation in
  `internal/process_output.ts`; their errors grant-free in `env_error.ts` (`EnvError`,
  `is_env_error`) and `stdio_error.ts` (`StdioError`, `is_stdio_error`); library code takes a
  `cwd` string, a plain record, the CLI args, or a stream;
  Gro's library and task code uses no `node:child_process` but `spawn.ts`, and
  no `node:fs` but the Node-only machinery
  [host_modules.md](src/docs/host_modules.md#where-to-import-them) lists;
  `src/test/host_module_declarations.test.ts`
  fails if a host module's emitted declarations name a type outside the ES libs
  and its short list of web types (`WEB_TYPES`), such as a Node or DOM-only type
- Errors: `error_detail.ts`, `format_error_detail` (a message and its chain of causes) and
  `format_error_causes` (the chain alone, after a stack), grant-free, how Gro and its users print
  a host module's error, whose `message` is only `kind: target`; `escape_controls.ts`, the escaper
  it and `print_path` share for control, separator, and format characters, the set gro's
  printer escapes
- Spawn: `spawn.ts`, the spawn host module, `program`/`find`/`program_in`/`find_in`/`narrow`
  making pinned `SpawnProgram` handles with an explicit environment; `spawn_error.ts`, its
  `SpawnError` and `is_spawn_error`, grant-free ([docs](src/docs/host_modules.md#spawn))
- CLIs: `cli.ts` - `find_local_cli(spawn, name)` finds a tool the project declares only in its
  `node_modules/.bin`, and `find_cli(spawn, name)` one it needn't declare (`vite`, `changeset`, Gro
  itself) there and then on `PATH`, resolved through a `Spawn`, so only roots import the spawn host
  module, as for `fs`; helpers that find a CLI (`sveltekit_sync`) take a `CliFinder`, local-only,
  `to_cli_finder(spawn, options)` at a root or a builtin's `host.programs`, and the install helpers an `InstallPrograms`
  (`to_install_programs(spawn)` at a root)
- Hashing: `blake3.ts`, the blake3 host module, BLAKE3 over bytes, `hash` and hashers from
  `create_hasher`, `create_keyed_hasher`, `create_derive_key_hasher`, over `@fuzdev/blake3-wasm`
  on Node and the native crate on gro, grant-free ([docs](src/docs/host_modules.md#blake3))
- tsv: `tsv.ts`, the tsv host module, `format_typescript`, `format_svelte`, `format_css`,
  `parse_imports_typescript`, `parse_imports_svelte`, and `create_ignore_stack`, over `@fuzdev/tsv`
  on Node and tsv's crates on gro, grant-free; Gro's modules import it, never `@fuzdev/tsv`,
  but the Node loader's type strip ([docs](src/docs/host_modules.md#tsv))
- Network: `net.ts`, the net host module, `net.fetch` and `narrow` bound to hosts, following redirects itself so each `Location` is checked; `net_error.ts`, its `NetError` and `is_net_error`, grant-free ([docs](src/docs/host_modules.md#net))
- Watch: `watch.ts`, the watch host module, `watch.dir(handle, {recursive, signal, max_pending})` resolving, once the watch is in place, to a `Watcher`, an async iterable of `add`/`update`/`delete`/`rescan` events with paths relative to the handle, symlinks never followed, buffered to `max_pending`, over chokidar imported on first call and apart from the Filer's `internal/watch_dir.ts`; its errors are `FsError` ([docs](src/docs/host_modules.md#watch))
- Package modules: the library modules that can load as a package on gro (`fs_paths.ts`, `git.ts`,
  `task.ts`, `paths.ts`, `modules.ts`, and the rest of `PACKAGE_MODULES`), where `src/lib`'s
  relative imports of its host modules would load the Node files: their static closure holds no
  `node:` builtin and no host module's Node file, beside the grant-free error modules,
  as `src/test/package_module_closure.test.ts` holds,
  which also holds that each builtin that takes its handles from its `host`
  reaches no `node:` builtin and no granted host module (a grant-free one, like `tsv`,
  lends nothing), neither Node's project loader nor its module graph;
  paths there are text through fuz_util's `posix_*` (`@fuzdev/fuz_util/path.ts`), globs through `internal/glob.ts`
  (`matchesGlob`'s reading, refusing extended globs), and color through fuz_util's `st`, which
  `invoke.ts` configures. The same test sorts every module `invoke.ts` reaches into those, the
  exceptions still reaching a host module, and the embed's excluded groups
- The embed: `src/embed.json`, the data the binary's build reads for its copy of Gro's own `src/lib`
  (`gro_runtime::embed`, which a run's specifiers of `@fuzdev/gro` load, its origin holding no grant;
  [resolver](src/docs/resolver.md#gros-library)), sorts every file of `src/lib` into the
  modules it takes and the ones it leaves out, by group, each group with its reason: the host
  modules and their error modules (the runtime's builtins), the Node roots, the Node loader and its
  `$app` shims, the Node-only machinery, the bodies of the builtins with no grants, the genfiles, and the library
  modules that still reach Node. `src/test/package_module_closure.test.ts` fails on a file in no
  list, and holds that each embedded module's static closure reaches no `node:` builtin, no granted
  host module, and no file the embed leaves out, linking only the grant-free host modules and error
  modules, and that it reads nothing of the process when it loads under the `development`
  condition, as both gros load packages outside `NODE_ENV=production` (under it esm-env's fallback
  reads `NODE_ENV` from a `process` global, which gro has none of), and that each is 7-bit ASCII, which the runtime hands V8 uncopied, a printed glyph written as a `\u` escape
- Git: `git.ts`, library code over a `git` `SpawnProgram` a root builds with `to_git_program`;
  a read of the local repo captures with `out`, anything that may prompt uses `run` (or `out` with
  `stdin: 'inherit'` when its output is needed), a caller's
  branch or tag name passes `assert_git_ref_name` so it's never a refspec or pattern,
  and an origin goes after `--end-of-options`, while `git_pull` refuses one beginning with `-`
- Long-lived children: `spawn_restartable.ts`, restarts over one `SpawnProgram`
- Module handling: `modules.ts`, `format_file.ts`, `package_json.ts`, `task_args.ts`
- Env files: `env_files.ts`, the `.env` loader (`load_env`, `load_from_env`, `load_env_file`)
  that the rendered `$app/env/*` shims, `gro publish`, and `gro_plugin_server` read through,
  parsing with `parse_env_file`, Gro's own, which reads dotenv's grammar, expands nothing, and
  refuses what dotenv reads silently against the author's likely intent (an unquoted `#` not
  after whitespace, `KEY: value`, text after a closing quote), held to dotenv by a recorded corpus
  (`src/test/fixtures/env_files/dotenv_parse.json`); Vite 8 reads an app's env files with Node's
  `util.parseEnv` and dotenv-expand instead, so a value can read differently there, `$`
  expansion most of all;
  `env_declarations.ts`, the declarations' shapes, which imports no fs
- SvelteKit integration: `svelte_config.ts`, `sveltekit_shim_*.ts`
- Build tools: `build_cache.ts`, `build_cache_dependencies.ts`

Documentation: [Complete index at src/docs/README.md](src/docs/README.md) - Core
topics: [task](src/docs/task.md), [gen](src/docs/gen.md),
[plugin](src/docs/plugin.md), [config](src/docs/config.md),
[test](src/docs/test.md) | Workflows: [dev](src/docs/dev.md),
[build](src/docs/build.md), [deploy](src/docs/deploy.md),
[publish](src/docs/publish.md)
