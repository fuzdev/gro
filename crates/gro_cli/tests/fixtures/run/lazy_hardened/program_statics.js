// Statics the program redefined, non-configurable, or deleted from a `URL` it then made
// non-extensible, before `Blob`'s first use: `Blob` and `File` work, and each static stays as the
// program left it, in its place among `URL`'s keys, as had the script loaded first. Prints one JSON
// object.
import { kind, url_keys } from './shape.js';

Object.defineProperty(URL, 'createObjectURL', { value: 1, writable: false, configurable: false });
URL.mine = 1;
delete URL.revokeObjectURL;
Object.preventExtensions(URL);
console.log(
	JSON.stringify({
		sizes: [new Blob(['x']).size, new File([], 'f').size],
		statics: [kind(URL, 'createObjectURL'), kind(URL, 'revokeObjectURL')],
		keys: url_keys()
	})
);
