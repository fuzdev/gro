// A frozen `URL` before `Blob`'s first use: `Blob` and `File` work, the statics stay accessors that
// get what the script assigned, in their place among `URL`'s keys, and an assignment to one, on
// `URL` or through a subclass, throws as one to a frozen property does. Prints one JSON object.
import { kind, url_keys } from './shape.js';

URL.mine = 1;
Object.freeze(URL);
const blob = new Blob(['x']);
console.log(
	JSON.stringify({
		sizes: [blob.size, new File(['yz'], 'f').size],
		url: URL.createObjectURL(blob).startsWith('blob:'),
		statics: [kind(URL, 'createObjectURL'), kind(URL, 'revokeObjectURL')],
		types: [typeof URL.createObjectURL, typeof URL.revokeObjectURL],
		keys: url_keys(),
		assign: (() => {
			try {
				URL.revokeObjectURL = () => {};
				return 'assigned';
			} catch (error) {
				return error.constructor.name;
			}
		})(),
		subclass: (() => {
			class Sub extends URL {}
			try {
				// @ts-expect-error a static set on a subclass
				Sub.createObjectURL = 1;
				return Object.hasOwn(Sub, 'createObjectURL') ? 'defined' : 'ignored';
			} catch (error) {
				return `${error.constructor.name}: ${error.message}`;
			}
		})(),
		frozen: Object.isFrozen(URL)
	})
);
