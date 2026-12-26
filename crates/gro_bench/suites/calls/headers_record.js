// `Headers` made from a record of three.
const init = { 'content-type': 'text/html', etag: '"a"', vary: 'accept' };
let sum = 0;
for (let i = 0; i < 100_000; i++) sum += new Headers(init).has('etag') ? 1 : 0;
console.log(sum);
