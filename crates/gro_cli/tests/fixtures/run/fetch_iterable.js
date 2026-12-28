// An async iterable as the body of a `Request` or a `Response`, a line per case: what counts as one,
// what its chunks become, what of it runs and when, and how it ends. It runs under Node too, and
// `fetch_iterable.txt` is what Node 26 prints for it (`node fetch_iterable.js >
// fetch_iterable.txt`), which gro's tests hold `gro run` to but for the lines they name.
/** @type {Array<string>} */
const lines = [];
const any = (/** @type {unknown} */ value) => /** @type {any} */ (value);
const describe = (/** @type {any} */ error) =>
	`${error?.constructor?.name}: ${error?.message ?? error}`;
/** Adds what calling `f` gives, awaited, or what it throws or rejects with. */
const check = async (/** @type {string} */ name, /** @type {() => unknown} */ f) => {
	let shown;
	try {
		const returned = f();
		try {
			shown = JSON.stringify((await returned) ?? null);
		} catch (error) {
			shown = `rejected ${describe(error)}`;
		}
	} catch (error) {
		shown = `threw ${describe(error)}`;
	}
	lines.push(`${name}=${shown}`);
};
const encode = (/** @type {string} */ text) => new TextEncoder().encode(text);
const settled = () => new Promise((resolve) => setTimeout(resolve, 5));
const post = (/** @type {unknown} */ body, /** @type {object} */ init = {}) =>
	new Request('https://x.test/', any({ method: 'POST', body, duplex: 'half', ...init }));
const respond = (/** @type {unknown} */ body, /** @type {object} */ init = {}) =>
	new Response(any(body), init);
/**
 * An async iterable of `steps`, each a chunk or a function that gives a result, which writes to its
 * `log` what's called on it and with what.
 */
const iterable = (/** @type {Array<unknown>} */ ...steps) => {
	/** @type {Array<string>} */
	const log = [];
	return {
		log,
		[Symbol.asyncIterator]() {
			log.push('open');
			let i = 0;
			return {
				next(/** @type {Array<unknown>} */ ...args) {
					log.push(`next ${args.length}`);
					if (i === steps.length) return Promise.resolve({ value: undefined, done: true });
					const step = steps[i++];
					return typeof step === 'function'
						? step()
						: Promise.resolve({ value: step, done: false });
				},
				return(/** @type {unknown} */ reason) {
					log.push(`return ${reason}`);
					return Promise.resolve({ value: undefined, done: true });
				}
			};
		}
	};
};
const generator = async function* (/** @type {Array<unknown>} */ ...chunks) {
	yield* chunks;
};

// what is one, on each class
class Lines {
	async *[Symbol.asyncIterator]() {
		yield 'iterated';
	}
	toString() {
		return 'text';
	}
}
for (const [kind, make] of /** @type {const} */ ([
	['response', respond],
	['request', post]
])) {
	for (const [name, body] of Object.entries({
		generator: generator(encode('a'), 'b'),
		instance: new Lines(),
		function: Object.assign(() => {}, {
			[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
		}),
		frozen: Object.freeze(new Lines()),
		sync_generator: (function* () {
			yield encode('a');
		})(),
		array: ['a', 'b'],
		string_object: new String('text'),
		null_method: { [Symbol.asyncIterator]: null },
		undefined_method: { [Symbol.asyncIterator]: undefined },
		no_method: { [Symbol.asyncIterator]: 1 },
		// each is what it is, whatever it iterates as
		stream: Object.assign(new Response('stream').body ?? {}, {
			[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
		}),
		blob: Object.assign(new Blob(['blob'], { type: 'x/y' }), new Lines(), {
			[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
		}),
		bytes: Object.assign(encode('bytes'), {
			[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
		}),
		params: Object.assign(new URLSearchParams('a=b'), {
			[Symbol.asyncIterator]: Lines.prototype[Symbol.asyncIterator]
		})
	})) {
		await check(`${kind}_${name}`, async () => {
			const made = make(body);
			return [made.headers.get('content-type'), await made.text()];
		});
	}
	await check(`${kind}_typed`, () => [
		...make(iterable('a'), { headers: { 'content-type': 'c/d' } }).headers
	]);
	await check(`${kind}_reads`, async () => [
		await make(iterable('{"a":', '1}')).json(),
		[...(await make(iterable('ab')).bytes())],
		(await make(iterable('ab')).arrayBuffer()).byteLength,
		(await make(iterable('ab', 'c')).blob()).size
	]);
	await check(`${kind}_text_stream`, async () => {
		let text = '';
		for await (const part of any(
			make(iterable(Uint8Array.of(0xc3), Uint8Array.of(0xa9)))
		).textStream()) {
			text += part;
		}
		return text;
	});
	await check(`${kind}_body`, async () => {
		const made = make(iterable('a', 'b'));
		const { body } = made;
		const chunks = [];
		for await (const chunk of any(body)) chunks.push([chunk.constructor.name, ...chunk]);
		return [body instanceof ReadableStream, body === made.body, made.bodyUsed, chunks];
	});
}
await check('request_without_duplex', () => post(iterable('a'), { duplex: undefined }));
await check('request_with_get', () => post(iterable('a'), { method: 'GET' }));
await check('response_with_204', () => respond(iterable('a'), { status: 204 }));

// its method is read once, and none of it runs until it's read
await check('method_reads', async () => {
	let reads = 0;
	const body = {
		get [Symbol.asyncIterator]() {
			reads++;
			return () => generator('a');
		}
	};
	return [await respond(body).text(), await post(body).text(), reads];
});
for (const [name, use] of /** @type {Array<[string, (body: object) => unknown]>} */ ([
	['made', (body) => respond(body)],
	['body', (body) => respond(body).body],
	['locked', (body) => respond(body).body?.getReader()],
	['cloned', (body) => respond(body).clone()],
	['rewrapped', (body) => respond(respond(body).body)],
	['request_of_a_request', (body) => new Request(post(body)).body],
	['one_read', (body) => respond(body).body?.getReader().read()],
	['refused', (body) => check('refused_get', () => post(body, { method: 'GET' }))]
])) {
	await check(`runs_when_${name}`, async () => {
		const body = iterable('a', 'b', 'c');
		await use(body);
		await settled();
		return body.log;
	});
}
await check('runs_to_its_end', async () => {
	const body = iterable('a', 'b');
	return [await respond(body).text(), body.log];
});

// its chunks
for (const [name, chunk] of Object.entries({
	empty: '',
	no_bytes: new Uint8Array(0),
	subclass: new (class extends Uint8Array {})([97]),
	subarray: encode('xaby').subarray(1, 3),
	shared: new Uint8Array(new SharedArrayBuffer(1)),
	detached: (() => {
		const bytes = encode('a');
		structuredClone(bytes.buffer, { transfer: [bytes.buffer] });
		return bytes;
	})(),
	array_buffer: encode('a').buffer,
	data_view: new DataView(encode('a').buffer),
	uint16: Uint16Array.of(97),
	string_object: new String('a'),
	array: [97],
	number: 1,
	null: null,
	undefined,
	object: {}
})) {
	await check(`chunk_${name}`, async () => {
		const body = iterable('<', chunk, '>');
		let given;
		try {
			given = await respond(body).text();
		} catch (error) {
			given = describe(error);
		}
		await settled();
		return [given, body.log.length, body.log.at(-1)?.split(' ')[0]];
	});
}
await check('chunk_lone_surrogates', async () => [
	...(await respond(iterable('\ud83d', '\ude00')).bytes())
]);
await check(
	'chunk_byte_order_mark',
	async () => (await respond(iterable('\ufeffa')).bytes()).length
);
await check('chunk_is_the_program_s', async () => {
	const chunk = encode('a');
	const { body } = respond(iterable(chunk));
	const { value } = any(await body?.getReader().read());
	value.fill(98);
	return [chunk.length, chunk[0], value === chunk];
});
await check('chunk_is_as_given', async () => {
	const chunk = encode('a');
	const reader = respond(
		(async function* () {
			for (const code of [97, 98, 99]) {
				chunk[0] = code;
				yield chunk;
			}
		})()
	).body?.getReader();
	const read = [];
	for (;;) {
		const { done, value } = any(await reader?.read());
		if (done) return read;
		read.push(value[0]);
	}
});
await check('chunk_of_a_byob_reader', async () => {
	const reader = any(respond(iterable('abc', 'd')).body).getReader({ mode: 'byob' });
	const read = [];
	for (;;) {
		const { done, value } = await reader.read(new Uint8Array(2));
		if (done) return read;
		read.push([...value]);
	}
});

// how it fails, with the program's own error
const own = new RangeError('mine');
const fails = () => Promise.reject(own);
for (const [name, body] of Object.entries({
	rejects: iterable('a', fails),
	throws: iterable('a', () => {
		throw own;
	}),
	generator: (async function* () {
		yield 'a';
		throw own;
	})()
})) {
	await check(`failed_${name}`, async () => {
		const response = respond(body);
		const error = await response.text().catch((/** @type {unknown} */ error) => error);
		await settled();
		return [error === own, response.bodyUsed, any(body).log?.at(-1)];
	});
}
await check('failed_with_undefined', () =>
	respond(iterable(() => Promise.reject(undefined)))
		.text()
		.then(
			() => 'read',
			(/** @type {unknown} */ error) => [String(error)]
		)
);
await check('failed_stream_read', async () => {
	const reader = respond(iterable('a', fails)).body?.getReader();
	await reader?.read();
	return await reader?.read().catch((/** @type {unknown} */ error) => error === own);
});
await check('no_iterator', () => respond({ [Symbol.asyncIterator]: () => 1 }).text());
await check('no_result', () => respond(iterable(() => 1)).text());
await check('a_result_at_once', () =>
	respond(
		iterable(
			() => ({ value: 'a', done: false }),
			() => ({ value: 'dropped', done: true })
		)
	).text()
);
await check('the_last_result_s_value_is_unread', () =>
	respond(
		iterable('a', () => ({
			done: true,
			get value() {
				throw own;
			}
		}))
	).text()
);
await check('open_throws', () =>
	respond({
		[Symbol.asyncIterator]() {
			throw own;
		}
	}).text()
);

// how a program ends it
await check('cancelled', async () => {
	const body = iterable('a', 'b');
	const reader = respond(body).body?.getReader();
	await reader?.read();
	return [await reader?.cancel('why'), body.log];
});
await check('cancelled_unread', async () => {
	const body = iterable('a');
	await respond(body).body?.cancel('why');
	return [body.log[0], body.log.at(-1)];
});
await check('cancelled_during_a_read', async () => {
	/** @type {(result: unknown) => void} */
	let answer = () => {};
	const body = iterable(() => new Promise((resolve) => (answer = resolve)), 'b');
	const reader = respond(body).body?.getReader();
	const read = reader?.read();
	await settled();
	await reader?.cancel('why');
	answer({ value: '', done: false });
	await settled();
	return [await read, body.log.slice(-2)];
});
// by code of the iterable's own, while it's being read
for (const at of ['method', 'next_getter', 'next', 'done', 'value']) {
	await check(`cancelled_by_its_${at}`, async () => {
		/** @type {Array<string>} */
		const log = [];
		/** @type {ReadableStreamDefaultReader | undefined} */
		let reader;
		const reached = (/** @type {string} */ place) => {
			if (place === at) void reader?.cancel('why');
		};
		const result = {
			get done() {
				reached('done');
				return false;
			},
			get value() {
				reached('value');
				return 'a';
			}
		};
		const iterator = {
			get next() {
				reached('next_getter');
				return () => {
					log.push('next');
					reached('next');
					return result;
				};
			},
			return(/** @type {unknown} */ reason) {
				log.push(`return ${reason}`);
				return {};
			}
		};
		reader = respond({
			[Symbol.asyncIterator]() {
				reached('method');
				return iterator;
			}
		}).body?.getReader();
		const read = await reader?.read();
		await settled();
		return [read, log];
	});
}
await check('cancelled_generator', async () => {
	const ran = [];
	const reader = respond(
		(async function* () {
			try {
				yield 'a';
				yield 'b';
			} finally {
				ran.push('finally');
			}
		})()
	).body?.getReader();
	await reader?.read();
	await reader?.cancel();
	return ran;
});
/** A body whose iterator's `return` is `end`, read once, then cancelled. */
const ended_by = async (/** @type {unknown} */ end) => {
	const next = () => Promise.resolve({ value: 'a', done: false });
	const reader = respond({
		[Symbol.asyncIterator]: () => ({ next, return: end })
	}).body?.getReader();
	await reader?.read();
	return await reader?.cancel('why');
};
await check('cancelled_with_no_return', () => ended_by(undefined));
await check('cancelled_with_a_null_return', () => ended_by(null));
await check('cancelled_return_rejects', () => ended_by(fails));
await check('cancelled_return_gives_nothing', () => ended_by(() => undefined));
await check('bad_chunk_return_rejects', async () => {
	const next = () => Promise.resolve({ value: 1, done: false });
	return await respond({ [Symbol.asyncIterator]: () => ({ next, return: fails }) }).text();
});

// what's made of it reads it once between them
await check('used', async () => {
	const response = respond(iterable('a'));
	const before = response.bodyUsed;
	const read = response.text();
	const during = response.bodyUsed;
	await read;
	return [before, during, response.bodyUsed, await response.text().catch(() => 'refused')];
});
await check('clones', async () => {
	const body = iterable('a', 'b');
	const response = respond(body);
	const clone = response.clone();
	const again = clone.clone();
	return [await again.text(), await response.text(), await clone.text(), body.log.length];
});
await check('clone_of_a_request', async () => {
	const request = post(iterable('a', 'b'));
	const clone = request.clone();
	return [await clone.text(), await request.text()];
});
await check('taken_by_a_request', async () => {
	const request = post(iterable('a', 'b'));
	const taker = new Request(request);
	return [request.bodyUsed, taker.bodyUsed, await taker.text(), taker.bodyUsed];
});
await check('taken_with_its_stream', async () => {
	const request = post(iterable('a', 'b'));
	const { body } = request;
	const taker = new Request(request);
	return [request.bodyUsed, body?.locked, await taker.text(), await new Request(post('c')).text()];
});
await check('rewrapped', async () => {
	const response = respond(iterable('a', 'b'));
	const other = respond(response.body, { status: 201 });
	return [await other.text(), response.bodyUsed];
});
await check('one_generator_twice', async () => {
	const body = generator('a');
	return [await respond(body).text(), await respond(body).text()];
});
await check('piped', async () => {
	/** @type {Array<number>} */
	const written = [];
	await respond(iterable('a', 'b')).body?.pipeTo(
		new WritableStream({ write: (chunk) => void written.push(...chunk) })
	);
	return written;
});
console.log(lines.join('\n'));
