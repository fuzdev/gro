// Setters a program puts on `Array.prototype` and `Object.prototype` under names the lazily loaded
// scripts assign on webidl's converters and the internals as they load: none is called. Prints the
// names of those that were.
/** @type {Array<string>} */
const called = [];
const array_names = ['URLPatternInit', 'Blob', 'BlobPart', 'CompressionFormat'];
const object_names = ['resourceForReadableStream', 'readableStreamForRid', 'writableStreamForRid'];
for (const [prototype, names] of /** @type {const} */ ([
	[Array.prototype, array_names],
	[Object.prototype, object_names]
])) {
	for (const name of names) {
		Object.defineProperty(prototype, name, {
			configurable: true,
			set() {
				called.push(name);
			}
		});
	}
}
void URLPattern;
void Blob;
void CompressionStream;
void Response;
for (const name of array_names) delete (/** @type {any} */ (Array.prototype)[name]);
for (const name of object_names) delete (/** @type {any} */ (Object.prototype)[name]);
console.log(JSON.stringify(called));
