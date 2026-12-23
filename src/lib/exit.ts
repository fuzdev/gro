/**
 * The exit host module: control over how the run ends, as an import rather than a global.
 *
 * `exit` ends the process now, and `set_exit_code` sets the code it ends with on its own.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here any module can still call `process.exit` or set `process.exitCode`. The rest is in
 * `src/docs/host_modules.md` §The process modules, §The process modules' invariants, and §The Node
 * implementation's gaps.
 *
 * @module
 */

const host_process = globalThis.process;
const process_exit: (code?: number) => never = host_process.exit.bind(host_process);
const { isInteger } = Number;
const { freeze } = Object;

const check_exit_code = (code: unknown): number => {
	// `typeof` first, so a thenable or `Symbol.toPrimitive` code runs no code of the caller's
	if (typeof code !== 'number' || !isInteger(code) || code < 0 || code > 255) {
		throw new TypeError('an exit code is an integer from 0 to 255');
	}
	return code;
};

/**
 * Exits with `code`, or without one the code from `set_exit_code`, else `0`.
 * Spawned children are cleaned up on the way out, by the spawn module's exit hook.
 * Writes to `stdout` and `stderr` not yet accepted are dropped, so await a write before exiting.
 * In a Node worker it ends the thread, not the process.
 * @param code - an integer from 0 to 255
 * @throws `TypeError` - for any other value
 */
export const exit = (code?: number): never => {
	if (code === undefined) process_exit();
	process_exit(check_exit_code(code));
};

/**
 * Sets the code the process exits with when it next ends on its own.
 * @param code - an integer from 0 to 255
 * @throws `TypeError` - for any other value
 */
export const set_exit_code = (code: number): void => {
	host_process.exitCode = check_exit_code(code);
};

freeze(exit);
freeze(set_exit_code);
