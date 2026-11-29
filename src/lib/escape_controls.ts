/**
 * Text a program or a file's name chose, made safe to print to a terminal.
 * Grants nothing and imports nothing, so any module, a package's included, can print with it.
 *
 * @module
 */

// control characters (C0, DEL, C1) and the bidirectional formatting characters
const is_escaped = (c: number): boolean =>
	c < 0x20 ||
	(c >= 0x7f && c <= 0x9f) ||
	c === 0x61c ||
	c === 0x200e ||
	c === 0x200f ||
	(c >= 0x202a && c <= 0x202e) ||
	(c >= 0x2066 && c <= 0x2069);

/**
 * `text` with each control character (C0, DEL, C1) and bidirectional formatting character
 * written as its `\u{…}` escape, so it prints as one line that can't move the cursor, erase a
 * line, or reorder what a terminal shows of the text around it.
 * @param text - text to print, such as an error's message or a path
 */
export const escape_controls = (text: string): string => {
	let escaped = '';
	let start = 0;
	for (let i = 0; i < text.length; i++) {
		const c = text.charCodeAt(i);
		if (!is_escaped(c)) continue;
		escaped += text.slice(start, i) + '\\u{' + c.toString(16) + '}';
		start = i + 1;
	}
	return start === 0 ? text : escaped + text.slice(start);
};
