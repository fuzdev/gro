# status

> What gro, the runtime, has built and what it hasn't: the one table the runtime's docs point at

> <sub>[gro](/../..) / [docs](./) / status.md</sub>

Each row names the docs that own it. [runtime](runtime.md) is the hub, with the design and the roadmap.
The rows are kept in [`src/runtime_status.json`](../runtime_status.json).

- **built**: in gro today
- **in part**: built for what the row names, the rest designed
- **designed**: in the public design, not built
- **planned**: a roadmap milestone with no public design yet
- **later**: wanted, not scheduled

## Verbs

| | state | docs |
| --- | --- | --- |
| `gro run <file>`, a JS or TypeScript module from disk, in the run's kernel box | built | [run](run.md), [box](box.md#gro-run) |
| `gro eval <module>`, one module to JSON, jitless, with the clock and randomness denied, in a box of its own | built | [eval](eval.md) |
| `gro <command>` for the check commands, from Gro's code embedded in the binary, in the run's kernel box | built | [task](task.md#a-command-on-gro), [status](status.md#gros-commands) |
| `publish`, `deploy`, `commit`, and `changeset` as named unconfined phases | designed | [runtime](runtime.md#gros-workflow-on-the-runtime) |
| `gro policy`, which diffs and lists the policy file | built | [authority](authority.md#listing-it) |
| `gro trust` and `gro untrust`, this machine's trust of directories outside a project | built | [box](box.md#machine-trust) |
| hermetic runs past `gro eval`, like gen files that replay and cache | designed | [authority](authority.md#run-kinds) |

## Grants

| | state | docs |
| --- | --- | --- |
| the link-time grant check, by origin, over the builtin modules | built | [authority](authority.md#how-grants-are-proposed-and-accepted) |
| the grant flags `--allow-env=`, `--allow-read=`, `--allow-write=`, `--allow-temp`, `--allow-net=`, `--allow-run=`, `--allow-run-in=`, `--allow-run-env=`, `--allow-run-write=`, and `-A` | built | [run](run.md#usage) |
| the grant flags of the host modules to come | designed | [authority](authority.md#how-grants-are-proposed-and-accepted) |
| a refusal that fails the run, caught or not: an `import()` refused by a rule, or a call that `env`, `fs`, `spawn`, or `net` refuses `not_granted`, except one a server's answer brought | built | [run](run.md#errors-and-exit-codes) |
| a child's `net`, HTTP over loopback to the servers a run starts, in a run with a network of its own or under `-A`. It needs no grant past the one that started the child | built | [spawn](spawn.md#a-childs-net) |
| the policy file's `packages`, accepting `args`, `exit`, `stdin`, `stdout`, `stderr`, `fs`, and `net` for a package | built | [authority](authority.md#the-policy-file) |
| the policy file's `packages`, accepting `env` and `spawn` for a package | designed | [authority](authority.md#the-policy-file) |
| the policy file's `tasks`, the project tasks `gro task <path>` runs on gro, each with the builtins it may invoke | built | [authority](authority.md#its-tasks) |
| the policy diff in `gro check`, failing on a need the file could accept | built | [authority](authority.md#in-gro-check) |
| a command that writes a package's entry, and a task's grants inferred from its graph | designed | [authority](authority.md#the-policy-file), [runtime](runtime.md#gros-workflow-on-the-runtime) |
| a task's and a script's own grants in the policy file, and this machine's acceptance of what reaches past the project's box | designed | [authority](authority.md#secure-by-default) |
| the deny overlays: the runtime's own `fs` refusing `.env*`, credential files, and writes under `.git` and `node_modules` | designed | [authority](authority.md#secure-by-default) |
| the access manifest, a record of what a run reached | designed | [glossary](glossary.md#access-manifest) |

## The kernel box

| | state | docs |
| --- | --- | --- |
| `gro eval`'s box, read-only to its project, with no network, writes, or new processes | built | [eval](eval.md#the-box) |
| the run's box, for every command of Gro's that gro runs and every `gro run` but `-A` | built | [box](box.md#what-a-commands-box-admits), [box](box.md#gro-run) |
| a narrower box for each program a run starts | built | [box](box.md#a-box-for-each-tool) |
| the run's own network: a namespace with only loopback for a run that may start a program, where user namespaces allow one. Any other run has no internet socket at all | built | [box](box.md#namespaces) |
| the run's own mounts, where user namespaces allow them: read-only except where the run writes, and holding the mode and times of the files it doesn't write | built | [box](box.md#the-runs-mounts) |
| the run's own process list, where the machine allows one, for a run that may start a program or is granted `/proc`: its `/proc` shows no process outside the run | built | [box](box.md#the-runs-process-list) |
| machine trust of the directories outside a project its box reads | built | [box](box.md#machine-trust) |
| caps on a run's heap, time, and output | designed | [box](box.md#designed) |
| the terminal of a run in its box: nothing in the run injects input into it or sets it exclusive. Nothing changes the mode or times of its file either, where the run has mounts of its own and gro could open the terminal again on them | built | [box](box.md#seccomp), [box](box.md#the-runs-mounts) |
| a run's console output to a terminal: its control characters escaped, but for color and style sequences | built | [box](box.md#the-terminal), [run](run.md#the-console) |
| the security gate: escape probes under every grant set, with the authority map as their oracle | in part | [runtime](runtime.md#the-runtime), [authority](authority.md#the-authority-map) |

## Loading and the realm

| | state | docs |
| --- | --- | --- |
| strict ESM resolution through `exports`, with origin containment | built | [resolver](resolver.md) |
| TypeScript by type stripping, erasable syntax only | built | [typescript](typescript.md) |
| JSON modules | built | [run](run.md#what-loads) |
| `.wasm` imports | designed | [run](run.md#designed) |
| the web globals `gro run` has, with no authority global among them | built | [run](run.md#the-global-scope) |
| `FormData`, `Headers`, `Request`, and `Response` as pure globals | built | [run](run.md#the-global-scope) |
| Web Crypto past `digest` | later | [run](run.md#designed) |
| the WinterTC minimum common API, less `fetch`, which is an import | planned | [runtime](runtime.md#design) |
| the seal on the global object | designed | [authority](authority.md#by-construction-or-by-default) |
| lockdown, freezing the intrinsics of every confined run | designed | [authority](authority.md#open-questions) |
| a startup snapshot, Gro's own code embedded with its code caches, and builtin modules loaded at first import | built | [runtime](runtime.md#design) |

## Platforms and what's ahead

| | state | docs |
| --- | --- | --- |
| Linux on x86_64, with Landlock at its sixth ABI for the box | built | [quickstart](quickstart.md#what-it-needs) |
| a release binary, attached to the npm package's GitHub Release | planned | [runtime](runtime.md#install) |
| macOS and Windows, each with a sandbox design of its own | planned | [runtime](runtime.md#roadmap) |
| `gro_runtime` as a library other Rust binaries embed, and `engines.gro` pinning a project's range | designed | [runtime](runtime.md#design) |
| serving, a test runner, bundled dev and build, and types from gro | planned | [runtime](runtime.md#roadmap) |
| FFI as a grant, in a confined process of its own | later | [runtime](runtime.md#design) |

## Gro's commands

gro runs some of Gro's builtins itself, in the run's kernel box, and leaves the rest to
[the Node gro](glossary.md#the-node-gro), which confines nothing
([task](task.md#commands-left-to-the-node-gro)):

| | builtins |
| --- | --- |
| on gro, in its box | `check`, `format`, `gen`, `lint`, `sync`, `test`, `typecheck` |
| left to the Node gro | `build`, `changeset`, `clean`, `commit`, `deploy`, `dev`, `publish`, `reinstall`, `release`, `upgrade` |

Also left to the Node gro: `check --build`, a command that installs, like `sync --install`, `task`'s listing, and a project task the policy file doesn't list.
`run` is a word of gro's own there, [`gro run`](run.md).

## Host modules

Where each of the [host modules](host_modules.md#the-modules) stands on gro,
from the list the runtime's own table is pinned to:

| | modules |
| --- | --- |
| built, each its own grant | `args`, `exit`, `env`, `fs`, `spawn`, `stdin`, `stdout`, `stderr`, `net` |
| built, no grant | `cwd`, `pid`, `runtime_version`, `blake3`, `tsv` |
| not yet | `watch` |

Each module's error module, like `fs_error.ts`, is built beside it and needs no grant.

> <sub>generated by [status.gen.md.ts](status.gen.md.ts)</sub>
