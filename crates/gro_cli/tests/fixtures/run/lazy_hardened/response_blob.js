// A frozen `URL` before a response is first read as a blob, which loads `Blob`'s script: the blob
// and `Blob` work, and the statics stay accessors, as when a use of `Blob` loads it. Prints one JSON
// object.
import { kind } from './shape.js';

Object.freeze(URL);
const blob = await new Response('abc').blob();
console.log(
	JSON.stringify({
		text: await blob.text(),
		same: blob instanceof Blob,
		statics: [kind(URL, 'createObjectURL'), kind(URL, 'revokeObjectURL')]
	})
);
