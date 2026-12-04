import { describe, test, assert } from 'vitest';
import { runInNewContext } from 'node:vm';

import { spawn } from '#lib/spawn.ts';

const cat = () => spawn.program('cat');

describe('`stdin` data, what counts as a `Uint8Array`', () => {
	test('a `Uint8Array` from another realm is data', async () => {
		const stdin = runInNewContext('new Uint8Array([104, 105])') as Uint8Array;
		assert.strictEqual((await cat().out([], { stdin })).stdout, 'hi');
	});

	test('a `Buffer` is copied, not viewed', async () => {
		const stdin = Buffer.from('original');
		const call = cat().out([], { stdin });
		stdin.fill(0x7a);
		assert.strictEqual((await call).stdout, 'original');
	});

	test('a subclass gets no say in what is sent', async () => {
		class Lying extends Uint8Array {
			override get length(): number {
				return 1;
			}
			override slice(): this {
				throw Error('slice called');
			}
		}
		const stdin = new Lying(new TextEncoder().encode('all of it'));
		assert.strictEqual((await cat().out([], { stdin })).stdout, 'all of it');
	});
});

const detached_view = (bytes: Array<number>): Uint8Array => {
	const view = Uint8Array.from(bytes);
	structuredClone(view.buffer, { transfer: [view.buffer] });
	return view;
};

describe('`stdin` data, views with no bytes to read', () => {
	test("a view of a detached buffer is gro's TypeError", async () => {
		for (const stdin of [detached_view([104, 105]), detached_view([])]) {
			let thrown: unknown;
			try {
				await cat().out([], { stdin });
			} catch (error) {
				thrown = error;
			}
			assert.instanceOf(thrown, TypeError);
			assert.strictEqual(thrown.message, "stdin can't write a view of a detached buffer");
		}
	});

	test("a view a resize left out of its buffer's bounds sends nothing", async () => {
		const buffer = new ArrayBuffer(8, { maxByteLength: 16 });
		const stdin = new Uint8Array(buffer, 4, 4).fill(104);
		buffer.resize(2);
		const output = await cat().out([], { stdin, timeout_ms: 10_000 });
		assert.ok(output.kind === 'exited' && output.code === 0, output.kind);
		assert.strictEqual(output.stdout, '');
	});

	test('a subclass that reports no bytes still sends its own', async () => {
		class Empty extends Uint8Array {
			override get byteLength(): number {
				return 0;
			}
		}
		assert.strictEqual((await cat().out([], { stdin: new Empty([104, 105]) })).stdout, 'hi');
	});

	test("a subclass's own `buffer` getter gets no say in whether the view is detached", async () => {
		const live = new ArrayBuffer(2);
		const dead = new ArrayBuffer(2);
		structuredClone(dead, { transfer: [dead] });
		class ShowsLive extends Uint8Array {
			override get buffer(): ArrayBuffer {
				return live;
			}
		}
		class ShowsDead extends Uint8Array {
			override get buffer(): ArrayBuffer {
				return dead;
			}
		}
		const real = new ArrayBuffer(2);
		const hides = new ShowsLive(real);
		structuredClone(real, { transfer: [real] });
		let thrown: unknown;
		try {
			await cat().out([], { stdin: hides });
		} catch (error) {
			thrown = error;
		}
		assert.instanceOf(thrown, TypeError);
		assert.strictEqual(thrown.message, "stdin can't write a view of a detached buffer");
		assert.strictEqual((await cat().out([], { stdin: new ShowsDead([104, 105]) })).stdout, 'hi');
	});
});
