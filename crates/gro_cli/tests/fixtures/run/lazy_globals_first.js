// A run's first loads of the lazily loaded globals' scripts reached otherwise than by a global:
// a transfer through `structuredClone`, which loads the streams' script and leaves their globals
// accessors; a `TransformStream` the program put in place, which the encoder stream then makes; a
// deleted one, which it can't; and statics on `URL` the program redefined or deleted before
// `Blob`'s script loads, which stay as it left them. Prints one JSON object.

/** @param {any} owner @param {string} name */
const kind = (owner, name) => {
	const descriptor = Object.getOwnPropertyDescriptor(owner, name);
	if (descriptor === undefined) return 'absent';
	return 'get' in descriptor
		? 'accessor'
		: `data ${String(descriptor.value)} ${descriptor.writable}`;
};

/** @type {Record<string, unknown>} */
const out = {};
const buffer = new ArrayBuffer(8);
const moved = structuredClone(buffer, { transfer: [buffer] });
out.transfer = [moved.byteLength, buffer.byteLength, kind(globalThis, 'ReadableStream')];

let made = 0;
globalThis.TransformStream = class {
	constructor() {
		made++;
		return new ReadableStream().constructor === ReadableStream ? { readable: 1, writable: 2 } : {};
	}
};
const encoder = new TextEncoderStream();
out.replaced = [made, encoder.readable, encoder.writable];

delete globalThis.TransformStream;
try {
	new TextEncoderStream();
	out.deleted = 'made';
} catch (error) {
	out.deleted = error instanceof ReferenceError ? 'ReferenceError' : String(error);
}

Object.defineProperty(URL, 'createObjectURL', { value: 1, writable: false, configurable: true });
delete URL.revokeObjectURL;
out.statics = [typeof Blob, kind(URL, 'createObjectURL'), kind(URL, 'revokeObjectURL')];

console.log(JSON.stringify(out));
