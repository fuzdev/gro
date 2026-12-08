/**
 * Quiets every `Logger` in Gro's tests, as a root would configure it: fuz_util's `log.ts` reads
 * no environment, so unconfigured loggers log at `'debug'` in dev. A test whose code configures
 * the level, like one that runs `gro_main`, sets `'off'` back after.
 *
 * Wired as a `setupFiles` entry in `vite.config.ts`, which Vitest imports before each test file.
 *
 * @module
 */

import { configure_log_level } from '@fuzdev/fuz_util/log.ts';

configure_log_level('off');
