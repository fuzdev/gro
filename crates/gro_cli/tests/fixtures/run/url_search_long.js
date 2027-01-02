// a query of more parameters than a call can take as arguments, set on a URL
// whose `searchParams` was read, which keeps the one object
const count = 200_000;
const url = new URL('https://a.test/?first=1');
const params = url.searchParams;
const print = () => {
	const names = [...params.keys()];
	console.log(params === url.searchParams, names.length, names[0], names.at(-1));
};
url.search = '?' + Array.from({ length: count }, (_, i) => `s${i}`).join('&');
print();
url.href = 'https://b.test/?' + Array.from({ length: count }, (_, i) => `h${i}`).join('&');
print();
url.search = '?x=1&y=2';
print();
// a callback's change is seen by the walk it's made in
params.forEach((_, name) => {
	if (name === 'x') url.search = '?a&b&c';
	console.log(name);
});
url.search = '';
console.log(params.size);
