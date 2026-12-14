# comparison

> How Gro's runtime compares to Node, Deno, and Bun:
> the design differences in prose, then the same ground as tables by axis,
> with the measured startup and size

> **status**: Gro's cells tell built from designed.
> The incumbents' cells describe Node 26, Deno 2, and Bun 1 as of November 2026,
> checked against their documentation and probed on the versions the [bench](#measured) ran.
> Corrections are welcome in [discussions](https://github.com/fuzdev/gro/discussions).

Gro is the [runtime](runtime.md) this compares; its design is there and its security model is in [authority](authority.md).
The short version: the four runtimes share most of the ingredients
(V8 or JavaScriptCore, web standards, TypeScript without a build step, ES modules),
and differ on what a run can reach and how that is decided.
Node (by default) and Bun hand every module everything.
Deno denies by default and grants per process, by flag.
Gro is designed to confine by default and grant per module graph, by import,
with the grants recorded in a file beside the lockfile.

## Compared to Deno

If you know Deno, the ingredients are familiar:
V8, web standards, TypeScript without a build step, and deny-by-default permissions.
The difference is where authority comes from.
In Deno it's ambient: `Deno.*`, and through Node compat `process`, `require`, and `node:*`,
are reachable from any module, and a permission granted to the process covers every module in it.
In Gro it enters by import, so what a run can reach is a fact about its code, not its command line.
Deno can't make that its default without breaking its users, and it's why Gro is a new runtime rather than a set of Deno flags.
There's a second set of choices Deno could adopt without breaking anyone, and Gro's design turns them on by default.

There's also a practical reason, apart from the design:
Deno is on bug and security fixes until its end of life in October 2027 ([why](runtime.md#why)),
so we don't expect the choices it could adopt to land there.

One thing the two share should be said plainly.
Gro's checks are, like Deno's, in-process checks; under them `gro run` runs in a kernel box, and each program it's granted in a narrower box of its own,
where Deno's `--allow-run` spawns outside its sandbox; `gro run -A`, and under `GRO_FALLBACK=all` a `gro run` where the box can't go up, are in the same class as Deno.
The structural differences are where authority enters and what a reviewer can infer from the code;
how strongly a run is contained is the box's, built for `gro eval`, `gro run`, and every command of Gro's on gro.

### What Deno can't make its default without breaking its users

- **Authority enters by import, and nothing is ambient.**
  Gro has no runtime namespace, no `process` global, no `require`, and no `node:*`.
  Deno added each, and every Deno program and every npm package written for Node depends on one,
  not because Deno's compat layer skips checks (it runs npm packages and CommonJS under its permission system)
  but because each makes authority reachable from any module without a visible import.
  A permission in Deno belongs to the thread, so every module on it holds it
  (Deno's docs say as much: modules on one thread can't hold different privileges),
  and what a program can reach is a dynamic fact, known by running it.
  As an opt-in, Gro's model would be a second runtime inside Deno with its own standard library.
- **The module graph is closed and on disk.**
  Deno resolves `https:`, `jsr:`, and `npm:` specifiers, fetching code at run time
  (a static remote import from Deno's default hosts needs no permission, other hosts take `--allow-import`;
  `--no-remote` turns remote loading off, and `--cached-only` requires remote modules to be cached already).
  Gro reads files on disk, resolved strictly, so the graph is whatever is in `node_modules`
  (Gro doesn't check it against the lockfile at load, where Deno verifies what it caches; a declared-dependency check is designed),
  and every module stays inside its own project's or package's root.
  Deno offers parts of this as opt-outs, and can't make them the default
  without breaking the programs that import by URL or specifier.

The difference between a guarantee by omission and an opt-out flag is where the guarantee lives.
In Deno, safety belongs to the invocation,
so auditing a project means auditing every way it's run and the flags each one passes.
In Gro it belongs to the repo: it holds for every run on Gro's own runtime,
so a reviewer reads the code, the policy file (built for the package grants that [scope nothing and `fs`](authority.md#the-policy-file)), and any invocation that passes `--allow-*` or `-A` for one run.
Gro commits to never adding these paths.
Where it keeps a Node convention, like `exports` resolution through `node_modules`,
it's because that's the global maximum for Gro across security, speed, and ergonomics,
with security first, not compatibility for its own sake.

Most of Gro's permission model follows from the first of these:

- **Who holds a grant.** A Gro grant belongs to the module graph that imports the host module,
  and a dependency's reach is attributed to the package whose module imports the host module, never to the chain that brought it in,
  so the diff names the package whose import newly reaches the network, or any other authority.
  A capability handed down by reference stays attributed to the project or package whose module imported it;
  handing never widens, and what a root hands to a library shows in the root's code, not the diff.
- **Where it fails.** Deno denies at the call, deep inside a dependency,
  with a `NotCapable` error the code can catch, so a denial can go unreported (it's still denied).
  Gro denies before the code runs: an ungranted host module doesn't link
  (a computed `import()` of one is refused at the call, which code can catch, and the refusal fails a `gro run` even then),
  and there's no global `fetch` to reach around it.
  What's left for the call is the scoped check inside a grant
  (a path outside the root, a host not accepted), and the host reports those too:
  built for `env`'s, `fs`'s, and `spawn`'s `not_granted`, which fails a `gro run` even when caught, designed for the rest.
- **Day to day.** A Deno run carries its flags on every invocation
  (`--allow-net=…`, `--allow-read=…`), bakes them into a task,
  loads a named permission set from `deno.json` (`-P`, since 2.5), or takes `-A`.
  A Gro run in a project is designed to carry nothing: the grants come from the import graph,
  and the policy file changes only when the graph newly imports authority,
  which is lockfile cadence, not run cadence.
  Outside a project, or for one run, Gro takes Deno's `--allow-*` flags, for that run only ([run](run.md#usage) has those built so far).
- **Inference.** Every entry point is an import, the network included,
  so what the policy file must accept can be inferred from the code and reviewed (built: `gro policy` and `gro check` print it for packages, and the file is written by hand),
  and the loader enforces what the walk proposes;
  no equivalent exists over `Deno.*` calls, which any expression can reach,
  so Deno's permission set is written by hand (its `DENO_TRACE_PERMISSIONS` traces each check at run time, which finds needs without inferring them).
- **WASM.** A WASM module imported as an ES module declares its capabilities by its imports too,
  so one policy file and one inference cover both.

In one line, Deno's lockfile pins which code runs, and its config can hold a hand-written permission set for the process,
while Gro's policy file records what each package may import, written by hand and checked against the graph,
and is treated like the lockfile, committed, diffed, and reviewed.

Two limits belong beside that claim, and one cost.
The cost is that `fetch`, `WebSocket`, and `EventSource` are imports on the host's `net` handle, never globals,
so a package that reaches the network only through the global doesn't run on Gro
([imports or globals](authority.md#imports-or-globals) has the trade-off).
For obtaining a host module by import, the import boundary holds against any code,
since a module whose origin isn't granted one can't link it, short of an engine exploit.
A dependency built to steal goes around it without importing, by being handed a handle,
or by patching a shared prototype in the same realm to catch one passing through project code
(the runtime's [threat model](authority.md#threat-model) says where the bound is then).
And of all this, the omissions are built (gro has no runtime namespace, no Node compat, and no remote imports),
the link-time grant check by origin is built for the builtin modules, with the grant flags listed in [run](run.md#usage),
the policy file is built for the package grants that scope nothing and `fs`, a package's `fs` refusals attributed to it,
the policy diff's inference of what packages need is built, as `gro policy` and `gro check`,
and inference of a run's own grants, writing the file from the diff, the rest of attribution by package, the other grant flags, and the rest of the policy file are designed.

### What Deno could adopt, and Gro turns on

These are defaults, choices Deno could adopt without breaking anyone,
some of which it already offers behind a flag.
They matter, but they aren't why Gro exists.
Gro's cells start with the words [By axis](#by-axis) defines.

|                   | Deno                                                                     | Gro                                                                                                                                                                                                                        |
| ----------------- | ------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| prompts           | asks on a terminal, unless `--no-prompt`                                 | designed: never asks and has no dynamic decision authority, since the source proposes, the diff is accepted in review, and the pending run says so; built: `gro` has no prompt and no hint suggests `-A`, though some hints point at the Node gro, which confines nothing (like the refusal of a Node built-in, a CommonJS package, or one without `"exports"`, and the strict mode's refusal of a fallback) |
| denials           | a thrown error the code can catch                                        | built for `import()` and for `env`'s, `fs`'s, and `spawn`'s `not_granted`: each fails a `gro run` even when caught; designed for the rest: reported by the host, so a `try/catch` can't hide one; under the project's check and CI a denial fails the run |
| permission file   | a hand-written permission set in `deno.json` (`-P`)                      | built in part: the policy file, committed beside the lockfile and diffed in review, `gro check` on gro failing on a widening the file could accept until it's accepted (built for a package's grants that scope nothing and `fs`); what it must accept inferred from the imports (built for packages, by `gro policy` and `gro check`), which Deno can't do (above) |
| children          | `--allow-run` spawns outside the sandbox (it refuses the dynamic loader's variables under a scoped run grant) | built: under `gro run` and a command of Gro's, each child starts in a kernel box of its own inside the run's, writing its own temporary directory, under a command of Gro's the directories the grants table names for it, and what `--allow-run-write=` names for it; from an argv, never a shell string, executables resolved when granted, a cleared environment plus a small base set and an allowlist; designed: a coarsening of the grant set becomes kernel rules for every child (hierarchies and ports, not hosts), with the project read-only and only the declared write roots writable; a program's arguments are still code, so every spawn grant is shown as bounded by the box alone |
| kernel            | the op checks stand alone                                                | built for `gro eval`, `gro run`, and every command of Gro's on gro: Landlock and seccomp under the op checks, so an op-check bug or an engine escape still lands in a box ([box](box.md)) |
| denied regardless | `--deny-read=…`, opted into per run                                      | designed: inside a granted root, `.env*`, credential files, and writes under `.git` and `node_modules` stay denied short of `-A` by the runtime's own checks; built for a command of Gro's, whose run and tools the kernel holds to the project read-only apart from its write roots, still reading `.env*` inside it; credentials reach one process as named grants, never file reads |
| native code       | FFI in-process under `--allow-ffi`, which `-A` includes                  | later: FFI as a grant, with the library in its own confined process and no part of `-A`; in-process loading isn't currently planned (feedback welcome in [discussions](https://github.com/fuzdev/gro/discussions)), and if a measured need brings it, it's a grant of its own, shown as leaving the runtime's checks |
| determinism       | `--seed` fixes randomness; the clock, time zone, and locale have no flag | built for `gro eval`: clock and randomness denied; designed: a hermetic run fixes or denies them and replays exactly once the host orders async completions |
| eval              | `--v8-flags=--jitless` and a heap limit, by flag                         | built: `gro eval`, its own process, the JIT off unless a flag turns it on, no code generation from strings, a heap cap and a memory cap, and no environment variable configures it, every knob a flag                             |

TypeScript is a simplicity choice rather than a security one:
Deno transpiles the full language, and Gro strips erasable syntax only, so positions never move
([typescript](typescript.md)).

### What Deno has that Gro doesn't

Workers with a reduced permission set,
a runtime API to query, request, and revoke permissions, `--deny-*` overrides,
the permission broker, `DENO_AUDIT_PERMISSIONS` (a log of what a run reached),
`deno compile`, a package manager, formatter, linter, and test runner in the binary,
and years of production hardening.
Gro's claim is the shape of the boundary, not its maturity.

### Moving a script from Deno

What changes for a script that runs on Deno today, as designed, except where a cell says built:

|                      | Deno                                                                                   | Gro                                                                                                                                  |
| -------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| running it           | `deno run --allow-read=. --allow-net=api.example.com main.ts`, or the flags in a task | in a project, `gro run main.ts`, with the grants in the policy file; outside one, the same `--allow-*` flags, for that run only, and built: `gro run` outside a project reads its own directory only as `--allow-read=.` names it, and loads a module there only as an import names it by a string literal or that flag names its directory      |
| a missing permission | a prompt on a terminal, else `NotCapable` at the call, which the code can catch        | the run fails, naming the grant and the fix, never a prompt: before any code runs for a static import, at the call for a path, a variable, or a program |
| changing permissions | edit the flags, or the permission set in `deno.json`                                   | inferred from the imports; a widening fails the project's check until accepted, like a lockfile change                               |
| host APIs            | `Deno.readTextFile`, `Deno.Command`, `Deno.env`, anywhere                               | imports from the host modules, at the entry module, handed down; the code is ported, not run unchanged                               |
| `fetch`              | a global, scoped by `--allow-net`                                                      | an import, `net.fetch` from the host's net module, bound to the accepted hosts; no global                                             |
| dependencies         | `npm:`, `jsr:`, and `https:` specifiers, fetched and cached by Deno                    | built: `node_modules` from npm and a `package.json`; a package without `exports`, or one that's CommonJS, is refused with the reason  |
| TypeScript           | the full language, transpiled, `.tsx` included                                         | built: erasable syntax only, so an `enum` or a parameter property is refused with a fix; no `.tsx`, and no `tsconfig.json` read      |
| `node:*` built-ins   | a compatibility layer                                                                  | none; the web globals and the host modules instead                                                                                   |
| tools in the binary  | `deno fmt`, `lint`, `test`, `compile`, and a package manager                           | built: `gro format` on tsv's crates in the binary, `gro lint` and `gro test` on ESLint and Vitest as Node children; no `compile`         |
| startup              | slower than Gro on every row when last measured                                        | built: faster than Deno on every row when last measured, 2026-11-10; its own start has slowed since ([measured](#measured))          |

The shape of the move: a script that's already strict ESM over npm packages with `exports`,
reaching the OS in a few places, ports by turning those places into imports.
One built on `Deno.*` throughout, CommonJS packages, or the Node compat layer
ports to Node instead, or waits.

## Compared to Node

Node is the reference the others are measured against, and the host of the tools Gro still wraps
(Vite, vitest, eslint, svelte-check) until each is replaced.
Its API hands every module ambient authority: `process`, `require`, and `node:fs`
are reachable from anywhere, which is what makes a compat layer incompatible with Gro's model.
Node's permission model (`--permission`, with `--allow-fs-read`, `--allow-fs-write`, `--allow-fs-vfs`,
`--allow-child-process`, `--allow-worker`, `--allow-addons`, `--allow-ffi`, `--allow-wasi`, `--allow-inspector`,
`--allow-openssl-store`, and the experimental `--allow-net`) is opt-in and per process, a worker started with flags of its own aside,
and `--allow-net` is all hosts or none, so a run that may fetch at all fetches anywhere.
What Gro keeps from Node is the ESM half:
mandatory extensions on relative imports, `exports` with conditions, `node_modules` as the package source,
and type stripping of erasable syntax only (Node's rule since 22.18, so ES-module TypeScript written for Node's stripper runs on Gro's,
and, on Node 26, both refuse an `as` whose removal regroups the expression, `a + b as number / c`).
What Gro drops is the legacy half: CommonJS, `main`, extensionless probing, and the format sniff.

## Compared to Bun

Bun is speed-first, with JavaScriptCore, its own transpiler, a bundler, a test runner, a type checker, and a package manager in one binary,
with the broadest Node compatibility after Node itself
(Anthropic acquired it in December 2025; it stays open source under MIT).
It has no permission model, so a run holds everything,
and its loader probes extensions and index files, a convenience Gro refuses.
On the bench Bun's startup is the floor Gro's startup milestone chases;
its steady-state throughput differs from the V8 runtimes' because the engine does, in both directions.
Gro doesn't compete with Bun on compatibility or batteries;
the comparison is what a run can reach, where Bun has nothing to compare.

## By axis

Gro's cells for a feature start with one of these words:
**built** is in gro today, or on the Node gro where the cell says so, **designed** is in the public [design](runtime.md#design) but not built,
**planned** is a [roadmap](runtime.md#roadmap) milestone with no public design yet,
**later** is wanted but not scheduled, and **no** is declined by design.

### Engine and host

|                   | Node                | Deno                                                       | Bun               | Gro                            |
| ----------------- | ------------------- | ---------------------------------------------------------- | ----------------- | ------------------------------ |
| engine            | V8                  | V8                                                         | JavaScriptCore    | V8                             |
| host language     | C++                 | Rust                                                       | Rust and C++, since 1.4 (Zig before) | Rust                           |
| license           | MIT                 | MIT                                                        | MIT               | 0BSD                           |
| steward           | OpenJS Foundation   | Cloudflare, maintenance only, end of life October 2027     | Anthropic, since December 2025 | fuz                            |
| runtime namespace | `process`, `node:*` | `Deno`                                                     | `Bun`, `bun:*`    | none                           |
| startup snapshot  | built in; user-land snapshots by flag | built in                                 | no heap snapshot  | built                          |
| platforms         | Linux, macOS, Windows, and more | Linux, macOS, Windows                          | Linux, macOS, Windows | Linux x86_64; macOS and Windows designed |

### Modules

|                                      | Node                        | Deno                                                                       | Bun                  | Gro                                                  |
| ------------------------------------ | --------------------------- | -------------------------------------------------------------------------- | -------------------- | ---------------------------------------------------- |
| ES modules                           | yes                         | yes                                                                        | yes                  | built                                                |
| CommonJS                             | yes                         | yes: `.cjs`, `"type": "commonjs"`, and npm packages                        | yes                  | no                                                   |
| mandatory extensions, relative imports | yes in ESM                | yes, unless `--sloppy-imports`                                             | no, probes           | built                                                |
| `exports` and conditions             | yes                         | yes                                                                        | yes                  | built: `gro`, `import`, `default`, and `development` under a command of Gro's unless `NODE_ENV` is `production`, in package key order |
| `main` for a package without `exports` | yes                       | yes                                                                        | yes                  | no, refused with the fix                             |
| `#` subpath imports                  | yes                         | yes                                                                        | yes                  | built: file targets only, a package's refused with its name |
| JSON modules (`with {type: 'json'}`) | yes                         | yes                                                                        | yes                  | built: `.json` files only                            |
| import maps                          | no, `imports` only          | yes                                                                        | no                   | later, if a consumer needs remapping                 |
| remote `https:` imports              | no                          | yes: default hosts (deno.land, jsr.io, esm.sh, jsdelivr, GitHub raw) without a flag, other hosts under `--allow-import`      | no                   | no                                                   |
| `npm:` and `jsr:` specifiers         | no                          | yes                                                                        | no; its equivalent is auto-install, a bare specifier with a version suffix (`zod@3.0.0`) fetched when no `node_modules` exists | no |
| package source                       | `node_modules`              | its cache, or `node_modules`                                               | `node_modules`       | built: `node_modules`, walked by `exports` only      |
| search bound                         | the filesystem root         | the filesystem root                                                        | the filesystem root  | built: the project's `package.json`, found before any `node_modules`, failing closed; a world-writable directory ends the walk ([resolver](resolver.md)) |
| relative imports stay inside their project or package | no                | no                                                                         | no                   | built: never out of the importer's root, into `node_modules` below it, or into another package's root, checked on the real path; a package's `exports` targets too |
| format of a `.js` file               | `package.json` `type`, else sniffed | `package.json` `type`, else an ES module, never sniffed           | `package.json` `type`, else sniffed | built: `package.json` `type`, else refused |

### TypeScript

|                                 | Node                                                       | Deno                           | Bun                   | Gro                                              |
| ------------------------------- | ---------------------------------------------------------- | ------------------------------ | --------------------- | ------------------------------------------------ |
| runs `.ts` with no build step   | yes, since 22.18                                           | yes                            | yes                   | built                                            |
| transform                       | strip erasable syntax only | full transpile       | full transpile        | built: strip erasable syntax only, by tsv        |
| positions preserved, no source map | yes                                                     | no, source maps                | no, source maps       | built                                            |
| refused syntax                  | `enum`, value namespaces, parameter properties, `import =`, `export =`, `<T>x`, and an assertion whose removal regroups the expression | none | none | built: the same, each with a fix ([typescript](typescript.md)) |
| a `.ts` file's format           | `"type"` and syntax detection, so CommonJS too             | an ES module                   | sniffed               | built: always an ES module                       |
| `.ts` inside `node_modules`     | refused                                                    | refused                        | yes                   | built: stripped like any other                   |
| type checking                   | no                                                         | `deno check`, and on run with `--check` | `bun check` (a port of typescript-go, since 1.4.3), and on run with `--check` | no; `gro typecheck` runs tsc or svelte-check     |
| JSX in `.tsx`                   | no                                                         | yes                            | yes                   | no                                               |
| `tsconfig.json` read at run time | no                                                        | yes: `deno.json` `compilerOptions`, or `tsconfig.json` in a `package.json` project | yes, for paths and JSX | no                       |

### Authority

|                                 | Node                                               | Deno                                                                | Bun     | Gro                                                                                         |
| ------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------- |
| default                         | everything                                         | nothing; flags grant                                                | everything | built: confined unless `-A`, a package holding what the policy file accepts; designed: the import graph's reach plus the policy file                        |
| opt-in model                    | `--permission`, stable since 22.13 and 23.5        | `--allow-*` and `--deny-*`, with allowlists                         | none    | designed: none needed in a project, confined is the default; `--allow-*` for one run, `-A` the escape hatch; built: the flags [run](run.md#usage) lists |
| unit of a grant                 | the process, or a worker given its own flags in `execArgv` | the process (every module on a thread holds it)                     | —       | built: the importing module's origin, the project or one package, for the builtin modules; designed: the module graph, the network included |
| a dependency's reach is attributable | no                                       | dynamically, by stack trace (`DENO_TRACE_PERMISSIONS`); not statically                                                                  | —       | built: by the importing module's origin, at link time and in `gro policy`'s diff, and a package's `fs` refusals; designed: for every grant                                              |
| how a grant is declared         | flags, or a `node.config.json` read under a flag | flags, or baked into a task                                         | —       | designed: host modules inferred from imports, the network among them; hosts and roots declared; the policy file authorizes; flags for one run |
| where a denial lands            | at the call, `ERR_ACCESS_DENIED`                   | at the call, `NotCapable`, catchable                                | —       | built: at link time for an ungranted builtin module, and `env`'s, `fs`'s, and `spawn`'s scoped denials reported by the host; designed: the rest of the scoped denials |
| prompts                         | no                                                 | yes on a terminal, `--no-prompt` off                                | —       | designed: never                                                                             |
| network scoping                 | `--allow-net`, experimental, all hosts or none | by host and port                                                    | —       | designed: by host; a blanket grant accepted, never inferred                                 |
| child processes                 | `--allow-child-process`; a `node` child inherits the flags, any other executable is unconfined | `--allow-run` with an executable allowlist, outside the sandbox     | ambient | built: named programs and exec roots, each started in a kernel box of its own inside the run's under `gro run` and a command of Gro's (Linux), the project read-only but for the write roots                                       |
| kernel box                      | none                                               | none                                                                | none    | built for `gro eval`, `gro run`, and a command of Gro's: Landlock and seccomp (Linux) |
| native code in-process          | N-API addons under `--allow-addons`, and FFI (`node:ffi`, experimental) under `--allow-ffi` | FFI under `--allow-ffi`, and N-API                                  | FFI (`bun:ffi`), and N-API | later: FFI as a grant in its own process; in-process loading not currently planned, open to feedback                                  |
| code fetched at run time        | no                                                 | yes, imports                                                        | no      | no                                                                                          |
| determinism                     | V8's `--random-seed` fixes `Math.random`, not `crypto`; the clock has no flag | `--seed` for randomness                                             | no      | built for `gro eval`: clock and randomness denied; designed: hermetic runs fix or deny them |
| authority recorded with the code | a hand-written permission set in `node.config.json`, read only under a flag, process-wide | a hand-written permission set in `deno.json` (`-P`, since 2.5), process-wide    | no | built in part: the policy file beside the lockfile, written by hand, for a package's grants that scope nothing and `fs`; designed: inferred from the graph                 |
| a record of what a run reached  | `--permission-audit`, a diagnostics-channel event for each access the grants don't cover, nothing denied | `DENO_AUDIT_PERMISSIONS`                                            | no      | designed: the access manifest                                                               |
| a sandboxed eval mode           | composed from flags (`--permission`, `--jitless`, `--disallow-code-generation-from-strings`, a heap limit) | composed from flags (`--v8-flags=--jitless`, a heap limit) | no      | built: `gro eval`, its own process, JIT off by default, no code from strings, a heap cap, a memory cap, a timeout, clock and randomness denied, and a kernel box (Linux): read-only to its project, no exec, no network |
| workers with fewer permissions  | yes: a worker's own `--permission` flags in `execArgv`; under `--permission` that takes `--allow-worker`, which lets `execArgv` widen them too | yes, unstable                                                       | no      | later, if workers land: a worker starts with only what its spawner hands it                 |

### Web platform and Node compatibility

|                                            | Node                    | Deno                        | Bun                     | Gro                                             |
| ------------------------------------------ | ----------------------- | --------------------------- | ----------------------- | ----------------------------------------------- |
| `fetch`, `Headers`, `Request`, `Response`  | yes                     | yes                         | yes                     | designed for gro, built on the Node gro: `fetch` as the `net.fetch` import; the classes designed as pure globals |
| `WebSocket`                                | yes                     | yes                         | yes                     | later, as the `net.WebSocket` import            |
| streams, `URL`, encoding, timers, `AbortController`, `structuredClone`, `Blob` | yes | yes                 | yes                     | built                                           |
| `crypto.subtle`                            | yes                     | yes                         | yes                     | built: `digest` alone, SHA-1 and SHA-2; the rest later |
| `crypto.getRandomValues`, `randomUUID`     | yes                     | yes                         | yes                     | designed, on the determinism axis               |
| WinterTC minimum common API                | largely implemented     | largely implemented         | largely implemented     | planned: the target less its one authority-bearing member, `fetch`, which is the `net.fetch` import; graded by its WPT subset with `fetch` bound from `net` |
| `node:*` built-ins                         | native                  | yes, a compatibility layer  | yes, most               | no                                              |
| npm packages                               | yes                     | yes                         | yes                     | built: ES modules with `exports` only           |
| workers                                    | `worker_threads`        | Web Workers                 | Web Workers             | later, as an import, starting with only what its spawner hands it |
| HTTP server                                | `node:http`             | `Deno.serve`                | `Bun.serve`             | planned, at the Node exit                       |
| WebAssembly                                | yes                     | yes                         | yes                     | built: the JS API, its streaming functions rejecting until `Response` lands; `.wasm` imports designed |

### Toolchain

Gro's cells here name the Node gro's command where the runtime has none yet.

|                        | Node                              | Deno                          | Bun                   | Gro                                              |
| ---------------------- | --------------------------------- | ----------------------------- | --------------------- | ------------------------------------------------ |
| package manager        | npm, separate                     | built in                      | built in              | npm; fuz's later                                 |
| test runner            | `node:test`                       | `deno test`                   | `bun test`            | planned; vitest through `gro test` until then    |
| formatter and linter   | none                              | `deno fmt`, `deno lint`       | none                  | `gro format` on tsv, `gro lint` on ESLint        |
| bundler                | none                              | `deno bundle`                 | `bun build`           | planned, with bundled dev and build              |
| code cache             | opt-in, `NODE_COMPILE_CACHE`      | yes                           | yes                   | Gro's own code and the peer files it loads, built in; none a run writes |
| single-file executable | `--build-sea`, experimental | `deno compile`                | `bun build --compile` | no                                               |
| task runner            | npm scripts, `node --run`         | `deno task`                   | `bun run`             | built on the Node gro: `gro task <path>` with the builtins as subcommands; the builtins also on gro, in its kernel box, unless the command needs a [fallback](glossary.md#fallback) to Node, as a project task the policy file doesn't list does |
| TypeScript types for the host API | `@types/node`          | from the binary               | `bun-types`           | planned, from gro; the npm package until then |

## Measured

From the [bench](../../crates/gro_bench) (suite `baseline` v6, 2026-11-10, not yet re-recorded at the suite's current version, one quiet machine, interleaved, medians of 200 samples;
Node 26.13.0, Deno 2.9.8, Bun 1.4.4; gro from its startup snapshot).
The module graph is fuz_util's `src/lib` modules with only relative imports, loaded as TypeScript each runtime strips itself.
Warm keeps each runtime's on-disk caches; cold turns off their transpile and compiled-code caches.
Node's column has its compile cache on in its warm rows and off in its cold one, so it matters only for the warm graph (plain Node takes 80 ms there);
`gro` has no on-disk cache, so its cold and warm rows run the same command.

|                        | Bun   | gro          | Node, compile cache | Deno |
| ---------------------- | ----- | ------------ | ------------------- | ---- |
| empty script, ms       | 3.3   | 6.8          | 16.9                | 11.6 |
| `console.log`, ms      | 3.4   | 7.0          | 18.4                | 11.7 |
| one small import, ms   | 3.8   | 6.9          | 17.1                | 11.6 |
| module graph, warm, ms | 7.6   | 14.6         | 30.8                | 15.9 |
| module graph, cold, ms | 8.5   | 14.7         | 79.9                | 20.8 |
| binary, MB             | 107.3 | 59.7         | 150.3               | 96.1 |
| binary, gzipped MB     | 51.8  | 23.5         | 49.6                | 42.0 |

The times are from before `gro` ran in its kernel box and moved to a newer V8, which alone adds close to 3 ms to each start,
so the warm module graph, the closest row, may no longer be faster than Deno's. The sizes are the current build's.

Confined eval has its own suite, whose `eval` v1 (2026-11-07, the same machine) measured it beside Deno; later versions time gro alone.
There, a zap config written for the bench, in a project with a couple hundred stub packages,
took 20.5 ms through `gro eval` and 33.4 ms through `deno run` with the flags zap passed it before moving to gro.

Bun's startup is JavaScriptCore's; the V8 runtimes share an engine floor of a few milliseconds that only a custom V8 build or process reuse reaches.
The numbers move with every milestone and are re-recorded with the suite's version named, never compared across versions.
