import { assert, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { escape_controls } from '#lib/escape_controls.ts';

import { paths } from './test_helpers.ts';

// `fgro`'s printer escapes the same set (`crates/gro_cli/src/print.rs`, `is_escaped`), so one run
// prints one way whichever side prints: its `Cc` is `char::is_control`, the rest its listed ranges
const PRINT_RS_PATH = join(paths.root, 'crates/gro_cli/src/print.rs');

const SIGNATURE = 'pub const fn is_escaped(c: char) -> bool {';
const ESCAPED_RANGE = /'\\u\{([0-9a-f]+)\}'(?:\s*\.\.=\s*'\\u\{([0-9a-f]+)\}')?/gi;

const read_rust_ranges = (): Array<[number, number]> => {
	const source = readFileSync(PRINT_RS_PATH, 'utf8');
	const start = source.indexOf(SIGNATURE);
	assert.ok(start !== -1, `no \`${SIGNATURE}\` in print.rs`);
	const body = source.slice(start + SIGNATURE.length, source.indexOf('\n}', start));
	const ranges: Array<[number, number]> = [
		[0x0, 0x1f],
		[0x7f, 0x9f]
	];
	for (const m of body.matchAll(ESCAPED_RANGE)) {
		ranges.push([parseInt(m[1]!, 16), parseInt(m[2] ?? m[1]!, 16)]);
	}
	// the body is `c.is_control() || matches!(c, …)` over the ranges and nothing else,
	// so a term this parser can't read fails here rather than being skipped
	const rest = body
		.replace(ESCAPED_RANGE, '')
		.replace(/^\s*c\.is_control\(\)\s*\|\|\s*matches!\(\s*c\s*,/, '');
	assert.match(rest, /^[\s|]*\)\s*$/, 'a term of `is_escaped` this test cannot read');
	return ranges;
};

test("escapes exactly the code points `fgro`'s printer does", () => {
	const ranges = read_rust_ranges();
	const differing: Array<string> = [];
	for (let c = 0; c <= 0x10ffff; c++) {
		if (c >= 0xd800 && c <= 0xdfff) continue; // a Rust `char` is never a surrogate
		const rust = ranges.some(([a, b]) => c >= a && c <= b);
		const ts = escape_controls(String.fromCodePoint(c)) !== String.fromCodePoint(c);
		if (rust !== ts) differing.push(c.toString(16));
	}
	assert.deepEqual(differing, []);
});
