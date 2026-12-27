// A `Response` with the same `Content-Type` each time and its `blob()`, whose type comes from it.
const init = { headers: { 'content-type': 'application/json' } };
let sum = 0;
for (let i = 0; i < 50_000; i++) sum += (await new Response('{"a":1}', init).blob()).size;
console.log(sum);
