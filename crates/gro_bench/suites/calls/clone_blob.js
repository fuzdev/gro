// `structuredClone` of a `Blob`, an object of the platform's and not the language's.
const value = new Blob(['hello']);
let sum = 0;
for (let i = 0; i < 25_000; i++) sum += structuredClone(value).size;
console.log(sum);
