// One `Headers` of 64 names in no order, iterated after an `append` each time, so sorted again.
const headers = new Headers();
for (let i = 0; i < 64; i++) headers.append(`x-h${String((i * 37) % 64).padStart(2, '0')}`, 'v');
let sum = 0;
for (let i = 0; i < 20_000; i++) {
	headers.delete('x-last');
	headers.append('x-last', 'v');
	for (const [name] of headers) sum += name.length;
}
console.log(sum);
