import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { FetchValueCache } from '@fuzdev/fuz_util/fetch.ts';

import { github_fetch_commit_prs } from './github.ts';
import type { FsPaths } from './fs_paths.ts';

/**
 * Updates a changelog produced by `@changesets/changelog-git` with better links and formatting.
 * It's similar to `@changesets/changelog-github` but doesn't require a token for light usage.
 * This may be better implemented as a standalone dependency
 * as an alternative to `@changesets/changelog-git`.
 * @param fetch - the `fetch` the GitHub API requests go through, handed in by the caller
 * @param fs_paths - reads and writes the changelog, handed in by the caller
 * @param path - absolute, or relative to the `fs_paths` project
 * @returns boolean indicating if the changelog changed
 */
export const update_changelog = async (
	owner: string,
	repo: string,
	fetch: typeof globalThis.fetch,
	fs_paths: FsPaths,
	path = 'CHANGELOG.md',
	token?: string,
	log?: Logger,
	cache: FetchValueCache = new Map() // include a default cache to efficiently handle multiple changesets per commit
): Promise<boolean> => {
	const changelog = await fs_paths.open_path(path);
	const contents = await changelog.dir.read_text(changelog.path);
	const parsed = parse_changelog(contents);
	const mapped = await map_changelog(parsed, owner, repo, fetch, token, log, cache);
	const updated = serialize_changelog(mapped);
	if (contents === updated) {
		return false;
	}
	await changelog.dir.write(changelog.path, updated);
	return true;
};

// keeping this really simple for now, no need to parse further for our current usecases
type ParsedChangelog = Array<string>;
const parse_changelog = (contents: string): ParsedChangelog => contents.split('\n');
const serialize_changelog = (parsed: ParsedChangelog): string => parsed.join('\n');

// hex only, so an entry this rewrote before, whose text can begin like `refactor: `, isn't read as a commit's
const LINE_WITH_SHA_MATCHER = /^- ([0-9a-f]{7,8}): /;

const map_changelog = async (
	parsed: ParsedChangelog,
	owner: string,
	repo: string,
	fetch: typeof globalThis.fetch,
	token?: string,
	log?: Logger,
	cache?: FetchValueCache
): Promise<ParsedChangelog> => {
	const mapped: ParsedChangelog = [];
	for (const line of parsed) {
		const matches = LINE_WITH_SHA_MATCHER.exec(line);
		if (matches) {
			const commit_sha = matches[1]!;
			const l = '- ' + line.substring(commit_sha.length + 4);
			const prs = await github_fetch_commit_prs(owner, repo, commit_sha, fetch, token, log, cache);
			if (prs?.length) {
				mapped.push(`${l} (${prs.map((p) => `[#${p.number}](${p.html_url})`).join(', ')})`);
			} else {
				mapped.push(
					`${l} ([${commit_sha}](https://github.com/${owner}/${repo}/commit/${commit_sha}))`
				);
			}
		} else {
			mapped.push(line);
		}
	}
	return mapped;
};
