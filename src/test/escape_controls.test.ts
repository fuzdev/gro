import { assert, describe, test } from 'vitest';

import { escape_controls } from '#lib/escape_controls.ts';

// each range's ends: controls (`Cc`), the separators (`Zl`, `Zp`), and the format characters (`Cf`)
const ESCAPED: Array<[number, number]> = [
	[0x0, 0x1f],
	[0x7f, 0x9f],
	[0xad, 0xad],
	[0x600, 0x605],
	[0x61c, 0x61c],
	[0x6dd, 0x6dd],
	[0x70f, 0x70f],
	[0x890, 0x891],
	[0x8e2, 0x8e2],
	[0x180e, 0x180e],
	[0x200b, 0x200f],
	[0x2028, 0x2029],
	[0x202a, 0x202e],
	[0x2060, 0x2064],
	[0x2066, 0x206f],
	[0xfeff, 0xfeff],
	[0xfff9, 0xfffb],
	[0x110bd, 0x110bd],
	[0x110cd, 0x110cd],
	[0x13430, 0x1343f],
	[0x1bca0, 0x1bca3],
	[0x1d173, 0x1d17a],
	[0xe0001, 0xe0001],
	[0xe0020, 0xe007f]
];

const in_escaped = (c: number): boolean => ESCAPED.some(([start, end]) => c >= start && c <= end);

const escape_of = (c: number): string => '\\u{' + c.toString(16) + '}';

describe('escape_controls', () => {
	test('escapes each range at its ends and inside, and not just outside it', () => {
		for (const [start, end] of ESCAPED) {
			for (const c of new Set([start, end, Math.floor((start + end) / 2)])) {
				const text = 'a' + String.fromCodePoint(c) + 'b';
				assert.strictEqual(escape_controls(text), 'a' + escape_of(c) + 'b', c.toString(16));
			}
			for (const c of [start - 1, end + 1]) {
				if (c < 0 || in_escaped(c)) continue;
				const text = 'a' + String.fromCodePoint(c) + 'b';
				assert.strictEqual(escape_controls(text), text, c.toString(16));
			}
		}
	});

	test('returns text with nothing to escape as it is', () => {
		for (const text of ['', 'cannot import ./x\u00e9.ts', 'cafe\u0301', '\u{1f600} \u3000\u202f']) {
			assert.strictEqual(escape_controls(text), text);
		}
	});

	test('escapes a code point above U+FFFF whole, beside the text around it', () => {
		assert.strictEqual(
			escape_controls('\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}.md'),
			'\u{1f3f4}\\u{e0067}\\u{e0062}\\u{e007f}.md'
		);
		assert.strictEqual(
			escape_controls('\u{1f468}\u200d\u{1f469}\u200d\u{1f467}.md'),
			'\u{1f468}\\u{200d}\u{1f469}\\u{200d}\u{1f467}.md'
		);
		assert.strictEqual(
			escape_controls('\u{e0001}\u{1f600}\u{e0020}'),
			'\\u{e0001}\u{1f600}\\u{e0020}'
		);
	});

	test('passes a lone surrogate through', () => {
		assert.strictEqual(escape_controls('a\ud800b\udfff'), 'a\ud800b\udfff');
		assert.strictEqual(escape_controls('\udbc0\u001b'), '\udbc0\\u{1b}');
	});
});
