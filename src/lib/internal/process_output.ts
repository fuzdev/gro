/**
 * The Node implementation of an output stream handle, shared by the stdout and stderr host
 * modules, each making its own handle once when it loads.
 *
 * Node-only. Handles and their prototype are frozen, null-prototype so none is thenable even with
 * a polluted `Object.prototype.then`, and constructing one takes a key only this module holds.
 * Read on any other object `is_terminal` and `colors` throw `TypeError`, and `write` rejects with
 * it, private fields being the only state.
 *
 * `colors` follows the rule gro's console decides color by, a private copy of it here
 * (`to_color_env`), the variables read once when this module loads and the descriptor asked on each
 * read, only when the variables leave the decision to it.
 *
 * @module
 */

import * as node_tty from 'node:tty';
import * as node_util from 'node:util';

import { StdioError } from '../stdio_error.ts';
import { freeze_methods } from './records.ts';
import type { ProcessOutput } from '../stdout.ts';

const host_process = globalThis.process;
const { isatty } = node_tty;
const { isUint8Array } = node_util.types;
const { freeze, setPrototypeOf } = Object;
const Uint8ArrayClass = Uint8Array;
const set_immediate = setImmediate;

// the key only this module holds, so a handle's `constructor` can't make another handle
const HANDLE_KEY = Symbol('output handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) {
		throw new TypeError('output handles come from `stdout` and `stderr`, not a constructor');
	}
};

/**
 * The environment's verdict on color, before any stream is asked: on or off whatever the stream
 * is, or on only when the stream is a terminal.
 */
export type ColorEnv = 'on' | 'off' | 'terminal';

/**
 * The variables `to_color_env` reads, each `undefined` when unset.
 */
export interface ColorEnvVars {
	FORCE_COLOR?: string | undefined;
	NO_COLOR?: string | undefined;
	NODE_DISABLE_COLORS?: string | undefined;
	CLAUDECODE?: string | undefined;
	TERM?: string | undefined;
}

/**
 * The `FORCE_COLOR` values that turn color on, as in Node's `node:tty`; any other value turns it
 * off.
 */
const FORCE_COLOR_ON: ReadonlyArray<string> = ['', '1', '2', '3', 'true'];

/**
 * Decides `ColorEnv` from `vars` by the rule gro's console decides by, in order: `FORCE_COLOR`
 * set, empty included, turns color on for `''`, `'1'`, `'2'`, `'3'`, or `'true'` and off for any
 * other value; else `NO_COLOR`, `NODE_DISABLE_COLORS`, or `CLAUDECODE` set non-empty, or `TERM` of
 * `dumb`, turns it off; else it's left to the stream. `CLICOLOR`, `CLICOLOR_FORCE`, and
 * `COLORTERM` aren't read.
 */
export const to_color_env = (vars: ColorEnvVars): ColorEnv => {
	const force = vars.FORCE_COLOR;
	if (force !== undefined) return FORCE_COLOR_ON.includes(force) ? 'on' : 'off';
	if (vars.NO_COLOR || vars.NODE_DISABLE_COLORS || vars.CLAUDECODE || vars.TERM === 'dumb') {
		return 'off';
	}
	return 'terminal';
};

/**
 * Whether a stream is colored under `color_env`, asking `is_terminal` only when the environment
 * leaves it to the stream.
 */
export const resolve_color_env = (color_env: ColorEnv, is_terminal: () => boolean): boolean =>
	color_env === 'on' || (color_env === 'terminal' && is_terminal());

const { env: process_env } = host_process;

/**
 * The process environment's verdict, read once when the module loads.
 */
const PROCESS_COLOR_ENV: ColorEnv = to_color_env({
	FORCE_COLOR: process_env.FORCE_COLOR,
	NO_COLOR: process_env.NO_COLOR,
	NODE_DISABLE_COLORS: process_env.NODE_DISABLE_COLORS,
	CLAUDECODE: process_env.CLAUDECODE,
	TERM: process_env.TERM
});

const DETACHED = "stdio can't write a view of a detached buffer";

/**
 * `data` as the chunk a write sends, or a `TypeError`. A view with no bytes is a `TypeError` when
 * its buffer is detached, and otherwise an empty chunk, one a resize left out of its buffer's
 * bounds among them, as the runtime reads both.
 */
const to_data_chunk = (data: unknown): string | Uint8Array => {
	if (typeof data === 'string') {
		if (!data.isWellFormed()) throw new TypeError("stdio data isn't well-formed Unicode");
		return data;
	}
	if (!isUint8Array(data)) throw new TypeError('stdio data is a string or a `Uint8Array`');
	if (data.byteLength === 0) {
		if ((data.buffer as ArrayBuffer).detached) throw new TypeError(DETACHED);
		return new Uint8ArrayClass(0);
	}
	// a copy, as Node holds what it can't write yet and a caller may reuse the buffer
	return new Uint8ArrayClass(data);
};

const ignore_error = (): void => {
	// each write's callback reports its own failure, so its `'error'` event has nothing to add
};

/**
 * Whether a write failed because the reader went away, the case a `false` result is for.
 * Node leaves `process.stdout` undestroyed after `EPIPE`, every later write erroring the same way.
 */
const is_reader_gone = (error: Error): boolean => {
	const { code } = error as { code?: unknown };
	return (
		code === 'EPIPE' ||
		code === 'ECONNRESET' ||
		code === 'ERR_STREAM_DESTROYED' ||
		code === 'ERR_STREAM_WRITE_AFTER_END'
	);
};

class NodeProcessOutput implements ProcessOutput {
	readonly #target: 'stdout' | 'stderr';
	readonly #fd: number;
	readonly #color_env: ColorEnv;
	#stream: NodeJS.WriteStream | null = null;

	constructor(key: symbol, target: 'stdout' | 'stderr', fd: number, color_env: ColorEnv) {
		check_handle_key(key);
		this.#target = target;
		this.#fd = fd;
		this.#color_env = color_env;
	}

	get is_terminal(): boolean {
		return isatty(this.#fd);
	}

	get colors(): boolean {
		return resolve_color_env(this.#color_env, () => isatty(this.#fd));
	}

	/**
	 * The Node stream, made on first use since reading the global creates it.
	 */
	#writable(): NodeJS.WriteStream {
		return (this.#stream ??= host_process[this.#target]);
	}

	write(data: string | Uint8Array): Promise<boolean> {
		// everything in the executor, so a bad receiver or bad data rejects rather than throws
		return new Promise((resolve, reject) => {
			const target = this.#target;
			const chunk = to_data_chunk(data);
			const stream = this.#writable();
			stream.write(chunk, (error) => {
				if (error === null || error === undefined) {
					resolve(true);
					return;
				}
				// the failure is also emitted as `'error'`, which throws with no listener; a one-shot
				// listener only for this one, as Node's `Console` does, so another writer's still throws
				if (stream.listenerCount('error') === 0) stream.once('error', ignore_error);
				if (is_reader_gone(error)) {
					// on a later turn, so a write loop past a gone reader can't starve signal handling
					set_immediate(resolve, false);
				} else {
					reject(new StdioError('io_error', target, { cause: error }));
				}
			});
		});
	}
}

setPrototypeOf(NodeProcessOutput.prototype, null);
freeze_methods(NodeProcessOutput.prototype);
freeze(NodeProcessOutput);

/**
 * The handle of the output stream `target` on descriptor `fd`, frozen, colored as `color_env`
 * says, by default the process environment's verdict read when this module loaded.
 * The stdout and stderr host modules each call it once, when they load.
 */
export const create_process_output = (
	target: 'stdout' | 'stderr',
	fd: 1 | 2,
	color_env: ColorEnv = PROCESS_COLOR_ENV
): ProcessOutput => freeze(new NodeProcessOutput(HANDLE_KEY, target, fd, color_env));
