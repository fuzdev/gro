# runtime

> Gro's experimental JS runtime: a Rust binary on V8 with granular control over what code can reach;
> why it exists, the model in a page, the design, and the roadmap

Gro is becoming a JS runtime: a Rust binary on V8, built on web standards instead of Node compat.
By default a run starts in a Linux kernel [box](box.md), and each program it starts gets a narrower one.
Code reaches the OS only through imports, so a review shows what a dependency asks for, and the box limits the rest.

```bash
gro run main.ts # runs in the box, reading its project and writing only to the terminal
gro run --allow-write=out --allow-net=api.example.com main.ts # may also write out/ and reach one host
gro check # the project's checks, each tool in a box of its own
```

As designed, a run in a project needs no flags.
The import graph shows what each package imports, and the [policy file](glossary.md#policy-file), reviewed like a lockfile, records what it may import.

As designed, a run can also be [hermetic](glossary.md#hermetic), with its clock and randomness fixed or denied.
What such a run depends on is known, so it can be replayed and its output cached.
`gro eval` is the closest thing built, with the gaps [eval](eval.md#the-graph) lists.

> **status**: experimental. The direction is settled and the design is in progress.
> Built as `gro`, beside [the Node gro](glossary.md#the-node-gro), for x86_64 Linux alone (its crates refuse to compile for another OS).
> [status](status.md) lists what's built and what's designed.
>
> - **Runs today:** `gro run <file>` ([run](run.md)), `gro eval <module>` ([eval](eval.md)), and Gro's check commands ([checks](checks.md)).
>   Each runs in a kernel box, except `gro run -A`. Where the box can't go up, each is refused.
>   Under `GRO_FALLBACK=all`, `gro run` runs in no box and a check command runs on the Node gro. `gro eval` is still refused.
> - **What code can use today:** its module graph, the [pure globals](glossary.md#pure-globals), and the host modules [marked built](host_modules.md#the-modules).
> - **Not built:** the `watch` and `stdin` host modules, the policy file past what [it accepts so far](authority.md#the-policy-file), and the [seal](glossary.md#seal) on the global object.
> - **Runs no JS, in no box:** `gro --version`, `gro policy`, `gro trust`, `gro untrust`, and the help of gro and of its own commands. A builtin's `--help`, like `gro check --help`, runs in the box.
>
> The design doesn't have every answer yet ([open questions](#open-questions)),
> and feedback is welcome in [discussions](https://github.com/fuzdev/gro/discussions).

The runtime's docs:

- [quickstart](quickstart.md) - the short path in: what gro needs, building it, a confined run, a package's grant, `gro check` in its box, and what it doesn't hold
- [status](status.md) - what's built and what's designed
- [checks](checks.md) - running a project's checks in the box: what to install, what each command writes, the walls met first, and the flag for each
- [runtime](runtime.md) (this doc) - why it exists, the model in a page, the design, and the roadmap
- [authority](authority.md) - the security model: grants and the policy file, run kinds, what holds by construction, the threat model, imports or globals
- [box](box.md) - the kernel layer under the runtime's checks: what it holds and can't, its namespaces, the run's box and each tool's inside it, what git, cargo, and rustup read, this machine's trust of directories outside the project, the terminal, and limits
- [run](run.md) - the reference for `gro run`: its grant flags, what loads, the globals, errors, and exit codes
- [task](task.md#a-command-on-gro) - a command of Gro's on gro: its rules, how it differs from the Node gro, and the commands left to the Node gro
- [eval](eval.md) - the reference for `gro eval`: the engine and its limits, determinism, the box, the output, and exit codes
- [host modules](host_modules.md) - the imports that reach the OS, how to hand them down, `net`, `watch`, `blake3`, and `tsv`, and the Node implementation's gaps
- [fs](fs.md) - the filesystem module: directory handles, each op, and what confines it
- [spawn](spawn.md) - the module that runs programs: handles, pins, and a child's environment and streams
- [process modules](process_modules.md) - `env`, `args`, `exit`, the streams, and the observations
- [resolver](resolver.md) - how module specifiers resolve, and the departures from Node
- [typescript](typescript.md) - the type strip: erasable syntax only, and what's refused
- [comparison](comparison.md) - against Node, Deno, and Bun, with the measured startup and size
- [glossary](glossary.md) - the terms these docs use, each defined once
- building and installing it - [install](#install), below, and the README's [Develop](../../README.md#develop) section

Its primary verb is `gro run <file>`, which runs one module graph with no ambient authority.
Code in it reaches the OS only through a host module some module imports.
Where that module needs a grant, the run must hold it, by default or by a flag.
A package's import also needs the policy file to accept it, except under `-A`.
`gro eval` is its confined one-shot sibling, evaluating a module to data.

`gro` names this runtime, as `node` names Node.
The npm package's TypeScript version keeps working on Node beside it until the runtime replaces it, and both run as `gro`.
So where which one runs matters, these docs use three names:

- **gro** is the runtime. A `gro` command described as boxed, granted, or refused runs on it.
- **the Node gro** is the TypeScript version.
- **the binary** is only the executable file: its size, what's embedded in it, building or installing it.

gro also runs Gro's own workflow: tasks, gen, and config ([below](#gros-workflow-on-the-runtime)).
It's meant to grow into the toolchain for the whole Fuz stack,
including the server side of [fuz_app](https://github.com/fuzdev/fuz_app),
which keeps supporting Node and Bun beside it.

## Why

The runtime started as an exit.
The Fuz stack ran on two runtimes it doesn't own,
Node for Gro and the tools it wraps like SvelteKit and Vite,
and Deno for scripts, tests, and evaluating config it didn't trust under permission flags.
When [Cloudflare bought Deno](https://deno.com/blog/cloudflare) and put the runtime on bug and security fixes
until its end of life in October 2027, everything on it had to move.
The scripts and tests went to Node.
The sandbox was the part worth owning,
since a security boundary is the last thing to leave on a runtime with a fixed end of life,
and the first thing to want by default instead of by flag.

That forced the question of what runtime the stack wants, and the answer was smaller than either.
Gro already runs the stack's TypeScript in process (tasks, gen files, and config) through its Node loader.
The runtime is that loader becoming the host, on the pieces that outlive the sale
([rusty_v8](https://github.com/denoland/rusty_v8), which Cloudflare keeps maintaining,
and [deno_core](https://crates.io/crates/deno_core) as a bootstrap, kept thin, as [Design](#design) says).
One runtime we own in place of two we don't, and one embeddable host for the toolchain.
It also couldn't be Deno with different defaults:
the model the stack wants, authority by import with nothing ambient,
is one Deno can't make its default without breaking its users
([compared to Deno](#compared-to-deno-node-and-bun)).
The sandbox was built first, as `gro eval`, long before Gro runs on itself.

It isn't a Deno replacement for everyone.
Code that needs Node keeps running on Node,
and the Node tools the stack still uses run as subprocesses until each is replaced.
It isn't only a JS sandbox either, since V8 runs WASM and the same grants confine
any language compiled to it (see [polyglot confinement](#what-the-design-opens-up)).

## The model in a page

[authority](authority.md) is the full statement; this is its shape.

- **Authority enters by import.** The host modules (fs, spawn, watch, net, and the process modules) are the only way to the OS,
  and each import of one is a visible edge in the graph.
  No global carries authority: `fetch` is `net.fetch`, an import.
  So what a run can reach is a fact of its import graph and its grants.
  When a dependency bump newly imports a host module, that's a new edge, attributed to the package.
- **The source proposes, the policy file authorizes.** What a package's modules import is what it asks for.
  The committed [policy file](authority.md#the-policy-file), `gro.policy.json`, records what a person accepted, written by hand.
  So far it can accept a package `args`, `exit`, `stdout`, `stderr`, `fs`, and `net`.
  `gro check` on gro infers what the packages it runs need.
  Like a lockfile check, it fails before any JS runs on a need the file could accept and doesn't.
  The loader checks every edge as it links, and an `import()`, literal or computed, when it's called,
  so the policy holds where a static walk can't see.
- **Nothing to declare for the common case.** A run's own modules read the project's tree and write to the terminal with no flag,
  and a command of Gro's writes its own write roots.
  On `gro run`, a write, an env variable, a program, the network, or a read outside the project takes a flag for that run ([run](run.md#usage)).
  A dependency that imports a host module that needs a grant takes an entry in the policy file.
  The rest is designed:
  - A task's or a script's entry in the policy file declares its writes in the project, its programs, and the public env names it reads, accepted in review.
  - What reaches past the project's box, like a read outside the project, a private env name, or the network, also waits for this machine's acceptance.
  - The runtime's own `fs` denies `.env*`, credential files, and writes under `.git` or `node_modules` by default.
    A tool opens files itself, so it never meets that check.
    Today the box of a command of Gro's refuses those writes at the kernel, but for the tool directories in `node_modules`, and leaves `.env*` readable.
- **Three run kinds.**
  - _Hermetic_ runs have no network or spawn, their clock and randomness are fixed or denied, and every read is recorded, so they replay.
    `gro eval` is hermetic, with the gaps [eval](eval.md#the-graph) lists, and Gro's gen files are designed to be.
  - _Confined_ runs are bounded by their grants. This is the default.
    Today a gen file runs confined on gro, holding `gen`'s grants, and unconfined on the Node gro.
  - _Unconfined_ runs are `-A` and, as designed, the named phases, like those that push and use credentials.
- **Handles, narrowed and handed down.** A host module exports a handle: a directory, a program, or `net` bound to hosts.
  You narrow the handle and pass it as a parameter, so authority is visible wherever it's used,
  and library code takes it as a parameter rather than importing it ([host modules](host_modules.md#where-to-import-them)).
- **A kernel box under it.** On Linux a coarser form of the grant set becomes Landlock and seccomp rules for the whole run and every child.
  So an op-check bug, an engine escape, or a spawned tool still lands in a box.
  A child gets the project read-only. It writes only its own tool directories, its own temporary directory,
  and what `--allow-run-write=` names for it ([box](box.md#a-box-for-each-tool)).
- **No prompts.** A denial never asks a question mid-run. Its hint names the fix, a flag or a policy-file entry.
  As designed, the fix is a fixed command that recomputes the diff.
  - A denial in the entry's static graph fires at link time, before any confined code has written to your terminal.
  - A denial in a graph an `import()` loads fires at that call.
  - A scoped check inside a grant fails at the call, and fails the run too, so a `try/catch` can't hide it.
    That's built for `env`, `fs`, `spawn`, and what the code itself asks of `net`, and designed for the modules to come.
- **The bound against a hostile dependency** is the run's whole grant set and the kernel box, not the realm.
  Every module in the realm shares its prototypes, so a package can patch one and catch what another passes through it.
  Attributing imports catches overreach, and the box bounds deliberate code ([threat model](authority.md#threat-model)).

## Design

The runtime prioritizes, in order:

1. Security: no ambient authority, confinement as the default, and a kernel box under it.
   A gate suite of escape probes measures it, the way the bench measures speed.
2. Web-standards conformance, to the WinterTC minimum common API less `fetch`.
   `fetch` is the API's one member that carries authority, and security comes first, so here it's an import, `net.fetch`.
   The API's WPT subset grades conformance, with the harness supplying `fetch` from `net`.
3. Developer control and ergonomics, since a boundary that's painful gets bypassed.
   There are no prompts and nothing to declare for code that only reads its project's files,
      and every default can be widened (`-A`, a blanket net grant, the JIT flag for eval).
4. Speed, startup first, since short-lived runs dominate an agent-driven loop.
   It's measured against Node, Deno, and Bun on the same workloads, and no regression against its own history is accepted.
   The bench reports the comparison, and a person makes the call.
5. Binary size and memory.

Staying simple and small is overarching, since the security story depends on
a surface small enough to audit, where every path out of the run is an import.

Gro runs on V8, as Node and Deno do, so steady-state compute will be at parity, version for version.
The wins are around the engine: startup, loading, caching, and work avoided.

Gro trades some hardening for speed and compatibility by default: it has one realm, the JIT is on for runs, and the intrinsics are mutable.
Lockdown, which freezes the intrinsics of confined runs, is designed ([authority](authority.md#open-questions)).
The defaults are safe against overreach, and the user decides when to widen them.

Gro's own APIs take the safer behavior by default and make the other explicit:

- A write refuses a final symlink unless you pass `follow: true`.
- An open never waits on a FIFO or opens a device ([fs](fs.md#links-times-and-modes)).
- The console prints `<redacted>` for what may be a credential, and the object keeps the value ([run](run.md#the-console)).
  That covers:
  - a header whose name can mean a credential, and a string in a `FormData` or a `URLSearchParams` whose name can
  - a `URL`'s password
  - the query and the fragment of a `Request`'s or a `Response`'s URL, and of a `location` header's value

The runtime is a Rust binary embedding V8 through [rusty_v8](https://github.com/denoland/rusty_v8).
It's bootstrapped on [deno_core](https://crates.io/crates/deno_core) and Deno's web-standards extension crates.
It uses them thinly, behind Gro's own seams, so each piece can be rewritten on its own as measurements justify it.

Each part of the design below says what's built and what's designed:

- **Web standards, not Node compat.** As designed, the API is the
  [WinterTC minimum common API](https://min-common-api.proposal.wintertc.org/) plus a small set of Gro's own host modules, each an explicit import.
  Today gro has the web globals [run](run.md#the-global-scope) lists and the host modules [marked built](host_modules.md#the-modules).
  Every host module also has a Node implementation.

  The running process is one module per kind of authority it carries, so each is imported on its own, and granted on its own where it needs a grant
  ([the process modules](process_modules.md)).

  There's no `node:*`, no `npm:`, no CommonJS, no N-API, and no `process` global.
  That break is what makes the security model enforceable.
  Node's API hands every module ambient authority (`process`, `require`, and `node:fs` are reachable from anywhere),
  so a compat layer would bring it back.
  The break also declines the years of work Bun and Deno each spent on Node compat.

  There's no runtime namespace either, and no global carries authority:
  beyond the web's pure globals, everything is an import, `fetch` included.
  Gro doesn't take web functionality away, it makes it controllable.
  An API that carries authority is an import, never banned, and only narrower run kinds like hermetic add constraints.
  Which web APIs Gro implements beyond that set is decided one at a time.
- **Strict ESM resolution, no legacy algorithm** (built).
  - Relative and absolute specifiers resolve as URLs with mandatory extensions: no probing, no directory index, and no `main`.
  - Bare specifiers resolve through the `exports` of a package found by walking `node_modules`, to files only.
    The conditions are fixed: `gro`, `import`, and `default`, and outside `gro eval` also `development` unless `NODE_ENV` is `production`.
  - `#` specifiers resolve through the nearest `package.json`'s `imports`, to files only.
  - A package without `exports`, or one that's CommonJS, fails loudly with the reason and the fix.
  - Code comes from files on disk only, never `https:`, `jsr:`, or `npm:` imports, and Gro never pre-bundles a project's dependencies.

  Otherwise it follows Node's algorithm, departing where Node guesses, reads past the project,
  or substitutes a pattern unchecked ([resolver](resolver.md)).
- **TypeScript by type stripping only** (built). [tsv](https://github.com/fuzdev/tsv) strips types in process.
  It preserves every position, so stack traces point at the TS source with no source maps.
  Like Node's stripper it takes erasable syntax only.
  Anything with runtime semantics, like an `enum` or a parameter property, is refused with its position and a fix, never transformed
  ([typescript](typescript.md)).
- **No ambient authority.** The grant set is a constructor argument of the runtime, empty by default, not process-level flags checked at call time.
  Host modules are imports, the network included, and the module loader is the boundary.
  So an ungranted module fails at link time, not at the first call.
  That check is built, and so are [the grant flags](run.md#usage) of the host modules built so far.
  As designed, the global object is also sealed after bootstrap, with named exceptions
  ([authority](authority.md#imports-or-globals) has the trade-off and the how-to).
- **A kernel box** (built). On Linux a coarser form of the grant set also becomes kernel rules for the whole run.
  They're installed before V8 starts a thread, and every child process inherits them.
  - `gro eval` has a fixed box, with no grants to enforce yet ([eval](eval.md#the-box)).
  - A command of Gro's that gro runs has a box derived from the [command's closure](glossary.md#commands-closure) and the grant flags.
  - `gro run` has a box derived from its flags and its entry, except under `-A`, which runs in none.

  In the last two, each program the run starts has a narrower box of its own inside the run's ([box](box.md)).
- **Native code: first-party crates linked in, WASM as the portable path, FFI as a grant.**
  blake3 and tsv are linked into the binary and exposed as builtin modules, `@fuzdev/gro/blake3.ts` and `@fuzdev/gro/tsv.ts` (built).
  Third-party native code arrives as WASM or, as designed, as an embedder's own host modules.

  FFI, calling a native library from JS, is planned as a grant, denied by default.
  The library loads in a confined process of its own, out of reach of the runtime's memory and grants.
  Each call crosses a process boundary, so chatty native work belongs in WASM
  ([polyglot confinement](#what-the-design-opens-up)) or an embedder's host module.

  Loading a library in process isn't currently planned, and feedback on it is welcome in
  [discussions](https://github.com/fuzdev/gro/discussions).
  A measured need could bring it: chatty calls, callbacks into JS, or a library tied to its process.
  It would be a grant of its own, never part of `-A`, shown in the policy diff as leaving the runtime's checks, with the box still around the process.
- **A toolchain, grown by need.** Run and eval are built, and tasks come next ([below](#gros-workflow-on-the-runtime)).
  Then come serving (TCP, TLS, WebSocket), so fuz_app's TS backends run on gro, a test runner, bundled dev and build, and types emitted by gro.
  tsv is linked in as crates (built): its type strip, and, as the `tsv` builtin module, its formatters, import parse, and ignore stacks ([host modules](host_modules.md#tsv)).
  Nothing lands before a consumer needs it.
- **Embeddable** (designed). `gro_runtime` is a library other Rust binaries embed,
  with a registration API for their own host modules, and `gro` is one embedder.
  The registration API is Gro's own, not deno_core's,
  so embedders don't break as the core underneath is rewritten.
  Grants are a constructor argument, so an embedder is confined without flags.
  The crates publish when gro replaces the Node gro.
- **One global gro, pinned per project** (designed). A project declares a compatible range under
  `engines.gro` in `package.json`, and gro fails hard outside it.
  Svelte, Vite, and SvelteKit stay the project's own dependencies, so gro carries Gro itself,
  never the project's compiler or framework.
- **Startup.** Built so far:
  - The host starts from a snapshot.
  - A builtin module's script is outside the snapshot, and runs when a run first imports the module, so a run pays only for the ones it imports.
    It runs from a V8 code cache that the snapshot build makes.
    Some web globals load the same way, when a run first uses one ([run](run.md#the-globals)).
  - V8's compiled code for Gro's own modules, and for the peer files they load, is embedded when the binary is built.
  - A run or an eval that's over exits without tearing its runtime down, and leaves the OS to reclaim it.

  Lazy init of the rest of the host is designed.

  No run writes a code cache, and `gro eval` and hermetic runs never read one for a module.
  If a measurement on third-party graphs shows a cache worth it, a writer outside the box would make it, compiling from source itself.
  Whether unconfined runs get a cache is undecided ([box](box.md#open)).
- **Fewer platform-isms.** URL resolution with no path separators and spawn by argv only, never a shell string, are built.
  As designed, they keep platform differences in a handful of files.

## Compared to Deno, Node, and Bun

One difference makes Gro a new runtime rather than a set of Deno flags: authority enters by import, with nothing ambient.
There's no runtime namespace, no `process`, no `require`, and no `node:*`.
Deno can't make that its default without breaking its users.
The second difference is that the module graph is closed and on disk, never fetched at run time.
Both hold for every run by omission, where Deno's equivalents are flags that hold for the runs that pass them.

[comparison](comparison.md) has the full account: the design differences from Deno,
[what moving a script from Deno changes](comparison.md#moving-a-script-from-deno),
notes on Node and Bun, and tables by axis with the bench's measured startup and size.

## What the design opens up

- **Every import of authority attributed.** The network is an import, so the policy diff names the package that newly imports it.
  Every other kind of authority works the same way.
  What a root hands to a library shows in the root's code, not in the diff.
  Inside a module, `const {fetch} = net` keeps the web's spelling, and the error for a free `fetch` names the import.
- **Deterministic runs.** Clock and randomness stay the web's globals.
  The run kind sets them (real, denied, or fixed), rather than an import.
  Hermetic runs also pin the time zone and locale, so an eval or another hermetic run replays exactly.
  A hermetic run that awaits reads needs the host to order async completions first, an [open question](authority.md#open-questions).

  As designed, hermetic runs see the project at a fixed root, never this machine's absolute paths, so their output is the same on every machine.
  `gro eval` doesn't yet: its `import.meta.url` is the real path.
- **Memoized runs.** As designed, a hermetic run declares the inputs it may read.
  Its output is keyed by the runtime, its module graph, and the files it actually read, so rerunning it is a cache probe.
  Gro's `gen --check` becomes one.
- **One module graph.** The loader's graph is the only graph.
  It can key caches and invalidation, drive watch, and let a tool list its entries by parsing them instead of executing them, as Gro's task listing would.
- **Cheap separation.** V8 isolates and contexts are cheap in one process.
  So independent runs, like Gro's gen files, can run in parallel with no process spawn, each with its own grants under the process's one kernel box.
  Trust tiers (project, ecosystem, third party) could also get their own frozen intrinsics, in a context per tier, an opt-in on the [roadmap](#gros-workflow)'s future list.
- **Polyglot confinement.** V8 runs WASM, and a WASM module imported as an ES module declares its capabilities by its imports, as a JS module does.
  A module instantiated from bytes at run time gets exactly the import object the JS hands it, which is handing, not a grant.

  So one policy file, one inference, and one kernel box cover every language that targets WASM.
  A tool, a plugin, or an agent's script written in Rust, C, Go, Zig, or Python
  runs under the grants its imports declare, beside the TS that calls it, in one process.
  The WASI shape maps onto it directly: the grant set is the host side of the module's world, and read roots are its preopens.

  Code treated as hostile can go here instead of under a looser grant, so the runtime's scope can grow past JS without widening the boundary.
  WASM needs the JIT, so against an engine exploit it leans on the box more than jitless JS under `gro eval` does.

## Open questions

Security is the north star, and neither it nor speed is finished.
The design's open questions live with the layer they belong to:

- **The authority model's** are in [authority](authority.md#open-questions).
  They are holding a package to its own scope, keeping an agent out of the policy file, deterministic scheduling for replay,
  interposition within one realm, how a package opts out of frozen intrinsics, free names through the global's prototype,
  and which files under the project count as secrets.
- **The kernel layer's** are in [box](box.md#open).
  They include a code cache for unconfined runs, hard links, browser tests, and the other platforms.
- **How a package's reach into the project is accepted.** A package's bare import that resolves into the project root is refused today.
  So a workspace package that imports the app by name, and a tool package that imports the project's config by name,
  wait on workspace support ([resolver](resolver.md#designed)).
- **Whether eval's heap cap bounds one large young object.** Today only its memory cap does ([eval](eval.md#out-of-memory)).

## Gro's workflow on the runtime

Gro's task runner, gen, and config are moving onto the runtime, the milestone the [roadmap](#roadmap) calls Gro on Gro,
as its first large consumer and the shape other tools built on it can take.

What's built:

- **Commands.** `gro <command>` runs a command of Gro's in the run's kernel box. Any first argument but gro's own words ([run](run.md#usage) lists them) is a command.
  1. A native [pre-pass](glossary.md#pre-pass), before any thread starts, reads the [command's closure](glossary.md#commands-closure), the grant flags after the command word, and the project.
  2. gro puts up the box ([how it goes up](box.md#how-it-goes-up)).
  3. gro runs Gro's CLI in it, from a [generated entry](glossary.md#generated-entry).
     Each tool the command starts runs in a box of its own inside the run's ([box](box.md#a-box-for-each-tool)).

  gro answers a bare `gro` and `gro -v` natively, running no JS.
  [task](task.md#a-command-on-gro) has the rules, what the project must install, and the exit codes.
  It also has the [declared differences from the Node gro](task.md#differences-from-the-node-gro). A differential test lets gro's output differ by those alone.
- **Commands left to the Node gro.** A command gro leaves to Node, like `dev`, `build`, `clean`, `check --build`, a project task the policy file doesn't list, or `task`'s listing,
  runs on the Node gro the project installed, after a `note:` line that says why.
  A [fallback](glossary.md#fallback) the project's installed Gro or the host decides is refused, exit 2, unless `GRO_FALLBACK=all`
  ([task](task.md#commands-left-to-the-node-gro), [authority](authority.md#what-the-first-release-is-for)).
- **Project tasks.** `gro task <path>` carries the original TS Gro API forward.
  It runs a project task by its full path, so nothing is searched for, and the builtins stay first-class subcommands like `gro check`.
  It works on the Node gro, and on gro for a task the policy file lists.
- **A listed task's grants.** A listed task runs under the CLI's own grants, those of the builtins its entry lists, and the grant flags ([its tasks](authority.md#its-tasks)).
  Each builtin's `host` is cut from that union by the builtin's own grants, a [guardrail](glossary.md#guardrail) against Gro's own mistakes.
  The project's code in the same realm holds the whole union, which only the native checks and the run's box bound ([threat model](authority.md#threat-model)).
  A Node tool the run starts is held by its box, by paths and the network, not by the grant set.
- **The builtins' grants.** They live in Gro, as each builtin's `task.grants`.
  They're generated into a table the binary carries, and gro reads a command's closure from it before any JS runs ([task](task.md#a-builtins-host-and-grants)).
- **The policy diff.** `gro check` on gro first diffs the committed policy file, natively, in its box, before any JS runs ([authority](authority.md#in-gro-check)).
  - It walks what gro runs from the project: the config, the genfiles, the listed tasks, and Gro's `binary_main`, which every command runs.
  - It infers what the packages they reach need, and fails on a need an entry of the file could accept.
    What no edit to the file accepts prints separately, without failing.
  - `--no-policy_diff` skips the diff. The Node gro's `check` never diffs the file, and says so in one line where the project has one.
- **Listing the policy file.** `gro policy`, on gro alone, prints the same diff by origin, with each kind's chain of imports.
  Then it prints the file against the host modules that installed packages' files import ([authority](authority.md#listing-it)).
  It's a review signal and writes nothing. You record what the diff names by editing the file.

What's designed:

- A listed task's grants are inferred from its graph and from the tasks it invokes by a literal name.
- A command accepts a package into the policy file.
- Gen files are hermetic by default, and the task listing shows each one's run kind.
  So a gen file that stops being hermetic is a reviewed diff, and `gro gen --check` becomes a cache probe.
- `publish`, `deploy`, `commit`, and `changeset` are named unconfined phases, since the first three push and use credentials, and `changeset` installs packages.

## Roadmap

The first target, retiring Deno from the Fuz stack before its end of life
in October 2027 (see [Why](#why)), is met.
Node leaves much later. Until then, third-party Node tools (Vite, vitest, eslint, svelte-check) run as Node subprocesses.
Under a command gro runs itself, each is in a kernel box of its own. `dev` and `build`, which run Vite, run on the Node gro.

The runtime and Gro's workflow on it are two tracks, and they meet at Gro on Gro,
where the host modules and grants land with their first consumer.

### The runtime

- [x] Rust workspace and a benchmark harness that times Gro beside Node, Deno, and Bun
      on the same workloads, the baseline every milestone is measured against
- [x] `gro run`, running ESM from disk on V8 with web-standard globals
      and a startup snapshot
- [x] TypeScript by tsv's type strip, in process
- [x] strict package resolution, through `node_modules` by `"exports"` up to the project root,
      with `"type": "module"`, and `#` imports to files
- [x] origin containment in the resolver ([resolver](resolver.md#departures-from-node)),
      keeping every module inside its project's or package's root,
      and the loader reading only the file the resolver found
- [x] `gro eval`, a confined, deterministic one-shot eval of a TS module to JSON
      under the box, for any tool that evaluates config;
      zap evaluates its config on it, replacing Deno for config eval in the Fuz stack
- [ ] the security gate, a suite of escape probes run under every grant set ([built so far](#the-security-gate-so-far)).
      It grows from `gro eval`'s acceptance tests, and every milestone after passes it. It's to have:
  - an oracle, every web global and member classified by the three tests for [authority](glossary.md#authority-globals)
  - handle probes: a narrowed handle can't be widened back, one handle can't reach another,
    and a transferred or revoked one is dead in its old holder
  - probes for a symlink and a hard link out of the roots, each killed syscall, a same-realm `then` patch,
    an escape sequence in confined output, and a child reaching a unix socket
  - the type strip fuzzed over real packages, since it runs on `node_modules`
- [ ] startup: Gro's own code embedded in the binary, stripped at build time and loaded when a run first imports it,
      with V8's code cache of it and of the peer files it loads made at build time.
      Host init is lazy, and no run writes a code cache ([design](#design) says what's built)
- [ ] the seal on the global object, with named exceptions
- [ ] lockdown, freezing the intrinsics of every confined run, prototyped and built after the first release ([authority](authority.md#open-questions)).
      Until it lands, the directories and hosts accepted for a package are guardrails.
      A package accepted nothing can patch a shared prototype and catch what an accepted one passes through it
- [ ] the host modules (fs, spawn, watch, net, and the process modules), the grants, and the policy file, enforced,
      with the box under every run and its children, landing with Gro on Gro ([status](status.md) has what's built of each)
- [x] each tool in a box of its own inside the run's, writing only the directories the grants table names for it
      ([box](box.md#a-box-for-each-tool))
- [ ] the first release, Gro running on this runtime, for Linux x86_64.
      The tool that installs it records the binary's hash as a pin,
      which the caller of `gro eval` verifies before every spawn ([install](#install))
- [ ] macOS and Windows builds, each with its own sandbox design
- [ ] binary-only, where gro replaces the Node gro's CLI, the npm package carries types, and the crates publish
- [ ] serving and types from gro, so fuz_app's server side runs on Gro

### Gro's workflow

- [x] on the Node gro, `gro task <path>` replaces the bare `gro <name>` task search
      and the loader is strict, so the scripts the Deno exit ported were written once, in the final shape
- [x] on gro, `gro check` diffs the policy file's packages and listed tasks against what the modules gro runs reach.
      It fails on what needs acceptance, and reports each acceptance nothing gro runs needs.
      The diff walks no `gro run` script, so check that none needs an acceptance before you prune it
- [ ] on the Node gro, a lint generated from the authority table,
      refusing free authority globals in code meant for the runtime, a portability check
- [x] the Deno exit: config eval is on `gro eval`, and the stack's other Deno uses moved to Node,
      `deno task` becoming npm scripts or gro tasks
- [ ] Gro on Gro, with tasks, gen, and check running on the runtime and enforcing the policy file
      ([status](status.md#gros-commands) has the commands gro runs so far; the CLI passes every host module)
- [ ] bundled dev and build on the same host, and Vite leaves the loop
- [ ] a test runner on the runtime, and with serving, Node leaves the stack's toolchain

Future (unknown order):

- FFI as a grant, in its own confined process
- the `fixed` and `seeded` determinism modes beyond eval's `deny`,
  and memoized hermetic runs, gen first
- owning the core, replacing deno_core's pieces one at a time, measured
- `net.WebSocket` and `net.EventSource` on the `net` handle, and the rest of Web Crypto (`SubtleCrypto` past `digest`), each as a consumer needs it
- other web APIs that carry authority (storage, workers, by-name channels), each an import if Gro implements it
- size: filtered ICU data, V8 build flags
- V8 contexts per package or trust tier with frozen intrinsics, as an opt-in hardening tier, never the default

Maybe later or never:

- a custom V8 build

### The security gate so far

Built so far of the security gate:

- **The escape suite's kernel and realm batteries**, run from each place code runs, under `gro run` and under each command that runs on gro.
  The grant sets are enumerated from the grants table, with a vantage for each plan, program box, and command.
- **Every route to a host module**, tried from each origin.
- **Single probes:** a symlink and a hard link out of the roots, a same-realm `then` patch, and a child reaching a unix socket.
- **Syscalls:** the killed ones sampled by family, and every call eval's filters refuse, made under them.
- **Handles:** every method of every kind of handle, called on each other kind and on forgeries of its own.
- **Imports:** the static imports Gro reads of a module, compared with those V8 requests.
  That runs over Gro's own source in every test run, and over real packages by hand.
- **The [authority map](authority.md#the-authority-map)** of every member in each kind of run, with the forgeries of its hooks and slots.

## Install

No binary release is attached yet, so build it from source, for Linux x86_64
([quickstart](quickstart.md#get-the-binary) lists what the build needs):

```bash
cargo xtask build --release   # makes target/gro_snapshot/release/fgro, its startup snapshot, Gro's own code, and its code caches embedded
```

The built file is `fgro`, so it never collides with a `gro` on `PATH` during development, and it prints `gro`.
Install it to a path you update deliberately, since a caller that pins the binary
records the hash of that file.
The pending [changesets](../../.changeset) say what gro built from `main` does.

The box needs Linux 6.12 or later, with Landlock on. Without it:

- `gro eval` is refused ([eval](eval.md#usage)).
- `gro run` is refused, or under `GRO_FALLBACK=all` runs in no box ([run](run.md#what-a-run-reaches)).
- A command of Gro's is refused, or under `GRO_FALLBACK=all` runs on the Node gro ([Gro's workflow](#gros-workflow-on-the-runtime)).

The binary has no version or tag of its own.
The first published version will be Gro running on this runtime ([roadmap](#roadmap)), and will need glibc 2.36 or later.
The binary will be attached as `gro` to the GitHub Release of the npm package's own tag, `v<version>`. The npm package won't carry it.

### Pin it for zap

zap takes the binary by absolute path on every command that evaluates a config, from `ZAP_GRO` or `--gro`.
Under `sudo`, which resets the environment, only `--gro` works.
`zap lock` records the pin: it hashes that binary (blake3) and writes the hash to the project's `zap.lock`.

```bash
install -D -m 755 target/gro_snapshot/release/fgro ~/.zap/bin/fgro
export ZAP_GRO="$HOME/.zap/bin/fgro"   # bash / zsh; in fish: set -gx ZAP_GRO ~/.zap/bin/fgro
zap lock   # in the zap project's directory
```
