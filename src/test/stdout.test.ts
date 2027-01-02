import { describe, test, assert, vi } from 'vitest';
import { spawn as node_spawn, spawnSync } from 'node:child_process';
import { closeSync, openSync } from 'node:fs';

import { to_check_handles_body, to_lib_url, use_fixture_runner } from './host_fixture_helpers.ts';
import { SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

vi.setConfig({ testTimeout: 30_000 });

const runner = use_fixture_runner(
	`import {stdout} from ${JSON.stringify(to_lib_url('stdout.ts'))};
	 import {stderr} from ${JSON.stringify(to_lib_url('stderr.ts'))};`
);
const { write_fixture, run_fixture, run_fixture_json } = runner;

describe('stdout and stderr', () => {
	test('write strings and bytes, resolving true', () => {
		const result = run_fixture(
			`const results = [];
			 results.push(await stdout.write('héllo '));
			 results.push(await stdout.write(new Uint8Array([119, 111, 114, 108, 100])));
			 results.push(await stderr.write('err'));
			 await stderr.write(JSON.stringify(results));`
		);
		assert.strictEqual(result.status, 0, result.stderr);
		assert.strictEqual(result.stdout, 'héllo world');
		assert.strictEqual(result.stderr, 'err[true,true,true]');
	});

	test('refuses data that is neither a well-formed string nor bytes', () => {
		const result = run_fixture_json(
			`let refused = 0;
			 for (const bad of ['\\ud800', 1, null, {}, new ArrayBuffer(1)]) {
				try { await stdout.write(bad); } catch (e) { if (e instanceof TypeError) refused++; }
			 }
			 console.log(JSON.stringify(refused));`
		);
		assert.strictEqual(result, 5);
	});

	test('a detached view is refused, and one out of its buffer is empty', () => {
		const result = run_fixture_json(
			`const view = new Uint8Array(4);
			 view.buffer.transfer();
			 const refused = await stdout.write(view).then(String, (e) => e.constructor.name + ': ' + e.message);
			 const resizable = new ArrayBuffer(8, { maxByteLength: 8 });
			 const out_of_bounds = new Uint8Array(resizable, 0, 4);
			 resizable.resize(2);
			 const empty = await stdout.write(out_of_bounds).then(String, (e) => e.constructor.name);
			 console.log(JSON.stringify([refused, empty]));`
		);
		assert.deepEqual(result, ["TypeError: stdio can't write a view of a detached buffer", 'true']);
	});

	test('a call on anything but the handle rejects rather than throws', () => {
		const result = run_fixture_json(
			`const { write } = stdout;
			 let promise;
			 try { promise = write.call({}, 'x'); } catch (e) { promise = 'threw ' + e.constructor.name; }
			 const settled = typeof promise === 'string'
				? promise
				: await promise.then(() => 'resolved', (e) => 'rejected ' + e.constructor.name);
			 console.log(JSON.stringify(settled));`
		);
		assert.strictEqual(result, 'rejected TypeError');
	});

	test('an empty write resolves true', () => {
		const result = run_fixture_json(
			`console.log(JSON.stringify([await stdout.write(''), await stdout.write(new Uint8Array(0))]));`
		);
		assert.deepEqual(result, [true, true]);
	});

	describe('a failing write leaves other writers alone', () => {
		// stdout is `/dev/null` opened read-only, so every write fails with `EBADF`, an error
		// that isn't a reader going away, and nothing reads it
		const run_on_unwritable = (body: string): { status: number | null; stderr: string } => {
			const fd = openSync('/dev/null', 'r');
			try {
				const { status, stderr } = spawnSync(process.execPath, [write_fixture(body)], {
					...SPAWN_SYNC_BOUNDS,
					cwd: runner.sandbox.root,
					env: {},
					stdio: ['ignore', fd, 'pipe'],
					encoding: 'utf8',
					timeout: 20_000
				});
				return { status, stderr };
			} finally {
				closeSync(fd);
			}
		};

		const WRITE_FAILS = `
			const kind = await stdout.write('x').catch((e) => e.name + ' ' + e.kind + ' ' + e.cause.code);
			await new Promise((r) => setImmediate(r));
			const host_stdout = globalThis.process.stdout;
			await stderr.write(JSON.stringify({ kind, listeners: host_stdout.listenerCount('error') }) + '\\n');
		`;

		test('a later bare write still throws, with no listener left behind', () => {
			const { status, stderr } = run_on_unwritable(`${WRITE_FAILS} host_stdout.write('bare');`);
			assert.notStrictEqual(status, 0);
			assert.deepEqual(JSON.parse(stderr.split('\n')[0]!), {
				kind: 'StdioError io_error EBADF',
				listeners: 0
			});
			assert.include(stderr, 'EBADF');
		});

		test('an empty write rejects too, as the descriptor answers it', () => {
			const { status, stderr } = run_on_unwritable(
				`const kind = await stdout.write('').catch((e) => e.kind + ' ' + e.cause.code);
				 await stderr.write(JSON.stringify(kind));`
			);
			assert.strictEqual(status, 0, stderr);
			assert.strictEqual(JSON.parse(stderr), 'io_error EBADF');
		});

		test('a listener of another writer still gets the error', () => {
			const { status, stderr } = run_on_unwritable(
				`let seen = 0;
				 globalThis.process.stdout.on('error', () => { seen++; });
				 ${WRITE_FAILS}
				 host_stdout.write('bare');
				 await new Promise((r) => setImmediate(r));
				 await stderr.write(JSON.stringify(seen));`
			);
			assert.strictEqual(status, 0, stderr);
			assert.deepEqual(stderr.split('\n'), [
				JSON.stringify({ kind: 'StdioError io_error EBADF', listeners: 1 }),
				'2'
			]);
		});
	});

	test('an empty write to a pipe whose reader has gone resolves true', () => {
		// a shell's pipe, as Node's own `'pipe'` is a socket pair
		const { status, stderr } = spawnSync(
			'/bin/sh',
			[
				'-c',
				'"$0" "$1" | :',
				process.execPath,
				write_fixture(
					`while (await stdout.write('x')) await new Promise((r) => setTimeout(r, 5));
					 await stderr.write(JSON.stringify([await stdout.write(''), await stdout.write('x')]));`
				)
			],
			{ ...SPAWN_SYNC_BOUNDS, cwd: runner.sandbox.root, env: {}, encoding: 'utf8', timeout: 20_000 }
		);
		assert.strictEqual(status, 0, stderr);
		assert.deepEqual(JSON.parse(stderr), [true, false]);
	});

	test('an empty write to a socket whose reader has gone resolves false, the first one', async () => {
		const child = node_spawn(
			process.execPath,
			[
				write_fixture(
					`import {stdin} from ${JSON.stringify(to_lib_url('stdin.ts'))};
					 for await (const _ of stdin);
					 await stderr.write(JSON.stringify(await stdout.write('')));`
				)
			],
			{ cwd: runner.sandbox.root, env: {}, stdio: 'pipe' }
		);
		// its stdin ends, so it writes, only once its stdout has no reader
		child.stdout.on('close', () => child.stdin.end());
		child.stdout.destroy();
		let stderr = '';
		child.stderr.on('data', (chunk: Buffer) => {
			stderr += chunk.toString();
		});
		const code = await new Promise<number | null>((resolve) => {
			child.on('close', (c) => resolve(c));
		});
		assert.strictEqual(code, 0, stderr);
		assert.strictEqual(stderr, 'false');
	});

	test('a broken pipe resolves false, with no crash or stack', async () => {
		const child = node_spawn(
			process.execPath,
			[
				write_fixture(
					`let last = null;
					 for (let i = 0; i < 2000; i++) {
						last = await stdout.write('x'.repeat(100000));
						if (last === false) break;
					 }
					 const after = await stdout.write('more');
					 await stderr.write(JSON.stringify({ last, after }));`
				)
			],
			{ cwd: runner.sandbox.root, env: {}, stdio: ['ignore', 'pipe', 'pipe'] }
		);
		const stderr: Array<Buffer> = [];
		child.stderr.on('data', (chunk: Buffer) => stderr.push(chunk));
		await new Promise<void>((resolve) => {
			child.stdout.once('data', () => {
				child.stdout.destroy();
				resolve();
			});
		});
		const code = await new Promise<number | null>((resolve) => {
			child.on('close', (c) => resolve(c));
		});
		const text = Buffer.concat(stderr).toString();
		assert.strictEqual(code, 0, text);
		assert.notInclude(text, 'Error');
		assert.notInclude(text, 'at ');
		assert.deepEqual(JSON.parse(text), { last: false, after: false });
	});
});

describe('stdout', () => {
	test('`is_terminal` reports a pipe as no terminal', () => {
		assert.strictEqual(run_fixture_json('console.log(JSON.stringify(stdout.is_terminal));'), false);
	});

	test('`colors` follows the color variables on a pipe, as gro decides', () => {
		const colors = (env: Record<string, string>): unknown =>
			run_fixture_json('console.log(JSON.stringify([stdout.colors, stderr.colors]));', { env });
		assert.deepEqual(colors({}), [false, false]);
		assert.deepEqual(colors({ FORCE_COLOR: '1' }), [true, true]);
		assert.deepEqual(colors({ FORCE_COLOR: '1', NO_COLOR: '1' }), [true, true]);
		assert.deepEqual(colors({ FORCE_COLOR: '0' }), [false, false]);
		assert.deepEqual(colors({ NO_COLOR: '1' }), [false, false]);
	});

	test('`colors` reads the variables once, on the first read, never at load', () => {
		const result = run_fixture_json(
			`process.env.FORCE_COLOR = '1';
			 const first = [stdout.colors, stderr.colors];
			 process.env.FORCE_COLOR = '0';
			 console.log(JSON.stringify([...first, stdout.colors, stderr.colors]));`
		);
		assert.deepEqual(result, [true, true, true, true]);
	});

	test('no method or getter acts on a borrowed receiver', () => {
		const { seen, failures } = run_fixture_json(to_check_handles_body('{ stdout }')) as {
			seen: Array<string>;
			failures: Array<string>;
		};
		assert.deepEqual(failures, []);
		for (const name of ['stdout.is_terminal', 'stdout.colors', 'stdout.write']) {
			assert.include(seen, name);
		}
	});

	test('is frozen, with no thenable surface', () => {
		const result = run_fixture_json(
			`Object.prototype.then = function (ok) { ok('forged'); };
			 const awaited = await stdout;
			 delete Object.prototype.then;
			 console.log(JSON.stringify({ forged: awaited === 'forged', frozen: Object.isFrozen(stdout) }));`
		);
		assert.deepEqual(result, { forged: false, frozen: true });
	});

	test('`stdout.constructor` refuses without the key', () => {
		const result = run_fixture_json(
			`let refused = false;
			 try { new stdout.constructor(Symbol('forged')); } catch (e) { refused = e instanceof TypeError; }
			 console.log(JSON.stringify(refused));`
		);
		assert.strictEqual(result, true);
	});
});
