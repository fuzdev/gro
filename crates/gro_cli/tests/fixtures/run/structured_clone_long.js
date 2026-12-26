// `structuredClone` of a short view on a buffer longer than V8's serialization format holds, which
// needs the address space and touches none of it. It prints the refusal.
const buffer = new ArrayBuffer(2 ** 32 + 8);
try {
	console.log(structuredClone(new Uint8Array(buffer, 0, 16)).length);
} catch (error) {
	console.log(`${error}`);
}
