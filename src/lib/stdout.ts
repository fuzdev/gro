/**
 * The stdout host module: the running process's standard output, as an import rather than a
 * global, and `ProcessOutput`, the type it shares with the stderr host module.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here any module can still write to `process.stdout`. The rest is in `src/docs/host_modules.md`
 * §The process modules, §The process modules' invariants, and §The Node implementation's gaps.
 *
 * @module
 */

import { create_process_output } from './internal/process_output.ts';

/** The process's stdout or stderr. */
export interface ProcessOutput {
	/** Whether this stream is a terminal. */
	readonly is_terminal: boolean;
	/**
	 * Whether output to this stream is colored, by the rule gro's console decides by:
	 * `FORCE_COLOR` set turns it on for `''`, `1`, `2`, `3`, or `true` and off otherwise; else
	 * `NO_COLOR`, `NODE_DISABLE_COLORS`, or `CLAUDECODE` set non-empty, or `TERM` of `dumb`, turns
	 * it off; else it's on only on a terminal. On gro the whole decision is fixed when the run
	 * starts; on Node the variables are read once, on the first read of `colors`, and the descriptor
	 * on each read. On Node `console.log` colors by Node's own rules, which can differ.
	 * A root hands it to whatever colors its output, so that output needs no grant of the variables.
	 */
	readonly colors: boolean;
	/**
	 * Writes `data`, a string as UTF-8, resolving once it's accepted, so awaiting each write
	 * paces a writer against the reader. On Node, writes not awaited queue in memory, and `exit`
	 * drops any not yet accepted, so await a write before exiting.
	 * An empty write sends nothing and resolves once the writes before it are accepted, so
	 * awaiting one flushes.
	 * @returns `false` when the reader has gone (`EPIPE`, a task piped to `head`) before all of the
	 * data was accepted, as for every later write of data. An empty write doesn't tell: it's `true` on
	 * gro, and on Node `true` for a pipe whose reader has gone and `false` for such a socket
	 * @throws `TypeError` - for data that's neither a well-formed string nor a `Uint8Array`, or a
	 * call on anything but the handle
	 * @throws `StdioError` - `io_error`, any other write failure, like a full disk or a descriptor
	 * open only for reading. On Node either fails an empty write too
	 */
	write(data: string | Uint8Array): Promise<boolean>;
}

/** Stdout. */
export const stdout: ProcessOutput = create_process_output('stdout', 1);
