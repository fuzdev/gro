# Gro architecture reference

> security-first JS runtime and toolchain on V8 - today a task runner and toolkit
> extending SvelteKit, conventions over configuration, filesystem as API

Gro (`@fuzdev/gro`) is a dev tool for building TypeScript projects with
SvelteKit: a task runner, a Node loader for TypeScript and Svelte, codegen, a
plugin system, and integrations with Vite, Vitest, tsv, ESLint, and Changesets.
It's a **devDependency**, run at build time and never in production bundles.
Beside it, `crates/` holds Gro's own JS runtime, a Rust binary embedding V8.

Each system's doc owns its behavior, and each module's doc its internals, so
read those rather than expecting them here: [the docs' index](src/docs/README.md),
[task](src/docs/task.md), [gen](src/docs/gen.md), [plugin](src/docs/plugin.md),
[config](src/docs/config.md), [build](src/docs/build.md),
[the builtin tasks](src/docs/tasks.md), [host modules](src/docs/host_modules.md),
[the resolver](src/docs/resolver.md), and [the runtime](src/docs/runtime.md).

**The gate** is `cargo xtask check` ([Rust workspace](#rust-workspace)). Its last
step is `npm run check`, which doesn't check `crates/`, whose tests run the
`src/lib` the binary embeds. Both use the checkout's own build, `./dist/src/gro.js`,
so run `npm run bootstrap` first, and again after an edit under `src/lib`. Use
`./dist/src/gro.js` for `gen` and Gro's other tasks here too: a `gro` on `PATH` may
be the binary with another commit's Gro embedded. Neither check runs ESLint or
`gro build`; CI runs both.

## Rules an edit under `src/lib` can break

Tasks and the CLI:

- A name means a builtin, a path means a file, and nothing shadows a builtin.
- `gro_main.ts` is the CLI's body. `invoke.ts` is its Node root. On gro the
  entry gro generates is the root, and hands `binary_main.ts` what it opened.
- A builtin declares what it reaches in `task.grants` (`builtin_host.ts`) and
  takes it from its context's `host`, a guardrail and never a boundary.
  `gro gen` writes the grants into `src/builtin_grants.json`, which the binary
  reads. A builtin with no grants keeps its body in
  `internal/<name>_task_run.ts`, so reading its `Args` evaluates no Node-only code.
- Builtins load through the literal imports in the generated
  `gro_builtin_task_imports.ts`, never a path built from `import.meta.url`.
- Project files (tasks, genfiles, `gro.config.ts`) load through the
  `ImportModule` a root passes.
- Match errors with `is_task_error` and `is_reported_error`, never
  `instanceof`, which misses other copies of Gro.

Host modules and authority:

- Only roots import a granted host module (`fs.ts`, `spawn.ts`, `env.ts`, and the
  rest): `gro.ts`, `invoke.ts`, the bodies of builtins with no grants, project tasks,
  genfiles, and the rendered `$app/env/*` shims. Library code takes handles,
  strings, and records as parameters.
- Library and task code uses no `node:child_process` but in the spawn module
  (`spawn.ts` and `internal/spawn_children.ts`), and no
  `node:fs` but in the modules
  [host modules](src/docs/host_modules.md#in-gros-own-code) lists. It imports
  `./tsv.ts`, never `@fuzdev/tsv`, but for the loader's type strip.
- A path from outside (a CLI arg, config, a well-known path) becomes a handle
  through `FsPaths` (`fs_paths.ts`), built at a root with `create_fs_paths`.
  `is_protected_dir` guards every removal of such a path; a handle removes
  only beneath its root.
- A host module's emitted declarations name only ES types and the `WEB_TYPES` of
  `src/test/host_module_declarations.test.ts`.
- Print a host module's error with `format_error_detail`; its `message` is only
  `kind: target`. Escape text from outside with `escape_controls` or `print_path`.
- A new file in `src/lib` is sorted into `src/embed.json`, or
  `src/test/package_module_closure.test.ts` fails. An embedded module is 7-bit
  ASCII (write a glyph as a `\u` escape), reaches no `node:` builtin and no
  granted host module, and reads nothing of the process as it loads. It uses
  fuz_util's `posix_*` for paths, `internal/glob.ts` for globs, and `st` for color.

Loading and the rest:

- An import names the exact file, extension included. Nothing is probed, and
  `.js` never maps to `.ts`. The Node loader and the runtime's resolver share the rule.
- The Node loader does everything that needs the Svelte config on a worker
  thread, so it imports neither Vite nor `svelte/compiler` in the thread it runs
  in. The config is read only by resolving the project's Vite config
  (`svelte_config.ts`), from the options of its SvelteKit or Svelte plugin, never
  from `svelte.config.js`.
- In `git.ts`, what may prompt runs with `run` (or `out` with `stdin: 'inherit'`
  when its output is needed), a caller's ref name passes `assert_git_ref_name`,
  and an origin goes after `--end-of-options`, except in `git_pull`, which
  refuses one beginning with `-`.
- Gro's `.env` parser (`env_files.ts`) expands nothing and refuses ambiguous
  lines, so a value can read differently under Vite.
- After editing a genfile, a task's `summary` or `grants`, or anything a genfile
  reads, run `gro gen`; `gro check` fails on drift.
- Modules in `src/lib` are exported for reuse, except those under `internal/`.

## File conventions

- Task files: `*.task.ts` or `*.task.js`, run by path (`gro task` lists those under `src/`)
- Gen files: `*.gen.*` anywhere in `src/` (pattern: `.gen.` substring of the file name)
- Test files: `*.test.ts` under `src/` (run by Vitest)
- Config: `gro.config.ts` at project root
- Searches for tasks, genfiles, and files to format skip, at any depth, files and
  directories whose name begins with `.` or is `node_modules`, `build`, or `dist`
  (configurable via [`search_filters`](src/docs/config.md#search_filters))

## Rust workspace

The runtime is experimental, unpublished, and outside the npm package's `files`.
The built file is `fgro`, so a development build never collides with a `gro` on
`PATH`; it prints `gro`.

**Before editing anything under `crates/`, read
[crates/CLAUDE.md](crates/CLAUDE.md)**: the crates, the invariants that live in
the code, each naming its authority file, and the tests, reproducible-build, and
benchmark rules. This section holds what a session not editing `crates/` needs.

[src/docs/runtime.md](src/docs/runtime.md) is the hub; its index lists the
runtime docs. A new runtime doc joins the index, and a new term joins
[src/docs/glossary.md](src/docs/glossary.md).

**Vendored crates.** `vendor/` holds patched copies of published crates
(`deno_core` and `deno_web`), wired through `[patch.crates-io]` and outside the
workspace and its checks. [vendor/README.md](vendor/README.md) is the index
of every patch and the upgrade procedure; edit vendored code only as a
marked `// gro patch:` ([vendor/CLAUDE.md](vendor/CLAUDE.md)). `check-rust`
proves each tree is its published crate plus its patch, and
`cargo xtask vendor-patch <name>` regenerates a patch.

**V8 archive, fetch first.** Every cargo build links the prebuilt V8 static
library that `.cargo/config.toml` names and pins by SHA-256
(`crates/xtask/src/v8_archive.rs`). On a fresh checkout run
`cargo xtask fetch-v8` (or any xtask that builds) before plain cargo, which
fails on the missing file. `cargo xtask fetch-wpt` does the same for the
web-platform-tests that `gro_cli`'s `tests/wpt.rs` and `tests/net_helper/` run.
`.cargo/config.toml` also links with `-z pack-relative-relocs`,
`--icf=safe`, and `-O2`, lld's own level; `RUSTFLAGS` or
`CARGO_ENCODED_RUSTFLAGS` in the environment replaces its flags and drops
them all.

**Commands.** The toolchain is pinned in `rust-toolchain.toml`. Each
command's steps are its module's doc under `crates/xtask/src/` (`main.rs`
lists them).

- `cargo xtask check` - the one local gate: `check-rust`, `check-js` (the
  JS/TS under `crates/`, which `gro check` doesn't reach), then `gro check`
  on the checkout's own Node gro, `./dist/src/gro.js`, which `check` and
  `check-js` refuse when it's missing, unexecutable, stale, or would defer to a
  `node_modules/.bin/gro` (`crates/xtask/src/check.rs`'s module doc;
  `npm run bootstrap` builds it); CI runs `check-rust` as a job of its own and
  `check-js` in its Node job
- `cargo xtask build [--release | --profiling] [--verify]` - the snapshot
  `fgro`, at `<target>/gro_snapshot/<profile>/fgro`, with Gro's own code
  embedded and `package.json`'s version stamped, reading the files of Gro's
  peers whose code cache it embeds from `node_modules`, so a fresh checkout
  runs `npm ci` first; `--profiling` builds the
  `profiling` profile, release with symbols, line tables, and unwind tables,
  for profiling by hand, which `--verify` doesn't take; a plain `cargo build`
  makes an `fgro` with no snapshot that runs only from its build tree, can't
  `eval`, run a command of Gro's, or run `gro run` in its box (`gro run` runs
  in no box under `GRO_FALLBACK=all`), and names Cargo's `0.0.0`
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
doc-only change is outside it, and so is a change to `src/lib` alone, whose
embedded modules the next A/B prices. The A/B runs alone, with nothing else loading
the machine, and records nothing. A user instruction move past 2% needs a
written reason in review, and so does a large kernel move, which the table
prints beside it unflagged (`n/a` where perf can't count the kernel for this
user). The suites read the checkouts beside gro's: `../corpora`, `../zap`, and
`../fuz_forge`. What each suite prices and how the base is built is in
[crates/CLAUDE.md](crates/CLAUDE.md#benchmarks).
