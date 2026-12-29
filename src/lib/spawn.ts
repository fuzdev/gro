/**
 * The spawn host module: starting programs through handles pinned to one executable.
 *
 * `spawn.program(name)` resolves a name once, synchronously, to a `SpawnProgram`, the capability to
 * run that one executable. It bounds which binary runs, not what the binary's arguments make it do.
 * A call takes an array of arguments, never a shell string. A non-zero exit, a timeout, and an abort
 * are results. A `SpawnError` (`spawn_error.ts`) says a program couldn't be found or started.
 *
 * What a handle pins:
 *
 * - Only a file whose first bytes are `#!` or the platform's native magic, ELF or on macOS Mach-O,
 *   since on Linux `execvp`, which Node starts children with, hands any other file the kernel won't
 *   run to `/bin/sh`. A file this user can execute but not read passes as native. If it's a script,
 *   each call fails when its interpreter can't open it, with a result and not a `SpawnError`.
 * - A native binary is pinned at its real path, so a later change to `PATH` or to a symlink doesn't
 *   change what runs.
 * - A `#!` script runs at the path it was found at, symlinks included, since its interpreter is given
 *   that path as `$0`, which some scripts dispatch on. A call is `launch_failed` once that path leads
 *   to another file.
 * - The interpreter a `#!` line names isn't pinned: the kernel finds it at each launch.
 * - On gro, a script named as `node_modules/.bin/<name>` runs at its real path, under a `node` pinned
 *   with it, and is `not_executable` when its first line isn't for `/usr/bin/env node`.
 *
 * How a child ends:
 *
 * - A child that inherits no stream leads a process group of its own, which a stop, a `kill`, and the
 *   capture cap signal whole. One that inherits a stream stays in the terminal's group, where
 *   `/dev/tty` prompts and Ctrl-C reach it, and is signaled by pid alone, so what it started can
 *   outlive it.
 * - A call settles once the child has exited and its pipes have closed. When one is still open two
 *   seconds after the exit, the child's group is killed, if it leads one, and the call settles
 *   anyway. Otherwise what the child left behind runs on, unless its group was signaled first, by a
 *   stop, a `kill`, or the cap.
 * - A child still running when the host exits is killed. A `SIGINT`, `SIGTERM`, or `SIGHUP` that ends
 *   the host kills the groups first, and a `SIGTERM` is passed on to the other children. On Node,
 *   another listener on the signal decides what happens instead. A host that ends by `SIGKILL` or
 *   `SIGQUIT` can leave children running, and on Node one ended by a `SIGINT` or `SIGHUP` sent to it
 *   alone leaves those that inherit a stream.
 *
 * An option counts only as an own property of its options object: an inherited one is ignored.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here a narrowed `spawn` is a guardrail against mistakes, not a boundary, since any module can
 * import `node:child_process`. The rest is in `src/docs/spawn.md`.
 *
 * @module
 */

import * as node_child_process from 'node:child_process';
import * as node_util from 'node:util';
import type { ChildProcess, SpawnOptions } from 'node:child_process';
import type { Writable } from 'node:stream';

import type { FsReadDir } from './fs.ts';
import { create_child_net } from './internal/net_handles.ts';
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
import { dispose_abort_listener, listen_for_abort } from './internal/abort_listener.ts';
import {
	ChildWatch,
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
import type { Net } from './net.ts';
import { SpawnError } from './spawn_error.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const { spawn: node_spawn } = node_child_process;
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
 * The longest `timeout_ms`, since `setTimeout` fires a longer delay at once.
 */
const MAX_TIMEOUT_MS = 2147483647;

/**
 * The key only this module holds, so a handle's `constructor` can't make another handle.
 */
const HANDLE_KEY = Symbol('spawn handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) {
		throw new TypeError('spawn handles come from `spawn` and other handles, not a constructor');
	}
};

/**
 * How a program's environment is built, fixed when its handle is made.
 *
 * Unless `pass_env` is `'all'`, it starts from the base set: `PATH`, `HOME`, `TMPDIR`, and `TERM`
 * when the host has them, `LC_ALL=C`, and the host's own `NO_COLOR` and `FORCE_COLOR`. The variables
 * `pass_env` names are added, then the values of `env`. Under a command of Gro's on gro, each launch
 * then points `TMPDIR`, `TMP` and `TEMP` where it has them, and the XDG data, cache, and state directories into
 * a temporary directory of the child's own, whatever these options gave.
 */
export interface SpawnProgramOptions {
	/**
	 * Host variables to pass by name, beyond the base set (`SpawnProgramOptions`): a name or a
	 * `PREFIX_*` glob. One the host doesn't have is skipped.
	 * `'all'` passes the host's whole environment in place of the base set, so `LC_ALL` isn't set to
	 * `C`. It's as strong as `-A`: use it only where a person chose it.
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
	 * Explicit values, the last word over the base set and `pass_env`. A narrowed root refuses them.
	 */
	env?: Readonly<Record<string, string>>;
}

export interface SpawnCallOptions {
	/**
	 * The working directory, a handle rather than a path. Defaults to the project root.
	 * A handle this copy of `fs` made, else a `TypeError`.
	 */
	cwd?: FsReadDir;
	/**
	 * Stops the child this many milliseconds after it starts, `SIGTERM` then `SIGKILL` after a
	 * grace period. The call's result is then of kind `timed_out`.
	 * It no longer applies once the child exits, so a call waiting for a pipe that another process
	 * holds can settle later than this, and not as `timed_out`.
	 * A positive safe integer of at most `2147483647`.
	 */
	timeout_ms?: number;
	/**
	 * Stops the child when it aborts, as `timeout_ms` does, its result of kind `aborted`.
	 * A signal that had aborted before the call starts nothing: the call throws `SpawnError`.
	 * Not built on gro yet, where a call given one rejects.
	 */
	signal?: AbortSignal;
}

/**
 * One stream of a started child: `'inherit'` shares the host's, `'pipe'` connects it
 * to the `SpawnChild`, and `'ignore'` is `/dev/null`.
 */
export type SpawnStdio = 'inherit' | 'pipe' | 'ignore';

export interface SpawnStartOptions extends SpawnCallOptions {
	/**
	 * Each of stdin, stdout, and stderr, one value for all or the three in order. Defaults to `'inherit'`.
	 * A child with nothing inherited is the leader of its own process group.
	 */
	stdio?: SpawnStdio | readonly [SpawnStdio, SpawnStdio, SpawnStdio];
}

export interface SpawnOutOptions extends SpawnCallOptions {
	/**
	 * The most bytes kept of each of stdout and stderr, a non-negative safe integer.
	 * Past it the child is killed and the result is `truncated`. Defaults to 64 MiB.
	 */
	max_bytes?: number;
	/**
	 * The child's stdin. `'ignore'`, the default, is `/dev/null`, and the child leads its own
	 * process group, on Node in a new session with no terminal, so a stop and the cap reach what it
	 * left behind. `'inherit'` shares the host's and keeps the child in the terminal's session,
	 * as for any child with an inherited stream, so a command that may prompt (ssh, a credential
	 * helper, a pinentry) still reaches `/dev/tty`. Such a child is stopped and capped by pid
	 * alone, so a process it started can outlive the call.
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
 *
 * On Node, a child killed by a real-time signal is `exited` with code 0.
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
 * `truncated` is `true` when output passed `max_bytes` and the child was killed with `SIGKILL`, or
 * when a process it left running still held a pipe two seconds after it exited, so output may be
 * missing from the end. `kind` still says how the child itself ended.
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
 * One executable, pinned when the handle is made.
 */
export interface SpawnProgram {
	/**
	 * The name the program was granted. A bare name is also its `argv[0]`,
	 * a name containing `/` passes its project-absolute path instead,
	 * and a name from `program_in` the absolute path it was found at beneath its handle.
	 * A `#!` script doesn't see its `argv[0]`, which the kernel drops.
	 */
	readonly name: string;
	/**
	 * The pinned executable's real path, for display.
	 */
	readonly path: string;
	/**
	 * Runs the program with stdio inherited, resolving when it ends.
	 * A non-zero exit is a result, not an error.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`
	 */
	run(args: ReadonlyArray<string>, options?: SpawnCallOptions): Promise<SpawnResult>;
	/**
	 * Runs the program, capturing stdout and stderr as UTF-8 text, with stdin from `/dev/null`
	 * unless `stdin` gives data to send or says `'inherit'`. Output past `max_bytes`
	 * on either stream kills the child and the result is `truncated`.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`
	 * @throws `RangeError` - when memory for a stream can't be allocated, a child still running
	 * killed first, or when a stream is longer than a string holds, about 512 MiB, which can count its
	 * bytes rather than its characters
	 */
	out(args: ReadonlyArray<string>, options?: SpawnOutOptions): Promise<SpawnOutput>;
	/**
	 * Captures as `out` does, with the same options, `stdin` data included, keeping stdout and
	 * stderr as bytes, for output that isn't text, like a git blob.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`
	 * @throws `RangeError` - when memory for a stream can't be allocated, a child still running
	 * killed first
	 */
	out_bytes(args: ReadonlyArray<string>, options?: SpawnOutOptions): Promise<SpawnOutputBytes>;
	/**
	 * Starts the program and resolves once it's running, its stdio inherited by default.
	 * @param args - the arguments after `argv[0]`
	 * @throws `TypeError` - for an argument that isn't a well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `launch_failed`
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
	 * Writes `data`, a string as UTF-8, resolving `true` once it's accepted, which doesn't mean the
	 * child has read it.
	 * @returns `false` when the child closed its stdin or ended before all of it was accepted, or
	 * after `close`
	 * @throws `TypeError` - for data that's neither a well-formed string nor a `Uint8Array`, or a
	 * view of a detached buffer; a view a resize left out of its buffer's bounds writes nothing
	 */
	write(data: string | Uint8Array): Promise<boolean>;
	/**
	 * Ends the stream, resolving once it's flushed, or once the child has closed its stdin or ended
	 * with some of it unread. Closing twice is harmless.
	 */
	close(): Promise<void>;
}

/**
 * A running child. Awaiting it does nothing, as it has no `then`.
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
	 * Resolves when the child has ended and its pipes closed, or two seconds after it exited if a
	 * pipe is still open. Never rejects.
	 */
	readonly closed: Promise<SpawnResult>;
	/**
	 * The child's stdout, or `null` unless `'pipe'`.
	 *
	 * Start to iterate it before awaiting `closed`. Until then about 1 MiB is buffered, and a child
	 * that writes more can block on a full pipe. If it exits instead, whatever isn't buffered is
	 * dropped two seconds later, and the iteration ends with no error.
	 *
	 * Iterating is once only: a second iteration throws `TypeError`, and leaving the loop early, or
	 * the iterator's `throw`, discards the rest, the child still running. Chunks are plain
	 * `Uint8Array` copies. On gro, a chunk that can't be allocated rejects its `next()` with
	 * `RangeError` and ends the stream, the rest discarded as when the loop is left early.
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
	 * HTTP to a server the child runs: a `Net` of `localhost`, `127.0.0.1`, and `[::1]` on every port,
	 * and of no other host, by a redirect either. It speaks `http:` only.
	 *
	 * It reaches whatever listens on that loopback, not the child alone. On gro in the run's box
	 * that's this run's programs. Under `-A`, and on Node, it's every server on the machine.
	 *
	 * It waits for no server, so have the child print its port once it listens, and watch `closed`
	 * for one that ends first.
	 *
	 * On gro `localhost` is `127.0.0.1`, then `[::1]`, a request has no `User-Agent` unless `headers`
	 * gives one, and where the box could take no network of its own, every fetch rejects with a
	 * `TypeError` whose `cause` says so.
	 */
	readonly net: Net;
	/**
	 * Sends `signal`, `SIGTERM` by default, to the child, or to its group when it leads
	 * one, once per call, so `SIGTERM` then `SIGKILL` works.
	 * @returns `false` once the child is known to have exited, sending nothing, else `true`, which
	 * doesn't say the signal arrived: the OS can refuse it, as for a child running as another user,
	 * or the child can have just exited
	 * @throws `TypeError` - for a `signal` that isn't an allowed name
	 */
	kill(signal?: SpawnSignal): boolean;
}

/**
 * The spawn host module's root: makes program handles and narrower roots.
 */
export interface Spawn {
	/**
	 * Resolves `name` and pins it for the handle's life. The children it starts get only a small
	 * base environment unless `options` adds to it (`SpawnProgramOptions`).
	 *
	 * A bare name is the first regular executable on the host's `PATH`, its absolute entries only.
	 * An entry spelled as a `node_modules/.bin` directory is skipped, so a dependency's bin in one
	 * can't shadow `git`.
	 *
	 * A name containing `/` resolves against the project root, and is `not_granted` when it's absolute
	 * or climbs above the root through `..`. Only its text is checked, so a symlink beneath the
	 * project is followed wherever it leads. A directory on the way that this user can't search reads
	 * as nothing found.
	 * @throws `TypeError` - for a name that isn't a non-empty, well-formed string without NUL,
	 * or a malformed option
	 * @throws `SpawnError` - `not_found`, `not_executable`, `not_granted`
	 */
	program(name: string, options?: SpawnProgramOptions): SpawnProgram;
	/**
	 * Like `program`, returning `null` when nothing is found.
	 * @throws `TypeError` - as `program` does
	 * @throws `SpawnError` - `not_executable`, `not_granted`
	 */
	find(name: string, options?: SpawnProgramOptions): SpawnProgram | null;
	/**
	 * Resolves `name` beneath the directory of `dir`, an fs handle, and pins it for the handle's
	 * life, for a program a run builds outside the project.
	 * `name` resolves as `dir` resolves any path: an absolute name, a `..` above `dir`, an
	 * absolute symlink, or a relative one that climbs out of `dir` is refused, and a relative
	 * symlink that stays inside is followed.
	 * @param dir - an fs handle from this copy of Gro, read-only or not
	 * @param name - a relative path beneath `dir`
	 * @throws `TypeError` - for a `dir` that isn't such a handle, a name that isn't a non-empty,
	 * well-formed string without NUL, or a malformed option
	 * @throws `SpawnError` - `not_found`; `not_executable`, also when resolving the name fails
	 * another way, like a directory on the way this user can't search; `not_granted` for a name
	 * leading outside `dir`, and for any call on a narrowed root, as a set of names can't grant a
	 * directory
	 */
	program_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram;
	/**
	 * Like `program_in`, returning `null` when nothing is found.
	 * A permission error is never read as nothing found.
	 * @param dir - an fs handle from this copy of Gro, read-only or not
	 * @param name - a relative path beneath `dir`
	 * @throws `TypeError` - as `program_in` does
	 * @throws `SpawnError` - `not_executable`, `not_granted`
	 */
	find_in(dir: FsReadDir, name: string, options?: SpawnProgramOptions): SpawnProgram | null;
	/**
	 * A root that resolves only `names`, each spelled as it will be requested. Any other name is
	 * `not_granted`, from `find` too.
	 * It can only shrink: a name this root doesn't allow throws rather than widens.
	 *
	 * The root it returns refuses, `not_granted`, `program_in` and `find_in`, `env`, which can turn a
	 * named program into arbitrary execution (`LD_PRELOAD`), and `pass_env: 'all'` and globs, which
	 * can take the whole environment. To hand down a program with any of those, make it at the root
	 * and pass the `SpawnProgram`, or for a directory a function,
	 * `(name) => spawn.program_in(dir, name)`.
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
		throw to_launch_error(name, run_path, cwd, error);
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
	readonly net: Net;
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
		this.net = create_child_net();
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
	check_not_aborted(name, program.pin, call.signal);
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
	watch = new ChildWatch(name, program.run_path, call.cwd, child, group);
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
