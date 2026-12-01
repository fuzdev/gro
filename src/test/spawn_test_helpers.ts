import { assert } from 'vitest';
import { chmodSync, writeFileSync } from 'node:fs';

import { spawn, type Spawn, type SpawnProgram } from '#lib/spawn.ts';
import { SpawnError, is_spawn_error, type SpawnErrorKind } from '#lib/spawn_error.ts';

/**
 * Writes a `/bin/sh` script running `body` at `path`, executable by default.
 */
export const write_script = (path: string, body: string, mode = 0o755): void => {
	writeFileSync(path, `#!/bin/sh\n${body}\n`);
	chmodSync(path, mode);
};

/**
 * Asserts that `fn` throws a `SpawnError` of `kind`, and returns it.
 */
export const assert_spawn_error = (fn: () => unknown, kind: SpawnErrorKind): SpawnError => {
	try {
		fn();
	} catch (error) {
		assert.ok(is_spawn_error(error, kind), `expected ${kind}, got ${String(error)}`);
		return error;
	}
	throw new Error(`expected a SpawnError of kind ${kind}`);
};

/**
 * Asserts that `fn` throws a `TypeError`, as the spawn module does for a malformed argument.
 */
export const assert_throws_type = (fn: () => unknown): void => {
	assert.throws(fn, TypeError);
};

/**
 * The `env` program, found through `s`, which prints the environment its child gets.
 */
export const env_program = (
	s: Spawn = spawn,
	options?: Parameters<Spawn['program']>[1]
): SpawnProgram => s.program('env', options);
