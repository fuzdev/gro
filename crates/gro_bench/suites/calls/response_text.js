// A `Response` made from a string and its `text()`.
let sum = 0;
for (let i = 0; i < 500_000; i++) sum += (await new Response('hello world').text()).length;
console.log(sum);
