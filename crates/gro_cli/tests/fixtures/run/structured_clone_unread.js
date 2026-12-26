// A clone that's written and can't be read back for want of memory, run under a 1 GiB data cap: the
// buffer in the value, its bytes in the clone's, and no room for its copy. The buffer it lists is
// left attached.
const listed = new ArrayBuffer(8);
new Uint8Array(listed)[7] = 7;
const large = new ArrayBuffer(170 << 20);
try {
	structuredClone({ large, listed }, { transfer: [listed] });
	console.log('cloned');
} catch (error) {
	console.log(`${error} | ${listed.detached} ${new Uint8Array(listed)[7]}`);
}
// and with the memory there again, it moves
console.log(structuredClone({ listed }, { transfer: [listed] }).listed.byteLength, listed.detached);
