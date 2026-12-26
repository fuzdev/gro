// `structuredClone` short of stack: each kind of value is cloned in every frame from the stack's
// limit up, over frames of several sizes, so some try is cut short inside each step of a clone. What
// is cut short throws, and leaves each buffer it would have moved attached and whole; what returns
// is the whole clone, each such buffer moved. It prints how many of each there were, and what went
// wrong.
/** @type {(depth: number) => object} */
const deep = (depth) => {
	/** @type {object} */
	let value = {};
	for (let i = 0; i < depth; i++) value = { value };
	return value;
};
/**
 * Each kind of value: how one is made, and whether a clone is whole.
 * @type {Record<string, {make: () => any, whole: (clone: any) => boolean}>}
 */
const kinds = {
	plain: { make: () => ({ a: [1, 'two'] }), whole: (clone) => clone.a[1] === 'two' },
	// read back in more stack than it's written in, or less: either way one of them is cut short
	deep: { make: () => deep(40), whole: (clone) => JSON.stringify(clone).length === 40 * 10 + 2 },
	error: { make: () => new TypeError('no'), whole: (clone) => clone.message === 'no' },
	exception: {
		make: () => new DOMException('no', 'AbortError'),
		whole: (clone) => clone.name === 'AbortError' && clone.message === 'no' && clone.code === 20
	},
	framed: {
		make: () =>
			Object.defineProperty(new DOMException('no', 'AbortError'), 'stack', {
				value: { frames: [1] }
			}),
		whole: (clone) => clone.name === 'AbortError' && clone.stack.frames[0] === 1
	},
	blob: { make: () => new Blob(['four']), whole: (clone) => clone.size === 4 },
	file: { make: () => new File(['four'], 'name'), whole: (clone) => clone.name === 'name' },
	shared: { make: () => new SharedArrayBuffer(4), whole: (clone) => clone.byteLength === 4 },
	refused: { make: () => new URL('https://example.test/'), whole: () => false },
	getter: {
		make: () => ({
			get a() {
				return structuredClone({ b: 1 });
			}
		}),
		whole: (clone) => clone.a.b === 1
	}
};

let cut_short = 0;
let whole = 0;
/** @type {Set<string>} */
const wrong = new Set();

/** @type {(kind: string, value: unknown) => void} */
const attempt = (kind, value) => {
	const buffer = new ArrayBuffer(8);
	new Uint8Array(buffer)[7] = 7;
	/** @type {any} */
	let clone;
	/** @type {unknown} */
	let error;
	try {
		clone = structuredClone({ value, buffer }, { transfer: [buffer] });
	} catch (thrown) {
		error = thrown;
	}
	results.push({ kind, buffer, clone, error });
};
/** @type {Array<{kind: string, buffer: ArrayBuffer, clone: any, error: any}>} */
const results = [];

/** @type {(width: number) => (step: () => void) => void} */
const diver = (width) => {
	const names = Array.from({ length: width }, (_, i) => `n${i}`);
	return /** @type {any} */ (
		new Function(
			'step',
			`(function dive() {
				${names.map((name) => `const ${name} = step.length;`).join(' ')}
				try { dive(); } catch {}
				step();
				return ${['0', ...names].join(' + ')};
			})();`
		)
	);
};

const TRIES = 200;
for (const [kind, { make }] of Object.entries(kinds)) {
	// the first clone of its kind, with the whole stack, compiles what the tries run
	attempt(kind, make());
	for (let width = 0; width < 12; width++) {
		const values = Array.from({ length: TRIES }, make);
		let next = 0;
		const step = () => {
			if (next < TRIES) attempt(kind, values[next++]);
		};
		try {
			diver(width)(step);
		} catch {
			// a try cut short before it began
		}
	}
}
for (const { kind, buffer, clone, error } of results) {
	if (clone === undefined) {
		if (kind !== 'refused' || error instanceof RangeError) cut_short++;
		if (!(
			error instanceof RangeError ||
			(kind === 'refused' && error?.name === 'DataCloneError')
		)) {
			wrong.add(`${kind} threw ${error}`);
		}
		if (buffer.detached || new Uint8Array(buffer)[7] !== 7) wrong.add(`${kind} lost its buffer`);
	} else {
		whole++;
		const moved = buffer.detached && new Uint8Array(clone.buffer)[7] === 7;
		if (!moved) wrong.add(`${kind} left its buffer`);
		if (!(/** @type {any} */ (kinds)[kind].whole(clone.value))) wrong.add(`${kind} is not whole`);
	}
}
console.log(JSON.stringify({ cut_short: cut_short > 0, whole: whole > 0, wrong: [...wrong] }));
