// What the console prints of a `Headers`, a `Request`, and a `Response`: each hidden header's value
// as `<redacted>`, and `location`'s query and fragment, by every way a value is printed, and what a
// program that calls the printing itself is handed.
const SECRET = 'LEAKED';
const hidden = [
	'authorization',
	'Proxy-Authorization',
	'cookie',
	'set-cookie',
	'x-daemon-token',
	'token',
	'X-Token-Id',
	'x-fuzforge-repo-secret',
	'secret-name',
	'x-api-key',
	'api-key',
	'X-OpenAI-Api-Key',
	'myapi-key'
];
// a word is whole and dash-separated, and `api-key` ends the name
const shown = [
	'accept',
	'cookies',
	'x-tokens',
	'x_token',
	'secrets',
	'api-key-id',
	'x-apikey',
	'www-authenticate',
	'content-type'
];
const headers = new Headers([
	...hidden.map((name) => /** @type {[string, string]} */ ([name, SECRET])),
	...shown.map((name) => /** @type {[string, string]} */ ([name, 'shown']))
]);
headers.append('set-cookie', SECRET);
console.log(headers);

const some = new Headers({ authorization: SECRET, accept: 'a' });
const response = new Response('BODY', { status: 201, statusText: 'Made', headers: some });
console.log(response);
console.log({ some }, [response.headers], new Map([[some, 1]]), new Set([some]));
console.log({ a: { b: { c: { d: { e: { f: { g: some } } } } } } });
console.log('%o %O %s %j', some, some, some, some);
console.dir(some, { depth: 0, showHidden: true });
console.log(new Proxy(some, {}), new (class Mine extends Headers {})({ cookie: SECRET }));
console.log(Object.assign(new Error('failed'), { headers: some }).headers);
console.table(some);
console.table([response, some]);
console.group(some);
console.groupEnd();
console.assert(false, some);
console.log(new Response(), Response.error());
// only a fetch gives a response a URL, but a subclass can have its own
class Fetched extends Response {
	get url() {
		return `https://x.test/a?token=${SECRET}`;
	}
}
class Fragment extends Response {
	get url() {
		return `https://x.test/a#${SECRET}`;
	}
}
console.log([new Fetched(), new Fragment()]);
// one that isn't a string prints as it is
class Odd extends Response {
	/** @returns {any} */
	get url() {
		return Symbol('url');
	}
}
console.log(new Odd());
const request = new Request(`https://x.test/a?token=${SECRET}#${SECRET}`, {
	method: 'PUT',
	body: 'BODY',
	headers: some
});
console.log(request, [request.clone()]);
console.table([request]);
console.log(new Request('https://x.test/'), new Request('https://x.test/?'), Request.prototype);
// a fragment is hidden with no query too, and a `?` after the `#` is its own
for (const end of [`#${SECRET}`, `#${SECRET}?a`, `#?${SECRET}`, `?#${SECRET}`, '#', '?#']) {
	const url = `https://x.test/a${end}`;
	const request = new Request(url);
	console.log(request, request.url === url);
}

// a `location`'s value is any string, cut at its first `?` or `#`
for (const location of [
	`https://user@x.test/cb?code=${SECRET}#${SECRET}`,
	`https://x.test/cb#access_token=${SECRET}`,
	`/cb?code=${SECRET}`,
	`?code=${SECRET}`,
	`#${SECRET}?a`,
	'https://x.test/cb',
	'/cb?',
	'/cb#',
	''
]) {
	const headers = new Headers({ Location: location });
	console.log(headers, headers.get('location') === location);
}
const joined = new Headers({ location: '/a' });
joined.append('location', `/b?code=${SECRET}`);
joined.append('location', `/c?code=${SECRET}`);
console.log(joined);
console.log(Response.redirect(`https://x.test/cb?code=${SECRET}`));
console.log(new Request('https://x.test/', { headers: joined }));
// no other header's URL is cut
const urls = new Headers({
	location: `/cb#${SECRET}`,
	'content-location': '/a?b#c',
	link: '</a?b#c>',
	referer: '/a?b#c',
	refresh: '0;url=/a?b#c',
	'x-location': '/a?b#c'
});
console.log(urls);
console.table(urls);

// the hook is any program's to call, and hands it what's printed, not the values
/** @type {Array<unknown>} */
const handed = [];
for (const value of [some, response, request, urls]) {
	/** @type {any} */ (value)[Symbol.for('Deno.privateCustomInspect')](
		(/** @type {unknown} */ printed) => {
			handed.push(printed);
			return '';
		},
		{}
	);
}
const [printed, printed_response, printed_request, printed_urls] = /** @type {Array<any>} */ (
	handed
);
console.log(Object.keys(printed), printed.accept, typeof printed.authorization);
console.log(Object.keys(printed.authorization), Object.isFrozen(printed.authorization));
console.log(Object.keys(printed_response), Object.keys(printed_request));
console.log(some.get('authorization') === SECRET, printed_request.url);
console.log(printed_urls.location, printed_urls['content-location']);
console.log(urls.get('location') === `/cb#${SECRET}`, [...urls][2]?.[1] === `/cb#${SECRET}`);
console.log(request.url === `https://x.test/a?token=${SECRET}#${SECRET}`);
