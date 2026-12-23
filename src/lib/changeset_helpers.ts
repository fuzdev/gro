import * as s from '@fuzdev/fuz_schema/schema.ts';

import type { FsDir } from './fs.ts';
import { is_fs_error } from './fs_error.ts';

export const CHANGESET_RESTRICTED_ACCESS = 'restricted';
export const CHANGESET_PUBLIC_ACCESS = 'public';

export const ChangesetAccess = s.literals([CHANGESET_RESTRICTED_ACCESS, CHANGESET_PUBLIC_ACCESS]);
export type ChangesetAccess = s.Infer<typeof ChangesetAccess>;

export const CHANGESET_CLI = 'changeset';

export const CHANGESET_DIR = '.changeset';

export const ChangesetBump = s.literals(['patch', 'minor', 'major']);
export type ChangesetBump = s.Infer<typeof ChangesetBump>;

/**
 * Whether `project` has a changeset to release: a markdown file in `.changeset`, or a symlink
 * named like one. The names Changesets ignores don't count: one that begins with `.`,
 * `README.md` in any case, `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md`. Changesets also reads
 * `.changeset/pre/`, which this doesn't.
 * @param project - the project root
 */
export const changeset_has_pending = async (project: FsDir): Promise<boolean> => {
	try {
		for await (const { name, kind } of project.list(CHANGESET_DIR)) {
			// Changesets reads through a symlink
			if ((kind === 'file' || kind === 'symlink') && is_changeset_filename(name)) return true;
		}
	} catch (error) {
		if (!is_fs_error(error, 'not_found')) throw error;
	}
	return false;
};

/**
 * Whether Changesets reads a file of this name as a changeset, by the rule of `@changesets/read` 1.1.0.
 */
const is_changeset_filename = (name: string): boolean =>
	name.endsWith('.md') && !name.startsWith('.') && !IGNORED_MARKDOWN_MATCHER.test(name);

const IGNORED_MARKDOWN_MATCHER = /^(?:[Rr][Ee][Aa][Dd][Mm][Ee]|AGENTS|CLAUDE|GEMINI)\.md$/;
