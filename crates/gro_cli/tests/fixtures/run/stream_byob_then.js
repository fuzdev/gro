// A byte stream whose pending `read(view)`s are settled while an `Object.prototype.then` a program
// put there runs its code in the first one's settle: a line per case, with what the call that
// settles them gives, what that code saw, and what each read gives, one still waiting ended by a
// release. It runs under Node too, and `stream_byob_then.txt` is what Node 26 prints for it
// (`node stream_byob_then.js > stream_byob_then.txt`), which gro's tests hold `gro run` to but for
// the lines they name.
/** What `promise` settles to: a read's `done` and bytes, or its error's name. */
const settled = async (/** @type {Promise<any>} */ promise) => {
	try {
		const { done, value } = await promise;
		return [done, value && [...value].map(String)];
	} catch (error) {
		return error instanceof Error ? error.name : error;
	}
};

/**
 * @param {string} name
 * @param {Array<ArrayBufferView>} views what's read into, in order
 * @param {(parts: {controller: any, reader: ReadableStreamBYOBReader}) => unknown} settle
 * @param {(parts: {controller: any, reader: ReadableStreamBYOBReader}) => unknown} inside
 * what runs in the first read's settle
 */
const show = async (name, views, settle, inside) => {
	/** @type {any} */
	let controller;
	const stream = new ReadableStream({
		type: 'bytes',
		start(made) {
			controller = made;
		}
	});
	const reader = stream.getReader({ mode: 'byob' });
	reader.closed.catch(() => {});
	const reads = views.map((view) => settled(reader.read(view)));
	const parts = { controller, reader, reads, stream };
	/** @type {unknown} */
	let saw = 'nothing ran';
	/** @type {unknown} */
	let gave = 'returned';
	Object.defineProperty(Object.prototype, 'then', {
		configurable: true,
		get() {
			delete (/** @type {any} */ (Object.prototype).then);
			try {
				saw = inside(parts) ?? null;
			} catch (error) {
				saw = `threw ${error}`;
			}
			return undefined;
		}
	});
	try {
		settle(parts);
	} catch (error) {
		gave = `threw ${/** @type {any} */ (error).name}`;
	} finally {
		delete (/** @type {any} */ (Object.prototype).then);
	}
	await new Promise((resolve) => setTimeout(resolve, 0));
	parts.reader.releaseLock();
	console.log(`${name}=${JSON.stringify([gave, saw, await Promise.all(reads)])}`);
};

const bytes = (/** @type {number} */ length) => new Uint8Array(length).fill(7);
/** What the stream still asks for: the length of the view it wants filled. */
const wanted = (/** @type {any} */ { controller }) =>
	controller.byobRequest?.view.byteLength ?? null;
const release = (/** @type {any} */ { reader }) => reader.releaseLock();
const enqueue =
	(/** @type {number} */ length) =>
	(/** @type {any} */ { controller }) =>
		controller.enqueue(bytes(length));
/** Closes the stream, then answers its request with nothing, which settles every read. */
const close = (/** @type {any} */ { controller }) => {
	controller.close();
	controller.byobRequest.respond(0);
};
/** Answers the stream's request with `length` bytes. */
const respond =
	(/** @type {number} */ length) =>
	(/** @type {any} */ { controller }) => {
		const { view } = controller.byobRequest;
		new Uint8Array(view.buffer, view.byteOffset, length).fill(8);
		controller.byobRequest.respond(length);
	};
const one = () => [new Uint8Array(1)];
const two = () => [new Uint8Array(1), new Uint8Array(1)];

await show('enqueue_fills_both', two(), enqueue(2), wanted);
await show('enqueue_fills_one_of_two', two(), enqueue(1), wanted);
await show('enqueue_fills_part_of_the_second', [bytes(1), new Uint16Array(1)], enqueue(2), wanted);
await show('enqueue_then_enqueue', [...two(), ...one()], enqueue(2), ({ controller }) =>
	controller.enqueue(new Uint8Array([9]))
);
await show('enqueue_of_two_then_error', two(), enqueue(2), ({ controller }) =>
	controller.error('stop')
);
await show('enqueue_of_two_then_close', two(), enqueue(2), ({ controller }) => controller.close());
await show('enqueue_of_two_then_cancel', two(), enqueue(2), ({ reader }) => {
	void reader.cancel();
});
await show('enqueue_then_close', one(), enqueue(1), ({ controller }) => controller.close());
await show('enqueue_then_release', one(), enqueue(1), release);
await show('respond_leaves_a_rest', [new Uint16Array(2), new Uint8Array(1)], respond(3), wanted);
await show('respond_then_release', one(), respond(1), release);
await show(
	'respond_for_a_released_read',
	[new Uint8Array(2)],
	(parts) => {
		parts.reader.releaseLock();
		parts.reader = parts.stream.getReader({ mode: 'byob' });
		parts.reader.closed.catch(() => {});
		for (const view of two()) parts.reads.push(settled(parts.reader.read(view)));
		respond(2)(parts);
	},
	wanted
);
// a program's own `set`, which fails the second copy if a fill calls it
const TypedArrayPrototype = Object.getPrototypeOf(Uint8Array.prototype);
const { set } = TypedArrayPrototype;
await show(
	'enqueue_with_a_set_that_throws',
	two(),
	(parts) => {
		let calls = 0;
		const chunk = bytes(2);
		TypedArrayPrototype.set = function (/** @type {any} */ from) {
			if (++calls === 2) throw new RangeError('no');
			return Reflect.apply(set, this, [from]);
		};
		try {
			parts.controller.enqueue(chunk);
		} finally {
			TypedArrayPrototype.set = set;
		}
	},
	wanted
);
await show('close_settles_both', two(), close, wanted);
await show('close_then_release', one(), close, release);
await show('close_then_a_read', one(), close, ({ reader }) => {
	void reader.read(new Uint8Array(1)).catch(() => {});
});
await show('enqueue_of_two_then_release', two(), enqueue(2), release);
await show('close_of_two_then_release', two(), close, release);
