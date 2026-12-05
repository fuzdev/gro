// The accessors' names, as a web accessor's are, and a set through one with another receiver, which
// lands on the receiver as an assignment to the data property would, the global left the script's.
// Prints one JSON object.
const global = Object.getOwnPropertyDescriptor(globalThis, 'ReadableStream');
const url_static = Object.getOwnPropertyDescriptor(URL, 'createObjectURL');
const names = [global?.get?.name, global?.set?.name, url_static?.get?.name, url_static?.set?.name];

const other = {};
Reflect.set(globalThis, 'URLPattern', 1, other);
class Sub extends URL {}
// @ts-expect-error a static set on a subclass
Sub.createObjectURL = 2;
console.log(
	JSON.stringify({
		names,
		global: [Object.hasOwn(other, 'URLPattern') && other.URLPattern, typeof URLPattern],
		static: [
			Object.hasOwn(Sub, 'createObjectURL') && Sub.createObjectURL,
			typeof URL.createObjectURL
		]
	})
);
