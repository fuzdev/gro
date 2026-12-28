// Requests and responses kept after their bodies are done with, each way in turn, whose bodies add
// up to more than the test lets the process have.
const SIZE = 16 << 20;
/** An async iterable of one byte whose iterator holds a body's worth, until it's let go of. */
const iterable = () => {
	const held = new Uint8Array(SIZE).fill(1);
	return /** @type {any} */ ({
		[Symbol.asyncIterator]() {
			let done = true;
			return { next: () => ({ done: (done = !done), value: held.subarray(0, 1) }) };
		}
	});
};
/** @type {Record<string, (response: Response) => unknown>} */
const ways = {
	async read(response) {
		void response.body;
		await response.bytes();
	},
	cancelled: async (response) => response.body?.cancel(),
	async drained(response) {
		for await (const _ of /** @type {ReadableStream} */ (response.body));
	},
	// both hold the same bytes until each has given them
	async drained_with_a_clone(response) {
		const clone = response.clone();
		kept.push(clone);
		for (const each of [response, clone]) {
			for await (const _ of /** @type {ReadableStream} */ (each.body));
		}
	},
	read_by_another: (response) => new Response(response.body).bytes(),
	// each request keeps no body once the next has it, whether or not its stream was made
	taken_by_a_request(response) {
		response.body?.cancel();
		const request = new Request('https://x.test/', { method: 'POST', body: new Uint8Array(SIZE) });
		const next = new Request(request);
		void next.body;
		kept.push(request, next);
		return new Request(next).bytes();
	},
	async iterated(response) {
		await response.body?.cancel();
		const iterated = new Response(iterable());
		kept.push(iterated);
		await iterated.bytes();
	},
	async iterated_and_cancelled(response) {
		await response.body?.cancel();
		const iterated = new Response(iterable());
		kept.push(iterated);
		await iterated.body?.cancel();
	}
};
/** @type {Array<Request | Response>} */
const kept = [];
for (const [name, way] of Object.entries(ways)) {
	for (let i = 0; i < 96; i++) {
		const response = new Response(new Uint8Array(SIZE).fill(1));
		kept.push(response);
		await way(response);
	}
	console.log(name);
	kept.length = 0;
}
