import * as s from '@fuzdev/fuz_schema/schema.ts';

/*

The data behind `src/docs/status.md`: `src/runtime_status.json`, kept by hand, its builtins held to
`src/builtin_grants.json` by `src/test/runtime_status.test.ts`, and the host modules
`crates/gro_runtime/tests/host_modules.txt` pins, which the doc derives. Rendering is pure, so the
genfile only reads and a test holds the data without running it.

*/

/**
 * Where a feature of the runtime stands, in the order the doc's legend lists them.
 */
export const RuntimeStatusState = s.literals(['built', 'in part', 'designed', 'planned', 'later']);
export type RuntimeStatusState = s.Infer<typeof RuntimeStatusState>;

/**
 * One feature of the runtime and where it stands.
 */
export const RuntimeStatusRow = s.object({
	/** The feature, as markdown. */
	what: s.string,
	state: RuntimeStatusState,
	/** The docs that own it, each a file of `src/docs` with an optional `#anchor`. */
	docs: s.array(s.string)
});
export type RuntimeStatusRow = s.Infer<typeof RuntimeStatusRow>;

/**
 * The rows of one area, a table of the doc under its own heading.
 */
export const RuntimeStatusArea = s.object({
	title: s.string,
	rows: s.array(RuntimeStatusRow)
});
export type RuntimeStatusArea = s.Infer<typeof RuntimeStatusArea>;

/**
 * Gro's builtins by where each runs, every builtin in one list.
 */
export const RuntimeStatusCommands = s.object({
	/** The builtins gro runs itself, in its box. */
	on_gro: s.array(s.string),
	/** The builtins gro leaves to the Node gro. */
	left_to_node: s.array(s.string),
	/** The builtins whose name is a word of gro's own, like `run`. */
	own_words: s.array(s.string),
	/** What else runs on the Node gro, as markdown. */
	also_left_to_node: s.string
});
export type RuntimeStatusCommands = s.Infer<typeof RuntimeStatusCommands>;

/**
 * `src/runtime_status.json`, whole.
 */
export const RuntimeStatus = s.object({
	description: s.string,
	states: s.array(s.object({ state: RuntimeStatusState, means: s.string })),
	areas: s.array(RuntimeStatusArea),
	commands: RuntimeStatusCommands
});
export type RuntimeStatus = s.Infer<typeof RuntimeStatus>;

/**
 * The host modules by what each is on gro, each list in the pin's order, error modules left out.
 */
export interface RuntimeStatusHostModules {
	granted: Array<string>;
	grant_free: Array<string>;
	unbuilt: Array<string>;
}

const HOST_MODULE_PREFIX = '@fuzdev/gro/';

/**
 * Parses the pinned host modules, one a line: its `.ts` specifier, then `grant <capability>`,
 * `grant-free`, `error <family>`, or `unbuilt`.
 * @param text - the text of `crates/gro_runtime/tests/host_modules.txt`
 * @throws Error on a line of no known form, so a new kind fails the gen until it's rendered
 */
export const parse_runtime_status_host_modules = (text: string): RuntimeStatusHostModules => {
	const result: RuntimeStatusHostModules = { granted: [], grant_free: [], unbuilt: [] };
	for (const line of text.split('\n')) {
		if (line === '') continue;
		const [specifier, what] = line.split(' ');
		if (!specifier?.startsWith(HOST_MODULE_PREFIX) || !specifier.endsWith('.ts')) {
			throw Error(`unknown host module line: ${line}`);
		}
		const name = specifier.slice(HOST_MODULE_PREFIX.length, -'.ts'.length);
		if (what === 'grant') {
			result.granted.push(name);
		} else if (what === 'grant-free') {
			result.grant_free.push(name);
		} else if (what === 'unbuilt') {
			result.unbuilt.push(name);
		} else if (what !== 'error') {
			throw Error(`unknown host module line: ${line}`);
		}
	}
	return result;
};

/**
 * A doc's name as its link reads: `host_modules.md#the-modules` is `host modules`.
 */
const to_doc_label = (doc: string): string =>
	doc.split('#')[0]!.replace(/\.md$/, '').replaceAll('_', ' ');

const render_docs = (docs: Array<string>): string =>
	docs.map((doc) => `[${to_doc_label(doc)}](${doc})`).join(', ');

const render_names = (names: Array<string>): string =>
	names.map((name) => `\`${name}\``).join(', ');

/**
 * Renders the doc's body, everything between its heading and its footer.
 * @param status - the hand-kept data, already parsed
 * @param host_modules - the pinned host modules, already parsed
 */
export const render_runtime_status = (
	status: RuntimeStatus,
	host_modules: RuntimeStatusHostModules
): string => {
	const legend = status.states.map(({ state, means }) => `- **${state}**: ${means}`).join('\n');
	const areas = status.areas
		.map(
			(area) =>
				`## ${area.title}\n\n| | state | docs |\n| --- | --- | --- |\n` +
				area.rows
					.map((row) => `| ${row.what} | ${row.state} | ${render_docs(row.docs)} |`)
					.join('\n')
		)
		.join('\n\n');
	const { commands } = status;
	return `${legend}

${areas}

## Gro's commands

Which of Gro's builtins gro runs itself, in the run's kernel box, and which it leaves to
[the Node gro](glossary.md#the-node-gro), which confines nothing
([task](task.md#commands-left-to-the-node-gro)):

| | builtins |
| --- | --- |
| on gro, in its box | ${render_names(commands.on_gro)} |
| left to the Node gro | ${render_names(commands.left_to_node)} |

Also left to the Node gro: ${commands.also_left_to_node}.
${render_names(commands.own_words)} is a word of gro's own there, [\`gro run\`](run.md).

## Host modules

Which [host modules](host_modules.md#the-modules) are builtin modules on gro,
from the list the runtime's own table is pinned to:

| | modules |
| --- | --- |
| built, each its own grant | ${render_names(host_modules.granted)} |
| built, no grant | ${render_names(host_modules.grant_free)} |
| not yet | ${render_names(host_modules.unbuilt)} |

Each module's error module, like \`fs_error.ts\`, is built beside it and needs no grant.`;
};
