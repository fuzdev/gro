// What a child's `net` does alike on every runtime and in every kind of run that lets it connect:
// the binary's `gro run` in its box and under `-A` (`tests/run_boxed.rs`), and the Node module
// (`src/test/spawn.child_net.test.ts`), each held to `expected.json`. The names it asks for past
// the loopback are never looked up, let alone connected to.

/** @typedef {import('../../../../../src/lib/spawn.ts').SpawnChild} SpawnChild */

/**
 * What `error` says, with its causes, or for one the system gave a code, its own words and the
 * code: the cause's words are each runtime's.
 */
const said = (/** @type {any} */ error, /** @type {number} */ port) => {
	const texts = [];
	let code;
	for (let at = error; at instanceof Error; at = at.cause) {
		texts.push(`${at.constructor.name}: ${at.message.replaceAll(`${port}`, '<port>')}`);
		code ??= /** @type {any} */ (at).code;
	}
	return code === undefined ? { texts } : { texts: [texts[0]], code };
};

/**
 * @param {(host: string, port: number, wait: number) => Promise<{child: SpawnChild, port: number}>} serve -
 *   starts the server, giving the port it printed first
 */
export const run_cases = async (serve) => {
	const { child, port } = await serve('127.0.0.1', 0, 0);
	const { net } = child;
	const origin = `http://127.0.0.1:${port}`;

	/** A GET's body, or what the call failed with. */
	const got = async (
		/** @type {import('../../../../../src/lib/net.ts').Net} */ from,
		/** @type {string} */ url,
		/** @type {RequestInit | undefined} */ init = undefined
	) => {
		try {
			const response = await from.fetch(url, init);
			return response.status === 200 ? await response.text() : response.status;
		} catch (error) {
			return said(error, port);
		}
	};
	const refused = (/** @type {() => unknown} */ call) => {
		try {
			call();
			return 'made';
		} catch (error) {
			return said(error, port);
		}
	};
	const to = (/** @type {string} */ location) => `${origin}/to?${encodeURIComponent(location)}`;

	/** @type {Record<string, unknown>} */
	const results = {};
	results.by_address = await got(net, `${origin}/`);
	results.by_name = await got(net, `http://localhost:${port}/`);
	results.another_child_s = await (async () => {
		const other = await serve('127.0.0.1', 0, 0);
		const answer = await got(other.child.net, `${origin}/`);
		await other.child[Symbol.asyncDispose]();
		return answer;
	})();

	const v6 = await serve('::1', 0, 0);
	results.v6_by_address = await got(net, `http://[::1]:${v6.port}/`);
	results.v6_by_name = await got(net, `http://localhost:${v6.port}/`);
	await v6.child[Symbol.asyncDispose]();

	const seen = JSON.parse(
		/** @type {string} */ (
			await got(net, `http://localhost:${port}/seen`, {
				headers: { host: 'b.test' },
				referrer: 'https://a.test/x'
			})
		)
	);
	const { 'user-agent': user_agent, ...others } = seen;
	others.host = others.host.replace(`${port}`, '<port>');
	results.seen = others;

	results.other_host = await got(net, 'http://b.test/');
	results.other_host_https = await got(net, 'https://b.test/');
	results.other_address = await got(net, 'http://192.0.2.1:81/');
	results.https = await got(net, `https://localhost:${port}/`);
	results.https_aborted = await got(net, `https://localhost:${port}/`, {
		signal: AbortSignal.abort(new RangeError('mine'))
	});
	results.scheme = await got(net, 'data:,x');

	results.redirect = await got(net, to('/'));
	results.redirect_to_other_host = await got(net, to('http://c.test/'));
	results.redirect_to_https = await got(net, to(`https://localhost:${port}/`));
	results.redirect_unfollowed = await got(net, to('http://c.test/'), { redirect: 'manual' });

	const narrowed = net.narrow({ hosts: [`localhost:${port}`] });
	results.narrowed = await got(narrowed, `http://localhost:${port}/`);
	results.narrowed_other_name = await got(narrowed, `${origin}/`);
	results.narrowed_redirect = await got(
		narrowed,
		`http://localhost:${port}/to?${encodeURIComponent(`${origin}/`)}`
	);
	results.narrowed_emptied = await got(net.narrow({ hosts: [] }), `${origin}/`);
	results.narrow_past_it = refused(() => net.narrow({ hosts: ['b.test'] }));
	results.narrow_by_all = refused(() => net.narrow({ hosts: ['*'] }));

	// the program is closed, and its net stays a net: nothing listens there until another does
	const first_pid = await got(net, `${origin}/pid`);
	await child[Symbol.asyncDispose]();
	results.after_its_end = await got(net, `${origin}/`);
	const again = await serve('127.0.0.1', port, 0.5);
	results.before_it_listens = await got(again.child.net, `${origin}/`);
	let tries = 0;
	let answer;
	while (typeof (answer = await got(again.child.net, `${origin}/pid`)) !== 'string') {
		if (++tries > 500) break;
		await new Promise((resolve) => setTimeout(resolve, 20));
	}
	results.restarted = typeof answer === 'string' && answer !== first_pid;
	results.first_child_s_net = (await got(net, `${origin}/pid`)) === answer;
	await again.child[Symbol.asyncDispose]();
	return { results, user_agent };
};
