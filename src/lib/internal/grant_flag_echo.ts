/**
 * A grant flag as a message prints it: as given, but for a value of `--allow-net`,
 * which can be a URL with a credential in it, and which a CI log would keep.
 *
 * @module
 */

import { escape_controls } from '../escape_controls.ts';
import { shell_quote } from './shell_quote.ts';

/**
 * Matches a flag whose name starts with `--allow-net`, a misspelling like `--allow-nets` among
 * them, and that has anything after its name: an `=`, or another character no flag's name holds,
 * as in `--allow-net:https://a.test`.
 */
const NET_VALUE_MATCHER = /^(--allow-net[\w-]*)([^\w-])/;

/**
 * `flag` with what's after its name as an ellipsis, or `null` for one that prints as given.
 */
const to_elided = (flag: string): string | null => {
	const matched = NET_VALUE_MATCHER.exec(flag);
	return matched && `${matched[1]!}${matched[2] === '=' ? '=' : ''}\u2026`;
};

/**
 * The names of `flags`, each once, in the order they first come, escaped for printing.
 */
export const to_grant_flag_names = (flags: ReadonlyArray<string>): Array<string> => [
	...new Set(flags.map((flag) => escape_controls(flag.split('=', 1)[0]!)))
];

/**
 * `flag` escaped for printing, an `--allow-net` list elided.
 */
export const echo_grant_flag = (flag: string): string => to_elided(flag) ?? escape_controls(flag);

/**
 * `flag` for a printed command line, quoted for a shell. An elided one holds nothing to quote.
 */
export const quote_grant_flag = (flag: string): string => to_elided(flag) ?? shell_quote(flag);
