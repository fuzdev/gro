// `crypto.subtle.digest` of a few bytes.
const bytes = new Uint8Array(64).fill(7);
let sum = 0;
for (let i = 0; i < 50_000; i++) sum += (await crypto.subtle.digest('SHA-256', bytes)).byteLength;
console.log(sum);
