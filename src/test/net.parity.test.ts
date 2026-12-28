import { describe, test, assert, afterAll, vi } from 'vitest';
import * as http from 'node:http';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { runInThisContext } from 'node:vm';

import { net, type Net } from '#lib/net.ts';
import { paths } from './test_helpers.ts';

vi.setConfig({ testTimeout: 30_000 });

/*

The cases both runtimes run (`crates/gro_runtime/tests/net_fetch_cases.js`), on the Node module,
against what it gave when `net_fetch_expected.json` was written. A Rust test runs them on the
binary against the same file and `net_fetch_differences.json`, so a change to either's behavior
fails one of the two. To accept a change deliberately, run this file with
`GRO_UPDATE_NET_FETCH=1`.

Loopback only, on ephemeral ports.

*/

const FIXTURES = join(paths.root, 'crates/gro_runtime/tests');
const EXPECTED = join(FIXTURES, 'net_fetch_expected.json');

type Case = (given: { net: Net; a: string; b: string }) => Promise<unknown>;

const cases: Record<string, Case> = runInThisContext(
	readFileSync(join(FIXTURES, 'net_fetch_cases.js'), 'utf8')
);
const expected: Record<string, unknown> = JSON.parse(readFileSync(EXPECTED, 'utf8'));
const is_updating = process.env.GRO_UPDATE_NET_FETCH === '1';

/**
 * What a case leaves out of the headers it saw: those Node's `fetch` adds and the binary doesn't, and
 * those each client writes for its connection, of which the host and the framing are recorded apart.
 */
const NODE_HEADERS = new Set([
	'accept-encoding',
	'accept-language',
	'connection',
	'content-length',
	'host',
	'sec-fetch-mode',
	'transfer-encoding',
	'user-agent'
]);

const start_server = async (): Promise<{ origin: string; close: () => void }> => {
	let seen: Array<unknown> = [];
	let left = 0;
	const record = (req: http.IncomingMessage, body: string): void => {
		const names = Object.keys(req.headers).filter((name) => !NODE_HEADERS.has(name));
		seen.push({
			method: req.method,
			path: req.url,
			host: req.headers.host,
			headers: Object.fromEntries(names.sort().map((name) => [name, req.headers[name]])),
			framing: req.headers['transfer-encoding'] ?? req.headers['content-length'] ?? null,
			body
		});
	};
	const server = http.createServer((req, res) => {
		const [path = '', query] = req.url!.split('?');
		const [, route, value = ''] = path.split('/');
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
			setTimeout(() => req.socket.resetAndDestroy(), 200);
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
	});
	await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
	const { port } = server.address() as { port: number };
	return {
		origin: `http://127.0.0.1:${port}`,
		close: () => {
			server.close();
			server.closeAllConnections();
		}
	};
};

/** `text` with `origin`'s host and port, percent-encoded or not, as `name`. */
const named = (text: string, origin: string, name: string): string =>
	text.replace(new RegExp(origin.slice(7).replace(':', '(:|%(25)*3A)'), 'g'), name);

describe('net.fetch as both runtimes have it', () => {
	const got: Record<string, unknown> = {};

	afterAll(() => {
		if (is_updating) writeFileSync(EXPECTED, JSON.stringify(got, null, '\t') + '\n');
	});

	for (const [name, run] of Object.entries(cases)) {
		test(name, async () => {
			const [a, b] = await Promise.all([start_server(), start_server()]);
			try {
				const value = JSON.stringify(await run({ net, a: a.origin, b: b.origin }));
				got[name] = JSON.parse(named(named(value, a.origin, 'A'), b.origin, 'B'));
			} finally {
				a.close();
				b.close();
			}
			if (!is_updating) assert.deepEqual(got[name], expected[name]);
		});
	}

	test('every case is pinned', () => {
		if (!is_updating) assert.deepEqual(Object.keys(expected), Object.keys(cases));
	});
});
