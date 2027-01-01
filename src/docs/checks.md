# checks

> Running a project's checks in gro's kernel box: what the project installs, what each command writes,
> the walls met first, and the flag for each

```bash
gro check # typecheck, run the tests, and check generated files and formatting
gro test --allow-run-write=vitest:src -- -u # let Vitest update the snapshots under src/
```

gro runs `check`, `test`, `typecheck`, `lint`, `gen`, `format`, and `sync` itself, from Gro's code embedded in the binary.
Each runs in a kernel [box](box.md), and each tool it starts runs in a narrower box of its own.
Options that build or install are the exception: they move the command to the Node gro ([below](#what-it-doesnt-hold)).

This page goes from the [quickstart](quickstart.md) to a project's own checks.
For more, see [the box's rules](box.md#what-a-commands-box-admits), [a command's rules](task.md#a-command-on-gro),
and [which commands gro runs itself](status.md#gros-commands).

## What the project installs

- **Gro's peer dependencies** that its embedded code imports, like `@fuzdev/fuz_util` and `@fuzdev/fuz_schema`, in the ranges Gro declares.
  npm installs them beside `@fuzdev/gro`.
- **`@fuzdev/gro`**, at the version `gro --version` prints, or not at all.
  - With another version installed, a command is refused, exit 2.
    `GRO_FALLBACK=all` runs the project's own Node gro instead, unconfined.
  - With none installed, commands still run on gro, but the typecheck finds no Gro types.
    A command gro leaves to the Node gro, like `dev` or a task the policy file doesn't list, is refused, exit 2, with none to run.
- **The tools its commands run**, each declared and installed: `typescript` or `svelte-check` for `typecheck`, Vitest for `test`, and ESLint for `lint`.
  See [when each step runs](task.md#wrap-one-of-gros-builtin-tasks) and [Vitest's rule](test.md#when-vitest-isnt-declared).
- **A real `node` first on `PATH`**, for a command that may start an installed Node tool:
  one of those, or `svelte-kit`, which `gen` and `sync` may start.
  A script there, like an asdf or nodenv shim, is refused before anything runs, exit 2.
  `--allow-run-in=` naming a directory that holds the script lifts the refusal.
- **Linux 6.12 or later with Landlock on**, since the box needs Landlock's sixth ABI.
  Without it, or under a seccomp filter that refuses Landlock's calls, a command is refused, exit 2.
  `GRO_FALLBACK=all` runs it on the Node gro instead, unconfined.

## What a command reads and writes

Every command reads the whole project, `.env*` and `.git` included.
It reads little under your home directory ([box](box.md#what-a-commands-box-admits) lists what).

A command that may start a program has a network of its own, with only a loopback interface.
A test that binds and connects to `127.0.0.1` passes, and no program the command starts reaches anything outside the run.
A command that starts none, like `format`, opens no internet socket at all.
Where the machine restricts user namespaces, no command has a loopback ([below](#where-user-namespaces-are-restricted)).

| command | what it writes in the project |
| --- | --- |
| `check`, `test`, `typecheck`, `lint`, `gen --check` | only its tools' own [tool directories](glossary.md#tool-directory), like `.svelte-kit` and `node_modules/.vite/vitest` |
| `format --check` | nothing |
| `format` | the project's top-level entries, but those below |
| `gen`, `sync` | the same entries, and the tool directories |

A command that writes the top-level entries leaves these out:

- `.git`, `node_modules`, and every other dot-entry, except the tool directories in them under `gen` and `sync`
- symlinks and hard-linked files
- the policy file, `gro.policy.json`
- an entry that wasn't there as the run started

A plain `gro check` runs `gen` and `format` with `--check`, so it writes no source.
Before any JS runs, it diffs the [policy file](authority.md#in-gro-check) against what the project's config, genfiles, and listed tasks reach.

## The walls met first

A grant flag widens the box for one run. It goes right after the command word, before any other arg.

- **A test that reaches a database or a server on the host** fails, its connection refused or its network unreachable.
  No flag widens a tool's network past the run's own loopback, `--allow-net=` included.
  Run that suite on the Node gro, `node_modules/.bin/gro test`, which confines nothing.
- **A tool that writes to the sources**, like a test updating its snapshots or `eslint --fix`, fails with `EROFS` ("Read-only file system").
  It fails with `EACCES` instead where the run itself writes the place, or where user namespaces are restricted.
  `--allow-run-write=<program>:<dirs>` lets that one tool write there, like `gro test --allow-run-write=vitest:src -- -u`.
- **A tool with a config or cache under the home directory** can't read it, so the tool fails with `EACCES` or runs as though it has none.
  `--allow-read=<dir>` makes the directory readable.
- **A package linked into `node_modules` from outside the project**, like a sibling checkout, refuses the run, exit 2,
  until this machine trusts that directory.
  Run `gro trust` in the project's root to trust it ([box](box.md#machine-trust)).
- **A `node_modules` that's a symlink to another checkout's** is followed, once this machine trusts that directory too.
  A git worktree that links its own main checkout's `node_modules` needs no trust for it.
  The tools write nothing there by default: a `note:` line gives the command again with the flags that let each tool write its directories there
  ([box](box.md#a-linked-node_modules)).
- **A genfile that makes a new top-level entry** is refused, since the box holds a rule for each entry the project had as the run started.
  Make the entry before the run.
- **A config or genfile that imports a Node built-in** fails to load, since gro has no Node compat.
  Use Gro's [host modules](host_modules.md) for files, the environment, and the network, like `@fuzdev/gro/fs.ts`.
  Reading a variable the command isn't granted takes `--allow-env=<names>`, and fetching takes `--allow-net=<hosts>`.
- **A config or genfile that imports a package with no `exports`, or one that's CommonJS**, like `typescript`, fails to load.
  So does one that imports Gro's `library_load.ts`, as a library's API docs genfile does.
  The error names the Node gro, which loads them ([differences](task.md#differences-from-the-node-gro)).
- **A project task** runs on gro only when the policy file lists it ([its tasks](authority.md#its-tasks)).
  One it doesn't list runs on the Node gro, unconfined, after a `note:` line.

### Where user namespaces are restricted

Ubuntu restricts user namespaces by default. On a machine that does:

- The box has no loopback, so a test that binds `127.0.0.1` fails.
- Nothing holds the mode and times of files the run doesn't write.
- The tools can read the command line of every process you can see.
- `--allow-net=` is refused for a command that may start a program, exit 2.

A command that may start a program prints a `note:` line that says the first three.
One that starts none, like `format`, prints nothing ([box](box.md#namespaces)).

On Ubuntu, an AppArmor profile can allow them to gro's binary ([box](box.md#an-apparmor-profile-for-gro)).

## When a command fails in the box

A tool that meets a wall fails with the kernel's own error, `EROFS`, `EACCES`, `EXDEV`, `EPERM`, or `ENOSYS`,
or finds no network (`ENETUNREACH`, or `EAI_AGAIN` for a host name).

When a run fails after a tool it started did, it ends with a `note:` line.
The note names the box's network, what each tool may write, and the flags that widen it.
It can't tell a wall from the tool's own failure, so it says the failure may be the tool's own
([box](box.md#when-a-command-hits-a-wall)).

What no flag reaches runs on the Node gro, which confines nothing:
`node_modules/.bin/gro <command>`, or `./dist/src/gro.js <command>` in Gro's own checkout.

## What it doesn't hold

- Every process in the box can read `.env*` files and any other secret kept in the tree.
- svelte-kit, Vitest, ESLint, svelte-check, and tsc are passed the run's whole environment.
  `git`, which `check` may start, gets a small base set and the variables its grant names ([box](box.md#the-environment)).
- What a command writes, a tool directory included, is code a later unconfined command may run ([authority](authority.md#the-time-shifted-write)).
- `dev`, `build`, `check --build`, and a command that installs run on the Node gro, which confines nothing ([status](status.md#gros-commands)).

[What the first release is for](authority.md#what-the-first-release-is-for) has the whole list.
