// An assignment to a static of a frozen `URL` through a function receiver names the function by
// its own `name` when that's a string data property, and by `''` otherwise, never running the
// program's code to read it: a `name` getter, a proxy's trap, a getter on `Object.prototype` a
// descriptor without a `value` would inherit, a name that isn't a string. Prints one JSON object.
let ran = 0;
function Plain() {}
class Getter {
	static get name() {
		ran++;
		return 'from the getter';
	}
}
class NotString {
	static name = 5;
}
const proxy = new Proxy(function Target() {}, {
	get(target, key) {
		ran++;
		return Reflect.get(target, key);
	},
	getOwnPropertyDescriptor(target, key) {
		ran++;
		return Reflect.getOwnPropertyDescriptor(target, key);
	}
});
Object.freeze(URL);
// the statics' script loaded first, so the getter below sees only the assignments
void Blob;
Object.defineProperty(Object.prototype, 'value', {
	configurable: true,
	get() {
		ran++;
		return 'from Object.prototype';
	}
});
/** @param {Function} receiver */
const assign = (receiver) => {
	try {
		return Reflect.set(URL, 'revokeObjectURL', 1, receiver) ? 'assigned' : 'refused';
	} catch (error) {
		return `${/** @type {Error} */ (error).constructor.name}: ${/** @type {Error} */ (error).message}`;
	}
};
const messages = [assign(Plain), assign(Getter), assign(NotString), assign(proxy)];
delete (/** @type {any} */ (Object.prototype).value);
console.log(JSON.stringify({ messages, ran }));
