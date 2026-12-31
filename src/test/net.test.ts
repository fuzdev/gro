import { describe, test, assert, vi, afterEach } from 'vitest';

import { format_error_detail } from '#lib/error_detail.ts';
import { create_child_net } from '#lib/internal/net_handles.ts';
import { net, type Net } from '#lib/net.ts';
import { NetError, is_net_error, type NetErrorKind } from '#lib/net_error.ts';

const assert_net_error = (fn: () => unknown, kind: NetErrorKind): NetError => {
	try {
		fn();
	} catch (error) {
		assert.ok(is_net_error(error, kind), `expected ${kind}, got ${String(error)}`);
		return error;
	}
	assert.fail('expected a NetError');
};

const assert_throws_type = (fn: () => unknown): void => {
	assert.throws(fn, TypeError);
};

// the whole printed text, so a value echoed in the message or a cause fails
const assert_host_refused = (handle: Net, host: string, detail: string): void => {
	try {
		handle.narrow({ hosts: [host] });
	} catch (error) {
		assert.instanceOf(error, TypeError);
		assert.strictEqual(format_error_detail(error), detail);
		return;
	}
	assert.fail(`expected a TypeError for ${host}`);
};

const assert_rejects_net_error = async (
	promise: Promise<unknown>,
	kind: NetErrorKind
): Promise<NetError> => {
	try {
		await promise;
	} catch (error) {
		assert.ok(is_net_error(error, kind), `expected ${kind}, got ${String(error)}`);
		return error;
	}
	assert.fail('expected a NetError');
};

// a handle reaching only `hosts`, chained from the root so every narrow is exercised
const narrowed = (hosts: Array<string>): Net => net.narrow({ hosts });

describe('handles', () => {
	test('`net` and a narrowed handle are frozen, their `fetch` an own frozen closure', () => {
		for (const handle of [net, narrowed(['127.0.0.1'])]) {
			assert.ok(Object.isFrozen(handle));
			assert.ok(Object.hasOwn(handle, 'fetch'));
			assert.ok(Object.isFrozen(handle.fetch));
			const proto = Object.getPrototypeOf(handle);
			assert.ok(Object.isFrozen(proto));
			assert.isNull(Object.getPrototypeOf(proto));
			assert.isUndefined((handle as any).then);
		}
	});

	test('a handle comes only from the module', () => {
		const ctor = Object.getPrototypeOf(net).constructor;
		assert_throws_type(() => new ctor(Symbol('forged'), null));
	});

	test('`NetError` and its prototype are frozen', () => {
		assert.ok(Object.isFrozen(NetError));
		assert.ok(Object.isFrozen(NetError.prototype));
	});

	test('`narrow` on a borrowed receiver throws `TypeError`', () => {
		const narrow = Object.getPrototypeOf(net).narrow;
		for (const receiver of [{ hosts: ['*'] }, {}, null, undefined]) {
			assert_throws_type(() => narrow.call(receiver, { hosts: ['localhost'] }));
		}
		assert_throws_type(() => narrow.call({ hosts: [] }, { hosts: [] }));
	});

	test('`fetch` destructures, and a receiver can never widen it', async () => {
		const { fetch } = narrowed(['127.0.0.1:1']);
		const refused = await assert_rejects_net_error(fetch('http://example.com/'), 'not_granted');
		assert.strictEqual(refused.message, 'not_granted: example.com:80');
		assert.strictEqual(
			(refused.cause as Error).message,
			"example.com:80 isn't in this net's hosts"
		);
		await assert_rejects_net_error(
			fetch.call({ hosts: ['example.com'] }, 'http://example.com/'),
			'not_granted'
		);
		await assert_rejects_net_error(fetch.call(net, 'http://example.com/'), 'not_granted');
	});

	test('`fetch` assigns to `typeof globalThis.fetch` and rejects rather than throws', async () => {
		const fetch: typeof globalThis.fetch = net.fetch;
		const promise = fetch('http://[bad');
		assert.instanceOf(promise, Promise);
		try {
			await promise;
			assert.fail('expected a TypeError');
		} catch (error) {
			assert.instanceOf(error, TypeError);
		}
	});
});

describe('narrow', () => {
	test('shrinks and never widens', () => {
		const any_port = narrowed(['localhost']);
		const one_port = any_port.narrow({ hosts: ['localhost:3000'] });
		assert.ok(any_port.narrow({ hosts: ['localhost'] }));
		assert.ok(one_port.narrow({ hosts: ['localhost:3000'] }));
		assert_net_error(() => one_port.narrow({ hosts: ['localhost'] }), 'not_granted');
		assert_net_error(() => one_port.narrow({ hosts: ['localhost:3001'] }), 'not_granted');
		assert_net_error(() => any_port.narrow({ hosts: ['example.com'] }), 'not_granted');
		assert_net_error(() => narrowed([]).narrow({ hosts: ['localhost'] }), 'not_granted');
	});

	test('an empty list reaches nothing', async () => {
		await assert_rejects_net_error(narrowed([]).fetch('http://127.0.0.1:1/'), 'not_granted');
	});

	test('reads only own `hosts`, by index, once', () => {
		const inherited = Object.create({ hosts: ['example.com'] });
		assert_throws_type(() => net.narrow(inherited));
		assert_throws_type(() => net.narrow(null as any));
		assert_throws_type(() => net.narrow({ hosts: 'localhost' } as any));
		// a proxy counts reads, its `length` and indexes the only keys touched
		let reads = 0;
		const hosts = new Proxy(['localhost'], {
			get: (target, key, receiver) => {
				if (key === 'length') reads++;
				return Reflect.get(target, key, receiver);
			}
		});
		assert.ok(net.narrow({ hosts }));
		assert.strictEqual(reads, 1);
	});

	test('names the refused host, never a whole URL', async () => {
		const error = await assert_rejects_net_error(
			narrowed(['localhost']).fetch('http://example.com:8080/path?token=secret'),
			'not_granted'
		);
		assert.strictEqual(error.target, 'example.com:8080');
		assert.notInclude(error.message, 'secret');
	});
});

describe('host spelling', () => {
	test('a `*` but one alone or before a name is a `TypeError`, however the host spells it', () => {
		for (const host of [
			'*.',
			'*..example.com',
			'*.*.com',
			'a.*.com',
			'*example.com',
			'a*.example.com',
			'exa*mple.com',
			'*:443',
			'%2a',
			'%2a.example.com',
			'%2A.example.com:8080',
			'exa%2ample.com',
			'\uff0a.example.com'
		]) {
			for (const handle of [net, narrowed(['example.com'])]) {
				assert_host_refused(
					handle,
					host,
					`a '*' in a host stands alone, for every host at a public address, or is the whole first part of a name, like '*.example.com': ${host}`
				);
			}
		}
	});

	test('a refusal never repeats a value that could hold a credential', () => {
		for (const host of [
			'https://user:secret@example.com',
			'user:secret@example.com',
			'user:secret',
			'example.com/?token=secret',
			// a `*` beside the credential
			'https://user:secret@*.example.com',
			'user:secret@*.example.com',
			'user:sec*ret@example.com',
			'user:sec*ret',
			'user:sec%2aret',
			'*.example.com/?token=secret'
		]) {
			for (const handle of [net, narrowed(['example.com'])]) {
				assert_host_refused(handle, host, 'a host is `hostname` or `hostname:port`');
			}
		}
	});

	test('anything but a host is a `TypeError`', () => {
		for (const host of [
			'',
			'.',
			'http://example.com',
			'example.com/path',
			'example.com?q',
			'example.com#f',
			'user@example.com',
			'exa\tmple.com',
			'example.com\x01',
			'exa mple.com',
			'exam\\ple.com',
			'example.com:',
			'example.com:port',
			'example.com:70000',
			'::1',
			'\ud800',
			1 as any,
			null as any,
			Object('example.com')
		]) {
			assert_throws_type(() => net.narrow({ hosts: [host] }));
		}
	});

	test('spellings of one name are one grant', () => {
		const groups = [
			['example.com', 'EXAMPLE.com', 'example.com.', 'ex%61mple.com'],
			['127.0.0.1', '127.1', '0x7f.0.0.1'],
			['[::1]', '[0:0:0:0:0:0:0:1]'],
			['example.com:8080', 'EXAMPLE.com.:8080']
		];
		for (const group of groups) {
			for (const parent of group) {
				for (const child of group) {
					assert.ok(narrowed([parent]).narrow({ hosts: [child] }), `${parent} covers ${child}`);
				}
			}
		}
		// two dots aren't one name
		assert_net_error(
			() => narrowed(['example.com']).narrow({ hosts: ['example.com..'] }),
			'not_granted'
		);
		assert_net_error(() => narrowed(['localhost']).narrow({ hosts: ['127.0.0.1'] }), 'not_granted');
	});

	test('`*.` before a name is every name under it, and never the name', async () => {
		for (const parent of ['*.example.com', '*.EXAMPLE.com.', '*.ex%61mple.com']) {
			const handle = narrowed([parent]);
			for (const child of [
				'*.example.com',
				'*.a.example.com:80',
				'a.example.com',
				'b.a.example.com'
			]) {
				assert.ok(handle.narrow({ hosts: [child] }), `${parent} covers ${child}`);
			}
			for (const child of ['example.com', 'evilexample.com', '*.com', '*.evilexample.com']) {
				assert_net_error(() => handle.narrow({ hosts: [child] }), 'not_granted');
			}
			await assert_rejects_net_error(handle.fetch('http://example.com/'), 'not_granted');
			await assert_rejects_net_error(handle.fetch('http://evilexample.com/'), 'not_granted');
		}
		const refused = assert_net_error(
			() => narrowed(['a.example.com']).narrow({ hosts: ['*.Example.com:80'] }),
			'not_granted'
		);
		assert.strictEqual(refused.target, '*.example.com:80');
		const one_port = narrowed(['*.example.com:80']);
		assert.ok(one_port.narrow({ hosts: ['a.example.com:80'] }));
		assert_net_error(() => one_port.narrow({ hosts: ['a.example.com'] }), 'not_granted');
		assert_net_error(() => one_port.narrow({ hosts: ['evilexample.com:80'] }), 'not_granted');
		assert_net_error(() => one_port.narrow({ hosts: ['*.example.com:81'] }), 'not_granted');
	});

	test('`*` alone is every host, and only a handle on every host narrows to it', async () => {
		for (const handle of [
			narrowed(['*']),
			narrowed(['*', 'a.test:80']),
			narrowed(['a.test', '*']),
			narrowed(['*']).narrow({ hosts: ['*'] })
		]) {
			for (const child of ['*', 'b.test', '*.b.test:80', 'localhost:3000', '[::1]', '*.com']) {
				assert.ok(handle.narrow({ hosts: [child] }), child);
			}
			// held, so the port `fetch` blocks is what's refused
			for (const url of ['http://b.test:25/', 'http://127.0.0.1:25/']) {
				const error = await handle.fetch(url).then(
					() => null,
					(e: unknown) => e
				);
				assert.instanceOf(error, TypeError, url);
			}
			await assert_rejects_net_error(handle.fetch('data:,x'), 'not_granted');
		}
		for (const handle of [
			narrowed([]),
			narrowed(['example.com', '*.com']),
			narrowed(['*']).narrow({ hosts: ['example.com'] }),
			create_child_net()
		]) {
			const refused = assert_net_error(() => handle.narrow({ hosts: ['*'] }), 'not_granted');
			assert.strictEqual(refused.target, '*');
			await assert_rejects_net_error(handle.fetch('http://*/'), 'not_granted');
		}
	});

	test('a hostname of many dots takes no more steps to refuse than one of few', () => {
		const handle = narrowed(['*.example.com', '*.example.org:80', 'a.test']);
		// how many string methods a refusal calls, a count where a time would vary
		const count_calls = (host: string): number => {
			const prototype = String.prototype as any;
			const names = Object.getOwnPropertyNames(prototype).filter(
				(name) => name !== 'constructor' && typeof prototype[name] === 'function'
			);
			const natives = names.map((name) => prototype[name]);
			let calls = 0;
			let refusal: unknown;
			names.forEach((name, i) => {
				const native = natives[i];
				prototype[name] = function (...args: Array<unknown>) {
					calls++;
					return Reflect.apply(native, this, args);
				};
			});
			try {
				handle.narrow({ hosts: [host] });
			} catch (error) {
				refusal = error;
			} finally {
				names.forEach((name, i) => (prototype[name] = natives[i]));
			}
			assert.ok(is_net_error(refusal, 'not_granted'));
			return calls;
		};
		// each longer than what follows a `*`, which a shorter one isn't compared with
		const few = count_calls('a.other.example.net');
		assert.isAbove(few, 0);
		assert.strictEqual(count_calls(`${'a.'.repeat(1000)}example.net`), few);
	});

	test('a name that ends in two dots keeps both', () => {
		for (const host of ['b.test..', '*.b.test..', 'b.test..:80']) {
			const refused = assert_net_error(
				() => narrowed(['a.test']).narrow({ hosts: [host] }),
				'not_granted'
			);
			assert.strictEqual(refused.target, host);
			assert.ok(narrowed([host]).narrow({ hosts: [host] }));
		}
	});

	test('an address has nothing under it', () => {
		for (const host of ['*.1.2.3.4', '*.4', '*.[::1]', '*.[::1]:80']) {
			assert_host_refused(net, host, 'a host is `hostname` or `hostname:port`');
		}
	});

	test('a default port is spelled and compared as a number', async () => {
		const grant_80 = narrowed(['127.0.0.1:80']);
		const grant_443 = narrowed(['127.0.0.1:443']);
		assert.ok(grant_80.narrow({ hosts: ['127.0.0.1:80'] }));
		assert_net_error(() => grant_80.narrow({ hosts: ['127.0.0.1:443'] }), 'not_granted');
		await assert_rejects_net_error(grant_443.fetch('http://127.0.0.1/'), 'not_granted');
		await assert_rejects_net_error(grant_80.fetch('https://127.0.0.1/'), 'not_granted');
		await assert_rejects_net_error(grant_80.fetch('http://127.0.0.1:81/'), 'not_granted');
	});

	test('a request host is compared with its trailing dot dropped', async () => {
		const handle = narrowed(['example.com']);
		await assert_rejects_net_error(handle.fetch('http://example.com../'), 'not_granted');
		await assert_rejects_net_error(handle.fetch('http://other.com./'), 'not_granted');
	});
});

describe('schemes', () => {
	test('only http and https, on every handle', async () => {
		for (const url of ['data:,x', 'blob:http://x/y', 'file:///etc/passwd', 'ftp://example.com/']) {
			for (const handle of [net, narrowed(['example.com'])]) {
				const error = await assert_rejects_net_error(handle.fetch(url), 'not_granted');
				const scheme = url.slice(0, url.indexOf(':') + 1);
				assert.strictEqual(error.target, scheme);
				assert.strictEqual((error.cause as Error).message, `${scheme} isn't http or https`);
			}
		}
	});
});

describe('granted URLs reach the send', () => {
	// the module copies `fetch` at load, so a fresh copy under a stub sends nothing anywhere
	const load_with_stub = async (): Promise<{ net: Net; sent: Array<string> }> => {
		const sent: Array<string> = [];
		vi.resetModules();
		vi.stubGlobal('fetch', async (request: Request) => {
			sent.push(request.url);
			return new Response('stubbed');
		});
		const { net: fresh } = await import('#lib/net.ts');
		return { net: fresh, sent };
	};

	afterEach(() => {
		vi.unstubAllGlobals();
		vi.resetModules();
	});

	test('a host grant matches its normalized spellings, any port', async () => {
		const { net: fresh, sent } = await load_with_stub();
		const handle = fresh.narrow({ hosts: ['EXAMPLE.com'] });
		await handle.fetch('http://example.com/a');
		await handle.fetch('https://example.com.:8443/b');
		await handle.fetch('http://EXAMPLE.COM/c');
		assert.deepEqual(sent, [
			'http://example.com/a',
			'https://example.com.:8443/b',
			'http://example.com/c'
		]);
	});

	test('a `*.` grant matches the names under it, at any depth', async () => {
		const { net: fresh, sent } = await load_with_stub();
		const handle = fresh.narrow({ hosts: ['*.example.com', '*.example.org:443'] });
		await handle.fetch('http://a.example.com:81/a');
		await handle.fetch('https://B.a.example.com./b');
		await handle.fetch('https://a.example.org/c');
		await assert_rejects_net_error(handle.fetch('http://a.example.org/d'), 'not_granted');
		await assert_rejects_net_error(handle.fetch('http://.example.com/e'), 'not_granted');
		assert.deepEqual(sent, [
			'http://a.example.com:81/a',
			'https://b.a.example.com./b',
			'https://a.example.org/c'
		]);
	});

	test('a port grant matches that port, a default spelled or not', async () => {
		const { net: fresh, sent } = await load_with_stub();
		const https_grant = fresh.narrow({ hosts: ['example.com:443'] });
		await https_grant.fetch('https://example.com/a');
		await https_grant.fetch('https://example.com:443/b');
		await assert_rejects_net_error(https_grant.fetch('http://example.com/c'), 'not_granted');
		await assert_rejects_net_error(https_grant.fetch('https://example.com:8443/d'), 'not_granted');
		const http_grant = fresh.narrow({ hosts: ['example.com:80'] });
		await http_grant.fetch('http://example.com/e');
		await assert_rejects_net_error(http_grant.fetch('https://example.com/f'), 'not_granted');
		assert.deepEqual(sent, [
			'https://example.com/a',
			'https://example.com/b',
			'http://example.com/e'
		]);
	});

	test('a granted IP and IPv6 literal match', async () => {
		const { net: fresh, sent } = await load_with_stub();
		const handle = fresh.narrow({ hosts: ['10.0.0.1', '[::1]:9000'] });
		await handle.fetch('http://10.0.0.1:1234/a');
		await handle.fetch('http://[::1]:9000/b');
		await assert_rejects_net_error(handle.fetch('http://[::1]:9001/c'), 'not_granted');
		assert.deepEqual(sent, ['http://10.0.0.1:1234/a', 'http://[::1]:9000/b']);
	});

	test('the root reaches any http(s) host', async () => {
		const { net: fresh, sent } = await load_with_stub();
		await fresh.fetch('https://anything.example/');
		assert.deepEqual(sent, ['https://anything.example/']);
	});
});
