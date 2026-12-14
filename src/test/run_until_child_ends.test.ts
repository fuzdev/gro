import { test, assert } from 'vitest';

import { wait } from '@fuzdev/fuz_util/async.ts';

import { run_until_child_ends } from '#lib/internal/run_until_child_ends.ts';
import type { SpawnChild, SpawnProgram, SpawnResult } from '#lib/spawn.ts';

const EXITED: SpawnResult = { kind: 'exited', code: 0 };

/**
 * A program whose child launches when `launch` is called and ends when `end` is,
 * or, with `ends_on_signal`, when it's sent a signal.
 */
const create_program = (
	ends_on_signal = true
): {
	program: SpawnProgram;
	sent: Array<string | undefined>;
	launch: () => void;
	fail: (error: Error) => void;
	end: () => void;
} => {
	const sent: Array<string | undefined> = [];
	let launch!: () => void;
	let fail!: (error: Error) => void;
	let end!: () => void;
	const closed = new Promise<SpawnResult>((resolve) => {
		end = () => resolve(EXITED);
	});
	const started = new Promise<SpawnChild>((resolve, reject) => {
		const kill = (signal?: string): boolean => {
			sent.push(signal);
			if (ends_on_signal) end();
			return true;
		};
		launch = () => resolve({ closed, kill } as unknown as SpawnChild);
		fail = reject;
	});
	return {
		program: { start: () => started } as unknown as SpawnProgram,
		sent,
		launch,
		fail,
		end
	};
};

// emitted rather than sent, so the test's process takes no signal
const emit_sigterm = (): boolean => process.emit('SIGTERM', 'SIGTERM');

test('a `SIGTERM` that arrives while the child launches is passed on once it has', async () => {
	const listeners = process.listenerCount('SIGTERM');
	const { program, sent, launch } = create_program();
	const ended = run_until_child_ends(program, []);
	assert.ok(emit_sigterm());
	assert.deepEqual(sent, []);
	launch();
	assert.deepEqual(await ended, EXITED);
	assert.deepEqual(sent, ['SIGTERM']);
	assert.strictEqual(process.listenerCount('SIGTERM'), listeners);
});

test('each `SIGTERM` is passed on, a child that ignores them waited for', async () => {
	const { program, sent, launch, end } = create_program(false);
	let settled = false;
	const ended = run_until_child_ends(program, []).then((result) => {
		settled = true;
		return result;
	});
	launch();
	await wait(0);
	emit_sigterm();
	emit_sigterm();
	await wait(0);
	assert.deepEqual(sent, ['SIGTERM', 'SIGTERM']);
	assert.ok(!settled);
	end();
	assert.deepEqual(await ended, EXITED);
});

test('a failed launch rejects and leaves no listener', async () => {
	const listeners = process.listenerCount('SIGTERM');
	const { program, fail } = create_program();
	const ended = run_until_child_ends(program, []);
	const error = new Error('launch');
	fail(error);
	let thrown: unknown;
	try {
		await ended;
	} catch (e) {
		thrown = e;
	}
	assert.strictEqual(thrown, error);
	assert.strictEqual(process.listenerCount('SIGTERM'), listeners);
});
