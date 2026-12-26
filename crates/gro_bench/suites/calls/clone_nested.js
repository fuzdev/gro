// `structuredClone` of objects, arrays, a `Map`, a `Set`, and a `Date` within one another.
const value = {
	id: 7,
	name: 'gro',
	tags: ['a', 'b', 'c'],
	at: new Date(0),
	children: [
		{ id: 1, name: 'one', options: { on: true, size: 1.5 } },
		{ id: 2, name: 'two', options: { on: false, size: null } }
	],
	by_name: new Map([['one', { id: 1 }]]),
	seen: new Set([1, 2, 3])
};
let sum = 0;
for (let i = 0; i < 25_000; i++) sum += structuredClone(value).children[1].id;
console.log(sum);
