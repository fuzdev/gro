# gro <img src="static/logo.svg" alt="a pixelated green oak acorn with a glint of sun" width="32" height="32">

[<img src="static/logo.svg" alt="a pixelated green oak acorn with a glint of sun" align="right" width="192" height="192">](https://gro.fuz.dev/)

> security-first JS runtime and toolchain on V8 🌰 generate, run, optimize

> ⚠️ **Experimental.** Gro is a dev tool, not for production use, and its Rust
> runtime is an in-progress design.

> ⚠️ The TypeScript tool [doesn't support Windows](https://github.com/fuzdev/gro/issues/319) because its spawn host module runs only ELF, Mach-O, and `#!` programs, not a Windows `.exe`, `.bat`, or `.cmd`;
> the Rust [runtime](/src/docs/runtime.md) will.

Today, Gro is a task runner and toolkit
extending [SvelteKit](https://github.com/sveltejs/kit)
and [Vite](https://github.com/vitejs/vite)
for making web frontends and libraries with TypeScript.
It runs on Node and is a dev tool, not for production use.

[`npm i -D @fuzdev/gro`](https://www.npmjs.com/package/@fuzdev/gro)

Gro is also becoming its own JS runtime,
a Rust binary on V8 with granular control over what your dependencies and agents can reach.
As designed, a run is confined by default: code reaches only what its imports declare,
reads of the project's own files without asking, and the network, processes, and anything outside the project
only once accepted in a small policy file you review like a lockfile,
so changing capabilities is a diff, and the runtime is designed to enforce it.
A hermetic run is also confined but strictly deterministic, with its clock and randomness fixed or denied,
so it's designed to replay and cache;
an unconfined run (`-A`) is the escape hatch when you need it.
The runtime grew out of the loader Gro already uses to run tasks, config, and codegen,
and makes a clean break from Node toward web standards.
Its model, authority by import with nothing ambient, is why it's a new runtime and not Deno with other defaults.
It's an in-progress design. Built so far: a kernel box for `gro eval`, and the run's kernel box, which every command of Gro's that gro runs itself and every `gro run` but `-A` start in, refused by default where the box can't go up
(the project read-only but for the write roots, each program in a narrower box of its own),
and the link-time grant check of `gro run` and a command of Gro's,
with a [policy file](/src/docs/authority.md#the-policy-file) that so far accepts a package the grants that scope nothing and `fs`.
To try it, start with the [quickstart](/src/docs/quickstart.md),
and see [the runtime docs](/src/docs/runtime.md) for why it exists, the model in a page, the design, and the roadmap;
feedback is welcome in [discussions](https://github.com/fuzdev/gro/discussions).

The Node tool includes:

- a [task runner](/src/docs/task.md) that runs its [builtin tasks](/src/docs/tasks.md) by name
  and a project's `*.task.ts` modules by path, composed in plain TypeScript
- [dev](/src/docs/dev.md), [build](/src/docs/build.md), [test](/src/docs/test.md),
  [deploy](/src/docs/deploy.md), and [publish](/src/docs/publish.md) workflows
  for SvelteKit apps and library packages,
  deferring to SvelteKit and Vite for the frontend and
  [`@sveltejs/package`](https://svelte.dev/docs/kit/packaging) for the library
- a [Node loader](/src/lib/loader.ts) with a [register hook](/src/lib/register.ts)
  that runs TypeScript, JSON, and SSR'd Svelte files directly (`gro run a.ts`),
  with best-effort shims for [SvelteKit's `$app` modules](https://kit.svelte.dev/docs/modules)
  in tasks and tests
- [plugins](/src/docs/plugin.md) for SvelteKit
  and other build processes, configured in an optional [`gro.config.ts`](/src/docs/config.md)
  (see [the default config](https://github.com/fuzdev/gro/blob/main/src/lib/gro.config.default.ts),
  [`fuz_template`](https://github.com/fuzdev/fuz_template) for a simple starter, and
  [`fuz_repos`](https://github.com/fuzdev/fuz_repos) for custom tasks)
- codegen by convention with [`gen`](/src/docs/gen.md)
- [testing](/src/docs/test.md) with [`vitest`](https://github.com/vitest-dev/vitest),
  linting with [ESLint](https://github.com/eslint/eslint)
  (I also maintain [`@ryanatkn/eslint-config`](https://github.com/ryanatkn/eslint-config)),
  and formatting with [`tsv`](https://github.com/fuzdev/tsv)
- its modules exported from `src/lib`, except those under `internal/`,
  and [Changesets](https://github.com/changesets/changesets) for versioning and changelogs

Gro is part of the [Fuz stack](https://www.fuz.dev/stack)
([intro post](https://www.fuz.dev/blog/1-fuz-is-a-free-software-stack-for-human-agency), [@fuzdev](https://github.com/fuzdev)).

AI disclosure: much of this codebase is LLM-generated with uneven human review.

## Docs

- developing web frontends and libraries
  - [config](/src/docs/config.md)
  - [dev](/src/docs/dev.md)
  - [build](/src/docs/build.md) for production
  - [deploy](/src/docs/deploy.md) to a branch, like for GitHub pages
  - [publish](/src/docs/publish.md) to npm
  - API reference at [/docs/api](https://gro.fuz.dev/docs/api)
- [`Task`](/src/docs/task.md) runner
  - builtin [tasks](/src/docs/tasks.md) list
- [testing](/src/docs/test.md) with [`vitest`](https://github.com/vitest-dev/vitest)
- [`gen`](/src/docs/gen.md) code generation
- the experimental [runtime](/src/docs/runtime.md), its [quickstart](/src/docs/quickstart.md), what its [`gro run`](/src/docs/run.md), [`gro eval`](/src/docs/eval.md),
  and [commands of Gro's](/src/docs/runtime.md#gros-workflow-on-the-runtime) do today,
  its [security model](/src/docs/authority.md) and the [box](/src/docs/box.md) under it,
  how it [resolves modules](/src/docs/resolver.md) and [strips types](/src/docs/typescript.md),
  and how it [compares](/src/docs/comparison.md) to Node, Deno, and Bun
- full [docs index](/src/docs#readme)

## Install

> depends on node >=24.14

Typical usage installs [@fuzdev/gro](https://www.npmjs.com/package/@fuzdev/gro)
as a dev dependency:

```bash
npm i -D @fuzdev/gro
npx @fuzdev/gro # note the package is namespaced, don't install `gro`
```

It's handy to install globally too:

```bash
npm i -g @fuzdev/gro
gro
```

## Usage

Gro has a task runner that runs TypeScript modules with the `.task.` subextension
in-process with explicit composition.
Builtins run by name and project tasks by path.
Running `gro` with no args prints the builtins and usage:

```bash
gro # prints the builtins - a global Node gro defers to the project's installed Gro
```

```
[gro]

18 builtin tasks:

build      build the project
changeset  call changeset with gro patterns
check      check that everything is ready to commit
clean      remove build files, and optionally prune git branches
commit     commit every tracked change and push the current branch, setting its upstream
deploy     deploy to a branch
dev        start SvelteKit and other dev plugins
format     format source files
gen        run code generation scripts
lint       run eslint
publish    bump version, publish to the configured registry, and git push
reinstall  refreshes package-lock.json with the latest and cleanest deps
release    publish and deploy
run        execute a file with the loader, like `node` but works for TypeScript
sync       optionally install packages, sync SvelteKit, update `package.json`, and run `gro gen`
test       run tests with vitest
typecheck  run svelte-check or tsc on the project without emitting any files
upgrade    upgrade deps

Run a builtin:        gro [name]
View its help:        gro [name] --help
Run a project task:   gro task [path/to/file.task.ts]
List project tasks:   gro task [dir], defaults to src/
```

A name always means a builtin, so a project task never shadows one,
and a path names exactly one task file, with nothing searched for:

```bash
gro check # runs the builtin `check`
gro check --help # displays docs for the task and its args, works for every task
gro task # lists the project's tasks under `src/`
gro task src/lib/some/ # lists the tasks under `src/lib/some/`
gro task src/lib/some/file.task.ts # runs that task file
```

Gro can also run non-task TypeScript files directly
with [the `gro run` task](/src/lib/run.task.ts) or [register hook](/src/lib/register.ts):

```bash
gro run foo.ts --any args # everything after the path goes to the script verbatim
node --import @fuzdev/gro/register.js foo.ts
```

Or programmatically:

```js
// myfile.js
import { registerHooks } from "node:module";
import { resolve, load } from "@fuzdev/gro/loader.ts";
registerHooks({ resolve, load });
await import("./foo.ts");
```

The hooks cover only the thread that registers them, so the loader's worker,
which reads the Vite config and imports `src/env.ts`, runs without them;
prefer `--import @fuzdev/gro/register.js` when the Vite config or `src/env.ts`
imports a module that needs the loader.

Gro has a number of builtin tasks that you can run with the CLI.
To learn more [see the task docs](/src/docs/task.md)
and [the generated task index](/src/docs/tasks.md).

```bash
gro dev # start developing in watch mode
gro dev -- vite --port 3003 # forward args by separating sections with --
```

```bash
gro build # build everything for production
```

[Testing](/src/docs/test.md) with [`vitest`](https://github.com/vitest-dev/vitest),
including shims for [SvelteKit modules](https://kit.svelte.dev/docs/modules):

```bash
gro test # run all tests for `*.test.ts` files with `vitest`
gro test filepattern1 some.test another.test
gro test optional_pattern -t "optional search string for test name"
gro test -- --forwarded_args 'to vitest' # verbatim, also `-- vitest --forwarded_args`
```

Check all the things:

```bash
gro check # does all of the following, writing no source:
# the install matches package.json and package-lock.json, else run `npm i`
# package.json's exports are current, else run `gro sync`
gro typecheck # svelte-check with tsc fallback
gro test # run tests
gro gen --check # ensure generated files are current
gro format --check # ensure everything is formatted
gro check --lint # also lints, as CI and `gro publish` do:
gro lint # eslint
```

For a usage example see [the `check.yml` CI config](.github/workflows/check.yml).

Formatting with [`tsv`](https://github.com/fuzdev/tsv):

```bash
gro format # format all of the source files using tsv
gro format --check # check that all source files are formatted
```

Codegen with [`gen`](/src/docs/gen.md):

```bash
gro gen # run codegen for all `*.gen.*` files
gro gen --check # error if any generated files are new or different
```

To deploy: (also see [`src/docs/deploy.md`](/src/docs/deploy.md))

```bash
gro deploy # build and push to the `deploy` branch
```

To publish: (also see [`src/docs/publish.md`](/src/docs/publish.md))

```bash
gro publish # flush changeset to changelog, bump version, publish to npm, and git push
```

More:

```bash
gro clean # delete all build artifacts from the filesystem
gro clean --sveltekit --nodemodules --git # also deletes dirs and prunes git branches
gro upgrade excluded-dep-1 excluded-dep-2 # npm updates to the latest everything
gro -v # print the Gro version
gro --version # on the Node gro the same; on gro, its own line with the commit and V8 version
```

For more see [the tasks index](/src/docs/tasks.md),
[the task feature docs](/src/docs/task.md), and [the docs index](/src/docs/README.md).

## Develop

```bash
npm ci # the locked dependencies: the binary's build embeds the code cache of the locked peers' files
npm run bootstrap # build `dist/`, this checkout's own Node gro - again after changes to `src/lib`
./dist/gro.js build # rebuilds `dist/`
./dist/gro.js test # make sure everything looks good - same as `npm test`
./dist/gro.js test some.test another.test

# use your development version of Gro locally in another project:
cd ../otherproject
npm link ../gro # from `otherproject/`
node_modules/.bin/gro check # the linked checkout; a `gro` on PATH may be the binary
(cd ../gro && ./dist/gro.js build) # on changes
```

The Rust runtime in `crates/` ([docs](/src/docs/runtime.md)) builds on x86_64 Linux.
Run `cargo xtask fetch-v8` before any plain cargo command, since every build links
the pinned V8 archive it downloads and verifies.
`cargo xtask build --release` builds the binary, `target/gro_snapshot/release/fgro`, with its startup snapshot
(the file is `fgro`, so it doesn't collide with a `gro` on `PATH`; it prints `gro`),
`target/gro_snapshot/release/fgro run file.ts` runs a module,
in a project `target/gro_snapshot/release/fgro check` runs a command of Gro's in its kernel box (a binary from a plain `cargo build`, with no snapshot, refuses one),
and `cargo xtask check` runs every gate, the Rust and JS halves together.
The snapshot build is reproducible: a clean checkout of one commit, with the same toolchain (Rust's, and the system's C compiler and C library) and cargo home (whose registry paths the binary names), builds the same binary, byte for byte, from any path.
The binary embeds the commit, so a dirty tree (a changed file, or an untracked one git doesn't ignore) builds other bytes, and so does one git can't read as its own checkout (outside git, or a copy inside another repo), which embeds none.

## Credits 🐢<sub>🐢</sub><sub><sub>🐢</sub></sub>

Gro builds on
[TypeScript](https://github.com/microsoft/TypeScript) ∙
[Svelte](https://github.com/sveltejs/svelte) ∙
[SvelteKit](https://github.com/sveltejs/kit) ∙
[Vite](https://github.com/vitejs/vite) ∙
[Vitest](https://github.com/vitest-dev/vitest) ∙
[chokidar](https://github.com/paulmillr/chokidar) ∙
[@fuzdev/fuz_util](https://github.com/fuzdev/fuz_util) ∙
[@fuzdev/fuz_schema](https://github.com/fuzdev/fuz_schema) ∙
[ESLint](https://github.com/eslint/eslint) ∙
[tsv](https://github.com/fuzdev/tsv) ∙
[svelte-check](https://github.com/sveltejs/language-tools/tree/master/packages/svelte-check) &
[more](package.json)

## Contributing

[fuz.dev/contributing](https://www.fuz.dev/contributing)

## License [🐦](https://wikipedia.org/wiki/Free_and_open-source_software)

[0BSD](LICENSE)
