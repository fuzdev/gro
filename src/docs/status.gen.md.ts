import * as s from '@fuzdev/fuz_schema/schema.ts';

import type { GenConfig } from '../lib/gen.ts';
import { fs } from '../lib/fs.ts';
import { create_gen_footer } from './gro_docs_gen_helpers.ts';
import {
	RuntimeStatus,
	parse_runtime_status_host_modules,
	render_runtime_status
} from './runtime_status_helpers.ts';

/**
 * The hand-kept data, relative to the project's root.
 */
const STATUS_FILE = 'src/runtime_status.json';

/**
 * The host modules a Rust test holds equal to the runtime's builtin table.
 */
const HOST_MODULES_FILE = 'crates/gro_runtime/tests/host_modules.txt';

/**
 * Writes `status.md`, the one place the runtime's docs say what's built:
 * the hand-kept rows of `src/runtime_status.json`, and the host modules as the runtime pins them.
 *
 * @nodocs
 */
export const gen: GenConfig = {
	inputs: { files: ['src/runtime_status.json', 'crates/gro_runtime/tests/host_modules.txt'] }, // the two consts, as literals
	generate: async ({ origin_path }) => {
		const status = s.parse_or_throw(
			RuntimeStatus,
			JSON.parse(await fs.project.read_text(STATUS_FILE))
		);
		const host_modules = parse_runtime_status_host_modules(
			await fs.project.read_text(HOST_MODULES_FILE)
		);
		const origin_base = origin_path.split('/').at(-1)!;
		return `# status

> What gro, the runtime, has built and what it hasn't: the one table the runtime's docs point at

> <sub>[gro](/../..) / [docs](./) / status.md</sub>

Each row names the docs that own it. [runtime](runtime.md) is the hub, with the design and the roadmap,
and its rows are kept in [\`src/runtime_status.json\`](../runtime_status.json).

${render_runtime_status(status, host_modules)}

${create_gen_footer(origin_base)}
`;
	}
};
