// A stream's reader released, a line per case: what its `closed` gives when it's read before the
// release, after it, and never, on a stream that's open, closed, errored, or partway through
// closing, and what a pending read gives. An error no one handled ends the run, so a case that only
// releases is one too. It runs under Node too, and `stream_release.txt` is what Node 26 prints for
// it (`node stream_release.js > stream_release.txt`), which gro's tests hold `gro run` to but for
// the lines they name.
/** @typedef {ReadableStreamDefaultReader<any> | ReadableStreamBYOBReader} Reader */
/** @typedef {ReadableStreamDefaultController<any> | ReadableByteStreamController} Controller */
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	console.log(`${name}=${JSON.stringify(value)}`);

/** What `promise` settles to: a read's `done` and `value`, whose order in the object is each
 * runtime's own, or an error's name, since each words its own message. */
const settled = async (/** @type {Promise<any>} */ promise) => {
	try {
		const value = await promise;
		return ['resolved', value && 'done' in value ? [value.done, value.value] : value];
	} catch (error) {
		return ['rejected', error instanceof Error ? error.name : error];
	}
};
/** Whether no turn of the event loop settles `promise`. */
const is_pending = async (/** @type {Promise<unknown>} */ promise) => {
	const turn = new Promise((resolve) => setTimeout(resolve, 0, turn_ended));
	return (await Promise.race([settled(promise), turn])) === turn_ended;
};
const turn_ended = Symbol('turn ended');

for (const mode of /** @type {const} */ (['default', 'byob'])) {
	const open = () => {
		/** @type {any} */
		let controller;
		const stream = new ReadableStream(
			/** @type {any} */ ({
				type: mode === 'byob' ? 'bytes' : undefined,
				start: (/** @type {Controller} */ made) => {
					controller = made;
				}
			})
		);
		/** @type {() => Reader} */
		const get_reader = () =>
			mode === 'byob' ? stream.getReader({ mode: 'byob' }) : stream.getReader();
		return { stream, controller: /** @type {any} */ (controller), get_reader };
	};
	/** @type {(reader: any) => Promise<unknown>} */
	const read = (reader) => reader.read(...(mode === 'byob' ? [new Uint8Array(4)] : []));

	{
		const { stream, get_reader } = open();
		get_reader().releaseLock();
		check(`${mode}_never_read`, stream.locked);
		// a released reader leaves the next one alone
		check(`${mode}_next_reader_is_open`, await is_pending(get_reader().closed));
	}
	{
		const { get_reader } = open();
		const reader = get_reader();
		reader.releaseLock();
		reader.releaseLock();
		const { closed } = reader;
		check(`${mode}_read_after`, [await settled(closed), closed === reader.closed]);
	}
	{
		// read again after, and left with no handler, which reports nothing
		const reader = open().get_reader();
		reader.releaseLock();
		check(`${mode}_read_after_unhandled`, typeof reader.closed);
	}
	{
		const reader = open().get_reader();
		const { closed } = reader;
		reader.releaseLock();
		check(`${mode}_read_before`, [await settled(closed), closed === reader.closed]);
	}
	{
		const reader = open().get_reader();
		check(`${mode}_read_before_unhandled`, typeof reader.closed);
		reader.releaseLock();
	}
	{
		const { controller, get_reader } = open();
		const reader = get_reader();
		const reads = [read(reader), read(reader)];
		reader.releaseLock();
		check(`${mode}_pending_reads`, await Promise.all(reads.map(settled)));
		check(`${mode}_read_after_release`, await settled(read(reader)));
		// what the released reads would have taken goes to the next reader
		controller.enqueue(new Uint8Array([7]));
		/** @type {any} */
		const next = await read(get_reader());
		check(`${mode}_next_read`, [next.done, [...next.value]]);
	}
	for (const end of /** @type {const} */ (['close', 'error', 'cancel'])) {
		for (const read_first of [true, false]) {
			const { controller, get_reader } = open();
			const reader = get_reader();
			const before = read_first ? reader.closed : undefined;
			before?.catch(() => {});
			if (end === 'cancel') await reader.cancel();
			else if (end === 'close') controller.close();
			else controller.error(new RangeError('mine'));
			reader.releaseLock();
			check(`${mode}_${end}_then_release${read_first ? '_read_before' : ''}`, [
				before && (await settled(before)),
				await settled(reader.closed),
				before === reader.closed
			]);
		}
	}
}

for (const read_first of [true, false]) {
	// a program's code runs in the steps that end a pending read, by the `then` its result inherits,
	// so it can release the reader while the stream is closing
	/** @type {any} */
	let controller;
	const stream = new ReadableStream({
		start(made) {
			controller = made;
		}
	});
	const reader = stream.getReader();
	const before = read_first ? reader.closed : undefined;
	const pending = reader.read();
	let released = false;
	Object.defineProperty(Object.prototype, 'then', {
		configurable: true,
		get() {
			if (!released) {
				released = true;
				reader.releaseLock();
			}
			return undefined;
		}
	});
	try {
		controller.close();
	} finally {
		Reflect.deleteProperty(Object.prototype, 'then');
	}
	check(`release_while_closing${read_first ? '_read_before' : ''}`, [
		released,
		await settled(pending),
		before && (await settled(before)),
		await settled(reader.closed)
	]);
}

{
	// `closed` settles ahead of the read that was pending as the stream closed
	/** @type {any} */
	let controller;
	const reader = new ReadableStream({
		start(made) {
			controller = made;
		}
	}).getReader();
	/** @type {Array<string>} */
	const order = [];
	const read = reader.read().then(() => order.push('read'));
	const closed = reader.closed.then(() => order.push('closed'));
	controller.close();
	await Promise.all([read, closed]);
	check('close_order', order);
}

{
	// `for await` releases its reader in the steps that end its last read, and on a `break`
	const closing = (/** @type {Array<number>} */ ...chunks) =>
		new ReadableStream({
			start(controller) {
				for (const chunk of chunks) controller.enqueue(chunk);
				controller.close();
			}
		});
	/** @type {ReadableStreamDefaultController<number> | undefined} */
	let controller;
	const waiting = new ReadableStream({
		start(made) {
			controller = made;
		}
	});
	setTimeout(() => controller?.close(), 0);
	for (const [name, stream] of /** @type {const} */ ([
		['queued', closing(1, 2)],
		['waiting', waiting]
	])) {
		const chunks = [];
		for await (const chunk of stream) chunks.push(chunk);
		check(`for_await_${name}`, [chunks, stream.locked, await settled(stream.getReader().closed)]);
	}
	const broken = closing(1, 2);
	for await (const _ of broken) break;
	check('for_await_break', [broken.locked, await settled(broken.getReader().closed)]);
	const kept = closing(1, 2);
	for await (const _ of kept.values({ preventCancel: true })) break;
	check('for_await_break_kept', [kept.locked, await settled(kept.getReader().read())]);
}

{
	// a pipe and a tee wait on their reader's `closed`, and a pipe releases it
	const source = new ReadableStream({
		start(controller) {
			controller.enqueue('a');
			controller.close();
		}
	});
	const [left, right] = source.tee();
	/** @type {Array<unknown>} */
	const written = [];
	await left.pipeTo(new WritableStream({ write: (chunk) => void written.push(chunk) }));
	check('pipe', [written, left.locked, await settled(left.getReader().closed)]);
	check('tee', [source.locked, await settled(right.getReader().read())]);
}

{
	// which of a program's functions the error's stack names
	const names = async (/** @type {boolean} */ read_first) => {
		const reader = new ReadableStream().getReader();
		if (read_first) reader.closed.catch(() => {});
		(function releases() {
			reader.releaseLock();
		})();
		const closed = (function reads() {
			return reader.closed;
		})();
		const error = await closed.catch((error) => error);
		return ['releases', 'reads'].filter((name) => error.stack.includes(name));
	};
	check('stack', await names(false));
	check('stack_read_before', await names(true));
}
