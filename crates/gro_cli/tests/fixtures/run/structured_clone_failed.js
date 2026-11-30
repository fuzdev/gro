// Clones that fail after their buffers joined the transfer, each buffer then dropped: 6 GiB of
// them, which a run under a 1 GiB data cap survives only if a failed clone keeps none.
const size = 32 << 20;
let failed = 0;
/** Counts `f`'s throw. */
const fails = (/** @type {() => unknown} */ f) => {
	try {
		f();
	} catch {
		failed++;
	}
};
for (let i = 0; i < 64; i++) {
	const buffer = new ArrayBuffer(size);
	fails(() => structuredClone({ buffer, f() {} }, { transfer: [buffer] }));
	const shared = new SharedArrayBuffer(size);
	fails(() => structuredClone({ shared, f() {} }));
	const listed = new SharedArrayBuffer(size);
	fails(() => structuredClone({ listed, f() {} }, { transfer: [new ArrayBuffer(1)] }));
}
console.log(failed);
