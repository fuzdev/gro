// a little work that ends, but takes longer than a timeout of a millisecond
let sum = 0;
for (let i = 0; i < 2e6; i++) sum += i % 7;
export default sum;
