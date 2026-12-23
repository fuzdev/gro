/**
 * Text a program or a file's name chose, made safe to print to a terminal.
 * Grants nothing and imports nothing, so any module, a package's included, can print with it.
 *
 * @module
 */

/**
 * Whether `escape_controls` escapes the code point `c`: a C0 or C1 control or DEL (Unicode's
 * `Cc`), the line or the paragraph separator (`Zl`, `Zp`), or a format character (`Cf`: the soft
 * hyphen, the zero-width characters, the byte order mark, every `Bidi_Control` character, the
 * tags, and the rest).
 *
 * The `Cf` ranges are Unicode 17.0's (`DerivedGeneralCategory.txt`), kept by hand rather than read
 * from the engine's `\p{Cf}`, whose Unicode version moves with the engine's: a format character a
 * later version adds prints as it is until it's listed here and in the twin.
 *
 * The twin of `is_escaped` in `crates/gro_cli/src/print.rs`, so one run prints one way whichever
 * side prints.
 */
const is_escaped = (c: number): boolean =>
	c < 0x20 ||
	(c >= 0x7f &&
		(c <= 0x9f ||
			c === 0x2028 ||
			c === 0x2029 ||
			c === 0xad ||
			(c >= 0x600 && c <= 0x605) ||
			c === 0x61c ||
			c === 0x6dd ||
			c === 0x70f ||
			(c >= 0x890 && c <= 0x891) ||
			c === 0x8e2 ||
			c === 0x180e ||
			(c >= 0x200b && c <= 0x200f) ||
			(c >= 0x202a && c <= 0x202e) ||
			(c >= 0x2060 && c <= 0x2064) ||
			(c >= 0x2066 && c <= 0x206f) ||
			c === 0xfeff ||
			(c >= 0xfff9 && c <= 0xfffb) ||
			c === 0x110bd ||
			c === 0x110cd ||
			(c >= 0x13430 && c <= 0x1343f) ||
			(c >= 0x1bca0 && c <= 0x1bca3) ||
			(c >= 0x1d173 && c <= 0x1d17a) ||
			c === 0xe0001 ||
			(c >= 0xe0020 && c <= 0xe007f)));

/**
 * `text` with each control character (C0, DEL, C1), line or paragraph separator, and format
 * character (the zero-width and bidirectional formatting characters among them) written as its
 * `\u{...}` escape, the code point in lowercase hex, so it prints as one line that can't move the
 * cursor or erase what's shown.
 *
 * What passes through: a lone surrogate, an invisible character that isn't a format character, such
 * as U+3164 or a variation selector, and a right-to-left letter, which can reorder the text beside it.
 * @param text - text to print, such as an error's message or a path
 */
export const escape_controls = (text: string): string => {
	let escaped = '';
	let start = 0;
	for (let i = 0; i < text.length; i++) {
		const c = text.codePointAt(i)!;
		const width = c > 0xffff ? 2 : 1;
		if (is_escaped(c)) {
			escaped += text.slice(start, i) + '\\u{' + c.toString(16) + '}';
			start = i + width;
		}
		i += width - 1;
	}
	return start === 0 ? text : escaped + text.slice(start);
};
