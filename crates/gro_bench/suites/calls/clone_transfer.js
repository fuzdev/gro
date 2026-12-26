// `structuredClone` moving an `ArrayBuffer`, the same one back and forth.
let buffer = new ArrayBuffer(1024);
let sum = 0;
for (let i = 0; i < 50_000; i++) {
	buffer = structuredClone(buffer, { transfer: [buffer] });
	sum += buffer.byteLength;
}
console.log(sum);
