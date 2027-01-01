# eval

> `gro eval <module>`: a module evaluated to JSON data in a box,
> the driver contract, the serializer's rules, the envelope, and the exit codes

`gro eval` evaluates one module in a kernel box and prints one of its exports, or what a driver makes of the module, as JSON.
The module can't read the clock or randomness, write a file, reach the network, or start a program.
It loads modules as [run](run.md) does and sees the same globals, apart from what's below.

> **status**: built; the reference for gro as built
> ([install](runtime.md#install) says how to build and install the binary,
> and [designed](#designed) what comes later, like determinism modes beyond `deny`).

The sections up to [case by case](#case-by-case) are the contract a caller relies on.
That section holds each rule's cases and the graph `--graph` dumps, and [designed](#designed) holds what isn't built.

## Usage

```bash
gro eval <module>                       # serialize the module's default export
gro eval <module> --export NAME         # serialize another export
gro eval <module> --driver - < d.js     # call a driver read from stdin with the module's namespace
gro eval <module> --jit                 # turn V8's JIT on, and with it WebAssembly
gro eval <module> --timeout 2000        # stop the eval after 2000 ms (default: 10000)
gro eval <module> --graph               # add the module graph the run loaded to the envelope
```

The module is a `.js`, `.mjs`, `.ts`, or `.mts` file, relative to the working directory or absolute.
`--export` and `--driver` don't combine: a driver is handed the whole namespace.
`--driver` takes only `-`.
Every setting is a flag. Eval reads no environment variable,
and clears its whole environment before it starts a thread ([before the box goes up](#before-the-box-goes-up)).
It runs only on Linux, with Landlock ABI 6 or later (Linux 6.12), from a build with its startup snapshot embedded ([the box](#the-box)).

## The engine

- **Jitless** by default: JS runs in V8's interpreter, and `WebAssembly` is absent.
  `--jit` turns the JIT on, and `WebAssembly` is present.
  The box is installed for the same choice: jitless, it refuses new executable mappings ([the box](#the-box)).
- **No code generation from strings**, with or without the JIT:
  `eval`, `new Function`, and the async and generator function constructors throw an `EvalError`.
- **The locale is `en-US`**, whatever the host's `LC_ALL` or `LANG`, so `Intl` formats the same everywhere.
- **The console** writes every level to stderr, uncolored, whatever `FORCE_COLOR` says,
  leaving stdout to the envelope.
- **The time zone is UTC**, whatever the host's `TZ` or `/etc/localtime`, so dates read and format the same everywhere.
  `Temporal` reads the same zone, through `Temporal.Now` (denied, below) and `toLocaleString`.
- **The heap's growth is capped at 512 MiB**, a provisional cap.
  Near it, the run is stopped and fails as `heap`, or as `memory` under a caller's data limit too low for the cap.
  One large object can pass the cap, and some work can't be stopped ([out of memory](#out-of-memory)).
- **The process's memory is capped at 2 GiB**, by its data segment's limit (`RLIMIT_DATA`),
  set soft and hard before any thread starts, so nothing it runs can raise it, and the box refuses the calls that would.
  A lower limit the caller set, soft or hard, stands.
  Some allocations that fail past the cap abort the process with no envelope, so a caller treats a missing envelope as a failure
  ([out of memory](#out-of-memory) has which, and what the cap counts).
- **A module's source is capped at 16 MiB**, as [run](run.md)'s is:
  a larger module is refused as it's read, before any of it is parsed or stripped, and fails as `link`,
  with a message naming the cap and the file.
  The driver, which the caller writes, isn't capped.
- **The envelope is capped at 64 MiB.** The serializer stops as soon as the value's JSON would pass it.
  - An envelope that would pass the cap with its value whole, by long specifiers in `access.dynamic`, say, is replaced by a small `serialize` failure.
    It names the cap and the size the envelope would have been. Its `access` is `null`, as is its `graph` with `--graph`.
  - A failure past the cap keeps its kind, and its `access` and `graph` are dropped (`null`).
    If it's still past, each of its text fields (`message`, `at`, `specifier`, `importer`, `hint`)
    longer than 64 KiB is cut to it, at a character boundary, and named by its length, `aaa… (134217728 bytes)`.
  - Neither cap has a flag.
- **The timeout** stops the run after `--timeout` milliseconds, 10000 by default, and fails it as `timeout`.
  It counts from the runtime's start to the drain's end, and holds whether the run is running JS or waiting.
  A caller must drain stderr while the eval runs: console output goes there, and the timeout can't interrupt a write blocked on a reader that isn't reading.
  Some work finishes before the stop, which can make it come seconds late ([the timeout](#the-timeout)).

## Determinism

Eval's one mode is `determinism: deny`.
What reads the clock, randomness, or a fact of the machine, or schedules a timer, throws an `Error` naming the operation and the reason
(`clock`, `random`, `machine`, or `timer`).

The refusals are installed before the driver or any module runs.
Each replaces the original where it lives, with its property's attributes kept,
so no global, member, descriptor, prototype, or subclass the run's code can reach leads back to the original.
The web classes' own internals still hold the originals they captured when they loaded, which no code in the run can read.
Where one of them would put the clock or randomness in an object's own state, the class is absent instead (below).

Refused:

- `Math.random()`, `crypto.getRandomValues()`, and `crypto.randomUUID()`
- `performance.now()`, `mark()`, `measure()`, `toJSON()`, and `performance.timeOrigin`
- every `Temporal.Now` function
- `Date()`, `new Date()`, and `Date.now()`;
  `new Date(value)`, `Date.UTC`, and `Date.parse` are kept
- `Intl.DateTimeFormat`'s `format()` and `formatToParts()` with no date
- `AbortSignal.timeout()`, and `Atomics.waitAsync()` with a finite timeout
- `Atomics.wait()`, which can't block the main thread (a `TypeError`)

Absent:

- `setTimeout`, `setInterval`, `clearTimeout`, and `clearInterval`.
  With no timers, work left after the evaluation runs as promise jobs, which all run before the value is taken.
- `Blob`, `File`, `FormData`, `Headers`, `Request`, `Response`, `URL.createObjectURL()`, and `URL.revokeObjectURL()`.
  A `File` keeps the time it was made in a field of its own, which `structuredClone` copies, and every blob part has a random id.
  A `Request` and a `Response` read as blobs, and `Headers` goes with them. A `FormData` makes files.

With no `Response` to take, `WebAssembly.compileStreaming()` and `instantiateStreaming()`, which `--jit` brings, never resolve: they reject what their source settles to.

Inert: `WeakRef` holds its target, so `deref()` always returns it;
`FinalizationRegistry` never calls its callback;
`console.time()`, `timeLog()`, and `timeEnd()` print nothing.

Kept: `crypto.subtle.digest`, whose result depends on its input alone.

## The protocol

1. The module resolves; if it doesn't, the kind is `resolve`.
   It must be a project's own module, so its project root bounds what the eval reads.
   A module inside `node_modules`, or one with no project root at or above its directory, is refused as a `resolve` too, exiting 2.
   A project root has a `package.json`, outside `node_modules`, that holds more than `"type"` and `"sideEffects"`,
   and the search for one goes up to the filesystem's root or a world-writable directory.
2. With `--driver -`, the driver evaluates first, before any of the module's code,
   so it holds the realm's original `JSON`, `Object`, and prototypes before the module could patch them.
3. The module's graph loads and evaluates.
4. With a driver, its `default` export is called with the module's namespace and awaited,
   and what it returns is the value.
   With no driver, the value is the namespace's export, `default` unless `--export` names another.
5. The value is serialized (below).
6. The event loop drains: work still pending runs, and an uncaught error or unhandled rejection in it
   fails the eval with no value (`late_rejection`).
7. With a driver that exports `after_drain`, it's called, and a throw is a `late_rejection` too.

Every `import()` in the run is refused with a `TypeError` the code can catch, whatever it names, since the loader can't tell a literal specifier from a computed one.
That happens before anything is resolved, and before any import attributes are read.
The envelope's `access.dynamic` lists each `import()` in the module's graph, caught or not.
The driver's are refused as imports from the driver, and not listed.

Eval imports no builtin module, a grant-free one included, and no module of Gro's library.
`import.meta.resolve` works, and is one way an eval learns a fact of the machine despite `deny`
([what an eval imports](#what-an-eval-imports) has each, with import attributes and JSON modules).

## The box

Eval's process is held in a kernel box before any of the module's code, or V8 itself, runs.

The box's roots are the project root and each package linked into the project's `node_modules` from outside it,
found from the directory structure alone before the box goes up ([the box's roots](#the-boxs-roots) has the rules).
**The evaluated project chooses them**, so a caller treats the roots as the project's choice, not its own.
A committed `node_modules/x` link to a sibling directory that holds a `package.json` makes that directory readable.
`--graph` reports the roots as `local.box`.

The kernel lets the roots be read in full, `.env*` and `.git/config` inside the project included.
What keeps those out of the eval is that only module extensions load.
So the box is the layer against an engine escape, not against a read.

[Before the box goes up](#before-the-box-goes-up) has the steps the process takes first. The walls, in order:

- **`no_new_privs`**: nothing the process could run gains privileges.
- **Landlock**: only files and directories under the roots can be read.
    - Nothing can be written or executed anywhere, and nothing outside the roots can be read, `/proc` and `/dev` included.
  - The kernel resolves each path, so a symlink inside a root that points outside is refused, while a hard link is the file.
  - No TCP socket can bind or connect.
  - No signal reaches a process outside the box, nor can the process connect to an abstract unix socket outside it.
  - Landlock doesn't gate a path's metadata: `stat`, a symlink's target, and so whether a path exists stay readable everywhere.

  Every rule is enforced in full, or eval doesn't run.
- **seccomp**, two filters.
  - The first is a tripwire for code that escaped the engine, since nothing in the runtime makes these calls.
    It kills the process on `execve` and `execveat`, `ptrace`, the cross-process memory calls,
    `bpf`, `perf_event_open`, `userfaultfd`, the `kexec` calls, the `io_uring` calls, and the kernel module calls.
  - The second is an allowlist. The calls the runtime makes once the box is up pass, and every other call fails with `ENOSYS`.
    The exceptions are calls a kernel may run past every filter, the uprobe trampoline's `uretprobe` and `uprobe`.
    Made anywhere but where the kernel makes it itself, each fails with an error or ends the process with `SIGILL`.

  So these fail with `ENOSYS`:
  - every `socket`, `connect`, `bind`, and `listen`
  - every call that changes a file's metadata, which Landlock at ABI 6 doesn't gate
  - `kill`, file watches, System V IPC, and POSIX message queues
  - resource limits (`getrlimit`, `setrlimit`, and `prlimit64`, so the memory cap set before the box stays) and priorities
  - namespaces, keys, and further seccomp filters

  No allowed call starts a process: `clone` passes only to start a thread ([the seccomp allowlist](#the-seccomp-allowlist) has what passes, and what the JIT changes).

Eval refuses to run without the whole box:

- As `environment`, naming the kernel's ABI, on a kernel without Landlock, with it switched off, or with it below ABI 6, which the signal and abstract unix socket walls need.
- As `environment`, on an architecture the seccomp filters aren't built for, or a kernel that refuses them.
- As `internal`, from a build with no embedded startup snapshot.
  Started from source, the runtime would read its extensions' JS from the build tree, outside the box.

There's no flag to run with a weaker box or none.

A read of a module or a `package.json` past the roots is refused before it happens, and fails the eval as `internal`
([a read past the roots](#a-read-past-the-roots) has how a graph reaches one, and the fix).

## The driver

A driver is an ES module read from stdin, for a tool that drives the module (a builder API, say)
rather than reading an export.
It runs in the same realm, first, with the URL `gro:driver`, and it's import-free:
a static import, `import()`, or `import.meta.resolve` in it fails with "a stdin driver is import-free".
Its exports:

- `default`, a function, required: called with the module's namespace;
  its result, awaited, is the value
- `after_drain`, a function, optional: called after the drain,
  so a driver can fail an eval whose module called into it too late, even when the module caught the driver's error

## The serializer

The host walks the value over V8's own state, never the realm's `JSON` or `Object`,
which the module can patch, and runs no JS: no getter, no proxy trap, no `toJSON`.

Written:

- `null`, booleans, and strings, escaped as `JSON.stringify` escapes them, with DEL and the C1 controls as `\u00xx` too
- finite numbers as JS writes them, with `-0` as `0`
- arrays whose prototype is `Array.prototype`, every index from 0 to the length;
  an array's other properties are left out, as `JSON.stringify` leaves them
- plain objects, whose prototype is `Object.prototype` or null, by their own enumerable string keys:
  integer-like keys first in ascending order, then the rest in insertion order.
  A member holding `undefined` is left out, and non-enumerable members are skipped.
- a value reached twice by different paths, written twice
- an object of a kind V8 doesn't name (a `WeakRef`, an array or string iterator, an `Intl` formatter, a web API object)
  whose prototype was set to `Object.prototype` or null, written as a plain object:
  its own enumerable data properties, never its internal state

A refusal names the JS path to the value: `$` is the value, then `.name`, `["a key"]`, `[2]`.
A key longer than 64 UTF-16 units, an identifier too, is cut to them and named by its length, `["aaa…" (70000 units)]`.

Refused:

- a getter or setter, never run: on an enumerable member, or at an array index
- `undefined` as the value or in an array, and a hole in an array
- a function, a bigint, a symbol, `NaN`, `Infinity`, `-Infinity`
- an object with any other prototype (a class instance), and an array with another prototype
- a `Map`, `Set`, `Date`, `RegExp`, `Promise`, error, boxed primitive, typed array, buffer, `arguments`,
  module namespace, or `Proxy`, or a host object, whatever its prototype
- a value that one of its members leads back to (a cycle)
- a lone surrogate in a string or key, which a UTF-8 reader can't decode
  (`JSON.stringify` writes one as a `\udXXX` escape most JSON parsers refuse)
- nesting deeper than 1000 arrays and objects
- a value whose JSON would take the envelope past its cap of 64 MiB ([the engine](#the-engine))

## The envelope

Eval writes one JSON object to stdout, on one line, once it has started.

- **A usage error** (a flag) prints to stderr with no envelope.
- **A module refused at resolution**, or one that isn't a project's own, exits 2 with a `resolve` envelope.
- **Stderr** is text the evaluated code chose, and a caller shows it as such.
  On a terminal its control characters are escaped, as [a run's console](run.md#the-console) escapes them. Anywhere else it's written as it is, escape sequences included.

Every string in the envelope has its control characters escaped, DEL and the C1 controls as `\u00xx` among them, so one shown on a terminal sends it none.

Console output goes to stderr, so the machine channel carries only the host's writes.
That separation is the runtime's, not the kernel's: the box allows `write` on every open descriptor.
So after an engine escape the envelope is the attacker's, `graph` included.
A cache over envelopes trusts the run that wrote each entry,
and re-hashing the files `graph` names can't detect a forged value or a graph that leaves a module out.
A cache still checks its inputs when it looks an entry up, to notice a changed file, which is staleness, not forgery.

```json
{
	"eval_protocol": 3,
	"ok": true,
	"runtime": {
		"version": "…",
		"commit": "…",
		"dirty": false,
		"v8": "…",
		"deno_core": "…",
		"tsv_rev": "…"
	},
	"entry": {"id": "/abs/path/config.ts", "export": "default", "driver_blake3": null},
	"value": {},
	"access": {"dynamic": []}
}
```

- `eval_protocol` is `3`; it changes with any change to the envelope a reader must know about, such as a new field or a new error kind,
  and a reader refuses a protocol it doesn't know.
- `runtime` is for display: two binaries can report the same fields,
  so a caller that pins the binary hashes the file itself.
  `version` is the version `--version` prints ([run](run.md)).
  `commit` and `dirty` are null for a build that embedded no commit.
- `entry.id` is the module's canonical path, or the path as given when it didn't resolve.
  `export` is null with a driver, and `driver_blake3` is the BLAKE3 of the driver's bytes, in hex, or null.
  A failure before the driver is read names `export` as `default` and has a null `driver_blake3`, though `--driver` was passed.
- `value` is present when `ok` is true. `error` takes its place when it's false: `{kind, message, at?, specifier?, importer?, hint?}`.
  - `at` is the JS path the serializer refused, or the `url:line:column` of a load failure.
    A key in that path that isn't an identifier is written as a JSON string, its control characters escaped.
    A load failure's is a strip's position in the module, or a failed import's in its importer, whose line and column can be wrong after non-ASCII text there.
  - `specifier` and `importer` name the import that failed to resolve or load.
  - Where `at`, `specifier`, or `importer` names a module by its URL, the URL is percent-encoded, for a program to parse.
  - `message` is for a person, so it prints every position and module it names decoded, as a frame does ([run](run.md#the-report)).
    A file name's control characters reach it, so a caller escapes `message` before printing it, as it does stderr.
  - `hint` is a fix, apart from the message, which stays the error's own report. It's set for:
    - `WebAssembly` not defined in a jitless eval, and a jitless `timeout`: `--jit`
    - an uncaught `EvalError`: that code generation from strings is off (V8 throws one natively for nothing else)
    - a read outside the box: how to link a package
    - a build with no snapshot: the build command
  - A resolve or load failure carries its fix inside `message`, after `. Fix:`, with no `hint`.
    So a caller finds a fix in `hint` when it's set and otherwise in the message.
- `access.dynamic` lists each refused `import()` in the module's graph as `{specifier, importer}`,
  in specifier order, then importer order, one entry per specifier and importer.
  `access` is `null` only in the out-of-memory envelopes, prepared before the run,
  and in an envelope past its cap ([the engine](#the-engine)).
- `graph`, last, is present only with `--graph` ([the graph](#the-graph)).
  Without the flag, the envelope is exactly as above.
  Only an envelope with `ok: true` describes a run whose graph a caller may cache on.
  Even then `graph` can be `null`, and some of a run's inputs aren't recorded ([the graph](#the-graph) has what a cache keys on, and those inputs).

A caller branches on the kind, which comes from the step that failed and the loader's record, never from a message:

| kind             | when                                                                                                                   |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `resolve`        | the module didn't resolve, or isn't a project's own module (inside `node_modules`, or with no project root), or a static import didn't resolve (an import in the driver among them) |
| `link`           | the graph didn't form: a syntax error, a missing export binding, TypeScript the strip refuses, import attributes or a `type` that doesn't match its file, a JSON module that fails to parse, or a module over 16 MiB |
| `module_threw`   | a module's evaluation, or the driver's call, threw, rejected, or left a top-level `await` unsettled                   |
| `export_missing` | the export to serialize is absent, or the driver has no `default` function (or an `after_drain` that isn't one)       |
| `serialize`      | the value isn't data by the rules above, or the envelope holding it would pass 64 MiB                                  |
| `late_rejection` | the drain threw or rejected, or `after_drain` threw                                                                     |
| `heap`           | the heap can grow no more under a data limit with room for its cap ([the engine](#the-engine)): the run was stopped, or the process ran out of memory |
| `memory`         | the process reached its memory cap outside the heap's cap: an array buffer's allocation failed and the run was stopped, the heap stopped growing under a caller's data limit with no room for its cap (the message names both), the heap's pages ran out before V8 stopped it near its cap, or V8 ran out of memory outside its heap |
| `timeout`        | the run passed its timeout and was stopped                                                                             |
| `environment`    | the descriptors it inherited can't be closed, its environment cleared, or its memory capped, or the host can't hold the box: no Landlock (or a seccomp filter refusing its calls), Landlock below ABI 6, or an architecture or kernel the seccomp filters don't hold on |
| `internal`       | the host failed: a module replaced on disk between resolving and loading, a read failed, a symlink loop, a read outside the box's roots was refused, the build has no snapshot, the graph names a `package.json` with no read of it kept, or a host invariant broke |

## Exit codes

The same codes as [run](run.md#errors-and-exit-codes), but for a program's own, which an eval can't set, since it imports no builtin module:

| exit | when                                                                                                     |
| ---- | -------------------------------------------------------------------------------------------------------- |
| 0    | the value serialized, or `--help`                                                                        |
| 1    | any other failure, the kind in the envelope                                                              |
| 2    | a usage error (an unknown flag, no module or an extra argument, `--driver` other than `-`, `--driver` with `--export`, a `--timeout` below 1), or the module named doesn't resolve or isn't a project's own (an import in its graph that doesn't resolve exits 1) |

The module named that fails to resolve on an I/O error or a symlink loop exits 1, not 2, as in `run`.
A panic exits 101 with no envelope in a debug build; a release build aborts.
A failure writing the envelope (a closed pipe, a full disk) is reported on stderr and exits 1, whatever the eval's outcome.

## Case by case

### Out of memory

Near the heap's cap the run is stopped and fails as `heap`, or as `memory` under a caller's data limit too low for the cap (below).

A stop can't interrupt everything: one long builtin call, and at times allocation under the JIT, can run on past it.
Such a run runs out of memory instead. V8 prints its last garbage collections to stderr,
and the process writes a prepared `heap` envelope, whose `access` is `null`, and exits 1.

The heap's cap counts V8's heap only, and bounds its growth, not each allocation.
V8 makes one large young object (a large array's elements) whatever the cap,
so a heap holding one can pass the cap by its size without the run being stopped,
and only the process's cap bounds it.

Other memory is bounded elsewhere:

- The bytes behind array buffers and typed arrays fall under the process's cap.
- A module's source and the envelope fall under the byte caps of [the engine](#the-engine).
- The host's copies of an uncaught error's report (up to 256 errors from causes and an `AggregateError`)
  and of the loader's specifiers are each bounded by the heap's size.

The process's cap counts what `malloc` and anonymous mappings take:
the heap's pages, every thread's stack, and with `--jit` the code range V8 reserves.
V8's worker threads get an 8 MiB stack, or a smaller default that stands,
so a large stack limit (`RLIMIT_STACK`) inherited from the caller doesn't spend the cap.
The cap sits well above what the largest runs it was measured against take: a module at the source cap, a run stopped at the heap's cap, or a value just under the envelope's cap, each with `--jit`.
A legal run can still come close to it, by holding a large young object past the heap's cap beside a heap near it.

Past the process's cap, what happens depends on which allocation fails:

- an array buffer's: the run is stopped and fails as `memory`, whatever the heap holds
- the heap's own pages: as a heap at its cap, the run is stopped, or the process writes a prepared envelope and exits 1,
  with the kind the process's limit and the stop give (below)
- V8's own elsewhere, on the run's thread, except one V8 reports to no handler:
  the process writes a prepared `memory` envelope, whose `access` is `null`, and exits 1
- V8's that names no isolate on one of its own threads (a compile's),
  one V8 reports to no handler on any thread (a garbage collection's worklist),
  or a Rust allocation (the serializer's output, an error's report):
  the process aborts with no envelope, a message on stderr, and a signal's exit
- growing a resizable `ArrayBuffer` (`resize`): a `RangeError` the run can catch, and the run goes on

A caller's limit too low for the engine to start (with `--jit`, one under the code range V8 reserves)
aborts the process the same way, with no envelope.

When the heap can grow no more, the kind is `heap` or `memory`.
It comes from the run's configuration and recorded facts, never from how much the heap holds, which V8's collections change from one moment to the next.
It's `memory` in three cases:

- An array buffer's allocation had just failed.
- The process's data limit, read before the box, leaves no room for the heap at its cap and the engine beside it (800 MiB jitless, 1312 MiB with `--jit`).
  The message then names the limit and that room.
- V8 runs out of memory for the heap's pages without first stopping the heap as near its cap.

The 2 GiB cap leaves that room. Under a caller's lower limit with no room, every stop of the heap is `memory`, even one that reached the heap's cap first.
Memory outside the heap can still be reported as `heap`,
like a resizable `ArrayBuffer` or a `WebAssembly.Memory` that can't get its pages.

### The timeout

The timeout stops running JS and the serializer's walk.
It also ends a wait with no JS running, as on a promise only a background job of V8's would settle
(with `--jit`, `WebAssembly.compile`'s, on a large module).
JS that starts after the stop, until the eval ends, is stopped within about 10 ms,
like a getter of an uncaught error that the error's report reads.

Two things finish first, so a stop can come seconds late:

- the graph's load in progress, since the loader reads each module without waiting
- a builtin call in progress (one long `JSON.stringify`, say), bounded by the heap's cap

### What an eval imports

A static import with an attribute under any key but `type` is a `link` naming the key, refused before anything resolves ([run](run.md#import-attributes)).

A `.json` file imported `with {type: 'json'}` loads as a JSON module, read under the box, and recorded and hashed in the graph as any module is.
One imported with no `type`, or `type: 'json'` on any other file, is a `link`, refused before it's read.

`import.meta.resolve` works as in [run](run.md), and it's one way an eval learns a fact of the machine despite `deny`.
An absolute specifier is looked up before containment refuses it: the kernel walks its path to the real path, and the refusal names that real path.
So evaluated code can tell whether a path exists, whether it's a regular file, and where a link points.
A refusal can name a sibling too: one with no extension names a sibling that has one, and a missing `.js` or `.mjs` file its `.ts` or `.mts` twin.

Eval imports no builtin module, a grant-free one included, so the import is refused when the graph links ([resolver](resolver.md#builtin-modules)):

- One that needs a grant, like `@fuzdev/gro/args.ts`, is a `resolve` naming the grant.
- One that needs none, like `@fuzdev/gro/cwd.ts`, `pid.ts`, and `runtime_version.ts`, is a `resolve` saying only that eval imports no builtin module.
  Each of those three would tell an eval a fact of the machine.
- One with an import attribute is a `link`.

The host functions behind a builtin module refuse in an eval too, whatever reached them.

Other specifiers of `@fuzdev/gro` are each a `resolve`:

- One the builtin table reserves is refused before the graph links, as in [run](run.md#the-builtin-modules-and-gros-library): `@fuzdev/gro/args.js`, a host module not built yet, `@fuzdev/gro/process.ts`, or a respelling of any of these or of a builtin module's.
- Any other is refused since an eval holds no copy of [Gro's library](resolver.md#gros-library).

Each `package.json` the run's resolutions read is read once, as [resolver](resolver.md#departures-from-node) describes.

### The box's roots

The roots are the project root and the closure of the packages linked into the project.
Every entry of the project's `node_modules`, and of each `@scope` directory in it, becomes a root when all of these hold:

- its name doesn't begin with a dot
- its real path is a directory outside the roots so far
- that directory has a `package.json` file of its own, not a symlink

The new root's own `node_modules` is read the same way, until nothing new is found.
A package installed in the project's `node_modules` is under the project root already.

These links add nothing:

- a link to a file, or to a directory with no `package.json` file
- a link to a directory holding a root (an ancestor of the project, or `/`)
- a link to a directory that a world-writable directory holds, which the resolver refuses to read a package through

Each root is opened as it's found, and the box goes up on the directories opened,
so one swapped in at a root's path afterward isn't what the box admits.

### Before the box goes up

The process takes these steps in order. If one of the first three fails, the eval fails as `environment`:

1. It closes every file descriptor above stderr it inherited: a file, a socket, or a device its parent left open.
   The box gates only new opens, so it wouldn't reach them.
2. It clears its environment, from its one thread, so nothing it runs after, whether deno_core, V8, ICU, or glibc, reads a variable, and `RUST_BACKTRACE` has no effect on a panic.
   The cleared variables' strings stay in the process's memory, where the kernel put them as it started.
   So the clearing keeps a library from reading a variable, and not an engine exploit from reading the memory.
3. It caps its memory ([the engine](#the-engine)), before any thread starts, so the cap holds for every thread.
4. It resolves the module and finds the roots, on a thread it then ends.
5. It installs the box from its one remaining thread. It refuses to with any other thread alive, and fails as `internal`.
6. It starts V8 on another thread, so every thread V8 and its event loop start is inside the box.

The dynamic loader reads its own variables (`LD_PRELOAD`, `LD_LIBRARY_PATH`, glibc's tunables) before all of this, at exec.

### The seccomp allowlist

The allowed calls cover memory, threads and their futexes, the clock, signal handlers, reading what the box admits, writing to any descriptor already open, the event loop, and `getrandom`.
They also read ids, scheduling, and CPU affinity, another process's included, which tells only whether it exists and how it's scheduled.
The source lists them, with a reason for each the census didn't see.

Some pass only with the arguments the runtime uses:

- `socketpair` makes a unix stream pair only.
  A datagram pair could send to a socket file outside the box, which Landlock below ABI 9 doesn't gate.
- `clone` only starts a thread, so no process is forked and no namespace made.
  `clone3` isn't allowed, since its flags are in memory, out of a filter's reach. glibc falls back to `clone` when it fails.

When the JIT is off, no mapping can be made executable:
`mmap`, `mprotect`, and `pkey_mprotect` with `PROT_EXEC` fail with `ENOSYS`.
With `--jit` they pass whatever they ask, since the JIT's compiled code needs executable memory.
What was mapped before the box went up, the binary's code and its libraries', stays executable,
and `mremap` can move, copy, or grow it, over the same files' bytes.

`ENOSYS` is what a call the kernel lacks returns, so glibc and Rust's std fall back where they can.
A host whose libc makes a call the list doesn't name degrades the same way or fails with `ENOSYS`.
An x32 call fails too, since the filter compares exact call numbers.
The list is written for x86_64 and aarch64, but the runtime builds only for x86_64, the one architecture it's checked on.

V8's entropy comes from the `getrandom` call, and if that fails, the process stops with a message
rather than let V8 seed itself from the clock.

### A read past the roots

The runtime's own reads at startup outside the roots (the CPU and cgroup files, `/proc/self/maps`) fail at the kernel and fall back quietly, and the eval goes on.
On top of the box, every module and `package.json` read is checked against the roots before it happens,
a `package.json` served from the run's earlier read of it included.

A module graph can reach past the roots in three ways:

- The resolver follows links the closure doesn't: one in a nested `node_modules`, or in a subdirectory's own `node_modules`.
- It follows a link the closure drops, one to a directory holding the project or another package's directory, which `gro run` follows.
- It reads a `package.json` symlinked out of the roots at its real path.

Such a read is refused, and the eval fails as `internal`, naming the path, whatever the code did with the error.
To fix it, link the package's own directory directly into the project's `node_modules`, and keep each `package.json` a file.

### The graph

With `--graph`, the envelope ends with the module graph the run loaded:
each module it resolved, each `package.json` a resolution read, and each path a resolution went past finding nothing there.

```json
"graph": {
	"graph_version": 3,
	"roots": ["project:src/config.ts"],
	"modules": [
		{
			"id": "project:src/config.ts",
			"blake3": "…",
			"origin": {"kind": "project"},
			"format": "typescript",
			"imports": [{"specifier": "@x/lib", "resolved": "linked:../lib/index.js", "reach": "static"}]
		}
	],
	"consulted": [{"id": "project:package.json", "blake3": "…", "fields": ["keys", "name", "type"]}],
	"absent": ["project:src/node_modules/@x/lib", "project:src/package.json"],
	"local": {
		"project": "/abs/project",
		"box": ["/abs/project", "/abs/lib"],
		"paths": {"project:src/config.ts": "/abs/project/src/config.ts"}
	}
}
```

A file's id is its real path relative to the project's real directory, P (the [project root](#the-protocol)),
so an id doesn't depend on where the project lives (a module's value can, through `import.meta.url`):
`project:<path>` under P, `node_modules` included,
and `linked:<path>` outside it, with `..` segments (`linked:../lib/index.js` for a package linked from beside the project).
The path is joined by `/`, with `%`, `?`, and `#` percent-encoded,
and a module's query and fragment join its id as its URL has them (`project:src/a.js?x#y`),
so an import with a query or fragment is a module of its own, as it is to V8.
The package's name and version are only in `origin`.
Eval imports no [builtin module](glossary.md#builtin-module) ([the protocol](#the-protocol)), so the dump has no `builtin:` id and no `builtin` origin; a dump that ever holds one does so under a new `graph_version`.
Absolute paths are only in `local`.
Every array is sorted, so the dump is a function of what was read, not of the order the run reached it in.

| field                | what                                                                                                                           |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `graph_version`      | `3`; it changes with any change to the dump a reader must know about, such as a new field, id prefix, origin, format, reach, or consulted field |
| `roots`              | the module the graph loads from: the entry alone (the driver, which has no file, is named by `entry.driver_blake3`)           |
| `modules`            | each module the run resolved, by id                                                                                            |
| `modules[].blake3`   | the BLAKE3 of the bytes read for it, a leading byte order mark included and before any type strip, in hex; `null` if it didn't load, which only a failed run leaves |
| `modules[].origin`   | `{"kind": "project"}`, or `{"kind": "package", name, version, linked}`: the name it was first imported by, its `package.json` `"version"` (`null` when that isn't a string), and whether its real root is outside every `node_modules` |
| `modules[].format`   | `javascript`, run as read, `typescript`, stripped of its types, or `json`, a JSON module; `null` if it didn't load              |
| `modules[].imports`  | each import of it that resolved, `{specifier, resolved, reach}`, by specifier then reach: the specifier as written, the id of the module it resolved to, and `static` or `dynamic` (eval refuses every `import()` before resolving it, so none is `dynamic` in an eval) |
| `consulted`          | each `package.json` a resolution read, `{id, blake3, fields}`, by id, once: `fields` is the sorted set of what the run's resolutions read of it, `exports` (a package's, or a self-reference's from the nearest above an importer), `imports` (the nearest above an importer, for a `#` specifier), `keys` (whether it holds more than `"type"` and `"sideEffects"`, read on the walk up for the project root, which a type marker doesn't end), `name` (a self-reference's, and the project root's, read on the same walk, which says whether the project is Gro's own checkout), `type` (the nearest above a `.js` module), `version` (a package's, its origin's) |
| `absent`             | each path a resolution went on past finding nothing of the kind it looked for, by id: a `package.json` on a walk up, with no file there, and a package in a `node_modules` the search passed, with no directory there; each is the path as looked up |
| `local.project`      | P's absolute path                                                                                                              |
| `local.box`          | the [box](#the-box)'s roots, P first, then the link closure                                                                     |
| `local.paths`        | each file's absolute path, keyed by its id; a module's is under its id cut at the first `?` or `#`                              |

Each `package.json` is read once per run ([resolver](resolver.md#departures-from-node)),
so a consulted file's `blake3` is the hash of the bytes every resolution in the run parsed.
Its `fields` are what the resolutions' outcomes depended on beside the file itself.
A reader that compares a changed file by its fields rather than its hash holds it to the rules of every read too:

- A read refuses a special file (a FIFO, a socket, or a device) and one over 16 MiB.
- A read skips a leading byte order mark and parses the whole file, keeping a duplicated key's last value.
- A read refuses a file that isn't a JSON object, or has a `"name"` or `"type"` that isn't a string.

What the run depended on is `modules` and `consulted` by id and hash and `absent` by id:
a file edited, added in a directory a walk or the package search passed, or moved under a link
changes one of them.
A cache keys on those, with the driver's hash, the runtime, and the invocation (`entry.export`, and `--jit`, which brings WebAssembly).
It never keys on `origin`, whose name is whichever import reached the package first.

Some inputs aren't recorded:

- Where the project lives, which a module can read as `import.meta.url`. So a cache keys on the entry's canonical path (`entry.id`) too.
- What `import.meta.resolve` resolved to, whose file is a module of the graph only if it's also imported.
  When it fails and the code catches it, the `package.json` files it read aren't recorded either.
- A directory's mode. One a walk passed or a package was found through makes a fresh run refuse once it turns world-writable.
- The box's roots. A link added to `node_modules` that changes the closure can make a fresh run fail as `internal`.

`graph` is `null` in these cases only:

- The run never reached its module graph: the module didn't resolve, the box didn't go up, or the process ran out of memory and wrote its prepared envelope.
- A path in it isn't UTF-8, which no id can name, or a module's URL names no file.
- The envelope would pass its cap, which drops it (and fails an `ok: true` one as `serialize`).

Under `ok: true` the value still stands, but there's no graph to cache it on.
A graph the host failed to record (a `package.json` consulted with no read of it kept), or one with a builtin module in it, which eval never imports, fails the eval as `internal`.

A failed run still dumps the graph as far as it got, for diagnosis, under `ok: false`:
a module that resolved but never loaded has a `null` `blake3`,
and the `package.json` files a failed resolution read aren't in `consulted` (the paths it went past are in `absent`).
So only an envelope with `ok: true` describes a run whose graph a caller may cache on.
A reader refuses a `graph_version` it doesn't know.

## Designed

What `gro eval` doesn't have yet. [status](status.md) lists what's built and what isn't across the runtime.

The `fixed` and `seeded` determinism modes beyond `deny` are on the [roadmap](runtime.md#roadmap),
and a hard deadline behind the timeout's cooperative stop is designed ([box](box.md#designed)).
The heap's cap is to be measured against real configs, and whether it bounds one large young object is open ([runtime](runtime.md#open-questions)).
