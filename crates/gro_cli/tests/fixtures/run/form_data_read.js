// `formData()` on a `Request` and a `Response`, a line per case: what each kind of body is read
// as, what each `Content-Type` is, how a read leaves the body, and what a file of a form is, with
// every refusal's class, name, code, and message. It runs under Node too, and `form_data_read.txt`
// is what Node 26 prints for it (`node form_data_read.js > form_data_read.txt`), which gro's tests
// hold `gro run` to but for the lines they name.
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${typeof value === 'string' ? value : JSON.stringify(value)}`);
/** What `f` settles to, or its error. */
const outcome = async (/** @type {() => unknown} */ f) => {
	try {
		return `returned ${JSON.stringify(await f())}`;
	} catch (error) {
		const { constructor, name, code, message } = /** @type {any} */ (error);
		return `threw ${constructor.name} ${name} ${code}: ${message}`;
	}
};
/** A form's entries, each file as its fields and its text. */
const entries = async (/** @type {FormData} */ form) => {
	/** @type {Array<unknown>} */
	const shown = [];
	for (const [name, value] of form) {
		shown.push(
			typeof value === 'string'
				? [name, value]
				: [name, value.constructor.name, value.name, value.type, value.size, await value.text()]
		);
	}
	return shown;
};
const MULTIPART = 'multipart/form-data; boundary=B';
const URLENCODED = 'application/x-www-form-urlencoded';
/** @param {any} body @param {string | null} type - none given for `null` */
const response_of = (body, type) =>
	new Response(body, { headers: type === null ? {} : { 'content-type': type } });
/** @param {any} body @param {string | null} type - none given for `null` */
const request_of = (body, type) =>
	new Request('https://x.test/', {
		method: 'POST',
		body,
		headers: type === null ? {} : { 'content-type': type },
		duplex: 'half'
	});
/** Reads `body` from a response and a request of it, a line for each. */
const read = async (
	/** @type {string} */ name,
	/** @type {any} */ body,
	/** @type {string | null} */ type = MULTIPART
) => {
	for (const [kind, made] of /** @type {const} */ ([
		['response', response_of],
		['request', request_of]
	])) {
		const given = typeof body === 'function' ? body() : body;
		check(
			`${name}_${kind}`,
			await outcome(async () => entries(await made(given, type).formData()))
		);
	}
};
const NAMED = 'Content-Disposition: form-data; name="a"';
/** A body of one part with the headers `head`. */
const part = (/** @type {string} */ head, value = '1') =>
	`--B\r\n${head}\r\n\r\n${value}\r\n--B--\r\n`;

// the methods
for (const Class of [Response, Request]) {
	const { value, ...rest } = /** @type {any} */ (
		Object.getOwnPropertyDescriptor(Class.prototype, 'formData')
	);
	check(`method_${Class.name}`, [value.length, value.name, rest]);
	const { formData } = Class.prototype;
	check(
		`receiver_${Class.name}`,
		(await outcome(() => formData.call(/** @type {any} */ ({})))).startsWith('threw TypeError')
	);
}

// what's read
const whole = [
	`--B\r\n${NAMED}\r\n\r\n1\r\n2\n\r\n`,
	`--B\r\n${NAMED}\r\n\r\n\u00e9\u{1f600}\r\n`,
	'--B\r\nContent-Disposition: form-data; name="f%22%0D%0A"; filename="\u00e9%22.txt"\r\n',
	'Content-Type: Text/X; a=B\r\n\r\n\u00e9\0\r\n',
	'--B\r\ncontent-disposition: FORM-DATA; name=g; filename=h\r\n\r\n\r\n',
	'--B--\r\n'
].join('');
const bytes = new TextEncoder().encode(whole);
const streamed = () =>
	new ReadableStream({
		start(controller) {
			for (let at = 0; at < bytes.length; at += 7) controller.enqueue(bytes.slice(at, at + 7));
			controller.close();
		}
	});
await read('text', whole);
await read('bytes', bytes);
await read('view', new Uint8Array([0, ...bytes, 0]).subarray(1, -1));
await read('buffer', bytes.buffer);
await read('blob', new Blob([bytes.slice(0, 50), bytes.slice(50)]));
await read('stream', streamed);
await read('no_entries', '--B--\r\n');
await read('preamble_and_epilogue', `hello\r\n${part(NAMED)}bye`);
await read('byte_order_mark', part(NAMED, '\ufeff1'));
await read('not_utf8', new Uint8Array([...bytes].map((byte) => (byte === 0xc3 ? 0xff : byte))));
await read('bad_type', part(`${NAMED}; filename="f"\r\nContent-Type: \u00e9/x`));
await read('empty_filename', part(`${NAMED}; filename=""`));
await read('empty_name', part('Content-Disposition: form-data; name=""'));
await read('path_in_filename', part(`${NAMED}; filename="../x/y"`));
await read('extended_filename', part(`${NAMED}; filename="f"; filename*=UTF-8''%e2%82%ac`));
await read('proto_name', part('Content-Disposition: form-data; name="__proto__"'));
await read('urlencoded', 'a=1&a=b+c&%C3%A9=%f0%9f%98%80&d&=e&&f=%zz%ff&g=h=i;j', URLENCODED);
await read('urlencoded_empty', '', URLENCODED);
await read('urlencoded_byte_order_mark', '\ufeffa=\ufeff', URLENCODED);
await read('params', new URLSearchParams([['a b', '\u00e9&=']]), null);
await read(
	'form',
	() => {
		const form = new FormData();
		form.append('a"\n', 'b\nc');
		form.append('f', new File(['x\ny'], 'n"\r', { type: 'a/b' }));
		return form;
	},
	null
);

// the type
for (const [name, type] of Object.entries({
	upper: 'MULTIPART/Form-Data; BOUNDARY=B',
	quoted: 'multipart/form-data; boundary="B"',
	escaped: 'multipart/form-data; boundary="\\B"',
	another_first: 'multipart/form-data; charset=utf-8; boundary=B',
	another_after: 'multipart/form-data; boundary=B; charset=utf-8',
	two_boundaries: 'multipart/form-data; boundary=B; boundary=C',
	no_boundary: 'multipart/form-data',
	empty_boundary: 'multipart/form-data; boundary=',
	empty_quoted_boundary: 'multipart/form-data; boundary=""',
	other_boundary: 'multipart/form-data; boundary=C',
	latin_boundary: 'multipart/form-data; boundary="\u00e9"',
	extended_boundary: "multipart/form-data; boundary=B; boundary*=utf-8''C",
	two_types: 'text/plain, multipart/form-data; boundary=B',
	two_forms: 'multipart/form-data; boundary=C, multipart/form-data; boundary=B',
	form_and_params: 'multipart/form-data; boundary=B, application/x-www-form-urlencoded',
	mixed: 'multipart/mixed; boundary=B',
	json: 'application/json',
	no_type: 'x'
})) {
	await read(`type_${name}`, part(NAMED), type);
}
await read(
	'type_escaped_quote',
	part(NAMED).replaceAll('--B', '--a"b\\c'),
	'multipart/form-data; boundary="a\\"b\\\\c"'
);
await read('type_params', 'a=1', 'application/x-www-form-urlencoded; charset=latin1');
await read(
	'type_params_twice',
	'a=1',
	'application/x-www-form-urlencoded, application/x-www-form-urlencoded'
);
await read('type_none', bytes, null);
await read('null', null);
await read('null_no_type', null, null);
await read('null_urlencoded', null, URLENCODED);
await read('empty', '');

// a few of the bodies no browser sends, which runtimes read differently or take the last of
const two = '1\r\n--B\r\nContent-Disposition: form-data; name="b"\r\n\r\n2';
await read('text_before', `x${part(NAMED)}`);
await read('line_feeds', part(NAMED).replaceAll('\r\n', '\n'));
await read('after_the_end', `${part(NAMED)}${part(NAMED)}`);
await read('no_end', part(NAMED, two).slice(0, -7));
await read('boundary_and_more', part(NAMED, two.replace('--B', '--BX')));
await read('blank_after_boundary', part(NAMED, two.replace('--B', '--B ')));
await read('names', part(`${NAMED}; name="b"`));
await read('filenames', part(`${NAMED}; filename="f"; filename="g"`));
await read('dispositions', part(`${NAMED}\r\n${NAMED.replace('"a"', '"b"')}`));
await read('types', part(`${NAMED}; filename=f\r\nContent-Type: a/b\r\nContent-Type: c/d`));
await read('extended_name', part(`${NAMED}; name*=utf-8''b`));
await read('continued_name', part('Content-Disposition: form-data; name*0="a"; name*1="b"'));
await read('folded', part(NAMED.replace('; ', ';\r\n ')));
await read('encoded', part(`${NAMED}\r\nContent-Transfer-Encoding: base64`, 'MQ=='));
await read('nameless', part('Content-Disposition: form-data'));
await read('no_disposition', part('Content-Type: a/b'));
await read('attachment', part(NAMED.replace('form-data', 'attachment')));
await read('not_a_header', part(`${NAMED}\r\njunk`));
await read('nul', part(NAMED.replace('"a"', '"a\0"')));

// the body afterwards
for (const [kind, made] of /** @type {const} */ ([
	['response', response_of],
	['request', request_of]
])) {
	const used = made(part(NAMED), MULTIPART);
	const reading = used.formData();
	check(`used_${kind}`, [used.bodyUsed, await entries(await reading)]);
	check(`used_twice_${kind}`, (await outcome(() => used.formData())).startsWith('threw TypeError'));
	check(`used_text_${kind}`, (await outcome(() => used.text())).startsWith('threw TypeError'));
	const refused = made('x', MULTIPART);
	const failed = (await outcome(() => refused.formData())).startsWith('threw TypeError');
	check(`used_refused_${kind}`, [failed, refused.bodyUsed]);
	const empty = made(null, URLENCODED);
	check(`used_null_${kind}`, [await outcome(() => empty.formData()), empty.bodyUsed]);
	const locked = made(streamed(), MULTIPART);
	locked.body?.getReader();
	check(`locked_${kind}`, (await outcome(() => locked.formData())).startsWith('threw TypeError'));
	const original = made(streamed(), MULTIPART);
	const clone = original.clone();
	check(`cloned_${kind}`, [
		(await entries(await original.formData())).length,
		(await entries(await clone.formData())).length
	]);
	const failing = new ReadableStream({
		pull() {
			throw new RangeError('own');
		}
	});
	check(`failing_${kind}`, await outcome(() => made(failing, MULTIPART).formData()));
}

{
	// a form that was read, and its files
	const before = Date.now();
	const form = await response_of(whole, MULTIPART).formData();
	const after = Date.now();
	check('is_a_form', [form instanceof FormData, form.constructor === FormData]);
	const file = /** @type {File} */ (form.get('g'));
	const [, , [, first], [, second]] = /** @type {Array<any>} */ ([...form]);
	check('same_file', [
		file === second,
		file === form.getAll('g')[0],
		file === [...form.values()][3],
		first === form.get('f"\r\n')
	]);
	/** @type {Array<unknown>} */
	const called = [];
	form.forEach((value, name) => called.push([name, value === second || value === first]));
	check('for_each', called);
	check('last_modified', [
		before <= file.lastModified && file.lastModified <= after,
		first.lastModified === file.lastModified
	]);
	{
		// a file asked for later is what was read, whatever a program writes over since
		const given = new TextEncoder().encode(whole);
		const original = response_of(given, MULTIPART);
		const clone = original.clone();
		const later = await original.formData();
		(await clone.bytes()).fill(120);
		given.fill(120);
		check('written_over', (await entries(later)).slice(2));
	}
	form.append('h', first);
	form.delete('g');
	form.set('a', '3');
	check('changed', await entries(form));
	// and sent on, its files read or not
	const again = await new Response(form).formData();
	check('sent_on', (await entries(again)).slice(1));
	const unread = await response_of(whole, MULTIPART).formData();
	check('sent_on_unread', await entries(await new Response(unread).formData()));
}
console.log(lines.join('\n'));
