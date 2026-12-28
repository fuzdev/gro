// What the console prints of a `URL`, its password as `<redacted>`, and of a `URLSearchParams`, each
// value whose name can mean a credential the same, by every way a value is printed; what a program
// that calls the printing itself is handed; and that the program still reads every value.
const SECRET = 'LEAKED';
const HREF = `https://user:${SECRET}@x.test:8/a?token=shown#b`;
const url = new URL(HREF);
console.log(url);

// where the password stands in the `href`: with no user name, one of the same text, escaped, and in
// another scheme; and none, or an empty one
for (const href of [
	`https://:${SECRET}@x.test/`,
	`https://${SECRET.toLowerCase()}:${SECRET.toLowerCase()}@x.test/`,
	`https://us%20er:a%3A${SECRET}%40@x.test/`,
	`other://user:${SECRET}@x.test/a`,
	'https://user@x.test/',
	'https://user:@x.test/',
	'https://x.test/a:b@c',
	'data:,//a:b@c'
]) {
	console.log(new URL(href).href === href, printed_of(new URL(href)));
}
/** @param {any} value */
function printed_of(value) {
	/** @type {any} */
	let handed;
	value[Symbol.for('Deno.privateCustomInspect')]((/** @type {any} */ printed) => {
		handed = printed;
		return '';
	}, {});
	return { href: handed.href, password: handed.password, search: handed.search };
}

const params = new URLSearchParams([
	['a', '1'],
	['a', '2'],
	['Password', SECRET],
	['user[pass]', SECRET],
	['db_pwd', SECRET],
	['access_token', SECRET],
	['X-Amz-Signature', SECRET],
	['sort_key', SECRET],
	['compass', 'shown'],
	['keyword', 'shown'],
	['password_', '']
]);
console.log(params);
const short = new URLSearchParams({ token: SECRET, b: '1' });
console.log(short, new URLSearchParams(), new URL(`https://x.test/?pass=${SECRET}`).searchParams);

console.log({ url, short }, [short], new Map([[short, short]]), new Set([short]));
console.log({ a: { b: { c: { d: { e: { f: url, g: short } } } } } });
console.log('%o %O', url, url);
console.log('%o %O', short, short);
console.dir(url, { showHidden: true, depth: 0 });
console.dir(short, { showHidden: true, depth: 0 });
console.log(new Proxy(short, {}), Object.create(short));
console.dir(new Proxy(short, {}), { showProxy: true });
console.log(new Proxy(new URL(`x://u:${SECRET}@h`), {}));
class Mine extends URL {
	get href() {
		return `mine ${super.href}`;
	}
}
console.log(new Mine(`x://u:${SECRET}@h`), new (class Own extends URLSearchParams {})(short));
class Odd extends URL {
	/** @returns {any} */
	get href() {
		return 1;
	}
	/** @returns {any} */
	get password() {
		return undefined;
	}
}
console.log(new Odd(`x://u:${SECRET}@h`), URL.prototype);
// the password hidden in the `href` is the URL's own, whatever a subclass gives, and an `href` of
// a subclass's own needn't be text
class Partial extends URL {
	/** @returns {any} */
	get password() {
		return '';
	}
}
class Hrefless extends URL {
	/** @returns {any} */
	get href() {
		return undefined;
	}
}
console.log(
	printed_of(new Partial(`x://u:${SECRET}@h`)),
	printed_of(new Hrefless(`x://u:${SECRET}@h`))
);
console.dir(short, { depth: -1 });
for (const owner of [URL.prototype, URLSearchParams.prototype]) {
	const hook = Symbol.for('Deno.privateCustomInspect');
	const { value, ...attributes } = /** @type {any} */ (
		Object.getOwnPropertyDescriptor(owner, hook)
	);
	console.log(attributes, value.name, value.length);
}
/** @param {any} error */
const without_stack = (error) => Object.assign(error, { stack: String(error) });
console.log(without_stack(Object.assign(new Error('failed', { cause: url }), { short })));
console.log(without_stack(new AggregateError([short], 'many')));
console.table(short);
console.table(params);
console.table([{ short }]);
console.table(new Proxy(short, {}));
console.group(short);
console.groupEnd();
console.error(short, url);
console.assert(false, short);

// Node's own hook for the printing gives the same
const node_hook = Symbol.for('nodejs.util.inspect.custom');
const plain = (/** @type {any} */ value) =>
	typeof value === 'string' ? value : JSON.stringify(value);
for (const value of [url, short]) {
	console.log(/** @type {any} */ (value)[node_hook](0, {}, plain).includes(SECRET));
}

// only what's printed changed
const same = new URL(HREF);
console.log(
	String(url) === HREF,
	url.href === HREF,
	`${url}` === HREF,
	JSON.stringify({ url }) === JSON.stringify({ url: HREF }),
	url.password === SECRET,
	short.get('token') === SECRET,
	String(short) === `token=${SECRET}&b=1`,
	[...short][0]?.[1] === SECRET
);
url.password = 'other';
console.log(url.href !== same.href, url.password, same.password === SECRET);
