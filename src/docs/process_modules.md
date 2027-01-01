# process modules

> the running process as [host modules](host_modules.md), one per kind of authority: `env`, `args`, `exit`, `stdin`, `stdout`, `stderr`,
> and the observations `cwd`, `pid`, and `runtime_version`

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

> **status**: built on both runtimes.
> [On gro](#on-gro) and [case by case](#case-by-case) are about the runtime, and [the Node implementation's gaps](#the-node-implementations-gaps) about Node.
> The other sections describe the Node implementation, which gro matches except where the sections about gro say otherwise.

Each module exports a binding of its own name:

| module               | exports                 | what it carries          | grant on gro |
| -------------------- | ----------------------- | ------------------------ | ------------ |
| `env.ts`             | `env`                   | the environment, secrets | `env`        |
| `args.ts`            | `args`                  | the run's inputs         | `args`       |
| `exit.ts`            | `exit`, `set_exit_code` | control over the run     | `exit`       |
| `stdin.ts`           | `stdin`                 | a channel in             | `stdin`      |
| `stdout.ts`          | `stdout`                | a channel out            | `stdout`     |
| `stderr.ts`          | `stderr`                | a channel out            | `stderr`     |
| `cwd.ts`             | `cwd`                   | an observation           | none         |
| `pid.ts`             | `pid`                   | an observation           | none         |
| `runtime_version.ts` | `runtime_version`       | an observation           | none         |

The grants are the design. [The modules](host_modules.md#the-modules) marks which of these are on gro.

A module's use of the process shows in its imports, as for `fs` and `spawn`.
One that writes progress imports `stdout`, and holds neither `stdin` nor the environment.
gro has no `process` global, and each module is its own grant there, so a package can be accepted for one without the others.
No module gathers them, because the loader checks a grant per module when the graph links.

`cwd`, `pid`, and `runtime_version` need no grant.
Each is a value that reaches nothing, and a package learns little from it:
the directory the run was started in (the package's own `import.meta.url` is already its absolute path), the process's id, and the runtime's version.

They are separate modules because a reproducible run can't treat them alike, and the import graph shows which are used.
As designed, a hermetic run acts on that when the graph links.
It virtualizes `cwd`, keeps `runtime_version`, which keys a cache, and refuses `pid`, which differs every run.
None of that is built: under `gro run` each is the real value.

Each module's TSDoc has its contract.

## env and args

```ts
const ci = env.narrow(['CI', 'GITHUB_REF']);
ci.get('CI'); // its value, or `undefined` when it's unset
load_config(ci.get_all()); // a plain record of the ones that are set, for a library
ci.get('HOME'); // throws an `EnvError` whose message is `not_granted: HOME`
```

`env` is an `Env`, read-only:

- `get(name)` returns the variable's value, or `undefined` when it's unset. It reads own names only, so `toString` is unset.
  On gro a name the run wasn't granted throws `not_granted` ([below](#env)).
- `get_all()` returns the variables that are set, as a frozen null-prototype record.
  Pass it where a library takes a plain record, as `load_env` does.
- `narrow(names)` returns a handle limited to `names`. It only shrinks.
  - A name outside a narrowed set throws `not_granted`, so a denied name can't be read as an unset one.
    A name in the set that's unset reads as `undefined`.
  - Names are exact and case-sensitive, never a glob, and a `*` is a `TypeError`.
    So a holder of a narrowed handle sees the names it was given, and review can read them from the call.
    `spawn.narrow` refuses a `pass_env` glob for the same reason.

**It's a snapshot**, taken when the module loads, so a later write to `process.env` changes nothing here.
gro's environment is fixed too, and has no such write.
On Node a spawned child's environment doesn't come from this snapshot: the spawn module reads the live `process.env` when a `SpawnProgram` is made.
So restoring a tool's write to `process.env`, as Gro does around `resolveConfig`, still goes through the global.

**A value can be a secret.** The module prints none, and no error holds a value.
What happens to a value once it's read is up to the caller, so hand a library a `narrow`, or a plain record, of only what it needs.

`args` is a frozen real array of the arguments after the script, the same under `gro run` and plain `node`:

- In the CLI's own process they're the CLI's arguments, the task name included.
  A task reads its parsed args from its context's `task_args` instead, since a nested `invoke_task` shares this process.
- Under `node -e` there's no script, so `args` starts at the first argument.
- A script read from stdin as `-` keeps its arguments too.

## exit and set_exit_code

- `exit(code?)` exits now. Without a `code` it uses the one `set_exit_code` set, else `0`.
- `set_exit_code(code)` sets the code the process exits with when it ends on its own.
- A code is an integer from 0 to 255, and anything else is a `TypeError`.
  The check runs no code of the caller's, so a thenable or a `Symbol.toPrimitive` isn't called.

`exit` runs the spawn module's child cleanup, as any exit Node runs does.

On Node it also drops writes not yet accepted, so await a write before you exit.
The CLI's entry does: it awaits an empty write to `stdout` and `stderr` before it exits on an uncaught error.

## The streams

```ts
await stdout.write('building\n'); // `false` once the reader has gone, as after `| head`
await stdout.write(''); // resolves once the writes before it are accepted
if (stdout.is_terminal) await stdout.write('\r');
```

**`stdin`** is an `AsyncIterable<Uint8Array>`, each chunk a plain `Uint8Array` copy.
It's read once, and a second iteration is a `TypeError`.
Leaving a loop early stops reading. A child that inherits stdin then gets what the read hadn't taken, and the process can exit with stdin still open.

**`stdout` and `stderr`** take `write(data)`, a string as UTF-8 or a `Uint8Array`.
It resolves `true` once the data is accepted, so awaiting each write paces a writer against its reader.
Writes you don't await queue in memory.

- A broken pipe, as when a task is piped to `head`, resolves `false` instead of throwing, and so does every later write of data.
- An empty write sends no bytes and resolves once the writes before it are accepted, so awaiting one flushes.
  It's still a write of no bytes to the descriptor, which answers it:
  - `true` on a pipe whose reader has gone
  - `false` on a socket whose reader has gone, the first empty write included. Node's own `'pipe'` stdio is a socket pair.
  - a rejection on a full disk, or on a descriptor open only for reading
- Data that's neither a well-formed string nor bytes is a `TypeError`.
- Any other write failure, like a full disk, rejects with `StdioError` of kind `io_error`.

**Each stream has `is_terminal`**, read from its descriptor without creating the stream.

**`stdout` and `stderr` have `colors`**, whether output to the stream is colored, by the rule gro's console decides by ([run](run.md#the-console)).
Hand it from a root to whatever colors its output, which then needs no grant of the color variables.
Node follows the same rule. It reads the variables once, on the first read of `colors`, and asks the descriptor on each read.
Node's own console and `styleText` decide by other rules (`CI`, `TMUX`, `TERM`'s color depth, never `CLAUDECODE`),
so what `console.log` colors on Node can differ from `colors`.

The type of `stdout` and `stderr` is `ProcessOutput`, declared in `stdout.ts`. `stdin`'s is `ProcessInput`.

## The observations

- `cwd()` is the working directory when the module loaded, checked as for `fs.project`.
  - On Node, importing the module throws in a removed directory, or in one whose path isn't UTF-8.
  - On gro it's the directory gro was started in, as its real path with any symlink resolved.
    In one whose path isn't UTF-8 the import succeeds and `cwd()` throws when called. gro doesn't start in a removed one.
- `pid` is for display, and for naming what only this process writes, like a temporary or lock file.
  Nothing in the host modules takes a pid, so holding one reaches no process.
  In a run with a [process list of its own](box.md#the-runs-process-list), `pid` is the run's id there, a random one that names nothing outside the run.
- `runtime_version` is an opaque string like `node/v24.14.0`.
  Use it for display, or to key a cache by the runtime that made it, and compare it for equality only.

## Errors

```ts
import {is_env_error} from '@fuzdev/gro/env_error.ts';

try {
	env.get('SOME_TOKEN');
} catch (error) {
	if (!is_env_error(error, 'not_granted')) throw error; // on gro the run still fails
}
```

- `env` throws `EnvError`, of kind `not_granted`, its `target` the variable.
  Match one with `is_env_error(error, kind?)` from `@fuzdev/gro/env_error.ts`.
- The streams reject with `StdioError`, of kind `io_error`, its `target` the stream.
  Match one with `is_stdio_error(error, kind?)` from `@fuzdev/gro/stdio_error.ts`.
- `args`, `exit`, and the observations throw only `TypeError`.

Both error modules are apart from the host modules, so matching an error grants nothing. On gro each is a builtin module that needs no grant.

## On gro

The process modules [the table](host_modules.md#the-modules) marks built are builtin modules on gro, each exporting what its Node module does:

- `args.ts`: `args` is a frozen array of strings. Under `gro run` it's every argument after the file, as written.
  Under `gro <command>` it's the command line without its grant flags.
- `exit.ts`: `exit` ends the run, and `set_exit_code` sets the code for a run that ends on its own ([below](#exit)).
- `env.ts`: `env` reads the variables `--allow-env=` grants ([below](#env)).
- `stdin.ts`: the handle reads the process's standard input ([below](#stdin)).
- `stdout.ts` and `stderr.ts`: the handles write the process's standard output and error ([below](#stdout-and-stderr)).
- `cwd.ts`: `cwd` is a frozen function returning the directory gro was started in.
- `pid.ts`: `pid` is gro's process id.
- `runtime_version.ts`: `runtime_version` is `gro/<version>+<commit>`, where Node's is `node/<version>`.
- `env_error.ts` and `stdio_error.ts`: the env module's errors and the streams' ([error classes](host_modules.md#error-classes-on-gro)).

What each needs:

- **`args`, `exit`, `stdin`, `stdout`, and `stderr`** each need the grant of their name, which `gro run` gives the project's own modules.
  - A module of an installed or linked package is refused the import, naming the package.
    It's let through where the project's [policy file](authority.md#the-policy-file) accepts the module for that package,
    and under `-A`, which grants every module of the run each builtin module ([run](run.md#the-grant-flags)).
  - A static import is checked when the graph links, and an `import()` is checked the same way.
  - So a dependency accepted nothing can't end the run on its own. One the project hands `exit` to can call it, as with any handle.
- **`env`** needs the `env` grant.
  - `--allow-env=` gives it to the project's own modules, for the variables it names. `gro <command>` gives it for its closure's variables too.
  - `-A` gives it to every module, for every variable.
  - A package is refused it otherwise, and the policy file can't accept it for one.
- The `stdout` and `stderr` grants bound raw writes to the streams. They don't bound what text reaches the terminal, since the console isn't gated ([below](#stdout-and-stderr)).

What isn't there:

- `gro eval` imports no builtin module, the grant-free ones included ([eval](eval.md)).
- An `import()` in code compiled from a string is refused, whatever it names ([run](run.md#code-compiled-from-a-string)).
- `@fuzdev/gro/process.ts` and `@fuzdev/gro/process_error.ts` don't exist, and are refused in either spelling.
  The message names the modules to import instead ([resolver](resolver.md#reserved-specifiers)), so neither loads from an installed copy of the npm package.

[How a builtin module is made](host_modules.md#how-a-builtin-module-is-made) has their types and `default` export, and how their values are held to the Node modules'.

## Invariants

- Handles come only from `env`, `Env.narrow`, `stdin`, `stdout`, and `stderr`, through a key private to their implementation.
  They hold their state in private fields, so a method or getter called on any other object throws `TypeError`.
  A write, or an iterator's `next` or `return`, rejects with it instead.
- The handles, `get_all`'s records, their prototypes, and the methods on them are frozen.
  Every prototype is null-prototype, so none of them is thenable, even with a polluted `Object.prototype.then`.
- `args` is the exception: a frozen real array, whose prototype is the unfrozen `Array.prototype`, so awaiting it adopts a polluted `then`.
- `exit`, `set_exit_code`, and `cwd` are frozen functions. They aren't constructors, and take no receiver.
- An environment read goes through a null-prototype snapshot holding only `process.env`'s own names,
  so an inherited or polluted name reads as unset.
- `narrow` reads its array by index, with its length read once. A name it doesn't allow throws, never reads as `undefined`.
- An exit code is checked by `typeof` first, so nothing the caller passed runs before the refusal.
- A chunk from `stdin` is a plain `Uint8Array` copy, never a `Buffer` or a view of Node's memory.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

- `process.on`, `once`, and `kill` have no equivalent in the process modules.
  So the CLI's uncaught-error and output-error handlers, and the spawn module, stay on the `process` global.
- The root `Env` allows every name. The runtime's holds only the granted names, and a name outside them throws `not_granted`.
- The snapshot is taken when `env.ts` loads, so a write to `process.env` made before that shows.
- `stdout` and `stderr` read the color variables from `process.env` on the first read of either's `colors`, and keep them.
  So a write to those variables, or a replaced `process.env`, shows if it came before that read.
- `args` under `node -e` and `node -p` depends on the undocumented `process._eval`, since no documented API says the process has no script.
- `exit` in a Node worker ends the thread, not the process.
- Node's writes to pipes are asynchronous and queue in memory behind a slow reader, and `exit` drops any not yet accepted.
  The runtime writes each inline: the kernel has taken it whole before the call returns. So it drops none, and a slow reader stalls the run.
  On POSIX, Node's writes to files and terminals block until the kernel takes them, as the runtime's do.
- A write calls Node's own stream `write`, and the streams are created on first use.
  So code that patched `write`, or replaced `process.stdout`, by then runs inside a write.
- The modules' other Node functions are copied at load. `EventEmitter.prototype` and the stream classes aren't,
  so code that patches them runs inside these ops and holds the raw stream.
- A chunk read from stdin passes through Node's iterator, so a polluted `then` can replace it.

## Case by case

What the runtime does, module by module.

### runtime_version

`runtime_version` carries the commit the binary was built from, as `gro --version` prints it, written as semver writes build metadata.
So builds of different commits never share what a cache keys by the string.
It's the full SHA, because the string is only compared, and there a collision costs more than length does.
It's a constant of the build, and nothing is read for it when a run starts.

Two kinds of build have a `runtime_version` that isn't an identity, so a cache it keys can be another build's:

- A build whose working tree differed from its commit ends in `-dirty`, like `gro/<version>+<commit>-dirty`.
  That names the commit and not the sources, so two such builds of one commit read alike whatever each was built from.
- A build that embeds no commit is `gro/<version>` alone, which every such build of that version shares.
  That's a plain `cargo build`, or a `cargo xtask build` of a tree git can't read.

### exit

`exit(code?)` ends the process inside the call, as Node's `process.exit` does.
No `finally` block runs, no queued job, and no timer, and an error that was unwinding is never reported.

**The code.** It's the one given, else the one `set_exit_code` set, else `0`, and it reaches the process's exit status as it is, 0 to 255.
`set_exit_code(code)` sets the code of a run that then ends on its own. A run that fails exits 1 whatever was set
([run](run.md#errors-and-exit-codes) has the table, with the rule for a refused `import()`).
The host keeps that code as the run's state, not the module's.

**The check.** The host checks a code as the value it is, a number that is an integer from 0 to 255, and converts nothing.
A string, a boxed number, a thenable, and an object with a `Symbol.toPrimitive` are each a `TypeError` with the Node module's message, and no property of the value is read.
The `TypeError` is the realm's own, whatever the global of that name has become.

**Output.** What the console wrote before `exit` is whole.
Nothing is flushed, because nothing is buffered: the console and the stream modules each write inline ([below](#stdout-and-stderr)).

**Children.** On Node, `exit` runs the spawn module's child cleanup.
On gro it kills every child the run started and hasn't reaped, and the group of each child that leads one, before the process ends ([spawn on gro](spawn.md#on-gro)).

### stdin

**A `next()` is one read**, of up to 64 KiB, begun when it's asked for.
Nothing is read ahead, so a child that inherits stdin after a loop is left starts where the last chunk ended, where on Node it can start past it.
Each chunk is a buffer of its own, never a view of memory the runtime reuses.

**Calls are taken in order.** A `next()` or a `return()` made while a `next()` is pending waits for it, as on Node, so a `return()` cuts no read short.
Once the input has ended, a read has failed, or a `return()` was taken, every later `next()` is done and reads nothing.

**A pending read keeps the run alive**, awaited or not, as on Node. It never holds back an end:
`exit`, an uncaught error, and a signal each end the run at once with a read still waiting, because the read is on a thread of its own that nothing waits for.

**What it reads from.**

- A descriptor something else made non-blocking is waited for when it has nothing.
- A read the OS refuses rejects with `StdioError` `io_error`, its `cause` what the OS said.
  A directory is one in a run in no box, where Node reads it as empty. A boxed run refuses to start with one there ([box](box.md)).
- A stdin that was closed when gro started is empty, as on Node.
- A terminal gives a line once it's entered, and its keys act as on any program: `^D` on an empty line ends the input, and `^C` ends the run.
  A run in the background that reads it is stopped by `SIGTTIN`.

`is_terminal` is the handle's own frozen data, asked of the OS once, when a run first imports the module.

**What the grant bounds.** Importing the module is the grant, a boundary for a package the policy file doesn't accept it for.
The project's own modules hold it by default. A package handed the handle can read with it, as with any handle,
and one that patches what the project's reads pass through can catch what they give ([authority](authority.md#the-policy-file)).

### stdout and stderr

**What the grants bound.** The `stdout` and `stderr` grants bound raw writes to the stream, not the stream.
The console isn't gated, and writes to the same descriptors from every module of a run, a package's included.
So the link-time check is a boundary on what imports the modules, not on what text reaches the terminal.

`write` sends its data as it is, control sequences included. On a terminal the console escapes them, but for colors and styles ([run](run.md#the-console)).
So a progress bar or a full-screen program writes through these modules, whose import is its grant.

**A write is inline and synchronous**, through the one path the console writes by.
The bytes reach the kernel before `write` returns its promise, which is already settled.

- The run's output keeps program order across `console`, `stdout`, and `stderr`, one of the orders Node can produce.
- Nothing is buffered, so `exit` drops no write, where Node drops what it hadn't accepted. A write that failed leaves nothing for a later write to carry out.
- A slow reader stalls the run, as it stalls the console.
- Something else can make a descriptor non-blocking: a process sharing the open file, as Node does its own stdio.
  gro waits on one with a short sleep that doubles to a millisecond, rather than spin a core.

**What it takes.** `write` reads its data as the value it is, and runs no code of a caller's:

- a string, written as UTF-8. A lone surrogate is a `TypeError`.
- a `Uint8Array`, a subclass's included, which is copied. One of a detached buffer is a `TypeError`.
  A fixed-length view that a resize left out of its buffer's bounds writes nothing and resolves `true`, as on Node.
- Anything else is a `TypeError` with the Node module's message, a boxed string and a proxy of an array among them.

**How it settles:**

- Empty data resolves `true` with no system call, whatever the descriptor is. Node's is answered by the descriptor, [as above](#the-streams).
- A reader that has gone (`EPIPE`, or `ECONNRESET` from a socket) resolves `false`, each time the kernel says so. So an empty write after it still resolves `true`.
- Any other failure rejects with `StdioError` `io_error`, its `target` the stream.
  Its `cause` is an `Error` holding what the OS said, where Node's `cause` is Node's own error.
- A call on anything but the module's own handle rejects with a `TypeError`, as on Node.
  So does a call on the other stream's handle, which Node writes to that handle's stream.

**`is_terminal` and `colors`** are the handle's own frozen data.
The OS is asked for `is_terminal` once, when the run first imports the module, where Node's is a getter on the prototype that asks each time.
`colors` is the console's own decision for the stream, fixed when the run starts.
The runtime reads it from the console's options and never decides it again, so a run's code colors exactly as its console does.

A closed descriptor 1 or 2 is open on `/dev/null` by the time a run starts, so writes to it succeed and go nowhere.

### env

**Who holds it.** `env` needs the `env` grant ([run](run.md#the-grant-flags)):

- `gro run --allow-env=A,B` gives it to the project's own modules, for exactly those variables.
- `gro <command>` gives them its closure's variables joined to the flag's.
- `-A` gives it to every module, for every variable.
- A package is refused it otherwise, and the policy file can't accept it for one ([authority](authority.md#the-policy-file)).

**What it reads.** The runtime reads the granted variables once, as the run starts, and `env` is that environment, fixed.

- The root `env` reads only the granted names, where Node's reads every variable. A granted name that's unset is `undefined`.
- Any other name throws `EnvError` `not_granted`, as a name outside a narrowed handle's set does on both runtimes.
  The error's message is `not_granted: NAME`, never a value.
- `get_all()` is the handle's frozen null-prototype record of the variables it may read that are set.
  It's the same object each call, in the order gro read them.
- `narrow(names)` checks each name in order. One outside the receiver's set throws `not_granted` at `narrow`, as on Node, before any `get`.

**A refusal fails the run**, though the program caught the error, and is listed after it by name ([run](run.md#a-refusal-fails-the-run)).
So a probe for a variable the run wasn't given can't pass as an unset one.
When the root refused the name, and it's ASCII letters, digits, and `_`, a hint after the list names the `--allow-env=` that would grant it.
A name that a narrowed handle refused gets no hint.

**A handle is the runtime's.** It's a frozen object the runtime makes of the module's prototype, a frozen null-prototype record of one function per method.
It holds what it may read under a key no program can name, list, or read.
A method checks that it was called on a handle the runtime made, so an object of the same prototype, a copy, a proxy of a handle, and any other receiver are each a `TypeError`.
`narrow` makes a handle of the receiver's prototype.

**Arguments are read as the values they are**, converting nothing and running no code of a caller's.
A name is a string, checked as on Node and with Node's messages: non-empty, well-formed, with no NUL, no `=`, and for `narrow` no `*`.
`narrow`'s names are an array, each element read as its own data.

By design, these differ from Node:

- A name list that's a proxy, or an element given through a getter, is a `TypeError`.
- The prototype has no `constructor`, so nothing reached from a handle makes another.
- The prototype's methods are enumerable, as an object literal makes them, where a class's aren't.

The methods are frozen on both runtimes, as the prototype is, since every holder of a handle shares them. Writing a property on one is a `TypeError`.
