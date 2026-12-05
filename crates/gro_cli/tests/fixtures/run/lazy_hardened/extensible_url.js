// A non-extensible `URL` before `Blob`'s first use: `Blob`, `File`, and a blob's stream work, and the
// statics become the data properties the script's assignment makes, in their place among `URL`'s
// keys. Prints one JSON object.
import { kind, url_keys } from './shape.js';

URL.mine = 1;
Object.preventExtensions(URL);
const blob = new Blob(['x']);
console.log(
	JSON.stringify({
		sizes: [blob.size, new File(['yz'], 'f').size],
		stream: typeof blob.stream().getReader,
		statics: [kind(URL, 'createObjectURL'), kind(URL, 'revokeObjectURL')],
		keys: url_keys()
	})
);
