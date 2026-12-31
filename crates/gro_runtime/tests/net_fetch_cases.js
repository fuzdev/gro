// What `net.fetch` does on both of gro's runtimes, a case each: the Node module
// (`src/test/net.parity.test.ts`) and the binary (`runtime/tests/net_fetch.rs`),
// each against servers of its own with the same routes. A case is given `net`, a
// handle of every host, and the origins `a` and `b`, two servers started for it,
// and `c`, one of the other scheme, and returns what it saw as JSON. Each is run
// by `http:` and by `https:`, and gives the same. What the Node module gives is in
// `net_fetch_expected.json`, and where the binary differs, with why, in
// `net_fetch_differences.json`, by each place's JSON pointer.
//
// The routes, on each server, every request recorded but one of `/seen`'s:
//
// - `/seen`: the requests since the last `/seen`, as JSON
// - `/to/<status>?<location>`: that status, with the rest percent-decoded as its
//   `Location`, or none for nothing after the path
// - `/policy/<names>?<location>`: a 302 with each of the names, joined with `|`, a
//   `Referrer-Policy` of its own
// - `/twice?<location>`: a 302 with that `Location` twice
// - `/count/<n>`: a 302 to `/count/<n - 1>`, or `counted` at 0
// - `/status/<status>`: that status, with `ok` for a body where it has one
// - `/bodiless/<status>`: that status, with no body and more codings than a body may have
// - `/headers`: two `Set-Cookie`, two `X-Many`, and a value of a byte past ASCII
// - `/drop`: nothing, the connection closed
// - `/short`: `abc` of a body said to be ten bytes, and the connection closed
// - `/coded/<codings>/<count>?<bytes>`: the bytes, percent-encoded each, with each of
//   the codings, joined with `|`, a `Content-Encoding` of its own, and the connection
//   closed with the last `<count>` of them unsent
// - `/open`: `abc` of a body with no length, ended by the connection's close
// - `/stall`: nothing, until the client leaves
// - `/half`: a head and `abc`, and no more until the client leaves
// - `/early`: a 200 before the request's body is read, then the rest of it
// - `/reset`: nothing, the connection reset with a big request's body unread
// - `/half_reset`: a head and `abc` of ten bytes, then the same
// - `/left`: how many clients have left `/stall` and `/half`
// - any other: `ok`

(() => {
	const read = async (response) => ({
		status: response.status,
		url: response.url,
		redirected: response.redirected,
		text: await response.text()
	});
	/** An error's `code`, but for undici's own, which name no error of the system's. */
	const system_code = (error) => (error?.code?.startsWith('UND_ERR_') ? undefined : error?.code);
	const failure = (error) => {
		if (!(error instanceof Error)) return { thrown: error };
		const shown = { name: error.name, message: error.message };
		if (error.kind !== undefined) shown.kind = error.kind;
		if (error.target !== undefined) shown.target = error.target;
		// why a connection failed is each runtime's to say
		if (error.message === 'fetch failed') {
			shown.has_cause = error.cause instanceof Error;
			const code = system_code(error.cause);
			if (code !== undefined) shown.code = code;
		} else if (error.cause !== undefined) shown.cause = error.cause.message;
		return shown;
	};
	const host_of = (origin) => origin.split('//')[1];
	const settled = (promise) => promise.then(read, failure);
	const thrown = (run) => {
		try {
			return { returned: typeof run() };
		} catch (error) {
			return failure(error);
		}
	};
	const seen = async (net, origin) => JSON.parse(await (await net.fetch(`${origin}/seen`)).text());
	/** Only a request's line and body. */
	const lines = async (net, origin) =>
		(await seen(net, origin)).map(({ method, path, body }) => [method, path, body]);
	const to = (status, location) => `/to/${status}?${encodeURIComponent(location)}`;
	const stream_of = (...chunks) =>
		new ReadableStream({
			pull(controller) {
				if (chunks.length === 0) controller.close();
				else controller.enqueue(new TextEncoder().encode(chunks.shift()));
			}
		});
	const left = async (net, origin, count) => {
		for (;;) {
			const text = await (await net.fetch(`${origin}/left`)).text();
			if (Number(text) >= count) return text;
			await new Promise((resolve) => setTimeout(resolve, 5));
		}
	};

	return {
		async status_and_method({ net, a }) {
			const got = {};
			for (const status of [300, 301, 302, 303, 304, 307, 308]) {
				for (const method of ['GET', 'HEAD', 'POST', 'PUT', 'DELETE', 'PATCH']) {
					const has_body = method !== 'GET' && method !== 'HEAD';
					const response = await net.fetch(a + to(status, '/next'), {
						method,
						body: has_body ? 'sent' : undefined,
						headers: { 'content-language': 'en', 'x-kept': 'yes' }
					});
					await response.text();
					got[`${status} ${method}`] = [response.status, response.redirected, await seen(net, a)];
				}
			}
			return got;
		},
		async credentials_leave_with_the_origin({ net, a, b }) {
			const headers = {
				Authorization: 'secret',
				cookie: 'secret',
				'proxy-authorization': 'secret',
				'x-kept': 'yes'
			};
			const got = {};
			const go = async (name, location) => {
				await (await net.fetch(a + to(307, location), { headers })).text();
				got[name] = { a: await seen(net, a), b: await seen(net, b) };
			};
			await go('same', '/next');
			await go('across', `${b}/next`);
			await go('there_and_back', b + to(307, `${a}/next`));
			return got;
		},
		async a_redirect_out_of_the_hosts({ net, a, b }) {
			const only = net.narrow({ hosts: [host_of(a)] });
			const got = [];
			for (const location of [`${b}/next`, 'http://b.test/x?secret', 'ftp://b.test/', 'data:,x']) {
				got.push(await settled(only.fetch(a + to(302, location))));
			}
			return { got, a: await lines(net, a), b: await lines(net, b) };
		},
		async a_url_out_of_the_hosts({ net, a, b }) {
			const only = net.narrow({ hosts: [host_of(a)] });
			const got = [];
			for (const url of [
				b,
				'http://b.test/x?secret#secret',
				'https://b.test:8443/',
				'http://[::1]:81/',
				'data:,secret',
				'file:///etc/passwd',
				'blob:http://b.test/secret',
				'ws://b.test/'
			]) {
				got.push(await settled(only.fetch(url)));
			}
			return { got, b: await lines(net, b) };
		},
		async hosts_under_a_name({ net, a, b }) {
			const names = ['*.b.test', '*.c.test:25', '*.b\u00dccher.test.'];
			const only = net.narrow({ hosts: [host_of(a), ...names] });
			const got = {};
			// a port `fetch` blocks fails with no lookup, and only once its host is held
			for (const url of [
				'http://api.b.test:25/',
				'http://x.api.b.test:25/',
				'http://API.B.test.:25/',
				'http://*.b.test:25/',
				'http://b.test:25/',
				'http://b.test.:25/',
				'http://evilb.test:25/',
				'http://.b.test:25/',
				'http://api.b.test:22/',
				'http://api.b.test..:25/',
				'http://api.b.test.evil.test:25/',
				'http://api.c.test:25/',
				'http://api.c.test:22/',
				'http://c.test:25/',
				'http://evilc.test:25/',
				'http://x.b\u00fccher.test:25/',
				'http://127.0.0.1:25/'
			]) {
				const redirected = await settled(only.fetch(a + to(302, url)));
				got[url] = [await settled(only.fetch(url)), redirected];
			}
			return { got, b: await lines(net, b) };
		},
		narrow_under_a_name({ net }) {
			const got = {};
			for (const [parent, ...children] of [
				['*.b.test', '*.b.test', '*.b.test:80', '*.api.b.test', 'api.b.test', 'x.api.b.test:80'],
				['*.b.test', 'b.test', '*.test', '*.evilb.test', 'evilb.test', '127.0.0.1', '*'],
				['*.b.test:80', '*.b.test:80', '*.api.b.test:80', '*.b.test', '*.b.test:81', 'a.b.test'],
				['b.test', '*.b.test', '*.b.test:80'],
				['api.b.test', '*.b.test', '*.api.b.test'],
				['*.test', '*.b.test', 'b.test', 'test'],
				['*.localhost', 'app.localhost', 'localhost'],
				['*', '*', 'b.test', '*.b.test:80', 'localhost', '127.0.0.1:80', '*:80', '%2a'],
				['b.test', '*']
			]) {
				const handle = net.narrow({ hosts: [parent] });
				for (const child of children) {
					got[`${parent} to ${child}`] = thrown(() => handle.narrow({ hosts: [child] }));
				}
			}
			// what's before the name is a literal `*.`, and what's after it no address
			for (const host of [
				'*.EXAMPLE.com.:080',
				'*.com',
				'*.xn--bcher-kva.example',
				'*.\u05d0.test',
				'*',
				'*.',
				'*..',
				'*.:80',
				'*..b.test',
				'*.%2eb.test',
				'*.*.com',
				'a.*.com',
				'*github.com',
				'a*.example.com',
				'%2a.b.test',
				'\uff0a.b.test',
				'*\u3002b.test',
				'*.1.2.3.4',
				'*.4',
				'*.0x7f.1',
				'*.[::1]',
				'*.[::1]:80',
				'*.::1',
				'*.b.test:',
				'*.b.test/secret',
				'secret@*.b.test',
				'*.%2f'
			]) {
				got[host] = thrown(() => net.narrow({ hosts: [host] }));
			}
			return Promise.resolve(got);
		},
		async narrow_to_every_host({ net, a }) {
			const every = net.narrow({ hosts: ['*'] });
			const got = {};
			for (const [name, handle] of Object.entries({
				every,
				every_again: every.narrow({ hosts: ['*'] }),
				every_and_a: net.narrow({ hosts: ['*', host_of(a)] }),
				a_and_every: net.narrow({ hosts: [host_of(a), '*'] }),
				a_of_every: every.narrow({ hosts: [host_of(a)] })
			})) {
				// a port `fetch` blocks fails with no lookup, and only once its host is held
				got[name] = {
					held: [
						await settled(handle.fetch('http://b.test:25/')),
						await settled(handle.fetch('http://127.0.0.1:25/')),
						await settled(handle.fetch('data:,secret'))
					],
					a: await settled(handle.fetch(`${a}/ok`)),
					narrowed: thrown(() => handle.narrow({ hosts: ['*'] }))
				};
			}
			return got;
		},
		async a_url_at_fault({ net, a }) {
			const got = [];
			for (const [url, init] of [
				['/relative?secret'],
				['http://[secret'],
				['http://user:secret@b.test/'],
				['http://user@b.test/'],
				[`${a}/ok`, { referrer: '/secret' }],
				[`${a}/ok`, { referrer: '' }],
				[`${a}/ok`, { referrer: 'about:client' }],
				[`${a}/ok`, { referrer: `${a}/from` }],
				['http://[secret', { referrer: '/secret' }],
				['http://user:secret@b.test/', { referrer: '/secret' }],
				['data:,x', { referrer: '/secret' }]
			]) {
				got.push(await settled(net.fetch(url, init)));
			}
			return { got, a: await lines(net, a) };
		},
		async locations({ net, a, b }) {
			const got = {};
			for (const location of [
				'next',
				'../next',
				'?query',
				'/next#theirs',
				`//${host_of(b)}/next`,
				'  /spaced ',
				'/caf\u00e9',
				`${a}/next#theirs`,
				'http://[bad',
				`${b.replace('//', '//user:secret@')}/next`,
				`${b.replace('//', '//user@')}/next`,
				`${b.replace('//', '//@')}/next`,
				'///b.test/next'
			]) {
				got[location] = await settled(net.fetch(`${a + to(302, location)}#ours`));
			}
			got.none = await settled(net.fetch(`${a}/to/302`));
			got.twice = await settled(net.fetch(`${a}/twice?${encodeURIComponent('/next')}`));
			return { got, a: (await lines(net, a)).map((line) => line[1]), b: await lines(net, b) };
		},
		async too_many({ net, a }) {
			return [
				await settled(net.fetch(`${a}/count/20`)),
				(await lines(net, a)).length,
				await settled(net.fetch(`${a}/count/21`)),
				(await lines(net, a)).length
			];
		},
		async redirect_modes({ net, a, b }) {
			const manual = await net.fetch(a + to(302, `${b}/next`), { redirect: 'manual' });
			const refused = net.narrow({ hosts: [host_of(a)] });
			const unread = await refused.fetch(a + to(302, `${b}/next`), { redirect: 'manual' });
			return {
				manual: [manual.status, manual.type, manual.redirected, manual.headers.get('location')],
				unread: [unread.status, unread.headers.get('location')],
				error: await settled(net.fetch(a + to(302, '/next'), { redirect: 'error' })),
				error_with_none: await settled(net.fetch(`${a}/ok`, { redirect: 'error' })),
				b: await lines(net, b)
			};
		},
		async bodies_sent_again({ net, a, b }) {
			const got = {};
			const post = (name, body, status = 307) =>
				settled(
					net.fetch(a + to(status, `${b}/next`), { method: 'POST', body, duplex: 'half' })
				).then(async (response) => {
					got[name] = [response, await seen(net, a), await seen(net, b)];
				});
			await post('string', 'text \u00e9');
			await post('bytes', new Uint8Array([97, 98]));
			await post('buffer', new Uint8Array([97, 98]).buffer);
			await post('blob', new Blob(['ab'], { type: 'text/x' }));
			await post('params', new URLSearchParams({ a: 'b c' }));
			await post('empty', '');
			await post('stream', stream_of('a', 'b'));
			await post('stream_308', stream_of('a', 'b'), 308);
			await post('stream_303', stream_of('a', 'b'), 303);
			return got;
		},
		// a boundary is random, and of another length on each runtime
		async forms_sent_again({ net, a, b }) {
			const got = {};
			const sent = (requests) =>
				requests.map(({ method, headers, framing, body }) => {
					const boundary = headers['content-type'].split('boundary=')[1];
					const type = headers['content-type'].replace(boundary, 'B');
					const is_whole = Number(framing) === new TextEncoder().encode(body).length;
					return { method, type, is_whole, body: body.replaceAll(boundary, 'B') };
				});
			const post = async (name, value) => {
				const form = new FormData();
				form.append('a\n"', 'b\nc');
				form.append('d', value);
				const response = await settled(
					net.fetch(a + to(307, `${b}/next`), { method: 'POST', body: form })
				);
				got[name] = [response, sent(await seen(net, a)), sent(await seen(net, b))];
			};
			await post('text', '\u00e9');
			await post('file', new File(['\u00e9'], 'f.txt', { type: 'text/x' }));
			return got;
		},
		async framing({ net, a }) {
			const got = {};
			const post = async (name, init) => {
				await (await net.fetch(`${a}/ok`, { method: 'POST', ...init })).text();
				got[name] = await seen(net, a);
			};
			await post('none', {});
			await post('empty', { body: '' });
			await post('text', { body: 'text' });
			await post('stream', { body: stream_of('ab', 'c'), duplex: 'half' });
			await post('no_chunk', { body: stream_of(), duplex: 'half' });
			await post('delete', { method: 'DELETE' });
			await post('patch', { method: 'PATCH' });
			await post('lower', { method: 'put', body: 'x' });
			await post('own', { method: 'PURGE' });
			return got;
		},
		async headers_sent({ net, a }) {
			const got = {};
			const go = async (name, headers, init) => {
				got[name] = [
					(await settled(net.fetch(`${a}/ok`, { headers, ...init }))).status ?? 'failed',
					await seen(net, a)
				];
			};
			await go('joined', [
				['X-Many', '1'],
				['x-many', '2'],
				['Cookie', 'a=1'],
				['cookie', 'b=2']
			]);
			await go('ours', {
				host: 'b.test',
				connection: 'x-kept',
				'content-length': '7',
				'x-kept': '1'
			});
			const post = (body) => ({ method: 'POST', body, duplex: 'half' });
			for (const name of ['transfer-encoding', 'keep-alive', 'upgrade', 'expect']) {
				await go(name, { [name]: '1' });
				await go(`${name}, text`, { [name]: '1' }, post('abc'));
			}
			for (const length of ['3', '03', '4', 'x', '3, 3', '']) {
				await go(`length ${length}`, { 'content-length': length }, post('abc'));
			}
			await go('length of none', { 'content-length': '3' }, { method: 'POST' });
			await go('length x of none', { 'content-length': 'x' });
			await go('length of a stream', { 'content-length': '3' }, post(stream_of('ab', 'c')));
			await go('length x of a stream', { 'content-length': 'x' }, post(stream_of('abc')));
			// neither has the server get a whole request, whose answer could come first
			got['wrong lengths of a stream'] = [];
			for (const length of ['1', '4']) {
				const headers = { 'content-length': length };
				got['wrong lengths of a stream'].push(
					await settled(net.fetch(`${a}/ok`, { headers, ...post(stream_of('ab', 'c')) }))
				);
			}
			for (const status of [303, 307]) {
				const headers = { 'content-length': '3' };
				await settled(net.fetch(a + to(status, '/next'), { headers, ...post('abc') }));
				got[`length on a ${status}`] = await seen(net, a);
			}
			await go('joined with none', [
				['x-many', '1'],
				['x-many', ''],
				['cookie', 'a=1'],
				['cookie', '']
			]);
			await go('accept', { accept: 'text/x' });
			await go('latin', { 'x-latin': '\u00e9' });
			await go('typed', { 'content-type': 'text/x' }, { method: 'POST', body: 'x' });
			for (const cache of ['default', 'no-store', 'reload', 'no-cache', 'force-cache']) {
				await go(cache, {}, { cache });
			}
			await go('no-store, own', { 'Cache-Control': 'mine', pragma: 'mine' }, { cache: 'no-store' });
			await go('no-cache, own', { 'cache-control': 'mine' }, { cache: 'no-cache' });
			await go('force-cache, if-match', { 'if-match': '"x"' }, { cache: 'force-cache' });
			for (const name of [
				'if-modified-since',
				'if-none-match',
				'if-unmodified-since',
				'if-match',
				'if-range'
			]) {
				await go(name, { [name]: '"x"' });
			}
			return got;
		},
		async referrers({ net, a, b }) {
			const got = {};
			const referer = ({ path, headers }) => [path.split('?')[0], headers.referer ?? null];
			const go = async (name, url, init) => {
				await (await net.fetch(url, init)).text();
				got[name] = {
					a: (await seen(net, a)).map(referer),
					b: (await seen(net, b)).map(referer)
				};
			};
			const from = `${a.replace('//', '//me:secret@')}/from?q#secret`;
			for (const referrerPolicy of [
				'',
				'no-referrer',
				'no-referrer-when-downgrade',
				'same-origin',
				'origin',
				'strict-origin',
				'origin-when-cross-origin',
				'strict-origin-when-cross-origin',
				'unsafe-url'
			]) {
				await go(`same ${referrerPolicy}`, `${a}/ok`, { referrer: from, referrerPolicy });
				await go(`across ${referrerPolicy}`, `${b}/ok`, { referrer: from, referrerPolicy });
			}
			for (const referrer of ['', 'about:client', 'data:,secret', 'mailto:secret@b.test']) {
				await go(`of ${referrer}`, `${a}/ok`, { referrer, referrerPolicy: 'unsafe-url' });
			}
			await go('of another', `${a}/ok`, { referrer: 'http://b.test/from?secret' });
			for (const length of [4096, 4097]) {
				const referrer = `${a}/`.padEnd(length, 'x');
				await net.fetch(`${a}/ok`, { referrer });
				got[`length ${length}`] = (await seen(net, a))[0].headers.referer === referrer;
			}

			await go('there and back', a + to(302, b + to(302, `${a}/ok`)), { referrer: from });
			for (const names of ['no-referrer', 'no-referrer, unsafe-url, later', 'origin|no-referrer']) {
				const url = `${a}/policy/${encodeURIComponent(names)}?${encodeURIComponent(`${b}/ok`)}`;
				await go(`policy ${names}`, url, { referrer: from });
			}

			const headers = { referer: 'mine' };
			await go('beside a header', a + to(302, `${b}/ok`), { referrer: from, headers });
			await go('a header alone', a + to(302, `${b}/ok`), { headers });
			await go('a header, no-referrer', `${a}/ok`, {
				referrer: from,
				referrerPolicy: 'no-referrer',
				headers
			});

			const request = (init) => new Request(`${a}/ok`, { referrer: from, ...init });
			await go('request', request());
			await go('clone', request({ referrerPolicy: 'origin' }).clone());
			await go('of a request', new Request(request({ referrerPolicy: 'origin' })));
			await go('empty init', request(), {});
			await go('undefined init', request(), { method: undefined });
			for (const init of [
				{ headers: {} },
				{ keepalive: false },
				{ window: null },
				{ body: null },
				{ priority: 'low' },
				{ credentials: 'omit' },
				{ referrerPolicy: 'origin' }
			]) {
				await go(`init of ${Object.keys(init)}`, request(), init);
			}
			got.invalid = await settled(net.fetch(`${a}/ok`, { referrer: '/secret' }));
			got.invalid_request = thrown(() => request({ referrer: '/secret' })).name;
			return got;
		},
		async schemes({ net, a, c }) {
			const [http, https] = a.startsWith('https') ? [c, a] : [a, c];
			const shown = (value) => {
				let text = JSON.stringify(value);
				for (const [origin, name] of [
					[http, '<http>'],
					[https, '<https>']
				]) {
					text = text.replaceAll(origin, name).replaceAll(encodeURIComponent(origin), name);
				}
				return JSON.parse(text);
			};
			const got = {};
			const go = async (name, url, init) => {
				const response = await settled(net.fetch(url, init));
				const requests = [...(await seen(net, http)), ...(await seen(net, https))];
				got[name] = shown([response, requests.map(({ path, headers }) => [path, headers])]);
			};
			const headers = { authorization: 'secret', 'x-kept': 'yes' };
			await go('up', http + to(302, `${https}/next`), { headers, referrer: `${http}/from` });
			await go('down', https + to(302, `${http}/next`), { headers, referrer: `${https}/from` });
			await go('down, manual', https + to(302, `${http}/next`), { redirect: 'manual' });
			for (const referrerPolicy of [
				'',
				'no-referrer-when-downgrade',
				'same-origin',
				'origin',
				'strict-origin',
				'origin-when-cross-origin',
				'strict-origin-when-cross-origin',
				'unsafe-url'
			]) {
				for (const [name, from, url] of [
					['up', http, https],
					['down', https, http]
				]) {
					const init = { referrer: `${from}/from?q`, referrerPolicy };
					await go(`${name} ${referrerPolicy}`, `${url}/ok`, init);
				}
			}
			return got;
		},
		async cache_at_each_hop({ net, a, b }) {
			const request = new Request(a + to(302, `${b}/next`), { cache: 'no-store' });
			await (await net.fetch(new Request(request).clone())).text();
			return { a: await seen(net, a), b: await seen(net, b) };
		},
		async async_iterable_bodies({ net, a, b }) {
			const ran = [];
			class Lines {
				async *[Symbol.asyncIterator]() {
					try {
						yield new Uint8Array([97]);
						yield 'b';
					} finally {
						ran.push('ended');
					}
				}
				toString() {
					ran.push('stringified');
					return 'text';
				}
			}
			const failing = async function* () {
				yield 'a';
				throw new RangeError('mine');
			};
			const got = {};
			for (const [name, make] of Object.entries({
				generator: () => new Lines()[Symbol.asyncIterator](),
				instance: () => new Lines(),
				function: () =>
					Object.assign(() => {}, {
						[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
					}),
				in_a_request: () => new Lines(),
				method_undefined: () => ({ [Symbol.asyncIterator]: undefined }),
				stream: () => stream_of('a'),
				string_object: () => new String('text'),
				array: () => ['a', 'b']
			})) {
				const init = { method: 'POST', body: make(), duplex: 'half' };
				const url = `${a}/ok`;
				got[name] = [
					await settled(
						name === 'in_a_request' ? net.fetch(new Request(url, init)) : net.fetch(url, init)
					),
					(await seen(net, a)).map(({ body, headers, framing }) => [
						body,
						headers['content-type'] ?? null,
						framing
					])
				];
			}
			got.failing = await settled(
				net.fetch(`${a}/ok`, { method: 'POST', body: failing(), duplex: 'half' })
			);
			for (const status of [303, 307]) {
				got[status] = await settled(
					net.fetch(a + to(status, `${b}/ok`), {
						method: 'POST',
						body: new Lines(),
						duplex: 'half'
					})
				);
			}
			return { got, ran };
		},
		async a_request_as_input({ net, a }) {
			const request = new Request(`${a}/ok`, {
				method: 'POST',
				body: 'theirs',
				headers: { 'x-from': 'request' }
			});
			const kept = request.clone();
			const first = await settled(net.fetch(request));
			const used = request.bodyUsed;
			const again = await settled(net.fetch(request));
			const changed = await settled(
				net.fetch(kept, { method: 'PUT', body: 'ours', headers: { 'x-from': 'init' } })
			);
			return {
				first,
				used,
				again: again.name,
				changed,
				url: await settled(net.fetch(new URL(`${a}/a_url`))),
				sent: await seen(net, a)
			};
		},
		async responses({ net, a }) {
			const got = {};
			for (const status of [200, 201, 204, 205, 304, 404, 500, 599]) {
				const response = await net.fetch(`${a}/status/${status}`);
				got[status] = [
					response.ok,
					response.statusText,
					response.body === null,
					await response.text()
				];
			}
			const response = await net.fetch(`${a}/headers`);
			got.headers = [
				response.headers.get('x-many'),
				response.headers.get('x-latin'),
				response.headers.getSetCookie()
			];
			got.immutable = thrown(() => response.headers.set('x', 'y')).name;
			const head = await net.fetch(`${a}/ok`, { method: 'HEAD' });
			got.head = [head.status, head.body === null];
			got.open = await settled(net.fetch(`${a}/open`));
			return got;
		},
		async codings({ net, a }) {
			const text = 'hello hello hello world';
			// what Node's encoders make of it
			const hex = {
				text: Array.from(text, (c) => c.charCodeAt(0).toString(16)).join(''),
				gzip: '1f8b0800000000000003cb48cdc9c957c84022cbf38b72520026e65a8117000000',
				zlib: '789ccb48cdc9c957c84022cbf38b725200687d08c5',
				deflate: 'cb48cdc9c957c84022cbf38b725200',
				br: '1b1600f88d946ede445586966c206f35483c7540098923',
				gzip_br: '0b10801f8b0800000000000003cb48cdc9c957c84022cbf38b72520026e65a811700000003',
				zstd: '28b52ffd20178d00005868656c6c6f20776f726c640100e14a11'
			};
			hex.bad_sum = hex.gzip.replace('26e65a81', '26e65a82');
			hex.cut = hex.gzip.slice(0, -18);
			const got = {};
			const go = async (name, codings, bytes, { unsent = 0, ...init } = {}) => {
				const url = `${a}/coded/${encodeURIComponent(codings)}/${unsent}?${bytes.replace(/../g, '%$&')}`;
				try {
					const response = await net.fetch(url, init);
					const { headers } = response;
					const head = [headers.get('content-encoding'), headers.get('content-length')];
					const read = await response.bytes().then(
						(read) => {
							const characters = String.fromCharCode(...read);
							const as_hex = Array.from(read, (byte) => byte.toString(16).padStart(2, '0'));
							return as_hex.join('') === bytes ? 'as sent' : characters;
						},
						(error) => ({ failed: error.name })
					);
					got[name] = [...head, read];
				} catch (error) {
					got[name] = failure(error);
				}
			};
			await go('gzip', 'gzip', hex.gzip);
			await go('x-gzip', 'x-gzip', hex.gzip);
			await go('any case', 'GZip', hex.gzip);
			await go('deflate', 'deflate', hex.zlib);
			await go('deflate, bare', 'deflate', hex.deflate);
			await go('br', 'br', hex.br);
			await go('two', 'gzip, br', hex.gzip_br);
			await go('two headers', 'gzip|br', hex.gzip_br);
			await go('zstd', 'zstd', hex.zstd);
			for (const name of ['compress', 'identity, gzip', 'gzip, other', 'gzip,', 'gzip;q=1', '']) {
				await go(`none of ${name}`, name, hex.gzip);
			}
			await go('five', 'other, gzip, gzip, gzip, gzip', hex.gzip);
			await go('six', 'gzip, gzip, gzip, gzip, gzip, gzip', hex.gzip);
			await go('six, HEAD', 'gzip, gzip, gzip, gzip, gzip, gzip', hex.gzip, { method: 'HEAD' });
			await go('HEAD', 'gzip', hex.gzip, { method: 'HEAD' });
			await go('POST', 'gzip', hex.gzip, { method: 'POST', body: 'x' });
			await go('empty', 'gzip', '');
			await go('members', 'gzip', hex.gzip + hex.gzip);
			await go('padded', 'gzip', `${hex.gzip}00000102`);
			await go('br and more', 'br', `${hex.br}0102`);
			await go('gzip and more', 'gzip', `${hex.gzip}0102`);
			await go('gzip and half a start', 'gzip', `${hex.gzip}1f`);
			// a copy from before the first byte
			await go('deflate, too far back', 'deflate', 'ab840472585e0b5eb01d736c1b00');
			await go('not gzip', 'gzip', hex.text);
			await go('not deflate', 'deflate', hex.text);
			await go('not br', 'br', hex.text);
			await go('bad sum', 'gzip', hex.bad_sum);
			await go('cut', 'gzip', hex.cut);
			await go('cut br', 'br', hex.br.slice(0, -4));
			await go('cut second member', 'gzip', hex.gzip + hex.cut);
			await go('closed', 'gzip', hex.gzip, { unsent: 9 });
			await go('closed at the end', 'gzip', `${hex.gzip}00`, { unsent: 1 });
			for (const status of [204, 205, 304]) {
				got[status] = await settled(net.fetch(`${a}/bodiless/${status}`));
			}
			await seen(net, a);
			for (const headers of [
				{},
				{ 'accept-encoding': 'identity' },
				{ 'Accept-Encoding': '' },
				{ range: 'bytes=0-1' },
				{ range: 'bytes=0-1', 'accept-encoding': 'br' }
			]) {
				await go(JSON.stringify(headers), 'gzip', hex.gzip, { headers });
			}
			got.asked = (await seen(net, a)).map(({ headers }) => headers);
			return got;
		},
		async failures({ net, a }) {
			const got = {};
			got.drop = await settled(net.fetch(`${a}/drop`));
			got.closed = await settled(net.fetch('http://127.0.0.1:2/'));
			got.blocked = await settled(net.fetch('http://127.0.0.1:25/'));
			got.blocked_hop = await settled(net.fetch(a + to(302, 'http://127.0.0.1:25/')));
			const big = { method: 'POST', body: new Uint8Array(1 << 18) };
			got.reset = await settled(net.fetch(`${a}/reset`, big));
			// more than the kernel holds, so a write is what waits
			const bigger = { method: 'POST', body: new Uint8Array(1 << 25) };
			got.reset_as_it_s_sent = await settled(net.fetch(`${a}/reset`, bigger));
			const reset = await net.fetch(`${a}/half_reset`, big);
			got.half_reset = await reset.text().then(
				() => 'read',
				(error) => [error.name, error.cause?.code]
			);
			const short = await net.fetch(`${a}/short`);
			got.short = await short.text().then(
				() => 'read',
				(error) => error.name
			);
			return got;
		},
		async a_failure_no_read_waits_for({ net, a }) {
			const got = {};
			const why = (error) =>
				error instanceof Error ? [error.name, system_code(error.cause)] : [error];
			const take = async (reader) =>
				new TextDecoder().decode((await reader.read(new Uint8Array(8))).value);
			for (const mode of [undefined, 'byob']) {
				const go = async (name, path, { reads, init, of = (response) => response, then }) => {
					const response = of(await net.fetch(a + path, init));
					const reader = response.body.getReader({ mode });
					const read = [];
					for (let i = 0; i < reads; i++) read.push(await take(reader));
					const closed = reader.closed.then(() => 'closed', why);
					then?.(reader);
					got[`${name} ${mode}`] = [...read, await closed];
					if (!response.body.locked) await response.body.cancel();
				};
				const reset = { method: 'POST', body: new Uint8Array(1 << 18) };
				await go('reset', '/half_reset', { reads: 1, init: reset });
				await go('short', '/short', { reads: 1 });
				const of = (response) => response.clone();
				await go('reset, a clone', '/half_reset', { reads: 1, init: reset, of });
				const controller = new AbortController();
				const init = { signal: controller.signal };
				const abort = () => controller.abort('why');
				await go('aborted', '/half', { reads: 1, init, then: abort });
				await go('cancelled', '/half', { reads: 1, then: (reader) => void reader.cancel() });
				await go('released', '/half', { reads: 1, then: (reader) => reader.releaseLock() });
				await go('ended', '/ok', { reads: 2 });
			}
			return got;
		},
		async a_stream_that_fails({ net, a }) {
			const mine = new RangeError('mine');
			const error = await net
				.fetch(`${a}/ok`, {
					method: 'POST',
					duplex: 'half',
					body: new ReadableStream({
						pull() {
							throw mine;
						}
					})
				})
				.catch((error) => error);
			let fail;
			const body = new ReadableStream({
				start(controller) {
					controller.enqueue(new Uint8Array([97]));
					fail = () => controller.error(mine);
				}
			});
			const early = await net.fetch(`${a}/early`, { method: 'POST', body, duplex: 'half' });
			fail();
			const after = await early.text().catch((error) => error);
			return [failure(error), error.cause === mine, [after.name, after.cause === mine]];
		},
		async aborted_before({ net, a, b }) {
			const reason = { mine: true };
			const signal = AbortSignal.abort(reason);
			const only = net.narrow({ hosts: [host_of(a)] });
			const cancelled = [];
			const body = new ReadableStream({
				cancel(reason) {
					cancelled.push(reason);
				}
			});
			return {
				fetch: await settled(net.fetch(`${a}/ok`, { signal })),
				is_same: (await net.fetch(`${a}/ok`, { signal }).catch((error) => error)) === reason,
				request: await settled(net.fetch(new Request(`${a}/ok`, { signal }))),
				of_nothing: (await settled(net.fetch(`${a}/ok`, { signal: AbortSignal.abort() }))).name,
				not_granted: await settled(only.fetch(`${b}/ok`, { signal })),
				bad_url: await settled(net.fetch('nope', { signal })),
				stream: await settled(
					net.fetch(`${a}/ok`, { method: 'POST', body, duplex: 'half', signal })
				),
				cancelled,
				refused_streams: await Promise.all(
					[b, 'http://127.0.0.1:25/'].map(async (url) => {
						const body = stream_of('kept');
						const from = url === b ? only : net;
						await from.fetch(url, { method: 'POST', body, duplex: 'half' }).catch(() => {});
						return [body.locked, body.locked ? null : await new Response(body).text()];
					})
				),
				sent: await lines(net, a)
			};
		},
		async aborted_during({ net, a }) {
			const got = {};
			const from = Number(await (await net.fetch(`${a}/left`)).text());
			const controller = new AbortController();
			const pending = settled(net.fetch(`${a}/stall`, { signal: controller.signal }));
			// the request is there
			while ((await lines(net, a)).every((line) => line[1] !== '/stall')) {}
			controller.abort('why');
			got.head = await pending;
			await left(net, a, from + 1);

			const reading = new AbortController();
			const response = await net.fetch(`${a}/half`, { signal: reading.signal });
			const text = response.text().catch((error) => error);
			reading.abort('later');
			got.body = await text;
			await left(net, a, from + 2);

			const unread = new AbortController();
			const never = await net.fetch(`${a}/half`, { signal: unread.signal });
			unread.abort('unread');
			got.unread = await never.text().catch((error) => error);
			await left(net, a, from + 3);

			const cancelled = await net.fetch(`${a}/half`);
			await cancelled.body.cancel();
			await left(net, a, from + 4);

			const timed = await net
				.fetch(`${a}/stall`, { signal: AbortSignal.timeout(20) })
				.catch((error) => error.name);
			got.timed = timed;
			await left(net, a, from + 5);

			const over = new AbortController();
			const whole = await net.fetch(`${a}/ok`, { signal: over.signal });
			got.read = await whole.text();
			over.abort('too late');
			return got;
		},
		async aborted_with_a_stream({ net, a }) {
			const controller = new AbortController();
			let pulls = 0;
			const body = new ReadableStream({
				pull(stream) {
					if (pulls++ === 0) stream.enqueue(new Uint8Array([97]));
					else controller.abort('why');
				}
			});
			const got = await settled(
				net.fetch(`${a}/stall`, { method: 'POST', body, duplex: 'half', signal: controller.signal })
			);
			return got;
		},
		async an_early_answer({ net, a }) {
			let close;
			const body = new ReadableStream({
				start(controller) {
					controller.enqueue(new Uint8Array([97]));
					close = () => {
						controller.enqueue(new Uint8Array([98]));
						controller.close();
					};
				}
			});
			const response = await net.fetch(`${a}/early`, { method: 'POST', body, duplex: 'half' });
			const { status } = response;
			close();
			return [status, await response.text()];
		},
		async handles({ net, a, b }) {
			const host = host_of(a);
			const only = net.narrow({ hosts: [host] });
			const { fetch } = only;
			const descriptor = Object.getOwnPropertyDescriptor(only, 'fetch');
			const array = ['b.test'];
			const kept = net.narrow({ hosts: array });
			array[0] = 'c.test';
			return {
				detached: await settled(fetch(`${a}/ok`)),
				is_frozen: [Object.isFrozen(net), Object.isFrozen(only), Object.isFrozen(fetch)],
				keys: Reflect.ownKeys(only),
				descriptor: [descriptor.writable, descriptor.enumerable, descriptor.configurable],
				fetch: [fetch.name, fetch.length, typeof fetch.prototype],
				own: net.fetch !== only.fetch,
				narrow: [net.narrow.name, net.narrow.length],
				within: typeof only.narrow({ hosts: [host] }).fetch,
				nothing: await settled(net.narrow({ hosts: [] }).fetch(`${a}/ok`)),
				wider: thrown(() => only.narrow({ hosts: [host_of(b)] })),
				any_port: thrown(() => only.narrow({ hosts: ['127.0.0.1'] })),
				copied: thrown(() => kept.narrow({ hosts: ['c.test'] })).name,
				spelled: typeof net.narrow({ hosts: ['B.test.:80'] }).narrow({ hosts: ['b.test:80'] }),
				given: [
					undefined,
					null,
					'b.test',
					['b.test'],
					{},
					{ hosts: 'b.test' },
					{ hosts: { length: 0 } },
					{ hosts: [1] },
					{ hosts: ['*'] },
					{ hosts: ['b.*.test'] },
					{ hosts: ['http://user:secret@b.test/'] },
					{ hosts: ['b.test/secret'] },
					{ hosts: ['b.test:99999'] },
					{ hosts: [''] },
					{ hosts: ['b.test', 'secret secret'] }
				].map((options) => thrown(() => net.narrow(options)))
			};
		},
		async inherited_init({ net, a, b }) {
			// what a program puts on `Object.prototype` is a default of every init,
			// as WebIDL reads one, and never what a fetch is checked by
			const names = {
				method: 'PUT',
				url: b,
				hosts: ['b.test'],
				fetch: 1,
				cause: 1,
				value: 1,
				get: 1
			};
			for (const name of ['url', 'hosts', 'fetch', 'cause']) {
				Object.defineProperty(Object.prototype, name, {
					value: names[name],
					configurable: true,
					writable: true
				});
			}
			try {
				const only = net.narrow({ hosts: [host_of(a)] });
				return [
					await settled(only.fetch(`${a}/ok`, {})),
					(await settled(only.fetch(`${b}/ok`, {}))).message,
					await lines(net, b)
				];
			} finally {
				for (const name of Object.keys(names)) delete Object.prototype[name];
			}
		},
		async many_at_once({ net, a, b }) {
			const texts = await Promise.all(
				Array.from({ length: 60 }, (_, i) =>
					net
						.fetch((i % 2 ? a : b) + (i % 3 ? `/count/${i % 5}` : '/ok'), {
							method: 'POST',
							body: `${i}`
						})
						.then((response) => response.text())
				)
			);
			return [texts.join(' '), (await seen(net, a)).length, (await seen(net, b)).length];
		}
	};
})();
