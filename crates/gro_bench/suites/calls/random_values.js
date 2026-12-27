// `crypto.getRandomValues` into an array of 4 KiB, the same one each time.
const bytes = new Uint8Array(4096);
let sum = 0;
for (let i = 0; i < 20_000; i++) sum += crypto.getRandomValues(bytes).length;
console.log(sum);
