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
