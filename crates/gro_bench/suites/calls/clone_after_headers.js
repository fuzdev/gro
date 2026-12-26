// `structuredClone` of an array of small objects in a run that has made a `Headers`, as a server's
// has, so each object is asked whether it's one.
const headers = new Headers({ a: 'b' });
const value = Array.from({ length: 200 }, (_, id) => ({ id, name: 'item' }));
let sum = 0;
for (let i = 0; i < 1000; i++) sum += structuredClone(value).length;
console.log(sum, headers.get('a'));
