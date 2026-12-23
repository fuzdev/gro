/**
 * Comparing strings by code point (JS's default sort compares UTF-16 code units, and
 * `localeCompare` follows a locale), and `/`-joined paths segment by segment. Imports nothing.
 *
 * @module
 */

/**
 * Compares `a` and `b` by code point, for `sort`. For well-formed strings that's the order of
 * their UTF-8 bytes. A lone surrogate sorts above U+E000 to U+FFFF, as one in a pair does.
 * @returns a negative number when `a` comes first, a positive one when `b` does, else `0`
 */
export const compare_code_points = (a: string, b: string): number => {
	const length = a.length < b.length ? a.length : b.length;
	for (let i = 0; i < length; i++) {
		const c = a.charCodeAt(i);
		const d = b.charCodeAt(i);
		if (c !== d) return compare_differing_units(c, d);
	}
	return a.length - b.length;
};

/**
 * Compares `/`-joined paths segment by segment, each segment by code point, a path before
 * any path beneath it. The order is that of splitting on `/` and comparing the segments, empty ones
 * included. It differs from `compare_code_points` over the whole paths beside a character below `/`
 * (space, `!`, `-`, `.`): `a/z` comes before `a-b`.
 * @returns a negative number when `a` comes first, a positive one when `b` does, else `0`
 */
export const compare_paths_by_segment = (a: string, b: string): number => {
	const length = a.length < b.length ? a.length : b.length;
	for (let i = 0; i < length; i++) {
		const c = a.charCodeAt(i);
		const d = b.charCodeAt(i);
		if (c === d) continue;
		// at the first difference a `/` ends its path's segment while the other's goes on, so it's the
		// shorter segment and sorts first; ranked here, as mapping it to NUL would tie `a\0b` with `a/b`
		if (c === 0x2f) return -1;
		if (d === 0x2f) return 1;
		return compare_differing_units(c, d);
	}
	return a.length - b.length;
};

/**
 * Compares two differing UTF-16 code units in code point order: the surrogates above U+E000 to
 * U+FFFF, each range keeping its own order.
 */
const compare_differing_units = (c: number, d: number): number =>
	c >= 0xd800 && d >= 0xd800
		? (c < 0xe000 ? c + 0x2000 : c - 0x800) - (d < 0xe000 ? d + 0x2000 : d - 0x800)
		: c - d;
