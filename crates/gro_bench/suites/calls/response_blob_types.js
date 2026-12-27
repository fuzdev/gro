// The same with two types by turns, so a runtime that keeps the last one it parsed parses each.
const inits = [
	{ headers: { 'content-type': 'application/json' } },
	{ headers: { 'content-type': 'text/html; charset=utf-8' } }
];
let sum = 0;
for (let i = 0; i < 50_000; i++) sum += (await new Response('{"a":1}', inits[i % 2]).blob()).size;
console.log(sum);
