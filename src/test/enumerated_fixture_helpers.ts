/*

Helpers for the genfiles that enumerate command lines rather than pick them,
`command_closure_fixture.gen.ts` and `grant_flags_fixture.gen.ts`.
Each walks spaces of lines and names every distinct outcome by one character,
in the order lines reach them. It writes `outcomes`, each with the first line that reaches it,
and `enumerated`, each space's tokens with, by the start of a line, a character per token.
A Rust test reads both fixtures by the same shape (`gro_cli`'s `verb::tests::walk_enumerated`).

*/

/**
 * The command lines made of `prefix` and up to `length` of `tokens`, in every order, repeats included.
 * A token is one or more args, space-separated, so a forwarded section's start is one.
 */
export interface EnumeratedSpace {
	prefix: string;
	tokens: Array<string>;
	length: number;
}

/**
 * Each line of `space` shorter than its full length, by its args, space-separated:
 * with each token after each, they're every line but the prefix alone.
 */
const to_stems = ({ prefix, tokens, length }: EnumeratedSpace): Array<string> => {
	const stems = [prefix];
	let last = stems.slice();
	for (let i = 1; i < length; i++) {
		last = last.flatMap((stem) => tokens.map((token) => to_line(stem, token)));
		stems.push(...last);
	}
	return stems;
};

const to_line = (stem: string, token: string): string => (stem ? `${stem} ${token}` : token);

/**
 * A line's args, split by the spaces no arg of the enumerated lines holds.
 */
export const to_argv = (line: string): Array<string> => (line ? line.split(' ') : []);

/**
 * The characters that name the first outcomes: printable ASCII that JSON doesn't escape.
 */
const OUTCOME_KEYS =
	'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_{|}~';

/**
 * The character that names the outcome at `index`, in the order lines reach them:
 * one from U+00C0 to U+024F, mostly accented letters, once `OUTCOME_KEYS` runs out.
 * An outcome gained or lost renames those after it, so a diff is read from `outcomes`.
 */
const to_outcome_key = (index: number): string => {
	const code = 0xc0 + index - OUTCOME_KEYS.length;
	if (code > 0x24f) throw Error('more distinct outcomes than characters to name them');
	return OUTCOME_KEYS[index] ?? String.fromCharCode(code);
};

/**
 * What `enumerate` writes of a walk, and the lines it walked.
 */
export interface Enumerated<T> {
	/**
	 * Each distinct outcome, by its key, with the first line that reaches it.
	 */
	outcomes: Array<{ key: string; argv: Array<string> } & T>;
	/**
	 * Each space's tokens, and by the start of each line, a key per token.
	 */
	enumerated: Array<{ tokens: Array<string>; after: Record<string, string> }>;
	/**
	 * Every line walked, so a hand-picked case the walk reaches can be refused.
	 */
	lines: Set<string>;
}

/**
 * Walks every line of `spaces`, a line in more than one walked once,
 * each outcome by its JSON, so outcomes equal as data share a key.
 * @param to_outcome - what a line, its args space-separated, comes to
 */
export const enumerate = async <T extends object>(
	spaces: Array<EnumeratedSpace>,
	to_outcome: (line: string) => T | Promise<T>
): Promise<Enumerated<T>> => {
	const outcomes: Map<string, { key: string; line: string; outcome: T }> = new Map();
	const keys: Map<string, string> = new Map();
	const to_key = async (line: string): Promise<string> => {
		const known = keys.get(line);
		if (known !== undefined) return known;
		const outcome = await to_outcome(line);
		const json = JSON.stringify(outcome);
		let found = outcomes.get(json);
		if (!found) {
			found = { key: to_outcome_key(outcomes.size), line, outcome };
			outcomes.set(json, found);
		}
		keys.set(line, found.key);
		return found.key;
	};
	const enumerated = [];
	for (const space of spaces) {
		for (const token of space.tokens) {
			if (!token || token.startsWith(' ') || token.endsWith(' ') || token.includes('  ')) {
				throw Error(`the token \`${token}\` isn't args split by single spaces`);
			}
		}
		const after: Record<string, string> = {};
		for (const stem of to_stems(space)) {
			let line_keys = '';
			for (const token of space.tokens) line_keys += await to_key(to_line(stem, token));
			after[stem] = line_keys;
		}
		enumerated.push({ tokens: space.tokens, after });
	}
	return {
		outcomes: [...outcomes.values()].map(({ key, line, outcome }) => ({
			key,
			argv: to_argv(line),
			...outcome
		})),
		enumerated,
		lines: new Set(keys.keys())
	};
};

/**
 * Throws on a case named twice, or one whose line the walk reaches,
 * since a hand-picked case is for a line the enumeration doesn't hold.
 * @param what - the fixture's cases, as an error names them
 */
export const refuse_enumerated_cases = (
	cases: Array<{ name: string; argv: Array<string> }>,
	lines: Set<string>,
	what: string
): void => {
	const names: Set<string> = new Set();
	for (const { name, argv } of cases) {
		if (names.has(name)) throw Error(`two ${what} cases are named ${name}`);
		names.add(name);
		if (lines.has(argv.join(' '))) throw Error(`the ${what} case ${name} is enumerated`);
	}
};
