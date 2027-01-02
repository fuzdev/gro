# glossary

> The terms the runtime docs use, each defined once

> **status**: an entry, or the part of one, that describes the design rather than the build says so.
> [authority](authority.md) states the model. [runtime](runtime.md) is the hub of the docs on what's built, and marks the rest on its roadmap.
> Where [gro](#gro) and [the Node gro](#the-node-gro) differ, an entry says which one it means.

## access manifest

As designed, the record of what a run actually used: files read, processes spawned, env read, and hosts reached.
The host takes it as each call happens.
It's evidence of [use](#reach-need-and-use), and it enforces nothing.

How finely a use is attributed is open: to the entry, a package, or a module. A host function isn't told which module called it.

- Attributing a use to a package takes an instance of the host module per origin.
  That's built for `fs` and `net`, whose refusals name the package.
- Attributing one to a module takes a stack walk per call.

## admission

A [root](#root) joining a graph.
The entry's [project root](#project-root) is admitted first, and a package's real directory when a bare import first resolves into it.
The loader holds the admitted roots, and the resolver admits nothing ([resolver](resolver.md#roots-and-origins)).

## authority globals

The web globals that would carry authority. A web API carries authority if it can:

- reach state outside the run, like the network (`fetch`, `WebSocket`, `EventSource`)
  or storage that outlives it (web storage, IndexedDB, the Cache API)
- reach another run or context without being handed a reference,
  by a name or origin any code can supply (`BroadcastChannel`, `SharedWorker`)
- load or start code outside its module graph (`Worker`)

A channel made by reference is pure: both ends of a `MessageChannel` are values someone hands over.
APIs that only observe the machine or the time (the clock, randomness, the locale, hardware details) don't carry authority. The [run kind](#run-kinds) sets them.

Gro has no authority globals, for two reasons:

- A global isn't an import edge, so it can't be soundly [inferred](#inference).
- One [realm](#realm) has one global object, so a grant of one would cover every module in the run.

Each is an import instead, if Gro implements it, like the network on the `net` [handle](#handle).
Every other web global is a [pure global](#pure-globals).
Compare [host modules](#host-modules).

## authority map

`src/authority_map.json`: every member a program can reach in each kind of run, classed by what it carries.
It's the security gate's oracle ([authority](authority.md#the-authority-map)). A member is one of:

- an ECMAScript intrinsic
- a member of a [pure global](#pure-globals)
- one that observes the clock, randomness, a timer, the machine, or the garbage collector
- one that writes output
- a member holding a web class's internal state
- a member the host reads or calls on any value
- a global a library adds
- an [authority global](#authority-globals), which every kind lacks

## boundary

A protection that holds against code built to defeat it, because it's a native check, a separate process, or the kernel.
Examples are the link-time grant check, a [handle](#handle)'s scope, a [pin](#pin), and a [box](#box).

The docs name each mechanism as one of three kinds: a boundary, a [guardrail](#guardrail), or a [review signal](#review-signal).
Each comes with what defeats it, like an engine exploit for the runtime's own checks ([authority](authority.md#threat-model)).

## box

The kernel rules that hold a process on Linux, with every program it starts.
They're a coarsening of the grant set, and they back up the runtime's own checks rather than replacing them.

- The rules are Landlock and seccomp, and where the host allows them a run's namespaces: its own mounts,
  and its own network and process list if it may start a program or a flag grants it `/proc`.
- They're installed from the process's one thread before V8 starts, and every child process inherits them.

Built for `gro eval` ([eval](eval.md#the-box)), for `gro run` ([box](box.md#gro-run)), and for every command of Gro's that gro runs.
Each program that `gro run` or a command starts runs in a box of its own inside it ([box](box.md#the-box-for-runs-and-children)).

## builtin module

A [host module](#host-modules) the runtime implements itself, named by a bare specifier in gro's builtin table, like `@fuzdev/gro/args.ts`.
[Host modules](host_modules.md#the-modules) lists the ones on gro so far, and [resolver](resolver.md#builtin-modules) has the rules.

- It resolves ahead of package lookup, to its `builtin:` URL, which imports nothing when written as is.
- **Needing a grant:** its importer must be [granted](#grant) it, checked when the graph links.
  A package's modules can't reach a granted one through a project module they import by name.
- **Needing none:** `cwd`, `pid`, `runtime_version`, `blake3`, `watch`, `tsv`, and the error modules. Any module of a run imports them, a package's included.
- `gro eval` imports none of either.

Not a builtin task, which Gro's CLI runs by name.

## command of Gro's

A `gro` command line that Gro's CLI runs: one whose first argument isn't one of gro's own words ([run](run.md#usage) lists them), or that has no argument.
It's usually a builtin task by name, like `gro check` or `gro gen`.

- gro runs it from Gro's code embedded in the binary, in the run's [box](#box), or leaves it to [the Node gro](#the-node-gro), a [fallback](#fallback).
- gro answers a bare `gro` and `gro -v` natively ([task](task.md#a-command-on-gro)).

## command's closure

The builtins one of Gro's commands runs, directly or in turn, and the union of their grants with the CLI's own.
gro reads it from the command line before any JS runs.

- Joined to any [grant flags](#grant-flags), it bounds the grants of the run.
- It also says when a command runs on the Node gro instead, a [fallback](#fallback).

Not the [link closure](#link-closure). [task](task.md#a-builtins-host-and-grants) has the rules.

## composition root

The module where capabilities enter a program and get handed down, like a task file, an entry module, or a server's main.
It's where host modules are best imported, since inference is designed to propose a grant for every entry whose graph links the importing module
([host modules](host_modules.md#where-to-import-them)).

## confined

The default [run kind](#run-kinds), bounded by its grants and not replayable.
It's a policy property, not by itself an OS sandbox. The [box](#box) is what makes it hold against code that escapes the engine.
For `gro run` and `gro <command>`, both its link-time grant check and the box are built.

## declared

Said of a grant that a person writes, rather than one [inferred](#inference): named hosts, a read root outside the project, a spawn allowlist.
It's written in a flag or, as designed, in a task's or a script's entry in the [policy file](#policy-file).
A flag grants it for that run only, recorded nowhere.

## deny overlays

As designed, refusals in the runtime's own `fs`, inside a directory a run may otherwise read or write ([authority](authority.md#secure-by-default)).
They deny reads of `.env*` and credential files, and writes under `.git` and `node_modules`, by default, and `-A` lifts them.
No tool's file access passes through them.

Until they land:

- `fs` on gro reads every file beneath a [root](#root) that reads, `.env` included, and writes every file beneath one that writes.
- Under a command of Gro's the [box](#box) already refuses most of those writes, but leaves `.env*` readable ([box](box.md#writes-on-the-project)).

## determinism modes

How a run sees the clock and randomness:

- `real`: the default for `run` and tasks
- `deny`: every read throws. It's `gro eval`'s one mode, built, and [eval](eval.md#determinism) lists what it refuses.
- `fixed` and `seeded`: a fixed clock and a seeded generator, designed for hermetic runs that need a time or random values

The observation modules (`cwd`, `pid`, `runtime_version`) are on this axis, not the grants'.
They need no grant, are real under `gro run`, and are refused in `gro eval` with every builtin module.
What a hermetic run does with each is designed, not built ([the process modules](process_modules.md)).

## driver

A module a tool hands `gro eval` on stdin to drive the evaluated module, rather than reading an export.
It evaluates first, is called with the module's namespace, and returns the value. It's import-free.
[eval](eval.md#the-driver) has the contract.

## envelope

The one JSON object `gro eval` writes, on success or failure.
It holds the value, or an error with its kind, which a caller branches on.
[eval](eval.md#the-envelope) has its fields.

## escape hatch

`-A`, which makes a run [unconfined](#unconfined). It's Deno's `--allow-all`, which `gro run` spells only `-A`.
It's the one flag that widens every default at once, the [deny overlays](#deny-overlays) included as designed, and it's never a default itself.

- **On `gro run`** it's built, and grants every builtin module to every module of the run:
  `env` with every variable, `fs` with every directory, `net` with every host at any address, and `spawn` with any program.
- **`gro <command>` refuses it** before the command word, and after it for every command gro runs itself, since that run is always boxed.
  A command left to Node passes it to the Node gro.
  So a command of Gro's runs unconfined only on the Node gro (`node_modules/.bin/gro`, or `./dist/src/gro.js` in Gro's own checkout).

Some grants are as strong, like a child's whole environment, and are shown that way.
Narrower ways to widen sit beside each default, like a blanket net grant (`--allow-net='*'`) and the JIT flag for `gro eval`.

## exec root

A directory a run grants for `spawn.program_in` and `find_in`, beneath which they find a program to run.
On gro it's one that `gro run --allow-run-in=` names, opened as the run starts and held to the directory it named then ([spawn](spawn.md#on-gro)).

- In a run of `gro <command>` or `gro run`, the run's box reads and executes beneath each one the grant flags name ([box](box.md#the-grant-flags)).
- One may also be a [write root](#write-root), as a build's output directory is. A run granted both can run what it writes there, so each is declared and reviewed just as narrowly.

## fallback

A command of Gro's that runs on [the Node gro](#the-node-gro), which confines nothing, instead of on gro.
It prints one `note:` line first, saying why, a [review signal](#review-signal). What decides one:

- **The command line,** for some, like `dev` or an install.
- **The project's policy file,** for each project task it doesn't list.
- **The project's installed version of Gro, or the host,** like another installed version or a kernel that can't hold the [box](#box).
  One of these is refused unless `GRO_FALLBACK=all` ([authority](authority.md#what-the-first-release-is-for)).

## generated entry

The module a run of `gro <command>` starts from, which gro generates and holds in memory at `gro:main`.
It imports the host modules the run grants and Gro's `binary_main`, and hands Gro's CLI what it imported ([task](task.md#a-command-on-gro)).
Its [origin](#origin) is the project's, with the working directory as its [project root](#project-root).

## grant

One accepted reach, like a host module, named network hosts, or a read root.
A grant is always of something specific, so even a wide one keeps a run [confined](#confined).

A program that a `spawn` grant names reaches what its own [box](#box) holds, since its arguments are code.
That box is inside the run's, under `gro run` and a command of Gro's alike ([run](run.md#the-grant-flags)).

## grant flags

The flags that widen one run, in Deno's spelling and recorded nowhere: `-A` and the `--allow-*` family.
The family is `--allow-env=`, `--allow-read=`, `--allow-write=`, `--allow-temp`, `--allow-net=`, `--allow-run=`, `--allow-run-in=`, `--allow-run-env=`, and `--allow-run-write=`.
[run](run.md#the-grant-flags) has what each grants.

- `gro run` reads them as its file's grants.
- `gro <command>` joins them to the [command's closure](#commands-closure).
- Before one of gro's own words but `run` they're refused, and `gro eval` takes none.
- The Node gro takes them, and warns that they confine nothing there ([task](task.md#run-a-task)).

## grants table

`src/builtin_grants.json`, each builtin's declared grants: `fs`, env, programs with their environment policy and tool directories, and the builtins it `invokes`.
It also holds the CLI's own row and the builtins' summaries.
It's generated from each task's `task.grants` and carried in the binary, which reads a [command's closure](#commands-closure) from it natively before any JS runs.

On the Node gro the same grants cut each builtin's `host`, a [guardrail](#guardrail) ([task](task.md#a-builtins-host-and-grants)).

## graph dump

The module graph a `gro eval` run loaded, written into its [envelope](#envelope) with `--graph`, so a cache can tell when any of it changes:

- each module and `package.json` it read, by an id relative to the [project root](#project-root) and the hash of the bytes read
- each path it went past, finding nothing there

[eval](eval.md#the-graph) has its fields.

## gro

Gro's own runtime, a Rust binary on V8 ([install](runtime.md#install)). Its messages call it `gro`.
It's built from `crates/` as `fgro`, a file name that keeps a development build apart from a `gro` on `PATH`.

It runs `gro run`, `gro eval`, and a command of Gro's, each in a kernel [box](#box), except `gro run -A`, which runs in none.
Where the kernel can't hold the box, `gro eval` is refused, and `gro run` and a command of Gro's are too unless `GRO_FALLBACK=all` ([box](box.md#how-it-goes-up)).

These docs call it gro, as `node` names Node.

- They say [the Node gro](#the-node-gro) for the other, where which one runs matters.
- A `gro` command they describe as boxed, granted, or refused runs on gro.
- "The binary" means only the executable file: its size, what's embedded in it, building or installing it.

## Gro's library

The modules of Gro's own `src/lib` that run on gro. The binary carries them, stripped of their types when it's built.
[resolver](resolver.md#gros-library) has the rules.

- A specifier of `@fuzdev/gro` that isn't a [builtin module](#builtin-module)'s or reserved resolves to one, never to a package, at its `gro:lib/` URL.
- Its [origin](#origin) holds no grant by its own imports.
- Its packages come from the project root's `node_modules`, at the ranges of Gro's peer dependencies.

## guardrail

A protection enforced in the shared [realm](#realm) or by convention, which holds against mistakes, not intent.
Examples are a builtin's `host`, a [narrowed](#narrowing) handle in first-party code, and the frozen grants table.

Code built to defeat one does so cheaply, like a project task's `invoke_task` of a builtin or a patched shared prototype.
So the docs never describe one as bounding deliberate code ([authority](authority.md#threat-model)).

## handle

A capability as a value, like the `net` handle, a directory handle, or a spawn handle for one executable.
Handles are [narrowed](#narrowing) and passed down like any other argument.

On gro a directory handle carries a scope: whether it reads, and whether it writes.
It's the scope of the handle's root when made, and is never widened.
That scope decides what an op through the handle may do, never the run's roots ([fs](fs.md#on-gro)).

## handing

Passing a [handle](#handle) to other code.
Handing never widens what the policy sees.
A handed capability stays attributed to the origin, the project or a package, whose module imported it.
A grant limits what code can obtain, never what it's given.

## hermetic

The strictest [run kind](#run-kinds): no network, spawn, storage, or by-name channels, the clock and randomness fixed or denied, and every read recorded.
So the run replays exactly, and its output can be cached.

Designed. `gro eval` is the closest built thing to it, with the gaps [eval](eval.md#the-graph) lists:
its envelope carries the reads only with `--graph`, and its `import.meta.url` is the real path.

## host modules

Gro's own modules under `@fuzdev/gro/*` for the host.
Most are the imports that reach the OS: `fs`, `spawn`, `watch`, `net`, and the process modules. `blake3` and `tsv` reach nothing.
[Host modules](host_modules.md) is the reference, and its [table](host_modules.md#the-modules) marks the ones built on gro.

- Each is a visible edge in the import graph, so a run's host modules are [inferred](#inference).
- The running process is one module per kind of authority it carries: `env`, `args`, `exit`, `stdin`, `stdout`, `stderr`, `cwd`, `pid`, and `runtime_version`.
  Each is its own grant on gro, except the observations (`cwd`, `pid`, `runtime_version`), which need none.

## inference

Computing a run's grants from its import graph, before any code runs. Inference proposes, and the loader enforces.

- **Why it works:** as designed, every way to reach authority is an import, so the walk proposes the whole set.
  A global would defeat it, since any expression can name one. That's why Gro has no [authority globals](#authority-globals).
- **What the walk can't see:** the loader checks every link (built).
  So an `import()` with a computed specifier is still checked against its importer's grants.
  One in code compiled from a string has no importer of its own, and is refused ([run](run.md#code-compiled-from-a-string)).
- **What it leaves out:** what a grant reaches past the defaults, like named hosts or a read root outside the project, is [declared](#declared).
- **Built so far for packages:** `gro policy` and `gro check` on gro diff what it proposes for the packages against the [policy file](#policy-file), with each `import()` on a chain marked ([authority](authority.md#listing-it)).
  A `gro run`'s own grants come from its flags and the project's defaults, and a command's from its [closure](#commands-closure) joined to its flags.

## interposition

Patching a shared prototype (`Array.prototype.push`, `Promise.prototype.then`) to see the calls and values that pass through it,
including capabilities the patching code was never handed.
It's why one [realm](#realm) isn't a boundary against a dependency built to steal.

## jitless

V8 running JS in its interpreter alone, with no JIT and no `WebAssembly`.
It's `gro eval`'s default, and the box then refuses new executable mappings ([eval](eval.md#the-engine)).

## link closure

The packages linked into a project's `node_modules` from outside it, found from the directory structure alone.

- It starts with each `node_modules` entry, and each `@scope` entry, whose real path is a package's directory outside the roots found so far.
  Such a directory holds a `package.json` file of its own, holds no root, and isn't held by a world-writable directory.
- It then looks the same way in each one's own `node_modules`, until nothing new is found.

With the [project root](#project-root), it's what `gro eval`'s [box](#box) can read.
The run's box reads each root outside the project only once the [trust store](#trust-store) trusts it for the project.

Not the [command's closure](#commands-closure).

## linked package

A package whose real directory lies outside every `node_modules`, like a checkout that a symlink in `node_modules` leads to.

- Nothing in its real path says it's a package, only its [admission](#admission) ([resolver](resolver.md#roots-and-origins)).
- The run's box reads one outside the project only once the [trust store](#trust-store) trusts it for the project ([link closure](#link-closure)).

## narrowing

Making a [handle](#handle) reach less before handing it down, like fewer hosts, one subdirectory, or read-only access.

## network helper

The process beside a boxed run that makes its connections, in a [box](#box) of its own.
It's started only for a run that `--allow-net=` grants a host.

It looks a name up, checks the host and the address against the [grant](#grant), connects, makes the TLS connection, and relays the bytes.
It's a [boundary](#boundary): it holds a run whose V8 is taken over to the hosts the run was granted ([box](box.md#network), [net](host_modules.md#net-on-gro)).

## the Node gro

The npm package's CLI, `@fuzdev/gro`'s TypeScript on Node, also run as `gro`. gro's messages name it "the Node gro".

- It confines nothing. Its `gro run` runs a file with Gro's loader on Node, unconfined ([task](task.md#gro-run)).
- gro runs a command it doesn't run itself on the project's Node gro, a [fallback](#fallback).
  It refuses a fallback that the project's installed version of Gro or the host decides, unless `GRO_FALLBACK=all`.

## origin

Where the resolver says a module came from: the project, a named package, or [Gro's library](#gros-library).
It decides which package a reach is attributed to, and which grants need acceptance. [resolver](resolver.md#roots-and-origins) has the rules.

- A module on disk takes its [root](#root)'s origin, by its real path, never by who imported it.
- A module of Gro's library has no file. Its origin, Gro's, holds no grant by its own imports.

## origin containment

The rule that every module stays inside its [root](#root), checked on its real path ([resolver](resolver.md#leaving-a-root)).

- A relative or absolute import never leaves the importer's root, enters `node_modules` below it, or enters another root nested in it.
- `"exports"` targets and self-references stay inside their package.

## pin

In `spawn`, what a granted program's name resolves to, held for the run: the file found, its identity, and its real path.

- **On gro** a file replaced or rewritten since is never run, short of a change within the filesystem clock's tick.
  gro pins each program a flag or the [command's closure](#commands-closure) grants as the run starts, before any module evaluates.
  Under `-A`, it pins one when a handle is made of the name ([spawn](spawn.md#on-gro)).
- **On Node** a program is pinned when a handle is made of the name.
  A script rewritten in place runs as rewritten, and a native binary replaced at its path runs the new file ([the gaps](spawn.md#the-node-implementations-gaps)).

Not a release binary's hash pin, the hash a caller checks the binary's file against ([eval](eval.md#the-envelope)).

## policy file

The committed record of the grants accepted in review, `gro.policy.json` at a project's root. Built so far:

- **It accepts packages** the grants that scope nothing, `fs` with the directories it reads and writes, and `net` with the hosts it reaches.
  Each is held to what the run grants, so its packages widen no run ([authority](authority.md#the-policy-file)).
- **It lists the tasks** `gro task <path>` runs on gro, each with the builtins it may invoke, whose grants its run holds ([authority](authority.md#its-tasks)).
- **`gro check` on gro diffs it** like a lockfile, and fails on a widening an entry could accept until a person accepts it ([authority](authority.md#in-gro-check)).

As designed, it also accepts packages `env` and `spawn`, which then fail the check too.
It names a spawn grant's programs, and each one's [pin](#pin), a real path that differs per machine, lives in a local file that isn't committed.

## pre-pass

The runtime's native step for `gro <command>`, taken before any thread starts and before any JS runs ([box](box.md#how-it-goes-up)).

- It reads the [command's closure](#commands-closure), the grant flags after the command word, and the project at the working directory.
- It decides any [fallback](#fallback) that the command line or the project's files decide.
- It holds no descriptor when it returns.

## project root

The directory of the first `package.json` above a module, outside `node_modules`, that isn't a [type marker](#type-marker), found below any world-writable directory.
The `node_modules` search ends there.
A module with no project root gets no bare import of a package except a [self-reference](#self-reference) ([resolver](resolver.md#finding-a-package)).

The entry's project root is its graph's first [root](#root) ([resolver](resolver.md#roots-and-origins)):

- An entry with none takes its own directory as that root, which bounds its relative imports.
- An entry inside `node_modules` takes the directory holding the first `node_modules` on its path.

## pure globals

The web globals that carry no authority, like `URL`, `TextEncoder`, streams, and `console`.
No grant adds or removes one. Each is installed, or absent only until a consumer needs it (`FileReader`, `MessageChannel`).
Under a hermetic run the ones that reveal the clock or randomness are refused or absent ([eval](eval.md#determinism) lists them).

## reach, need, and use

Three views of what code can do, each answered in a different place:

- **reach** is what code could get to, a static fact of the import graph and the policy file, seen per root or package.
  It's the only one of the three the runtime enforces.
  That's built for the builtin modules' link-time check, including what the policy file accepts so far.
- **need** is what a function asks for, static in its parameter types (`deps: FsDeps`).
  Reviewers and the type checker see it, and the policy doesn't.
- **use** is what a run actually did, recorded dynamically, as designed, in the [access manifest](#access-manifest).
  It's evidence, not enforcement.

Reach is per [origin](#origin) and entry, never per module.
Importing a host module deep in library code proposes its grant for every entry that links the module.
Passing handles as parameters keeps each entry's reach to what its composition root wires, and puts the detail in need and use.

## realm

One global object and its set of shared prototypes (the intrinsics).
Every module in a realm shares them, and a run has one realm by default.

Separate realms per package or trust tier are being explored as an opt-in hardening of the intrinsics against [interposition](#interposition).
They wouldn't be a way to grant authority, and would never be the default.

## review signal

Something that reports without enforcing, like the install check `gro check` runs, the policy file's diff it runs on gro, or the policy file.
The docs and the CLI name each one as a signal, with what evades it, never as a [boundary](#boundary) or a [guardrail](#guardrail).

## root

A directory whose modules share an [origin](#origin): the entry's [project root](#project-root),
or the real directory of a package a bare import [admitted](#admission).

- A module's root is the innermost admitted one above its real path.
- A relative or absolute import resolves only inside its importer's root, never into `node_modules` below it or into another root nested in it.

The `fs` host module's roots on gro are another table: the directories a run reads or writes ([read and write roots](#write-root)).
Each is opened once and held by a descriptor, and every [handle](#handle) resolves beneath one.
The project root is the first, and a temporary directory `fs.temp_dir` makes joins as the run goes ([fs](fs.md#on-gro)).

## run kinds

The three kinds of run, by what each reaches and depends on: [hermetic](#hermetic), [confined](#confined), and [unconfined](#unconfined).
A run's kind is derived from its grants, and as designed is recorded in the policy file ([authority](authority.md#run-kinds)).

## seal

As designed, making the global object non-extensible after bootstrap, so a handed capability can't be stashed there as a new global.
A package that adds a global would need a policy entry naming it ([authority](authority.md#by-construction-or-by-default)).
Today the global object is extensible.

## security gate

A suite of escape probes run from each place hostile code runs, under every grant set, the way the bench measures speed.
Its oracle is the [authority map](#authority-map).

Built in part, as the binary's escape suite (`crates/gro_cli/tests/escape/`), which `cargo xtask build --verify` and CI run.
It probes the kernel's walls, Gro's own realm writing against the [box](#box), and every route to a host module from each [origin](#origin).
A probe that gets through quotes the sentence of these docs that states it.

It's a [review signal](#review-signal): it samples, and proves nothing of a wall no probe tries.

## self-reference

A bare import of the importer's own package by its name.
It resolves through that package's `"exports"` and stays inside it, as Node resolves one ([resolver](resolver.md#specifiers)).
Gro's own package is the exception: its specifiers resolve in [Gro's library](#gros-library), whoever imports them.

## tool directory

A directory in the project that a tool writes on its own, like `.svelte-kit` or Vitest's `node_modules/.vite/vitest`.
What a tool leaves there is code a later command may run ([box](box.md#tool-directories)).

The run's [box](#box) makes it a [write root](#write-root) of each tool whose grant in the [grants table](#grants-table) names it.
It's also one of Gro's own code where that code's `fs` scope covers the project, as under `gen` and `sync`.

## trust store

The file on a machine that records what its owner trusts for each project, `trust.json` in `$XDG_STATE_HOME/gro` or `~/.local/state/gro`.
What it holds is the directories outside the project that its boxed runs read whole, which no file of a project can grant itself.
`gro trust` and `gro untrust` write it ([box](box.md#machine-trust)).

## type marker

A `package.json` like `dist/esm/package.json`, whose keys are all `"type"` or `"sideEffects"`. An empty object is one too.
It sets a directory's module format without bounding the project.

## unconfined

The [run kind](#run-kinds) under `-A`, or as designed, a named unconfined phase.
Every grant is at its widest, with no global added and native code still out of process.

The named phases are Gro's `publish`, `deploy`, and `commit`, which push and use credentials, and `changeset`, which installs packages.

## write root

A directory a run may write. A read root is the same for reads. On gro, each is one of the `fs` module's [roots](#root).
As designed, a project's are declared and accepted like any [grant](#grant) (`dist/`, `build/`, `.gro/`).

In a run of `gro <command>` or `gro run`, the run's [box](#box) sets them ([box](box.md#writes-on-the-project)).
On `gro run`, the realm's are:

- each directory `--allow-write=` names, or `/` under `-A`.
  Where a flag names the run's root, the box holds it to the root's top-level entries as the run started.
  It leaves out `.git`, `node_modules`, the other dot-entries, symlinks, hard-linked files, and the policy file ([box](box.md#gro-run)).
- each directory `fs.temp_dir` makes under `--allow-temp`, read and written, until it's disposed of
