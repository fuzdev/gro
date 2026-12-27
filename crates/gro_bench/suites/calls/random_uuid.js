// `crypto.randomUUID`.
let sum = 0;
for (let i = 0; i < 100_000; i++) sum += crypto.randomUUID().length;
console.log(sum);
