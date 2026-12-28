// A form of the most entries one is read with, and one of one more, each way it's encoded.
const MOST = 1_000_000;
const part = '--B\r\nContent-Disposition: form-data; name=""\r\n\r\n\r\n';
/** @type {Record<string, [string, (count: number) => string]>} */
const ways = {
	multipart: ['multipart/form-data; boundary=B', (count) => `${part.repeat(count)}--B--`],
	urlencoded: ['application/x-www-form-urlencoded', (count) => 'a&'.repeat(count)]
};
for (const [name, [type, body]] of Object.entries(ways)) {
	const read = (/** @type {number} */ count) =>
		new Response(body(count), { headers: { 'content-type': type } }).formData();
	let count = 0;
	for (const _ of (await read(MOST)).keys()) count++;
	console.log(name, count, String(await read(MOST + 1).catch((error) => error)));
}
