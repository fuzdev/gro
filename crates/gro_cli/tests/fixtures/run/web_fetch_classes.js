// `Headers` and `Response` where the web-platform-tests don't look, a line per case: every code
// a name and a value can hold, what a body copies and when, a clone's bytes, how a source and
// its stream share one state, the order a read settles in, and every refusal, by its class,
// name, code, and message. It runs under Node too, and `web_fetch_classes.txt` is what Node 26
// prints for it (`node web_fetch_classes.js > web_fetch_classes.txt`), which gro's tests hold
// `gro run` to but for the lines they name.
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${typeof value === 'string' ? value : JSON.stringify(value)}`);
const describe = (/** @type {any} */ error) =>
	`${error?.constructor?.name} ${error?.name} ${error?.code}: ` +
	`${error?.message}`.replace(/[\0\r\n]/g, (c) => `\\x${c.charCodeAt(0)}`);
/** What calling `f` returns, awaited, or what it throws or rejects with. */
const outcome = async (/** @type {() => unknown} */ f) => {
	/** @type {unknown} */
	let returned;
	try {
		returned = f();
	} catch (error) {
		return `threw ${describe(error)}`;
	}
	try {
		return `returned ${JSON.stringify(await returned)}`;
	} catch (error) {
		return `rejected ${describe(error)}`;
	}
};
const refusal = async (/** @type {string} */ name, /** @type {() => unknown} */ f) =>
	check(name, await outcome(f));
/** The characters of the codes `f` passes for, from 0 through 0x101, as ranges. */
const codes = (/** @type {(character: string) => unknown} */ f) => {
	/** @type {Array<string>} */
	const ranges = [];
	let start = -1;
	for (let code = 0; code <= 0x102; code++) {
		let passes = code <= 0x101;
		try {
			if (passes) passes = f(String.fromCharCode(code)) !== false;
		} catch {
			passes = false;
		}
		if (passes && start === -1) start = code;
		if (!passes && start !== -1) {
			ranges.push(start === code - 1 ? `${start}` : `${start}-${code - 1}`);
			start = -1;
		}
	}
	return ranges.join(' ');
};
const bytes_of = async (/** @type {Response} */ response) => [...(await response.bytes())];
const text_encoder = new TextEncoder();
const any = (/** @type {unknown} */ value) => /** @type {any} */ (value);

// the shape
for (const [name, value] of Object.entries({ Headers, Response })) {
	const { writable, enumerable, configurable } = any(
		Object.getOwnPropertyDescriptor(globalThis, name)
	);
	check(`${name}_global`, { writable, enumerable, configurable, length: value.length });
	const members = Object.entries(Object.getOwnPropertyDescriptors(value.prototype))
		.map(([key, { value: own, get, set, enumerable }]) =>
			[key, own?.length ?? '', get ? 'get' : '', set ? 'set' : '', enumerable].join(':')
		)
		.sort();
	check(`${name}_members`, members);
	check(`${name}_tag`, any(value.prototype)[Symbol.toStringTag]);
}
check('statics', Object.keys(Response).sort());
check('iterator_is_entries', Headers.prototype[Symbol.iterator] === Headers.prototype.entries);
const iterator_prototype = Object.getPrototypeOf(new Headers().keys());
check('iterator_keys', Reflect.ownKeys(iterator_prototype).map(String).sort());
check('iterator_tag', iterator_prototype[Symbol.toStringTag]);
check(
	'iterator_chain',
	Object.getPrototypeOf(iterator_prototype) ===
		Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]()))
);
check('own_keys', Reflect.ownKeys(new Headers()).concat(Reflect.ownKeys(new Headers({ a: '1' }))));

// names and values, a code at a time
const set = (/** @type {string} */ name, /** @type {string} */ value) =>
	new Headers().set(name, value);
check(
	'name_alone',
	codes((c) => set(c, 'v'))
);
check(
	'name_inside',
	codes((c) => set(`a${c}b`, 'v'))
);
check(
	'value_alone',
	codes((c) => set('a', c))
);
check(
	'value_inside',
	codes((c) => set('a', `x${c}y`))
);
check(
	'value_trimmed',
	codes((c) => {
		const headers = new Headers({ a: `${c}x${c}` });
		return headers.get('a') === 'x';
	})
);
check(
	'value_kept',
	codes((c) => new Headers({ a: `x${c}y` }).get('a') === `x${c}y`)
);
check(
	'lowercased',
	codes((c) => [...new Headers({ [c]: 'v' }).keys()][0] !== c)
);
check(
	'found_by_any_case',
	codes((c) => new Headers({ [c]: 'v' }).has(c.toUpperCase()))
);
await refusal('empty_name', () => new Headers([['', 'v']]));
check('empty_value', [...new Headers({ a: '', b: ' \t\r\n' })]);
check(
	'status_text',
	codes((c) => new Response(null, { statusText: `x${c}` }))
);

// order, combining, and `set-cookie`
const many = new Headers();
for (const [name, value] of [
	['b', '1'],
	['Set-Cookie', 'x=1'],
	['A', '2'],
	['B', '3'],
	['set-cookie', 'x=1'],
	['b', ''],
	['a-b', '4'],
	['a', ' 5 ']
]) {
	many.append(name, value);
}
check('combined', [...many]);
check('cookies', [many.getSetCookie(), many.get('SET-COOKIE')]);
many.set('B', 'only');
many.delete('A');
check('after_set_and_delete', [...many]);
for (const [name, count, names] of /** @type {const} */ ([
	['many', 60, 50],
	['very_many', 150, 137]
])) {
	const long = new Headers();
	for (let i = 0; i < count; i++) {
		long.append(i % 40 === 7 ? 'set-cookie' : `x-${(i * 37) % names}`, `${i}`);
	}
	check(`${name}_sorted`, [...long]);
}
/** @type {Array<string>} */
const seen = [];
for (const [name] of many) {
	seen.push(name);
	if (seen.length < 6) many.append(`a${seen.length}`, 'v');
}
check('changed_while_iterated', seen);
const spent = new Headers({ a: '1' }).entries();
check('iterator_results', [spent.next(), spent.next(), spent.next()]);

// what a `Headers` is made of
check('from_map', [...new Headers(any(new Map([['a', '1']])))]);
check('from_iterables', [...new Headers(any(new Set([new Set(['a', '1'])])))]);
check('from_headers', [...new Headers(many)]);
class Mine extends Headers {
	*[Symbol.iterator]() {
		yield /** @type {[string, string]} */ (['mine', 'yes']);
	}
}
check('from_a_subclass_that_iterates', [...new Headers(new Mine({ a: '1' }))]);
check('from_a_function', [...new Headers(any(Object.assign(() => {}, { a: 1 })))]);
check('from_nothing', [[...new Headers(undefined)], [...new Headers({})], [...new Headers([])]]);
/** @type {Array<string>} */
const read = [];
const getters = {
	get b() {
		read.push('b');
		return '1';
	},
	get 'a a'() {
		read.push('a a');
		return '2';
	},
	get c() {
		read.push('c');
		return '3';
	}
};
await refusal('bad_name_among_getters', () => new Headers(getters));
check('getters_read', read);

// a list and its pairs are read as they iterate at the time, an array's too
const holed = ['a'];
holed.length = 2;
check('pair_with_a_hole', [...new Headers(any([holed]))]);
/** @type {Array<unknown>} */
const growing = [{ toString: () => (growing.push('1'), 'a') }];
check('pair_that_grows', [...new Headers(any([growing]))]);
/** @type {Array<Array<unknown>>} */
const shrinking = [
	[{ toString: () => ((shrinking.length = 1), 'a') }, '1'],
	['b', '2']
];
check('list_that_shrinks', [...new Headers(any(shrinking))]);
check(
	'pairs_of_odd_length',
	[
		{ 0: 'a', 1: '1', length: 2.5, [Symbol.iterator]: Array.prototype.values },
		new Proxy(['a', '1'], { get: (pair, key) => (key === 'length' ? 2.5 : Reflect.get(pair, key)) })
	].map((pair) => [...new Headers(any([pair]))])
);
class Pair extends Array {
	*[Symbol.iterator]() {
		yield 'mine';
		yield 'yes';
	}
}
check('pair_that_iterates_its_own_way', [...new Headers(any([Pair.of('a', '1')]))]);
const stands_in = Object.assign(['a', '1'], { [Symbol.iterator]: () => ['b', '2'].values() });
check('pair_that_iterates_another', [...new Headers(any([stands_in]))]);
const array_iterator = Object.getPrototypeOf([][Symbol.iterator]());
for (const [name, owner, key] of /** @type {const} */ ([
	['iterator', Array.prototype, Symbol.iterator],
	['next', array_iterator, 'next']
])) {
	const own = any(owner)[key];
	let calls = 0;
	any(owner)[key] = function () {
		calls++;
		return Reflect.apply(own, this, []);
	};
	const made = new Headers([['a', '1']]);
	any(owner)[key] = own;
	check(`pairs_by_a_patched_${name}`, [calls, made.get('a')]);
}
/** @type {{proxy: Array<string>, revoke: () => void}} */
const fleeting = Proxy.revocable(['a', '1'], {
	get(pair, key) {
		if (key === Symbol.iterator) fleeting.revoke();
		return Reflect.get(pair, key);
	}
});
await refusal('pair_revoked_as_it_opens', () => new Headers(any([fleeting.proxy])));
const measured = Object.defineProperties(new Uint8Array([1, 2]), {
	length: { value: 1 },
	[Symbol.iterator]: { value: Array.prototype.values }
});
check('pair_of_a_typed_array', [...new Headers(any([measured]))]);
/** @type {Array<string>} */
const traps = [];
const traced = (/** @type {object} */ target) =>
	any(
		new Proxy(target, {
			get: (target, key) => (traps.push(`get ${String(key)}`), Reflect.get(target, key)),
			ownKeys: (target) => (traps.push('ownKeys'), Reflect.ownKeys(target)),
			getOwnPropertyDescriptor: (target, key) => {
				traps.push(`describe ${String(key)}`);
				return Reflect.getOwnPropertyDescriptor(target, key);
			}
		})
	);
check('from_traced_pairs', [...new Headers(traced([traced(['a', '1'])]))]);
check('traced_pairs', traps.splice(0));
check('from_a_traced_record', [...new Headers(traced({ a: '1', b: '2' }))]);
check('traced_record', traps.splice(0));
const hides = Object.defineProperties({ a: '1' }, { b: { value: '2' }, [Symbol('s')]: {} });
await refusal('from_a_record_that_hides', () => [...new Headers(hides)]);
const changing = Object.defineProperty(
	{
		get a() {
			Reflect.deleteProperty(changing, 'b');
			Object.defineProperty(changing, 'c', { enumerable: true });
			changing.d = '4';
			return '1';
		},
		b: '2'
	},
	'c',
	{ value: '3', configurable: true }
);
check('from_a_record_that_changes', [...new Headers(any(changing))]);
// a member a program adds to `Object.prototype`, where a property's description would inherit it,
// is neither read nor taken for a value
/** @type {Array<string>} */
const inherited = [];
const described = {
	a: '1',
	get b() {
		return '2';
	},
	set c(/** @type {string} */ _value) {}
};
for (const key of ['get', 'value', 'enumerable']) {
	Object.defineProperty(
		Object.prototype,
		key,
		any({
			__proto__: null,
			configurable: true,
			get: () => (inherited.push(key), 'inherited')
		})
	);
}
const of_described = new Headers(any(described));
for (const key of ['get', 'value', 'enumerable']) Reflect.deleteProperty(Object.prototype, key);
check('from_a_record_beside_inherited_members', [[...of_described], inherited]);

// what a body copies, and when
const source = new Uint8Array([1, 2, 3, 4]);
const copied = new Response(source.subarray(1, 3));
const large = new Uint8Array(100_000).fill(1);
const copied_large = new Response(large);
source.fill(9);
large.fill(9);
check('copied_at_construction', [await bytes_of(copied), (await copied_large.bytes())[5]]);
for (const [name, view] of Object.entries({
	array_buffer: Uint8Array.of(1, 2, 3, 4).buffer,
	data_view: new DataView(Uint8Array.of(1, 2, 3, 4).buffer, 1, 2),
	uint16: new Uint16Array(Uint8Array.of(1, 2, 3, 4).buffer, 2, 1),
	empty: new Uint8Array(0)
})) {
	check(`body_${name}`, await bytes_of(new Response(view)));
}
const detached = new Uint8Array([1, 2]);
structuredClone(detached.buffer, { transfer: [detached.buffer] });
check('detached_view', await bytes_of(new Response(detached)));
const chunk = new Uint8Array([1, 2]);
const streaming = new Response(
	new ReadableStream({
		start(controller) {
			controller.enqueue(chunk);
			controller.enqueue(new Uint8Array([3]));
			controller.close();
		}
	})
);
check('streamed_chunks', await bytes_of(streaming));

// a clone's bytes, and its original's, are each its own
for (const [name, size] of /** @type {const} */ ([
	['small', 4],
	['large', 100_000]
])) {
	const original = new Response(new Uint8Array(size).fill(1));
	const clone = original.clone();
	const taken = await original.bytes();
	taken.fill(9);
	const again = clone.clone();
	const buffer = new Uint8Array(await clone.arrayBuffer());
	check(`clone_${name}`, [buffer[0], buffer.length, buffer.buffer.byteLength]);
	buffer.fill(8);
	check(`clone_of_clone_${name}`, (await again.bytes())[0]);
	check(`bytes_buffer_${name}`, [taken.byteOffset, taken.buffer.byteLength]);
	const kept = new Response(new Uint8Array(size).fill(1));
	(await kept.clone().bytes()).fill(9);
	check(`original_${name}`, (await kept.bytes())[0]);
}
const two = [new Response(new Uint8Array([1])), new Response(new Uint8Array([2]))];
const [one] = [await two[0]?.bytes()];
one?.fill(7);
check('neighbors', await bytes_of(any(two[1])));
const no_bytes = () => new Response(new Uint8Array(0));
const [none, other] = [await no_bytes().bytes(), await no_bytes().bytes()];
structuredClone(none.buffer, { transfer: [none.buffer] });
check('empty_neighbors', [none === other, other.buffer.detached, await no_bytes().text()]);

// a string's text is what its bytes decode to
const BOM = '\ufeff';
for (const [name, text] of Object.entries({
	bom: `${BOM}a`,
	two_boms: `${BOM}${BOM}a`,
	inner_bom: `a${BOM}`,
	lone_high: 'a\ud800b',
	lone_low: '\udc00',
	pair: '\u{1f600}',
	empty: ''
})) {
	const from_bytes = new Response(text_encoder.encode(text));
	check(`text_${name}`, [
		[...(await new Response(text).text())].map((c) => c.codePointAt(0)),
		[...(await from_bytes.text())].map((c) => c.codePointAt(0)),
		await bytes_of(new Response(text))
	]);
}
check('json_bom', await new Response(`${BOM}{"a":1}`).json());
check('invalid_utf8', await new Response(new Uint8Array([0x61, 0xff, 0xc3])).text());

// types
for (const [name, body] of Object.entries({
	string: 'a',
	params: new URLSearchParams({ a: 'b c' }),
	blob: new Blob(['a'], { type: 'Text/X; Charset=Y' }),
	blob_none: new Blob(['a']),
	bytes: new Uint8Array(1),
	number: 5,
	object: {},
	null: null
})) {
	const made = new Response(any(body));
	const of_blob = await made.clone().blob();
	check(`type_${name}`, [made.headers.get('content-type'), of_blob.type, await made.text()]);
}
const typed = new Response('a', { headers: { 'Content-Type': 'Text/HTML; Charset="utf-8"' } });
typed.headers.append('content-type', 'a/b;c=D');
check('blob_type_of_two', (await typed.blob()).type);
const types_in_turn = [];
for (const types of [
	['a/b;c=D'],
	['a/b;c=D'],
	['a/b;c=D', 'e/f'],
	['a/b;c=D'],
	['e/f'],
	['nothing'],
	['e/f'],
	[]
]) {
	const response = new Response(new Uint8Array(1), {
		headers: types.map((type) => ['content-type', type])
	});
	types_in_turn.push((await response.blob()).type);
}
check('blob_types_in_turn', types_in_turn);
const retyped = new Response('a');
retyped.headers.delete('content-type');
check('blob_type_deleted', (await retyped.blob()).type);
/** The type of a blob whose response has a `Content-Type` header of each of `values`. */
const blob_type = async (/** @type {Array<string>} */ ...values) => {
	const headers = values.map((value) => ['content-type', value]);
	return (await new Response('', any({ headers })).blob()).type;
};
for (const [name, values] of Object.entries({
	comma: ['text/html, text/plain'],
	comma_last: ['a/b,'],
	comma_first: [' ,, a/b'],
	comma_quoted: ['a/b;c="d,e/f"'],
	comma_in_a_quoted_name: ['a/b;",c/d;"', 'e/f'],
	comma_after_an_escaped_quote: ['a/b;c="\\", d/e'],
	quote_across_headers: ['a/b;c="d', 'e/f";g=h'],
	quote_closed_by_an_odd_one: ['a/b;x"y;z="q, c/d'],
	charset_kept: ['a/b;charset=x;c=d', 'a/b;e=f'],
	charset_quoted_kept: ['a/b;charset="x y"', 'a/b'],
	charset_of_the_first: ['a/b;charset=x', 'a/b;charset=y', 'a/b'],
	charset_given_late: ['a/b', 'a/b;charset=x', 'a/b'],
	charset_of_another: ['a/b;charset=x', 'c/d', 'c/d'],
	charset_before_another: ['a/b;charset=x', 'c/d', 'a/b'],
	charset_past_no_type: ['a/b;charset=x', '*/*', 'nothing', 'A/B'],
	any_type: ['*/*;charset=x'],
	any_subtype: ['a/*;c=d'],
	empty_quoted: ['a/b;c=""'],
	empty_then_given: ['a/b;c=;c=d'],
	empty_quoted_then_given: ['a/b;c="";c=d'],
	control_then_given: ['a/b;c=\x01;c=d'],
	repeated: ['a/b;c=1;d=2;C=3;D=4;e=5'],
	after_the_quote: ['a/b;c="d"ee=f;g=h'],
	blank_before_the_quote: ['a/b;c= "d;e"'],
	never_closed: ['a/b;c="d;e=f'],
	ends_in_a_backslash: ['a/b;c="d\\'],
	needless_escape: ['a/b;c="\\d\\e"'],
	needed_escapes: ['a/b;c="\\"\\\\"'],
	unquoted_quotes: ['a/b;c=d"e\\f'],
	name_with_a_blank: ['a/b;c =d;e= f;g=h'],
	no_name: ['a/b;=c;"d"=e;f=g'],
	bad_name_quoting_a_semicolon: ['a/b;c d="e;f=g";h=i'],
	only_semicolons: ['a/b;;; ;'],
	no_value: ['a/b;c'],
	no_value_after_the_name: ['a/b;c='],
	no_value_before_a_quote: ['a/b;c,"d"'],
	prototype_names: ['a/b;__proto__=c;constructor=d;__proto__=e'],
	blanks: ['\t a/b \t;\tc=d\t ; e=f'],
	blank_before_the_slash: ['a /b'],
	blank_after_the_slash: ['a/ b'],
	two_slashes: ['a/b/c'],
	no_subtype: ['a/;c=d'],
	no_type: ['/b']
})) {
	check(`blob_type_${name}`, [await blob_type(...values)]);
}
const blank_last = new Blob(['a'], { type: 'a/b;c="d ' });
check('blob_type_blank_last', (await new Response(blank_last).blob()).type);
// each code a header can hold, by where it stands in a type: how many parameters come of it,
// with `q` where one is quoted
for (const [name, around] of Object.entries({
	type: (/** @type {string} */ c) => `1${c}/2;3=4`,
	subtype: (/** @type {string} */ c) => `1/2${c}3;4=5`,
	name: (/** @type {string} */ c) => `1/2;3${c}4=5;6=7`,
	value: (/** @type {string} */ c) => `1/2;3=4${c}5;6=7`,
	quoted_value: (/** @type {string} */ c) => `1/2;3="4${c}5";6=7`
})) {
	/** @type {Array<string>} */
	const made = [];
	for (let code = 1; code <= 0xff; code++) {
		if (code === 10 || code === 13) continue;
		const type = await blob_type(around(String.fromCharCode(code)));
		const what =
			type === '' ? 'none' : `${type.split(';').length - 1}${type.includes('"') ? 'q' : ''}`;
		if (made.at(-1) !== what) made.push(`${code}`, what);
	}
	check(`blob_type_codes_${name}`, made.join(' '));
}
check('json_type', [
	Response.json(1).headers.get('content-type'),
	Response.json(1, { headers: { 'content-type': 'a/b' } }).headers.get('content-type')
]);

// a source and its stream share one state
const state = (/** @type {Response} */ response) => [response.bodyUsed, response.body?.locked];
const first = new Response('abc', { headers: { a: '1' } });
const second = new Response(first.body, first);
second.headers.set('a', '2');
check('rewrapped', [state(first), state(second), first.headers.get('a')]);
check('rewrapped_text', await second.text());
check('rewrapped_after', [first.bodyUsed, second.bodyUsed]);
await refusal('rewrapped_read_again', () => first.text());
const looked = new Response('abc');
void looked.body;
check('looked_at', [state(looked), await looked.text(), state(looked)]);
const same = new Response('abc');
check('body_is_kept', [same.body === same.body, same.headers === same.headers]);
const partly = new Response('abc');
const partly_reader = any(partly.body).getReader();
check('partly_read', [(await partly_reader.read()).value?.length, state(partly)]);
partly_reader.releaseLock();
await refusal('partly_read_text', () => partly.text());
await refusal('partly_read_clone', () => partly.clone());
const byob = any(new Response('abcde').body).getReader({ mode: 'byob' });
/** @type {Array<unknown>} */
const parts = [];
for (;;) {
	const { done, value } = await byob.read(new Uint8Array(2));
	parts.push([done, value && [...value]]);
	if (done) break;
}
check('byob', parts);
check('null_body', [
	new Response().body,
	await new Response().text(),
	(await new Response(null).bytes()).length,
	new Response().bodyUsed
]);
const read_null = new Response();
await read_null.text();
check('null_body_read_twice', [await read_null.text(), read_null.bodyUsed]);

// when a read settles, among other microtasks
/** @type {Array<string>} */
const order = [];
const settles = [
	new Response('a').text().then(() => order.push('text')),
	new Response('1').json().then(() => order.push('json'))
];
order.push('sync');
await Promise.all(settles);
check('settles_after_the_call', order);

// clones and statics
const status = new Response(null, { status: 404, statusText: 'No', headers: { a: '1' } });
const status_clone = status.clone();
status_clone.headers.set('a', '2');
check('clone_fields', [
	status_clone.status,
	status_clone.statusText,
	status_clone.ok,
	status.headers.get('a')
]);
const error = Response.error();
check('error', [error.type, error.status, error.statusText, error.ok, error.body, error.url]);
await refusal('error_immutable', () => error.headers.append('a', '1'));
const redirect = Response.redirect('http://a.test/\u00e9 x', 308);
check('redirect', [redirect.status, [...redirect.headers], redirect.body, redirect.redirected]);
await refusal('redirect_immutable', () => redirect.headers.set('a', '1'));
await refusal('redirect_clone_immutable', () => redirect.clone().headers.delete('a'));
check('init_coerced', [
	new Response(null, any({ status: '201.9', statusText: 5 })).status,
	new Response(null, any({ status: 201.9 })).status,
	new Response(null, any({ status: 65536 + 200 })).status,
	new Response(null, any(null)).status
]);

// every refusal
await refusal('headers_null', () => new Headers(any(null)));
await refusal('headers_number', () => new Headers(any(5)));
await refusal('headers_string', () => new Headers(any('ab')));
await refusal('headers_pair_of_one', () => new Headers(any([['a']])));
await refusal('headers_pair_of_three', () => new Headers(any([['a', 'b', 'c']])));
await refusal('headers_pair_not_iterable', () => new Headers(any([5])));
await refusal('headers_not_callable', () => new Headers(any({ [Symbol.iterator]: 5 })));
await refusal(
	'headers_iterator_not_an_object',
	() => new Headers(any({ [Symbol.iterator]: () => 5 }))
);
await refusal(
	'headers_result_not_an_object',
	() => new Headers(any({ [Symbol.iterator]: () => ({ next: () => 5 }) }))
);
await refusal('headers_symbol_key', () => new Headers(any({ [Symbol('s')]: '1' })));
await refusal('headers_symbol_value', () => new Headers(any({ a: Symbol('s') })));
await refusal('bad_name', () => new Headers({ 'a b': 'v' }));
// the first bad entry is the error, whatever comes after it
await refusal('bad_names_of_a_record', () => new Headers({ 'a b': '1', c: '2', 'def g': '3' }));
await refusal(
	'bad_name_then_good',
	() =>
		new Headers([
			['a b', '1'],
			['c', '2']
		])
);
await refusal(
	'bad_name_then_bad_value',
	() =>
		new Headers([
			['a b', '1'],
			['c', '\n2\n3']
		])
);
await refusal('bad_name_and_wide_value', () => new Headers([['a b', '\u0100']]));
await refusal('bad_value', () => new Headers({ a: 'x\ny' }));
// an error made while an init is read names its caller, in the few frames a stack holds
const named_by = (/** @type {unknown} */ headers) => {
	try {
		return new Response('a', any({ headers }));
	} catch (error) {
		return any(error).stack.includes('named_by');
	}
};
const throws = () => {
	throw new Error('mine');
};
check('stack_names_its_caller', [
	named_by([['a', '\u0100']]),
	named_by([['a', { toString: throws }]]),
	named_by(new Map([['a', { toString: throws }]])),
	named_by({ a: { toString: throws } })
]);
await refusal('wide_name', () => new Headers({ '\u0100': 'v' }));
for (const [at, name] of [
	['control', 'a\nb'],
	['del', 'ab\x7f'],
	['quote', '"ab"'],
	['backslash', 'a\\b'],
	['latin', 'caf\u00e9'],
	['astral', 'a\u{1f600}'],
	['lone', 'a\ud800b'],
	['credential', 'authorization: Bearer abc']
]) {
	await refusal(`name_${at}`, () => new Headers([[name, 'v']]));
}
await refusal('wide_value', () => new Headers({ a: '\u0100' }));
await refusal('get_no_args', () => any(new Headers()).get());
await refusal('get_bad_name', () => new Headers().get(''));
await refusal('has_bad_name', () => new Headers().has('a:'));
await refusal('delete_bad_name', () => new Headers().delete('a:'));
await refusal('append_one_arg', () => any(new Headers()).append('a'));
await refusal('append_bad_name', () => new Headers().append('a:', 'v'));
await refusal('append_bad_value', () => new Headers().append('a', 'v\0'));
await refusal('set_no_args', () => any(new Headers()).set());
await refusal('set_bad_value', () => new Headers().set('a', 'v\r\nb: c'));
await refusal('for_each_no_args', () => any(new Headers()).forEach());
await refusal('for_each_not_callable', () => new Headers().forEach(any('f')));
await refusal('headers_receiver', () => Headers.prototype.get.call({}, 'a'));
await refusal('iterator_receiver', () => iterator_prototype.next.call({}));
await refusal('headers_called', () => any(Headers)());
await refusal('response_status_low', () => new Response(null, { status: 199 }));
await refusal('response_status_high', () => new Response(null, { status: 600 }));
await refusal('response_status_101', () => new Response(null, { status: 101 }));
await refusal('response_status_nan', () => new Response(null, any({ status: 'x' })));
await refusal('response_status_text', () => new Response(null, { statusText: '\n' }));
await refusal('response_wide_status_text', () => new Response(null, { statusText: 'a\u0100' }));
await refusal('response_null_body_status', () => new Response('', { status: 204 }));
await refusal('response_init_number', () => new Response(null, any(5)));
await refusal('response_init_headers', () => new Response(null, { headers: any(5) }));
await refusal('response_init_header', () => new Response(null, { headers: { 'a b': '1' } }));
await refusal('response_symbol', () => new Response(any(Symbol('s'))));
await refusal('response_shared', () => new Response(any(new SharedArrayBuffer(1))));
await refusal(
	'response_shared_view',
	() => new Response(any(new Uint8Array(new SharedArrayBuffer(1))))
);
const locked = new ReadableStream();
locked.getReader();
await refusal('response_locked_stream', () => new Response(locked));
const cancelled = new ReadableStream();
await cancelled.cancel();
await refusal('response_cancelled_stream', () => new Response(cancelled));
await refusal('json_no_args', () => any(Response).json());
await refusal('json_undefined', () => Response.json(undefined));
await refusal('json_bigint', () => Response.json(1n));
await refusal('json_status', () => Response.json(1, { status: 204 }));
await refusal('json_bad_status', () => Response.json(1, { status: 99 }));
await refusal('json_status_text', () => Response.json(1, { statusText: 'a\0' }));
await refusal('json_header', () => Response.json(1, { headers: { 'a b': '1' } }));
await refusal('redirect_relative', () => Response.redirect('/x'));
await refusal('redirect_not_a_url', () => Response.redirect('http://a b/'));
for (const url of ['/x?s3cret', 'http://a b/?s3cret', 's3cret']) {
	try {
		Response.redirect(url);
	} catch (error) {
		check(`redirect_cause_of_${url[0]}`, any(error).cause === undefined);
	}
}
await refusal('redirect_status', () => Response.redirect('http://a.test/', 200));
await refusal('redirect_no_args', () => any(Response).redirect());
const used = new Response('a');
await used.text();
await refusal('used_text', () => used.text());
await refusal('used_clone', () => used.clone());
await refusal('used_text_stream', () => any(used).textStream?.().constructor.name);
const dropped = new Response('a');
await dropped.body?.cancel();
await refusal('cancelled_text', () => dropped.text());
const held = new Response('a');
held.body?.getReader();
await refusal('locked_text', () => held.text());
await refusal('locked_clone', () => held.clone());
await refusal('bad_json', () => new Response('{').json());
await refusal('empty_json', () => new Response().json());
await refusal('bad_chunk', () =>
	new Response(
		new ReadableStream({
			start(controller) {
				controller.enqueue('text');
			}
		})
	).text()
);
await refusal('failing_stream', () =>
	new Response(
		new ReadableStream({
			pull() {
				throw new RangeError('mine');
			}
		})
	).text()
);
await refusal('response_receiver_getter', () =>
	any(Object.getOwnPropertyDescriptor(Response.prototype, 'status')).get.call({})
);
await refusal('response_receiver_read', () => Response.prototype.text.call(any({})));
await refusal('response_receiver_clone', () => Response.prototype.clone.call(any({})));
await refusal('headers_cloned', () => structuredClone(new Headers()));
await refusal('response_cloned', () => structuredClone(new Response()));

console.log(lines.join('\n'));
