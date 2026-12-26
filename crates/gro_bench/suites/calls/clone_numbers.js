// `structuredClone` of an array of a thousand numbers.
const value = Array.from({ length: 1000 }, (_, i) => i);
let sum = 0;
for (let i = 0; i < 10_000; i++) sum += structuredClone(value)[1];
console.log(sum);
