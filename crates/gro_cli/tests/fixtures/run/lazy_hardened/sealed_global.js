// A sealed global object before any lazily loaded global's use: each works, stays the accessor, and
// holds a value assigned to it, as a sealed global's writable property does. Prints one JSON object.
import { kind } from './shape.js';

Object.seal(globalThis);
const first = typeof CompressionStream;
// @ts-expect-error an assignment to a global
CompressionStream = 5;
console.log(
	JSON.stringify({
		first,
		assigned: CompressionStream,
		sibling: typeof DecompressionStream,
		shape: kind(globalThis, 'CompressionStream')
	})
);
