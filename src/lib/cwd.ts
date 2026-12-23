/**
 * The cwd host module: the working directory of the running process, as an import rather than
 * a global.
 *
 * The directory is read and checked once, when this module loads, as for `fs.project`, so
 * importing this module throws in a removed or non-UTF-8 working directory, as `fs` does.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here any module can still call `process.cwd` or `process.chdir`. On gro the import doesn't throw:
 * in a non-UTF-8 working directory `cwd` does, when it's called.
 *
 * @module
 */

import { to_checked_cwd } from './internal/cwd.ts';

const checked_cwd = to_checked_cwd();

/** The working directory when the module loaded, checked as for `fs.project`. */
export const cwd = (): string => checked_cwd;

Object.freeze(cwd);
