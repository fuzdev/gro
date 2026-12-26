// The copy of a `Uint8Array` on a buffer longer than a C `int` holds, by `structuredClone` and by a
// `Response`'s `clone()`: the view it is, and the bytes at the buffer's ends and around 1 GiB.
const length = 2 ** 31 + 77;
const places = [0, 2 ** 30 - 1, 2 ** 30, 2 ** 31, length - 1];
const bytes = new Uint8Array(length);
for (const [index, place] of places.entries()) bytes[place] = index + 1;
const marks = (/** @type {Uint8Array} */ view) => {
	const copied = new Uint8Array(view.buffer);
	return `${copied.length} ${places.map((place) => copied[place]).join(' ')}`;
};
{
	const clone = structuredClone(new Uint8Array(bytes.buffer, 5, 9));
	console.log(`${clone.byteOffset} ${clone.length} ${marks(clone)}`);
}
const body = new ReadableStream({
	start(controller) {
		controller.enqueue(new Uint8Array(bytes.buffer, 0, 16));
		controller.close();
	}
});
const reader = new Response(body).clone().body?.getReader();
const chunk = (await reader?.read())?.value;
if (chunk !== undefined && chunk.buffer !== bytes.buffer)
	console.log(`body ${chunk.length} ${marks(chunk)}`);
