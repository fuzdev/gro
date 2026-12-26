// `Response.prototype.textStream`, a line per case: what it decodes, however a character's bytes are
// split, and how it ends. It runs under Node too, and `fetch_text_stream.txt` is what Node 26
// prints for it (`node fetch_text_stream.js > fetch_text_stream.txt`), which gro's tests hold
// `gro run` to but for the lines they name.
const encoder = new TextEncoder();
/** @param {any} value */
const any = (value) => value;
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	console.log(`${name}=${JSON.stringify(value)}`);
/** @param {any} error */
const describe = (error) => `${error?.name}: ${error?.message}`;

/** @param {BodyInit | null} [body] @returns {ReadableStream<string>} */
const text_stream = (body) => any(new Response(body)).textStream();
/** @param {Array<unknown>} chunks */
const source = (...chunks) =>
	new ReadableStream({
		start(controller) {
			for (const chunk of chunks) controller.enqueue(chunk);
			controller.close();
		}
	});
/**
 * Every chunk `stream` gives, and the error it ends on.
 * @param {ReadableStream<string>} stream
 */
const read = async (stream) => {
	/** @type {Array<unknown>} */
	const chunks = [];
	try {
		for await (const chunk of stream) chunks.push(chunk);
	} catch (error) {
		chunks.push(describe(error));
	}
	return chunks;
};

const text = '\ufeffh\u00e9y \u{1f600}';
const bytes = encoder.encode(text);
check('string', await read(text_stream('h\u00e9y')));
check('bytes', await read(text_stream(bytes)));
check('blob', await read(text_stream(new Blob([bytes]))));
check('empty', await read(text_stream('')));
check('null', await read(text_stream()));
for (const size of [1, 2, 3]) {
	const chunks = [];
	for (let at = 0; at < bytes.length; at += size) chunks.push(bytes.slice(at, at + size));
	check(`chunks_of_${size}`, await read(text_stream(source(...chunks))));
}
check('truncated', await read(text_stream(new Uint8Array([97, 0xe2, 0x82]))));
check('invalid', await read(text_stream(new Uint8Array([97, 0xff, 98]))));
check('empty_chunks', await read(text_stream(source(new Uint8Array(), bytes, new Uint8Array()))));
check(
	'views',
	await read(text_stream(source(new Uint16Array([0x6161]), encoder.encode('b').buffer)))
);
const shared = (/** @type {string} */ text) => {
	const buffer = new SharedArrayBuffer(text.length);
	new Uint8Array(buffer).set(encoder.encode(text));
	return buffer;
};
check(
	'shared',
	await read(
		text_stream(source(new Uint8Array(shared('a')), shared('b'), new DataView(shared('cde'), 1, 1)))
	)
);
const buffers = [1, 2, 3].map(() => encoder.encode('gone').buffer);
const detached = [
	buffers[0],
	new DataView(/** @type {ArrayBuffer} */ (buffers[1])),
	new Uint16Array(/** @type {ArrayBuffer} */ (buffers[2]))
];
structuredClone(buffers, { transfer: buffers });
check('detached', await read(text_stream(source(...detached, encoder.encode('a')))));
/** @type {Array<number>} */
const nothing = new Array(100_000).fill(0);
check(
	'many_empty_chunks',
	await read(text_stream(source(...nothing.map(() => new Uint8Array()), encoder.encode('a'))))
);

const used = new Response('a');
const stream = any(used).textStream();
check('state', [used.bodyUsed, used.body?.locked, stream instanceof ReadableStream]);
await used.text().catch((error) => check('read_after', describe(error)));
check('rest', await read(stream));
const [left, right] = text_stream('tee').tee();
check('tee', [await read(left), await read(right)]);

// how it ends
check(
	'source_fails',
	await read(
		text_stream(
			new ReadableStream({
				async pull(controller) {
					controller.enqueue(encoder.encode('a'));
					await 0;
					controller.error(new RangeError('mine'));
				}
			})
		)
	)
);
/** @type {Array<unknown>} */
const cancelled = [];
const open = (/** @type {unknown} */ chunk) =>
	new ReadableStream({
		start(controller) {
			controller.enqueue(chunk);
		},
		cancel(reason) {
			cancelled.push(reason instanceof Error ? reason.name : reason);
		}
	});
check('not_bytes', await read(text_stream(open('text'))));
const reader = text_stream(open(encoder.encode('a'))).getReader();
check('before_cancel', (await reader.read()).value);
const waiting = reader.read();
await reader.cancel('mine');
check('read_waiting_at_cancel', (await waiting).done);
await text_stream(open(encoder.encode('a'))).cancel('unread');
// a source that's piped hears of it a few turns later
await new Promise((resolve) => setTimeout(resolve, 10));
check('cancelled', cancelled);
const failing = new ReadableStream({
	cancel() {
		throw new RangeError('from cancel');
	}
});
check('cancel_fails', await text_stream(failing).cancel().then(String, describe));
const waits = new ReadableStream({ cancel: () => new Promise(() => {}) });
check(
	'cancel_waits',
	await Promise.race([
		text_stream(waits).cancel().then(String),
		new Promise((resolve) => setTimeout(resolve, 1000, 'waited'))
	])
);
// cancelled while a read of it waits, the source stays locked until its own cancel settles
/** @type {() => void} */
let settle = () => {};
const slow = new Response(
	new ReadableStream({ cancel: () => new Promise((resolve) => (settle = () => resolve())) })
);
const slow_text = any(slow).textStream();
await new Promise((resolve) => setTimeout(resolve, 10));
await slow_text.cancel();
await new Promise((resolve) => setTimeout(resolve, 10));
const while_cancelling = slow.body?.locked;
settle();
await new Promise((resolve) => setTimeout(resolve, 10));
check('cancelling', [while_cancelling, slow.body?.locked]);

// the source is unlocked once it's done with
/** @type {Record<string, [BodyInit, (stream: ReadableStream<string>) => Promise<unknown>]>} */
const ends = {
	read: ['a', read],
	cancelled: ['a', (stream) => stream.cancel()],
	cancelled_in_vain: [
		new ReadableStream({
			cancel() {
				throw new RangeError('from cancel');
			}
		}),
		(stream) => stream.cancel()
	],
	cancelled_after_its_end: [
		'a',
		async (stream) => {
			await new Promise((resolve) => setTimeout(resolve, 10));
			await stream.cancel();
		}
	],
	cancelled_before_its_last_text: [
		new Uint8Array([0xe2]),
		async (stream) => {
			await new Promise((resolve) => setTimeout(resolve, 10));
			await stream.cancel();
		}
	],
	failed: [
		new ReadableStream({
			pull(controller) {
				controller.error(new RangeError('mine'));
			}
		}),
		read
	],
	not_bytes: [source('text'), read]
};
for (const [name, [body, end]] of Object.entries(ends)) {
	const response = new Response(body);
	await end(any(response).textStream());
	await new Promise((resolve) => setTimeout(resolve, 10));
	check(`${name}_unlocked`, [response.bodyUsed, response.body?.locked]);
}
