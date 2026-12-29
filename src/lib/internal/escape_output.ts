/**
 * A program's captured output, made safe to print.
 *
 * @module
 */

import { escape_controls } from '../escape_controls.ts';

/**
 * `output`, a program's captured text, with what `escape_controls` escapes written as escapes,
 * except its line feeds and tabs. So it keeps its lines, and a command it indents with a tab can
 * still be pasted.
 */
export const escape_output = (output: string): string =>
	output.replace(/[^\n\t]+/g, escape_controls);
