# checks

> Running a project's checks in gro's kernel box: what the project installs, what each command writes,
> the walls met first, and the flag for each

`gro check`, `test`, `typecheck`, `lint`, `gen`, `format`, and `sync` run from Gro's code embedded in the binary,
in a kernel [box](box.md), each tool they start in a narrower box of its own.
This page is the short path from the [quickstart](quickstart.md) to a project's own checks.
[box](box.md#what-a-commands-box-admits) has every rule of the box, [task](task.md#a-command-on-gro) a command's rules,
and [status](status.md#gros-commands) which commands gro runs itself.

## What the project installs

- Gro's peer dependencies that its embedded code imports, like `@fuzdev/fuz_util` and `@fuzdev/fuz_schema`, in their ranges,
  which npm installs beside `@fuzdev/gro`.
- `@fuzdev/gro` itself at the binary's exact version, the one `gro --version` prints.
  A project that installed another version is refused, exit 2, unless `GRO_FALLBACK=all`, which runs the project's own Node gro, unconfined.
  A project that installed none still runs its commands on gro, and its typecheck then finds no Gro types,
  while a command gro leaves to the Node gro, like `dev` or a task the policy file doesn't list, is refused, exit 2, with none to run.
- The tools its commands run, each declared and installed: `typescript` or `svelte-check` for `typecheck`, Vitest for `test`, ESLint for `lint`
  ([task](task.md#wrap-one-of-gros-builtin-tasks) has when each step runs, [test](test.md#when-vitest-isnt-declared) Vitest's rule).
- A real `node` first on `PATH`. A script there, like an asdf or nodenv shim, is refused before anything runs, exit 2,
  unless `--allow-run-in=` names a directory that holds it.
- Landlock at its sixth ABI, which is Linux 6.12 or later with Landlock on.
  Without it, or under a seccomp filter that refuses its calls, a command is refused, exit 2, unless `GRO_FALLBACK=all`, which runs it on the Node gro.

## What a command reads and writes

Every command reads the whole project, `.env*` and `.git` included, and little under the home directory
([box](box.md#what-a-commands-box-admits) lists what).
A command that may start a program has the run's own loopback for its network, so a test that binds and connects to `127.0.0.1` passes and nothing outside the run is reached;
one that starts none, like `format`, opens no internet socket at all.

| command | what it writes in the project |
| --- | --- |
| `check`, `test`, `typecheck`, `lint`, `gen --check` | only its tools' own [tool directories](glossary.md#tool-directory), like `.svelte-kit` and `node_modules/.vite/vitest` |
| `format --check` | nothing |
| `gen`, `format`, `sync` | each top-level entry the project had as the run started, but `.git`, `node_modules`, the other dot-entries, symlinks, hard-linked files, and the policy file, and under `gen` and `sync` the tool directories |

A plain `gro check` runs `gen` and `format` with `--check`, so it writes no source.
Before any JS runs it diffs the [policy file](authority.md#in-gro-check) against what the project's config, genfiles, and listed tasks reach.

## The walls met first

Grant flags go right after the command word, before any other arg, and widen the box for one run.

- **A test that reaches a database or a server on the host** fails, its connection refused or its network unreachable.
  Nothing widens a tool's network past the run's own loopback, `--allow-net=` included, so that suite runs on the Node gro, `node_modules/.bin/gro test`, which confines nothing.
- **A tool's own write to the sources**, like a test updating its snapshots or `eslint --fix`, fails with `EROFS` ("Read-only file system"), or `EACCES` where the run writes the place or user namespaces are restricted.
  It takes `--allow-run-write=<program>:<dirs>`, like `gro test --allow-run-write=vitest:src -- -u`, which lets that one tool write there.
- **A tool's config or cache under the home directory** is unreadable, so the tool fails with `EACCES` or runs as though it has none.
  It takes `--allow-read=<dir>`.
- **A package linked into `node_modules` from outside the project**, like a sibling checkout, refuses the run, exit 2,
  until this machine trusts that directory, with `gro trust` in the project's root ([box](box.md#machine-trust)).
- **A `node_modules` that's a symlink to another checkout's**, as a worktree makes, is followed, with a `note:` line
  that gives the command again with the flags that let each tool write its directories there ([box](box.md#a-linked-node_modules)).
- **A genfile that makes a new top-level entry** is refused, since the box holds a rule for each entry the project had as the run started.
  Make the entry before the run.
- **A config or genfile that imports a Node built-in** fails to load, since gro has no Node compat:
  it reaches files, the environment, and the network through Gro's [host modules](host_modules.md), like `@fuzdev/gro/fs.ts`.
  One that fetches takes `--allow-net=<hosts>`.
- **A genfile or config that imports Gro's `library_load.ts`**, like a library's API docs genfile, or a package with no `exports` or one that's CommonJS, like `typescript`,
  fails to load, the error naming the Node gro ([differences](task.md#differences-from-the-node-gro)).
- **A project task** runs on gro only when the policy file lists it ([its tasks](authority.md#its-tasks)).
  One it doesn't list runs on the Node gro, unconfined, after a `note:` line.

Where user namespaces are restricted, as on Ubuntu by default, the box has no loopback either, doesn't hold the mode and times of files the run doesn't write, and leaves the command line of every process you can see readable to the tools,
and a `note:` line says so, naming a test that binds `127.0.0.1` ([box](box.md#namespaces)).

## When a command fails in the box

A tool that meets a wall fails with the kernel's own error, `EROFS`, `EACCES`, `EXDEV`, `EPERM`, or `ENOSYS`,
or finds no network (`ENETUNREACH`, or `EAI_AGAIN` for a host name).
When a run fails after a tool it started did, it ends with a `note:` line naming the box's network, what each tool may write, and the flags that widen it.
The note can't tell a wall from the tool's own failure, so it says the failure may be the tool's own
([box](box.md#when-a-command-hits-a-wall)).
What no flag reaches runs on the Node gro, `node_modules/.bin/gro <command>`, or `./dist/src/gro.js <command>` in Gro's own checkout, which confines nothing.

## What it doesn't hold

- `.env*` files and any other secret kept in the tree are readable to every process in the box,
  and the tools are passed the run's whole environment.
- What a command writes, a tool directory included, is code a later unconfined command may run ([authority](authority.md#the-time-shifted-write)).
- `dev`, `build`, `check --build`, and a command that installs run on the Node gro, which confines nothing ([status](status.md#gros-commands)).

[What the first release is for](authority.md#what-the-first-release-is-for) has the whole list.
