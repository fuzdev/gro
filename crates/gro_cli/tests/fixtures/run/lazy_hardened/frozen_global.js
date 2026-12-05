// A frozen global object before any lazily loaded global's use: each works at every use, stays the
// accessor, and an assignment to one throws as one to a frozen property does, V8's message and all,
// whatever the receiver. Prints one JSON object.
import { kind } from './shape.js';

Object.freeze(globalThis);
console.log(
	JSON.stringify({
		streams: [typeof ReadableStream, new ReadableStream() instanceof ReadableStream],
		same: ReadableStream === ReadableStream,
		blob: new Blob(['ab']).size,
		pattern: new URLPattern({ pathname: '/a' }).test('https://x/a'),
		compression: typeof new CompressionStream('gzip').readable,
		shape: [kind(globalThis, 'ReadableStream'), kind(globalThis, 'Blob')],
		assign: (() => {
			try {
				// @ts-expect-error an assignment to a global
				ReadableStream = 1;
				return 'assigned';
			} catch (error) {
				return `${error.constructor.name}: ${error.message}`;
			}
		})(),
		receiver: (() => {
			const other = {};
			try {
				Reflect.set(globalThis, 'Blob', 1, other);
				return Object.hasOwn(other, 'Blob') ? 'defined' : 'ignored';
			} catch (error) {
				return `${error.constructor.name}: ${Object.hasOwn(other, 'Blob')}`;
			}
		})()
	})
);
