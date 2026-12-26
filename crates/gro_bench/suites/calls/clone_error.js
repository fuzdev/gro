// `structuredClone` of an `Error`.
const value = new TypeError('no');
let sum = 0;
for (let i = 0; i < 25_000; i++) sum += structuredClone(value).message.length;
console.log(sum);
