/**
 * How a program's environment is built, the private part of the spawn host module that
 * `spawn.ts` calls: the `pass_env`, `omit_env`, and `env` options read once and checked,
 * what a narrowed root refuses of them, and the environment a handle is made with.
 *
 * Copies at load the Node functions it calls, as `spawn.ts` does, so a later patch of one can't
 * change which host variables a child gets.
 *
 * @module
 */

import type { SpawnProgramOptions } from '../spawn.ts';
import { SpawnError } from '../spawn_error.ts';
import { check_env_name } from './env_name.ts';
import { create_record, read_own } from './records.ts';
import { check_text, type Allowed } from './spawn_resolve.ts';

// copied at load rather than imported by name, as `spawn.ts` copies the functions it calls
const { isArray } = Array;
const { freeze, keys, hasOwn } = Object;
const host_env = process.env;

// the names `omit_env` leaves out, null-prototype for the same reason
type OmittedNames = Readonly<Record<string, true | undefined>>;

/**
 * Reads a `pass_env` option once, element by element, refusing a malformed entry.
 */
const read_pass_env = (raw: unknown): ReadonlyArray<string> | 'all' => {
	if (raw === undefined) return [];
	if (raw === 'all') return 'all';
	if (!isArray(raw)) throw new TypeError("`pass_env` is an array of names or 'all'");
	const patterns: Array<string> = [];
	const length = raw.length;
	for (let i = 0; i < length; i++) {
		const pattern = check_env_name(raw[i], 'a `pass_env` entry');
		const star = pattern.indexOf('*');
		if (star !== -1 && star !== pattern.length - 1) {
			throw new TypeError(`a \`pass_env\` glob ends in its one \`*\`: ${pattern}`);
		}
		// `*` alone would be `'all'` without saying so, which the policy diff must show
		if (star === 0) throw new TypeError("`pass_env` glob needs a prefix: use 'all'");
		patterns[patterns.length] = pattern;
	}
	return patterns;
};

/**
 * Reads an `omit_env` option once, element by element, into a frozen null-prototype set of names.
 * @returns the names, or `null` when the option wasn't given
 */
const read_omit_env = (
	raw: unknown,
	pass_env: ReadonlyArray<string> | 'all'
): OmittedNames | null => {
	if (raw === undefined) return null;
	if (pass_env !== 'all') throw new TypeError("`omit_env` is only valid with `pass_env: 'all'`");
	if (!isArray(raw)) throw new TypeError('`omit_env` is an array of names');
	const names = create_record<Record<string, true>>({});
	const length = raw.length;
	for (let i = 0; i < length; i++) {
		const name = check_env_name(raw[i], 'an `omit_env` entry');
		if (name.includes('*')) {
			throw new TypeError(`an \`omit_env\` entry is an exact name, not a glob: ${name}`);
		}
		names[name] = true;
	}
	return freeze(names);
};

const copy_host_var = (env: Record<string, string>, name: string): void => {
	if (hasOwn(host_env, name)) {
		const value = host_env[name];
		if (typeof value === 'string') env[name] = value;
	}
};

const copy_base_env = (env: Record<string, string>): void => {
	copy_host_var(env, 'PATH');
	copy_host_var(env, 'HOME');
	copy_host_var(env, 'TMPDIR');
	copy_host_var(env, 'TERM');
	env.LC_ALL = 'C';
	copy_host_var(env, 'NO_COLOR');
	copy_host_var(env, 'FORCE_COLOR');
};

const copy_all_env = (env: Record<string, string>, omitted: OmittedNames | null): void => {
	const names = keys(host_env);
	for (let i = 0; i < names.length; i++) {
		const name = names[i]!;
		if (omitted === null || omitted[name] !== true) copy_host_var(env, name);
	}
};

const copy_pass_env = (env: Record<string, string>, patterns: ReadonlyArray<string>): void => {
	for (let i = 0; i < patterns.length; i++) {
		const pattern = patterns[i]!;
		if (pattern.endsWith('*')) {
			const prefix = pattern.slice(0, -1);
			const names = keys(host_env);
			for (let j = 0; j < names.length; j++) {
				if (names[j]!.startsWith(prefix)) copy_host_var(env, names[j]!);
			}
		} else {
			copy_host_var(env, pattern);
		}
	}
};

/**
 * Reads an `env` option once, key by key, refusing a malformed name or value.
 * An empty value is a value; a variable set to nothing is legitimate.
 * @returns the values, or `null` when the option wasn't given
 */
const read_env_values = (raw: unknown): Record<string, string> | null => {
	if (raw === undefined) return null;
	const values = create_record<Record<string, string>>({});
	if (typeof raw !== 'object' || raw === null || isArray(raw)) {
		throw new TypeError('`env` is a record of names to values');
	}
	const names = keys(raw);
	for (let i = 0; i < names.length; i++) {
		const name = check_env_name(names[i], 'an `env` name');
		values[name] = check_text(
			(raw as Record<string, unknown>)[name],
			`the \`env\` value of ${name}`
		);
	}
	return values;
};

/**
 * A program's options, each read once into a null-prototype object.
 */
export interface ProgramOptions {
	readonly pass_env: ReadonlyArray<string> | 'all';
	readonly omitted: OmittedNames | null;
	readonly values: Record<string, string> | null;
}

/**
 * Reads and checks a program's options once, before its name resolves.
 */
export const read_program_options = (options: SpawnProgramOptions | undefined): ProgramOptions => {
	if (
		options !== undefined &&
		(typeof options !== 'object' || options === null || isArray(options))
	) {
		throw new TypeError('spawn program options are an object');
	}
	const pass_env = read_pass_env(read_own(options, 'pass_env'));
	const omitted = read_omit_env(read_own(options, 'omit_env'), pass_env);
	const values = read_env_values(read_own(options, 'env'));
	return create_record({ pass_env, omitted, values });
};

/**
 * Refuses on a narrowed root what would make a named program arbitrary execution (`env`)
 * or hand its holder the whole environment (`pass_env: 'all'` and globs, which enumerate it).
 * @throws `SpawnError` - `not_granted`
 */
export const check_narrowed_options = (
	allowed: Allowed | null,
	name: string,
	options: ProgramOptions
): void => {
	if (allowed === null) return;
	if (options.values !== null) {
		throw new SpawnError('not_granted', name, {
			cause: new Error(`a narrowed spawn can't set env for ${name}: build the program at the root`)
		});
	}
	if (options.pass_env === 'all') {
		throw new SpawnError('not_granted', name, {
			cause: new Error(`a narrowed spawn can't pass the whole environment to ${name}`)
		});
	}
	for (let i = 0; i < options.pass_env.length; i++) {
		const pattern = options.pass_env[i]!;
		if (pattern.endsWith('*')) {
			throw new SpawnError('not_granted', name, {
				cause: new Error(
					`a narrowed spawn can't pass the glob ${pattern} to ${name}: name each variable`
				)
			});
		}
	}
};

/**
 * Builds a program's environment once, at creation, from its options read earlier.
 */
export const to_program_env = ({
	pass_env,
	omitted,
	values
}: ProgramOptions): Record<string, string> => {
	const env = create_record<Record<string, string>>({});
	if (pass_env === 'all') {
		copy_all_env(env, omitted);
	} else {
		copy_base_env(env);
		copy_pass_env(env, pass_env);
	}
	if (values !== null) {
		const names = keys(values);
		for (let i = 0; i < names.length; i++) {
			const name = names[i]!;
			env[name] = values[name]!;
		}
	}
	return env;
};
