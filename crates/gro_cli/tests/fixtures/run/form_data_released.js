// Forms kept after they were read from a big body with two small files in it, once each file is
// made, or gone, each way in turn. The bodies add up to more than the test lets the process have.
const SIZE = 16 << 20;
const encoder = new TextEncoder();
const parts = encoder.encode(
	[
		'\r\n--B\r\nContent-Disposition: form-data; name="a"; filename="f"\r\n\r\nabc\r\n',
		'--B\r\nContent-Disposition: form-data; name="b"; filename="g"\r\n\r\ndef\r\n--B--\r\n'
	].join('')
);
// what comes before the first boundary is no part's
const body = new Uint8Array(SIZE + parts.length);
body.set(parts, SIZE);
/** @type {Record<string, (form: FormData) => unknown>} */
const ways = {
	made: (form) => [form.get('a'), form.get('b')],
	deleted: (form) => (form.get('a'), form.delete('b')),
	replaced: (form) => (form.get('a'), form.set('b', 'none'))
};
/** @type {Array<FormData>} */
const kept = [];
for (const [name, way] of Object.entries(ways)) {
	for (let i = 0; i < 96; i++) {
		const form = await new Response(body, {
			headers: { 'content-type': 'multipart/form-data; boundary=B' }
		}).formData();
		way(form);
		kept.push(form);
	}
	let whole = 0;
	for (const form of kept) {
		const file = form.get('a');
		if (file instanceof File && (await file.text()) === 'abc') whole++;
	}
	console.log(name, whole);
	kept.length = 0;
}
