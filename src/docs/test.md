# test

Gro integrates [`Vitest`](https://vitest.dev/) for tests:

```bash
gro test # run all tests with Gro's default `.test.` pattern
gro test thing.test somedir test/a.b # run tests matching patterns
gro test -- --watch --bail 1 # forward args to Vitest verbatim
gro check -- vitest --bail 1 # forward to Vitest from a task that invokes `test`
```

The first section after a `--` goes to Vitest, unless it starts with `gro` or `vitest`,
only when the CLI invoked `gro test` itself or a task invoking it passes it as `implicit_rest_args`, and only up to the next `--`;
a `-- vitest` section reaches Vitest wherever `test` is invoked.
See [task args forwarding](./task.md#task-args-forwarding).

> Running `gro test [...args]` calls Vitest
> inside Gro's normal [task context](./task.md).
> Vitest has native TypeScript support and excellent performance.

> Where it's going: Vitest stays until the [runtime](runtime.md) ships its own test runner near the Node exit,
> running meanwhile as a subprocess, on gro in a kernel box of its own ([box](box.md#a-box-for-each-tool)).

On gro a test reaches no network but the run's own loopback, so one that connects to a service on the host, like a database, fails,
and Vitest writes only its own directories, so a test that writes a file in the project, like a fixture it regenerates, takes `--allow-run-write=vitest:<dir>`
or the project's Node gro ([box](box.md#what-a-commands-box-admits)).

Like other tasks, use `--help` to see the args info:

```bash
gro test --help
```

outputs:

```
gro test: run tests with vitest

[...args]          Array<string>      ['.test.']              file patterns to filter tests
dir                string             '/path/to/project/src/' directory to search for tests
fail_without_tests boolean            false                   opt out of `passWithNoTests`
t                  string | undefined undefined               search pattern for test names, same as vitest -t and --testNamePattern
no-sync            boolean            false                   opt out of syncing SvelteKit before the tests
```

[`gro test`](../lib/test.task.ts) runs all `*.test.ts`
files under your project's `src/` by default, using the pattern `".test."`.
So to add a new test, create a new file:

```ts
// by convention, create `src/test/thing.test.ts`
// to test `src/lib/thing.ts`
import {test, expect} from 'vitest';

import {thing} from '#lib/thing.ts';

test('the thing', async () => {
	expect(thing).toEqual({expected: true});
});
```

See [the Vitest docs](https://vitest.dev/) for more.

When Vitest fails, `gro test` exits with Vitest's exit code, like `1` for a failing test
or `130` for a watch mode quit with Ctrl-C, which Vitest reads from the terminal itself,
and for Vitest killed by a signal, `128` plus the signal's number, like a shell
([task](./task.md#throwing-errors)).

Gro supports Vitest 5, the range `^5` of its `vitest` peer dependency.

## SvelteKit's files, synced first

In a SvelteKit project `gro test` runs `svelte-kit sync` before Vitest, as `gro typecheck` does,
and `gro check` turns that off with `--no-sync` once its typecheck has synced.
SvelteKit's plugin in Vitest then finds the tsconfig and types it generates in `node_modules/$app` current,
so Vitest writes nothing in `node_modules/$app`, which on gro no tool's box but `svelte-kit`'s writes, short of an `--allow-run-write=` that covers it ([box](box.md#what-a-commands-box-admits)).
`gro test --no-sync` skips the sync, so on gro Vitest is refused where it would have to write `$app`:
on a tree never synced, or whose tsconfig there is stale, the tests fail to start,
and where only the route types there are stale, Vitest prints one EACCES line and the tests run.

## Vitest's module cache

Vitest 5 keeps transformed modules between runs in its module cache, `fsModuleCache`, on by default,
in the workspace root's `node_modules/.vitest-cache` unless told otherwise.
It runs a cached module's code as read until the module's source, the config, or the lockfile changes,
so code a test wrote into the cache runs in the next Vitest run that reads it.

On gro, `gro test` and `gro check` keep the cache in `node_modules/.vite/vitest/boxed-module-cache`.
No other tool's box writes there unless an `--allow-run-write=` covers it, and Gro's own code does only under a write flag that covers it, like `--allow-write=.`,
or in a task the policy file lists with `test` and `gen` or `format` ([box](box.md#what-a-commands-box-admits)).
`gro test` and `gro check` turn the cache off instead, with `--fsModuleCache=false`, as the Node gro always does, when

- `--allow-read=`, `--allow-run-in=`, or `--allow-run-write=vitest:` widens Vitest's box
- `--allow-run=` names a program the command doesn't already start by that name: its own Vitest is `node_modules/.bin/vitest`, so `--allow-run=vitest` counts
- `node_modules` is a link

Code a test writes into that cache runs in every later `gro test` or `gro check` on gro that reads it,
in Vitest's box, until the lockfile changes, even after the test is gone.
A run given one of those flags never reads it, so code planted there never gains that run's flags.
To clear it, `rm -r node_modules/.vite/vitest/boxed-module-cache`.

An unconfined Vitest pointed at that directory, by a flag or a config, would run what's there.
Turning the cache off isn't a protection either: on the Node gro a test can still write Vitest's default cache,
which a plain `vitest` run, like an editor's, would read.

To choose for yourself, forward a flag, in camel or kebab case:
`gro test -- --fsModuleCache`, or `--no-fs-module-cache` to turn it off.
In Vitest 5, `--fs-module-cache=false` turns the cache on.
A forwarded `fsModuleCachePath` replaces the path Gro names, and fails with `EACCES` where Vitest's box can't write.
The deprecated `--experimental.fsModuleCache=false` turns the cache off only where Gro passes a path;
where Gro passes `--fsModuleCache=false`, that overrides the deprecated flag.

## When Vitest isn't declared

Gro detects Vitest from the project's `dependencies` and `devDependencies`.
A `peerDependencies` entry doesn't count, as a package peered on Vitest is built to work with one,
the same rule as Gro's SvelteKit detection, and `gro lint` follows it for ESLint
([task](./task.md#wrap-one-of-gros-builtin-tasks)).

`gro test` fails when Vitest isn't declared, and when it's declared but not installed
in the project's `node_modules/.bin`, as a copy on `PATH` never runs in its place.

`gro check` runs its test step only when Vitest is declared or args are forwarded to the tests,
a `-- gro test` section or a nonempty `-- vitest` one.
Without either, the step is skipped with a log line, unless the project has test files,
and then `gro check` fails naming them, so a repo that loses its Vitest dependency can't pass without its tests.
A test file is one `gro test` would run with its defaults and Vitest's:
under `src/`, a file name matching Vitest's default `include`, a path below `src/` containing Gro's `.test.` pattern,
and no `node_modules` or `.git` directory on the way, even in a `build/` or `.`-prefixed directory.
Symlinks are followed as Vitest follows them, out of the project too, and a dangling one is skipped.
A search that fails, like a directory that can't be read or a symlink that loops on itself, fails `gro check`.
A custom Vitest config that narrows what runs can make `gro check` report files `gro test` wouldn't run;
`gro check --no-test` skips the step without looking.
