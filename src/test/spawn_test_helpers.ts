import { assert } from 'vitest';
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

import { spawn, type Spawn, type SpawnProgram } from '#lib/spawn.ts';
import { SpawnError, is_spawn_error, type SpawnErrorKind } from '#lib/spawn_error.ts';

/**
 * Writes a `/bin/sh` script running `body` at `path`, executable by default, in a directory it makes.
 */
export const write_script = (path: string, body: string, mode = 0o755): void => {
	mkdirSync(dirname(path), { recursive: true });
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

// how long a child may take to start or end on a loaded machine before a test fails
const PROCESS_WAIT_MS = 8000;

/**
 * Waits until `check` holds, failing the test with `label` when it never does.
 */
export const poll_until = async (
	check: () => boolean,
	label: string,
	ms = PROCESS_WAIT_MS
): Promise<void> => {
	const deadline = Date.now() + ms;
	while (!check()) {
		if (Date.now() > deadline) assert.fail(`timed out waiting for ${label}`);
		await new Promise((resolve) => setTimeout(resolve, 10));
	}
};

/**
 * Whether a process of this user's runs under `pid`.
 */
export const is_process_alive = (pid: number): boolean => {
	try {
		process.kill(pid, 0);
		return true;
	} catch {
		return false;
	}
};

/**
 * Waits for `pid` to end, failing the test when it doesn't.
 */
export const assert_gone = (pid: number, label = 'the process'): Promise<void> =>
	poll_until(() => !is_process_alive(pid), `${label} (pid ${pid}) to end`);

/**
 * Reads the pid a child writes to `path`, once a whole line is there, and adds it to `tracked`,
 * the pids a test file kills after each test.
 */
export const read_pid_when_ready = async (
	path: string,
	tracked: Array<number>
): Promise<number> => {
	await poll_until(() => existsSync(path) && readFileSync(path, 'utf8').includes('\n'), path);
	const pid = Number(readFileSync(path, 'utf8').trim());
	assert.ok(pid > 1, `read pid ${pid}`);
	tracked.push(pid);
	return pid;
};
