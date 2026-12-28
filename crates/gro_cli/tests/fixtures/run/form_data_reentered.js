// A program's array iterator, which making a file of a form that was read calls, using the form
// meanwhile: asking for the same file, throwing, or taking entries out. Prints a line for each.
const part = (/** @type {string} */ name) =>
	`--B\r\nContent-Disposition: form-data; name="${name}"; filename="${name}"\r\n\r\n${name}1\r\n`;
const read = () =>
	new Response(`${part('a')}${part('b')}--B--`, {
		headers: { 'content-type': 'multipart/form-data; boundary=B' }
	}).formData();
const values = Array.prototype[Symbol.iterator];
/** What `f` returns, `during` called once, at the first array iterated in it. */
const reentered = (/** @type {() => void} */ during, /** @type {() => any} */ f) => {
	Array.prototype[Symbol.iterator] = function () {
		Array.prototype[Symbol.iterator] = values;
		during();
		return values.call(this);
	};
	try {
		return f();
	} finally {
		Array.prototype[Symbol.iterator] = values;
	}
};
{
	const form = await read();
	/** @type {unknown} */
	let inner;
	const outer = reentered(
		() => (inner = form.get('a')),
		() => form.get('a')
	);
	console.log('same', outer === inner, outer === form.get('a'), await outer.text());
}
{
	const form = await read();
	let thrown = '';
	try {
		reentered(
			() => {
				throw new Error('own');
			},
			() => form.get('a')
		);
	} catch (error) {
		thrown = /** @type {Error} */ (error).message;
	}
	const file = /** @type {File} */ (form.get('a'));
	console.log('thrown', thrown, await file.text());
}
{
	const form = await read();
	/** @type {Array<unknown>} */
	const seen = [];
	reentered(
		() => form.delete('a'),
		() => form.forEach((value, name) => seen.push(name, value instanceof File && value.name))
	);
	console.log('deleted', seen.join(' '));
}
