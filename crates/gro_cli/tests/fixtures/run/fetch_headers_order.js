// `Headers` through random changes, each read held to a plain sort of what they hold: a whole
// iteration, `forEach`, and iterators left part way, which read the headers as they are at each
// step. The lists are of each size around those the script orders otherwise, begun in order, in
// reverse, or in none. Prints whether it compared enough reads, and the first that differ. It
// passes on Node too.
let seed = 1;
/** A whole number below `limit`, the same ones each run. */
const random = (/** @type {number} */ limit) => {
	seed = (seed * 48271) % 2147483647;
	return seed % limit;
};
/** @typedef {[name: string, value: string]} Pair */
/**
 * What iterating `entries`, in the order they were given, gives.
 * @param {Array<Pair>} entries
 */
const sorted = (entries) => {
	/** @type {Array<Pair>} */
	const pairs = [];
	for (const [name, value] of entries.toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) {
		const last = pairs.at(-1);
		if (last?.[0] === name && name !== 'set-cookie') last[1] += `, ${value}`;
		else pairs.push([name, value]);
	}
	return pairs;
};
let reads = 0;
/** @type {Array<string>} */
const wrong = [];
const compare = (
	/** @type {string} */ what,
	/** @type {unknown} */ read,
	/** @type {unknown} */ expected
) => {
	reads++;
	if (JSON.stringify(read) !== JSON.stringify(expected) && wrong.length < 5) {
		wrong.push(`${what}: ${JSON.stringify(read)}, not ${JSON.stringify(expected)}`);
	}
};
const name_of = (/** @type {number} */ i) =>
	i === 5 ? 'set-cookie' : `${'smx'[i % 3]}-${String(i).padStart(3, '0')}`;
const STARTS = ['rising', 'falling', 'falling_then_more', 'shuffled', 'repeated'];
for (const size of [0, 1, 2, 3, 7, 8, 9, 10, 32, 127, 128, 129, 130, 199, 300]) {
	for (const start of STARTS) {
		for (let round = 0; round < (size > 32 ? 2 : 12); round++) {
			const from = start === 'repeated' ? 1 + (size >> 1) : size;
			let names = Array.from({ length: size }, (_, i) => name_of(i % from));
			if (start === 'rising' || start.startsWith('falling')) names.sort();
			else
				names = names
					.map((name) => ({ name, at: random(1e6) }))
					.sort((a, b) => a.at - b.at)
					.map(({ name }) => name);
			if (start.startsWith('falling')) names.reverse();
			if (start === 'falling_then_more') names.push(...names.slice(0, 1 + random(3)), 'n', 'a');
			/** @type {Array<Pair>} */
			let entries = names.map((name, i) => [name, `v${i}`]);
			const headers = new Headers(entries);
			/** @type {Array<{iterator: Iterator<Pair>, index: number}>} */
			const open = [];
			const check = (/** @type {string} */ after) => {
				const what = `${size} ${start} after ${after}`;
				const expected = sorted(entries);
				if (random(4) === 0) {
					/** @type {Array<Pair>} */
					const each = [];
					headers.forEach((value, name) => each.push([name, value]));
					compare(`${what} forEach`, each, expected);
				} else compare(what, [...headers], expected);
			};
			if (random(2) === 0) check('nothing');
			for (let step = 0; step < 24; step++) {
				const name = random(8) === 0 ? 'set-cookie' : name_of(random(size + 4));
				const value = `w${step}`;
				const change = ['append', 'set', 'set', 'delete'][random(4)];
				if (change === 'append') {
					headers.append(name.toUpperCase(), value);
					entries.push([name, value]);
				} else if (change === 'set') {
					headers.set(name, value);
					const at = entries.findIndex(([own]) => own === name);
					if (at === -1) entries.push([name, value]);
					else
						entries = entries
							.filter(([own], i) => own !== name || i === at)
							.with(at, [name, value]);
				} else {
					headers.delete(name);
					entries = entries.filter(([own]) => own !== name);
				}
				if (random(3) === 0) open.push({ iterator: headers.entries(), index: 0 });
				for (const iterating of open) {
					if (random(2) === 0) continue;
					const { value: read } = iterating.iterator.next();
					compare(
						`${size} ${start} part way after ${change}`,
						read,
						sorted(entries)[iterating.index]
					);
					if (read !== undefined) iterating.index++;
				}
				// several changes can come before the next read
				if (random(3) !== 0) check(change);
			}
			check('all');
		}
	}
}
console.log(`${reads > 10_000} ${JSON.stringify(wrong)}`);
