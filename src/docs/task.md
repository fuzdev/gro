# task

> task runner for
> [Gro](https://github.com/fuzdev/gro)

## contents

- [what](#what)
- [usage](#usage)
- [case by case](#case-by-case)
- [why?](#why)

## what

A Gro `Task` is just an object with a `run` function and some optional metadata.
Gro prefers conventions and code over configuration,
and its task runner leverages the filesystem as the API
and defers composition to the user in regular TypeScript modules.

> Tasks are a special Gro construct.
> If you want to simply execute regular TypeScript files,
> use `gro run`. On the Node gro it works like the normal `node` CLI
> but uses the Gro loader to support `.ts`, and on gro it runs the file
> in a kernel box by default, with no Node API ([run](run.md)).

- tasks are defined by naming files with the `.task.ts` and `.task.js` suffixes
- [Gro's builtin tasks](./tasks.md) run by name (`gro check`),
  and a name always means a builtin
- project tasks run by path (`gro task src/lib/foo.task.ts`),
  relative to the cwd (the project root) or absolute, `./` optional,
  with the `.task.ts` or `.task.js` suffix required, naming a regular file;
  nothing is searched for, so creating a new task
  is as simple as [creating a new file](#define-a-task), no config needed
- `gro` with no arguments lists the builtins,
  and `gro task` lists the project's tasks under `src/`
- task definitions are just objects with an async `run` function and some optional properties,
  so composing tasks is explicit in your code, just like any other module
  (but there's also the helper `invoke_task`, see more below)
- the task object's `run` function has access to CLI args
- tasks optionally use [fuz_schema](https://schema.fuz.dev/) schemas
  for `args` types, runtime parsing with helpful validation errors,
  and generated help docs (`gro check --help`), with DRY co-located definitions
- a project task can wrap any of Gro's builtins,
  like [`gro test`](/src/lib/test.task.ts) and [`gro gen`](/src/lib/gen.task.ts),
  by invoking it by name (see [wrap a builtin](#wrap-one-of-gros-builtin-tasks));
  tasks are also copy-paste friendly, just update the imports
- it's fast because it imports only the modules imported by your invoked tasks, not every task's

The task runner's purpose is to provide an ergonomic interface
between the CLI, build tools, and app code.
As a developer, it's nice to be able to reuse TypeScript modules in every context.

## usage

### list tasks

```bash
# Lists Gro's builtins and the CLI usage, importing no task module.
$ gro

# Lists the project's `*.task.ts|js` files under `src/` with their summaries.
$ gro task

# Lists the tasks under a directory.
$ gro task src/lib/some/
```

The [config](./config.md) option [`search_filters`](./config.md#search_filters)
excludes paths from the listing.

### run a task

```bash
# Runs a builtin by name.
$ gro check

# Runs the project task at `src/lib/some/file.task.ts`.
$ gro task src/lib/some/file.task.ts arg1 arg2 --arg3 example

# Without colors:
$ NO_COLOR=1 gro check

# Only errors:
$ PUBLIC_LOG_LEVEL=error gro check
```

The CLI colors its logger and printed styles by [run](run.md#the-console)'s rule for the console,
colored only when both stdout and stderr are.

`PUBLIC_LOG_LEVEL` sets the CLI's log level, every task's logger included.
It's `off`, `error`, `warn`, `info`, or `debug`, and any other value is an error before the config loads.
The default is `debug`, or `info` under `NODE_ENV=production`.
gro reads the variable natively, as it reads `HOME`, and hands it to Gro's CLI, so no run is granted it.
With it set and not empty, a bare `gro` and `gro -v` run Gro's CLI rather than answering natively.

Mistakes in the name or path are errors that say what to run:

- **A name that's no builtin**: the error lists the builtins and hints `gro task src/lib/foo.task.ts`, saying whether that file exists.
  On gro, in a project that installs no Gro, it says only that a project's task runs by its path.
- **A path without `gro task`**, like `gro src/lib/foo.task.ts`: the error names the `gro task` form.
- **A path without a task suffix**, like `gro src/lib/foo`: the error names what's there,
  `src/lib/foo.task.ts` or `.task.js` to run, the directory to list, or nothing.
- **`gro task src/lib/foo`**, when it lists no tasks and `src/lib/foo.task.ts` is beside it, hints at running that file.
- **A flag before the path**, like `gro task --a src/lib/foo.task.ts`, is an error, since `--a` would take the path as its value.
  Flags go after the path.

Grant flags are gro's. They are `-A`, `--allow-temp`, and these with `=` and a list: `--allow-env`, `--allow-read`,
`--allow-write`, `--allow-net`, `--allow-run`, `--allow-run-in`, `--allow-run-env`, and `--allow-run-write`.
They go right after the command word, before the task's own args or path:
`gro check --allow-run=node --allow-run-env='APP_*' --watch`, `gro task --allow-read=. src/lib/foo.task.ts`.
[run](run.md#the-grant-flags) has what each grants.

A `--help` may sit among them, as `gro run` takes it, and stays the command's:
`gro run --help --allow-read=. x.ts` asks for `run`'s help and hands the script no grant flag.

These are usage errors:

- a grant flag before the command word
- a grant flag after the command's args and before the first `--`: after a `gro task` path, among a builtin's own args, or before `gro run`'s script path.
  Left there, it would reach the task as its own arg.
  - The refusal names the command with every grant flag moved right after the command word:
    `gro task --allow-env=HOME src/x.task.ts` for `gro task src/x.task.ts --allow-env=HOME`.
  - Only `--allow-net=` prints without its list, as `--allow-net=…`, since a URL typed there can hold a credential.
  - A misplaced flag that takes a list and has no `=` is told that, and not where it goes, since the arg after it may be its list, which a hint would print.
- an `--allow-*` flag among the grant flags that isn't one. Before the first `--` the `--allow-` prefix is reserved, so a task's own flag can't start with it
  (a snake_case `--allow_dirty` is the task's).
- a grant flag that takes a list with none after an `=`, `--allow-temp` with a value, and a directory or program name that is `~` or starts with `~/`.
  Gro doesn't expand `~`, and most shells leave it as written after the `=`, so name the home directory as `$HOME`, like `--allow-read=$HOME/data`.
- `gro run` given `--allow-run-env` with neither `--allow-run` nor `--allow-run-in`, or `--allow-run-write` with no `--allow-run`

After `gro run`'s script path every arg is the script's, and `--` forwards as written.
A flag's own `=` value is never a grant flag: in `--name=--allow-read=.` it's `--name`'s value.

On gro, `-A` before the command word is refused for every command of Gro's.
A command gro runs itself, not one left to Node, also refuses these:

- `-A` after the command word, since that command always runs in a kernel box.
  A command left to Node passes `-A` to the Node gro. `gro run -A <file>` keeps it, being gro's own and not a command of Gro's.
- a write flag, or a directory `--allow-run-write=` names, naming a directory that holds the project root
- a directory any directory flag lists inside the project that leads out of it through a symlink,
  or through one into a dot-entry or `node_modules` it doesn't name ([box](box.md#the-grant-flags) has how the flags widen the box)
- `--allow-run-env` with neither `--allow-run` nor `--allow-run-in`,
  since it forwards only to the programs those flags grant, never to one the command's closure alone grants

The Node gro takes the same grammar and confines nothing.
It runs the command without the flags and warns once, on stderr, that they have no effect, naming each without its value.
It checks only their spelling, not the names and directories they list,
so `--allow-read=,`, whose empty entries gro refuses, passes there.

### define a task

```ts
// src/lib/some/file.task.ts
import type {Task} from '@fuzdev/gro';

export const task: Task = {
	run: async ({log, task_args}) => {
		log.info('CLI args', task_args); // => {_: ['arg1', 'arg2'], arg3: 'example'}
		await whatever();
	},
};
```

The minimum:

```ts
// src/lib/some/minimal.task.ts
export const task = {
	run: () => console.log('a minimal example'),
};
```

Minimum with [`Args`](#task-args):

```ts
// src/lib/some/withargs.task.ts
import type {Task} from '@fuzdev/gro';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import {meta} from '@fuzdev/fuz_schema/meta.ts';

export const Args = s.object({
	arg: s.with_default(meta(s.number, {description: 'example number arg'}), 2),
});
export type Args = s.Infer<typeof Args>;

export const task: Task<Args> = {
	Args,
	run: async ({task_args}) => {
		task_args.arg; // `number` that defaults to `2`
	},
};
```

### type `Task`

```ts
import type {Task} from '@fuzdev/gro';

export interface Task<
	TArgs = Args, // same as `s.Infer<typeof Args>`
	TArgsSchema extends Schema<Args, Args> = Schema<Args, Args>,
	TReturn = unknown,
> {
	run: (ctx: TaskContext<TArgs>) => TReturn | Promise<TReturn>;
	summary?: string;
	Args?: TArgsSchema;
}
```

### type `TaskContext`

```ts
import type {TaskContext} from '@fuzdev/gro';

export interface TaskContext<TArgs = object> {
	task_args: TArgs;
	config: GroConfig;
	svelte_config: Promise<ParsedSvelteConfig>;
	graph: ModuleGraph;
	log: Logger;
	timings: Timings;
	gro: GroPackage;
	invoke_task: InvokeTask;
	implicit_rest_args: ReadonlyArray<string>;
	raw_rest_args: ReadonlyArray<string>;
}
```

`graph` is the project's module graph (the modules under `src/`, which imports which,
and their changes).
It loads on first use, so a task that never touches it never starts a watch;
`config.watch` sets what it watches.
A task invoked with `invoke_task` shares its invoker's `graph`.
The run's platform creates it (`create_module_graph`), as it loads `svelte_config`
(`load_svelte_config`), so neither is imported by the modules that run tasks.
On gro the platform has neither. Reading either rejects with a `TaskError` naming the command on the Node gro, a genfile's `svelte_config` included.
The run then fails even when the code catches the error, unless it calls `exit`.

`gro` is the running Gro, a `GroPackage` (`package_json.ts`): its `version` and its package
directory, `dir`, `null` when it isn't on disk, as the root found them.

`implicit_rest_args` is the forwarded section the task reads as its own, without that section naming a tool.
The task the CLI invoked gets the CLI's first section after `--`,
none when it starts with `gro` (see [args forwarding](#task-args-forwarding)),
so `gro task src/lib/foo.task.ts -- x` sees `['x']`.
A task another task invokes gets none, unless the invoking task passes one on purpose
as `invoke_task`'s `implicit_rest_args` option, like a wrapper forwarding its own to `test`:
`await invoke_task('test', undefined, {implicit_rest_args: ctx.implicit_rest_args})`.

`raw_rest_args` is every section, the CLI args from the first `--` on ([args forwarding](#task-args-forwarding)).
`to_forwarded_argv` finds a tool's section in it by name, as `gro lint` forwards `-- eslint ...` to ESLint.
It's the same for every task the CLI's invocation runs,
and empty for `gro run <path>`, whose args after its path are the script's.

Both are frozen, and both are data about the command line, not authority.

### a builtin's `host` and `grants`

Gro's builtin tasks are exported, so a builtin that imported a granted host module
would lend that grant to every module that can import the builtin.
Instead the composition root (`invoke.ts` on Node) opens the run's handles, a `GroHandles`
(`invoke_task.ts`: `fs_paths`, `import_module`, `env`, `spawn`, `stdout`, and `stderr`).
`invoke_task` carries them to every task it runs in its first parameter, an `InvokeTaskDeps`, and never puts them on a task's context.
The same parameter holds the run's `raw_rest_args`, its platform, and its plan, a `CommandPlan`, which is what gro decides natively for the command.

A builtin's context holds two values of the plan, which carry no authority:
`vitest_module_cache`, where `test` points Vitest's module cache,
and `diffs_policy`, whether gro diffed the policy file before `check` ran.

Each builtin declares what it needs as its task's `grants`, a `BuiltinTaskGrants`,
so a module re-exporting the `task` carries them:

- `fs` - the paths it reads and writes, relative to the project root, `.` the project
- `env` - the environment variables it reads, exact names
- `programs` - the programs it starts, keyed by role, each a `BuiltinProgramGrant`
  - A role is the tool's name with `_cli` (`eslint_cli`, `npm_cli`, `vitest_cli`, `git_cli`),
    its dashes dropped or made underscores (`sveltekit_cli`, `svelte_check_cli`).
    The tool is the product when its program is named otherwise (`typescript_cli` runs `tsc`).
  - A grant's `name` is the only program the role runs.
    `local` makes it the project's own install, `node_modules/.bin/<name>`, never one on `PATH`.
  - `pass_env`, `omit_env`, and `env` are the program's environment, as `SpawnProgramOptions` has it.
  - `write` lists the [tool directories](glossary.md#tool-directory) the program writes on its own (a `BuiltinToolDir`).
    gro's box holds it to those, and nothing reads `write` on Node.
  - `npm_cli` is the install role, which no command's closure holds on gro.
    A builtin grants it for an `install` arg, and that arg set makes the command run on the Node gro.
- `stdout`, `stderr` - that it writes to them
- `project_modules` - that it loads the project's modules, like `gen`'s genfiles,
  which run as the project's code
- `invokes` - the builtins it invokes, by name, each a `BuiltinInvokeGrant`, `{}` or marked with `when` or `check`

**`when`** names a boolean arg of the invoking task, and the invoke runs only while that arg is on.
The arg is read once parsed, its default and its `no-` dual applied.
So a [command's closure](glossary.md#commands-closure) holds the invoked builtin only when its args leave it on:

- `check` has `build: {when: 'build'}`, `sync: {when: 'install'}`, and `lint: {when: 'lint'}`, all off by default, so a plain `gro check` holds none of them.
- Its `test: {when: 'test'}` is on by default, so `gro check --no-test` holds no `test` and none of Vitest's grants.

gro reads the command line before any JS runs, so the generated table records each builtin's boolean args with their defaults.

**`check: true`** marks an invoke that runs with its `check` arg set, writing no source, like `check`'s `gen` and `format`.
The closure holds the invoked builtin, and the builtins it invokes in turn, without their writes to the project.
A builtin that some invoke marks this way has its writes dropped too when it runs as the command itself with `--check`
(`gro gen --check`, `gro format --check`).
The mark is data for a runtime that holds a command to its closure, and nothing enforces it on Node.

The genfile that writes the builtin summaries writes these grants beside them, as `GRO_BUILTIN_TASK_GRANTS` in `gro_builtin_tasks.ts`.
It also writes them as JSON in `src/builtin_grants.json`, which gro reads natively, before any JS runs,
for a command's closure and for a bare `gro`'s listing ([below](#a-command-on-gro)).

Both files also hold `GRO_CLI_GRANTS`, the grants of the CLI's own steps before any task:
reading the project and loading its config (`project_modules`, as the config is the project's code).
`gro_main` cuts the run's handles by that row as `run_task` cuts a builtin's.
Every command's closure holds the row beside the grants of the builtins the command runs.

`run_task` cuts the run's handles by `GRO_BUILTIN_TASK_GRANTS` into the builtin's `host`,
a `BuiltinTaskContext` field present only on a builtin's context:

- `fs_paths`, with an `fs` grant
- `env`, narrowed to the granted names
- `programs`, with `program(role)` and `find(role)` for the granted roles.
  Each resolves the grant's `name` as `spawn`'s pair does (`find_local_cli`'s way for a `local` one), with the environment the grant fixes.
- `stdout` and `stderr`, when granted
- `import_module`, with `project_modules`: the run's project loader, the one every task loads through

A builtin invoking a task its `invokes` doesn't name fails with a `TaskError`,
and its `invoke_task` is typed so that doesn't compile.
One invoking a builtin marked `when` with that arg off in its own parsed args fails the same way when it runs.
Each builtin it invokes gets a `host` cut from the run's handles by that builtin's own grants,
so what a builtin can reach is its grants and those of every builtin it `invokes`, transitively.

The project modules that a builtin granted `project_modules` loads, like `gen`'s genfiles, are handed no `invoke_task`.
On Node they can still import any host module, as a project task can.

A builtin runs only by its name. Its task run by path, like `gro task src/lib/check.task.ts`,
or re-exported from a project file, has `grants` but no name to find them by in the table,
so it's refused with a `TaskError` naming the builtin to run instead.

A project task's context has no `host`. Its `invoke_task` of a builtin
runs the builtin with the builtin's own grants, so a project task needs no handle a builtin uses.
A project task can import a host module itself: on Node any of them, and on gro any that its run's set holds.

A project task runs on gro, in the run's box, only when the policy file lists it, else on the Node gro ([authority](authority.md#its-tasks)).
On gro its run holds the grants of the builtins its entry lists.
Its `invoke_task` refuses a builtin the entry doesn't list with a `TaskError`, and so does that of every project task it invokes by path. That's a guardrail, as the cut is.

The cut above is a [guardrail](glossary.md#guardrail) on either runtime, against a builtin's own mistakes, never a boundary:

- **On Node** `env` is narrowed and `programs` refuses an ungranted role,
  but `fs_paths` is the run's whole `FsPaths`, typed with its removals only for a builtin granted an fs `write`.
- **On gro** a command runs in the run's kernel box under one grant set, its closure's.
  That's the CLI's row and the grants of every builtin the command invokes, directly or in turn, as its `invokes` mark them, beside the grant flags.
  The cut gives each builtin its own part of that set.

Some commands run on the Node gro for what the builtin is or for an install, but their help runs on gro,
like `gro build --help`, `gro clean --help`, or `gro sync --install --help`.
That help runs under the CLI's row alone, since printing it runs none of the builtin.

The project's code shares the realm with the builtins.
The config, the genfiles, and a task the policy file lists run as the project's own modules, at its [origin](glossary.md#origin) by their paths, imported through the [generated entry](glossary.md#generated-entry).
They import any host module the set holds. (An unlisted `gro task <path>` runs on the Node gro.)
A package they import is granted nothing itself, but it can patch a shared prototype that a builtin's handles pass through.
So that code holds the whole set, which only the native checks and the run's box bound ([threat model](authority.md#threat-model)).

`GRO_BUILTIN_TASK_GRANTS` is deep-frozen with null-prototype objects,
and the cut copies `Object.hasOwn` when it loads.
That's a guardrail against accidental prototype pollution widening a host,
not against a module built to defeat it.

The closure keeps an invoke's `check` mark whatever the command line forwards,
so gro refuses [a forwarded section that turns off a check](#a-forwarded-section-that-turns-off-a-check) its command runs.

A builtin's body is a function over its own `*Deps`, picked from its `host` and context,
so its `run` is one call and a test passes plain objects:

```ts
// src/lib/check.task.ts
const grants = {
	fs: {read: ['.']},
	env: ['CI'],
	programs: {
		git_cli: {name: 'git', pass_env: GIT_LOCAL_PASS_ENV},
		sveltekit_cli: SVELTEKIT_CLI_GRANT,
	},
	invokes: {
		sync: {when: 'install'},
		build: {when: 'build'},
		typecheck: {when: 'typecheck'},
		test: {when: 'test'},
		gen: {when: 'gen', check: true},
		format: {when: 'format', check: true},
		lint: {when: 'lint'},
	},
} as const satisfies BuiltinTaskGrants;

export const task: BuiltinTask<Args, typeof grants> = {
	summary: 'check that everything is ready to commit',
	Args,
	grants,
	run: ({task_args, config, raw_rest_args, diffs_policy, invoke_task, log, host}) =>
		run_check(
			task_args,
			{map_package_json: config.map_package_json, raw_rest_args, diffs_policy},
			{fs_paths: host.fs_paths, env: host.env, programs: host.programs, invoke_task, log},
		),
};
```

A builtin that declares no grants imports the host modules it uses, its entry `null` in the table,
and gets no `host`. It imports them in its body, a module its task module imports only when it
runs, so reading its summary and `Args` loads none of them.

A builtin loads by name, not by path: `invoke_task` imports the generated
`GRO_BUILTIN_TASK_IMPORTS` (`gro_builtin_task_imports.ts`), a literal import of each builtin's
module, so a builtin loads by a specifier relative to Gro's own module wherever Gro is loaded from.
A project task loads through the run's project loader.

### a command on gro

`gro <command>` runs a command of Gro's, in the run's box.
The command is any first argument but gro's own words ([run](run.md#usage) lists them, and [the command line](run.md#the-command-line) says where grant flags are refused).

A bare `gro` lists the commands, and `gro -v` prints Gro's version, while `gro --version` keeps gro's own line.
gro answers those two, exactly `gro` alone and `gro -v` alone, natively, when `PUBLIC_LOG_LEVEL` is unset or empty ([above](#run-a-task)).
It prints them as Gro's CLI does, the listing from the summaries the binary carries,
running no JS, loading no config, importing none of Gro's peers, and in no box,
after the [pre-pass](glossary.md#pre-pass) and the kernel's probe ([box](box.md#how-it-goes-up) has which steps they take).
Any other spelling, like `-vx`, `--v`, or `-v` with another argument, runs Gro's CLI.

A command's pre-pass is gro's native step before any thread starts.
It reads the [command's closure](glossary.md#commands-closure), the grant flags after the command word,
and the project at the working directory, which must hold a project's `package.json`.

The command exits as a run does, with Gro's code, except ([box](box.md#how-it-goes-up) has every case):

- `2` when its pre-pass refuses it, but `1` for a name that's no builtin
- the Node gro's code when it falls back

The project must install the peer dependencies of Gro's that gro's embedded code imports, in their ranges,
since those resolve from the project's `node_modules` ([resolver](resolver.md#what-gros-library-imports)).
In a project that installed none, every command that runs Gro's CLI fails, naming the fix.
The project needn't install `@fuzdev/gro` itself, whose embedded copy the binary runs, unless the command falls back to the Node gro.
A name that's no builtin is refused by the pre-pass itself in a project that installs no Gro,
and by Gro's CLI where the project installed gro's version and in Gro's own checkout.

The command then runs Gro's CLI from an entry it generates at `gro:main`, at the project's [origin](glossary.md#origin).
It holds the closure's grants joined to the flags', and its packages match the `development` condition unless `NODE_ENV` is `production`.

It runs in the run's kernel box, which its pre-pass and the steps before V8 put up ([box](box.md#how-it-goes-up)).
Some tools are passed the whole environment under those grants: svelte-kit, vitest, eslint, svelte-check, and tsc.
They run the project's code bounded by the box's rules rather than by the grants ([box](box.md#what-a-commands-box-admits)).
No closure holds npm, the installer, so a command that installs runs on the Node gro.

What a command writes in the project depends on the command:

- `check`, `gen --check`, `format --check`, `test`, `typecheck`, and `lint` leave it read-only but for their tools' own tool directories.
- `gen`, `format`, and `sync` write its top-level entries, except `.git`, `node_modules`, the other dot-entries, and the policy file.

[Differences from the Node gro](#differences-from-the-node-gro) lists where a command on gro differs from the Node gro by design, those of gro itself and those of the box.

#### commands left to the Node gro

A command gro leaves to Node, like `dev`, `build`, `clean`, `check --build`, a project task the policy file doesn't list, or `task`'s listing,
runs on the Node gro the project installed, after a `note:` line that says why.

The program is `node`, found on `PATH` by its absolute entries with `node_modules/.bin` ones skipped.
It replaces the process, running the installed Gro's CLI with the command line as written and Gro's loader registered.
In Gro's own checkout, whose `package.json` names `@fuzdev/gro`, that's the checkout's own build, `./dist`.
With that build missing the command is refused, exit 2, naming `npm i` and `npm run bootstrap`, which build it.

Some [fallbacks](glossary.md#fallback) are decided by the project's installed version of Gro or by the host, like another installed version or a kernel older than Linux 6.12.
Those are refused, exit 2, before anything runs, unless `GRO_FALLBACK=all` ([authority](authority.md#what-the-first-release-is-for)).

A builtin's help with nothing forwarded, like `gro build --help`, runs on gro in the box, writing nothing, even for a builtin left to Node.

A project's policy file lists which of its own tasks run on gro and the builtins each invokes.
`gro check` spawns its Node tools through Gro's own tasks, so the project declares nothing for them.

### run a task inside another task with `invoke_task`

Because Gro tasks are just functions,
you can directly import them from within other tasks and run them.
However, we recommend using the `invoke_task` helper
for its ergonomics, automatic logging and diagnostics,
and [forwarded args](#task-args-forwarding).

`invoke_task` takes a builtin name or a task path by the same rule as the CLI:
an input containing a `/` or ending in `.task.ts` or `.task.js` is a path,
relative to the cwd (the project root, not the invoking task's directory) or absolute,
and anything else is a builtin name.
A name always reaches the builtin, so Gro's `check.task.ts` calling `invoke_task('test')`
runs the builtin `test` whatever tasks the project defines.

```ts
// src/lib/some/file.task.ts
import type {Task} from '@fuzdev/gro';

export const task: Task = {
	run: async ({task_args, invoke_task}) => {
		// runs the builtin `gen`
		await invoke_task('gen', {check: true});

		// runs `src/lib/other/file.task.ts`,
		// passing custom args and optionally a different config
		await invoke_task(
			'src/lib/other/file.task.ts',
			{...task_args, optionally: 'extended'},
			{config: optional_config},
		);

		// similar, but lacks the logging, diagnostics, and forwarded args:
		// await (await import('../other/file.task.ts')).task.run(ctx);
	},
};
```

### types for `invoke_task`

`invoke_task` checks task names and args at the type level.
A literal name must be a builtin,
and args are checked against the input type of the task's exported `Args` schema,
so args with defaults are optional and args without defaults are required.

Gro's builtins are typed out of the box.
To type your project's tasks, add a genfile that exports the config `gen_task_registry` creates,
handing it the fs boundary the genfile builds as its composition root:

```ts
// src/gro_tasks.gen.ts
import {fs} from '@fuzdev/gro/fs.ts';
import {create_fs_paths} from '@fuzdev/gro/fs_paths.ts';
import {gen_task_registry} from '@fuzdev/gro/task_registry.ts';

export const gen = gen_task_registry(create_fs_paths(fs));
```

`gro gen` then writes `src/gro_tasks.ts`, which augments the `ProjectTasks` interface
with the task files under `src/` that pass the config's `search_filters`, keyed by their paths relative to the project root
(`'src/lib/foo.task.ts'`), so `invoke_task('src/lib/foo.task.ts', ...)`
and `invoke_task('./src/lib/foo.task.ts', ...)` check against that task's args.
A literal task path missing from the registry accepts any args.
The file regenerates in `gro dev` when a task file is added or changed,
but `gro dev` ignores deletes, so run `gro gen` after removing a task
(`gro check` catches a stale file with `gro gen --check`).
Args are read from the task module's `Args` export, so export the schema:

```ts
export const Args = s.object({name: s.with_default(s.string, 'world')});
export type Args = s.Infer<typeof Args>;
```

A task module without an `Args` export accepts any args.

To invoke a task by a name that isn't a literal, like one computed at runtime,
widen it to `string`, which opts out of checking:

```ts
const task_name: string = to_task_name_somehow();
await invoke_task(task_name, {anything: 'goes'});
```

### wrap one of [Gro's builtin tasks](./tasks.md)

A project task never shadows a builtin: `gro test` always runs Gro's `test`.
To extend a builtin, write a project task that invokes it by name,
and point the project's `package.json` script at the task's path:

```ts
// src/lib/test.task.ts
import type {Task} from '@fuzdev/gro';
import {Args} from '@fuzdev/gro/test.task.ts';

// shares the builtin's `Args`, so `--help` and arg validation are unchanged
// and the args passed through below type-check against the builtin
export const task: Task<Args> = {
	Args,
	run: async ({task_args, invoke_task}) => {
		await do_something_first();
		await invoke_task('test', task_args); // always the builtin
		await email_everyone_with_test_results();
	},
};
```

```json
{
	"scripts": {
		"test": "gro task src/lib/test.task.ts"
	}
}
```

Builtins that invoke other builtins reach the builtins,
so `gro check` runs Gro's `test`, not the wrapper.
A wrapper doesn't have to call the builtin at all:
copy an existing task and customize it,
rewrite it from scratch, compose several, or whatever each project needs.

#### the tools a builtin runs

`gro test`, `gro lint`, and `gro typecheck` run their tool only when the project's `package.json` declares it,
in `dependencies` or `devDependencies`.
They run only the project's own install, in `node_modules/.bin`,
so the tool that runs is the one `package.json` names, never a copy on `PATH`.
`svelte-kit`, from `@sveltejs/kit`, is found the same way.

- **Vitest's** rule is in [test](./test.md#when-vitest-isnt-declared).
- **ESLint's** follows it: `gro lint` fails when ESLint isn't declared, and when it's declared but not installed in the project.
- **`gro typecheck`** chooses between svelte-check and tsc ([below](#what-typecheck-runs)).

#### when SvelteKit is synced

`gen`, `lint`, and `check` need SvelteKit's generated files, `check` only for its `build` step.
In a project declaring `@sveltejs/kit` they run `svelte-kit sync` first (`check` right before that step), each through its own `sveltekit_cli` grant,
when either of two files a sync writes is missing: `.svelte-kit/types/route_meta_data.json`
or the generated `node_modules/$app/tsconfig.json`.
So a `.svelte-kit` directory that exists unsynced still syncs.

In such a project `typecheck` always runs a full sync, as `dev`, `build`, and `sync` do in their sync step.
`test` runs one before Vitest unless `--no-sync` ([test](./test.md#sveltekits-files-synced-first)).
The listing, `--version`, `format`, `clean`, `run`, and project tasks run none.

When `svelte-kit` isn't in `node_modules/.bin`, `gen`, `lint`, and `check`'s own sync skip it and warn that SvelteKit's files weren't synced.
With no `node_modules` at all, as on a fresh clone, they skip it without the warning.
A full sync fails instead, naming `npm install`; `gro sync --install` installs first.

#### what check compares

Unless `--install`, `gro check` writes no source and no install: it checks them.
Beside its other steps, it fails when either of these is out of date:

- `package.json` differs from what `gro sync` would write: its exports regenerated for a SvelteKit library,
  then the whole file mapped by `map_package_json`. The error names `gro sync`.
- The npm install doesn't match `package.json` and `package-lock.json`. The error names `npm i`.

For the install it compares:

- `package.json`'s dependency specs against the lockfile's root entry
- the lockfile against npm's hidden lockfile, `node_modules/.package-lock.json`:
  each package's version, `resolved`, `integrity`, and `link`, and packages installed but not locked
- each installed package's own `package.json` version against the lockfile

A package locked as `optional` may be absent.
The check reads only those files, through its read grant, and runs no program.
Some installs it can't compare:

- With no `package-lock.json`, like another package manager's project, it says at info level that the install wasn't checked.
- A package installed as a symlink, like an `npm link`, or beneath a directory linked from outside the project, is skipped with an info note.
- A `node_modules` that's itself a symlink, like a worktree sharing a checkout's, isn't followed, and is skipped with an info note.

`--no-lockfile` skips the install check.
The install check is a review signal against mistakes like pulling without installing,
not a boundary: anything that can write `node_modules` can make it pass.

`gro check --install` installs first, through `gro sync --install`, and still writes no `package.json`.
`--workspace`, for CI, which installs in its own setup, skips `--install`.

#### when check lints

Linting is opt-in: `gro check` runs its lint step only with `--lint`, so the everyday check skips the linter without looking.
CI passes it, as `gro check --workspace --lint`, and so does `gro publish`.
Without `--lint`, args forwarded to the linter, a `-- gro lint` section or a nonempty `-- eslint` one, fail rather than being dropped.

With `--lint`, the step runs when ESLint is declared or args are forwarded to the linter.
Otherwise it's skipped with a log line, unless the project's root has an ESLint config
(`eslint.config.js` and its `.mjs`, `.cjs`, `.ts`, `.mts`, and `.cts` forms, or a legacy `.eslintrc*`).
Then `gro check --lint` fails naming the config.

#### what typecheck runs

`gro typecheck` uses the first of these that fits:

1. When svelte-check is declared, it runs. A nonempty `-- tsc` section then fails, as tsc doesn't run.
2. A nonempty `-- svelte-check` section fails, as it asks for svelte-check.
3. When the project's `src/` has `.svelte` files, which only svelte-check checks, it fails naming them and the fixes:
   add svelte-check to devDependencies, remove the files, or pass `--no-typecheck` to `gro check`.
4. When `typescript` is declared, tsc runs.
5. With neither declared, it fails saying what to add.

The search for `.svelte` files skips what TypeScript's wildcards skip: a name starting with `.`,
and `node_modules`, `bower_components`, and `jspm_packages`.
It follows symlinks as svelte-check does with a tsconfig, through TypeScript's directory reads:

- It follows them out of the project too, and searches each real directory once.
- A link to a file counts by its own name, and one that doesn't resolve is skipped.
- A directory it can't read fails the step.

The test files' search follows symlinks as Vitest does ([test](./test.md#when-vitest-isnt-declared)).

A declared checker not installed in the project's `node_modules/.bin` fails with the install hint.
`gro check` always runs its typecheck step, so a project with no checker declared fails there,
where its test step and `--lint`'s lint step would be skipped.
`gro check --no-typecheck` turns the step off.

#### use another tool

A builtin runs only its own tools, each named by its grants (`gro lint` runs ESLint),
so a project that uses another tool runs it from a project task.
To lint with oxlint instead:

```ts
// src/lib/lint.task.ts
import type {Task} from '@fuzdev/gro';
import {find_cli, spawn_cli, spawn_result_is_ok} from '@fuzdev/gro/cli.ts';
import {spawn} from '@fuzdev/gro/spawn.ts';
import {TaskError} from '@fuzdev/gro/task_error.ts';

export const task: Task = {
	summary: 'run oxlint',
	run: async ({log}) => {
		const oxlint = find_cli(spawn, 'oxlint', {pass_env: 'all'});
		if (!oxlint) throw new TaskError('oxlint is not installed');
		if (!spawn_result_is_ok(await spawn_cli(oxlint, [], log))) {
			throw new TaskError('oxlint found some problems');
		}
	},
};
```

and for `gro check --lint`, which invokes the builtin `lint`, a project `check` that skips it
and invokes the project's:

```ts
// src/lib/check.task.ts
import type {Task} from '@fuzdev/gro';
import {Args} from '@fuzdev/gro/check.task.ts';

export const task: Task<Args> = {
	Args,
	run: async ({task_args, invoke_task}) => {
		await invoke_task('check', {...task_args, lint: false});
		if (task_args.lint) await invoke_task('src/lib/lint.task.ts');
	},
};
```

with the project's scripts and CI running `gro task src/lib/check.task.ts`.

### task `Args`

The **`Args` property** of each `Task` (not the task context **`task_args` param** described above!)
is an optional [fuz_schema](https://schema.fuz.dev/) object schema,
one entry per arg, with `s.object` refusing unknown args.
Using a schema has some benefits:

- automatically print helpful text on the CLI with `--help`
- automated args parsing/validation using the schema with initialized defaults
- type safety using args in tasks
- concise source of truth

```ts
// src/lib/dosomething.task.ts
import type {Task} from '@fuzdev/gro';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import {meta} from '@fuzdev/fuz_schema/meta.ts';

export const Args = s.object({
	_: s.with_default_fn(meta(s.array(s.string), {description: 'rest args'}), () => []),
	yepyep: s.with_default(meta(s.string, {description: 'helpful info'}), 'ya'),
	okcool: s.with_default(meta(s.number, {description: 'that prints to the CLI'}), 1234),
	maybee: s.optional(meta(s.boolean, {description: 'and optional args work too'})),
});
export type Args = s.Infer<typeof Args>;

export const task: Task<Args> = {
	Args,
	run: async ({task_args}) => {
		task_args._; // Array<string>
		task_args.yepyep; // string
		task_args.okcool; // number
		task_args.maybee; // boolean | undefined
	},
};
```

Running `gro task src/lib/dosomething.task.ts --help` prints the schema information in a friendly format.

A `with_default` value is the same object on every parse,
so an array or object arg takes its default from `with_default_fn`,
which makes a new one each time, as `_` does above.

### task args forwarding

Some builtin Gro tasks call external commands like
[`eslint`](https://github.com/eslint/eslint),
[`vite`](https://github.com/vitejs/vite),
[`vitest`](https://github.com/vitest-dev/vitest),
and [`tsc`](https://github.com/microsoft/typescript).
Gro supports generic agnostic args forwarding to these tasks via the `--` pattern:
for example, to forward args to `eslint` and `vitest`, no matter which task invokes them,
use `gro check --lint -- vitest --arg1 neat --arg2 22 -- eslint --arg3`.

Any number of sections separated by `--` may be defined, and the first arg
that appears after each `--` is assumed to be the CLI command.
If `gro check` or its invoked tasks don't call `vitest` or `eslint`,
the `--` args will be ignored.
Otherwise a nonempty section asks for the step that runs its tool, which can fail:

- `gro check` reads `-- vitest` as asking for its test step and `-- eslint` for its lint step.
  The step fails when the tool isn't declared, and the `-- eslint` one fails without `--lint`.
- `gro typecheck` fails on `-- svelte-check` when svelte-check isn't declared, and on `-- tsc` when it is.

An outside command gets its section's text verbatim, never parsed and reserialized,
so `-- eslint --max-warnings -1 --no-cache` reaches `eslint` exactly as written.
When a task passes a flag of its own, like `lint`'s `--max-warnings 0`
or `typecheck`'s `--noEmit` to `tsc`, a forwarded flag of the same name
(`--name`, `--name=value`, or `--no-name`) replaces it.
The forwarded text follows Gro's own args, except that `--noEmit` follows it,
as `tsc --build` must come first.
A literal `--` can't be forwarded, because it separates the sections
(except to [`gro run`](#gro-run)'s script).

A builtin refuses its tool's help and version flags in the section it reads,
as the tool would print them in place of running and the step would pass:
`gro check --lint -- eslint --help` fails naming `eslint --help` to run directly.

- `--help`, `-h`, `--version`, and `-v` are refused by `lint` in its `-- eslint` section,
  `typecheck` in its `-- svelte-check` and `-- tsc` ones, and the SvelteKit library plugin in `-- svelte-package`.
- Only `--help` and `-h` are refused by `test` (in its `-- vitest` section and its first one)
  and the SvelteKit app plugin (in `-- vite`), as Vitest and Vite ignore a version flag after the command Gro gives them.
- A `gro` section's `--help`, like `-- gro lint --help`, is refused naming `gro lint --help`.

This is a guardrail against slips, not a complete check: only those whole args are matched,
so a spelling like `--help=x` or `-hv` still reaches the tool.
A section only a project task reads, like one for `rg`, where `-v` inverts the match, is that task's own.

`gro test` also forwards the first section to `vitest`, only up to the next `--`:
`gro test -- --watch` passes `--watch` to `vitest`.
It doesn't when the section starts with `gro` or the tool's own name (`vitest`),
and it does only when the CLI invoked `gro test` directly or the task invoking it passes the section on purpose.
A nested `test` reads none, so `gro check -- --watch` is refused (below),
and `gro check -- vitest --watch` reaches the `test` that `check` invokes.

The CLI gives the task it invokes the first section as its context's [`implicit_rest_args`](#type-taskcontext)
(`to_implicit_rest_args`, empty when it starts with `gro`), and `test` drops one starting with `vitest`.
A direct call to the exported `invoke_task` gets what its `InvokeTaskOptions` pass.

A tool's section starts with the tool's name, and a Gro task's with `gro`.
So no builtin reads a section that starts with a flag, except `test`, which reads its first.
The CLI refuses any other section that starts with a flag, before the builtin runs, rather than drop it:

- `gro publish -- --dry` fails naming `-- --dry` and the fixes, `gro publish --dry` or `gro publish -- gro publish --dry`.
  Dropping the section would publish.
- `gro check -- --watch` also offers a section naming the tool that reads them, `-- <tool> --watch`,
  as `gro check -- vitest --watch` reaches the `test` it invokes.
  Only a builtin whose own run or plugins read a tool's section is offered one: build, check, dev, lint, test, typecheck, and upgrade.
  For build and dev the offer says a plugin must read its section, as a project's config may give them none that does.
- `gro test -- --watch -- --bail 1` and `gro build -- -- --no-install` are refused the same way,
  as sections count by position, an empty one included. So is `gro check --help -- --watch`.
- `format` and `gen` read no section after `--` but a `gro` one naming them, like `gro format -- gro format src/a.ts`.
  They also refuse a first section starting with a word, like `gro format -- src/a.ts`, rather than format the whole project.
  Both refusals give that reason.

Some sections are never refused this way:

- A project task run by `gro task <path>` reads what it likes.
- `gro run`'s args aren't sections: a `--` before its path ends Gro's flags, and after its path every arg is the script's.

A project's plugin or config reads the sections of `gro dev` or `gro build` too.
One that read a flag-first section there names its own instead,
like `gro dev -- my_tool --port 4000`, read with `to_forwarded_argv`.

Gro's messages print what the user gave, an arg, a name, or a path, with each control or format
character as its `\u{…}` escape.
An arg inside a command they print, like these refusals' fixes, prints as a shell reads it back, so the printed fix is the command that was given.
An arg that's empty, starts with `=` or `%`, or holds anything but ASCII letters, digits, and `_ . / , : @ % + - =`
is single-quoted, a `'` in it written `'\''` and a `\` written `'\\'`.
The exception is a control or format character, which prints as its escape's text, never the character.

There's one special case for task args forwarding: running Gro tasks.
If `gro` is the command following a `--`, the args after the task are parsed and forwarded to it:
in `gro check -- gro test --a --b`, `--a` and `--b` go to the builtin `test`,
and in `gro check -- gro task src/lib/foo.task.ts --a`, `--a` goes to that project task,
its path normalized like `gro task` normalizes it (`./` optional).
A path without `task`, like `-- gro src/lib/foo.task.ts`, is an error, as it is on the CLI.
Forwarded args to Gro tasks override direct args, including args to `invoke_task`,
so `gro test --a 1 -- gro test --a 2` invokes `test` with `{a: 2}`.

The `invoke_task` helper in the task context forwards the CLI args for the specified task.
CLI args take precedence over args passed directly to `invoke_task`.
This may not always be the desired behavior, but it gives the user more control,
because you can't change args in code you don't control.

### gro run

`gro run <path> ...rest` runs a TypeScript or JS file with Gro's loader, like `node`.
Everything after the path goes to the script verbatim, including any `--`,
so `gro run foo.ts --help` passes `--help` to the script, not to Gro.
Before the path, `gro run` takes only `--help` and the grant flags ([run a task](#run-a-task)),
and any other flag is an error saying to put the script's flags after the path.
A `--` before the path ends Gro's flags, so the arg after it is the path whatever it's named:
`gro run -- -a.ts` runs `-a.ts`, and `gro run -- a.ts -- x` passes `-- x` to the script.
With no path, as `gro run` or `gro run --`, it's a usage error, exit 2.

Also like `node`, `gro run` prints nothing of its own, and it exits with the script's exit code.
On Node, Gro's process becomes the script's, loading no `gro.config.ts`,
so a signal reaches the script once, and a script a signal kills ends `gro run` by that signal.
A task that calls `invoke_task('run', ...)` runs the script as a child instead, and dies by a `SIGTERM` at once.
`invoke_task('run', {_: [path, ...positionals], ...named})` serializes the named args
after the positionals, as code has no raw text to pass.

### throwing errors

If a task encounters an error, normally it should throw rather than exiting the process.
This defers control to the caller, like your own parent tasks.

Often, errors that tasks encounter do not need a stack trace,
and we don't want the added noise to be logged.
To suppress logging the stack trace for an error,
throw a `TaskError`.

```ts
import {type Task, TaskError} from '@fuzdev/gro';

export const task: Task = {
	run: async () => {
		if (someErrorCondition) {
			throw new TaskError('We hit a known error - ignore the stack trace!');
		}
	},
};
```

A `TaskError` that reaches the CLI outside any task, like a refusal of `gro.config.ts`,
prints under `[gro]` with no stack, as the CLI's usage errors do.

A failed task is reported once, where it fails:
`invoke_task` logs the error and throws a `ReportedError`, so an invoking task reports only that it failed.
The `ReportedError`'s `cause` is the original error, or none when the task wasn't found, didn't load, or had its forwarded args refused.
Any error that is neither a `TaskError` nor a `ReportedError` is logged with its stack. A host module's (`FsError`, `SpawnError`, `NetError`,
`EnvError`, `StdioError`) is logged as the task's own failure, like a missing file, and anything else as unexpected.

The CLI exits with `1`, or with the `exit_code` of the error that failed the task it invoked
or was thrown outside any task, an integer 1–255, like `throw new TaskError('failed', {exit_code: 3})`.
A task killed by a signal exits with `128` plus the signal's number, like a shell.
`gro run` and `gro test` pass on the code their program failed with, the script's or Vitest's,
or `128` plus the number of the signal that ended it.

A reader of stdout or stderr that leaves doesn't change that: Gro ignores the broken pipe and the run
finishes with its own exit code.
So in `gro foo | head` gro still exits `0` only when `foo` passed,
and `gro dev | head` keeps running until signalled.
An uncaught error waits a few seconds at most for its output to be accepted before exiting,
though after a child that inherits stdio, a write past the pipe's buffer can still block on the reader.

To test a caught error, use `is_task_error` and `is_reported_error` from `@fuzdev/gro/task_error.ts`
rather than `instanceof`: they match subclasses and errors from other copies of Gro,
like a project's own install beside a global one.

## case by case

The cases of a command on gro, beside its rules in [a builtin's `host` and `grants`](#a-builtins-host-and-grants) and [a command on gro](#a-command-on-gro).

### a forwarded section that turns off a check

gro refuses a forwarded section that would turn off a check its command runs, like `gro check -- gro gen --no-check`.
The refusal names the command that writes on gro (`gro gen`) and the whole command on the Node gro.

A section counts only where Node would run it, which takes all of these:

- The command runs the check that the section turns off, so not under `--no-gen`.
- The command's args and the section's are each their builtin's keys, none a boolean given a value, with no `--help`.
- Positionals follow the name only for a builtin that takes them: `gro gen src/lib`, never `gro check extra`.

A section whose values Node refuses by type, like `-- gro gen --no-check --root_dirs x`, is refused the same way, exit 2.
The Node gro fails the step's args there, exit 1. Neither writes anything.

### differences from the Node gro

These are the declared differences from the Node gro, first those of gro itself, then those of the box.
A differential test (`crates/gro_cli/tests/verb_differential.rs`) holds gro's output for a set of commands to what the Node gro prints,
normalizing only the differences here that each case names.

- `gro --help` and `gro help` print gro's own help, where the Node gro's list the builtins.
- `gro --version` prints gro's own line, where the Node gro prints Gro's version.
- `-A` with a command is refused, exit 2, naming the Node gro as its unconfined spelling, since gro runs each command of Gro's in a kernel box `-A` can't lift.
  The Node gro runs the command when the flag follows its word, noting that grant flags have no effect there, and refuses one before it, exit 1.
- The console prints a string inside an array or object with double quotes, where Node's prints single ones,
  so a list Gro logs, like `gen`'s files, reads differently.
- A forwarded `-- gro <builtin>` section that turns off a `check`-marked step its command runs, like `gro check -- gro gen --no-check`,
  is refused before anything runs, exit 2, where the Node gro writes ([above](#a-forwarded-section-that-turns-off-a-check) has when a section counts).
- Gro's `library_load.ts` reaches Node's builtins, so it isn't in the binary's embedded code.
  A genfile that imports it, like a library's API docs genfile, fails to load, the error naming the Node gro.
- `sveltekit_tsconfig_is_unsynced` fails on gro, since it reads `tsconfig.json` through TypeScript.
  That package has no `"exports"` and is CommonJS, both refused ([resolver](resolver.md#specifiers)).
- A project's typecheck reads the types of the Gro it installed, while the command runs the binary's embedded code.
  A project that installed another version is refused, or under `GRO_FALLBACK=all` falls back. The two can still differ in these cases:
  - The installed Gro has the binary's version but not its code, like a build of a later commit before the version moves.
  - The project installed no Gro, and its typecheck finds no Gro types.
- A run that fails after the resolver refused a Node built-in, caught or not, ends with a hint.
  The built-in may be named by a `node:` specifier or by a bare name Node resolves as one.
  - The hint names the cause and the whole command on the project's Node gro, which confines nothing.
    That's `node_modules/.bin/gro`, or `./dist/src/gro.js` in Gro's own checkout, and the command line, its grant flags stripped.
    Where the project has neither, the hint says that it installs none.
  - The hint is a [review signal](glossary.md#review-signal) the run's code controls: project code can print it at will by resolving or importing a Node built-in and failing.
  - An `import()` of a Node built-in fails the run itself even when caught, listed as a refusal ([run](run.md#a-refusal-fails-the-run)).
    So a command of Gro's that caught and reported it prints its reason twice before the hint, as its own error and as the listed refusal.
- A `node_modules` that's a symlink to another checkout's `node_modules` is followed, with a `note:` line naming where it leads ([box](box.md#a-linked-node_modules)).
- The box adds its own differences, each a cost of holding the tools where it holds them
  ([box](box.md#what-a-commands-box-admits) has each rule, and [how it goes up](box.md#how-it-goes-up) each refusal):
  - A tool reaches no network but the run's own loopback, and none at all where user namespaces are restricted.
  - A tool reads, writes, and executes only where the box admits, so a write outside the command's write roots fails at the kernel where the Node gro writes it.
  - Some setups the box can't hold are refused before it goes up, exit 2,
    like a `node` that's a version manager's script, or a working directory that is or holds the home directory.
  - A project that links a directory outside it, like a sibling checkout's package, is refused the same way until this machine trusts the directory with `gro trust` ([box](box.md#machine-trust)).

## why?

Gro usage on the command line (`gro <builtin> [...flags]`, `gro task <path> [...flags]`)
looks a lot like using `node`.
What makes Gro different?

- The `*.task.ts` file name convention signals to Gro that your application
  contains task modules that conform to some interface.
  This allows them to be discoverable by convention,
  so running `gro task` displays them all without any config, and it puts generic handles on them,
  enabling various verbs (e.g. `run`) and
  structured metadata (e.g. `summary` and args schemas for docs and validation).
- Tasks aren't just a script on the filesystem, they can be composed and inspected in code.
  Task modules do not have any side effects when imported,
  while Node scripts just execute when imported -
  their primary purpose is to cause side effects, and they're limited to the filesystem API.
  This is useful in many cases - for example `gro check --help`
  inspects the args schema and other metadata to print help to the console,
  and `gro task` prints the `summary` property of each task it lists.
  There's lots more to explore here, like task composition
  and improved DX with new capabilities.
- Tasks support CLI args that are validated and typesafe
  via colocated fuz_schema schemas with minimal boilerplate.
- Tasks are forwarded CLI args when called via `invoke_task` in other tasks,
  so running `gro check -- gro test --a b` passes `{a: 'b'}` automatically to the `test` task.
- Resolution is explicit, with no search:
  - A name means one of Gro's builtins and nothing else,
    so `gro test` and a builtin's `invoke_task('test')` mean the same task in every project.
  - A path means exactly one task file, relative to the project root or absolute,
    so `gro task src/lib/foo.task.ts` names the file it runs,
    and a project task is displayed and its forwarded args keyed by that path.

## :turtle:<sub>:turtle:</sub><sub><sub>:turtle:</sub></sub>

Gro's task runner has many inspirations:

- [mgutz/task](https://github.com/mgutz/task)
- [Gulp](https://github.com/gulpjs/gulp)
- [@mgutz](https://github.com/mgutz)' [Projmate](https://github.com/projmate/projmate-core)
- [Grunt](https://github.com/gruntjs/grunt)
- [npm scripts](https://docs.npmjs.com/v8/using-npm/scripts)
