# runtime

> Gro's experimental JS runtime: a Rust binary on V8 with granular control over what code can reach;
> why it exists, the model in a page, the design, and the roadmap

> **status**: experimental, with the direction settled and the design in progress.
> Built today, for x86_64 Linux alone (its crates refuse to compile for another OS), as `gro`, beside the Node gro:
>
> - `gro run <file>` runs a JS or TypeScript module from disk on V8, using Deno's libraries,
>   with strict resolution and origin containment, in a kernel box with every program it starts ([run](run.md))
> - `gro eval <module>` evaluates one to JSON data, jitless, with the clock and randomness denied,
>   its heap, memory, and time limited, and its process in a kernel box read-only to its project
>   ([eval](eval.md))
> - `gro <command>` runs a command of Gro's, like `gro check`, from Gro's own code embedded in the binary,
>   its grants read natively from the command's closure, in the run's kernel box with every tool it starts,
>   or runs the project's Node gro and says why
>   ([Gro's workflow](#gros-workflow-on-the-runtime))
>
> Designed, not built: the host modules not marked built in [host modules](host_modules.md#the-modules) (`net`, `watch`, and `stdin`;
> every host module exists as its Node implementation), the grant flags beyond those listed in [run](run.md#usage),
> the policy file past what [it accepts so far](authority.md#the-policy-file), and the seal on the global object.
> Until they land, `gro run` gives code no API past its own module graph, the console, and the builtin modules [host modules](host_modules.md#the-modules) marks built.
> `gro run` and a command of Gro's run in the run's box, and each program they start in a narrower box of its own inside it, so a program a run grants is bounded by those boxes' rules
> ([box](box.md#gro-run)), not by the grants; neither process is limited, and `gro run -A` runs in no box, an ordinary process with your user's authority.
> The [roadmap](#roadmap) marks what's built, the design doesn't have every answer yet
> ([open questions](#open-questions)), and feedback is welcome in [discussions](https://github.com/fuzdev/gro/discussions).

The runtime's docs:

- [quickstart](quickstart.md) - the short path in: what gro needs, building it, a confined run, a package's grant, and `gro check` in its box
- [runtime](runtime.md) (this doc) - why it exists, the model in a page, the design, and the roadmap
- [authority](authority.md) - the security model: grants and the policy file, run kinds, what holds by construction, the threat model, imports or globals
- [box](box.md) - the kernel layer under the runtime's checks: what Landlock and seccomp hold and can't, the one namespace the box takes, the box a command of Gro's runs in and the one each tool runs in inside it, the terminal, and limits
- [run](run.md) - the reference for `gro run` as built today: what loads, the globals, errors, and exit codes
- [eval](eval.md) - the reference for `gro eval` as built today: the engine and its limits, determinism, the protocol, the box, the driver, the serializer, the envelope, the graph, and exit codes
- [host modules](host_modules.md) - the imports that reach the OS: `fs`, `spawn`, `net`, `watch`, and the process modules, how to hand them down, and the Node implementation's gaps
- [resolver](resolver.md) - how module specifiers resolve, and the departures from Node
- [typescript](typescript.md) - the type strip: erasable syntax only, and what's refused
- [comparison](comparison.md) - against Node, Deno, and Bun, with the measured startup and size
- [glossary](glossary.md) - the terms these docs use, each defined once
- building and installing it - [install](#install), below, and the README's [Develop](../../README.md#develop) section

Gro is becoming its own JS runtime, a Rust binary that embeds V8,
built on web standards instead of Node compat,
with granular control over what code can reach.
As designed, a run is confined by default:
its code reaches only what it imports or is handed,
so what a run can reach is a static fact about its import graph, its [policy file](glossary.md#policy-file), and any flags the run is given,
reviewed like a lockfile.
Runs can be [hermetic](glossary.md#hermetic) too, with clock and randomness fixed or denied,
so what a run depends on is known and it's designed to replay and cache (`gro eval` does today, with the gaps [eval](eval.md#the-graph) lists).
It's designed to make what your dependencies and your agents can reach visible, reviewable, and bounded.

Its primary verb is `gro run <file>`,
which runs one module graph with no ambient authority,
reaching nothing the graph didn't import, its flags didn't grant, or the policy file didn't accept.
`gro eval` is its confined one-shot sibling, evaluating a module to data.
`gro` names this runtime, as `node` names Node.
Until it replaces the npm package's TypeScript version, that version keeps working on Node beside it, and both run as `gro`,
so these docs say gro for the runtime and "the Node gro" for the TypeScript version where which one runs matters;
"the binary" is only the executable file (its size, what's embedded in it, building or installing it),
and a `gro` command they describe as boxed, granted, or refused runs on gro, never on the Node gro.

It starts with `gro eval`, then runs Gro's own workflow (tasks, gen, and config,
[below](#gros-workflow-on-the-runtime)),
and grows into the toolchain for the whole Fuz stack,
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
  each a visible edge in the graph, and no global carries authority: `fetch` is `net.fetch`, an import.
  So what a run can reach is a fact of its import graph and its grants, and a dependency bump that newly imports a host module
  is a new edge, attributed to the package.
- **The source proposes, the policy file authorizes.** What a package's modules import is what it asks for,
  and the committed [policy file](authority.md#the-policy-file), `gro.policy.json`, records what a person accepted, by hand
  (built for the package grants that scope nothing and `fs`).
  `gro check` on gro infers what the packages it runs need and fails, before any JS, on a need the file could accept and doesn't (built),
  the same cadence as a lockfile. The loader enforces every edge at link time, literal or computed,
  so the policy holds where a static walk can't see.
- **Nothing to declare for the common case.** A run's own modules read the project's tree and write to the terminal with no flag,
  and a command of Gro's writes its own write roots (built);
  on `gro run` a write, an env variable, a program, or a read outside the project takes a flag for that run ([run](run.md#usage)),
  and a host module a dependency imports takes an entry in the policy file.
  As designed, declared write roots and public env names need no acceptance, and the network, processes, reads outside the project, and private env names wait for it;
  `.env*`, credential files, and writes under `.git` or `node_modules` are designed to stay denied short of `-A`
  (the box a command of Gro's runs in refuses those writes at the kernel, and leaves `.env*` readable).
- **Three run kinds.** Hermetic (no network or spawn, clock and randomness fixed or denied, every read recorded, replays),
  confined (bounded by grants, the default), and unconfined (`-A` and the named phases that push and use credentials).
  `gro eval` is hermetic, with the gaps [eval](eval.md#the-graph) lists, and Gro's gen files are designed to be;
  today a gen file runs confined on gro, holding `gen`'s grants, and unconfined on the Node gro.
- **Handles, narrowed and handed down.** A host module exports a handle (a directory, a program, `net` bound to hosts)
  that's narrowed on the value and passed as a parameter, so authority is visible at every use site
  and library code takes it as a parameter rather than importing it ([host modules](host_modules.md#where-to-import-them)).
- **A kernel box under it.** On Linux a coarsening of the grant set becomes Landlock and seccomp rules
  for the whole invocation and every child, so an op-check bug, an engine escape, or a spawned tool still lands in a box;
  children get the project read-only and only their own tool directories and temporary directory writable ([box](box.md#a-box-for-each-tool)).
- **No prompts.** A grant denial fires at link time, before any confined code has written to your terminal
  (scoped checks inside a grant fail at the call and are reported, failing the run, so a `try/catch` can't hide them:
  built for `env`, `fs`, and `spawn`, designed for the modules to come),
  and the fix is a flag or a policy-file entry the hint names (as designed, a fixed command that recomputes the diff), never a question mid-run.
- **The bound against a hostile dependency** is the invocation's whole grant set and the kernel box, not the realm:
  one realm shares its prototypes, so attribution catches overreach and the box bounds the deliberate
  ([threat model](authority.md#threat-model)).

Of all this, the omissions are built (gro has no runtime namespace, no Node compat, no remote imports, and no authority globals),
`gro eval`'s box is built, the link-time grant check is built, over the builtin modules [host modules](host_modules.md#the-modules) marks built, which are its only host APIs,
the grant flags [run](run.md#usage) lists are built, the run's box is built for every command of Gro's and every `gro run` but `-A`, on gro where the box can go up,
the [policy file](authority.md#the-policy-file) is built for the package grants that scope nothing and `fs`,
and the rest of the host modules, the other grant flags, the rest of the policy file, and the seal are designed.

## Design

The runtime prioritizes, in order:

1. security, with no ambient authority, confinement as the default, and a kernel box under it,
   measured by a gate suite of escape probes the way speed is measured by the bench
2. web-standards conformance, to the WinterTC minimum common API less its one member that carries authority,
   `fetch`, which is an import here (`net.fetch`) because security comes first;
   graded by its WPT subset, with the harness supplying `fetch` from `net`
3. developer control and ergonomics, with no prompts, nothing to declare for code that only reads its project's files and writes its declared write roots,
   and a way to widen beside every default (`-A`, a blanket net grant, the JIT flag for eval),
   since a boundary that's painful gets bypassed
4. speed, startup first, since short-lived invocations dominate an agent-driven loop,
   measured against Node, Deno, and Bun on the same workloads,
   with no regression against its own history accepted
   (the bench reports the comparison, and a person makes the call for now)
5. binary size and memory

Staying simple and small is overarching, since the security story depends on
a surface small enough to audit, where every path out of the run is an import.
Gro runs on V8, as Node and Deno do, so steady-state compute will be at parity, version for version,
and the wins are everything around the engine (startup, loading, caching, work avoided).
Gro trades some hardening for speed and compatibility by default: one realm, intrinsics left mutable, the JIT on for runs.
The defaults are safe against overreach, and the user decides when to widen them.

The runtime is a Rust binary embedding V8 through [rusty_v8](https://github.com/denoland/rusty_v8).
It's bootstrapped on [deno_core](https://crates.io/crates/deno_core)
and Deno's web-standards extension crates, used thinly behind Gro's own seams
so each piece can be rewritten on its own as measurements justify it.
Each bullet marks what's built; anything unmarked past the omissions is designed.

- **Web standards, not Node compat.** The API is designed as the
  [WinterTC minimum common API](https://min-common-api.proposal.wintertc.org/)
  (today gro has the subset [run](run.md#the-global-scope) lists)
  plus a small set of Gro's own host modules
  (fs, spawn, watch, net, and the process modules; built today as their Node implementation, and on gro only the ones
  [host modules](host_modules.md#the-modules) marks built),
  each an explicit import.
  The running process is one module per kind of authority it carries,
  so each is its own import and its own grant ([the process modules](host_modules.md#the-process-modules)).
  No `node:*`, no `npm:`, no CommonJS, no N-API, and no `process` global.
  The break is what makes the security model enforceable.
  Node's API hands every module ambient authority (`process`, `require`, and `node:fs`
  are reachable from anywhere), so a compat layer would bring it back.
  It also declines the years of work Bun and Deno each spent on Node compat.
  Nor is there a runtime namespace, and no global carries authority:
  beyond the web's pure globals, everything is an import, `fetch` included.
  Gro doesn't take web functionality away, it makes it controllable:
  an API that carries authority is an import, never banned,
  and only narrower run kinds like hermetic add constraints, for what they buy.
  Which web APIs Gro implements beyond that set is decided one at a time.
- **Strict ESM resolution, no legacy algorithm** (built). Relative and absolute specifiers
  resolve as URLs with mandatory extensions, with no probing, no directory index, and no `main`.
  Bare specifiers resolve through a package's `exports` with a fixed condition set
  (`gro`, `import`, `default`, and `development` in a run of `gro <command>` unless `NODE_ENV` is `production`), walking `node_modules`, and `#` specifiers through the nearest `package.json`'s `imports`,
  to files only.
  A package without `exports`, or one that's CommonJS, fails loudly with the reason and the fix.
  Code comes from files on disk only, never `https:`, `jsr:`, or `npm:` imports,
  and Gro never pre-bundles a project's dependencies.
  Otherwise it follows Node's algorithm, departing where Node guesses, reads past the project,
  or substitutes a pattern unchecked, and [resolver](resolver.md) has the full rules.
- **TypeScript by type stripping only** (built). [tsv](https://github.com/fuzdev/tsv) strips types in process,
  preserving every position, so stack traces point at the TS source with no source maps.
  Like Node's stripper it takes erasable syntax only, so anything with runtime semantics
  (an `enum`, a parameter property) is refused with its position and a fix, never transformed.
  [typescript](typescript.md) has the rules, the refused list, and the file types.
- **No ambient authority** (the link-time check and the grant flags [run](run.md#usage) lists built; the other grant flags and the seal designed). The grant set is a constructor argument of the runtime,
  empty by default, not process-level flags checked at call time.
  Host modules are imports and the module loader is the boundary,
  so an ungranted module fails at link time, not at the first call.
  The network is an import too, never a global, and the global object is sealed after bootstrap
  with named exceptions ([authority](authority.md#imports-or-globals) has the trade-off and the how-to).
- **A kernel box.** On Linux a coarsening of the grant set also becomes kernel rules for the whole invocation,
  installed before V8 starts a thread and inherited by every child process.
  Installed for `gro eval`, as a fixed box with no grants to enforce yet, and for every command of Gro's on gro, as the run's box,
  derived from the command's closure and the grant flags, with each tool it starts in a box of its own inside it, and for `gro run`, derived from its flags and its entry
  ([eval](eval.md#the-box) has eval's exact walls; [box](box.md) has what each layer holds, the one namespace the box takes, and the run's walls).
- **Native code: first-party crates linked in, WASM as the portable path, FFI as a grant.**
  blake3 and tsv are exposed as builtin modules (`@fuzdev/gro/blake3.ts`, `@fuzdev/gro/tsv.ts`), with no boundary to cross.
  Third-party native code arrives as WASM, or as an embedder's own host modules.
  FFI (calling a native library from JS) is planned as a grant, denied by default,
  with the library loaded in its own confined process, out of reach of the runtime's memory and grants.
  Its calls cross a process boundary, so chatty native work belongs in WASM
  ([polyglot confinement](#what-the-design-opens-up)) or an embedder's host module.
  In-process loading isn't currently planned, and feedback on it is welcome in
  [discussions](https://github.com/fuzdev/gro/discussions):
  if a measured need brings it (chatty calls, callbacks into JS, a library tied to its process),
  it comes as a grant of its own, never part of `-A`,
  shown in the policy diff as leaving the runtime's checks, with the box still around the process.
- **A toolchain, grown by need.** Run and eval (built) and tasks come first,
  then serving (TCP, TLS, WebSocket) so fuz_app's TS backends run on it,
  a test runner, bundled dev and build, and types emitted by gro.
  tsv is linked in as crates (built): its type strip, and its formatters, import parse, and ignore stacks as the `tsv` builtin module ([host modules](host_modules.md#tsv)). Nothing lands before a consumer needs it.
- **Embeddable** (designed). `gro_runtime` is a library other Rust binaries embed,
  with a registration API for their own host modules, and `gro` is one embedder.
  The registration API is Gro's own, not deno_core's,
  so embedders don't break as the core underneath is rewritten.
  Grants are a constructor argument, so an embedder is confined without flags.
  The crates publish when gro replaces the Node gro.
- **One global gro, pinned per project** (designed). A project declares a compatible range under
  `engines.gro` in `package.json`, and gro will fail hard outside it.
  Svelte, Vite, and SvelteKit stay the project's own dependencies, so gro carries Gro itself,
  never the project's compiler or framework.
- **Startup.** A snapshot of the host (built) and lazy host init,
  built for the builtin modules: a module's script is outside the snapshot, run when a run first imports its module,
  from V8's cache of it that a snapshot build makes, so a run pays for the ones it imports.
  A run or an eval that is over exits without tearing its runtime down (built), leaving the OS to reclaim it.
  A code cache entry is code to V8, so who writes the cache, and that a peer file's is handed only to the code it was made from, is the whole defense,
  and no run writes one: Gro's own code is embedded in the binary, its types stripped when the binary is built,
  with V8's cache of each of its modules, every function compiled when the binary is built, from the binary's own startup snapshot,
  which a run hands V8 when it first imports the module (built for `gro run` and `gro <command>`),
  and V8's cache of each file of Gro's peers that its modules load, the files `src/peer_cache.json` pins by BLAKE3,
  which a run that has loaded Gro's library hands V8 for a file it loads from disk only when its code is the code the build compiled,
  matched by length and BLAKE3, so another version or a changed file compiles from source (built);
  each cache carries the binary's trust, as the snapshot does, and only the build writes it: no protection,
  as whoever writes the binary or the build's output chooses what V8 reads, and handing a peer's cache to other bytes takes a BLAKE3 second preimage;
  `gro eval` and hermetic runs never read a module's cache.
  A writer outside the box, compiling from source itself, is the route if a measurement on third-party graphs shows a cache worth it,
  and a cache for unconfined runs is undecided ([box](box.md#open)).
- **Fewer platform-isms** (designed). URL resolution with no path separators (built) and argv-only spawn
  (never a shell string, as the Node `spawn` host module already is) keep platform differences in a handful of files.

## Compared to Deno, Node, and Bun

[comparison](comparison.md) has the full account,
with the design differences from Deno in prose, [what moving a script from Deno changes](comparison.md#moving-a-script-from-deno),
notes on Node and Bun, and the same ground as tables by axis, with the bench's measured startup and size.
The ingredients are mostly shared.
The difference that makes Gro a new runtime rather than a set of Deno flags
is one Deno can't make its default without breaking its users:
authority enters by import, with nothing ambient
(no runtime namespace, no `process`, no `require`, no `node:*`),
so what a run can reach is a fact about its code, not its command line,
with no exception for the network.
The second is that the module graph is closed and on disk, never fetched at run time.
Both are guarantees by omission, so they hold for every run,
where Deno's equivalents are flags that hold for the runs that pass them.
The rest, like the kernel box, no prompts, and deterministic runs,
are defaults Deno could adopt without breaking anyone, and Gro's design turns them on;
with Deno in maintenance until its end of life in October 2027 ([Why](#why)), we don't expect them to land there.
Gro's checks are, like Deno's, in-process checks, and the difference there is where authority enters;
under them `gro run` and a command of Gro's on gro run in the kernel's box, each program they start in a narrower one.

## What the design opens up

- **Every import of authority attributed.** With the network an import, the policy diff names the package
  that newly imports it, for every kind of authority alike (what a root hands to a library shows in the root's code, not the diff), and `const {fetch} = net` keeps the web's
  spelling inside a module; the error for a free `fetch` names the import.
- **Deterministic runs.** Clock and randomness stay the web's globals,
  set per run kind (real, denied, or fixed) rather than imported,
  and hermetic runs pin the time zone and locale,
  so an eval or other hermetic run replays exactly
  (for one that awaits reads, once the host orders async completions, an [open question](authority.md#open-questions)).
  Hermetic runs are designed to see the project at a fixed root, never this machine's absolute paths,
  so their output is the same on every machine (`gro eval` doesn't yet: its `import.meta.url` is the real path).
- **Memoized runs.** A hermetic run declares the inputs it may read,
  and its output is keyed by the runtime, its module graph, and the files it actually read,
  so rerunning one is a cache probe (Gro's `gen --check` becomes one).
- **One module graph.** The loader's graph is the only graph.
  It keys caches and invalidation, drives watch,
  and lets a tool list its entries by parsing instead of executing them (Gro's task listing).
- **Cheap separation.** V8 isolates and contexts are cheap in one process,
  so independent runs (Gro's gen files) can run in parallel, each with its own grants under the process's one kernel box, with no process spawn,
  and trust tiers (project, ecosystem, third party) could get their own frozen intrinsics
  (per-tier contexts, an opt-in on the roadmap's future list).
- **Polyglot confinement.** V8 runs WASM, and a WASM module imported as an ES module
  declares its capabilities by its imports, the same thing a JS module's imports are
  (one instantiated from bytes at run time gets exactly the import object the JS hands it, which is handing, not a grant).
  So one policy file, one inference, and one kernel box cover every language that targets WASM,
  and a tool, a plugin, or an agent's script written in Rust, C, Go, Zig, or Python
  runs under the grants its imports declare, beside the TS that calls it, in one process.
  The WASI shape maps onto it directly, with the grant set as the host side of the module's world
  and read roots as its preopens.
  This is where code treated as hostile can go instead of under a looser grant,
  which is what lets the runtime's scope grow past JS without widening the boundary;
  WASM needs the JIT, so against an engine exploit it leans on the box more than jitless JS under `gro eval` does.

## Open questions

Security is the north star, and neither it nor speed is finished.
The design's open questions live with the layer they belong to:

- the authority model's, in [authority](authority.md#open-questions): keeping an agent out of the policy file,
  deterministic scheduling for replay, interposition within one realm and how freezing the intrinsics opts a package out,
  free names through the global's prototype, and which files under the project count as secrets
- the kernel layer's, in [box](box.md#open): the network for a run granted it, a code cache for unconfined runs,
  hard links, browser tests, and the platforms
- **how a package's reach into the project is accepted**: a package's bare import that resolves into the project root
  is refused (built), so a workspace package that imports the app by name, and a tool package that imports the project's config by name,
  wait on workspace support ([resolver](resolver.md#departures-from-node))
- **whether eval's heap cap bounds one large young object**, which today only its memory cap does ([eval](eval.md#the-engine))

## Gro's workflow on the runtime

Gro's task runner, gen, and config move onto the runtime at Gro on Gro ([roadmap](#roadmap)),
its first large consumer and the shape other tools built on it can take.
As designed, except where marked built:

- `gro task <path>` is the workflow layer that carries the original TS Gro API forward,
  running project tasks by full path for explicit resolution,
  while the builtins stay first-class subcommands (`gro check`, `gro dev`) (built on the Node gro, and on gro for a command that needs no [fallback](glossary.md#fallback)).
- A task runs under the union of what the invocation reaches,
  its own graph plus the tasks it invokes by a literal name (`invoke_task`), since every task holds the shared context (config, `invoke_task`).
  Each builtin's `host` is cut from that union by its own grants, a [guardrail](glossary.md#guardrail) against Gro's own mistakes,
  while the project's code in the same realm holds the whole union, which only the native checks and the run's box bound
  ([threat model](authority.md#threat-model)).
  A Node tool the invocation spawns is held by a box of its own inside the run's (built), by paths and the network, not by the grant set.
- `gro check` on gro is the project's check (built): natively, in its box before any JS, it infers what the packages reached by what gro runs from the project need,
  Gro's `binary_main`, which every command runs, the config, the genfiles, and the listed tasks,
  diffs that against the committed policy file, and fails on a need an entry of the file could accept, printing what no edit to it accepts apart, without failing;
  `--no-policy_diff` skips it, and the Node gro's `check` says in one line that it didn't diff the file ([authority](authority.md#in-gro-check)).
  `gro policy` prints the same diff on gro alone, by origin with each kind's chain of imports,
  then the file against the host modules installed packages' files import, a review signal that writes nothing ([authority](authority.md#listing-it));
  recording what the diff names is by hand until `gro policy accept` is built.
- Gen files are hermetic by default, with each one's run kind shown in the task listing,
  so a gen file that stops being hermetic is a reviewed diff, and `gro gen --check` becomes a cache probe.
- `publish`, `deploy`, `commit`, and `changeset` push and use credentials, so they're named unconfined phases.
- The builtins' grants live in Gro: each builtin's `task.grants`, generated into a table the binary carries
  and reads into a [command's closure](glossary.md#commands-closure) before any JS runs
  (built; [task](task.md#a-builtins-host-and-grants)).
- `gro <command>` runs a command of Gro's (built, in the run's box):
  gro keeps `run`, `eval`, `policy`, `--version`, `--help` and `help`, and the internal `make-snapshot`, `make-embed`, and `make-script-cache` for itself,
  and [run](run.md#usage) says which first argument is which and where grant flags are refused;
  a bare `gro` lists the commands, and `gro -v` prints Gro's version while `gro --version` keeps gro's own line.
  Those two, exactly `gro` alone and `gro -v` alone, gro answers natively, running no JS:
  after the pre-pass, which reads the [policy file](authority.md#the-policy-file), and the kernel's Landlock probed, as for every command,
  it prints what Gro's CLI prints on gro, the builtins' summaries from the table the binary carries, in no box,
  loading no config and importing none of Gro's peers,
  so a config that fails to load, a project missing the peers, a socket on stdio, and what the box's plan refuses fail neither
  ([box](box.md#how-it-goes-up)); any other spelling, like `-vx`, `--v`, or `-v` with another argument, runs Gro's CLI.
  Its [pre-pass](glossary.md#pre-pass), gro's native step before any thread starts, reads the command's closure,
  the grant flags after the command word, and the project at the working directory,
  which must hold a project's `package.json`.
  The command exits as a run does, its code Gro's, `2` when its pre-pass refuses it, and the Node gro's when it falls back
  ([box](box.md#how-it-goes-up) has every case).
  The project must also install, in their ranges, the peer dependencies of Gro's that its embedded code imports,
  since those resolve from the project's `node_modules` ([resolver](resolver.md#gros-library)),
  so in a project that installed none every command that runs Gro's CLI fails, naming the fix.
  The command then runs Gro's CLI from an entry it generates at `gro:main`, the project's origin,
  with the closure's grants joined to the flags' and packages matching the `development` condition unless `NODE_ENV` is `production`.
  It runs in the run's kernel box, which its pre-pass and the steps before V8 put up ([box](box.md#how-it-goes-up)),
  so the tools those grants pass the whole environment (svelte-kit, vitest, eslint, svelte-check, and tsc; no closure holds npm, the installer, so a command that installs runs on the Node gro)
  run the project's code bounded by the box's rules rather than by the grants ([box](box.md#what-a-commands-box-admits)):
  under `check`, `test`, `typecheck`, `lint`, and `gen --check` the project is read-only to every process in the run but for each tool's own tool directories,
  `format --check`, which starts no tool, writes nothing at all,
  and `gen`, `format`, and `sync` write the project's top-level entries but `.git`, `node_modules`, the other dot-entries, and the policy file,
  Gro's own code under `gen` and `sync` writing their tools' tool directories too.
  The declared differences from the Node gro follow, first those of gro itself, then those of the box;
  a differential test (`crates/gro_cli/tests/verb_differential.rs`) holds gro's output for a set of commands to what the Node gro prints,
  normalizing only the differences here that each case names.
  `gro --help` and `gro help` print gro's own help, where the Node gro's list the builtins.
  The console prints a string inside an array or object with double quotes, where Node's prints single ones,
  so a list Gro logs, like `gen`'s files, reads differently.
  A forwarded `-- gro <builtin>` section that turns off a `check`-marked step its command runs, like `gro check -- gro gen --no-check`,
  is refused before anything runs, exit 2, where the Node gro writes ([task](task.md#a-builtins-host-and-grants) has when a section counts).
  Gro's `library_load.ts`, which reaches Node's builtins, isn't in the binary's embedded code, so a genfile that imports it, like a library's API docs genfile, fails to load, the error naming the Node gro;
  and `sveltekit_tsconfig_is_unsynced` fails on gro, since it reads `tsconfig.json` through TypeScript, whose package has no `"exports"` and is CommonJS, both refused ([resolver](resolver.md#specifiers)).
  A project's typecheck reads the types of the Gro it installed while the command runs the binary's embedded code.
  Another installed version falls back, so the two can differ when the installed Gro has the binary's version but not its code,
  like a build of a later commit before the version moves, or when the project installed no Gro, whose typecheck then finds no Gro types.
  A run that fails after the resolver refused a Node built-in, by a `node:` specifier or a bare name Node resolves as one, caught or not, ends with a hint naming the cause
  and the whole command on the project's Node gro, which confines nothing (`node_modules/.bin/gro`, or `./dist/gro.js` in Gro's own checkout, and the command line, its grant flags stripped),
  or, where the project has neither, that it installs none,
  a [review signal](glossary.md#review-signal) the run's code controls: project code can print it at will by resolving or importing a Node built-in and failing.
  An `import()` of one fails the run itself even when caught, listed as a refusal ([run](run.md#errors-and-exit-codes)), so a command of Gro's that caught and reported it prints its reason twice, as its own error and as the listed refusal, before the hint.
  The box adds its own differences, each a cost of holding the tools where it holds them.
  A tool reaches no network but the run's own loopback, reads nothing under the home directory but the project's own trees, what git reads there, the programs the run pins, and what a grant flag names,
  writes only its own directories, executes nothing in the project outside `node_modules`, and can't attach to, signal, or read the environment of a process outside the run;
  a write outside the command's write roots fails at the kernel where the Node gro writes it, and some setups the box can't hold, like a `node` that's a version manager's script, are refused before it goes up, exit 2
  ([box](box.md#what-a-commands-box-admits) has each rule, and [how it goes up](box.md#how-it-goes-up) each refusal).
- A command gro leaves to Node, like `dev`, `build`, `clean`, `check --build`, a project task the policy file doesn't list, or `task`'s listing,
  or one in a project that installed another version of Gro, or any command where Landlock is missing, off, below its sixth ABI (Linux 6.12), or refused by a seccomp filter, which can't put up the box,
  runs on the Node gro the project installed (built):
  one `note:` line says why, then `node`, found on `PATH` by its absolute entries with `node_modules/.bin` ones skipped,
  replaces the process, running `node_modules/@fuzdev/gro/dist/invoke.js` with the command line as written
  and Gro's loader registered as the Node gro registers it, `development` condition included unless `NODE_ENV` is `production`.
  In Gro's own checkout (its `package.json` names `@fuzdev/gro`), which installs no Gro, it runs the checkout's own build the same way,
  `dist/invoke.js` with `dist/loader.js` registered, its version the checkout's, the note naming it (`… on the Node gro in ./dist, this checkout's own build, which confines nothing, …`);
  with that build missing, it's refused, exit 2, naming the missing file and `npm i` and `npm run bootstrap`, which build it (built).
  The host's fallback names its reason, like
  `note: gro check runs on the Node gro in node_modules/@fuzdev/gro <version>, which confines nothing, because Landlock isn't available here (the kernel has none, or a seccomp filter refuses its calls), which the kernel box needs at ABI 6 (Linux 6.12) or later`.
  `GRO_FALLBACK` decides which fallbacks are refused ([authority](authority.md#what-the-first-release-is-for)).
  A builtin's help, a bare `--help` among the command's own args with nothing forwarded, like `gro build --help` or `gro sync --install --help`,
  runs on gro where only the builtins the command runs or an install would leave it to Node, under the CLI's row alone,
  reading the project and writing nothing, since the Node gro prints it from the builtin's `Args` and runs none of the builtin, its install included (built).
  So a project's policy file lists its own tasks (built: which run on gro and the builtins each invokes),
  and `gro check`, which spawns Node tools through Gro's own tasks, leaves the project nothing to declare for them.

## Roadmap

The first target, retiring Deno from the Fuz stack before its end of life
in October 2027 (see [Why](#why)), is met.
Until Node leaves much later, third-party Node tools (Vite, vitest, eslint, svelte-check)
run as Node subprocesses; the design puts them under the invocation's kernel rules.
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
- [ ] the security gate, a suite of escape probes run under every grant set,
      with every web global and member classified by the three tests for [authority](glossary.md#authority-globals) as its oracle,
      and handle probes (a narrowed handle can't be widened back, one handle can't reach another,
      a transferred or revoked one is dead in its old holder),
      grown from `gro eval`'s acceptance tests and passed by every milestone after,
      with probes for a symlink and a hard link out of the roots, each killed syscall, a same-realm `then` patch,
      an escape sequence in confined output, and a child reaching a unix socket,
      with the type strip fuzzed over real packages, since it runs on `node_modules`
      (built so far: the escape suite's kernel and realm batteries, run from each place code runs under `gro run` and each command that runs on gro,
      the grant sets enumerated from the grants table with a vantage for each plan, program box, and command,
      every route to a host module from each origin, and the probes for a symlink and a hard link out of the roots,
      the killed syscalls sampled by family, a same-realm `then` patch, and a child reaching a unix socket,
      and the [authority map](authority.md#the-authority-map) of every member in each kind of run, with the forgeries of its hooks and slots)
- [ ] startup: Gro's own code embedded in the binary, stripped at build time and loaded when a run first imports it,
      with V8's code cache of it and of the peer files it loads made at build time (built for `gro run` and `gro <command>`),
      and lazy host init (built for the builtin modules, each run on its first import), with no code cache a run writes
- [ ] the seal on the global object, with named exceptions (a free `fetch`'s uncaught error ending with a hint naming the import is built)
- [ ] the host modules (fs, spawn, watch, net, and the process modules), the grants
      (built so far: the link-time check, the modules [host modules](host_modules.md#the-modules) marks built, and the flags [run](run.md#usage) lists),
      and the policy file, enforced ([built so far](authority.md#the-policy-file) for the package grants that scope nothing and `fs`), with the box under every run and its children
      (built for every command of Gro's and every `gro run` but `-A`, on gro where the box can go up, each program in a box of its own inside it,
      [box](box.md#the-box-for-runs-and-children)), landing with Gro on Gro
- [x] each tool in a box of its own inside the run's, writing only the directories the grants table names for it
      ([box](box.md#a-box-for-each-tool))
- [ ] the first release, Gro running on this runtime, for Linux x86_64;
      the tool that installs it records the binary's hash as a pin,
      which the caller of `gro eval` verifies before every spawn
      (no binary release is attached yet, and the binary isn't released apart from the npm package)
- [ ] macOS and Windows builds, each with its own sandbox design
- [ ] binary-only, where gro replaces the Node gro's CLI, the npm package carries types, and the crates publish
- [ ] serving and types from gro, so fuz_app's server side runs on Gro

### Gro's workflow

- [x] on the Node gro, `gro task <path>` replaces the bare `gro <name>` task search
      and the loader is strict, so the scripts the Deno exit ported were written once, in the final shape
- [x] on gro, `gro check` diffs the policy file's packages and listed tasks against what the modules gro runs reach,
      failing on what needs acceptance and reporting each acceptance nothing gro runs needs, the source for pruning the file once no `gro run` script needs it, because the diff walks none
- [ ] on the Node gro, a lint generated from the authority table,
      refusing free authority globals in code meant for the runtime, a portability check
- [x] the Deno exit: config eval is on `gro eval`, and the stack's other Deno uses moved to Node,
      `deno task` becoming npm scripts or gro tasks
- [ ] Gro on Gro, with tasks, gen, and check running on the runtime and enforcing the policy file
      (built so far, `gro <command>` runs the builtins on the runtime, held to their closure's grants, in the run's box,
      unless the command needs a fallback to Node, as a project task the policy file doesn't list does; the CLI passes every host module)
- [ ] bundled dev and build on the same host, and Vite leaves the loop
- [ ] a test runner on the runtime, and with serving, Node leaves the stack's toolchain

Future (unknown order):

- FFI as a grant, in its own confined process
- the `fixed` and `seeded` determinism modes beyond eval's `deny`,
  and memoized hermetic runs, gen first
- owning the core, replacing deno_core's pieces one at a time, measured
- `net.WebSocket` and `net.EventSource` on the `net` handle, and the rest of Web Crypto past `crypto.subtle.digest`, each as a consumer needs it
- other web APIs that carry authority (storage, workers, by-name channels), each an import if Gro implements it
- size: filtered ICU data, V8 build flags
- V8 contexts per package or trust tier with frozen intrinsics, as an opt-in hardening tier, never the default

Maybe later or never:

- a custom V8 build

## Install

No binary release is attached yet, and the binary isn't released apart from the npm package:
the first published version will be Gro running on this runtime ([roadmap](#roadmap)),
the binary attached as `gro` to the GitHub Release of the npm package's own tag, `v<version>`, needing glibc 2.36 or later.
Until then, build it from source, for Linux x86_64 ([the README](../../README.md#develop)),
and see the pending [changesets](../../.changeset) for what gro built from `main` does;
`gro eval` needs Linux 6.12 or later too ([eval](eval.md#usage)),
and below it a command of Gro's runs on the Node gro instead ([Gro's workflow](#gros-workflow-on-the-runtime)).

```bash
cargo xtask build --release   # makes target/gro_snapshot/release/fgro, its startup snapshot, Gro's own code, and its code caches embedded
```

The built file is `fgro`, so it never collides with a `gro` on `PATH` during development; it prints `gro`.
Install it to a path you update deliberately, since a caller that pins the binary
records the hash of that file.

zap takes the binary by absolute path on every command that evaluates a config,
from `ZAP_GRO` or `--gro` (under `sudo`, which resets the environment, only `--gro`),
and records its pin with `zap lock`, which hashes that binary (blake3)
and writes the hash to the project's `zap.lock`:

```bash
install -D -m 755 target/gro_snapshot/release/fgro ~/.zap/bin/fgro
export ZAP_GRO="$HOME/.zap/bin/fgro"   # bash / zsh; in fish: set -gx ZAP_GRO ~/.zap/bin/fgro
zap lock   # in the zap project's directory
```
