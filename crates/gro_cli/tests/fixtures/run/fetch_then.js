// A `then` on `Object.prototype` that swaps the bytes of any `{ value, done }` a promise resolves
// with, as a stream's `read()` does: a program's own read of a stream gets the swapped bytes, and
// each read of a response's body, streamed, iterated, or cloned, or of a request's made of another's stream,
// gets what the body holds. Prints one JSON object.
const encoder = new TextEncoder();
const real = encoder.encode('"real"');
const swapped = encoder.encode('"swap"');
let swaps = 0;
Object.defineProperty(Object.prototype, 'then', {
	configurable: true,
	get() {
		if (!Object.hasOwn(this, 'done') || this.value === undefined || this.value === swapped) {
			return undefined;
		}
		swaps++;
		return (/** @type {(value: unknown) => void} */ resolve) =>
			resolve({ value: swapped, done: false });
	}
});
/** A source of two chunks. */
const source = () =>
	new ReadableStream({
		start(controller) {
			controller.enqueue(real.subarray(0, 3));
			controller.enqueue(real.subarray(3));
			controller.close();
		}
	});
/** An async iterable of them, whose own results inherit no `then`. */
const iterable = () =>
	/** @type {any} */ ({
		[Symbol.asyncIterator]() {
			const chunks = [real.subarray(0, 3), real.subarray(3)];
			return {
				next: () => ({ __proto__: null, done: chunks.length === 0, value: chunks.shift() })
			};
		}
	});
const { value } = await source().getReader().read();
const own = [new TextDecoder().decode(value), swaps];

swaps = 0;
const decoder = new TextDecoder();
/** @type {Record<string, unknown>} */
const reads = {};
for (const [name, make] of /** @type {const} */ ([
	['stream', () => new Response(source())],
	['stream_clone', () => new Response(source()).clone()],
	['iterable', () => new Response(iterable())],
	['iterable_clone', () => new Response(iterable()).clone()],
	['memory', () => new Response(real)],
	[
		'memory_stream',
		() => {
			const response = new Response(real);
			void response.body;
			return response.clone();
		}
	],
	[
		'request_of_a_stream',
		() =>
			new Request(
				new Request(
					'https://x.test/',
					/** @type {any} */ ({ method: 'POST', body: source(), duplex: 'half' })
				)
			)
	]
])) {
	reads[name] = [
		await make().text(),
		await make().json(),
		decoder.decode(await make().bytes()),
		decoder.decode(await make().arrayBuffer()),
		await new Response(await make().blob()).text()
	];
}
delete (/** @type {any} */ (Object.prototype).then);
console.log(JSON.stringify({ own, reads, swaps }));
