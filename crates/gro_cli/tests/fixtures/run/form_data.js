// `FormData`, a line per case: what an entry is made of, how each member reads and changes the
// list, and what a form is as the body of a request or a response, with every refusal's class,
// name, code, and message. It runs under Node too, and `form_data.txt` is what Node 26 prints for
// it (`node form_data.js > form_data.txt`), which gro's tests hold `gro run` to but for the lines
// they name. A boundary, random, prints as `B`.
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${typeof value === 'string' ? value : JSON.stringify(value)}`);
/** What calling `f` returns, or what it throws. */
const outcome = (/** @type {() => unknown} */ f) => {
	try {
		return `returned ${JSON.stringify(shown(f()))}`;
	} catch (error) {
		const { constructor, name, code, message } = /** @type {any} */ (error);
		return `threw ${constructor.name} ${name} ${code}: ${message}`;
	}
};
/** A file as its fields, and anything else as it is. */
const shown = (/** @type {any} */ value) =>
	value instanceof File
		? [value.constructor.name, value.name, value.type, value.size]
		: value instanceof Blob
			? ['Blob', value.type, value.size]
			: value;
const entries = (/** @type {FormData} */ form) =>
	[...form].map(([name, value]) => [name, shown(value)]);
/** A form of `pairs`, each appended. @param {Array<Array<any>>} pairs */
const form_of = (...pairs) => {
	const form = new FormData();
	for (const pair of pairs) /** @type {any} */ (form).append(...pair);
	return form;
};

// the class
check(
	'new_undefined',
	outcome(() => entries(new FormData(undefined)))
);
check(
	'new_undefined_and_submitter',
	outcome(() => entries(new FormData(undefined, null)))
);
for (const [name, value] of /** @type {const} */ ([
	['null', null],
	['object', {}],
	['string', 'a=b'],
	['form', new FormData()]
])) {
	check(
		`new_${name}`,
		outcome(() => entries(new FormData(/** @type {any} */ (value))))
	);
}
check('called', outcome(() => /** @type {any} */ (FormData)()).startsWith('threw TypeError'));
check('string', String(new FormData()));
check('own_keys', Reflect.ownKeys(form_of(['a', '1'])));
check('members', Reflect.ownKeys(FormData.prototype).map(String).sort());
for (const key of [
	'append',
	'delete',
	'entries',
	'forEach',
	'get',
	'getAll',
	'has',
	'keys',
	'set',
	'values'
]) {
	const { value, ...rest } = /** @type {PropertyDescriptor} */ (
		Object.getOwnPropertyDescriptor(FormData.prototype, key)
	);
	check(`member_${key}`, [value.length, value.name, rest]);
}
check('length', FormData.length);
check('iterates_by_entries', FormData.prototype[Symbol.iterator] === FormData.prototype.entries);
{
	const iterator = new FormData().keys();
	const prototype = Object.getPrototypeOf(iterator);
	check('iterator', [
		String(iterator),
		Reflect.ownKeys(prototype).map(String),
		Object.getPrototypeOf(prototype) === Object.getPrototypeOf(Object.getPrototypeOf([].keys()))
	]);
}

// an entry
const lone = 'a\ud800b';
const blob = new Blob(['ab'], { type: 'text/x' });
const file = new File(['abc'], 'f.txt', { type: 'text/y', lastModified: 5 });
check('text', entries(form_of(['a', '1'], ['a', '2'], [3, 4], [null, undefined], ['o', {}])));
check('well_formed', entries(form_of([lone, lone], ['f', blob, lone])));
check(
	'blob',
	entries(form_of(['a', blob], ['b', blob, 'n'], ['c', blob, undefined], ['d', blob, '']))
);
check('file', entries(form_of(['a', file], ['b', file, 'n'], ['c', file, undefined])));
check('file_is_the_same', form_of(['a', file]).get('a') === file);
check('file_renamed', [
	/** @type {File} */ (form_of(['a', file, 'n']).get('a')).lastModified,
	await /** @type {File} */ (form_of(['a', file, 'n']).get('a')).text()
]);
{
	const before = Date.now();
	const { lastModified } = /** @type {File} */ (form_of(['a', blob]).get('a'));
	check('blob_last_modified', lastModified >= before && lastModified <= Date.now());
}
class Mine extends File {}
check('subclass', entries(form_of(['a', new Mine([''], 'm')], ['b', new Mine([''], 'm'), 'n'])));
for (const [name, args] of /** @type {Array<[string, Array<any>]>} */ ([
	['none', []],
	['one', ['a']],
	['text_and_filename', ['a', 'b', 'c']],
	['text_and_undefined', ['a', 'b', undefined]],
	['symbol_name', [Symbol('s'), 'b']],
	['symbol_value', ['a', Symbol('s')]],
	['symbol_filename', ['a', blob, Symbol('s')]],
	['child_of_a_blob', ['a', Object.create(blob), 'n']]
])) {
	for (const member of /** @type {const} */ (['append', 'set'])) {
		check(
			`${member}_${name}`,
			outcome(() => /** @type {any} */ (new FormData())[member](...args))
		);
	}
}
for (const member of ['delete', 'get', 'getAll', 'has', 'forEach']) {
	check(
		`${member}_none`,
		outcome(() => /** @type {any} */ (new FormData())[member]())
	);
}
check(
	'for_each_number',
	outcome(() => new FormData().forEach(/** @type {any} */ (1)))
);
for (const member of ['append', 'delete', 'get', 'getAll', 'has', 'set', 'forEach', 'entries']) {
	for (const [name, receiver] of [
		['object', {}],
		['child', Object.create(new FormData())],
		['proxy', new Proxy(new FormData(), {})]
	]) {
		check(
			`receiver_${member}_${name}`,
			outcome(() => /** @type {any} */ (FormData.prototype)[member].call(receiver, 'a', 'b'))
		);
	}
}

// arguments are converted in order, once the receiver is known, and one's conversion can change
// the form
for (const member of /** @type {const} */ (['append', 'set'])) {
	/** @type {Array<string>} */
	const order = [];
	const form = form_of(['a', '1']);
	const said = (/** @type {string} */ text) => ({
		toString() {
			order.push(text);
			form.append(`during_${text}`, '2');
			return text;
		}
	});
	/** @type {any} */ (form)[member](said('name'), said('value'));
	/** @type {any} */ (form)[member](said('file'), blob, said('filename'));
	check(`converted_${member}`, [order, entries(form)]);
	order.length = 0;
	const thrown = outcome(() =>
		/** @type {any} */ (FormData.prototype)[member].call({}, said('name'), said('value'))
	);
	check(`receiver_first_${member}`, [order, thrown.startsWith('threw TypeError')]);
}
for (const member of ['get', 'getAll', 'has', 'delete']) {
	let converted = false;
	const name = { toString: () => ((converted = true), 'a') };
	outcome(() => /** @type {any} */ (FormData.prototype)[member].call({}, name));
	check(`receiver_first_${member}`, converted);
}

// the list
const many = () => form_of(['a', '1'], ['b', '2'], ['a', '3'], ['c', '4'], ['a', '5']);
check('get', [many().get('a'), many().get('c'), many().get('A'), many().get('')]);
check('get_all', [many().getAll('a'), many().getAll('d')]);
check('has', [many().has('a'), many().has('d')]);
for (const name of ['a', 'b', 'd']) {
	const deleted = many();
	check(`delete_${name}`, [/** @type {any} */ (deleted.delete(name)) ?? null, entries(deleted)]);
	const set = many();
	set.set(name, 'x');
	check(`set_${name}`, entries(set));
}
{
	const set = many();
	set.set('a', blob, 'n');
	check('set_file', entries(set));
}
check('keys', [...many().keys()]);
check('values', [...many().values()]);
{
	/** @type {Array<unknown>} */
	const calls = [];
	const form = many();
	form.forEach(function (/** @type {any} */ value, name, given) {
		calls.push([value, name, given === form, /** @type {any} */ (this)]);
	}, /** @type {any} */ ('me'));
	check('for_each', [calls.length, calls[0]]);
}
{
	// each step reads the list as it is by then
	const form = many();
	const seen = [];
	for (const [name, value] of form) {
		seen.push([name, value]);
		if (value === '1') form.delete('b');
		if (value === '4') form.append('d', '6');
	}
	check('iterated_while_changed', seen);
	const each = many();
	/** @type {Array<unknown>} */
	const visited = [];
	each.forEach((value) => {
		visited.push(value);
		if (value === '1') each.delete('b');
		if (value === '4') each.append('d', '6');
	});
	check('for_each_while_changed', visited);
}

// a body
/** @param {FormData | Response | Request} given */
const written = async (given) => {
	const body = given instanceof FormData ? new Response(given) : given;
	const type = /** @type {string} */ (body.headers.get('content-type'));
	const boundary = /boundary=(.*)$/.exec(type)?.[1] ?? 'none';
	return [type.replace(boundary, 'B'), (await body.text()).replaceAll(boundary, 'B')];
};
check('body_empty', await written(new FormData()));
check('body_text', await written(form_of(['a', '1'], ['b', '\u00e9\ufeff'], ['', ''])));
check(
	'body_lines',
	await written(form_of(['\n\r\r\n\n', '\n\r\r\n\n'], ['a\rb', 'c\r'], ['\n', '\n']))
);
check('body_escaped', await written(form_of(['a"\\%22;=\0', 'a"\\%22;=\0'])));
check(
	'body_file',
	await written(
		form_of(['a', file], ['b"\n', blob, 'q"\r\n\n%0A\\\u00e9'], ['c', new Blob(['\n']), 'n'])
	)
);
check('body_no_filename', await written(form_of(['a', new Blob(['x']), ''])));
check(
	'body_mixed',
	await written(form_of(['a', '1'], ['b', file], ['c', '2'], ['d', file], ['e', '3']))
);
const init = (/** @type {FormData} */ body) => ({ method: 'POST', body });
check(
	'body_of_a_request',
	await written(new Request('https://x.test/', init(form_of(['a', '1'], ['b', file]))))
);
for (const [name, form] of /** @type {const} */ ([
	['text', form_of(['a', '1'])],
	['file', form_of(['a', file])]
])) {
	const headers = { 'content-type': 'x/y' };
	const typed = new Response(form, { headers });
	const asked = new Request('https://x.test/', { ...init(form), headers });
	check(`typed_${name}`, [typed.headers.get('content-type'), asked.headers.get('content-type')]);
	const response = new Response(form);
	const copy = response.clone();
	const [text, copied] = await Promise.all([response.text(), copy.bytes()]);
	check(`clone_${name}`, [text === new TextDecoder().decode(copied), response.bodyUsed]);
	const request = new Request('https://x.test/', init(form));
	const taken = new Request(request);
	check(`taken_${name}`, [request.bodyUsed, taken.bodyUsed, (await taken.text()).length > 100]);
	const streamed = new Response(form);
	let size = 0;
	for await (const chunk of /** @type {any} */ (streamed.body)) size += chunk.length;
	check(`streamed_${name}`, [size, streamed.bodyUsed]);
	const read = await new Response(form).blob();
	check(`blob_${name}`, [read.type.replace(/-{4}.*/, 'B'), read.size]);
}
{
	// a change made once a body is made isn't in it, and one an `init`'s getter makes is
	const form = form_of(['a', '1']);
	const response = new Response(form, {
		get headers() {
			form.append('during', '2');
			return {};
		}
	});
	form.append('after', '3');
	form.delete('a');
	const [, text] = await written(response);
	check('changed', [text?.includes('"a"'), text?.includes('during'), text?.includes('after')]);
}
check('child_of_a_form', await new Response(Object.create(new FormData())).text());
check('proxy_of_a_form', await new Response(new Proxy(new FormData(), {})).text());
check(
	'with_get',
	outcome(() => new Request('https://x.test/', { body: new FormData() }))
);
{
	const form = form_of(['a', '1'], ['b', file]);
	/** @type {Set<unknown>} */
	const types = new Set();
	for (let i = 0; i < 8; i++) types.add(new Response(form).headers.get('content-type'));
	check('boundaries', types.size);
}
{
	// a name of its own, which isn't what a file is named
	const named = new File(['x'], 'real');
	Object.defineProperty(named, 'name', { value: 'own' });
	check('own_name', (await written(form_of(['a', named])))[1]?.includes('filename="own"'));
}
console.log(lines.join('\n'));
