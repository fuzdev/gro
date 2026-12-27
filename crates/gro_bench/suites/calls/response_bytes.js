// A `Response` made from a few bytes and its `bytes()`.
const body = new Uint8Array(64).fill(97);
let sum = 0;
for (let i = 0; i < 100_000; i++) sum += (await new Response(body).bytes()).length;
console.log(sum);
