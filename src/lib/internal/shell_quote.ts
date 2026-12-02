/**
 * Args as a shell reads them back, for a printed command a message tells someone to run.
 *
 * @module
 */

import { escape_controls } from '../escape_controls.ts';

/**
 * Matches an arg a shell reads back as itself unquoted, but for one starting with `=` or `%`,
 * which `shell_quote` checks apart; the empty arg matches nothing, so it's quoted.
 */
const PLAIN_ARG_MATCHER = /^[A-Za-z0-9_./,:@%+=-]+$/;

/**
 * `arg` as a POSIX shell and fish both read it back as one word: as it is when it's not empty,
 * doesn't start with `=` or `%` (fish expands a bare `%self` to its PID), and holds only ASCII letters, digits, and `_ . / , : @ % + - =`,
 * else in single quotes, each `'` in it written `'\''` and each `\` written `'\\'`,
 * outside the quotes, since fish reads `\'` and `\\` inside them as escapes;
 * then escaped (`escape_controls`). An arg holding a character `escape_controls` escapes
 * prints that escape, which a shell reads back as its literal text, not the character,
 * so the character never reaches the terminal. The twin of `gro_cli`'s `shell_quote` (`print.rs`).
 * @param arg - an arg as the user gave it
 */
export const shell_quote = (arg: string): string =>
	escape_controls(
		arg[0] !== '=' && arg[0] !== '%' && PLAIN_ARG_MATCHER.test(arg)
			? arg
			: `'${arg.replaceAll(/['\\]/g, (c) => (c === "'" ? "'\\''" : "'\\\\'"))}'`
	);

/**
 * `args` each quoted by `shell_quote`, joined by spaces, as a command line prints them.
 * @param args - args as the user gave them
 */
export const shell_quote_args = (args: ReadonlyArray<string>): string =>
	args.map(shell_quote).join(' ');
