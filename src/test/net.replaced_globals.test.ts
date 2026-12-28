import { afterEach, assert, test, vi } from 'vitest';

afterEach(() => {
	vi.unstubAllGlobals();
	vi.resetModules();
});

/*

A library that replaces `fetch` replaces its classes too (undici's `install`), and each `fetch` takes
only its own `Request`. So `net` takes the ones there as it loads, whether `spawn.ts`, which shares
its handles, has loaded before them.

*/

test.each([false, true])(
	'net sends by the globals there as it loads, spawn.ts loaded before them: %s',
	async (spawn_first) => {
		vi.resetModules();
		if (spawn_first) await import('#lib/spawn.ts');
		class OtherRequest extends Request {}
		vi.stubGlobal('Request', OtherRequest);
		vi.stubGlobal('fetch', async (input: unknown) => {
			assert.instanceOf(input, OtherRequest);
			return new Response('replaced');
		});
		const { net } = await import('#lib/net.ts');
		// a port nothing is sent to: the replaced `fetch` answers
		assert.strictEqual(await (await net.fetch('http://127.0.0.1:1/')).text(), 'replaced');
	}
);
