# spawn

> the [host module](host_modules.md) that runs programs, `@fuzdev/gro/spawn.ts`: program handles and what pins them, a child's environment and streams,
> what the runtime adds, and what the Node implementation can't hold

> **status**: built on both runtimes, but for a call's `signal` option on gro. [On gro](#on-gro), [case by case](#case-by-case), and [designed](#designed) are the runtime's,
> [the Node implementation's gaps](#the-node-implementations-gaps) Node's, and the rest describes the Node implementation, which gro matches except where those sections say otherwise.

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

- `spawn.program(name, options?)` makes a `SpawnProgram`, the capability to run one executable,
  resolved once when it's made and pinned for the handle's life.
  `spawn.find(name, options?)` is the same, returning `null` instead of throwing `not_found`,
  and any other failure, like `not_executable`, still throws.
- A program handle bounds which binary runs, not what it does: for most tools the arguments are code
  (`git -c core.sshCommand=…`, `node -e`, `ssh -o ProxyCommand=`, `find -exec`), and a tool reads its own config from the project and `HOME`,
  so on gro a spawn grant is bounded by the box around the child, built for a command of Gro's and `gro run`, whose programs run each in a box of its own inside the run's,
  and the policy diff is designed to show it that way ([box](box.md#the-box-for-runs-and-children)).
- A bare name walks the host's `PATH` synchronously, absolute entries only, to the first regular executable.
  The child's own `PATH` lookups use the host `PATH` as it is, so a relative or empty entry in it resolves against the child's cwd,
  and its `node_modules/.bin` entries stay, so a child's own lookup, like a `#!/usr/bin/env node` script's, still searches them.
  The walk skips every `node_modules/.bin` entry, one whose last two segments are `node_modules` and `.bin`
  once empty and `.` segments are dropped and `..` resolves lexically, with no symlink resolved,
  so the entries `npm run` and `deno task` put ahead of the rest are never searched,
  and a dependency's `.bin/git` in one can't shadow `spawn.program('git')`.
  An entry reaching a `.bin` directory through a symlink, or a directory a tool fills with bins under another name, is walked.
  A project's tools are reached only by a name containing `/`. Gro's own tasks find a tool the project declares,
  like `eslint` and `svelte-kit`, only there, a builtin through its `host.programs`, whose `local` program grants
  look with `find_local_cli` (`cli.ts`) at the project's `node_modules/.bin/<name>`, and a root with `to_cli_finder`;
  one the project needn't declare, like `vite` and Gro itself, with `find_cli`, which tries that path first
  and then the bare name on `PATH`,
  so a tool installed only in an ancestor's `node_modules`, as a workspace hoists one, isn't found;
  `git`, `node`, and the package manager go straight to `spawn`.
- A name containing `/` resolves against the project root. It's a lexical check:
  a name that's absolute or climbs above the project through `..` is `not_granted`,
  while a symlink beneath the project is pinned wherever it leads, as a `PATH` entry would be.
- `spawn.program_in(dir, name, options?)` makes a handle for a program beneath an fs handle's directory,
  for what a run builds outside the project, like a cargo binary under a cache directory.
  `name` is relative and resolves as `dir` resolves any path, so an absolute name, a climb above `dir`,
  an absolute symlink, or a relative one that climbs out is `not_granted`, the `FsError` (`outside_root`) as its cause's `cause`,
  while a relative link that stays inside, like a `.bin` link, is followed.
  The absolute name and the climb are refused before anything on disk is read.
  `spawn.find_in(dir, name, options?)` returns `null` where `program_in` throws `not_found`
  (missing, a path through a file, a directory, a trailing `/`), and a failure to resolve the name another way,
  like a directory on the way this user can't search, is `not_executable` with the `FsError` as its cause's `cause`, never a miss.
  `dir` must be a handle from this copy of `fs`, read-only or not; a forged object or another copy's handle is a `TypeError`.
  A narrowed root refuses both, `not_granted`, since a set of names can't grant a directory.
  The pin, the script rules, and the environment are `program`'s, and `argv[0]`, and a script's `$0`, is the absolute path it was found at,
  the handle's real path joined with the name, symlinks kept.
- The pin is the executable's real path. A later `PATH` change changes nothing.
  A native binary runs at the real path, so a swapped symlink changes nothing either. A bare name is its own `argv[0]`,
  since a multicall binary like `~/.cargo/bin/cargo -> rustup` picks its behavior from `argv[0]`,
  and a name containing `/` passes its lexical project-absolute path,
  so a tool finding itself through `argv[0]`, like a virtualenv's `python`, still does under another `cwd`.
- A `#!` script runs at the path it was found at, the `PATH` entry's or the lexical project-absolute one, symlinks included.
  The kernel hands the interpreter the path it exec'd as `$0`, dropping `argv[0]`,
  so a script sees the name it was called through, as it would from a shell.
  Debian's `psql`, a link to the `pg_wrapper` script that dispatches on `$0`, runs as `psql`,
  and a `node_modules/.bin` link to a Node script sees the `.bin` path as `process.argv[1]`.
  A script is pinned by identity, the device and inode of the descriptor its first bytes were read from.
  Each launch stats the found path again just before the exec, and one that leads to another file,
  a link retargeted or a file renamed over the pin, throws `launch_failed`, as does one that no longer resolves.
  The same file reached by a new real path, a directory above it moved and linked back, still runs,
  and a script rewritten in place, or deleted and recreated on a reused inode, still matches.
  The interpreter opens `$0` by path after the exec, so a link retargeted before it does runs what it then leads to,
  and in that window whoever can write a directory on the found path can redirect a held handle,
  where a native binary is reached only through its pin's own path. A native binary runs at its pin, unchecked.
  The interpreter a `#!` line names is never pinned or confined: the kernel finds it at each exec,
  so a relative one resolves against the call's `cwd`, and a script beneath `program_in`'s handle can name one outside it;
  on gro, a script at a `node_modules/.bin` name runs under a `node` pinned with it instead ([spawn on gro](#on-gro)).
  `name` and `path` are for display; the pin itself is private, and `path` is the real path for a script too.
- A file is pinned only when its first bytes are a format the kernel runs, else it's `not_executable`,
  an empty file included, since on Linux `execvp` hands any other file the kernel won't run to `/bin/sh`.
  `#!` is accepted everywhere, the ELF magic everywhere but macOS,
  and on macOS the Mach-O magics, 32-bit and 64-bit in either byte order and fat binaries.
  A file with execute permission this user can't read passes, as it can't be inspected.
  Its format can't be told without reading it, so it's taken as native and runs at its pin:
  a native binary runs, and an unreadable script fails at each call when its interpreter can't open it,
  a result from the interpreter, not a `SpawnError`.
  `binfmt_misc` formats are refused along with the rest.
- `program.run(args, options?)` runs with stdio inherited.
  `program.out(args, options?)` captures stdout and stderr as UTF-8 text,
  with `U+FFFD` for bytes that aren't, up to `max_bytes` per stream, 64 MiB by default.
  Output past the cap kills the child with `SIGKILL` and the result has `truncated: true`,
  its `kind` still how the child itself ended,
  and a multi-byte character cut at the end becomes `U+FFFD`.
- `program.out_bytes(args, options?)` is `out` keeping the output as bytes, for what isn't text,
  like a git blob: the same options, cap, stops, and `truncated`, with `stdout` and `stderr` the exact
  bytes the child wrote, each a plain `Uint8Array` holding its own memory, never a `Buffer`, nothing decoded.
- `stdin`, on `out` and `out_bytes`, is `'ignore'` by default, `/dev/null`, or `'inherit'`,
  which shares the host's stdin and keeps the child in the terminal's session, by the grouping rule below,
  so a command that may prompt (ssh, a credential helper, a pinentry through `git commit`) can capture too.
  A `Uint8Array` is sent to the child through a pipe that then closes, at once for empty data.
  It's bytes only, since a string would collide with the mode names, so text goes through a `TextEncoder`.
  It's copied when the option is read, and written while the output is read, so input and output past a pipe's buffer can't deadlock.
  A view of a detached buffer is a `TypeError`.
  A child that exits or closes its stdin before reading it all ends the write without an error, and the result stands.
  The cap, `timeout_ms`, and `signal` end the call mid-write as they do any other.
- A result is `{kind: 'exited', code}` or `{kind: 'signaled', signal, signal_number}`, so a non-zero exit is a value.
  A signal is named, like `SIGTERM`, and numbered, so a shell's exit code for it is `128 + signal_number` with nothing more imported,
  and a stopped call's result, below, carries both too.
  A program that can't start throws `SpawnError` of kind `launch_failed`, as does a script whose found path now leads to another file.
  When a launch fails because no directory can be reached at the call's `cwd`, its cause's `cause` names that directory.
  A captured call that can't allocate memory for a stream rejects with `RangeError` once the child has ended, a child still running killed first.
  So does an `out` whose stdout or stderr is longer than a string holds, about 512 MiB, which takes a `max_bytes` past the default;
  on gro that's its length in bytes, whatever its characters. `out_bytes` returns it.
  `not_found`, `not_executable`, `not_granted`, and `launch_failed` are the kinds,
  matched with `is_spawn_error(error, kind?)` from `@fuzdev/gro/spawn_error.ts`.
- `program.start(args, options?)` resolves to a `SpawnChild` once the child is running,
  its stdio set per stream with `stdio`, one of `'inherit'`, `'pipe'`, `'ignore'` for all or three in order,
  defaulting to `'inherit'`. A launch failure rejects with `launch_failed`, as for `run` and `out`.
  Its `pid` is for display, and nothing in the module takes a pid.
  `closed` resolves to the result, and never rejects.
  `stdin` is a writer or `null`: `write` resolves `false` when the child closed its stdin or ended,
  and `close` ends the stream.
  `stdout` and `stderr` are `AsyncIterable<Uint8Array>` or `null`, read once:
  a second iteration is a `TypeError`, and leaving a `for await` early discards the rest while the child keeps running.
  Each chunk is a plain `Uint8Array` copy.
  A chunk that can't be allocated rejects its `next()` with `RangeError` and ends the stream, the rest discarded as when a reader leaves early,
  where the Node module's copy throws it uncaught, which ends the process unless a handler catches it.
  A stream nobody reads buffers to a limit and pauses,
  so a child blocks once its pipe fills, as with any pipe nobody reads.
- `child.kill(signal?)` sends a signal by name from a short allow-list, `SIGTERM` by default,
  and any other name or a number is a `TypeError`.
  It sends once per call, so `SIGTERM` then `SIGKILL` works,
  and returns `false` once the child has ended, sending nothing, so it can't reach a reused pid.
  Disposing the child (`await using`) stops it, `SIGTERM` then `SIGKILL` after a grace period, and waits for `closed`.
- `timeout_ms`, a positive safe integer of at most `2147483647`, and `signal`, an `AbortSignal`,
  stop a call's child on `run`, `out`, `out_bytes`, and `start`: `SIGTERM`, then `SIGKILL` after a grace period.
  The result is `{kind: 'timed_out' | 'aborted', code, signal, signal_number}`, with the `code`, or the `signal` and its `signal_number`, the child then ended by,
  the others `null`, so a child that exits 0 on `SIGTERM` isn't mistaken for one that finished,
  and a call never rejects for it. A `signal` already aborted when the call is made starts nothing
  and throws `launch_failed`, its reason on its cause's `cause`, since a result would claim a child ran.
- A child with no inherited stream leads its own process group, and `timeout_ms`, `signal`, `kill`, and the capture cap reach the group,
  so a stop or a kill sent while it runs reaches what it left in the background, and a stop's `SIGKILL`
  still reaches the group after the leader exits. A captured child leads one unless its `stdin` is `'inherit'`.
  Grouping is a new session (`setsid`), which drops the controlling terminal,
  so a child with an inherited stream stays in the terminal's session and foreground group,
  where `/dev/tty` prompts and Ctrl-C still reach it, and is stopped, and capped, by pid alone,
  so what it started survives a stop.
- After the direct child exits, a call waits a bounded time for its pipes to close, then kills the group, if it leads one,
  and stops reading, so a background process still holding a pipe can't hang the call.
  `out` and `out_bytes` report that with `truncated: true`, since output may be missing from the end,
  whether or not the child led a group.
  A background process that redirected its pipes holds nothing the call waits on,
  so unless a stop has begun, it outlives the call.
  On a `SpawnChild`, a stream nobody reads ends at the bound, its buffered output still readable.
  A reader behind at the bound keeps everything buffered and can read the rest:
  the stream stays paused at its limit, the wait keeping an otherwise idle host alive only until the bound, and ends a bounded time after the reader catches up.
- A child still running when the host exits is killed, `SIGKILL` to its group or its pid,
  by one internal hook installed on the first spawn.
  While a group-leading child runs, a signal that would end the host (`SIGINT`, `SIGTERM`, `SIGHUP`) kills its group first
  and then takes its default action, unless something else listens for that signal, which then decides.
  Another copy of this module doesn't count as something else: each copy kills its own groups, and the signal then takes its default action.
  A `SIGTERM` of the host is also sent on to each child with an inherited stream, under the same rule, so a chain of hosts passes it all the way down.
  A `SIGINT` or `SIGHUP` is sent on too on gro, only when a process sent it, like a supervisor's `kill -INT` of the host alone ([case by case](#case-by-case)),
  and never on Node, which can't tell one a process sent from the terminal's, which the terminal delivers to its foreground group, that child among it.
  The hooks are in place before a child is launched, so a signal that arrives while it starts reaches it,
  and a launch that fails keeps them, and the event loop, for two more turns, so a signal that came during it still ends the host.
  Nothing exposes the running children.
- `.bat` and `.cmd` are refused, by the name and by the pin's real path. A call is argv only, never a shell string.
- A name or argument must be a string without a NUL byte or a lone surrogate, else a `TypeError`,
  and a name can't be empty, while an argument can (`git commit -m ''`).
  A lone surrogate would reach a child as U+FFFD, a different string than the caller wrote.
- `cwd` is an fs handle, never a string, and defaults to the project root.
  It must be a handle this copy of `fs` made, as `program_in`'s `dir` must, so a forged object or another copy's handle is a `TypeError`.
- A child starts from a cleared environment, on the runtime's grant rules:
  `PATH`, `HOME`, `TMPDIR`, and `TERM` when the host has them, `LC_ALL=C`, and the host's own
  `NO_COLOR` and `FORCE_COLOR`, then the names `pass_env` lists, then the values `env` gives.
  Under a command of Gro's on gro, each child then has its `TMPDIR`, its `TMP` and `TEMP` where its environment has them,
  and `XDG_DATA_HOME`, `XDG_CACHE_HOME`, and `XDG_STATE_HOME` pointed into its own box's temporary directory, over whatever `pass_env` and `env` gave them,
  since its box lets it reach no other ([box](box.md#what-a-commands-box-admits)).
  `pass_env` takes names and `PREFIX_*` globs; `*` alone is refused, since `'all'` says that out loud.
  A glob forwards whatever the host has under its prefix, so `CARGO_*` forwards a `CARGO_TARGET_DIR` too,
  which changes what `cargo` does, as an argument would.
  Environment options exist only on `program`, never per call,
  because a per-call `LD_PRELOAD` or `GIT_SSH_COMMAND` would turn a `git` handle into arbitrary execution.
  The set is fixed when the handle is made.
- `pass_env: 'all'` is the hatch, as strong as `-A`: the child gets the host's whole environment
  and no base pinning (`LC_ALL` included), for forwarding tasks where a person made that choice.
- `omit_env` beside `pass_env: 'all'` leaves out host variables, like the pruning ones an install drops.
  Each entry is an exact, case-sensitive name, never a glob (a `*` is a `TypeError`),
  and giving it with any other `pass_env` is a `TypeError`.
  It changes only what's forwarded, so `env` can still set one of those names.
- `spawn.narrow(names)` is a root limited to `names`, spelled as they'll be requested,
  and it only shrinks: narrowing to a name its parent doesn't allow is `not_granted`.
  A name outside the set is `not_granted` from `program` and `find` alike.
  A narrowed root also refuses `env`, `pass_env: 'all'`, and `pass_env` globs as `not_granted`, through any chain of narrows.
  `env` would turn a named program into arbitrary execution,
  and `'all'` or a set of globs would let the holder of a narrowed handle take the whole environment.
  Named `pass_env` stays, forwarding one host value at a time, so a narrowed caller names each variable.
  To give a library a program with an environment, build the `SpawnProgram` at the root and hand that down.
- To let a library run what it builds, bind the directory at the root and hand down the factory,
  `(name) => spawn.program_in(cache, name, {pass_env})`, so review sees which directory and which environment.
  The factory is the root's authority over that directory, whatever a narrowed spawn handed beside it allows, so it's handed down as a `SpawnProgram` is.
  Holding spawn and a handle runs any program beneath that handle; holding a handle alone runs nothing.

Git is library code over such a handle, not a host module: `git.ts` takes the `git` program
as its first argument and a `cwd` handle in its options, and the root decides its environment.
A root that only reads the local repo, like `gro build`, passes `GIT_LOCAL_PASS_ENV` as `pass_env`.
One that commits or reaches a remote, like `gro publish` and `gro deploy`, passes `'all'`,
since its signing, credential helpers, and hooks are the user's setup and not a closed set of variables,
as strong as `-A` and to be reviewed as such.
A read of the local repo captures with `out`, and anything that may prompt uses `run`,
since a child with no inherited stdio has no terminal for ssh, a credential helper, or a pinentry.
A caller that needs a prompting command's output passes `stdin: 'inherit'` to `out`.

`spawn_restartable` (`@fuzdev/gro/spawn_restartable.ts`) is library code over a `SpawnProgram` too:
it starts a program and restarts it on request, every restart reusing the same handle,
with `args` and `options` copied when it's created,
so the pin and environment fixed at `program()` carry across restarts.
`gro_plugin_server` uses it, pinning `node` once at setup.

The module's TSDoc has each op's contract.

## On gro

On gro, `@fuzdev/gro/spawn.ts` is a builtin module with the Node module's members, each of the same `length`, its handles frozen,
and `@fuzdev/gro/spawn_error.ts` is a grant-free one, `SpawnError` and `is_spawn_error` the runtime's own ([error classes](host_modules.md#error-classes-on-gro)).
`spawn` needs the `spawn` grant, which `gro run --allow-run=` gives the project's own modules for the programs it names, `--allow-run-in=` for the programs found beneath the directories it names,
and `-A` gives every module for every program ([run](run.md#the-grant-flags)); a package is refused it otherwise, and the policy file can't accept it for one ([designed](#designed)).
Under `gro <command>` the project's own modules also get the programs its closure grants, each with the grants table's environment policy.
Every member is built, the root and its narrowed roots, `program`, `find`, `program_in`, `find_in`, and `narrow`, program handles with their `name` and `path`,
a program's `run`, `out`, `out_bytes`, and `start`, and a started child's `SpawnChild`, its `stdin`, and its output streams.
A call's `signal` option, given, rejects with a plain `Error` ([designed](#designed)).
How it's built is in the module docs of `crates/gro_runtime/src/host/spawn.rs` and its children, `spawn/env.rs`, `spawn/pins.rs`, `spawn/exec_roots.rs`, `spawn/launch.rs`, `spawn/watch.rs`, `spawn/start.rs`, and `spawn/child.rs`.

- In `gro run` each program runs in a kernel box of its own inside the run's ([box](box.md#gro-run)), and reaches what that box holds:
  most programs can be made to run code by their arguments or environment, a shell, git, and cargo among them,
  and the root's `env` values set any variable for a program, `LD_PRELOAD` and `PATH` among them.
  Hand library code a narrowed root, which refuses `env` values. `gro run -A`, and under `GRO_FALLBACK=all` a run where the box can't go up, start programs in no box.
- The run's root makes only the programs `--allow-run=` names, and in a run of `gro <command>` those its closure grants, each by the name a program asks for, and any other name is `not_granted`, where Node's root makes any;
  under `-A` it makes any, as Node's does.
- Each granted name is pinned as the run starts, once the entry has resolved and before any module evaluates, by the Node module's rules,
  a bare name walked on the `PATH` gro read for children, a name holding `/` beneath the project's root,
  its first bytes read through a descriptor on the file it found, which a native binary's pin keeps to run by,
  while a script's keeps none and is run by the path it was found at:
  a call meets what the start found, a fault included, where Node resolves at the call.
- A script at a name spelled as a `node_modules/.bin` program, its last three segments `node_modules`, `.bin`, and the program once its text is resolved,
  runs under a `node` the run pins beside it, never by its path, where Node runs it by its path:
  `npm run` puts each `node_modules/.bin` up from the project on the `PATH` a child inherits, absolute and ahead of the rest,
  so the `/usr/bin/env node` such a script names would find a `node` that a package installed there, or the run wrote there, at each exec.
  Its first line, read through the descriptor its pin was read from, must be `#!/usr/bin/env node` or `#!/usr/bin/env -S node` and its flags,
  each a plain word starting with `-`, else the name is `not_executable`, naming the line;
  `node` is found by the walk a bare name takes, skipping every `node_modules/.bin` entry, and pinned as any program is,
  one that is itself a script, like a version manager's shim, pinned as a script whose own line the kernel reads,
  and no `node` to find is `not_executable` too.
  A launch checks that the script's real path still leads to the file pinned, then checks `node`'s pin, and runs that `node`, as `node`,
  with the line's flags, the script's real path, and then the call's arguments, so the script sees its real path as `process.argv[1]`, where on Node it sees the `.bin` path.
  The pin is a boundary for which `node` runs, a native check before the launch, against code built to defeat it, when that `node` is the runtime itself.
  One that finds what it runs on the child's `PATH`, a `node_modules/.bin` entry first, bounds no more than a script run by its path does:
  a script shim, like asdf's or nodenv's `#!/usr/bin/env bash` one, whose `bash` a package can link there,
  and a native launcher that looks a `node` up on `PATH`, `/usr/bin/env` itself among them.
  The script itself is install-time code, checked and then used as any script is: `node` opens its real path after the launch check,
  so whoever can write a directory on that path swaps what `node` reads, the run's own code with a write grant there among them, with no race to win.
  A script reached by any other name, a bare name on `PATH` like `npm` among them, runs by its path, its interpreter the kernel's to find.
  A pin holds the file's identity and its change time (`ctime`) as it was pinned, and a launch checks both first:
  a native binary through the descriptor it runs by, a script at the path it was found at, which must still lead to the pinned file.
  A file rewritten in place, as `fs`'s `write` rewrites one, keeps its identity but not its change time, which no program can set,
  so it's refused, `launch_failed`, as is one whose mode, owner, or links changed, a native binary renamed over or removed among them, said to be replaced or removed when it lost a link;
  a change within the filesystem clock's tick of the file's last change before its pin leaves the change time as pinned, and isn't seen;
  a script whose path now leads to another file is refused too, as on Node, where a native binary replaced at its path would run the new file.
  A granted name that finds nothing is no error until it's asked for, and then `find` returns `null`. Under `-A` a name is resolved when it's asked for, as on Node.
- A child's environment is built when its handle is made, from what gro read for children as the run started, never from the process:
  the base set, then what `pass_env` names, then `env`'s values, and every `PATH` a child gets keeps only its absolute entries,
  the base set's, one `pass_env: 'all'` passes, and one `env` sets alike, where Node passes `PATH` as it is.
  A root lets `pass_env` name only what `--allow-run-env=` forwards, and what git, cargo, and rustup may each be passed with no flag ([run](run.md#the-grant-flags)): an exact name a pattern covers, a glob only within a glob granted,
  and an exact name of the base set, which every child is given anyway.
  Anything else, `pass_env: 'all'` among it, is `not_granted`; under `-A` any variable passes, `'all'` included.
  `env`'s values are set at the run's root, as on Node, and a narrowed root refuses them.
- A program the grants table grants takes the table's policy natively, when a run is started with it (`gro_runtime::ProgramGrant`; `gro run`'s flags grant none):
  granted `pass_env: 'all'`, it may be passed `'all'` with an `omit_env` leaving out at least the names the table's does, the whole environment gro read then passed but those,
  or a list, whose child gets the base set and `LC_ALL=C` as every list's child does, on Node too, so long as it passes no name the table omits, by the base set, `LC_ALL`, a name, or a glob;
  granted a list, what the list names, as for a flag's program, the list being the table's joined by what `--allow-run-env=` forwards to that program, which the embedder joins as it makes the grant;
  and its `env` may set only the table's variables, each to the table's value, or fewer of them,
  though a value it leaves unset lets the host's own value of that variable through where `pass_env` passes it, the base set's `FORCE_COLOR` among them.
  A call asking for more is `not_granted`, with no hint, since no flag widens the table's policy, and the refusal names a variable but never a value.
  This bounds what the run's code can hand a child against code built to defeat it, a native check; a granted tool's arguments and config are still code,
  and under `gro run` in no box (`-A`, or, under `GRO_FALLBACK=all`, where the box can't go up) it can read its parent's environment from `/proc`;
  in the run's box the run is not dumpable, so its tools can't, and each tool runs in a box of its own, so none reads another's ([box](box.md#a-box-for-each-tool)).
- Every descriptor gro inherited above stderr is marked close-on-exec as a run that grants a program starts,
  so a child is handed only stdin, stdout, and stderr, and its pipes are pipes, so a child reads `/dev/stdin` as a file.
- A child is waited for by its pidfd, which never names another process, and its leader is held unreaped until the call is done with it,
  so a group is killed by an id still its own: at the drain bound, past `max_bytes`, after a timeout's grace, and when the run ends.
  The run ends every child it launched and hasn't reaped, each group a child leads with it, when it calls `exit`, before the process ends,
  and when its event loop returns, whether it drained or an error ended it.
- `program_in` and `find_in` find a program beneath an exec root, a directory `--allow-run-in=` names, opened as the run starts, beside the pins, and held to the directory it named then,
  so one replaced since is refused, `not_executable`, its cause saying so, and refuses what it holds rather than yield to an exec root holding it, whose grant may be wider;
  under `-A` every directory is beneath one.
  The handle's directory, by its real path, must lie beneath an exec root of the scope the root names, else the call is `not_granted`, with a hint naming the flag and no path;
  then the directory is opened beneath the exec root's own descriptor, no symlink allowed on the way, and the name beneath it by `openat2` with `RESOLVE_BENEATH`:
  an absolute name, a `..` above the directory, an absolute symlink, and a relative one that climbs out are `not_granted`, as on Node, where a symlink swapped in between the walk and the pin escapes;
  a magic link (`/proc/self/exe`, a `/proc/<pid>/fd` entry) is refused by the kernel as a loop, `not_executable`, where Node's handle refuses one whose link reads as an absolute path `not_granted`, and finds no program at one that reads as no path (a pipe's).
  An exec root stays the directory it opened wherever it's moved: what's found beneath it is found in that directory, never at the path it was granted as now.
  What's found is pinned through the descriptor that found it, as a granted program is: a native binary runs by that descriptor, a script by the path it was found at.
  A program found beneath an exec root may be passed what `--allow-run-env=` forwards.
  An exec root that is also a directory `--allow-write=` grants runs what the run writes there: a run granted both can write a program and run it, so it holds what that program can reach.
- A refusal by the run's root names its program in the listed refusal and, for a plain name or variable or a namespace's glob (`CARGO_*`), the flag that grants it in a hint ([run](run.md#a-refusal-fails-the-run));
  a narrowed root refuses what the Node module's does (a name outside its set, `env`, `pass_env: 'all'`, and a glob) with no hint, since no flag widens it,
  and a variable its program's grant doesn't forward with the `--allow-run-env=` hint, since the flag widens the program's grant.

[Case by case](#case-by-case) has the rest of `spawn` on gro:
how a child is launched and what it inherits, its process group and session,
the signals a run passes on as it ends and the cap on children held at once, how a child a real-time signal killed or stopped is reported, what `NODE_V8_COVERAGE` gets,
`start` and a started child's streams, how a call reads its arguments, and a handle's prototype.

## Invariants

- Handles come only from `spawn` and other handles, through a module-private key,
  and hold their pin, the path they run at, `argv[0]`, and environment in private fields,
  so a method called on any other object throws `TypeError` and changing `path` changes nothing that runs.
- Handles, their prototypes and the methods on them, `spawn`, results, and `SpawnError` with its prototype are frozen.
- Handles, `spawn`, and a `spawn_restartable` are null-prototype, and a result is a null-prototype record,
  so a polluted `Object.prototype.then` isn't consulted when one is awaited.
- A `SpawnChild`, its stdin, its output iterables, and their iterators are frozen, with the methods on their prototypes,
  and hold their stream and child in private fields, so a reader can't reach the stream underneath.
  Their prototypes are frozen and null-prototype, so none of them is thenable, even with a polluted `Object.prototype.then`.
  Iterator results are null-prototype records and chunks plain `Uint8Array`s, never a `Buffer`,
  and a chunk never passes through promise resolution bare, so a polluted `then` can't replace one on its way to the reader.
- `kill` refuses anything but a name on its list, and a pid goes nowhere, so a `SpawnChild` can't signal another process.
- A child's environment is a null-prototype object, since Node enumerates it with `for in`
  and `Object.prototype.X` would otherwise reach the child.
  The options to Node are null-prototype too, on top of Node's own null-prototype copy of them.
  `process.env` is read through own properties only, so a polluted or inherited name is no variable.
- Each option's value is read once and checked, before the name resolves, then only the checked copy is used.
  Only own properties count as options, so a polluted `Object.prototype.pass_env` sets nothing on a plain `{}`.
- Every array argument (`args`, `narrow`'s names, `pass_env`, `omit_env`) is read by index with its length read once.
- `stdin` data is copied when the option is read, a plain `Uint8Array` only the call holds, so no later write to the caller's array reaches the child.
- `out_bytes`'s `stdout` and `stderr` are plain `Uint8Array`s of their own, copied out of the chunks into memory of their exact length,
  so no `Buffer` or view of memory Node reuses reaches a caller, and they reach it inside a null-prototype record.

## The Node implementation's gaps

Beside [those every host module shares](host_modules.md#the-node-implementations-gaps):

- A native binary's pin is a path, resolved and then exec'd by path when called,
  so a file replaced at the pinned path in between runs instead.
  A script's is its identity, so a replacement is refused, but a script rewritten in place keeps its inode and runs as rewritten.
- A `cwd` handle follows its path, as an fs handle does. Where `fs` refuses a directory that was replaced
  (`open_dir(mv)`, then a rename and a symlink at `mv`, so `mv.exists('.')` is `outside_root`),
  a call with that `cwd` runs in what the symlink leads to.
- No policy check limits which programs a handle reaches or what they do,
  and no kernel confinement like Landlock applies to a child,
  so a running program reaches whatever its user can.
- A name's `/` confinement checks the name's spelling, so a symlink under the project reaches outside it.
- `program_in` and a call's `cwd` tell a real handle by a registry in `internal/fs_handles.ts`, which the package doesn't export,
  but code importing that file by its path can register any object with any resolver, run what it names, and start a child in any directory.
  The runtime's builtin module tells a handle by the brand the host gave it.
- `program_in` resolves beneath its handle by fs's walk, a check then a use, so a symlink swapped in before the pin escapes the handle,
  as for any fs op, and a native binary it pins runs by path, as above.
- The refusal of a file with no `#!` reads only its first bytes, so a file with a native magic the kernel won't load
  or a `#!` line naming no interpreter or one too long for the kernel's buffer, still reaches the Linux `/bin/sh` fallback of the `execvp` Node starts children with, and a Java class file passes on macOS, sharing the fat binary's magic.
- A child killed by a real-time signal is reported as `{kind: 'exited', code: 0}`, since Node passes an empty signal name for one.
- Intrinsics stay pollutable. The module copies at load the Node functions it calls, like
  `Array.isArray`, `Number.isSafeInteger`, the `process` functions, the timers, `Buffer.prototype.copy`, and `Object`'s `assign`, `create`, `freeze`, `keys`, and `hasOwn`,
  and its own objects are null-prototype, but code that patches `Array.prototype`, `Set.prototype`, `String.prototype`,
  `Promise`, `Uint8Array`, `TextDecoder`, `Error`, `EventEmitter.prototype.on`, or the stream classes after the module loads runs inside its ops,
  and a patched `on` or stream method holds the raw `ChildProcess` or stream.
- Node copies a set `NODE_V8_COVERAGE` into every child's environment.
- Piped `stdin` data reaches the child on a socket, as Node's stdio pipes are socketpairs,
  so a child reopening it by path, like `cat /dev/stdin`, fails with `ENXIO`, where gro's, a real pipe, doesn't ([spawn on gro](#on-gro)).
- A polluted `Object.prototype` stream option, such as `highWaterMark` or `signal`, with a value Node refuses makes Node's spawn throw after the fork, wrapping the child's streams,
  so the call rejects `launch_failed` with the child untracked and running,
  and with `stdin` data a child reading its stdin never gets EOF and keeps the host alive.
- Grouping needs Node's `detached`, a `setsid`, so a group-leading child has no controlling terminal:
  a program prompting on `/dev/tty` under `out` or `out_bytes` without `stdin: 'inherit'` can't, and fails rather than prompting.
- An inheriting child relies on the terminal for a `SIGINT` or `SIGHUP` that ends the host, since Node can't tell the terminal's from one a process sent,
  so a `kill -INT` or `kill -HUP` sent only to the host leaves it running, where gro passes one a process sent on,
  and the exit hook only sees exits Node runs, so a `SIGKILL` of the host leaves every child behind.
- `SIGQUIT` isn't hooked, since a listener would move it to the event loop and a host stuck in synchronous code
  could no longer be dumped by it, the signal's use, so a `SIGQUIT` of the host leaves a group running, as `SIGKILL` does.
- The signal hook defers to any other listener on the signal, so a library that likewise stands down
  when it sees another listener (`signal-exit`'s check) can defer to the hook while the hook defers to it, and the signal ends nothing.
  A `once` listener prepended after a group started has removed itself before the hook counts it, so the hook decides.
- Node can't read a signal's disposition, so while a group-leading child runs, a `SIGHUP` a `nohup` host would ignore
  reaches the signal hook, kills the group, and ends the host.
- A process group is signaled after its leader is reaped, by the drain bound, a stop's grace kill, and the exit and signal hooks,
  so in the moment after the last member exits, the id could be reused by a process the kernel gave it after wrapping every pid.
- The signal hook runs on the event loop, so a host stuck in synchronous code delays the kill of a group until it yields.

## Case by case

The runtime's, call by call.

- A child is started by `posix_spawn`, no code run between its fork and its exec: a native binary by its pin's descriptor, a script by its path,
  so a native child's process name, which `ps` and `pkill` read, is that descriptor's number, where Node's is the binary's name;
  its working directory by a descriptor too, the `cwd` handle's directory opened beneath its root, or the project's, opened as the run started,
  and its environment exactly the program's.
  A run that grants a program also raises its soft limit on open descriptors to the hard one, as Node does as it starts, and a child inherits the raised limit; a raise the kernel refuses leaves the limit as it was, as on Node.
  A child inherits the signals gro was started ignoring, as `nohup` leaves `SIGHUP`, but `SIGPIPE`, which the launch resets to its default,
  and the launching thread's signal mask, the one gro was started with;
  in a box, signals 32 and 33, the two the C library keeps below `SIGRTMIN`, start ignored too, since the box refuses `clone3` and the C library's `clone` fallback ignores them in the child.
  Node's child starts with every signal at its default and none blocked ([designed](#designed) has gro's launch resetting both).
- A captured child whose stdin isn't `'inherit'` leads a process group of its own, as on Node, but stays in the terminal's session, where Node's starts a new one:
  such a child that reads `/dev/tty` stops on `SIGTTIN` instead of failing the read, and an `out` with no `timeout_ms` waits for it.
- A `SIGINT`, `SIGTERM`, or `SIGHUP` that ends the run first kills the groups its children lead, and a `SIGTERM` is passed on to its children in its own group, as on Node,
  and so is a `SIGINT` or `SIGHUP` a process sent, by `kill`, `sigqueue`, or `tgkill`, where Node passes neither on;
  the kernel's, a terminal's Ctrl-C or hangup, reaches those children from the terminal already, so passing it on would send it twice, which some programs take as a force quit.
  A process that signals the run's whole group, as a shell's `kill -INT %1` does, reaches those children itself, and the run, which can't tell that from a signal of the run alone, passes it on too, so they may get it twice.
  A `SIGTERM` that arrives while a `SIGINT` or `SIGHUP` ends the run is passed on too, unless the run started with `SIGTERM` ignored or it comes once those children are reached;
  a `SIGINT` or `SIGHUP` that arrives then isn't, since what sent it can't be read without taking it.
  The signal's handler waits, for up to a second, for a launch between its child's start and the slot that names the child, so a signal during a burst of launches misses none that arms in time,
  and from the moment it begins every launch is `launch_failed`, its cause saying a signal is ending the run;
  a second signal during the handler waits for it, or runs it again on another thread, rather than end the run mid-way.
  At most `gro_sys`'s caps of children are held at once (1024 group leaders, and 1024 others): past them a launch is `launch_failed`, where Node has no cap.
- A child a real-time signal killed is `signaled`, named by the signal's place after `SIGRTMIN` (`SIGRTMIN+1`), or `SIG32` or `SIG33` for the two the C library keeps below it, and with its own number, where Node reports it as `exited` with code 0,
  or a stopped one as `timed_out` with code 0 and no signal.
  `NODE_V8_COVERAGE` is never added to a child's environment.
- `start` resolves, in a later turn, to a `SpawnChild` once the child is running, each stream as `stdio` says, a child inheriting none leading a group of its own, as on Node.
  Its `closed` never rejects and keeps the event loop running until the child has ended and its pipes closed, or the drain bound passed, as Node's child does;
  a piped output is read from the start, buffering up to 1 MiB ahead of its reader before its pipe is left unread,
  each chunk a `Uint8Array` of its own buffer; a second iteration is a `TypeError`, and leaving a `for await` early, or the iterator's `throw`, drops the rest, the pipe read on.
  A pending `next()`, `stdin.write`, or `stdin.close` keeps the event loop running until it settles, as Node's ref'd streams do.
  `kill` sends its signal by name once to the child or its group, `false` once it has exited; a disposal stops it, `SIGTERM` then `SIGKILL` after the grace, and settles once `closed` has.
  The kill when the run ends, the signal handler's guards, the drain bound, and `timeout_ms` cover a started child as they do `run`'s.
- A name, an argument, and an option are read as the values they are, converting nothing: an option given through a getter or a proxy is a `TypeError`,
  and an array element given through one reads as none, where the Node module runs it.
- A handle's prototype is the host's record of its methods, enumerable, with no `constructor`, where Node's is a class's.

## Designed

- Fail a captured child with `stdin: 'ignore'` on `/dev/tty`, where the built child stays in the terminal's session and stops on `SIGTTIN`:
  it needs a new session or a refused read.
- Take a call's `signal` option, which rejects today.
- Reset a child's signal dispositions and mask at launch, as Node does.
- Record a program's pin, a real path that differs per machine, in a local file that isn't committed, the policy file naming only the program.
