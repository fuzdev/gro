/**
 * The stderr host module: the running process's standard error, as an import rather than a
 * global. Its type is `ProcessOutput`, declared with the stdout host module.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here any module can still write to `process.stderr`. The rest is in `src/docs/host_modules.md`
 * §The process modules, §The process modules' invariants, and §The Node implementation's gaps.
 *
 * @module
 */

import { create_process_output } from './internal/process_output.ts';
import type { ProcessOutput } from './stdout.ts';

/** Stderr. */
export const stderr: ProcessOutput = create_process_output('stderr', 2);
