// What `console.table` prints of a value it can't iterate: rows of the value's
// own keys, as in Node, which throws for none of these.
const SECRET = 'the-secret';
const headers = new Headers({ cookie: SECRET, a: '1' });
const form = new FormData();
form.append('password', SECRET);
const params = new URLSearchParams({ token: SECRET, a: '1' });
const refuse = () => {
	throw new Error('refused');
};

/**
 * @param {string} title
 * @param {unknown} data
 */
const print = (title, data) => {
	console.log(title);
	console.table(data);
};

print('proxies', new Proxy(headers, {}));
console.table(new Proxy(new Proxy(headers, {}), {}));
console.table(new Proxy(form, {}));
console.table(new Proxy(new Map([[1, 2]]), {}));
console.table(new Proxy(new Set([1]), {}));

print('heirs', Object.create(Headers.prototype));
console.table(Object.create(FormData.prototype));
console.table(Object.create(URLSearchParams.prototype));
console.table(Object.create(headers));
console.table(Object.create(form));
console.table(Object.create(new Map([[1, 2]])));

// own keys are rows, printed as they are in any object, a credential's hidden
print('own keys', { __proto__: URLSearchParams.prototype, a: 1, b: { params, headers } });
console.table(new Proxy(Object.assign(new Headers(headers), { a: 1 }), {}));
console.table({ a: 1, b: { c: 2 }, [Symbol.iterator]: refuse });
console.table({ a: 1, b: { c: 2 }, [Symbol.iterator]: refuse }, ['c']);

// what an iterator gave before it threw is no row
print('part of the way', {
	a: 1,
	*[Symbol.iterator]() {
		yield SECRET;
		refuse();
	}
});

// a `Proxy` around a `URLSearchParams` is read as one, so its values are hidden
print('params', new Proxy(params, {}));

// one whose traps hand out the iterator, and not webidl's brand, isn't iterated
const calls_through = (/** @type {any} */ target) =>
	new Proxy(target, {
		get:
			(_, key) =>
			(/** @type {any} */ ...args) =>
				target[key](...args)
	});
print('traps', calls_through(params));
console.table(calls_through(headers));
console.table(calls_through(form));

// a row's own getter, and a revoked `Proxy`, still throw, as in Node
const { proxy, revoke } = Proxy.revocable(headers, {});
revoke();
for (const data of [
	{
		get a() {
			return refuse();
		},
		[Symbol.iterator]: refuse
	},
	proxy
]) {
	try {
		console.table(data);
		console.log('printed');
	} catch (error) {
		console.log(error instanceof Error && error.name);
	}
}
