// A reader's release and its `closed` short of stack: each is tried in every frame from the stack's
// limit up, over frames of several sizes, so some try is cut short inside each. What's cut short
// throws a `RangeError`, and the stream and `closed` still work after: `close()` and `error()` throw
// nothing, and `closed` settles. It prints how many tries were cut short, and what went wrong.
/** @typedef {{stream: ReadableStream, controller: any, reader: any}} Made */
/** @type {(mode: 'default' | 'byob') => Made} */
const make = (mode) => {
	/** @type {any} */
	let controller;
	const stream = new ReadableStream(
		/** @type {any} */ ({
			type: mode === 'byob' ? 'bytes' : undefined,
			start: (/** @type {any} */ made) => {
				controller = made;
			}
		})
	);
	const reader = mode === 'byob' ? stream.getReader({ mode }) : stream.getReader();
	return { stream, controller, reader };
};

/** Tries `use` on each of `made`, a frame apart up from the stack's limit, in frames that hold
 * `width` numbers. Returns how many tries threw.
 * @type {(made: Array<Made>, width: number, use: (one: Made) => void) => number} */
const sweep = (made, width, use) => {
	let next = 0;
	let threw = 0;
	const step = () => {
		if (next >= made.length) return;
		const one = /** @type {Made} */ (made[next++]);
		try {
			use(one);
		} catch {
			threw++;
		}
	};
	const names = Array.from({ length: width }, (_, i) => `n${i}`);
	const dive = new Function(
		'step',
		`(function dive() {
			${names.map((name) => `const ${name} = step.length;`).join(' ')}
			try { dive(); } catch {}
			step();
			return ${['0', ...names].join(' + ')};
		})();`
	);
	try {
		dive(step);
	} catch {
		// a try cut short before it began
	}
	return threw;
};

const TRIES = 60;
let cut_short = 0;
/** @type {Set<string>} */
const wrong = new Set();
/** @type {Array<{what: string, settled: boolean}>} */
const waiting = [];
/** @type {(what: string, closed: Promise<unknown>) => void} */
const wait = (what, closed) => {
	const entry = { what, settled: false };
	waiting.push(entry);
	const settle = () => {
		entry.settled = true;
	};
	closed.then(settle, settle);
};
const MODES = /** @type {const} */ (['default', 'byob']);
for (const mode of MODES) {
	for (let width = 0; width < 12; width++) {
		const released = Array.from({ length: TRIES }, () => make(mode));
		for (const { reader } of released) reader.releaseLock();
		/** @type {Array<Promise<unknown>>} */
		const read = [];
		cut_short += sweep(released, width, ({ reader }) => {
			read.push(reader.closed);
		});
		for (const closed of read) closed.catch(() => {});
		for (const { reader } of released) wait(`${mode} closed`, reader.closed);
	}
}
// compiled by now, a release takes few frames, so more of the tries are cut short late in it
for (const mode of MODES) {
	for (let i = 0; i < 1000; i++) make(mode).reader.releaseLock();
	for (let width = 0; width < 12; width++) {
		for (const end of /** @type {const} */ (['close', 'error'])) {
			for (let pass = 0; pass < 4; pass++) {
				const made = Array.from({ length: TRIES * 5 }, () => make(mode));
				cut_short += sweep(made, width, ({ reader }) => reader.releaseLock());
				for (const { controller, reader } of made) {
					try {
						controller[end]();
					} catch (error) {
						wrong.add(`${mode} ${end}: ${error}`);
					}
					wait(`${mode} ${end}`, reader.closed);
				}
			}
		}
	}
}
await new Promise((resolve) => setTimeout(resolve, 0));
for (const { what, settled } of waiting) if (!settled) wrong.add(`${what}: never settled`);
console.log(JSON.stringify({ cut_short: cut_short > 0, wrong: [...wrong] }));
