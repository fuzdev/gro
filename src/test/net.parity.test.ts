import { describe, test, assert, afterAll, vi } from 'vitest';
import dns from 'node:dns';
import * as http from 'node:http';
import * as https from 'node:https';
import { isIP, type Socket } from 'node:net';
import { setDefaultCACertificates } from 'node:tls';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { runInThisContext } from 'node:vm';

import { net, type Net } from '#lib/net.ts';
import { paths } from './test_helpers.ts';

vi.setConfig({ testTimeout: 30_000 });

/*

The cases both runtimes run (`crates/gro_runtime/tests/net_fetch_cases.js`), on the Node module,
by `http:` and by `https:`, against what it gave when `net_fetch_expected.json` was written. A
Rust test runs them on the binary against the same file and `net_fetch_differences.json`, so a
change to either's behavior fails one of the two. To accept a change deliberately, run this file
with `GRO_UPDATE_NET_FETCH=1`.

Loopback only, on ephemeral ports, and no name is looked up: a case that has Node fetch one gets
the answer for a name that doesn't exist.

*/

const FIXTURES = join(paths.root, 'crates/gro_runtime/tests');
const EXPECTED = join(FIXTURES, 'net_fetch_expected.json');

type Case = (given: { net: Net; a: string; b: string; c: string }) => Promise<unknown>;

const cases: Record<string, Case> = runInThisContext(
	readFileSync(join(FIXTURES, 'net_fetch_cases.js'), 'utf8')
);
const expected: Record<string, unknown> = JSON.parse(readFileSync(EXPECTED, 'utf8'));
const is_updating = process.env.GRO_UPDATE_NET_FETCH === '1';

const is_node_24 = process.versions.node.startsWith('24.');
if (is_updating && is_node_24) throw Error('write net_fetch_expected.json on Node 26 or later');

const no_referer = { a: [['/ok', null]], b: [] };

/** The entries of each case that Node 24's `fetch` gives otherwise than the one the file is from. */
const node_24_expected: Record<string, Record<string, unknown>> = {
	headers_sent: {
		// a `Connection` that names another header fails
		ours: ['failed', []],
		// a length given twice is sent once
		'length 3, 3': [
			200,
			[
				{
					method: 'POST',
					path: '/ok',
					host: 'A',
					headers: { accept: '*/*', 'content-type': 'text/plain;charset=UTF-8' },
					framing: '3',
					body: 'abc'
				}
			]
		]
	},
	// a `Request` made from another, as `fetch` makes one of its input, loses its referrer
	referrers: {
		request: no_referer,
		clone: no_referer,
		'of a request': no_referer,
		'empty init': no_referer,
		'undefined init': no_referer
	}
};

const expected_of = (name: string): unknown =>
	is_node_24 && node_24_expected[name]
		? { ...(expected[name] as object), ...node_24_expected[name] }
		: expected[name];

/**
 * What a case leaves out of the headers it saw: those Node's `fetch` adds and the binary doesn't, and
 * those each client writes for its connection, of which the host and the framing are recorded apart.
 * An `accept-encoding` is left out only where it's one of Node's.
 */
const NODE_HEADERS = new Set([
	'accept-language',
	'connection',
	'content-length',
	'host',
	'sec-fetch-mode',
	'transfer-encoding',
	'user-agent'
]);

/** What Node accepts where the program says nothing, by scheme and version. */
const NODE_CODINGS = /^(br, )?gzip, deflate(, zstd)?$/;

const tls_fixture = (name: string): string =>
	readFileSync(join(FIXTURES, 'fixtures/tls', name), 'utf8');

setDefaultCACertificates([tls_fixture('authority.crt')]);

// the machine's own answer for a name varies with its network: with none it's `EAI_AGAIN`
const { lookup } = dns;
vi.spyOn(dns, 'lookup').mockImplementation(((
	hostname: string,
	options: dns.LookupOptions,
	callback: (
		error: NodeJS.ErrnoException | null,
		address: string | Array<dns.LookupAddress>,
		family: number
	) => void
) => {
	// a server's `listen` looks up its address
	if (isIP(hostname)) {
		lookup(hostname, options, callback);
		return;
	}
	const error = Object.assign(Error(`getaddrinfo ENOTFOUND ${hostname}`), { code: 'ENOTFOUND' });
	process.nextTick(callback, error);
}) as typeof dns.lookup);

const start_server = async (is_tls: boolean): Promise<{ origin: string; close: () => void }> => {
	let seen: Array<unknown> = [];
	let left = 0;
	const record = (req: http.IncomingMessage, body: string): void => {
		const names = Object.keys(req.headers).filter(
			(name) =>
				!NODE_HEADERS.has(name) &&
				!(name === 'accept-encoding' && NODE_CODINGS.test(req.headers[name]!))
		);
		seen.push({
			method: req.method,
			path: req.url,
			host: req.headers.host,
			headers: Object.fromEntries(names.sort().map((name) => [name, req.headers[name]])),
			framing: req.headers['transfer-encoding'] ?? req.headers['content-length'] ?? null,
			body
		});
	};
	const answer: http.RequestListener = (req, res) => {
		const [path = '', query] = req.url!.split('?');
		const [, route, value = '', count = '0'] = path.split('/');
		if (route === 'early') {
			record(req, '');
			res.writeHead(200);
			res.write('early');
			req.on('end', () => res.end());
			req.resume();
			return;
		}
		if (route === 'stall') {
			record(req, '');
			req.resume();
			res.on('close', () => left++);
			return;
		}
		if (route === 'reset' || route === 'half_reset') {
			if (route === 'half_reset') {
				res.writeHead(200, { 'content-length': 10 });
				res.write('abc');
			}
			setTimeout(() => connections.get(req.socket.remotePort)!.resetAndDestroy(), 200);
			return;
		}
		const chunks: Array<Buffer> = [];
		req.on('error', () => {});
		req.on('data', (chunk) => chunks.push(chunk));
		req.on('end', () => {
			if (route === 'seen') {
				res.end(JSON.stringify(seen));
				seen = [];
				return;
			}
			if (route !== 'left') record(req, Buffer.concat(chunks).toString());
			switch (route) {
				case 'left':
					res.end(`${left}`);
					return;
				case 'to':
					if (query !== undefined) {
						// a header's value is a byte a character
						const location = Buffer.from(decodeURIComponent(query)).toString('latin1');
						res.setHeader('Location', location);
					}
					// a relative `Location` leads here too
					res.writeHead(Number(value) || 200).end();
					return;
				case 'policy':
					res.setHeader('Referrer-Policy', decodeURIComponent(value).split('|'));
					res.writeHead(302, { location: decodeURIComponent(query!) }).end();
					return;
				case 'twice': {
					const location = decodeURIComponent(query!);
					res.writeHead(302, ['Location', location, 'Location', location]).end();
					return;
				}
				case 'coded': {
					const body = Buffer.from(query!.replaceAll('%', ''), 'hex');
					res.setHeader('Content-Encoding', decodeURIComponent(value).split('|'));
					res.setHeader('Content-Length', body.length);
					if (count === '0') res.end(body);
					else res.write(body.subarray(0, -Number(count)), () => req.socket.end());
					return;
				}
				case 'bodiless':
					res.writeHead(Number(value), {
						'content-encoding': 'gzip, gzip, gzip, gzip, gzip, gzip'
					});
					res.end();
					return;
				case 'count':
					if (value === '0') res.end('counted');
					else res.writeHead(302, { location: `/count/${Number(value) - 1}` }).end();
					return;
				case 'status':
					res.writeHead(Number(value), 'Said').end('ok');
					return;
				case 'headers':
					res.writeHead(200, [
						...['Set-Cookie', 'a=1', 'Set-Cookie', 'b=2'],
						...['X-Many', '1', 'x-many', '2', 'X-Latin', '\u00e9']
					]);
					res.end();
					return;
				case 'drop':
					req.socket.destroy();
					return;
				case 'short':
					res.writeHead(200, { 'content-length': 10 });
					res.write('abc', () => req.socket.end());
					return;
				case 'open':
					req.socket.end('HTTP/1.1 200 OK\r\n\r\nabc');
					return;
				case 'half':
					res.on('close', () => left++);
					res.writeHead(200);
					res.write('abc');
					return;
				default:
					res.end('ok');
			}
		});
	};
	const server = is_tls
		? https.createServer(
				{ cert: tls_fixture('server.crt'), key: tls_fixture('server.key') },
				answer
			)
		: http.createServer(answer);
	// a TLS socket can't be reset, and the one it's over can
	const connections = new Map<number | undefined, Socket>();
	server.on('connection', (socket) => connections.set(socket.remotePort, socket));
	await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
	const { port } = server.address() as { port: number };
	return {
		origin: `${is_tls ? 'https' : 'http'}://127.0.0.1:${port}`,
		close: () => {
			server.close();
			server.closeAllConnections();
		}
	};
};

/** `text` with `origin`'s host and port, percent-encoded or not, as `name`. */
const named = (text: string, origin: string, name: string): string =>
	text.replace(new RegExp(origin.split('://')[1]!.replace(':', '(:|%(25)*3A)'), 'g'), name);

/** `text` with each `https:` URL's scheme, percent-encoded or not, as `http:`. */
const by_http = (text: string): string =>
	text.replace(/https((:|%(25)*3A)(\/|%(25)*2F){2})/g, 'http$1');

describe('net.fetch as both runtimes have it', () => {
	const got: Record<string, unknown> = {};

	afterAll(() => {
		if (is_updating) writeFileSync(EXPECTED, JSON.stringify(got, null, '\t') + '\n');
	});

	for (const [name, run] of Object.entries(cases)) {
		test.each([
			['http', false],
			['https', true]
		])(`${name} by %s`, async (_, is_tls) => {
			const [a, b, c] = await Promise.all([is_tls, is_tls, !is_tls].map(start_server));
			let value;
			try {
				const given = { net, a: a!.origin, b: b!.origin, c: c!.origin };
				value = JSON.stringify(await run(given));
				for (const [origin, name] of [
					[given.a, 'A'],
					[given.b, 'B'],
					[given.c, 'C']
				] as const) {
					value = named(value, origin, name);
				}
				if (is_tls) value = by_http(value);
			} finally {
				a!.close();
				b!.close();
				c!.close();
			}
			if (is_updating && !is_tls) got[name] = JSON.parse(value);
			assert.deepEqual(JSON.parse(value), is_updating ? got[name] : expected_of(name));
		});
	}

	test('every case is pinned', () => {
		if (!is_updating) assert.deepEqual(Object.keys(expected), Object.keys(cases));
	});
});
