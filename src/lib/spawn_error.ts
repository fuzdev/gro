/**
 * The errors of the spawn host module (`spawn.ts`), apart from it.
 *
 * Making or matching an error starts no process, so this module grants nothing:
 * code that only classifies a failure, or builds one, imports it without linking the
 * host module, and a mock of the host module throws the same errors it does.
 *
 * @module
 */

import { is_error_class_named } from './internal/error_class.ts';

/**
 * Why a program couldn't be reached or started:
 *
 * - `not_found`: the name leads to no regular file.
 * - `not_executable`: what it leads to can't be run, such as a file without execute permission, a
 *   `.bat` or `.cmd` file, or a format that's neither `#!` nor a native binary's. It's also a lookup
 *   that failed, such as `program_in`'s through a directory this user can't search.
 * - `not_granted`: the name, or the environment asked for, is outside what the root allows.
 * - `launch_failed`: the pinned program didn't start. The error's `cause` says which program and at
 *   what path, and that cause's own `cause`, when there is one, what stopped it, such as the OS's
 *   error, the reason of a `signal` that had already aborted, or an explanation naming the call's
 *   `cwd` when no directory can be reached there now.
 */
export type SpawnErrorKind = 'not_found' | 'not_executable' | 'not_granted' | 'launch_failed';

/**
 * The error `spawn.ts` throws when a program can't be reached or started, typed by `kind`.
 * A program that started and exited non-zero is a result, not this error.
 * Its `message` is exactly `kind: program`, and what the OS or the module said of the failure, when
 * there is more to say, is its `cause`.
 * Match it with `is_spawn_error`, which also recognizes one from another copy of Gro.
 * The class and its prototype are frozen.
 */
export class SpawnError extends Error {
	override name = 'SpawnError';
	readonly kind: SpawnErrorKind;
	/**
	 * The program's name as it was requested.
	 */
	readonly program: string;

	constructor(kind: SpawnErrorKind, program: string, options?: ErrorOptions) {
		super(`${kind}: ${program}`, options);
		this.kind = kind;
		this.program = program;
	}
}

Object.freeze(SpawnError.prototype);
Object.freeze(SpawnError);

/**
 * Whether `error` is a `SpawnError` from any copy of Gro, optionally of one `kind`.
 * @param error - any thrown value
 * @param kind - when given, the kind the error must have
 */
export const is_spawn_error = (error: unknown, kind?: SpawnErrorKind): error is SpawnError =>
	is_error_class_named(error, 'SpawnError') &&
	(kind === undefined || (error as SpawnError).kind === kind);
