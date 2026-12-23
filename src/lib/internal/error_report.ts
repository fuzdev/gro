/**
 * How Gro's reports print an error's stack with what explains it: the stack shows only the
 * error's message, so a host module's error, whose message is `kind: target`, is followed by its
 * chain of causes, the OS's or the module's detail.
 *
 * @module
 */

import { print_error, st } from '@fuzdev/fuz_util/print.ts';

import { format_error_causes, format_error_detail } from '../error_detail.ts';

/**
 * `text`, an error's stack or message, followed by a line of `error`'s causes when it has any:
 * `cause: ENOENT: no such file or directory, open '/p/a.txt'`.
 * @param text - what's printed of `error` already
 * @param error - any thrown value
 */
export const append_error_causes = (text: string, error: unknown): string => {
	const causes = format_error_causes(error);
	return causes === null ? text : `${text}\ncause: ${causes}`;
};

/**
 * `error`'s stack as `print_error` prints it, followed by its causes, colored alike.
 * A value `print_error` throws for, like `undefined`, prints as `Unknown error: undefined`.
 * @param error - any thrown value
 */
export const print_error_with_causes = (error: unknown): string => {
	const causes = format_error_causes(error);
	try {
		return (
			print_error(error as Error) + (causes === null ? '' : st('yellow', `\ncause: ${causes}`))
		);
	} catch {
		// `undefined`, `null`, a symbol, or an object with no string form
		const text = error === null ? 'null' : format_error_detail(error);
		return st('yellow', `Unknown error: ${text}`);
	}
};
