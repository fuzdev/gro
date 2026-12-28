// The lazily loaded globals' descriptors before a use, after a get, and after a set: each group's
// globals accessors until one is used, then every one of them the web's data property, and a
// global or a static the program deleted or redefined first left as it left it. Prints one JSON
// object.

/**
 * The descriptor of `owner`'s own `name`, its functions named by their type, or `null`.
 * @param {any} owner
 * @param {string} name
 */
const shape = (owner, name) => {
	const descriptor = Object.getOwnPropertyDescriptor(owner, name);
	if (descriptor === undefined) return null;
	return Object.fromEntries(
		Object.entries(descriptor).map(([key, value]) => [
			key,
			typeof value === 'function' ? 'function' : value
		])
	);
};

const GROUPS = {
	url_pattern: ['URLPattern'],
	streams: [
		'ReadableStream',
		'ReadableStreamDefaultReader',
		'ReadableStreamBYOBReader',
		'ReadableStreamBYOBRequest',
		'ReadableByteStreamController',
		'ReadableStreamDefaultController',
		'TransformStream',
		'TransformStreamDefaultController',
		'WritableStream',
		'WritableStreamDefaultWriter',
		'WritableStreamDefaultController',
		'ByteLengthQueuingStrategy',
		'CountQueuingStrategy'
	],
	file: ['Blob', 'File'],
	compression: ['CompressionStream', 'DecompressionStream'],
	fetch_classes: ['Headers', 'Request', 'Response'],
	form_data: ['FormData']
};
const STATICS = ['createObjectURL', 'revokeObjectURL'];

/**
 * Each distinct shape of `group`'s globals, so a group whose globals agree shows one.
 * @param {keyof typeof GROUPS} group
 */
const shapes = (group) => [
	...new Set(GROUPS[group].map((name) => JSON.stringify(shape(globalThis, name))))
];
const statics = () => [...new Set(STATICS.map((name) => JSON.stringify(shape(URL, name))))];

/** @type {Record<string, unknown>} */
const out = {};
out.before = {
	url_pattern: shapes('url_pattern'),
	streams: shapes('streams'),
	file: shapes('file'),
	compression: shapes('compression'),
	fetch_classes: shapes('fetch_classes'),
	form_data: shapes('form_data'),
	statics: statics()
};

// a get settles its group alone
const Readable = ReadableStream;
out.after_get = {
	value: typeof Readable,
	streams: shapes('streams'),
	same: Readable === globalThis.ReadableStream,
	others: [
		shapes('url_pattern'),
		shapes('file'),
		shapes('compression'),
		shapes('fetch_classes'),
		shapes('form_data'),
		statics()
	]
};

// the encoder and decoder streams make a `TransformStream` from the global
const encoder = new TextEncoderStream();
const decoder = new TextDecoderStream();
const writer = encoder.writable.getWriter();
void writer.write('gro');
void writer.close();
const decoded = [];
for await (const chunk of encoder.readable.pipeThrough(decoder)) decoded.push(chunk);
out.text_streams = decoded.join('');

// a set settles its group and holds the value set; the statics follow their script
globalThis.File = 7;
out.after_set = {
	file: [shape(globalThis, 'Blob'), shape(globalThis, 'File')],
	file_value: globalThis.File,
	statics: statics(),
	url: URL.createObjectURL(new Blob(['x'])).startsWith('blob:')
};

// a sibling the program deleted, and one it redefined, before its group loads
delete globalThis.DecompressionStream;
Object.defineProperty(globalThis, 'URLPattern', { value: 'mine', configurable: true });
const compression = new CompressionStream('gzip');
out.left_alone = {
	compression: [shape(globalThis, 'CompressionStream'), shape(globalThis, 'DecompressionStream')],
	readable: compression.readable instanceof ReadableStream,
	url_pattern: shape(globalThis, 'URLPattern')
};

// a response read from a string is the group's own script's, and a read of a blob's bytes loads
// the blobs' through its group, as a use of `Blob` does
out.fetch_classes = {
	text: await new Response('gro').text(),
	shapes: shapes('fetch_classes'),
	// a response loads none of a form's script, and a form's loads the fetch classes'
	form_data: shapes('form_data')
};
out.form_data = { made: typeof new FormData(), shapes: shapes('form_data') };

console.log(JSON.stringify(out));
