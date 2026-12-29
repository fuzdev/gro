import { assert, test } from 'vitest';

import { escape_output } from '#lib/internal/escape_output.ts';

test('escapes controls and format characters, keeping line feeds and tabs', () => {
	assert.strictEqual(
		escape_output('a\u{1b}[2K\n\n\tb\u{202e}c\r\nd\te\u{9b}\n'),
		'a\\u{1b}[2K\n\n\tb\\u{202e}c\\u{d}\nd\te\\u{9b}\n'
	);
	assert.strictEqual(escape_output(''), '');
});
