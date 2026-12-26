// `structuredClone` of a `Uint8Array` of 1 KiB.
const value = new Uint8Array(1024).fill(1);
let sum = 0;
for (let i = 0; i < 50_000; i++) sum += structuredClone(value)[1];
console.log(sum);
