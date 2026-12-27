// One `Headers` of 64 names, added in reverse, iterated after a `set` each time, so sorted again.
const headers = new Headers();
for (let i = 63; i >= 0; i--) headers.append(`x-h${String(i).padStart(2, '0')}`, 'v');
let sum = 0;
for (let i = 0; i < 10_000; i++) {
	headers.set('x-h00', i % 2 === 0 ? 'a' : 'b');
	for (const [name] of headers) sum += name.length;
}
console.log(sum);
