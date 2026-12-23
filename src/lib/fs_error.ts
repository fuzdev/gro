/**
 * The errors of the fs host module (`fs.ts`), apart from it.
 *
 * Making or matching an error reaches no filesystem, so this module grants nothing: code that only
 * classifies a failure, or builds one, imports it without linking the host module, and a mock of
 * the host module throws the same errors it does.
 *
 * @module
 */

import { is_error_class_named } from './internal/error_class.ts';

/**
 * Why an fs op failed.
 *
 * - `outside_root`: a path that would leave its handle
 * - `not_granted`: a reach outside what the run granted, refused whether or not anything is there.
 *   Only gro throws it, since the Node module checks no grant, and it fails the run even when
 *   caught.
 * - `no_space`: a filesystem with no space left (`ENOSPC`)
 * - `io_error`: any failure without a kind of its own
 */
export type FsErrorKind =
	| 'not_found'
	| 'already_exists'
	| 'permission_denied'
	| 'not_a_directory'
	| 'is_a_directory'
	| 'not_empty'
	| 'outside_root'
	| 'not_granted'
	| 'no_space'
	| 'io_error';

/** Set in the static block of `FsError`, where its private brand is in scope. */
let has_brand: (value: unknown) => value is FsError;

/**
 * The error a failed fs op throws, typed by `kind`. A bad argument is a `TypeError` instead. Its
 * `message` is exactly `kind: path`, and what the OS or the module said of the failure, when there
 * is more to say, is its `cause`. Match it with `is_fs_error`, which also recognizes one from
 * another copy of Gro. The class and its prototype are frozen.
 */
export class FsError extends Error {
	override name = 'FsError';
	readonly kind: FsErrorKind;
	/**
	 * The absolute path the op targeted, or for `outside_root` the path as requested. On gro, a
	 * `not_granted` from `fs.temp_dir` has the prefix instead.
	 */
	readonly path: string;
	readonly #brand = true;

	static {
		has_brand = (value): value is FsError =>
			typeof value === 'object' && value !== null && #brand in value;
	}

	constructor(kind: FsErrorKind, path: string, options?: ErrorOptions) {
		super(`${kind}: ${path}`, options);
		this.kind = kind;
		this.path = path;
	}
}

Object.freeze(FsError.prototype);
Object.freeze(FsError);

/** Whether `error` is an `FsError` from any copy of Gro, optionally of one `kind`. */
export const is_fs_error = (error: unknown, kind?: FsErrorKind): error is FsError =>
	is_error_class_named(error, 'FsError') &&
	(kind === undefined || (error as FsError).kind === kind);

/**
 * Whether `value` is an `FsError` made by this copy of the module, by its private brand,
 * so classifying an error mid-op runs no caller's code, as `instanceof` would through a
 * `Symbol.hasInstance` or a proxy's `getPrototypeOf`. For the host module's own ops;
 * other code matches errors with `is_fs_error`.
 * @internal
 */
export const is_own_fs_error = (value: unknown): value is FsError => has_brand(value);
