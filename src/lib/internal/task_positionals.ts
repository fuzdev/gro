/**
 * The positional args of a parsed command line, read by the task and forwarded-args parsers
 * and kept off the package's public modules.
 *
 * @module
 */

import type { Args } from '@fuzdev/fuz_util/args.ts';

import { TaskError } from '../task_error.ts';
import { shell_quote_args } from './shell_quote.ts';

export type Positional = string | number | boolean;

export const to_optional_string = (v: Positional | undefined): string | null =>
	v === undefined ? null : String(v);

/**
 * Gets the positional args parsed from `argv`,
 * throwing a usage error when a flag like `--_` or `--no-_` replaced them.
 */
export const to_positionals = (args: Args, argv: Array<string>): Array<Positional> => {
	const positionals: unknown = args._;
	if (Array.isArray(positionals)) return positionals;
	throw new TaskError(
		`\`_\` holds the positional args and can't be set by a flag like \`--_\` or \`--no-_\`: \`${shell_quote_args(argv)}\``
	);
};
