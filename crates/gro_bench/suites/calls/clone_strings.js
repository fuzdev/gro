// `structuredClone` of an array of a hundred strings, some with characters past Latin-1.
const value = Array.from(
	{ length: 100 },
	(_, i) => `${i % 4 === 0 ? '\u4e2d' : 'a'} string of ${i}`
);
let sum = 0;
for (let i = 0; i < 10_000; i++) sum += structuredClone(value)[1].length;
console.log(sum);
