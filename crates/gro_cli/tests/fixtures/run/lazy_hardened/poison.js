// Setters a program puts on `Array.prototype` and `Object.prototype` under names the lazily loaded
// scripts assign on webidl's converters and the internals as they load: none is called. Nor is an
// array iterator it patched, for the lists that say what a group's script assigns and on what.
// Prints the names of those that were.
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
const { value: values } = /** @type {{value: () => ArrayIterator<any>}} */ (
	Object.getOwnPropertyDescriptor(Array.prototype, Symbol.iterator)
);
/** @this {Array<any>} */
Array.prototype[Symbol.iterator] = function () {
	const name = this.length === 2 ? this[1] : undefined;
	if (name === 'URL' || name === 'createObjectURL' || name === 'revokeObjectURL') called.push(name);
	return values.call(this);
};
void URLPattern;
void Blob;
void CompressionStream;
void Response;
Array.prototype[Symbol.iterator] = values;
for (const name of array_names) delete (/** @type {any} */ (Array.prototype)[name]);
for (const name of object_names) delete (/** @type {any} */ (Object.prototype)[name]);
console.log(JSON.stringify(called));
