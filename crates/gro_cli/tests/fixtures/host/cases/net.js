import { describe, thrown } from '../describe.js';

/** What `error` says: its class and message, and a `NetError`'s kind and target. */
const said = (/** @type {any} */ error) => {
	const { constructor, message, kind, target } = error;
	const name = constructor?.name ?? typeof error;
	return kind === undefined ? [name, message] : [name, message, kind, target];
};

/** What `call` throws, or `null` when it returns. */
const refusal = (/** @type {() => unknown} */ call) => {
	try {
		call();
		return null;
	} catch (error) {
		return said(error);
	}
};

/** What a call of `fetch` rejects with, or `null` when it's answered. */
const fetch_refusal = async (/** @type {Promise<unknown>} */ call) => {
	try {
		await call;
		return null;
	} catch (error) {
		return said(error);
	}
};

/**
 * The scenarios of the net module, by name. None reaches the network: each fetch is refused
 * before a connection is made, so what a fetch answers is held elsewhere, against a server the
 * test starts.
 * @type {Record<string, (ns: typeof import('../../../../../../src/lib/net.ts')) => unknown>}
 */
const SCENARIOS = {
	// the namespace, the root handle, its prototype, and each method
	shape: (ns) => {
		const { net } = ns;
		const prototype = Object.getPrototypeOf(net);
		const narrowed = net.narrow({ hosts: ['localhost:3000'] });
		return {
			namespace: describe(ns),
			net: describe(net),
			prototype: describe(prototype),
			prototype_prototype: Object.getPrototypeOf(prototype),
			fetch: { shape: describe(net.fetch), length: net.fetch.length },
			narrow: {
				shape: describe(prototype.narrow),
				length: prototype.narrow.length,
				name: prototype.narrow.name
			},
			narrowed: describe(narrowed),
			one_prototype: Object.getPrototypeOf(narrowed) === prototype,
			narrowed_is_another: narrowed !== net,
			its_own_fetch: narrowed.fetch !== net.fetch,
			own_keys: Reflect.ownKeys(net),
			to_string: thrown(() => `${net}`),
			new_fetch: thrown(() => new /** @type {any} */ (net.fetch)('http://localhost:3000/')),
			property_write: thrown(() => {
				/** @type {any} */ (net).extra = 1;
			}),
			fetch_write: thrown(() => {
				/** @type {any} */ (net).fetch = () => 'forged';
			}),
			method_write: thrown(() => {
				prototype.narrow = () => 'forged';
			}),
			shell_write: thrown(() => {
				/** @type {any} */ (net.fetch).stash = 'x';
			}),
			namespace_write: thrown(() => {
				/** @type {any} */ (ns).net = null;
			})
		};
	},
	// a host outside a handle's set, narrowed to and fetched
	not_granted: async (ns) => {
		const narrowed = ns.net.narrow({ hosts: ['localhost:3000', '127.0.0.1'] });
		const { fetch } = narrowed;
		return {
			narrow: refusal(() => narrowed.narrow({ hosts: ['example.com'] })),
			// a host at a port holds neither another port nor every port
			another_port: refusal(() => narrowed.narrow({ hosts: ['localhost:3001'] })),
			every_port: refusal(() => narrowed.narrow({ hosts: ['localhost'] })),
			// a host at every port holds each
			a_port_beneath: refusal(() => narrowed.narrow({ hosts: ['127.0.0.1:3000'] })),
			first_fault: refusal(() =>
				narrowed.narrow({ hosts: ['localhost:3000', 'a.test', 'b.test'] })
			),
			fetch: await fetch_refusal(fetch('http://example.com/a?b')),
			fetch_another_port: await fetch_refusal(fetch('http://localhost:3001/')),
			fetch_the_default_port: await fetch_refusal(fetch('https://localhost/')),
			fetch_another_address: await fetch_refusal(fetch('http://127.0.0.2/')),
			fetch_beneath_none: await fetch_refusal(
				narrowed.narrow({ hosts: [] }).fetch('http://localhost:3000/')
			)
		};
	},
	// hosts and lists that are none
	invalid: (ns) => {
		const { net } = ns;
		/** @type {Array<[string, unknown]>} */
		const hosts = [
			['a string', 'localhost'],
			['undefined', undefined],
			['a set', new Set(['localhost'])],
			['a number', ['localhost', 1]],
			['empty', ['']],
			['every host', ['*']],
			['every host at a port', ['*:80']],
			['a glob', ['a.*.com']],
			['a star before an address', ['*.1.2.3.4']],
			['an escaped glob', ['%2a.example.com']],
			['a scheme', ['http://localhost']],
			['a path', ['localhost/a']],
			['userinfo', ['a:b@localhost']],
			['a port that is none', ['localhost:65536']]
		];
		return hosts.map(([what, list]) => [
			what,
			refusal(() => net.narrow({ hosts: /** @type {any} */ (list) }))
		]);
	},
	// the method called on what isn't a handle
	receiver: (ns) => {
		const { net } = ns;
		const prototype = Object.getPrototypeOf(net);
		/** @type {Array<[string, unknown]>} */
		const receivers = [
			['undefined', undefined],
			['an object', {}],
			['a look-alike', Object.create(prototype)],
			['a proxy', new Proxy(net, {})],
			['the prototype', prototype]
		];
		return receivers.map(([what, receiver]) => [
			what,
			thrown(() => Reflect.apply(prototype.narrow, receiver, [{ hosts: [] }]))
		]);
	}
};

/**
 * @param {typeof import('../../../../../../src/lib/net.ts')} ns
 * @param {Array<string>} rest - the scenario's name
 */
export default (ns, [name]) => {
	const scenario = SCENARIOS[/** @type {string} */ (name)];
	if (scenario === undefined) throw new Error(`no scenario ${name}`);
	return scenario(ns);
};
