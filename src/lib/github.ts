// TODO if this grows at all, use `@octokit/request`,
// for now it's just calling a single endpoint so we do it manually
// and we specify just the types we need

import { fetch_value, type FetchValueCache } from '@fuzdev/fuz_util/fetch.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';

/**
 * A GitHub pull request, with the fields Gro reads. The others pass through as they are.
 */
export const GithubPullRequest = s.loose_object({
	url: s.string,
	id: s.number,
	html_url: s.string,
	number: s.number,
	user: s.loose_object({
		login: s.string
	})
});
export type GithubPullRequest = s.Infer<typeof GithubPullRequest>;

/**
 * Fetches the pull requests associated with a commit, or `null` when GitHub answers with
 * an error status other than 429.
 * @param cache - answers a request it holds without fetching
 * @throws Error - when the request fails with no answer, on a 429, and when the answer isn't
 * a list of pull requests
 * @see https://docs.github.com/en/rest/commits/commits?apiVersion=2022-11-28#list-pull-requests-associated-with-a-commit
 */
export const github_fetch_commit_prs = async (
	owner: string,
	repo: string,
	commit_sha: string,
	fetch: typeof globalThis.fetch,
	token?: string,
	log?: Logger,
	cache?: FetchValueCache
): Promise<Array<GithubPullRequest> | null> => {
	const url = `https://api.github.com/repos/${owner}/${repo}/commits/${commit_sha}/pulls`;
	const fetched = await fetch_value(url, {
		parse: (v: Array<any>) => v.map((p) => s.parse_or_throw(GithubPullRequest, p)),
		token,
		cache,
		return_early_from_cache: true,
		log,
		fetch
	});
	if (!fetched.ok) return null;
	return fetched.value;
};
