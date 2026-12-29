// The server `cases.js` starts, for the Node module's tests: `server.py` in JS. Its arguments are
// the address it listens on, the port, 0 for any, and how many seconds to wait before it listens,
// having printed the port. It prints the port again once it listens.

import { createServer } from 'node:http';
import { setTimeout as sleep } from 'node:timers/promises';

const [, , host, port, wait] = process.argv;

const server = createServer((req, res) => {
	// Node's `fetch` reuses a kept connection, even to a server that has exited, until it sees it close
	res.setHeader('connection', 'close');
	const [path, query] = /** @type {string} */ (req.url).split('?');
	if (path === '/to') {
		res.writeHead(302, { location: decodeURIComponent(query) }).end();
	} else if (path === '/pid') {
		res.end(`${process.pid}`);
	} else if (path === '/seen') {
		const seen = ['host', 'referer', 'user-agent'].map((name) => [name, req.headers[name] ?? null]);
		res.end(JSON.stringify(Object.fromEntries(seen)));
	} else {
		res.end('answered');
	}
});
if (Number(wait)) {
	console.log(port);
	await sleep(Number(wait) * 1000);
}
server.listen(Number(port), host, () => {
	console.log(/** @type {import('node:net').AddressInfo} */ (server.address()).port);
});
