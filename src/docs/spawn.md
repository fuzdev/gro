# spawn

> the [host module](host_modules.md) that runs programs, `@fuzdev/gro/spawn.ts`: program handles and what pins them, a child's environment and streams,
> what the runtime adds, and what the Node implementation can't hold

```ts
import {spawn} from '@fuzdev/gro/spawn.ts';
import {stdout} from '@fuzdev/gro/stdout.ts';

const git = spawn.program('git', {pass_env: ['GIT_*', 'SSH_AUTH_SOCK']});
const status = await git.out(['status', '--porcelain']);
if (status.kind === 'exited' && status.code === 0) console.log(status.stdout);
await git.run(['fetch'], {cwd: repo_dir}); // `repo_dir` an fs handle, stdio inherited
const commit = await git.out(['commit', '-m', message], {stdin: 'inherit'}); // captured, and may prompt
const blob = await git.out_bytes(['cat-file', 'blob', hash]); // `blob.stdout` a `Uint8Array`
const batch = await git.out_bytes(['cat-file', '--batch'], {
	stdin: new TextEncoder().encode(oids.join('\n') + '\n') // sent while the output is read
});

const dev = await spawn.program('node_modules/.bin/vite').start(['dev']); // stdio inherited, a live child
await dev.closed; // or `dev.kill()`, or `await using` to stop it when the scope ends

const check = await spawn.program('node_modules/.bin/svelte-check').start([], {
	stdio: ['inherit', 'pipe', 'pipe'],
	timeout_ms: 300_000
});
for await (const chunk of check.stdout!) await stdout.write(chunk);
const result = await check.closed;
```

> **status**: built on both runtimes.
> [On gro](#on-gro), [case by case](#case-by-case), and [designed](#designed) are about the runtime, and [the Node implementation's gaps](#the-node-implementations-gaps) about Node.
> The other sections describe the Node implementation, which gro matches except where the sections about gro say otherwise.

**A program handle bounds which binary runs, not what it does.**
For most tools the arguments are code (`git -c core.sshCommand=…`, `node -e`, `ssh -o ProxyCommand=`, `find -exec`),
and a tool reads its own config from the project and `HOME`.

So on gro what bounds a spawn grant is the box around the child.
A command of Gro's and `gro run` start each program in a box of its own inside the run's ([box](box.md#the-box-for-runs-and-children)).
As designed, the policy diff shows a spawn grant that way.

## Finding a program

```ts
const git = spawn.program('git'); // the first on `PATH`, or throws `SpawnError` `not_found`
const gh = spawn.find('gh'); // `null` when there's none
const vite = spawn.program('node_modules/.bin/vite'); // a project's tool, by its path
const built = spawn.program_in(cache, 'release/tool'); // beneath an fs handle
```

`spawn.program(name, options?)` makes a `SpawnProgram`, the capability to run one executable.
The name is resolved once, when the handle is made, and pinned for the handle's life.
`spawn.find(name, options?)` is the same but returns `null` for `not_found`. Any other failure, like `not_executable`, still throws.

A name must be a non-empty string without a NUL byte or a lone surrogate, else a `TypeError`.
`.bat` and `.cmd` are refused, by the name and by the pin's real path.

### A bare name

A bare name walks the host's `PATH` synchronously, absolute entries only, to the first regular executable.

The walk skips every `node_modules/.bin` entry. So the ones `npm run` and `deno task` put ahead of the rest are never searched,
and a dependency's `.bin/git` can't shadow `spawn.program('git')`.

An entry counts as one when its last two segments are `node_modules` and `.bin`.
It's judged by its text, with empty and `.` segments dropped, `..` resolved lexically, and no symlink resolved.
So the walk does search an entry that reaches a `.bin` directory through a symlink, or a directory a tool fills with bins under another name.

### A name containing a slash

A name containing `/` resolves against the project root, and is the only way to reach a project's tools.

The check is lexical. A name that's absolute, or that climbs above the project through `..`, is `not_granted`.
A symlink beneath the project is pinned wherever it leads, as a `PATH` entry would be.

### A program beneath a handle

`spawn.program_in(dir, name, options?)` finds a program beneath an fs handle's directory.
Use it for what a run builds outside the project, like a cargo binary under a cache directory.

- `dir` must be a handle from this copy of `fs`, read-only or not. A forged object or another copy's handle is a `TypeError`.
- `name` is relative, and resolves as `dir` resolves any path. A relative link that stays inside, like a `.bin` link, is followed.
- A name that leads outside is `not_granted`, with the `FsError` (`outside_root`) as its cause's `cause`.
  That's an absolute name, a climb above `dir`, an absolute symlink, or a relative one that climbs out.
  The absolute name and the climb are refused before anything on disk is read.
- The pin, the script rules, and the environment are `program`'s.
  `argv[0]`, and a script's `$0`, is the absolute path it was found at: the handle's real path joined with the name, symlinks kept.

`spawn.find_in(dir, name, options?)` returns `null` where `program_in` throws `not_found`: a missing name, a path through a file, a directory, or a trailing `/`.
A failure to resolve the name another way, like a directory on the way this user can't search, is never a miss.
It's `not_executable`, with the `FsError` as its cause's `cause`.

### How Gro's tasks find a tool

- **A tool the project declares**, like `eslint` and `svelte-kit`, is found only at the project's `node_modules/.bin/<name>`.
  A builtin finds one through its `host.programs`, whose `local` program grants look there with `find_local_cli` (`cli.ts`), and a root with `to_cli_finder`.
  So a tool installed only in an ancestor's `node_modules`, as a workspace hoists one, isn't found.
- **A tool the project needn't declare**, like `vite` and Gro itself, is found with `find_cli`.
  It tries that path first and then the bare name on `PATH`, so it doesn't find one in an ancestor's `node_modules` either.
- **`git`, `node`, and the package manager** go straight to `spawn`.

## What a pin holds

The pin is the executable's real path, so a later `PATH` change changes nothing.
A handle's `name` and `path` are for display. The pin itself is private, and `path` is the real path, for a script too.

### A native binary

A native binary runs at its real path, unchecked, so a swapped symlink changes nothing either.

- A bare name is its own `argv[0]`, since a multicall binary like `~/.cargo/bin/cargo -> rustup` picks its behavior from it.
- A name containing `/` passes its lexical project-absolute path.
  So a tool that finds itself through `argv[0]`, like a virtualenv's `python`, still does under another `cwd`.

### A script

A `#!` script runs at the path it was found at, symlinks included: the `PATH` entry's, or the lexical project-absolute one.
The kernel hands the interpreter that path as `$0` and drops `argv[0]`, so a script sees the name it was called through, as from a shell:

- Debian's `psql`, a link to the `pg_wrapper` script that dispatches on `$0`, runs as `psql`.
- A `node_modules/.bin` link to a Node script sees the `.bin` path as `process.argv[1]`.

**It's pinned by identity**, the device and inode of the descriptor its first bytes were read from.
Each launch stats the found path again just before the exec:

- A path that leads to another file throws `launch_failed`: a link retargeted, or a file renamed over the pin. So does one that no longer resolves.
- The same file reached by a new real path still runs, as when a directory above it is moved and linked back.
- A script rewritten in place still matches, and so does one deleted and recreated on a reused inode.

**What the pin leaves open:**

- The interpreter opens `$0` by path after the exec, so whoever can write a directory on the found path can redirect a held handle in that window.
  A native binary is reached only through its pin's own path.
- The interpreter a `#!` line names is never pinned or confined, since the kernel finds it at each exec.
  A relative one resolves against the call's `cwd`, and a script beneath `program_in`'s handle can name one outside it.

On gro, a script at a `node_modules/.bin` name runs under a `node` pinned with it instead ([below](#a-script-in-node_modulesbin)).

### The format

A file is pinned only when its first bytes are a format the kernel runs, else it's `not_executable`, an empty file included.
That's because on Linux `execvp` hands any other file the kernel won't run to `/bin/sh`.

- `#!` is accepted everywhere, and the ELF magic everywhere but macOS.
- On macOS the Mach-O magics are accepted: 32-bit and 64-bit in either byte order, and fat binaries.
- `binfmt_misc` formats are refused with the rest.

A file with execute permission that this user can't read can't be inspected, so it's taken as native and runs at its pin.
A native binary then runs. A script fails at each call when its interpreter can't open it, and that's a result from the interpreter, not a `SpawnError`.

## Running it

- `program.run(args, options?)` runs with stdio inherited.
- `program.out(args, options?)` captures stdout and stderr as UTF-8 text, with `U+FFFD` for bytes that aren't.
- `program.out_bytes(args, options?)` is `out` keeping the exact bytes, for what isn't text, like a git blob.
  Each stream is a plain `Uint8Array` holding its own memory, never a `Buffer`.

A call is argv only, never a shell string.
An argument is a string without a NUL byte or a lone surrogate, else a `TypeError`, and may be empty (`git commit -m ''`).
A lone surrogate would reach a child as U+FFFD, a different string than the caller wrote.

### What a call resolves to

A result is a value, and a non-zero exit is one:

- `{kind: 'exited', code}`
- `{kind: 'signaled', signal, signal_number}`. The signal is named, like `SIGTERM`, and numbered,
  so a shell's exit code for it is `128 + signal_number` with nothing more imported.
- `{kind: 'timed_out' | 'aborted', …}` for a child the call stopped ([below](#groups-and-stops))

### What a call rejects with

A program that can't start throws `SpawnError` of kind `launch_failed`, as does a script whose found path now leads to another file.
When the cause is that no directory can be reached at the call's `cwd`, the cause's `cause` names that directory.

The kinds are `not_found`, `not_executable`, `not_granted`, and `launch_failed`.
Match one with `is_spawn_error(error, kind?)` from `@fuzdev/gro/spawn_error.ts`.

A captured call can also fail on the size of its output:

- A call that can't allocate memory for a stream rejects with `RangeError` once the child has ended. A child still running is killed first.
- So does an `out` whose stdout or stderr is longer than a string holds, about 512 MiB, which takes a `max_bytes` past the default.
  On gro that's its length in bytes, whatever its characters. `out_bytes` returns it.
- Decoding `out`'s text takes memory of its own. When that can't be had, gro ends the process, and Node does or rejects with `RangeError`.

### Options

**`cwd`** is an fs handle, never a string, and defaults to the project root.
It must be a handle this copy of `fs` made, as `program_in`'s `dir` must.

**`max_bytes`**, on `out` and `out_bytes`, caps what's kept of each stream, 64 MiB by default.
Output past it kills the child with `SIGKILL`. The result has `truncated: true`, and its `kind` is still how the child itself ended.
A multi-byte character cut at the end becomes `U+FFFD`.

**`stdin`**, on `out` and `out_bytes`, is one of:

- `'ignore'`, the default, which is `/dev/null`.
- `'inherit'`, the host's stdin. It keeps the child in the terminal's session ([below](#groups-and-stops)),
  so a command that may prompt (ssh, a credential helper, a pinentry through `git commit`) can capture too.
- A `Uint8Array`, sent through a pipe that then closes, at once for empty data.
  - It's bytes only, since a string would collide with the mode names, so text goes through a `TextEncoder`. A view of a detached buffer is a `TypeError`.
  - It's copied when the option is read, and written while the output is read, so input and output past a pipe's buffer can't deadlock.
  - A child that exits or closes its stdin before reading it all ends the write without an error, and the result stands.
  - The cap, `timeout_ms`, and `signal` end the call mid-write as they do any other.

**`timeout_ms`** and **`signal`** stop the child ([below](#groups-and-stops)).

## A live child

`program.start(args, options?)` resolves to a `SpawnChild` once the child is running, and rejects with `launch_failed` as `run` and `out` do.
`stdio` sets its streams: `'inherit'`, `'pipe'`, or `'ignore'`, one for all or three in order. It defaults to `'inherit'`.

- `closed` resolves to the result, and never rejects.
- `pid` is for display, and nothing in the module takes a pid.
- `stdin` is a writer or `null`. `write` resolves `false` when the child closed its stdin or ended, and `close` ends the stream.
- `stdout` and `stderr` are `AsyncIterable<Uint8Array>` or `null`, each chunk a plain `Uint8Array` copy.
  - Each is read once, and a second iteration is a `TypeError`. Leaving a `for await` early discards the rest while the child keeps running.
  - A stream nobody reads buffers to a limit and pauses, so a child blocks once its pipe fills, as with any pipe nobody reads.
  - On gro a chunk that can't be allocated rejects its `next()` with `RangeError` and ends the stream, the rest discarded.
    The Node module's copy throws it uncaught, which ends the process unless a handler catches it.

**`child.kill(signal?)`** sends a signal by name from a short allow-list, `SIGTERM` by default. Any other name or a number is a `TypeError`.

- It sends once per call, so `SIGTERM` then `SIGKILL` works.
- It returns `false` once the child is known to have exited and sends nothing, so it can't reach a reused pid.
- `true` doesn't say the signal arrived: the OS can refuse it, or the child can have just exited.

**Disposing the child** (`await using`) stops it, `SIGTERM` then `SIGKILL` after a grace period, and waits for `closed`.

## A child's net

`child.net` is a [`Net`](host_modules.md#net) of the run's own loopback, to ask a server the run started for something:

```ts
await using server = await spawn.program('node').start(['server.js'], {stdio: ['ignore', 'pipe', 'inherit']});
for await (const chunk of server.stdout!) {
	const port = parseInt(new TextDecoder().decode(chunk), 10); // the server prints it once it listens
	const res = await server.net.fetch(`http://localhost:${port}/health`);
	console.log(res.status);
	break;
}
```

**What it reaches.** `localhost`, `127.0.0.1`, and `[::1]`, on every port, over `http:` alone.

- Any other host is `not_granted`, a redirect to one too, and `https:` is a `TypeError`.
  On gro asking for another host fails the run, as [any refusal](run.md#a-refusal-fails-the-run) does, and a server's redirect to one doesn't.
- `child.net.narrow({hosts: ['localhost:3000']})` is a handle limited to that server.
- It's the way to a server the run started. `localhost` in `--allow-net=` is the machine's loopback,
  so `net.fetch` in the run's box finds no such server there, or finds another on the same port.
- It needs no grant past the one that started the child,
  so code holding a `SpawnChild` can speak HTTP to every server the run started.

**Whatever listens there answers**, not the child alone.
For a run in gro's box that's this run's programs, whichever started them.
Under `gro run -A`, and on Node, it's every server on the machine's loopback.

**It waits for no server.** Have the child print its port once it listens, as above, and watch `child.closed` for one that ends first.
In the sample `await using` stops the server, which would otherwise keep the program running.

- A `net` outlives its child, so it reaches the next server on that port.
- `spawn_restartable` makes a child for each start, so read `.child.net` again after one.

**What holds it to the run** is the box's network namespace, a [boundary](glossary.md#boundary) against what the run's code and its programs reach.
In the box the list of hosts only gives a clear error. On Node and under `-A` it's a [guardrail](glossary.md#guardrail).

- Where the box could make no namespace ([box](box.md#namespaces)) no program can listen, and every fetch rejects with a `TypeError` saying so.
- Where `gro run` is in no box by `GRO_FALLBACK=all`, the loopback is the machine's.
  So a host there is `not_granted` unless `--allow-net=` names it, and the refusal fails the run.

### How long it waits

A server that sends no response headers for 300 seconds fails the fetch, and one that then sends none of the body for 300 seconds fails its read.
For a shorter limit, pass a `signal`.

- The wait for the headers starts again at each interim response, and as the request's end is sent.
  Time your code takes to give a stream's next chunk isn't counted.
- A server that answers before the request's end has the same 300 seconds for the body, read or not.
  Time your code takes to give the next chunk is counted there.

gro and Node differ in these:

- **The error.** On gro its `cause` has the `code` `ETIMEDOUT`, and on Node one of undici's.
- **A slow upload.** On gro either wait also starts again at each part of the request the server takes.
  On Node one big chunk has 300 seconds in all, and an early answer's body has 300 however the request goes.
- **A slow reader.** Once the request is sent, gro doesn't count the time your code takes to read the body.
  Node counts it until it has read ahead all it has room for.

### Headers and bodies

The same on both:

- A `host` header the program gives is never sent.
- `expect`, `keep-alive`, `transfer-encoding`, or `upgrade` fails the fetch, since `net.fetch` manages the connection.
- A `content-length` that isn't the length of the body given fails the fetch too, a stream's found as it's sent.
  On a request with no body one is dropped, unless it's no number, which fails the fetch.
- A body in gzip, deflate, or brotli is decoded, and its response's `Content-Encoding` and `Content-Length` stay as the server sent them.

Different on gro:

- A request has no `User-Agent` unless its `headers` give one, where Node's `fetch` sends `node`.
- A `connection` header is dropped.
- A redirect's own `Referrer-Policy` is applied to the requests after it, where Node's module leaves it unread.
- A body cut short of its coding's end rejects its read with a `TypeError`, where Node gives what came as if it were whole.
- A body in zstd is given as it came, where Node decodes it.
- A body whose response lists more than two codings, `identity` counted, rejects its fetch with a `TypeError`, where Node takes five.

### What keeps a run going

On gro a body nobody is reading keeps no run going, where Node's does while its connection is open. These do:

- a pending read
- a reader whose `closed` has been read, until the body ends or fails or the reader is released

For such a reader gro fetches one chunk ahead, so `closed` settles with no read pending, at the body's end too, where Node's stays pending.
While that chunk waits to be read nothing more is fetched, so `closed` stays pending and the run can end.

A released reader holds no run open, whether its `closed` had been read or a read of it was pending.

## Groups and stops

### A group per child

A child with no inherited stream leads its own process group. A captured child does too, unless its `stdin` is `'inherit'`.
`timeout_ms`, `signal`, `kill`, and the capture cap then reach the whole group:

- A stop or a kill sent while the child runs reaches what it left in the background.
- A stop's `SIGKILL` still reaches the group after the leader exits.

A child with an inherited stream stays in the terminal's session and foreground group, where `/dev/tty` prompts and Ctrl-C still reach it.
It's stopped, and capped, by pid alone, so what it started survives a stop.

On Node the group is a new session (`setsid`), which drops the controlling terminal. On gro it isn't ([case by case](#groups-and-the-terminal)).

### A stop

`timeout_ms` and `signal` stop a call's child on `run`, `out`, `out_bytes`, and `start`: `SIGTERM`, then `SIGKILL` after a grace period.
`timeout_ms` is a positive safe integer of at most `2147483647`, and `signal` is an `AbortSignal`.

The result is `{kind: 'timed_out' | 'aborted', code, signal, signal_number}`.
It holds what the child then ended by, and `null` for the others, so a child that exits 0 on `SIGTERM` isn't mistaken for one that finished.
A call never rejects for a stop.

A `signal` already aborted when the call is made starts nothing and throws `launch_failed`, its reason on its cause's `cause`.
A result would claim a child ran.
One that aborts later stops the child, even before `start` resolves, which it still does.

The first of `timeout_ms` and `signal` to stop the child names the result's kind. A stop after a `kill` names it too, unless the host had seen the child end.
An abort once the host has seen the end changes nothing. One that comes between the end and that, as while the program's own code keeps the thread, still names the kind, beside the code or signal the child ended by.

One signal can serve many calls. It keeps no run going, and neither does the timer of an `AbortSignal.timeout`. A running child does.

### The drain bound

After the direct child exits, a call waits a bounded time for its pipes to close.
Then it kills the group, if the child leads one, and stops reading, so a background process still holding a pipe can't hang the call.

- `out` and `out_bytes` report that with `truncated: true`, whether or not the child led a group, since output may be missing from the end.
- On a `SpawnChild`, a stream nobody reads ends at the bound, its buffered output still readable.
- A reader behind at the bound can read everything buffered.
  The stream stays paused at its limit, keeping an otherwise idle host alive only until the bound, and ends a bounded time after the reader catches up.

A background process that redirected its pipes holds nothing the call waits on. So unless a stop has begun, it outlives the call, and on Node the host.
On gro, in a run that has a process list of its own, it's killed as the run ends by itself, and lives on after a signal that ends the run ([box](box.md#the-runs-process-list)).

### When the host ends

**When the host exits**, a child still running is killed, `SIGKILL` to its group or its pid, by one internal hook installed on the first spawn.
Nothing exposes the running children.

**When a signal would end the host** (`SIGINT`, `SIGTERM`, `SIGHUP`) while a group-leading child runs, the host kills the child's group first and then takes the signal's default action.
If something else listens for that signal, that listener decides instead.
Another copy of this module doesn't count as something else: each copy kills its own groups.

- A `SIGTERM` is also sent on to each child with an inherited stream, whether or not a group-leading child runs, unless something else listens for it.
  So a chain of hosts passes it all the way down.
- On gro a `SIGINT` or `SIGHUP` is sent on too, only when a process sent it, like a supervisor's `kill -INT` of the host alone ([case by case](#signals-that-end-the-run)).
  Node never does, since it can't tell that from the terminal's, which the terminal already delivers to its foreground group, that child included.
- The hooks are in place before a child is launched, so a signal that arrives while it starts reaches it.
  A launch that fails keeps them, and the event loop, for two more turns, so a signal that came during it still ends the host.

## A child's environment

```ts
const cargo = spawn.program('cargo', {
	pass_env: ['CARGO_*', 'RUSTUP_HOME'], // the host's, where it has them
	env: {CARGO_TERM_COLOR: 'always'} // set to this
});
```

A child starts from a cleared environment, on the runtime's grant rules, and gets in order:

1. The base set: `PATH`, `HOME`, `TMPDIR`, and `TERM` when the host has them, `LC_ALL=C`, and the host's own `NO_COLOR` and `FORCE_COLOR`.
2. The names `pass_env` lists.
3. The values `env` gives.

**It's fixed when the handle is made.** These options exist only on `program`, never per call,
because a per-call `LD_PRELOAD` or `GIT_SSH_COMMAND` would turn a `git` handle into arbitrary execution.

- **`PATH`** is the host's as it is, so a relative or empty entry resolves against the child's cwd.
  A child's own lookup, like a `#!/usr/bin/env node` script's, still searches its `node_modules/.bin` entries.
- **`pass_env`** takes names and `PREFIX_*` globs. `*` alone is refused, since `'all'` says that out loud.
  A glob forwards whatever the host has under its prefix, so `CARGO_*` forwards a `CARGO_TARGET_DIR` too, which changes what `cargo` does, as an argument would.
- **`pass_env: 'all'`** is the hatch, as strong as `-A`. The child gets the host's whole environment and no base pinning (`LC_ALL` included).
  It's for forwarding tasks where a person made that choice.
- **`omit_env`**, beside `pass_env: 'all'`, leaves out host variables, like the pruning ones an install drops.
  - Each entry is an exact, case-sensitive name, never a glob (a `*` is a `TypeError`).
  - Giving it with any other `pass_env` is a `TypeError`.
  - It changes only what's forwarded, so `env` can still set one of those names.

In the run's box on gro, a command's or a `gro run`'s, these point into the child's own box's temporary directory,
over whatever `pass_env` and `env` gave them:

- `TMPDIR`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and `XDG_STATE_HOME`, always set
- `TMP` and `TEMP`, only where the child's environment has them

Its box lets it reach no other temporary directory ([box](box.md#the-runs-temp-directory)).

## Handing it down

```ts
const tools = spawn.narrow(['git', 'node']);
tools.program('git', {pass_env: ['SSH_AUTH_SOCK']}); // a named variable is allowed
await build_library({run_built: (name) => spawn.program_in(cache, name, {pass_env: ['CARGO_*']})});

tools.find('cargo'); // throws `not_granted`, never `null`
```

`spawn.narrow(names)` is a root limited to `names`, spelled as they'll be requested.
It only shrinks: narrowing to a name its parent doesn't allow is `not_granted`.

A narrowed root refuses these as `not_granted`, through any chain of narrows:

- a name outside the set, from `program` and `find` alike
- `program_in` and `find_in`, since a set of names can't grant a directory
- `env`, which would turn a named program into arbitrary execution
- `pass_env: 'all'` and `pass_env` globs, which would let its holder take the whole environment

Named `pass_env` stays, forwarding one host value at a time, so a narrowed caller names each variable.

**To give a library a program with an environment**, build the `SpawnProgram` at the root and hand that down.

**To let a library run what it builds**, bind the directory at the root and hand down the factory,
`(name) => spawn.program_in(cache, name, {pass_env})`, so review sees which directory and which environment.
The factory is the root's authority over that directory, whatever a narrowed spawn handed beside it allows.
Holding spawn and a handle runs any program beneath that handle. Holding a handle alone runs nothing.

## Library code over it

**Git** is library code over such a handle, not a host module.
`git.ts` takes the `git` program as its first argument and a `cwd` handle in its options, and the root decides its environment:

- A root that only reads the local repo, like `gro build`, passes `GIT_LOCAL_PASS_ENV` as `pass_env`.
- One that commits or reaches a remote, like `gro publish` and `gro deploy`, passes `'all'`,
  since its signing, credential helpers, and hooks are the user's setup and not a closed set of variables.
  That's as strong as `-A`, and to be reviewed as such.

A read of the local repo captures with `out`, and anything that may prompt uses `run`.
A child with no inherited stdio has no terminal for ssh, a credential helper, or a pinentry.
A caller that needs a prompting command's output passes `stdin: 'inherit'` to `out`.

**`spawn_restartable`** (`@fuzdev/gro/spawn_restartable.ts`) is library code over a `SpawnProgram` too.
It starts a program and restarts it on request.
Every restart reuses the same handle, with `args` and `options` copied when it's created, so the pin and environment fixed at `program()` carry across restarts.
`gro_plugin_server` uses it, pinning `node` once at setup.

The module's TSDoc has each op's contract.

## On gro

On gro, `@fuzdev/gro/spawn.ts` is a builtin module with the Node module's members, each of the same `length`, its handles frozen.
`@fuzdev/gro/spawn_error.ts` is a grant-free one, `SpawnError` and `is_spawn_error` the runtime's own ([error classes](host_modules.md#error-classes-on-gro)).

How it's built is in the module docs of `crates/gro_runtime/src/host/spawn.rs` and its children, `spawn/env.rs`, `spawn/pins.rs`, `spawn/exec_roots.rs`, `spawn/launch.rs`, `spawn/watch.rs`, `spawn/start.rs`, and `spawn/child.rs`.

### What the run may start

`spawn` needs the `spawn` grant ([run](run.md#the-grant-flags)):

- `gro run --allow-run=` gives it to the project's own modules, for the programs it names.
- `gro run --allow-run-in=` gives it to them for the programs found beneath the directories it names.
- Under `gro <command>` the project's own modules also get the programs its closure grants, each with the grants table's environment policy.
- `-A` gives every module every program.
- A package is refused it otherwise, and the policy file can't accept it for one ([designed](host_modules.md#designed)).

The run's root makes only the programs so named, each by the name a program asks for. Any other name is `not_granted`, where Node's root makes any.
Under `-A` it makes any, as Node's does.

**Each program runs in a box of its own** in `gro run`, inside the run's ([box](box.md#gro-run)), and reaches what that box holds.

- Most programs can be made to run code by their arguments or environment, a shell, git, and cargo among them.
  The root's `env` values set any variable for a program, `LD_PRELOAD` and `PATH` among them.
  Hand library code a narrowed root, which refuses `env` values.
- `gro run -A` starts programs in no box. So does a run under `GRO_FALLBACK=all` where the box can't go up.

**A refusal by the run's root** names its program in the listed refusal.
For a plain name or variable, or a namespace's glob (`CARGO_*`), a hint names the flag that grants it ([run](run.md#a-refusal-fails-the-run)).

**A narrowed root** refuses what the Node module's does (a name outside its set, `env`, `pass_env: 'all'`, and a glob), with no hint, since no flag widens it.
It also refuses a variable its program's grant doesn't forward. That one has the `--allow-run-env=` hint, since the flag widens the program's grant.

### Pins

**Each granted name is pinned as the run starts**, once the entry has resolved and before any module evaluates, by the Node module's rules.
A bare name is walked on the `PATH` gro read for children, and a name holding `/` resolves beneath the project's root.

- A call then meets what the start found, a fault included, where Node resolves at the call.
- A granted name that finds nothing is no error until it's asked for, and then `find` returns `null`.
- Under `-A` a name is resolved when it's asked for, as on Node.

The first bytes are read through a descriptor on the file found.
A native binary's pin keeps that descriptor to run by. A script's keeps none, and it runs by the path it was found at.

**A pin holds the file's identity and its change time** (`ctime`), and a launch checks both first.
It checks a native binary through its descriptor, and a script at the path it was found at, which must still lead to the pinned file.

- A file rewritten in place, as `fs`'s `write` rewrites one, keeps its identity but not its change time, which no program can set.
  So it's refused, `launch_failed`, as is one whose mode, owner, or links changed.
- That includes a native binary renamed over or removed, said to be replaced or removed when it lost a link.
  On Node one replaced at its path would run the new file.
- A script whose path now leads to another file is refused too, as on Node.
- A change within the filesystem clock's tick of the file's last change before its pin leaves the change time as pinned, and isn't seen.

### A script in node_modules/.bin

A script at a name spelled as a `node_modules/.bin` program runs under a `node` the run pins beside it, never by its path. Node runs it by its path.
A name is one when its last three segments, once its text is resolved, are `node_modules`, `.bin`, and the program.

`npm run` puts each `node_modules/.bin` up from the project on the `PATH` a child inherits, absolute and ahead of the rest.
So the `/usr/bin/env node` such a script names would find a `node` that a package installed there, or the run wrote there, at each exec.

- **The first line**, read through the descriptor its pin was read from, must be `#!/usr/bin/env node`, or `#!/usr/bin/env -S node` and its flags, each a plain word starting with `-`.
  Otherwise the name is `not_executable`, naming the line.
- **`node`** is found by the walk a bare name takes, skipping every `node_modules/.bin` entry, and pinned as any program is.
  One that is itself a script, like a version manager's shim, is pinned as a script whose own line the kernel reads.
  No `node` to find is `not_executable` too.
- **A launch** checks that the script's real path still leads to the file pinned, then checks `node`'s pin.
  It runs that `node`, as `node`, with the line's flags, the script's real path, and then the call's arguments.
  So the script sees its real path as `process.argv[1]`, where on Node it sees the `.bin` path.

**What the pin holds.** It's a [boundary](glossary.md#boundary) for which `node` runs, a native check before the launch, against code built to defeat it, when that `node` is the runtime itself.
A `node` that finds what it runs on the child's `PATH`, a `node_modules/.bin` entry first, bounds no more than a script run by its path does:

- a script shim, like asdf's or nodenv's `#!/usr/bin/env bash` one, whose `bash` a package can link there
- a native launcher that looks a `node` up on `PATH`, `/usr/bin/env` itself among them

**What it doesn't hold.** The script itself is install-time code, checked and then used as any script is.
`node` opens its real path after the launch check, so whoever can write a directory on that path swaps what `node` reads, with no race to win.
The run's own code is among them, with a write grant there.

A script reached by any other name runs by its path, its interpreter the kernel's to find. A bare name on `PATH`, like `npm`, is one.

### Programs beneath an exec root

`program_in` and `find_in` find a program beneath an exec root, a directory `--allow-run-in=` names. Under `-A` every directory is beneath one.

**An exec root is opened as the run starts**, beside the pins, and held to the directory it named then.

- One replaced since is refused, `not_executable`, its innermost cause saying so.
  It refuses what it holds rather than yield to an exec root holding it, whose grant may be wider.
- It stays the directory it opened wherever it's moved.
  What's found beneath it is found in that directory, never at the path it was granted as now.

**The handle's directory**, by its real path, must lie beneath an exec root of the scope the root names.
Otherwise the call is `not_granted`, with a hint naming the flag and no path.

**The lookup** opens that directory beneath the exec root's own descriptor, no symlink allowed on the way, and then the name beneath it by `openat2` with `RESOLVE_BENEATH`:

- An absolute name, a `..` above the directory, an absolute symlink, and a relative one that climbs out are `not_granted`, as on Node.
  There a symlink swapped in between the walk and the pin escapes.
- A magic link (`/proc/self/exe`, a `/proc/<pid>/fd` entry) is refused by the kernel as a loop, `not_executable`.
  Node's handle refuses one whose link reads as an absolute path `not_granted`, and finds no program at one that reads as no path (a pipe's).

What's found is pinned through the descriptor that found it, as a granted program is, and may be passed what `--allow-run-env=` forwards.

An exec root that is also a directory `--allow-write=` grants runs what the run writes there.
A run granted both can write a program and run it, so it holds what that program can reach.

### The environment

A child's environment is built when its handle is made, from what gro read for children as the run started, never from the process.
It's the base set, then what `pass_env` names, then `env`'s values.

**`PATH`** keeps only its absolute entries in every child: the base set's, one `pass_env: 'all'` passes, and one `env` sets alike. Node passes `PATH` as it is.

**`pass_env`**, for a program a flag grants, may name only:

- what `--allow-run-env=` forwards
- what git, cargo, and rustup may each be passed with no flag ([run](run.md#the-grant-flags))
- an exact name of the base set, which every child is given anyway

For the first two, an exact name passes where a pattern covers it, and a glob only within a glob that's forwarded.
So `CARGO_*` needs the flag, though `CARGO_HOME` doesn't.

Anything else, `pass_env: 'all'` among it, is `not_granted`. Under `-A` any variable passes, `'all'` included.

**`env`**'s values are set at the run's root, as on Node, and a narrowed root refuses them.

**A program the grants table grants** takes the table's policy natively (`gro_runtime::ProgramGrant`). `gro run`'s flags grant none.

- Granted `pass_env: 'all'`, it may be passed either of these:
  - `'all'`, with an `omit_env` leaving out at least the names the table's does
  - a list that passes no name the table omits, whether by the base set, `LC_ALL`, a name, or a glob.
    Its child gets the base set and `LC_ALL=C`, as every list's child does, on Node too.
- Granted a list, it may be passed what the list names, joined by what `--allow-run-env=` forwards to that program.
- Its `env` may set only the table's variables, each to the table's value, or fewer of them.
  A value it leaves unset lets the host's own value of that variable through where `pass_env` passes it, the base set's `FORCE_COLOR` among them.
- A call asking for more is `not_granted`, with no hint, since no flag widens the table's policy. The refusal names a variable but never a value.

This is a native check, bounding what the run's code can hand a child against code built to defeat it. A granted tool's arguments and config are still code.

Whether a tool can read another process's environment depends on the box:

- Under `gro run` in no box (`-A`, or, under `GRO_FALLBACK=all`, where the box can't go up) a tool can read its parent's environment from `/proc`.
- In the run's box the run is not dumpable, so its tools can't.
  Each tool runs in a box of its own, so none reads another's ([box](box.md#a-box-for-each-tool)).

### Descriptors and the run's end

- Every descriptor gro inherited above stderr is marked close-on-exec as a run that grants a program starts, so a child is handed only stdin, stdout, and stderr.
  Its pipes are pipes, so a child reads `/dev/stdin` as a file.
- A child is waited for by its pidfd, which never names another process, and its leader is held unreaped until the call is done with it.
  So a group is killed by an id still its own: at the drain bound, past `max_bytes`, after a timeout's grace, and when the run ends.
- The run ends every child it launched and hasn't reaped, and the group of each child that leads one.
  It does so when it calls `exit`, before the process ends, and when its event loop returns, whether it drained or an error ended it.

## Invariants

- Handles come only from `spawn` and other handles, through a module-private key.
  They hold their pin, the path they run at, `argv[0]`, and environment in private fields,
  so a method called on any other object throws `TypeError`, and changing `path` changes nothing that runs.
- Handles, their prototypes and the methods on them, `spawn`, results, and `SpawnError` with its prototype are frozen.
- Handles, `spawn`, and a `spawn_restartable` are null-prototype, and a result is a null-prototype record,
  so a polluted `Object.prototype.then` isn't consulted when one is awaited.
- A `SpawnChild`, its stdin, its output iterables, and their iterators are frozen, with the methods on their prototypes.
  They hold their stream and child in private fields, so a reader can't reach the stream underneath.
  Their prototypes are frozen and null-prototype, so none of them is thenable, even with a polluted `Object.prototype.then`.
- Iterator results are null-prototype records, and chunks plain `Uint8Array`s, never a `Buffer`.
  A chunk never passes through promise resolution bare, so a polluted `then` can't replace one on its way to the reader.
- `kill` refuses anything but a name on its list, and a pid goes nowhere, so a `SpawnChild` can't signal another process.
- A child's environment is a null-prototype object, since Node enumerates it with `for in`
  and `Object.prototype.X` would otherwise reach the child.
  The options to Node are null-prototype too, on top of Node's own null-prototype copy of them.
- `process.env` is read through own properties only, so a polluted or inherited name is no variable.
- Each option's value is read once and checked, before the name resolves, and then only the checked copy is used.
  Only own properties count as options, so a polluted `Object.prototype.pass_env` sets nothing on a plain `{}`.
- Every array argument (`args`, `narrow`'s names, `pass_env`, `omit_env`) is read by index with its length read once.
- `stdin` data is copied when the option is read, into a plain `Uint8Array` only the call holds, so no later write to the caller's array reaches the child.
  Data that can't be allocated is a `RangeError`, and nothing is launched.
- `out_bytes`'s `stdout` and `stderr` are plain `Uint8Array`s of their own, copied out of the chunks into memory of their exact length,
  so no `Buffer` or view of memory Node reuses reaches a caller. They reach it inside a null-prototype record.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

What a pin and a path hold:

- A native binary's pin is a path, resolved and then exec'd by path when called, so a file replaced at the pinned path in between runs instead.
  A script's is its identity, so a replacement is refused, but a script rewritten in place keeps its inode and runs as rewritten.
- A `cwd` handle follows its path, as an fs handle does, but a call runs where `fs` would refuse.
  After `open_dir(mv)`, a rename, and a symlink at `mv`, `mv.exists('.')` is `outside_root`, and a call with that `cwd` runs in what the symlink leads to.
- A name's `/` confinement checks the name's spelling, so a symlink under the project reaches outside it.
- `program_in` and a call's `cwd` tell a real handle by a registry in `internal/fs_handles.ts`, which the package doesn't export.
  But code importing that file by its path can register any object with any resolver, run what it names, and start a child in any directory.
  The runtime's builtin module tells a handle by the brand the host gave it.
- `program_in` resolves beneath its handle by fs's walk, a check then a use.
  So a symlink swapped in before the pin escapes the handle, as for any fs op, and a native binary it pins runs by path, as above.
- The refusal of a file with no `#!` reads only its first bytes. So these still reach the Linux `/bin/sh` fallback of the `execvp` Node starts children with:
  a file with a native magic the kernel won't load, and a `#!` line that names no interpreter or is too long for the kernel's buffer.
  A Java class file passes on macOS, sharing the fat binary's magic.

What a child can do, and what it's given:

- No policy check limits which programs a handle reaches or what they do, and no kernel confinement like Landlock applies to a child.
  A running program reaches whatever its user can.
- Node copies a set `NODE_V8_COVERAGE` into every child's environment.
- Piped `stdin` data reaches the child on a socket, as Node's stdio pipes are socketpairs.
  So a child reopening it by path, like `cat /dev/stdin`, fails with `ENXIO`, where gro's, a real pipe, doesn't ([spawn on gro](#on-gro)).
- Grouping needs Node's `detached`, a `setsid`, so a group-leading child has no controlling terminal.
  A program prompting on `/dev/tty` under `out` or `out_bytes` without `stdin: 'inherit'` can't, and fails rather than prompting.

Signals, and the host's end:

- A child killed by a real-time signal is reported as `{kind: 'exited', code: 0}`, since Node passes an empty signal name for one.
- An inheriting child relies on the terminal for a `SIGINT` or `SIGHUP` that ends the host, since Node can't tell the terminal's from one a process sent.
  So a `kill -INT` or `kill -HUP` sent only to the host leaves it running, where gro passes on one a process sent.
- The exit hook only sees exits Node runs, so a `SIGKILL` of the host leaves every child behind.
- `SIGQUIT` isn't hooked, so a `SIGQUIT` of the host leaves a group running, as `SIGKILL` does.
  A listener would move the signal to the event loop, and a host stuck in synchronous code could no longer be dumped by it, the signal's use.
- The signal hook defers to any other listener on the signal.
  A library can likewise stand down when it sees another listener, as `signal-exit` checks, and then each defers to the other and the signal ends nothing.
- A `once` listener prepended after a group started has removed itself before the hook counts it, so the hook decides.
- Node can't read a signal's disposition. So while a group-leading child runs, a `SIGHUP` a `nohup` host would ignore
  reaches the signal hook, kills the group, and ends the host.
- A process group is signaled after its leader is reaped, by the drain bound, a stop's grace kill, and the exit and signal hooks.
  So in the moment after the last member exits, the id could be reused by a process the kernel gave it after wrapping every pid.
- The signal hook runs on the event loop, so a host stuck in synchronous code delays the kill of a group until it yields.

Polluted intrinsics:

- The module copies at load the Node functions it calls, like
  `Array.isArray`, `Number.isSafeInteger`, the `process` functions, the timers, `Buffer.prototype.copy`, and `Object`'s `assign`, `create`, `freeze`, `keys`, and `hasOwn`,
  and its own objects are null-prototype.
  But code that patches `Array.prototype`, `Set.prototype`, `String.prototype`,
  `Promise`, `Uint8Array`, `TextDecoder`, `Error`, `EventEmitter.prototype.on`, or the stream classes after the module loads runs inside its ops.
  A patched `on` or stream method holds the raw `ChildProcess` or stream.
- A polluted `Object.prototype` stream option, such as `highWaterMark` or `signal`, with a value Node refuses makes Node's spawn throw after the fork, as it wraps the child's streams.
  The call rejects `launch_failed` with the child untracked and running.
  With `stdin` data, a child reading its stdin never gets EOF and keeps the host alive.

## Case by case

What the runtime does, call by call.

### How a child is launched

A child is started by `posix_spawn`, with no code run between its fork and its exec.

- **What's run.** A native binary runs by its pin's descriptor, and a script by its path.
  So a native child's process name, which `ps` and `pkill` read, is that descriptor's number, where Node's is the binary's name.
- **The working directory** is a descriptor too: the `cwd` handle's directory opened beneath its root, or the project's, opened as the run started.
- **The environment** is exactly the program's. `NODE_V8_COVERAGE` is never added to it.
- **The limit on open descriptors.** A run in its box, or one in no box that may start a program, raises its soft limit to the hard one, as Node does as it starts.
  A child inherits the raised limit. A raise the kernel refuses leaves the limit as it was, as on Node.
- **Ignored signals.** A child inherits the signals gro was started ignoring, as `nohup` leaves `SIGHUP`, except `SIGPIPE`, which the launch resets to its default.
  In a box, signals 32 and 33 start ignored too, the two the C library keeps below `SIGRTMIN`.
  The box refuses `clone3`, and the C library's `clone` fallback ignores them in the child.
- **The signal mask** is the launching thread's, the one gro was started with.
- **A non-blocking stream.** A stdin, stdout, or stderr the child inherits is made blocking first, if something had made it non-blocking, as on Node.
  Most programs fail on a non-blocking one, as `cat` does on a pipe with nothing in it yet.
  - The setting belongs to the open file, not to the child. So every process that holds that file, the one that made it non-blocking included, finds it blocking too, until the run ends or something sets it again.
  - Each of the three that was non-blocking before the run's first child to inherit a stream is made so again as the run ends, by itself, by `exit`, or by a `SIGINT`, `SIGTERM`, or `SIGHUP`.
    A program that handles the signal and goes on finds it non-blocking again. Any other signal, or a crash, leaves it blocking.

Node's child starts with every signal at its default and none blocked ([designed](#designed) has gro's launch resetting both).

### Groups and the terminal

A captured child whose stdin isn't `'inherit'` leads a process group of its own, as on Node.
But it stays in the terminal's session, where Node's starts a new one.
Such a child that reads `/dev/tty` stops on `SIGTTIN` instead of failing the read, and an `out` with no `timeout_ms` waits for it.

### Signals that end the run

A `SIGINT`, `SIGTERM`, or `SIGHUP` that ends the run first kills the groups its children lead. For its children in its own group:

- **A `SIGTERM`** is passed on, as on Node.
- **A `SIGINT` or `SIGHUP` a process sent**, by `kill`, `sigqueue`, or `tgkill`, is passed on, where Node passes neither on.
- **A `SIGINT` or `SIGHUP` from the kernel**, a terminal's Ctrl-C or hangup, isn't. It reaches those children from the terminal already,
  so passing it on would send it twice, which some programs take as a force quit.

A process that signals the run's whole group, as a shell's `kill -INT %1` does, reaches those children itself.
The run can't tell that from a signal of the run alone and passes it on too, so they may get it twice.

The run sends a signal to no other process its programs left, like a daemon in a group of its own. It lives on after the run,
except that a run that ends by itself and has a process list of its own ends it too ([box](box.md#the-runs-process-list)).

**A second signal:**

- A `SIGTERM` that arrives while a `SIGINT` or `SIGHUP` ends the run is passed on too, unless the run started with `SIGTERM` ignored or it comes once those children are reached.
- A `SIGINT` or `SIGHUP` that arrives then isn't, since what sent it can't be read without taking it.
- Any second signal that arrives while the handler runs waits for it, or runs it again on another thread, rather than end the run mid-way.

**A launch under way.** The handler waits, for up to a second, for a launch between its child's start and the slot that names the child.
So a signal during a burst of launches misses none that arms in time.

**Once the handler begins**, no further launch starts a child, and nothing a child does settles a promise.
Each stays pending until the run dies, as does that of a launch that would have started one.
The program's other code, like a timer's, runs on until then, and a `kill()` it makes can return `false`.

**In a container**, a run that's the first process isn't ended by a signal's default action.
It exits with `128 + signal_number` instead, whether or not it started a child ([run](run.md#exit-codes-and-signals)).

**The caps.** At most `gro_sys`'s caps of children are held at once: 1024 group leaders, and 1024 others.
Past them a launch is `launch_failed`, where Node has no cap.

### A child a real-time signal killed

Such a child is `signaled`, with its own number, named by the signal's place after `SIGRTMIN` (`SIGRTMIN+1`).
The two the C library keeps below it are `SIG32` and `SIG33`.
Node reports it as `exited` with code 0, or a stopped one as `timed_out` or `aborted` with code 0 and no signal.

### A started child

`start` resolves, in a later turn, to a `SpawnChild` once the child is running.
Each stream is as `stdio` says, and a child inheriting none leads a group of its own, as on Node.

- **`closed`** never rejects. It keeps the event loop running until the child has ended and its pipes closed, or the drain bound passed, as Node's child does.
- **A piped output** is read from the start, and buffers up to 1 MiB ahead of its reader before its pipe is left unread.
  Each chunk is a `Uint8Array` of its own buffer. A second iteration is a `TypeError`.
  Leaving a `for await` early, or the iterator's `throw`, drops the rest, and the pipe is read on.
- **A pending `next()`, `stdin.write`, or `stdin.close`** keeps the event loop running until it settles, as Node's ref'd streams do.
- **`kill`** sends its signal by name once to the child or its group, and returns `false` once it has exited.
- **A disposal** stops it, `SIGTERM` then `SIGKILL` after the grace, and settles once `closed` has.
- **An abort's or a disposal's `SIGTERM`** is sent once the program's running code yields to the event loop, where Node sends it at once. `kill` sends at once on both.

The kill when the run ends, the signal handler's guards, the drain bound, `timeout_ms`, and `signal` cover a started child as they do `run`'s.

### Arguments and handles

A name, an argument, and an option are read as the values they are, converting nothing.
An option given through a getter or a proxy is a `TypeError`, and an array element given through one reads as none, where the Node module runs it.
A `signal` that only inherits from an `AbortSignal` is a `TypeError` too, where the Node module takes it and can miss its abort.

A handle's prototype is the host's record of its methods, enumerable, with no `constructor`, where Node's is a class's.

## Designed

- Fail a captured child with `stdin: 'ignore'` on `/dev/tty`. The built child stays in the terminal's session and stops on `SIGTTIN`,
  so it needs a new session or a refused read.
- Reset a child's signal dispositions and mask at launch, as Node does.
- Record a program's pin, a real path that differs per machine, in a local file that isn't committed, the policy file naming only the program.
