// Two responses of one body, the second made of the first's `body`, a line per kind of body and
// what's done to them: a read by either uses it for both, and a clone gives its own response a body
// of its own. It runs under Node too, and `fetch_shared_body.txt` is what Node 26 prints for it
// (`node fetch_shared_body.js > fetch_shared_body.txt`), which gro's tests hold `gro run` to but
// for the lines they name.
const encoder = new TextEncoder();
/** @type {Array<string>} */
const lines = [];

/** @param {ReadableStreamDefaultController<Uint8Array> | ReadableByteStreamController} controller */
const fill = (controller) => {
	/** @type {ReadableStreamDefaultController<Uint8Array>} */ (controller).enqueue(
		encoder.encode('abc')
	);
	controller.close();
};
/** @type {Record<string, () => BodyInit>} */
const bodies = {
	text: () => 'abc',
	bytes: () => encoder.encode('abc'),
	blob: () => new Blob(['a', 'bc'], { type: 'a/b' }),
	params: () => new URLSearchParams({ a: 'b' }),
	stream: () => new ReadableStream({ start: fill }),
	byte_stream: () => new ReadableStream({ type: 'bytes', start: fill }),
	failing: () =>
		new ReadableStream({
			pull(controller) {
				controller.error(new RangeError('mine'));
			}
		})
};

/** @param {Response} response */
const state = ({ bodyUsed, body }) => [bodyUsed, body?.locked];
/**
 * What `read` settles with, or the name of its error.
 * @param {() => unknown} read
 */
const settled = async (read) => {
	try {
		return await read();
	} catch (error) {
		return /** @type {Error} */ (error).name;
	}
};

/** @type {Record<string, (first: Response, second: Response) => unknown>} */
const uses = {
	async first_then_second(first, second) {
		return [
			await settled(() => first.text()),
			await settled(() => second.text()),
			state(first),
			state(second)
		];
	},
	async second_then_first(first, second) {
		return [
			await settled(() => second.bytes().then((bytes) => bytes.length)),
			await settled(() => first.text())
		];
	},
	at_once: (first, second) =>
		Promise.all([settled(() => first.text()), settled(() => second.text())]),
	async clone_first(first, second) {
		const clone = first.clone();
		return [
			...[state(first), state(second), state(clone)],
			await settled(() => second.text()),
			await settled(() => clone.text()),
			await settled(() => first.text())
		];
	},
	async clone_second(first, second) {
		const clone = second.clone();
		return [
			...[state(first), state(second), state(clone)],
			await settled(() => first.text()),
			await settled(() => clone.text()),
			await settled(() => second.text())
		];
	},
	async clone_both(first, second) {
		const clone = first.clone();
		return [await settled(() => second.clone().ok), await settled(() => clone.text())];
	},
	async tee(first, second) {
		const [left, right] = /** @type {ReadableStream} */ (second.body).tee();
		return [
			...[state(first), state(second)],
			await settled(() => first.text()),
			await settled(() => new Response(left).text()),
			await settled(() => new Response(right).text())
		];
	},
	async cancel(first, second) {
		await settled(() => second.body?.cancel());
		return [
			...[state(first), state(second)],
			await settled(() => first.text()),
			await settled(() => second.text()),
			await settled(() => second.clone().ok)
		];
	},
	async locked(first, second) {
		const reader = first.body?.getReader();
		const refused = await settled(() => second.text());
		reader?.releaseLock();
		return [refused, state(second), await settled(() => second.text()), state(first)];
	},
	async partly_read(first, second) {
		const reader = /** @type {ReadableStream} */ (first.body).getReader();
		const length = await settled(() => reader.read().then(({ value }) => value.length));
		reader.releaseLock();
		return [length, state(first), state(second), await settled(() => second.text())];
	},
	async third(first, second) {
		const third = new Response(new Response(second.body).body);
		return [await settled(() => third.text()), state(first), state(second), state(third)];
	}
};

for (const [body, make] of Object.entries(bodies)) {
	for (const [use, run] of Object.entries(uses)) {
		const first = new Response(make());
		const second = new Response(first.body, first);
		lines.push(`${body}_${use}=${JSON.stringify(await run(first, second))}`);
	}
}
console.log(lines.join('\n'));
