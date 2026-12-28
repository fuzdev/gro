// `Request` where the web-platform-tests don't look, a line per case: its shape, the order its
// arguments are read and checked in, what a URL, a method, and each member of an init becomes, a
// body of each kind, what a request made of another takes and leaves, clones, signals, and every
// refusal, by its class, name, code, and message. It runs under Node too, and `fetch_request.txt`
// is what Node 26 prints for it (`node fetch_request.js > fetch_request.txt`), which gro's tests
// hold `gro run` to but for the lines they name.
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
const any = (/** @type {unknown} */ value) => /** @type {any} */ (value);
const bytes_of = async (/** @type {Request} */ request) => [...(await request.bytes())];
const URL_ = 'https://x.test/a?b=c#d';
const post = (/** @type {unknown} */ body, /** @type {object} */ init = {}) =>
	new Request(URL_, any({ method: 'POST', body, ...init }));
/** A stream of `chunks`, which writes to `log` what's asked of it. */
const stream_of = (/** @type {Array<unknown>} */ chunks, /** @type {Array<string>} */ log = []) => {
	let i = 0;
	return new ReadableStream({
		pull(controller) {
			log.push(`pull ${i}`);
			if (i < chunks.length) controller.enqueue(chunks[i++]);
			else controller.close();
		},
		cancel(reason) {
			log.push(`cancel ${reason}`);
		}
	});
};
const settled = () => new Promise((resolve) => setTimeout(resolve, 5));

// the shape, its name read first since a read makes the global a data property on gro
check('name', Request.name);
const { writable, enumerable, configurable } = any(
	Object.getOwnPropertyDescriptor(globalThis, 'Request')
);
check('global', { writable, enumerable, configurable, length: Request.length });
const members = Object.getOwnPropertyDescriptors(Request.prototype);
for (const key of [
	'method',
	'url',
	'headers',
	'body',
	'bodyUsed',
	'redirect',
	'signal',
	'clone',
	'arrayBuffer',
	'blob',
	'bytes',
	'json',
	'text',
	'textStream'
]) {
	const { value, get, set, enumerable } = any(members)[key];
	check(`member_${key}`, [value?.length ?? '', get ? 'get' : '', set ? 'set' : '', enumerable]);
}
for (const field of [
	'cache',
	'credentials',
	'destination',
	'duplex',
	'integrity',
	'isHistoryNavigation',
	'isReloadNavigation',
	'keepalive',
	'mode',
	'referrer',
	'referrerPolicy',
	'priority',
	'formData'
]) {
	check(`has_${field}`, field in new Request(URL_));
}
check('tag', [String(new Request(URL_)), Object.keys(new Request(URL_))]);
const plain = new Request(URL_);
check('plain', [
	plain.method,
	plain.url,
	[...plain.headers],
	plain.body,
	plain.bodyUsed,
	plain.redirect,
	plain.signal.aborted,
	plain.signal instanceof AbortSignal
]);
check('kept', [
	plain.headers === plain.headers,
	plain.signal === plain.signal,
	post('a').body === null
]);

// the URL
for (const [name, url] of Object.entries({
	upper: 'HTTPS://X.TEST:443/a/../b c?d e#f g',
	object: new URL('http://y.test/é'),
	stringifies: { toString: () => 'http://z.test' },
	lone_surrogate: 'http://y.test/\ud800?\udc00',
	at_in_a_path: 'http://y.test/@b:c@d?e@f#g@h',
	empty_credentials: 'http://:@y.test/',
	data: 'data:text/plain,a@b',
	mail: 'mailto:a@b.test',
	blanks: '  http://y.test/ \n'
})) {
	check(`url_${name}`, new Request(any(url)).url);
}
for (const [name, url] of Object.entries({
	empty: '',
	relative: '/SECRET?token=SECRET',
	bad_host: 'http://a b/SECRET?token=SECRET',
	user: 'http://SECRET@y.test/',
	password: 'http://:SECRET@y.test/',
	both: 'https://user:SECRET@y.test/',
	other_scheme: 'ws://user:SECRET@y.test/',
	undefined: undefined,
	null: null,
	symbol: Symbol('s'),
	child: Object.create(new Request(URL_)),
	proxy: new Proxy(new Request(URL_), {})
})) {
	await refusal(`url_refused_${name}`, () => new Request(any(url)).url);
}
await refusal('no_arguments', () => new (any(Request))());
await refusal('called', () => any(Request)(URL_));

// methods
check(
	'methods',
	[
		'get',
		'Head',
		'pOST',
		'put',
		'delete',
		'options',
		'Patched',
		'PATCH',
		'query',
		"!#$%&'*+-.^_`|~9",
		'connected'
	].map((method) => new Request(URL_, { method }).method)
);
for (const [name, method] of Object.entries({
	empty: '',
	space: 'a b',
	newline: 'GET\n',
	colon: 'authorization: SECRET',
	wide: '\u0100',
	latin: '\u00e9',
	connect: 'Connect',
	trace: 'trace',
	track: 'TRACK',
	null: null,
	symbol: Symbol('s')
})) {
	await refusal(`method_${name}`, () => new Request(URL_, any({ method })).method);
}

// an init: each member read once, in order, and each converted before any is checked
/** @type {Array<string>} */
const read = [];
const traced = (/** @type {Record<string, unknown>} */ members) =>
	new Proxy(members, {
		get: (target, key) => (read.push(String(key)), Reflect.get(target, key)),
		has: (target, key) => (read.push(`has ${String(key)}`), Reflect.has(target, key))
	});
new Request(URL_, any(traced({})));
check('members_read', read.splice(0));
const converts = (/** @type {string} */ name, /** @type {string} */ value) => ({
	toString: () => (read.push(name), value)
});
await refusal(
	'conversions',
	() =>
		new Request(
			any(converts('input', 'not a url')),
			any({
				window: 1,
				referrer: converts('referrer', 'r'),
				redirect: converts('redirect', 'error'),
				mode: converts('mode', 'navigate'),
				method: converts('method', 'TRACE'),
				integrity: converts('integrity', 'x'),
				headers: { 'a b': converts('header', '1') },
				cache: converts('cache', 'only-if-cached'),
				body: converts('body', 'b')
			})
		)
);
check('conversions_made', read.splice(0));
for (const [name, init] of Object.entries({
	null: null,
	empty: {},
	function: () => {},
	number: 5,
	string: 'a',
	inherits: Object.create({ method: 'PUT' }),
	all_undefined: {
		body: undefined,
		cache: undefined,
		credentials: undefined,
		duplex: undefined,
		headers: undefined,
		integrity: undefined,
		keepalive: undefined,
		method: undefined,
		mode: undefined,
		priority: undefined,
		redirect: undefined,
		referrer: undefined,
		referrerPolicy: undefined,
		signal: undefined,
		window: undefined
	}
})) {
	await refusal(`init_${name}`, () => new Request(URL_, any(init)).method);
}

// the members a browser reads: each value of an enumeration, and one that's none
for (const [name, values] of Object.entries({
	cache: ['default', 'no-store', 'reload', 'no-cache', 'force-cache', 'only-if-cached', 'Default'],
	credentials: ['omit', 'same-origin', 'include', ''],
	duplex: ['half', 'full'],
	mode: ['navigate', 'same-origin', 'no-cors', 'cors', 'websocket'],
	priority: ['high', 'low', 'auto', 'urgent'],
	redirect: ['follow', 'error', 'manual', 'FOLLOW'],
	referrerPolicy: [
		'',
		'no-referrer',
		'no-referrer-when-downgrade',
		'same-origin',
		'origin',
		'strict-origin',
		'origin-when-cross-origin',
		'strict-origin-when-cross-origin',
		'unsafe-url',
		'never'
	],
	integrity: ['', 'sha256-abc'],
	keepalive: [true, 0],
	referrer: ['', 'about:client', 'https://x.test/', '/SECRET', 'http://[SECRET'],
	window: [null, 1]
})) {
	for (const value of values) {
		await refusal(`${name}_${value}`, () => new Request(URL_, any({ [name]: value })).redirect);
	}
}
await refusal('redirect_null', () => new Request(URL_, any({ redirect: null })));
await refusal('mode_symbol', () => new Request(URL_, any({ mode: Symbol('s') })));
await refusal(
	'cached_same_origin',
	() => new Request(URL_, any({ cache: 'only-if-cached', mode: 'same-origin' }))
);
await refusal('no_cors_put', () => new Request(URL_, { mode: 'no-cors', method: 'PUT' }).method);

// which refusal comes first, each case with the ones before it put right
for (const [name, input, init] of /** @type {Array<[string, unknown, object]>} */ ([
	['url', '/x', { window: 1, mode: 'navigate', integrity: 'x', method: 'a b' }],
	['window', URL_, { window: 1, mode: 'navigate', integrity: 'x', method: 'a b' }],
	['mode', URL_, { mode: 'navigate', cache: 'only-if-cached', method: 'a b' }],
	['method', URL_, { method: 'a b', headers: { 'a b': '1' }, body: 'x' }],
	['header', URL_, { headers: { 'a b': '1' }, body: 'x' }],
	['get_body', URL_, { body: new ReadableStream() }],
	['duplex', URL_, { method: 'POST', body: new ReadableStream() }]
])) {
	await refusal(`first_${name}`, () => new Request(any(input), init));
}

// bodies, and the type each gives
for (const [name, body] of Object.entries({
	string: 'aé\ud800',
	empty: '',
	params: new URLSearchParams({ a: 'b c' }),
	blob: new Blob(['a'], { type: 'text/x' }),
	blob_none: new Blob(['a']),
	bytes: Uint8Array.of(1, 2),
	buffer: Uint8Array.of(1, 2).buffer,
	view: new DataView(Uint8Array.of(1, 2, 3).buffer, 1),
	number: 5,
	object: {},
	null: null,
	stream: stream_of([Uint8Array.of(1), Uint8Array.of(2, 3)])
})) {
	const request = post(body, { duplex: 'half' });
	const type = request.headers.get('content-type');
	const used = request.bodyUsed;
	check(`body_${name}`, [type, used, await bytes_of(request), request.bodyUsed]);
}
const typed = { headers: { 'Content-Type': 'a/b;c=D' } };
check('body_typed', [...post('a', typed).headers]);
check('body_typed_blob', (await post('a', typed).blob()).type);
check('body_typed_twice', [...post('a', { headers: [['b', '1']] }).headers]);
check('body_reads', [
	await post('{"a":1}').json(),
	await post('abc').text(),
	(await post('abc').arrayBuffer()).byteLength,
	(await post('abc').blob()).size
]);
const written = Uint8Array.of(1, 2);
const copied = post(written);
written.fill(9);
check('body_copied', await bytes_of(copied));
const read_in_init = Uint8Array.of(1, 2);
check(
	'body_copied_after_the_init_is_read',
	await bytes_of(
		post(read_in_init, {
			get redirect() {
				read_in_init.fill(3);
				return 'follow';
			}
		})
	)
);
for (const method of ['GET', 'HEAD', 'get', undefined]) {
	await refusal(`body_with_${method}`, () => new Request(URL_, any({ method, body: '' })));
	await refusal(
		`null_body_with_${method}`,
		() => new Request(URL_, any({ method, body: null })).body
	);
}
await refusal('body_symbol', () => post(Symbol('s')));
await refusal('body_shared', () => post(new SharedArrayBuffer(1)));
await refusal('body_shared_view', () => post(new Uint8Array(new SharedArrayBuffer(1))));
{
	/** @type {Array<string>} */
	const ran = [];
	class Lines {
		async *[Symbol.asyncIterator]() {
			ran.push('iterated');
			yield Uint8Array.of(97);
		}
		toString() {
			ran.push('stringified');
			return 'text';
		}
	}
	for (const [name, body] of Object.entries({
		generator: new Lines()[Symbol.asyncIterator](),
		instance: new Lines(),
		of_a_string: new String('text'),
		of_an_array: ['a', 'b'],
		with_no_method: { [Symbol.asyncIterator]: null }
	})) {
		await refusal(`body_${name}`, () => post(body, { duplex: 'half' }).text());
	}
	check('body_iterables_ran', ran);
	check('response_of_an_iterable', await new Response(new Lines()).text());
}
const locked = new ReadableStream();
locked.getReader();
await refusal('body_locked_stream', () => post(locked, { duplex: 'half' }));
const cancelled = new ReadableStream();
await cancelled.cancel();
await refusal('body_cancelled_stream', () => post(cancelled, { duplex: 'half' }));
await refusal('stream_kept_alive', () =>
	post(new ReadableStream(), { duplex: 'half', keepalive: true })
);
const own_stream = new ReadableStream();
check('body_is_the_stream', post(own_stream, { duplex: 'half' }).body === own_stream);
const used = post('a');
await used.text();
await refusal('used_text', () => used.text());
await refusal('used_clone', () => used.clone());
await refusal('used_text_stream', () => used.textStream());
const held = post('a');
any(held.body).getReader();
await refusal('held_text', () => held.text());
await refusal('held_clone', () => held.clone());
await refusal('bad_json', () => post('{').json());
await refusal('empty_json', () => new Request(URL_).json());
await refusal('text_stream', async () => {
	const texts = [];
	for await (const text of any(post('\ufeffabc')).textStream()) texts.push(text);
	return texts;
});
await refusal('text_stream_of_text', () =>
	any(post(stream_of(['a']), { duplex: 'half' }))
		.textStream()
		.getReader()
		.read()
);

// headers, of which a request forbids none
check('headers', [
	...new Request(URL_, { headers: { Cookie: 'a', Host: 'b', B: '2', 'content-length': '5' } })
		.headers
]);
await refusal(
	'headers_bad_name',
	() => new Request(URL_, { headers: { 'authorization: SECRET': '1' } })
);
await refusal('headers_bad_value', () => new Request(URL_, { headers: { a: 'SECRET\n1' } }));
await refusal('headers_null', () => new Request(URL_, { headers: any(null) }));

// a request made of another
const state = (/** @type {Request} */ request) => [request.bodyUsed, request.body?.locked];
const first = post('abc', { headers: { a: '1' }, redirect: 'manual' });
const second = new Request(first);
second.headers.set('a', '2');
check('taken', [
	second.method,
	second.url,
	second.redirect,
	[...second.headers],
	first.headers.get('a'),
	first.bodyUsed,
	second.bodyUsed
]);
check('taken_text', [await second.text(), state(first), state(second)]);
await refusal('taken_again', () => new Request(first));
await refusal('taken_read', () => first.text());
check('taken_replaced', await new Request(first, { body: 'new' }).text());
check('taken_replaced_type', [
	[...new Request(first, { body: 'new' }).headers],
	[...new Request(new Request(URL_, { method: 'PUT' }), { body: 'new' }).headers],
	[...new Request(first, { body: 'new', headers: {} }).headers],
	[...new Request(first, { body: new Uint8Array(1), headers: { b: '1' } }).headers]
]);
const looked = post('abc');
const looked_body = looked.body;
const of_looked = new Request(looked);
check('taken_after_a_look', [
	looked.body === looked_body,
	of_looked.body === looked_body,
	state(looked),
	await of_looked.text()
]);
for (const [name, init] of Object.entries({
	get: { method: 'GET' },
	bad_method: { method: 'a b' },
	navigate: { mode: 'navigate' },
	bad_header: { headers: { 'a b': '1' } }
})) {
	const kept = post('abc');
	const refused = await outcome(() => new Request(kept, any(init)));
	check(`refused_takes_nothing_${name}`, [refused.slice(0, 15), kept.bodyUsed, await kept.text()]);
}
for (const [name, init] of Object.entries({
	null: { body: null },
	undefined: { body: undefined }
})) {
	const source = post('abc');
	check(`taken_by_a_${name}_body`, [await new Request(source, init).text(), source.bodyUsed]);
}
const unread = post('abc');
check('replaced_leaves_the_other', [
	await new Request(unread, { body: 'new' }).text(),
	unread.bodyUsed
]);
check('of_a_blob', await new Request(post(new Blob(['a', 'b']))).text());
check('of_bytes', await bytes_of(new Request(new Request(post(Uint8Array.of(1, 2))))));
// as the init, a request gives every member of its own
const given = post('abc', { headers: { a: '1' }, redirect: 'error' });
const moved = new Request('http://y.test/', given);
check('as_an_init', [
	moved.url,
	moved.method,
	moved.redirect,
	[...moved.headers],
	await moved.text(),
	given.bodyUsed
]);
class Mine extends Request {
	get method() {
		return 'MINE';
	}
}
const mine = new Mine(URL_, { method: 'PUT' });
check('of_a_subclass', [
	new Request(mine).method,
	new Request(URL_, mine).method,
	mine.clone() instanceof Mine
]);

// a stream that's another's body is read through a new one, a chunk ahead
/** @type {Array<string>} */
const log = [];
const streamed = post(stream_of([Uint8Array.of(1), Uint8Array.of(2)], log), { duplex: 'half' });
const through = new Request(streamed);
check('through_state', [state(streamed), state(through), through.body === streamed.body]);
await settled();
check('through_pulled', log.splice(0));
const reader = any(through.body).getReader();
const chunks = [];
for (;;) {
	const { done, value } = await reader.read();
	await settled();
	chunks.push([done, value && [...value], ...log.splice(0)]);
	if (done) break;
}
check('through_chunks', chunks);
check('through_unlocked', state(streamed));
const to_cancel = post(stream_of(Array(9).fill(Uint8Array.of(1)), log), { duplex: 'half' });
const cancels = new Request(to_cancel);
await settled();
await any(cancels.body).cancel('why');
await settled();
check('through_cancelled', [log.splice(0), state(to_cancel), state(cancels)]);
const failing = new Request(
	post(
		new ReadableStream({
			start(controller) {
				controller.enqueue(Uint8Array.of(1));
			},
			pull(controller) {
				controller.error(new RangeError('broke'));
			}
		}),
		{ duplex: 'half' }
	)
);
await refusal('through_failing', () => failing.text());
await refusal('through_text', () => new Request(post(stream_of(['a']), { duplex: 'half' })).text());
check('through_any_chunk', [
	(
		await any(new Request(post(stream_of(['a']), { duplex: 'half' })).body)
			.getReader()
			.read()
	).value
]);
await refusal('through_byob', () =>
	any(new Request(post(stream_of([]), { duplex: 'half' })).body).getReader({ mode: 'byob' })
);

// clones
for (const [name, body] of Object.entries({
	string: 'abc',
	bytes: Uint8Array.of(97, 98, 99),
	blob: new Blob(['abc']),
	stream: stream_of([Uint8Array.of(97, 98), Uint8Array.of(99)])
})) {
	const original = post(body, { duplex: 'half', headers: { a: '1' } });
	const clone = original.clone();
	clone.headers.set('a', '2');
	const of_clone = new Request(clone);
	check(`clone_${name}`, [
		clone.method,
		clone.url,
		original.headers.get('a'),
		original.bodyUsed,
		await original.text(),
		await of_clone.text()
	]);
}
const looked_at = post('abc');
void looked_at.body;
check('clone_after_a_look', [await looked_at.clone().text(), await looked_at.text()]);
check('clone_of_none', [plain.clone().body, plain.clone().headers === plain.headers]);
const [keeps, keeps_too] = [post(Uint8Array.of(1)), post(Uint8Array.of(1))];
(await keeps.clone().bytes()).fill(9);
check('clone_shares_no_bytes', await bytes_of(new Request(keeps)));
(await new Request(keeps_too.clone()).bytes()).fill(9);
check('taken_clone_shares_no_bytes', await bytes_of(keeps_too));

// signals
const why = { why: true };
{
	const controller = new AbortController();
	const { signal } = controller;
	const request = new Request(URL_, { signal });
	const made_of = new Request(request);
	const clone = request.clone();
	const as_init = new Request(URL_, request);
	const detached = new Request(request, { signal: null });
	const replaced = new Request(request, { signal: new AbortController().signal });
	const all = [request, made_of, clone, as_init, detached, replaced];
	check('signal_is_its_own', [request.signal !== signal, new Set(all.map((r) => r.signal)).size]);
	check(
		'signal_before',
		all.map((r) => r.signal.aborted)
	);
	controller.abort(why);
	check(
		'signal_after',
		all.map((r) => [r.signal.aborted, r.signal.reason === why])
	);
}
{
	// aborted before anything reads the request's own
	const controller = new AbortController();
	const request = new Request(URL_, { signal: controller.signal });
	const clone = request.clone();
	controller.abort(why);
	const late = new Request(request);
	const all = [request, clone, late, late.clone(), new Request(URL_, { signal: request.signal })];
	check(
		'signal_unread',
		all.map((r) => [r.signal.aborted, r.signal.reason === why])
	);
	const no_reason = new Request(URL_, { signal: AbortSignal.abort() });
	check('signal_no_reason', [no_reason.signal.aborted, any(no_reason.signal.reason).name]);
}
{
	// in the order the requests were made, whichever signal was read first, the source's own first
	/** @type {Array<string>} */
	const order = [];
	const controller = new AbortController();
	const listen = (/** @type {string} */ name, /** @type {AbortSignal} */ signal) =>
		signal.addEventListener('abort', () => order.push(name));
	const one = new Request(URL_, { signal: controller.signal });
	const two = new Request(URL_, { signal: controller.signal });
	const of_one = one.clone();
	listen('of_one', of_one.signal);
	listen('two', two.signal);
	listen('one', one.signal);
	listen('source', controller.signal);
	controller.abort();
	check('signal_order', order);
}
{
	// a listener added to a request's signal while the source's own run
	/** @type {Array<string>} */
	const order = [];
	const controller = new AbortController();
	const request = new Request(URL_, { signal: controller.signal });
	controller.signal.addEventListener('abort', () => {
		order.push(`source ${request.signal.aborted}`);
		request.signal.addEventListener('abort', () => order.push('request'));
	});
	controller.abort();
	check('signal_listened_late', order);
}
{
	const request = new Request(URL_);
	await refusal('signal_of_none', () => request.signal.throwIfAborted());
}
for (const [name, signal] of Object.entries({
	number: 1,
	string: 'a',
	object: {},
	controller: new AbortController(),
	fake: { aborted: false, addEventListener: () => {} },
	child: Object.create(new AbortController().signal)
})) {
	await refusal(`signal_${name}`, () => new Request(URL_, any({ signal })).signal.aborted);
}

// receivers
const prototype = any(Object.getOwnPropertyDescriptors(Request.prototype));
for (const name of ['method', 'url', 'headers', 'redirect', 'signal', 'body', 'bodyUsed']) {
	await refusal(`receiver_${name}`, () => prototype[name].get.call(new Response()));
}
for (const name of ['clone', 'text', 'json', 'bytes', 'arrayBuffer', 'blob', 'textStream']) {
	await refusal(`receiver_${name}`, () => prototype[name].value.call(new Response('a')));
}
await refusal('structured_clone', () => structuredClone(new Request(URL_)));

console.log(lines.join('\n'));
