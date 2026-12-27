// `crypto.subtle.digest` of a buffer of 1 MiB, handed over as the buffer and as a view of it.
const bytes = new Uint8Array(1024 * 1024).fill(7);
let sum = 0;
for (let i = 0; i < 50; i++) {
	sum += (await crypto.subtle.digest('SHA-1', bytes)).byteLength;
	sum += (await crypto.subtle.digest('SHA-1', bytes.buffer)).byteLength;
}
console.log(sum);
