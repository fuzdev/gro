import { describe, test, assert } from 'vitest';
import { isatty } from 'node:tty';
import { log_colors_detect, type LogColorsEnv } from '@fuzdev/fuz_util/log.ts';

import {
	create_process_output,
	resolve_color_env,
	to_color_env,
	type ColorEnvVars
} from '#lib/internal/process_output.ts';

// The rows of the rule `gro_cli`'s `color.rs` decides the console's color by, each held here
// against the Node copy, so the two runtimes' `colors` follow one rule, and the same rows hold
// fuz_util's `log_colors_detect` to both streams' `colors` together, the decision Gro's CLI takes.

/**
 * Whether a stream is colored with only `vars` set, on a terminal or not.
 */
const colored = (vars: ColorEnvVars, is_terminal: boolean): boolean =>
	resolve_color_env(to_color_env(vars), () => is_terminal);

describe('the color rule', () => {
	test('with no vars only a terminal is colored', () => {
		assert.ok(colored({}, true));
		assert.ok(!colored({}, false));
	});

	test('`FORCE_COLOR` turns color on without a terminal', () => {
		for (const value of ['', '1', '2', '3', 'true']) {
			assert.ok(colored({ FORCE_COLOR: value }, false), value);
		}
	});

	test('`FORCE_COLOR` turns color off on a terminal for other values', () => {
		for (const value of ['0', 'false', 'yes', 'TRUE', ' 1']) {
			assert.ok(!colored({ FORCE_COLOR: value }, true), value);
		}
	});

	test('`FORCE_COLOR` takes precedence over the off vars', () => {
		const vars = {
			FORCE_COLOR: '1',
			NO_COLOR: '1',
			NODE_DISABLE_COLORS: '1',
			CLAUDECODE: '1',
			TERM: 'dumb'
		};
		assert.ok(colored(vars, false));
	});

	test('the off vars turn color off only when non-empty', () => {
		for (const name of ['NO_COLOR', 'NODE_DISABLE_COLORS', 'CLAUDECODE'] as const) {
			assert.ok(!colored({ [name]: '1' }, true), name);
			assert.ok(!colored({ [name]: '0' }, true), name);
			// set but empty counts as unset
			assert.ok(colored({ [name]: '' }, true), name);
		}
	});

	test('`TERM` of `dumb` turns color off', () => {
		assert.ok(!colored({ TERM: 'dumb' }, true));
		assert.ok(colored({ TERM: 'xterm-256color' }, true));
		assert.ok(colored({ TERM: '' }, true));
	});

	test('the unhonored vars change nothing', () => {
		for (const name of ['CLICOLOR', 'CLICOLOR_FORCE', 'COLORTERM']) {
			for (const value of ['0', '1']) {
				const vars = { [name]: value } as ColorEnvVars;
				assert.ok(colored(vars, true), `${name}=${value}`);
				assert.ok(!colored(vars, false), `${name}=${value}`);
			}
		}
	});

	test('the terminal is asked only when the environment leaves it', () => {
		const unasked = (): boolean => assert.fail('the terminal was asked');
		assert.ok(resolve_color_env('on', unasked));
		assert.ok(!resolve_color_env('off', unasked));
		assert.ok(resolve_color_env('terminal', () => true));
		assert.ok(!resolve_color_env('terminal', () => false));
	});
});

// every row above, with each var a row sets
const ROWS: ReadonlyArray<ColorEnvVars> = [
	{},
	...['', '1', '2', '3', 'true', '0', 'false', 'yes', 'TRUE', ' 1'].map((FORCE_COLOR) => ({
		FORCE_COLOR
	})),
	{ FORCE_COLOR: '1', NO_COLOR: '1', NODE_DISABLE_COLORS: '1', CLAUDECODE: '1', TERM: 'dumb' },
	...(['NO_COLOR', 'NODE_DISABLE_COLORS', 'CLAUDECODE'] as const).flatMap((name) =>
		['1', '0', ''].map((value) => ({ [name]: value }))
	),
	{ TERM: 'dumb' },
	{ TERM: 'xterm-256color' },
	{ TERM: '' },
	...['CLICOLOR', 'CLICOLOR_FORCE', 'COLORTERM'].flatMap((name) =>
		['0', '1'].map((value) => ({ [name]: value }))
	)
];

test("fuz_util's `log_colors_detect` is both streams' colors together, row for row", () => {
	for (const vars of ROWS) {
		const color_env = to_color_env(vars);
		for (const stdout of [true, false]) {
			for (const stderr of [true, false]) {
				assert.strictEqual(
					log_colors_detect(vars as LogColorsEnv, { stdout, stderr }),
					resolve_color_env(color_env, () => stdout) && resolve_color_env(color_env, () => stderr),
					`${JSON.stringify(vars)} ${stdout} ${stderr}`
				);
			}
		}
	}
});

describe('a handle', () => {
	test('is colored as its verdict says, asking its own descriptor when left to it', () => {
		assert.ok(create_process_output('stdout', 1, 'on').colors);
		assert.ok(!create_process_output('stdout', 1, 'off').colors);
		assert.strictEqual(create_process_output('stdout', 1, 'terminal').colors, isatty(1));
		assert.strictEqual(create_process_output('stderr', 2, 'terminal').colors, isatty(2));
	});
});
