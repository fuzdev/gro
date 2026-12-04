/**
 * The spawn host module: starting programs through handles pinned to one executable.
 *
 * A `SpawnProgram` is the capability to run one executable, the shape a spawn grant takes on
 * the runtime. `spawn.program('git')` resolves the name once, synchronously, walking the
 * host's `PATH`: only absolute entries, the first regular executable. The real path is pinned
 * for the handle's life, so a later `PATH` change never changes which binary runs.
 * The walk skips every entry spelled as a `node_modules/.bin` directory, which `npm run` and
 * `deno task` put ahead of the rest, so a dependency's bin in one can't shadow `git`, and a
 * project's tools are reached only by a name containing `/`.
 * A name containing `/` resolves against the project root instead, and one that's absolute
 * or climbs above the project through `..`
 * is `not_granted`, a check of the name as written, since a symlink beneath the project can
 * lead anywhere. A native binary runs at its pinned real path. A bare name is its own `argv[0]`,
 * because a multicall binary (`~/.cargo/bin/cargo -> rustup`) dispatches on it, and a name
 * containing `/` passes its lexical project-absolute path, so a tool that finds itself through
 * `argv[0]` (a virtualenv's `python`) still does under another `cwd`. A `#!` script runs at the
 * path it was found at, the `PATH` entry's or the lexical project-absolute one, symlinks
 * included, since the kernel hands its interpreter that path as `$0` in place of `argv[0]`,
 * and a script that dispatches on the name it was called through (Debian's `psql`, a link to
 * `pg_wrapper`) needs it. A script is pinned by identity, the device and inode of the descriptor
 * its first bytes were read from, and each launch stats the found path again and refuses it,
 * `launch_failed`, when it leads to another file: a link retargeted, or a file renamed over the
 * pin. The same file reached by a new real path, a directory above it moved and linked back,
 * still runs, and a script rewritten in place, or deleted and recreated on a reused inode, still
 * matches. The check comes before the exec, and the interpreter opens `$0` by path after it, so
 * a link retargeted before the interpreter opens the script runs what it then leads to. In that window, whoever can write
 * a directory on the found path can redirect a held handle, where a native binary is reached
 * only through its pin's own path. A native binary runs at its pin, unchecked.
 * The interpreter a `#!` line names is never pinned or confined: the kernel finds it at each
 * exec, so a relative one resolves against the call's `cwd`, and a script beneath
 * `program_in`'s handle can name one outside it.
 * A file this user can't read can't be told apart, so it's taken as native: an unreadable script
 * pins, and fails at each call when its interpreter can't open it.
 *
 * A call is argv only, never a shell string, its name and arguments checked strings.
 * A file is pinned only when its first bytes are `#!` or the native binary magic of the
 * host's platform, Mach-O on macOS and ELF elsewhere, since on Linux `execvp`, which Node's
 * child start uses, hands any other file the kernel won't run to `/bin/sh`. A file with execute
 * permission this user can't read passes, as it can't be inspected, and `binfmt_misc`
 * formats are refused. `.bat` and `.cmd` are refused,
 * as what `cmd.exe` would interpret. A non-zero exit is a result;
 * `SpawnError` (`spawn_error.ts`) means a program couldn't be found or started, a call whose
 * `signal` had already aborted included, which starts nothing. Handles come only from
 * this module, hold their pin, the path they run at, `argv[0]`, and environment in private
 * fields, and are frozen with their prototypes, so a method called on any other object throws
 * `TypeError`. They're null-prototype, so awaiting one adopts no polluted `Object.prototype.then`.
 * `spawn.narrow(names)` keeps only named programs, and narrowing can only shrink.
 * A narrowed root refuses `env`, which turns a named program into arbitrary execution
 * (`LD_PRELOAD`), and `pass_env: 'all'` and `pass_env` globs, so a holder of a narrowed root
 * can't take the whole environment. Named `pass_env` stays, forwarding one host value at a
 * time. To give a library a program with an environment, build the `SpawnProgram` at the
 * root and hand that down.
 *
 * `spawn.program_in(dir, name)` resolves `name` beneath the directory of an fs handle instead,
 * for a program a run builds outside the project, by the rules `dir` resolves any path with:
 * an absolute name, a `..` above `dir`, an absolute symlink, or a relative one that climbs out
 * is `not_granted`, and a relative symlink that stays inside is followed. The name is pinned as
 * a name containing `/` is, its `argv[0]` and a script's `$0` the path it was found at, absolute.
 * `dir` must be a handle this copy of `fs` made, checked through a registry that links no
 * `fs` (`internal/fs_handles.ts`), so a forged object is a `TypeError`, and a call's `cwd` is
 * checked the same way. A narrowed root refuses `program_in` and `find_in`, as a set of names
 * can't grant a directory. To let a library run what it builds, bind the directory at the
 * root: `(name) => spawn.program_in(cache, name)`.
 *
 * A child's environment is cleared, the rules of the runtime's grant: `PATH`, `HOME`, `TMPDIR`,
 * and `TERM` when the host has them, `LC_ALL=C`, the host's own `NO_COLOR` and `FORCE_COLOR`, then
 * the names `pass_env` lists, then the values `env` gives, all fixed when the handle is made,
 * never per call. `pass_env: 'all'` is the hatch that hands over the host's whole environment,
 * as strong as `-A`, so use it only where a person chose it, and review it as such.
 * `omit_env` beside it leaves out exact names, case-sensitive and never a glob.
 * Under a command of Gro's on gro, each launch then points the child's `TMPDIR`, its `TMP`
 * and `TEMP` where it has them, and its XDG data, cache, and state variables into its own box's
 * temporary directory, over whatever `pass_env` and `env` gave them.
 *
 * `start` is a long-lived `SpawnChild`, `timeout_ms` and `signal` end a call's child
 * (`SIGTERM`, then `SIGKILL` after a grace period), and a call ended that way resolves to a
 * result of kind `timed_out` or `aborted`, never a rejection. A child with no inherited stdio
 * is the leader of its own process group, in a new session, so a stop, the cap, and the drain
 * bound reach what it left behind. A child with an inherited stream stays in the terminal's
 * session and foreground group, since a new session would lose the terminal: `/dev/tty` prompts
 * and Ctrl-C reaching it. Such a child is stopped by pid alone. After the direct child exits,
 * a call waits a bounded time for its pipes to close, then kills the group and stops reading,
 * so a background grandchild holding a pipe can't hang it. A reader behind at that bound keeps
 * what's buffered and can still read the rest. A stop's `SIGKILL` still reaches the group after
 * the leader exits. A background process with its pipes redirected holds nothing the call waits
 * on, so when no stop has begun it outlives the call. A child still running when
 * the host exits is killed, by one hook installed on the first spawn, and while a child in
 * a group of its own runs, the signals that end the host, but for `SIGQUIT`, kill its group first.
 * A child with an inherited stream is sent a `SIGTERM` of the host, so a chain of hosts passes it
 * all the way down.
 *
 * Option objects are read once, each option's value read once into a null-prototype object
 * and checked, so a getter can't change one between its check and its use. Only own
 * properties count as options, so a polluted `Object.prototype` can't set one on a plain `{}`.
 *
 * This is the Node implementation, which runs on the Node gro. Its gaps against
 * the runtime's builtin, which it documents rather than the API weakening to match:
 *
 * - A native binary's pin is a path, resolved then exec'd later by path: a file replaced at
 *   that path in between runs in place of what was pinned. The runtime's builtin execs a
 *   descriptor. A script is checked by identity, which a file rewritten in place keeps, so it
 *   runs as rewritten.
 * - `program_in` resolves beneath its handle by fs's walk, a check then a use, so a symlink
 *   swapped in before the pin escapes the handle, as it would an fs op.
 * - A `cwd` handle follows its path, as an fs handle does: where `fs` refuses a directory that
 *   was replaced (`outside_root`, renamed away and a symlink left at the path), a call runs in
 *   what the symlink leads to.
 * - No policy check, argv limit, or kernel confinement applies to the children: a running
 *   program reaches whatever its user can.
 * - Piped `stdin` data reaches the child on a socket, as Node's stdio pipes are socketpairs,
 *   so a child reopening it by path, like `cat /dev/stdin`, fails with `ENXIO`.
 * - A polluted `Object.prototype.encoding`, `highWaterMark`, `objectMode`, or `signal` makes
 *   Node's spawn throw after the fork, so the call rejects `launch_failed` with the child untracked
 *   and running, and with `stdin` data a child reading its stdin never gets EOF and keeps the host
 *   alive.
 * - Grouping is Node's `detached`, which is `setsid`: a child with no inherited stdio has no
 *   controlling terminal, so a program prompting on `/dev/tty` under `out` or `out_bytes` without
 *   `stdin: 'inherit'` can't.
 *   A child with an inherited stream isn't grouped, so a stop reaches it by pid alone and
 *   anything it left behind survives. Node has no `PDEATHSIG`, so a `SIGKILL` of the host leaves
 *   every child behind, and a host killed by `SIGINT` or `SIGHUP` leaves an inheriting
 *   child to what the terminal delivers. Passing `SIGINT` on would double a terminal's, which
 *   makes some programs force-quit, and a listener for `SIGHUP` would end a `nohup` host.
 * - `SIGQUIT` isn't hooked, as a listener would keep a host stuck in synchronous code from
 *   dumping core, the signal's use, so a `SIGQUIT` of the host leaves a group running too.
 * - Node can't read a signal's disposition, so while a group runs, a `SIGHUP` a `nohup` host
 *   would ignore reaches the signal hook, kills the group, and ends the host.
 * - The signal hook steps aside for any other listener on the signal but another copy of itself,
 *   so a library that stands down the same way when it sees another listener (`signal-exit`)
 *   defers to the hook while the hook defers to it, and the signal ends nothing. A `once`
 *   listener prepended after a group started has removed itself before the hook counts it.
 * - A group id is signaled after its leader has been reaped, by the drain bound, a stop's grace
 *   kill, and the exit and signal hooks, so a kill could in theory reach a group the kernel handed that id to
 *   after a full wrap of pids.
 * - Intrinsics stay pollutable, as for fs. The module and its private parts, `internal/spawn_resolve.ts`,
 *   `internal/spawn_env.ts`, `internal/spawn_children.ts`, and `internal/spawn_capture.ts`, each copy
 *   at load the Node functions it calls,
 *   `Array.isArray`, `Number.isSafeInteger`, the `process` functions, the timers, `Buffer.prototype.copy`,
 *   and `Object`'s `assign`, `create`, `freeze`, `keys`, and `hasOwn`, and its own objects are null-prototype, but
 *   code that patches `Array.prototype`, `Set.prototype`, `String.prototype`, `Promise`, `Uint8Array`,
 *   `TextDecoder`, `Error`, `EventEmitter.prototype.on`, or the stream classes after this module
 *   loads runs inside these ops, and a patched `on` or stream method holds the raw `ChildProcess`
 *   or stream.
 * - Any module can import `node:child_process`, so a narrowed `spawn` holds only code
 *   that uses it, a guardrail against mistakes, not a boundary.
 * - The refusal of files with no `#!` reads only the first bytes, so a file with a native magic
 *   the kernel won't load, or a `#!` line naming no interpreter or one too long for the kernel's
 *   buffer, still reaches Linux's `/bin/sh` fallback, and a Java class file passes on macOS,
 *   sharing the fat binary's magic.
 * - A child killed by a real-time signal is reported as `{kind: 'exited', code: 0}`,
 *   since Node passes an empty signal name for one.
 * - Node copies a set `NODE_V8_COVERAGE` into every child's environment.
 * - Importing this module throws in a removed or non-UTF-8 working directory, as `fs` does.
 *
 * @module
 */

import * as node_child_process from 'node:child_process';
import * as node_events from 'node:events';
import * as node_util from 'node:util';
import type { ChildProcess, SpawnOptions } from 'node:child_process';
import type { Writable } from 'node:stream';

import type { FsReadDir } from './fs.ts';
import { create_record, freeze_methods, read_own, to_chunk_result } from './internal/records.ts';
import { to_fs_handle_resolve, type FsHandleResolve } from './internal/fs_handles.ts';
import {
	add_chunk,
	create_capture,
	OutputFeed,
	to_captured_bytes,
	to_captured_text,
	type Capture
} from './internal/spawn_capture.ts';
import {
	ChildWatch,
	dispose_abort_listener,
	release_hooks,
	take_hooks,
	to_launch_error,
	track_child
} from './internal/spawn_children.ts';
import {
	check_narrowed_options,
	read_program_options,
	to_program_env
} from './internal/spawn_env.ts';
import {
	check_name,
	check_run_path,
	check_text,
	PROJECT_ROOT,
	resolve_program,
	resolve_program_in,
	type Allowed,
	type ResolvedProgram
} from './internal/spawn_resolve.ts';
import { SpawnError } from './spawn_error.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const { spawn: node_spawn } = node_child_process;
// a listener that `stopImmediatePropagation` can't reach, which a plain `addEventListener` isn't
const { addAbortListener } = node_events as unknown as {
	addAbortListener: (signal: AbortSignal, listener: () => void) => Disposable;
};
const { isSharedArrayBuffer, isUint8Array } = node_util.types;
const { isArray } = Array;
const { isSafeInteger } = Number;
const { freeze, getOwnPropertyDescriptor, getPrototypeOf, setPrototypeOf } = Object;
const { apply } = Reflect;
const AbortSignalClass = AbortSignal;
const Uint8ArrayClass = Uint8Array;
// the intrinsic getters, so a subclass's own `buffer` or `byteLength` gets no say
const view_buffer = getOwnPropertyDescriptor(getPrototypeOf(Uint8Array.prototype), 'buffer')!.get!;
const view_byte_length = getOwnPropertyDescriptor(
	getPrototypeOf(Uint8Array.prototype),
	'byteLength'
)!.get!;
const buffer_detached = getOwnPropertyDescriptor(ArrayBuffer.prototype, 'detached')!.get!;

const DETACHED = "stdin can't write a view of a detached buffer";

/**
 * Whether `view`'s buffer was detached, which a view of a shared buffer never is.
 */
const is_detached_view = (view: Uint8Array): boolean => {
	const buffer: ArrayBufferLike = apply(view_buffer, view, []);
	return !isSharedArrayBuffer(buffer) && apply(buffer_detached, buffer, []);
};

/**
 * The bytes of `view`, which isn't detached (`is_detached_view`), copied now, as Node holds what
 * it can't write yet and a caller may reuse the buffer, so a later change to the array changes
 * nothing sent. A view a resize left out of its buffer's bounds is empty, as on the runtime.
 */
const copy_stdin_view = (view: Uint8Array): Uint8Array =>
	apply(view_byte_length, view, []) === 0 ? new Uint8ArrayClass(0) : new Uint8ArrayClass(view);

/**
 * The default cap on each of a captured call's stdout and stderr.
 */
const DEFAULT_MAX_BYTES = 64 * 1024 * 1024;

/**
 * The longest `timeout_ms`, what `setTimeout` takes before it silently fires at once.
 */
const MAX_TIMEOUT_MS = 2147483647;

// the key only this module holds, so a handle's `constructor` can't make another handle
const HANDLE_KEY = Symbol('spawn handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) {
		throw new TypeError('spawn handles come from `spawn` and other handles, not a constructor');
	}
};

/**
 * How a program's environment is built, fixed when its handle is made.
 */
export interface SpawnProgramOptions {
	/**
	 * Host variables to pass by name, beyond the base set: a name or a `PREFIX_*` glob.
	 * `'all'` passes the host's whole environment, as strong as `-A`.
	 * A narrowed root takes names only.
	 */
	pass_env?: ReadonlyArray<string> | 'all';
	/**
	 * Host variables `pass_env: 'all'` leaves out, each an exact, case-sensitive name, never a glob.
	 * Given with any other `pass_env` it's a `TypeError`.
	 * Only what's forwarded changes, so `env` can still set one of these names, and Node still
	 * adds what it copies itself, like `NODE_V8_COVERAGE`.
	 */
	omit_env?: ReadonlyArray<string>;
	/**
	 * Explicit values, the last word over the base set and `pass_env`.
	 * Given only when the handle is made: a call can't change a program's environment.
	 */
	env?: Readonly<Record<string, string>>;
}

/**
 * Options for a call that starts a program.
 */
export interface SpawnCallOptions {
	/**
	 * The working directory, a handle rather than a path. Defaults to the project root.
	 * A handle this copy of `fs` made, else a `TypeError`.
	 */
	cwd?: FsReadDir;
	/**
	 * Stops the child this many milliseconds after it starts, `SIGTERM` then `SIGKILL` after a
	 * grace period. The call's result is then of kind `timed_out`.
	 * A positive safe integer of at most `2147483647`.
	 */
	timeout_ms?: number;
	/**
	 * Stops the child when it aborts, as `timeout_ms` does, its result of kind `aborted`.
	 * A signal that had aborted before the call starts nothing: the call throws `SpawnError`.
	 */
	signal?: AbortSignal;
}

/**
 * One stream of a started child: `'inherit'` shares the host's, `'pipe'` connects it
 * to the `SpawnChild`, and `'ignore'` is `/dev/null`.
 */
export type SpawnStdio = 'inherit' | 'pipe' | 'ignore';

/**
 * Options for `start`.
 */
export interface SpawnStartOptions extends SpawnCallOptions {
	/**
	 * Each of stdin, stdout, and stderr, one value for all or the three in order. Defaults to `'inherit'`.
	 * A child with nothing inherited is the leader of its own process group.
	 */
	stdio?: SpawnStdio | readonly [SpawnStdio, SpawnStdio, SpawnStdio];
}

/**
 * Options for a captured call.
 */
export interface SpawnOutOptions extends SpawnCallOptions {
	/**
	 * The most bytes kept of each of stdout and stderr, a non-negative safe integer.
	 * Past it the child is killed and the result is `truncated`. Defaults to 64 MiB.
	 */
	max_bytes?: number;
	/**
	 * The child's stdin. `'ignore'`, the default, is `/dev/null`, and the child leads its own
	 * process group, in a new session with no terminal, so a stop and the cap reach what it
	 * left behind. `'inherit'` shares the host's and keeps the child in the terminal's session,
	 * as for any child with an inherited stream, so a command that may prompt (ssh, a credential
	 * helper, a pinentry) still reaches `/dev/tty`. Such a child is stopped and capped by pid
	 * alone, so a process it started outlives the call.
	 *
	 * A `Uint8Array` is the data sent to the child's stdin through a pipe, which then closes,
	 * empty data closing it at once. It's copied when the option is read, so changing the array
	 * afterward changes nothing sent, and written while the output is read, so a child can fill
	 * either pipe. A view of a detached buffer is a `TypeError`, and one a resize left out of its
	 * buffer's bounds sends nothing. Text goes through a `TextEncoder`, as a string here would
	 * collide with the mode names. The child leads its own process group, as for `'ignore'`. A child that exits or
	 * closes its stdin before reading it all ends the write, which is no error, and the result
	 * stands, so a call's result never says whether the data was read.
	 */
	stdin?: 'inherit' | 'ignore' | Uint8Array;
}

/**
 * How a program ended. `code` is its exit code, or `signal` the signal that ended it, by name,
 * and `signal_number` by number, so a shell's exit code for it is `128 + signal_number`.
 * `timed_out` and `aborted` are a child the module stopped for `timeout_ms` or `signal`, with
 * the `code` or the `signal` and `signal_number` it then ended by, the others `null`, so one
 * that exits 0 on `SIGTERM` is never mistaken for one that finished.
 */
export type SpawnResult =
	| { readonly kind: 'exited'; readonly code: number }
	| { readonly kind: 'signaled'; readonly signal: string; readonly signal_number: number }
	| {
			readonly kind: 'timed_out' | 'aborted';
			readonly code: number | null;
			readonly signal: string | null;
			readonly signal_number: number | null;
	  };

/**
 * A captured call's result. `stdout` and `stderr` decode as UTF-8, with `U+FFFD` for
 * bytes that aren't, each at most `max_bytes` before decoding.
 *
 * `truncated` is `true` when output passed `max_bytes` and the child was killed
 * with `SIGKILL`, its `kind` then `signaled` unless it exited first, or when a process it left
 * running still held a pipe when the wait for it ended, so output may be missing from the end.
 */
export type SpawnOutput = SpawnResult & {
	readonly stdout: string;
	readonly stderr: string;
	readonly truncated: boolean;
};

/**
 * A byte-captured call's result. `stdout` and `stderr` are exactly the bytes the child wrote,
 * each at most `max_bytes`, plain `Uint8Array`s holding their own memory. `truncated` is as for
 * `SpawnOutput`.
 */
export type SpawnOutputBytes = SpawnResult & {
	readonly stdout: Uint8Array<ArrayBuffer>;
	readonly stderr: Uint8Array<ArrayBuffer>;
	readonly truncated: boolean;
};

/**
 * One executable, pinned when the handle is made. `name` and `path` are for display:
 * the pin is private, so changing what `path` says changes nothing that runs.
 */
export interface SpawnProgram {
	/**
	 * The name the program was granted. A bare name is also its `argv[0]`,
	 * a name containing `/` passes its project-absolute path instead,
	 * and a name from `program_in` the absolute path it was found at beneath its handle.
	 * A `#!` script's interpreter gets the path the script was found at as `$0` in its place.
	 */
	readonly name: string;
	/**
	 * The pinned executable's real path, for display. A native binary runs at it, and a `#!`
	 * script runs at the path it was found at, which must still lead to the same file.
	 */
	readonly path: string;
	/**
	 * Runs the program with stdio inherited, resolving when it ends.
	 * A non-zero exit is a result, not an error. An inheriting child is stopped by pid alone.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`, also for a `signal` already aborted or a script
	 * whose found path now leads to another file
	 */
	run(args: ReadonlyArray<string>, options?: SpawnCallOptions): Promise<SpawnResult>;
	/**
	 * Runs the program, capturing stdout and stderr as UTF-8 text, with stdin from `/dev/null`
	 * unless `stdin` gives data to send or says `'inherit'`. Output past `max_bytes` (64 MiB by
	 * default) on either stream kills the child with `SIGKILL`, whose result is `truncated`, a
	 * multi-byte character cut at the end becoming `U+FFFD`. A child leading its own process group
	 * is killed as the group, and one with stdin inherited by pid alone.
	 * After it exits, a background process still holding a pipe gets a bounded wait, then
	 * the group, if there is one, is killed and reading stops, the result `truncated` because
	 * output may be missing. A stop, the cap, and the child's exit end a `stdin` write in progress.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`, also for a `signal` already aborted or a script
	 * whose found path now leads to another file
	 * @throws `RangeError` - when memory for a stream can't be allocated, the child killed first
	 */
	out(args: ReadonlyArray<string>, options?: SpawnOutOptions): Promise<SpawnOutput>;
	/**
	 * Captures as `out` does, with the same options, `stdin` data included, keeping stdout and
	 * stderr as bytes, for output that isn't text, like a git blob.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`, also for a `signal` already aborted or a script
	 * whose found path now leads to another file
	 * @throws `RangeError` - when memory for a stream can't be allocated, the child killed first
	 */
	out_bytes(args: ReadonlyArray<string>, options?: SpawnOutOptions): Promise<SpawnOutputBytes>;
	/**
	 * Starts the program and returns once it's running, the child held by the `SpawnChild`.
	 * Stdio defaults to `'inherit'`. A child with nothing inherited leads its own group.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`, also for a `signal` already aborted or a script
	 * whose found path now leads to another file
	 */
	start(args: ReadonlyArray<string>, options?: SpawnStartOptions): Promise<SpawnChild>;
}

/**
 * A signal a child can be sent, by name. Numbers and other names are a `TypeError`.
 */
export type SpawnSignal =
	'SIGTERM' | 'SIGKILL' | 'SIGINT' | 'SIGHUP' | 'SIGQUIT' | 'SIGUSR1' | 'SIGUSR2';

/**
 * A started child's stdin.
 */
export interface SpawnStdin {
	/**
	 * Writes `data`, a string as UTF-8, resolving once it's accepted.
	 * @returns `false` when the child closed its stdin or ended, or after `close`, so the data went nowhere
	 * @throws `TypeError` - for data that's neither a well-formed string nor a `Uint8Array`, or a
	 * view of a detached buffer; a view a resize left out of its buffer's bounds writes nothing
	 */
	write(data: string | Uint8Array): Promise<boolean>;
	/**
	 * Ends the stream, resolving once it's flushed. Closing twice is harmless.
	 */
	close(): Promise<void>;
}

/**
 * A running child. `pid` is for display, and nothing takes a pid, so no surface here can
 * signal another process. Awaiting it does nothing, as it has no `then`.
 *
 * Disposing it with `await using` stops it, `SIGTERM` then `SIGKILL` after a grace period,
 * and waits for `closed`.
 */
export interface SpawnChild extends AsyncDisposable {
	/**
	 * The child's process id, for display only.
	 */
	readonly pid: number;
	/**
	 * Resolves when the child has ended and its pipes closed, or the wait for them was
	 * bounded after it exited. Never rejects.
	 */
	readonly closed: Promise<SpawnResult>;
	/**
	 * The child's stdout, or `null` unless `'pipe'`. Iterating is once only: a
	 * second iteration throws `TypeError`, and leaving the loop early, or the iterator's
	 * `throw`, discards the rest, the child still running. Chunks are plain `Uint8Array` copies. A stream nobody reads
	 * pauses once its buffer fills, so the child can block on a full pipe.
	 */
	readonly stdout: AsyncIterable<Uint8Array<ArrayBuffer>> | null;
	/**
	 * The child's stderr, as `stdout`.
	 */
	readonly stderr: AsyncIterable<Uint8Array<ArrayBuffer>> | null;
	/**
	 * The child's stdin, or `null` unless `'pipe'`.
	 */
	readonly stdin: SpawnStdin | null;
	/**
	 * Sends `signal`, `SIGTERM` by default, to the child, or to its group when it leads
	 * one, once per call, so `SIGTERM` then `SIGKILL` works.
	 * @returns `false` when the child has already ended and no signal was sent
	 * @throws `TypeError` - for a `signal` that isn't an allowed name
	 */
	kill(signal?: SpawnSignal): boolean;
}

/**
 * The spawn host module's root: makes program handles and narrower roots.
 */
export interface Spawn {
	/**
	 * Resolves `name` and pins it for the handle's life.
	 * A bare name walks the host's `PATH`, skipping its `node_modules/.bin` entries,
	 * and a name containing `/` resolves against the project root.
	 * Options are read and checked before the name resolves.
	 * @throws `TypeError` - for a name that isn't a non-empty, well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `not_found`, `not_executable`, `not_granted`, the last also for `env`,
	 * `pass_env: 'all'`, or a `pass_env` glob on a narrowed root
	 */
	program(name: string, options?: SpawnProgramOptions): SpawnProgram;
	/**
	 * Like `program`, returning `null` when nothing is found.
	 * @returns the handle, or `null` on `not_found`
	 * @throws `TypeError` - as `program` does
	 * @throws `SpawnError` - `not_executable`, `not_granted`
	 */
	find(name: string, options?: SpawnProgramOptions): SpawnProgram | null;
	/**
	 * Resolves `name` beneath the directory of `dir`, an fs handle, and pins it for the handle's
	 * life, for a program a run builds outside the project.
	 * `name` resolves as `dir` resolves any path: an absolute name, a `..` above `dir`, an
	 * absolute symlink, or a relative one that climbs out of `dir` is refused, and a relative
	 * symlink that stays inside is followed. The pin, the script rules, and the environment are
	 * `program`'s, and `argv[0]` is the path the program was found at, absolute.
	 * Options are read and checked before the name resolves.
	 * @param dir - an fs handle from this copy of Gro, read-only or not
	 * @param name - a relative path beneath `dir`
	 * @throws `TypeError` - for a `dir` that isn't such a handle, a name that isn't a non-empty,
	 * well-formed string without NUL, or a malformed option
	 * @throws `SpawnError` - `not_found`; `not_executable`, also when resolving the name fails
	 * another way, like a directory on the way this user can't search, the `FsError` as `cause`;
	 * `not_granted` for a name leading outside `dir`, the `FsError` as `cause`, and for any call
	 * on a narrowed root, as a set of names can't grant a directory
	 */
	program_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram;
	/**
	 * Like `program_in`, returning `null` when nothing is found.
	 * A permission error is never read as nothing found.
	 * @param dir - an fs handle from this copy of Gro, read-only or not
	 * @param name - a relative path beneath `dir`
	 * @returns the handle, or `null` on `not_found`
	 * @throws `TypeError` - as `program_in` does
	 * @throws `SpawnError` - `not_executable`, `not_granted`
	 */
	find_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram | null;
	/**
	 * A root that resolves only `names`, each spelled as it will be requested.
	 * It can only shrink: a name this root doesn't allow throws rather than widens.
	 * The root it returns refuses `env`, `pass_env: 'all'`, and `pass_env` globs.
	 * @throws `TypeError` - for a name that isn't a non-empty, well-formed string without NUL
	 * @throws `SpawnError` - `not_granted`
	 */
	narrow(names: ReadonlyArray<string>): Spawn;
}

const check_call_options = (
	options: SpawnCallOptions | undefined
): Readonly<Record<string, unknown>> | null => {
	if (options === undefined) return null;
	if (typeof options !== 'object' || options === null || isArray(options)) {
		throw new TypeError('spawn call options are an object');
	}
	return options as Record<string, unknown>;
};

/**
 * Reads a `cwd` option's handle, once, for its path.
 * @throws `TypeError` - for anything but a handle this copy of `fs` made, checked through the
 * registry as `program_in` checks its `dir`
 */
const read_cwd = (raw: unknown): string => {
	if (raw === undefined) return PROJECT_ROOT;
	to_fs_handle_resolve(raw);
	// a registered handle is frozen, its `path` its own absolute real path
	return (raw as FsReadDir).path;
};

const to_argv = (args: ReadonlyArray<string>): Array<string> => {
	if (!isArray(args)) throw new TypeError('spawn args are an array of strings');
	const argv: Array<string> = [];
	const length = args.length;
	for (let i = 0; i < length; i++) {
		argv[argv.length] = check_text(args[i], 'a spawn argument');
	}
	return argv;
};

/**
 * Starts the program. The env is a null-prototype copy per call, since Node enumerates it
 * with `for in`, which would reach a polluted `Object.prototype.X`, and writes
 * `NODE_V8_COVERAGE` into the object it's given. The options are null-prototype too, on top
 * of Node's own null-prototype copy of them.
 */
const launch = (
	name: string,
	program: ResolvedProgram,
	env: Record<string, string>,
	argv: Array<string>,
	cwd: string,
	stdio: SpawnOptions['stdio'],
	group: boolean
): ChildProcess => {
	const { pin, run_path, argv0, script } = program;
	if (script !== null) check_run_path(name, run_path, pin, script);
	try {
		return node_spawn(
			run_path,
			argv,
			create_record<SpawnOptions>({
				argv0,
				cwd,
				detached: group,
				env: create_record<Record<string, string>>({ ...env }),
				shell: false,
				stdio
			})
		);
	} catch (error) {
		throw to_launch_error(name, run_path, error);
	}
};

/**
 * A call's options that start a child, read once into a null-prototype object.
 */
interface CallOptions {
	readonly cwd: string;
	readonly timeout_ms: number | null;
	readonly signal: AbortSignal | null;
}

const read_timeout_ms = (raw: unknown): number | null => {
	if (raw === undefined) return null;
	if (typeof raw !== 'number' || !isSafeInteger(raw) || raw <= 0 || raw > MAX_TIMEOUT_MS) {
		throw new TypeError('`timeout_ms` is a positive safe integer of at most 2147483647');
	}
	return raw;
};

const read_signal = (raw: unknown): AbortSignal | null => {
	if (raw === undefined) return null;
	if (!(raw instanceof AbortSignalClass)) throw new TypeError('`signal` is an `AbortSignal`');
	return raw;
};

const read_call_options = (raw: Readonly<Record<string, unknown>> | null): CallOptions =>
	create_record({
		cwd: read_cwd(read_own(raw, 'cwd')),
		timeout_ms: read_timeout_ms(read_own(raw, 'timeout_ms')),
		signal: read_signal(read_own(raw, 'signal'))
	});

/**
 * Listens for `signal`'s abort, surviving `stopImmediatePropagation`.
 * @throws `TypeError` - for a forged signal, one `instanceof` passes that can't take a listener
 */
const listen_for_abort = (signal: AbortSignal, listener: () => void): Disposable => {
	try {
		return addAbortListener(signal, listener);
	} catch (error) {
		throw new TypeError('`signal` is an `AbortSignal`', { cause: error });
	}
};

/**
 * Refuses a call whose signal already aborted, before anything starts.
 * @throws `SpawnError` - `launch_failed`
 */
const check_not_aborted = (name: string, pin: string, signal: AbortSignal | null): void => {
	if (signal?.aborted !== true) return;
	throw new SpawnError('launch_failed', name, {
		cause: new Error(`the signal aborted before ${name} at ${pin} started`, {
			cause: signal.reason
		})
	});
};

/**
 * Whether a child with these streams leads its own group. Any inherited stream keeps the child
 * in the terminal's session, where `/dev/tty` and Ctrl-C still reach it.
 */
const is_grouped = (stdio: ReadonlyArray<SpawnStdio>): boolean =>
	stdio[0] !== 'inherit' && stdio[1] !== 'inherit' && stdio[2] !== 'inherit';

/**
 * An output stream as a reader sees it. Holding the feed privately is what
 * keeps the stream itself out of reach.
 */
class NodeSpawnOutput implements AsyncIterable<Uint8Array<ArrayBuffer>> {
	readonly #feed: OutputFeed;

	constructor(key: symbol, feed: OutputFeed) {
		check_handle_key(key);
		this.#feed = feed;
	}

	[Symbol.asyncIterator](): AsyncIterator<Uint8Array<ArrayBuffer>> {
		this.#feed.claim();
		return freeze(new NodeSpawnOutputIterator(HANDLE_KEY, this.#feed));
	}
}

class NodeSpawnOutputIterator implements AsyncIterator<Uint8Array<ArrayBuffer>> {
	readonly #feed: OutputFeed;

	constructor(key: symbol, feed: OutputFeed) {
		check_handle_key(key);
		this.#feed = feed;
	}

	async next(): Promise<IteratorResult<Uint8Array<ArrayBuffer>>> {
		const entry = await this.#feed.next();
		return to_chunk_result(entry === null ? null : entry.chunk);
	}

	// reached by leaving a `for await` early
	return(): Promise<IteratorResult<Uint8Array<ArrayBuffer>>> {
		this.#feed.discard();
		return Promise.resolve(to_chunk_result(null));
	}

	// as an async generator thrown into where nothing catches: the rest dropped, `error` rejected
	throw(error?: unknown): Promise<IteratorResult<Uint8Array<ArrayBuffer>>> {
		this.#feed.discard();
		// eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- the caller's, any value
		return Promise.reject(error);
	}
}

class NodeSpawnStdin implements SpawnStdin {
	readonly #stream: Writable;

	constructor(key: symbol, stream: Writable) {
		check_handle_key(key);
		this.#stream = stream;
	}

	write(data: string | Uint8Array): Promise<boolean> {
		const stream = this.#stream;
		return new Promise((resolve, reject) => {
			if (typeof data === 'string') {
				if (!data.isWellFormed()) {
					reject(new TypeError("stdin data isn't well-formed Unicode"));
					return;
				}
			} else if (!isUint8Array(data)) {
				reject(new TypeError('stdin data is a string or a `Uint8Array`'));
				return;
			} else if (is_detached_view(data)) {
				reject(new TypeError(DETACHED));
				return;
			}
			// a write after `close` would destroy the stream, dropping what earlier writes left queued
			if (stream.writableEnded || stream.destroyed) {
				resolve(false);
				return;
			}
			const chunk = typeof data === 'string' ? data : copy_stdin_view(data);
			// the callback gets the error or none, and fires on a destroyed stream too
			stream.write(chunk, (error) => {
				resolve(error === null || error === undefined);
			});
		});
	}

	close(): Promise<void> {
		const stream = this.#stream;
		return new Promise((resolve) => {
			if (stream.destroyed || stream.writableFinished) {
				resolve();
				return;
			}
			stream.end(() => {
				resolve();
			});
		});
	}
}

class NodeSpawnChild implements SpawnChild {
	readonly pid: number;
	readonly closed: Promise<SpawnResult>;
	readonly stdout: AsyncIterable<Uint8Array<ArrayBuffer>> | null;
	readonly stderr: AsyncIterable<Uint8Array<ArrayBuffer>> | null;
	readonly stdin: SpawnStdin | null;
	readonly #watch: ChildWatch;

	constructor(
		key: symbol,
		watch: ChildWatch,
		stdout: OutputFeed | null,
		stderr: OutputFeed | null
	) {
		check_handle_key(key);
		this.#watch = watch;
		this.pid = watch.child.pid!;
		this.closed = freeze(watch.closed);
		this.stdout = stdout === null ? null : freeze(new NodeSpawnOutput(HANDLE_KEY, stdout));
		this.stderr = stderr === null ? null : freeze(new NodeSpawnOutput(HANDLE_KEY, stderr));
		const { stdin } = watch.child;
		this.stdin = stdin === null ? null : freeze(new NodeSpawnStdin(HANDLE_KEY, stdin));
	}

	kill(signal: SpawnSignal = 'SIGTERM'): boolean {
		const watch = this.#watch;
		return watch.send(check_signal(signal));
	}

	async [Symbol.asyncDispose](): Promise<void> {
		const watch = this.#watch;
		watch.stop(null);
		await watch.closed;
	}
}

const SIGNAL_NAMES: Readonly<Record<string, true | undefined>> = freeze(
	create_record<Record<string, true>>({
		SIGTERM: true,
		SIGKILL: true,
		SIGINT: true,
		SIGHUP: true,
		SIGQUIT: true,
		SIGUSR1: true,
		SIGUSR2: true
	})
);

const check_signal = (signal: unknown): NodeJS.Signals => {
	if (typeof signal !== 'string' || SIGNAL_NAMES[signal] !== true) {
		throw new TypeError('a signal is one of the `SpawnSignal` names');
	}
	return signal as NodeJS.Signals;
};

/**
 * A captured call's options, read once into a null-prototype object.
 */
const read_out_options = (
	options: SpawnOutOptions | undefined
): CallOptions & { max_bytes: number; stdin: 'inherit' | 'ignore' | Uint8Array } => {
	const raw = check_call_options(options);
	return create_record({
		...read_call_options(raw),
		max_bytes: read_max_bytes(read_own(raw, 'max_bytes')),
		stdin: read_out_stdin(read_own(raw, 'stdin'))
	});
};

const read_max_bytes = (raw: unknown): number => {
	if (raw === undefined) return DEFAULT_MAX_BYTES;
	if (typeof raw !== 'number' || !isSafeInteger(raw) || raw < 0) {
		throw new TypeError('`max_bytes` is a non-negative safe integer');
	}
	return raw;
};

const read_out_stdin = (raw: unknown): 'inherit' | 'ignore' | Uint8Array => {
	if (raw === undefined) return 'ignore';
	if (raw === 'inherit' || raw === 'ignore') return raw;
	if (isUint8Array(raw)) {
		if (is_detached_view(raw)) throw new TypeError(DETACHED);
		return copy_stdin_view(raw);
	}
	throw new TypeError("`stdin` is 'inherit', 'ignore', or a `Uint8Array`");
};

/**
 * A `stdio` option, read once: one value for all three streams, or the three in order.
 */
const read_stdio = (raw: unknown): [SpawnStdio, SpawnStdio, SpawnStdio] => {
	if (raw === undefined) return ['inherit', 'inherit', 'inherit'];
	if (typeof raw === 'string') {
		const stdio = check_stdio(raw);
		return [stdio, stdio, stdio];
	}
	if (!isArray(raw) || raw.length !== 3) {
		throw new TypeError("`stdio` is 'inherit', 'pipe', 'ignore', or three of them");
	}
	return [check_stdio(raw[0]), check_stdio(raw[1]), check_stdio(raw[2])];
};

const check_stdio = (raw: unknown): SpawnStdio => {
	if (raw !== 'inherit' && raw !== 'pipe' && raw !== 'ignore') {
		throw new TypeError("a `stdio` value is 'inherit', 'pipe', or 'ignore'");
	}
	return raw;
};

/**
 * Launches a child and watches it, its timeout and abort armed, tracked by the exit hook.
 */
const launch_watched = (
	name: string,
	program: ResolvedProgram,
	env: Record<string, string>,
	argv: Array<string>,
	call: CallOptions,
	stdio: SpawnOptions['stdio'],
	group: boolean
): ChildWatch => {
	const { pin } = program;
	check_not_aborted(name, pin, call.signal);
	// listens before launch, so a forged signal that throws here leaves no child nobody holds
	let watch: ChildWatch | null = null;
	const abort_listener =
		call.signal === null
			? null
			: listen_for_abort(call.signal, () => {
					watch?.stop('aborted');
				});
	let child: ChildProcess;
	take_hooks(group);
	try {
		child = launch(name, program, env, argv, call.cwd, stdio, group);
	} catch (error) {
		release_hooks(group);
		dispose_abort_listener(abort_listener);
		throw error;
	}
	watch = new ChildWatch(name, pin, child, group);
	if (child.pid === undefined) {
		release_hooks(group);
		dispose_abort_listener(abort_listener);
	} else {
		track_child(watch);
		watch.arm(call.timeout_ms, abort_listener);
	}
	return watch;
};

class NodeSpawnProgram implements SpawnProgram {
	readonly name: string;
	readonly path: string;
	readonly #program: ResolvedProgram;
	readonly #env: Record<string, string>;

	constructor(key: symbol, name: string, program: ResolvedProgram, env: Record<string, string>) {
		check_handle_key(key);
		this.name = name;
		this.path = program.pin;
		this.#program = program;
		this.#env = env;
	}

	async run(args: ReadonlyArray<string>, options?: SpawnCallOptions): Promise<SpawnResult> {
		const argv = to_argv(args);
		const call = read_call_options(check_call_options(options));
		const watch = launch_watched(this.name, this.#program, this.#env, argv, call, 'inherit', false);
		await watch.started;
		return watch.closed;
	}

	async out(args: ReadonlyArray<string>, options?: SpawnOutOptions): Promise<SpawnOutput> {
		return this.#capture(args, options, to_captured_text);
	}

	async out_bytes(
		args: ReadonlyArray<string>,
		options?: SpawnOutOptions
	): Promise<SpawnOutputBytes> {
		return this.#capture(args, options, to_captured_bytes);
	}

	async #capture<TOutput>(
		args: ReadonlyArray<string>,
		options: SpawnOutOptions | undefined,
		to_output: (capture: Capture) => TOutput
	): Promise<
		SpawnResult & {
			readonly stdout: TOutput;
			readonly stderr: TOutput;
			readonly truncated: boolean;
		}
	> {
		const argv = to_argv(args);
		const call = read_out_options(options);
		const { max_bytes, stdin: stdin_option } = call;
		const stdio: Array<SpawnStdio> = [
			typeof stdin_option === 'string' ? stdin_option : 'pipe',
			'pipe',
			'pipe'
		];
		const watch = launch_watched(
			this.name,
			this.#program,
			this.#env,
			argv,
			call,
			stdio,
			is_grouped(stdio)
		);
		const { child } = watch;
		const stdout = create_capture();
		const stderr = create_capture();
		let capped = false;
		let failure = null as { readonly error: unknown } | null;
		const collect = (capture: Capture) => (chunk: Uint8Array) => {
			if (capped) return;
			try {
				if (!add_chunk(capture, chunk, max_bytes)) return;
			} catch (error) {
				// a stream event would make this uncaught, so it's held for the caller
				failure = create_record({ error });
			}
			capped = true;
			watch.kill_for_cap();
		};
		child.stdout?.on('data', collect(stdout));
		child.stderr?.on('data', collect(stderr));
		await watch.started;
		// not awaited: libuv writes as the pipe drains, while the listeners above read the output,
		// and the stream's error listener takes the EPIPE of a child that stopped reading
		if (typeof stdin_option !== 'string') child.stdin!.end(stdin_option);
		const result = await watch.closed;
		if (failure !== null) throw failure.error;
		return freeze(
			create_record({
				...result,
				stdout: to_output(stdout),
				stderr: to_output(stderr),
				truncated: capped || watch.drain_cut
			})
		);
	}

	async start(args: ReadonlyArray<string>, options?: SpawnStartOptions): Promise<SpawnChild> {
		const argv = to_argv(args);
		const raw = check_call_options(options);
		const call = read_call_options(raw);
		const stdio = read_stdio(read_own(raw, 'stdio'));
		const watch = launch_watched(
			this.name,
			this.#program,
			this.#env,
			argv,
			call,
			stdio,
			is_grouped(stdio)
		);
		// a launch that failed has no pid, and for `EMFILE` and `ENFILE` no streams, so this rejects
		if (watch.child.pid === undefined) await watch.started;
		const { stdout, stderr } = watch.child;
		const stdout_feed = stdout === null ? null : new OutputFeed(stdout);
		const stderr_feed = stderr === null ? null : new OutputFeed(stderr);
		if (stdout_feed !== null) watch.feeds[watch.feeds.length] = stdout_feed;
		if (stderr_feed !== null) watch.feeds[watch.feeds.length] = stderr_feed;
		await watch.started;
		return freeze(new NodeSpawnChild(HANDLE_KEY, watch, stdout_feed, stderr_feed));
	}
}

/**
 * Makes the handle for `raw_name`, options read and checked before the name resolves.
 * @returns the handle, or `null` on `not_found`
 */
const to_program = (
	allowed: Allowed | null,
	raw_name: string,
	raw_options: SpawnProgramOptions | undefined
): SpawnProgram | null => {
	const name = check_name(raw_name);
	const options = read_program_options(raw_options);
	check_narrowed_options(allowed, name, options);
	const resolved = resolve_program(allowed, name);
	if (resolved === null) return null;
	return freeze(new NodeSpawnProgram(HANDLE_KEY, name, resolved, to_program_env(options)));
};

/**
 * Makes the handle for `raw_name` beneath `dir`, the handle and options checked before the
 * name resolves.
 * @returns the handle, or `null` on `not_found`
 */
const to_program_in = (
	allowed: Allowed | null,
	resolve: FsHandleResolve,
	raw_name: string,
	raw_options: SpawnProgramOptions | undefined
): SpawnProgram | null => {
	const name = check_name(raw_name);
	const options = read_program_options(raw_options);
	if (allowed !== null) {
		throw new SpawnError('not_granted', name, {
			cause: new Error(
				`a narrowed spawn can't run ${name} beneath a directory: build the program at the root`
			)
		});
	}
	const resolved = resolve_program_in(resolve, name);
	if (resolved === null) return null;
	return freeze(new NodeSpawnProgram(HANDLE_KEY, name, resolved, to_program_env(options)));
};

class NodeSpawn implements Spawn {
	readonly #allowed: Allowed | null;

	constructor(key: symbol, allowed: Allowed | null) {
		check_handle_key(key);
		this.#allowed = allowed;
	}

	program(name: string, options?: SpawnProgramOptions): SpawnProgram {
		const program = to_program(this.#allowed, name, options);
		if (program === null) {
			throw new SpawnError('not_found', name, { cause: new Error(`no program ${name}`) });
		}
		return program;
	}

	find(name: string, options?: SpawnProgramOptions): SpawnProgram | null {
		return to_program(this.#allowed, name, options);
	}

	program_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram {
		const program = to_program_in(this.#allowed, to_fs_handle_resolve(dir), name, options);
		if (program === null) {
			throw new SpawnError('not_found', name, {
				cause: new Error(`no program ${name} beneath ${dir.path}`)
			});
		}
		return program;
	}

	find_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram | null {
		return to_program_in(this.#allowed, to_fs_handle_resolve(dir), name, options);
	}

	narrow(names: ReadonlyArray<string>): Spawn {
		const parent = this.#allowed;
		if (!isArray(names)) throw new TypeError('spawn.narrow takes an array of names');
		const allowed = create_record<Record<string, true>>({});
		const length = names.length;
		for (let i = 0; i < length; i++) {
			const name = check_name(names[i]);
			if (parent !== null && parent[name] !== true) {
				throw new SpawnError('not_granted', name, {
					cause: new Error(`${name} isn't in this spawn's set, and narrow only shrinks`)
				});
			}
			allowed[name] = true;
		}
		return freeze(new NodeSpawn(HANDLE_KEY, freeze(allowed)));
	}
}

// frozen, so one holder of a handle can't patch the ops another holder calls, and null-prototype,
// so a polluted `Object.prototype.then` can't make `await` adopt a forged value
for (const handle_class of [
	NodeSpawn,
	NodeSpawnProgram,
	NodeSpawnChild,
	NodeSpawnStdin,
	NodeSpawnOutput,
	NodeSpawnOutputIterator
]) {
	setPrototypeOf(handle_class.prototype, null);
	freeze_methods(handle_class.prototype);
	freeze(handle_class);
}

/**
 * The spawn host module's root handle. Import it where authority enters
 * (a task, a script, an entry module) and hand a narrower `spawn.narrow(...)`
 * or a single `SpawnProgram` down.
 */
export const spawn: Spawn = freeze(new NodeSpawn(HANDLE_KEY, null));
