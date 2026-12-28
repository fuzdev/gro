// What each way to give `URL` a text that isn't one throws or returns, a line per case: an error's
// class, own properties, and message, and whether the text is in its stack. It runs under Node too, and
// `url_invalid.txt` is what Node 26 prints for it (`node url_invalid.js > url_invalid.txt`), which
// gro's tests hold `gro run` to but for the lines they name.
const BAD = 'https://user:LEAKED@x.test:bad/?token=LEAKED#LEAKED';
const BASE = 'https://user:LEAKED@y.test/';
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {() => unknown} */ f) => {
	let printed;
	try {
		printed = `returned ${f()}`;
	} catch (error) {
		const { constructor, message, stack } = /** @type {any} */ (error);
		const keys = JSON.stringify(Object.getOwnPropertyNames(error).sort());
		printed = `${constructor.name} ${keys} ${message}`;
		if (stack.includes('LEAKED')) printed += ', in its stack';
	}
	lines.push(`${name}=${printed}`);
};
check('new', () => new URL(BAD));
check('new_relative', () => new URL('/LEAKED'));
check('new_with_base', () => new URL(BAD, BASE));
check('new_with_bad_base', () => new URL('/LEAKED', BAD));
check('set_href', () => {
	new URL(BASE).href = BAD;
});
check('parse', () => URL.parse(BAD));
check('parse_with_bad_base', () => URL.parse('/LEAKED', BAD));
check('can_parse', () => URL.canParse(BAD, BASE));
check('set_host', () => {
	const url = new URL('https://x.test/');
	url.host = 'LEAKED y';
	return url.href;
});
console.log(lines.join('\n'));
