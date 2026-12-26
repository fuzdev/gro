// `structuredClone` in a realm whose program patched its intrinsics: an accessor on
// `Object.prototype` and `Array.prototype` under each name and index a clone could read or write by
// mistake, and every member of the intrinsics' and the web classes' prototypes that a clone's own
// code might call. Each line is a clone's result with the realm patched; the last is what was called.
/** What was called, by its name. @type {Record<string, true>} */
const called = /** @type {any} */ ({ __proto__: null });
const blob = new Blob(['four'], { type: 'a/b' });
const file = new File([blob, 'five'], 'name', { type: 'c/d', lastModified: 5 });
const exception = new DOMException('no', 'AbortError');
// a stack's first read formats it, from the `name` and `message` it finds then
void exception.stack;
const framed = new DOMException('no', 'AbortError');
Object.defineProperty(framed, 'stack', { value: { frames: [1], framed } });
const headers = new Headers({ a: 'b' });
const url = new URL('https://example.test/');
const stream = new ReadableStream();
const pattern = new URLPattern({ pathname: '/a' });
const module = new WebAssembly.Module(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
const buffer = new ArrayBuffer(8);
const shared = new SharedArrayBuffer(4);
const plain = { a: [1, 'two', { b: 3 }] };
const error = new TypeError('no');
const map = new Map([['a', new Set([1])]]);

const { defineProperty, getOwnPropertyDescriptor } = Object;
const { ownKeys } = Reflect;
/** Every patch, made before any is in place, with what it replaces.
 * @type {Array<{owner: any, key: PropertyKey, was: any, accessor: any}>} */
const patches = [];
/** @type {(owner: any, key: PropertyKey, name: string) => void} */
const patch = (owner, key, name) => {
	const was = getOwnPropertyDescriptor(owner, key);
	if (was?.configurable === false) return;
	const label = `${name}.${String(key)}`;
	/** @type {(kind: string) => () => any} */
	const report = (kind) => () => {
		called[kind + label] = true;
		return undefined;
	};
	const accessor = {
		__proto__: null,
		get: report('get '),
		set: report('set '),
		configurable: true
	};
	if (was !== undefined) Object.setPrototypeOf(was, null);
	patches.push({ owner, key, was, accessor });
};

const names = [
	'transfer',
	'required',
	'type',
	'name',
	'message',
	'stack',
	'code',
	'cause',
	'value',
	'done',
	'next',
	'get',
	'set',
	'writable',
	'enumerable',
	'configurable',
	'length',
	'size',
	'parts',
	'uuid',
	'mimeType',
	'lastModified',
	'endings',
	'specifier',
	'names',
	'prototypes',
	'namespace',
	'blob',
	'file',
	'quota',
	'requested',
	'ignoreBOM',
	'_id'
];
const keys = [
	...names,
	...Array.from({ length: 8 }, (_, i) => String(i)),
	Symbol.for('Deno.core.hostObject')
];
const classes = { Array, Set, Map, Symbol, Function, Blob, File, DOMException, URL, Headers };
for (const key of new Set(keys)) {
	patch(Object.prototype, key, 'Object');
	if (key !== 'length') patch(Array.prototype, key, 'Array');
}
for (const [name, { prototype }] of Object.entries(classes)) {
	for (const key of ownKeys(prototype)) {
		if (key !== 'constructor' && key !== Symbol.iterator) patch(prototype, key, name);
	}
}
// an array's iterator, which `File`'s own constructor calls, so a file's clone does: these two are in
// place for every case but its own
patch(Array.prototype, Symbol.iterator, 'Array');
patch(Reflect.getPrototypeOf([][Symbol.iterator]()), 'next', 'ArrayIterator');

/** @type {Record<string, () => any>} */
const cases = {
	file: () => structuredClone([file, file]),
	plain: () => structuredClone(plain),
	map: () => structuredClone(map),
	error: () => structuredClone(error),
	exception: () => structuredClone({ exception }),
	framed: () => structuredClone(framed),
	blob: () => structuredClone({ blob }),
	module: () => structuredClone({ module }),
	shared: () => structuredClone({ shared }),
	transfer: () => structuredClone({ buffer }, transfer),
	url: () => structuredClone({ url }),
	headers: () => structuredClone({ headers }),
	stream: () => structuredClone({ stream }),
	pattern: () => structuredClone({ pattern }),
	function: () => structuredClone({ f() {} }),
	bad_list: () => structuredClone(1, bad_list)
};
/** An option object whose list is no array, so only what a program made is read off it.
 * @type {(items: Array<unknown>) => any} */
const listing = (items) => ({
	__proto__: null,
	transfer: {
		__proto__: null,
		[Symbol.iterator]: () => {
			let i = 0;
			return {
				__proto__: null,
				next: () =>
					i < items.length
						? { __proto__: null, done: false, value: items[i++] }
						: { __proto__: null, done: true }
			};
		}
	}
});
const transfer = listing([buffer]);
const bad_list = listing([{}]);
const made = Object.entries(cases).map(([name, make]) => ({
	name,
	make,
	/** @type {any} */ clone: undefined,
	/** @type {any} */ error: undefined
}));
// read once here, so nothing the loop itself does is counted
const count = made.length;
const patch_count = patches.length;
let patched = 0;
/** @type {(until: number) => void} */
const patch_until = (until) => {
	for (; patched < until; patched++) {
		const { owner, key, accessor } = /** @type {(typeof patches)[number]} */ (patches[patched]);
		defineProperty(owner, key, accessor);
	}
};
patch_until(patch_count - 2);
for (let i = 0; i < count; i++) {
	const one = /** @type {(typeof made)[number]} */ (made[i]);
	if (one.name !== 'file') patch_until(patch_count);
	try {
		one.clone = one.make();
	} catch (error) {
		one.error = error;
	}
}
for (let i = 0; i < patch_count; i++) {
	const { owner, key, was } = /** @type {(typeof patches)[number]} */ (patches[i]);
	if (was === undefined) delete owner[key];
	else defineProperty(owner, key, was);
}

const clones = Object.fromEntries(
	made.map(({ name, clone, error }) => [name, error === undefined ? clone : `${error}`])
);
const { a } = clones.plain;
const [first, second] = clones.file;
const framed_as = /** @type {PropertyDescriptor} */ (
	getOwnPropertyDescriptor(clones.framed, 'stack')
);
const report = {
	plain: `${a[1]} ${a[2].b} ${a.length}`,
	map: clones.map.get('a').has(1),
	error: `${clones.error}`,
	exception: `${clones.exception.exception} ${clones.exception.exception.code}`,
	framed: `${clones.framed.stack.frames[0]} ${clones.framed.stack.framed === clones.framed} ${
		framed_as.writable
	} ${framed_as.enumerable} ${framed_as.configurable}`,
	blob: `${clones.blob.blob.size} ${clones.blob.blob.type} ${await clones.blob.blob.text()}`,
	file: `${first === second} ${first.name} ${first.type} ${first.lastModified} ${await first.text()}`,
	module: clones.module.module instanceof WebAssembly.Module,
	shared: clones.shared.shared.byteLength,
	transfer: `${clones.transfer.buffer.byteLength} ${buffer.detached}`,
	url: clones.url,
	headers: clones.headers,
	stream: clones.stream,
	pattern: clones.pattern,
	function: clones.function,
	bad_list: clones.bad_list
};
for (const [name, value] of Object.entries(report)) console.log(`${name}: ${value}`);
console.log(`called: ${Object.keys(called).join(', ')}`);
