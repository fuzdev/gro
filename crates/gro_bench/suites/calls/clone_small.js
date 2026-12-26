// `structuredClone` of a small flat object.
const value = { a: 1, b: 'two' };
let sum = 0;
for (let i = 0; i < 100_000; i++) sum += structuredClone(value).a;
console.log(sum);
