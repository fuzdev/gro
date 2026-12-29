import { test, assert } from 'vitest';

import {
	from_loader_worker_thrown,
	to_loader_worker_thrown
} from '#lib/internal/loader_worker_client.ts';

test('ends the walk of a prototype chain a Proxy makes endless', () => {
	let calls = 0;
	// a chain that never reaches `null`, which throws only after the walk should have stopped
	const endless: object = new Proxy(
		{},
		{
			getPrototypeOf: () => {
				if (++calls > 10_000) throw Error('walked on');
				return endless;
			}
		}
	);
	let answered = 0;
	// the builtin's prototype while `instanceof` asks, then the endless chain
	const thrown = new Proxy(new TypeError('m'), {
		getPrototypeOf: () => (answered++ < 2 ? TypeError.prototype : endless)
	});
	const crossed = to_loader_worker_thrown(thrown);
	assert.ok('error' in crossed);
	assert.strictEqual(crossed.error.error_class, 'Error');
	const rebuilt = from_loader_worker_thrown(crossed);
	assert.ok(rebuilt instanceof Error);
	assert.strictEqual(rebuilt.message, 'm');
});

test('crosses an error whose name, message, or stack is no string', () => {
	const unprintable = { toString: null, valueOf: null };
	const cases: Array<[value: unknown, text: string]> = [
		[() => 1, '() => 1'],
		[Symbol('s'), 'Symbol(s)'],
		[{ run: () => 1 }, '[object Object]'],
		[unprintable, '']
	];
	for (const [value, text] of cases) {
		const thrown = Object.assign(Error('m'), { name: value, message: value, stack: value });
		// cloned, as posting the answer does
		const rebuilt = from_loader_worker_thrown(structuredClone(to_loader_worker_thrown(thrown)));
		assert.ok(rebuilt instanceof Error);
		assert.strictEqual(rebuilt.name, text);
		assert.strictEqual(rebuilt.message, text);
	}
});

test('crosses an error with a getter that throws, keeping what can be read', () => {
	const refuse = {
		enumerable: true,
		get: () => {
			throw Error('from the getter');
		}
	};
	for (const key of ['name', 'message', 'stack', 'code', 'cause', 'errors']) {
		const thrown = Object.defineProperty(new AggregateError([Error('e')], 'm'), key, refuse);
		Object.assign(thrown, { kept: 1 });
		const crossed = structuredClone(to_loader_worker_thrown(thrown));
		assert.ok('error' in crossed, key);
		assert.strictEqual(crossed.error.message, key === 'message' ? '' : 'm', key);
		assert.deepEqual(crossed.error.properties, { kept: 1 }, key);
		assert.ok(from_loader_worker_thrown(crossed) instanceof AggregateError, key);

		const outer = to_loader_worker_thrown(Error('outer', { cause: thrown }));
		assert.ok('error' in outer, key);
		assert.strictEqual(outer.error.message, 'outer', key);
	}
});

test("crosses a value that's no error and can't be cloned or printed", () => {
	const thrown = { toString: null, valueOf: null, run: () => 1 };
	assert.deepEqual(to_loader_worker_thrown(thrown), { value: '' });
});

test('crosses a value that clones only once', () => {
	const to_value = (): object => {
		let reads = 0;
		// a function, which doesn't clone, from the second read
		return Object.defineProperty({}, 'x', {
			enumerable: true,
			get: () => (reads++ === 0 ? 1 : () => 1)
		});
	};
	assert.deepEqual(structuredClone(to_loader_worker_thrown(to_value())), { value: { x: 1 } });
	const crossed = structuredClone(
		to_loader_worker_thrown(Object.assign(Error('m'), { detail: to_value(), run: () => 1 }))
	);
	assert.ok('error' in crossed);
	assert.deepEqual(crossed.error.properties, { detail: { x: 1 } });
});

test("crosses what a Proxy's trap throws in place of the error it hides", () => {
	const thrown = new Proxy(Error('m'), {
		ownKeys: () => {
			throw Error('from the trap');
		}
	});
	const rebuilt = from_loader_worker_thrown(structuredClone(to_loader_worker_thrown(thrown)));
	assert.ok(rebuilt instanceof Error);
	assert.strictEqual(rebuilt.message, 'Error: from the trap');
});
