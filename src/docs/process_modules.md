# process modules

> the running process as [host modules](host_modules.md), one per kind of authority: `env`, `args`, `exit`, `stdin`, `stdout`, `stderr`,
> and the observations `cwd`, `pid`, and `runtime_version`

> **status**: built on both runtimes, but for `stdin` on gro. [On gro](#on-gro), [case by case](#case-by-case), and [designed](#designed) are the runtime's,
> [the Node implementation's gaps](#the-node-implementations-gaps) Node's, and the rest describes the Node implementation, which gro matches except where those sections say otherwise.

```ts
import {env} from '@fuzdev/gro/env.ts';
import {args} from '@fuzdev/gro/args.ts';
import {set_exit_code} from '@fuzdev/gro/exit.ts';
import {stdin} from '@fuzdev/gro/stdin.ts';
import {stdout} from '@fuzdev/gro/stdout.ts';

const token = env.get('SOME_TOKEN'); // `undefined` when it's unset
const ci = env.narrow(['CI']); // a handle limited to `CI`

for await (const chunk of stdin) await stdout.write(chunk); // bytes
if (args.includes('--fail')) set_exit_code(1);
```

The running process is these modules, one per kind of authority, each exporting a binding of its name:

| module               | exports                 | what it carries          | grant on gro |
| -------------------- | ----------------------- | ------------------------ | --------------- |
| `env.ts`             | `env`                   | the environment, secrets | `env`           |
| `args.ts`            | `args`                  | the run's inputs         | `args`          |
| `exit.ts`            | `exit`, `set_exit_code` | control over the run     | `exit`          |
| `stdin.ts`           | `stdin`                 | a channel in             | `stdin`         |
| `stdout.ts`          | `stdout`                | a channel out            | `stdout`        |
| `stderr.ts`          | `stderr`                | a channel out            | `stderr`        |
| `cwd.ts`             | `cwd`                   | an observation           | none            |
| `pid.ts`             | `pid`                   | an observation           | none            |
| `runtime_version.ts` | `runtime_version`       | an observation           | none            |

The grants are the design; [the modules](host_modules.md#the-modules) marks which of these are on gro.

Each is its own import, so a module's use of the process shows in its imports, as for `fs` and `spawn`:
one that writes progress imports `stdout` without holding `stdin` or the environment,
and on gro, where there's no `process` global, each is its own grant,
so a package can be accepted for one without the others.
No module gathers them, since the loader checks a grant per module when the graph links.
The observations need no grant on gro: each is a value that reaches nothing, and what a package learns from one is little
(the directory the run was started in, where its own `import.meta.url` is already its absolute path, the process's id, and the runtime's version),
so the project's modules and a package's import them alike.
They differ on what a reproducible run can allow (`cwd` can be virtualized, `pid` differs every run,
`runtime_version` keys a cache), so each stays a module of its own, and an import of one is a static fact of the graph
that a hermetic run is designed to act on when it links: virtualize `cwd`, keep `runtime_version`, refuse `pid`.
None of that is built: under `gro run` each is the real value.

- `env` is an `Env`. `get(name)` returns the value or `undefined` when it's unset,
  and own names only, so `toString` is unset. `get_all()` returns a frozen null-prototype record of the variables,
  which is what a library edge takes, as `load_env` takes a plain record.
  `narrow(names)` is a handle limited to `names`, and it only shrinks.
  A name outside a narrowed set throws `not_granted`, never `undefined`,
  so a denied name can't be read as an unset one, in the same spirit as fs's "a permission error is never read as a missing file".
  A name in the set that's unset reads as `undefined`.
- Names given to `narrow` are exact and case-sensitive, never a glob, and a `*` is a `TypeError`:
  a holder of a narrowed handle sees the names it was given, and review can read them from the call.
  `spawn.narrow` refuses a `pass_env` glob for the same reason.
- An `Env` is read-only and a snapshot taken when the module loads, the runtime's fixed environment.
  A write to the global's `process.env` afterward changes nothing here, as on gro, where there's no such write.
  Spawned children keep reading the live environment when a `SpawnProgram` is made, since that's when the module reads it,
  and restoring a tool's write to `process.env` (as Gro does around `resolveConfig`) still goes through the global.
- A value can be a secret. The module prints none, and no error holds a value.
  What a read value becomes is the caller's concern, so hand a library a `narrow` or a plain record of only what it needs.
- `args` are the arguments after the script, a frozen real array, what a script under `gro run` or plain `node` is given.
  In the CLI's own process they're the CLI's arguments, the task name included;
  a task reads its parsed args from its context's `task_args`, since a nested `invoke_task` shares this process.
  With `node -e` the first argument is the first, and a script read from stdin as `-` keeps its arguments too.
- `cwd()` is the working directory when the module loaded, checked as for `fs.project`,
  so importing the module throws in a removed directory or one whose path isn't UTF-8.
  On gro it's the directory gro was started in, its real path with any symlink resolved, and in one whose path isn't UTF-8 the import succeeds and `cwd()` throws when called
  (gro doesn't start in a removed one).
- `exit(code?)` exits, and without a `code` uses what `set_exit_code` set, else `0`.
  `set_exit_code(code)` sets the code the process exits with when it ends on its own.
  A code is an integer from 0 to 255, anything else a `TypeError`, checked with no value of the caller's run,
  so a thenable or a `Symbol.toPrimitive` isn't called.
  `exit` runs the spawn module's child cleanup, like any exit Node runs,
  and it drops writes not yet accepted, so await a write before exiting:
  the CLI's entry awaits an empty write to `stdout` and `stderr` before it exits on an uncaught error.
- `stdin` is an `AsyncIterable<Uint8Array>`, read once, each chunk a plain `Uint8Array` copy,
  a second iteration a `TypeError`. Leaving a loop early stops reading, so a child inheriting stdin gets what the read hadn't taken,
  and the process can exit with stdin still open.
- `stdout` and `stderr` take `write(data)`, a string as UTF-8 or a `Uint8Array`,
  resolving once it's accepted, so awaiting each write paces a writer against its reader, and writes not awaited queue in memory.
  A broken pipe, a task piped to `head`, resolves `false` instead of throwing, and so does every later write of data.
  An empty write sends no bytes and resolves once the writes before it are accepted, so awaiting one flushes,
  but it's still a write of no bytes to the descriptor, answered as the descriptor answers it:
  `true` on a pipe whose reader has gone, `false` on such a socket (Node's own `'pipe'` stdio is a socket pair), the first one included,
  and a rejection on a full disk or a descriptor open only for reading.
  Data that's neither a well-formed string nor bytes is a `TypeError`.
  Any other write failure, like a full disk, rejects with `StdioError` of kind `io_error`.
  Their type is `ProcessOutput`, declared in `stdout.ts`; `stdin`'s is `ProcessInput`.
- Each stream has `is_terminal`, read from its descriptor without creating the stream,
  and `colors`, whether output to it is colored, by the rule gro's console decides by ([run](run.md#the-console)).
  A root hands it to whatever colors its output, which then needs no grant of the color variables.
  On Node it's gro's rule, its variables read once, on the first read of `colors`, and the descriptor asked on each read,
  and Node's own console and `styleText` decide by rules of their own (`CI`, `TMUX`, `TERM`'s color depth, never `CLAUDECODE`),
  so what `console.log` colors on Node can differ from `colors`.
- `pid` is for display and for naming what only this process writes, like a temporary or lock file;
  nothing in the host modules takes a pid, so holding one reaches no process.
  `runtime_version` is opaque, like `node/v24.14.0`, for display and for keying a cache by the runtime that made it, compared for equality only.
- `env`'s errors are `EnvError` (kind `not_granted`, its `target` the variable), matched by `is_env_error(error, kind?)`
  in `@fuzdev/gro/env_error.ts`; the streams' are `StdioError` (kind `io_error`, its `target` the stream),
  matched by `is_stdio_error(error, kind?)` in `@fuzdev/gro/stdio_error.ts`.
  Both error modules are apart from the host modules, so matching an error grants nothing;
  on gro each is a builtin module that grants nothing.
  `args`, `exit`, and the observations throw only `TypeError`.

Each module's TSDoc has its contract.

## On gro

On gro, the process modules [the table](host_modules.md#the-modules) marks built are builtin modules, each exporting what its Node module does:
`@fuzdev/gro/args.ts`, whose `args` is a frozen array of strings, the script's arguments, every one after the file `gro run` was given, as written,
or, under `gro <command>`, the command line without its grant flags;
`@fuzdev/gro/exit.ts`, whose `exit` ends the run and whose `set_exit_code` sets the code a run that ends on its own exits with ([below](#exit));
`@fuzdev/gro/env.ts`, whose `env` reads the variables `--allow-env=` grants ([below](#env));
`@fuzdev/gro/stdout.ts` and `@fuzdev/gro/stderr.ts`, whose handles write the process's standard output and error ([below](#stdout-and-stderr));
`@fuzdev/gro/cwd.ts`, whose `cwd` is a frozen function returning the directory gro was started in;
`@fuzdev/gro/pid.ts`, whose `pid` is gro's process id;
and `@fuzdev/gro/runtime_version.ts`, whose `runtime_version` is `gro/<version>+<commit>`, where Node's is `node/<version>`.
`@fuzdev/gro/env_error.ts`, the env module's errors, and `@fuzdev/gro/stdio_error.ts`, the streams', are too ([error classes](host_modules.md#error-classes-on-gro)).

`args` needs the `args` grant, `exit` the `exit` grant, and `stdout` and `stderr` their own, each of which `gro run` gives the project's own modules, and the import is checked when the graph links,
for a static import and `import()` alike: a module of an installed or linked package is refused each,
naming the package, unless the project's [policy file](authority.md#the-policy-file) accepts it for the package,
or under `-A`, which grants every module of the run each builtin module ([run](run.md#the-grant-flags)).
So a dependency accepted nothing can't end the run on its own, though one the project hands `exit` to can call it, as with any handle.
`env` needs the `env` grant, which `--allow-env=` gives the project's own modules for the variables it names, `gro <command>` for its closure's too,
and `-A` every module for every variable; a package is refused it otherwise, and the policy file can't accept it for one ([env on gro](#env)).
The `stdout` and `stderr` grants bound raw writes to the streams, not what reaches the terminal, since the console isn't gated ([stdout and stderr on gro](#stdout-and-stderr)).
`gro eval` imports no builtin module, the grant-free ones included ([eval](eval.md)),
and an `import()` in code compiled from a string is refused, whatever it names ([run](run.md#code-compiled-from-a-string)).
`stdin` isn't on gro yet, refused as [the modules](host_modules.md#the-modules) says.
`@fuzdev/gro/process.ts` and `@fuzdev/gro/process_error.ts`, which Gro has none of, are refused in either spelling too,
the message naming the modules to import instead ([resolver](resolver.md#reserved-specifiers)),
so neither loads from an installed copy of the npm package.

[Case by case](#case-by-case) has what `runtime_version` names,
and each module's cases on gro, under [exit](#exit), [stdout and stderr](#stdout-and-stderr), and [env](#env).
[How a builtin module is made](host_modules.md#how-a-builtin-module-is-made) has its types and `default` export, and how its values are held to the Node module's,
and [error classes on gro](host_modules.md#error-classes-on-gro) the error modules.

## Invariants

- Handles come only from `env`, `Env.narrow`, `stdin`, `stdout`, and `stderr`, through a key private to their implementation,
  and hold their state in private fields, so a method or getter called on any other object throws `TypeError`,
  or, for a write or an iterator's `next` or `return`, rejects with it.
- The handles, `get_all`'s records, their prototypes, and the methods on them are frozen,
  and every prototype is null-prototype, so none of them is thenable even with a polluted `Object.prototype.then`.
  `args` is the exception, a frozen real array, so its prototype is the unfrozen `Array.prototype` and awaiting it adopts a polluted `then`.
  `exit`, `set_exit_code`, and `cwd` are frozen functions, no constructors, taking no receiver.
- An environment read goes through a null-prototype snapshot holding only `process.env`'s own names,
  so an inherited or polluted name reads as unset.
- `narrow` reads its array by index with its length read once, and a name it doesn't allow throws, never `undefined`.
- An exit code is checked by `typeof` first, so nothing the caller passed runs before the refusal.
- A chunk from `stdin` is a plain `Uint8Array` copy, never a `Buffer` or a view of Node's memory.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

- `process.on`, `once`, and `kill` have no equivalent in the process modules,
  so the CLI's uncaught-error and output-error handlers and the spawn module stay on the `process` global.
- The root `Env` allows every name. The runtime's holds only the granted names, and a name outside them throws `not_granted`.
- The snapshot is taken when `env.ts` loads, so a write to `process.env` made before that shows.
- `stdout` and `stderr` read the color variables from `process.env` on the first read of either's `colors` and keep them, so a write to them, or a `process.env` replaced, before that read shows.
- `args` under `node -e` and `node -p` depends on the undocumented `process._eval`, since no documented API says the process has no script.
- `exit` in a Node worker ends the thread rather than the process.
- Node's writes to pipes are asynchronous, queued in memory behind a slow reader, and `exit` drops any not yet accepted,
  where the runtime writes each inline, taken whole by the kernel before the call returns, so it drops none and a slow reader stalls the run.
  On POSIX Node's writes to files and terminals block until the kernel takes them, as the runtime's do.
- Node's stream `write` is the stream's own, and the streams are created on first use, so code that patched `write`
  or replaced `process.stdout` by then runs inside a write. The modules' other Node functions are copied at load.
  `EventEmitter.prototype` and the stream classes aren't, so code that patches them runs inside these ops holding the raw stream.
- A chunk read from stdin passes through Node's iterator, so a polluted `then` can replace it.

## Case by case

The runtime's, module by module.

### runtime_version

`runtime_version` carries the commit the binary was built from, as `gro --version` prints it,
so that builds of different commits never share what a cache keys by the string:
the full SHA, never a prefix of it, since the string is only compared, where a collision costs more than length does.
It's written as semver writes build metadata, and it's a constant of the build, read from nothing when a run starts.
A build whose working tree differed from its commit ends in `-dirty`, like `gro/<version>+<commit>-dirty`,
which names the commit, not the sources: two such builds of one commit read alike whatever each was built from,
so a dirty build's `runtime_version` isn't an identity, and a cache it keys can be another build's.
A build that embeds no commit, a plain `cargo build` or a `cargo xtask build` of a tree git can't read,
is `gro/<version>` alone, which every such build of that version shares, so it isn't an identity either.

### exit

`exit(code?)` ends the process inside the call, as Node's `process.exit` does: no `finally` block runs, no queued job, no timer,
and an error that was unwinding is never reported. What the console wrote before it is whole, since the console writes when it's called.
Its code is the one given, else the one `set_exit_code` set, else `0`, and it reaches the process's exit status as it is, 0 to 255.
`set_exit_code(code)` sets the code of a run that then ends on its own; a run that fails exits 1 whatever was set
([run](run.md#errors-and-exit-codes) has the table, with the rule for a refused `import()`).
The host checks a code as the value it is, a number that is an integer from 0 to 255, converting nothing:
a string, a boxed number, a thenable, and an object with a `Symbol.toPrimitive` are each a `TypeError` with the Node module's message,
the realm's own `TypeError` whatever the global of that name has become, and no property of the value is read.
The code set is the run's state, kept by the host, not the module's.
Nothing is flushed, because nothing is buffered: on gro the console and the stream modules each write inline ([below](#stdout-and-stderr)).
On Node, `exit` also runs the spawn module's child cleanup; on gro it kills every child the run started and hasn't reaped,
each group a child leads with it, before the embedder's step ends the process ([spawn on gro](spawn.md#on-gro)).

### stdout and stderr

The `stdout` and `stderr` grants bound raw writes to the stream, not the stream: the console isn't gated, and writes to the same descriptors from every module of a run, a package's included,
so the link-time check is a boundary on what imports the modules, not on what reaches the terminal.
A write is inline and synchronous, through the one path the console writes by: the bytes reach the kernel before `write` returns its promise, already settled,
so the run's output keeps program order across `console`, `stdout`, and `stderr`, which is one of the orders Node can produce,
and nothing is buffered, so `exit` drops no write, where Node drops what it hadn't accepted, and a write that failed leaves nothing a later write could carry out.
The cost is that a slow reader stalls the run, as it stalls the console.
A descriptor something else made non-blocking (a process sharing the open file, as Node does its own stdio) is waited on with a short sleep that doubles to a millisecond, not a spinning core.
`write` reads its data as the value it is, running no code of a caller's:
a string as UTF-8, a lone surrogate a `TypeError`; a `Uint8Array`, a subclass's included, copied, one of a detached buffer a `TypeError`;
anything else a `TypeError` with the Node module's message, a boxed string and a proxy of an array among them.
A fixed-length view a resize left out of its buffer's bounds writes nothing and resolves `true`, as on Node.
Empty data resolves `true` with no system call, whatever the descriptor is, where Node's is answered as the descriptor answers it, as above.
A reader gone (`EPIPE`, or `ECONNRESET` from a socket) resolves `false`, as the kernel says each time, so an empty write after it still resolves `true`;
any other failure rejects with `StdioError` `io_error`, its `target` the stream and its `cause` an `Error` holding what the OS said, as on Node, whose `cause` is its own error.
A call on anything but the module's own handle rejects with a `TypeError`, as on Node, and so does a call on the other stream's handle, which Node writes to that handle's stream.
`is_terminal` is the handle's own frozen data, asked of the OS once, when the run first imports the module, where Node's is a getter on the prototype that asks each time.
`colors` is the handle's own frozen data too, the console's own decision for the stream, fixed when the run starts.
The runtime reads it from the console's options and never decides it again, so a run's code colors exactly as its console does.
A closed descriptor 1 or 2 is open on `/dev/null` by the time a run starts, so writes to it succeed and go nowhere.

### env

`env` needs the `env` grant, which `gro run --allow-env=A,B` gives the project's own modules, for exactly those variables,
and `gro <command>` its closure's variables joined to the flag's,
and `-A` gives every module, for every variable ([run](run.md#the-grant-flags)); a package is refused it otherwise, and the policy file can't accept it for one ([authority](authority.md#the-policy-file)).
The runtime reads the granted variables once, as the run starts, so `env` is the environment then, fixed.
The root `env` reads only the granted names, where Node's reads every variable: an unset one is `undefined`,
and any other name throws `EnvError` `not_granted`, as a name outside a narrowed handle's set does on both runtimes,
the error's message `not_granted: NAME`, never a value.
`get_all()` is the handle's frozen null-prototype record of the variables it may read that are set, the same object each call, in the order gro read them.
`narrow(names)` checks each name in order, a name outside the receiver's set throwing `not_granted` at `narrow`, as on Node, before any `get`.

A handle is the runtime's: an object it makes of the module's prototype, a frozen null-prototype record of one function per method,
holding what the handle may read under a key no program can name, list, or read, then frozen.
A method checks it was called on a handle the runtime made, so an object of the same prototype, a copy, a proxy of a handle,
and any other receiver is a `TypeError`, and `narrow` makes a handle of the receiver's prototype.
Each method reads its arguments as the values they are, converting nothing and running no code of a caller's:
a name is a string, checked as on Node (non-empty, well-formed, no NUL, no `=`, no `*` for `narrow`), with Node's messages,
and `narrow`'s names an array, each element read as its own data.
So, by design, unlike Node: a name list that's a proxy, or an element given through a getter, is a `TypeError`;
the prototype has no `constructor`, so nothing reached from a handle makes another;
and its methods are enumerable, as an object literal makes them, where a class's aren't.
Its methods are frozen, as the prototype is, on both runtimes, since every holder of a handle shares them, so writing a property on one is a `TypeError`.
A name refused `not_granted` fails the run, though the program caught the error, and is listed after it by name ([run](run.md#a-refusal-fails-the-run)),
so a probe for a variable the run wasn't given can't pass as an unset one;
one the root refused is named in the hint after the list, the `--allow-env=` that would grant it, when it's ASCII letters, digits, and `_`, and one a narrowed handle refused isn't.

## Designed

### stdin

- Return chunks as owned buffers, never a view of memory the runtime reuses.
