// `slow_compile()` hands V8 a module that takes seconds to compile, off the
// thread, with no JS running: a million functions of a few bytes, each
// declaring the most locals a function can, all of which V8 has to check.
// With --jit. A test puts what awaits it after this text.

/**
 * `value` as LEB128, the form a module's counts and sizes take.
 * @param {number} value
 */
const leb128 = (value) => {
	const bytes = [];
	for (; value > 127; value >>>= 7) bytes.push((value & 127) | 128);
	bytes.push(value);
	return bytes;
};

export const slow_compile = () => {
	const functions = 1_000_000;
	const count = leb128(functions);
	const i32 = 0x7f;
	const end = 0x0b;
	const body = [6, 1, ...leb128(50_000), i32, end];
	const head = [
		...[0, 97, 115, 109, 1, 0, 0, 0],
		// one type, a function of nothing to nothing, and each function of it
		...[1, 4, 1, 0x60, 0, 0],
		...[3, ...leb128(count.length + functions), ...count]
	];
	const code = [10, ...leb128(count.length + functions * body.length), ...count];
	const bodies = head.length + functions + code.length;
	const bytes = new Uint8Array(bodies + functions * body.length);
	bytes.set(head);
	bytes.set(code, head.length + functions);
	bytes.set(body, bodies);
	// each copy doubles what's there
	for (let done = body.length; done < functions * body.length; done *= 2) {
		bytes.copyWithin(bodies + done, bodies, bodies + done);
	}
	return WebAssembly.compile(bytes);
};
