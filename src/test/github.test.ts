import { describe, test, assert, expect } from 'vitest';
import * as s from '@fuzdev/fuz_schema/schema.ts';

import { github_fetch_commit_prs, GithubPullRequest } from '#lib/github.ts';

const create_pull_request = () => ({
	url: 'https://api.github.com/repos/fuzdev/gro/pulls/1',
	id: 1,
	html_url: 'https://github.com/fuzdev/gro/pull/1',
	number: 1,
	user: { login: 'someone', id: 2 },
	state: 'open'
});

describe('GithubPullRequest schema', () => {
	test('keeps the keys it does not name', () => {
		const parsed = s.parse_or_throw(GithubPullRequest, create_pull_request());
		assert.deepEqual(parsed, create_pull_request());
	});

	test('rejects a pull request without the fields Gro reads', () => {
		const { html_url: _, ...without_html_url } = create_pull_request();
		expect(() => s.parse_or_throw(GithubPullRequest, without_html_url)).toThrow(
			'html_url: expected string, received undefined'
		);
		expect(() =>
			s.parse_or_throw(GithubPullRequest, { ...create_pull_request(), user: {} })
		).toThrow('user.login: expected string, received undefined');
	});
});

describe('github_fetch_commit_prs', () => {
	const URL_PRINTED = 'https://api.github.com/repos/fuzdev/gro/commits/abcdef1/pulls';
	const TOKEN = 'the_secret_token';

	const run = async (status: number, headers: Record<string, string> = {}) => {
		const requests: Array<Request> = [];
		let value;
		let error: unknown;
		try {
			value = await github_fetch_commit_prs(
				'fuzdev',
				'gro',
				'abcdef1',
				async (input) => {
					requests.push(input as Request);
					return Response.json({ message: 'refused' }, { status, headers });
				},
				TOKEN
			);
		} catch (e) {
			error = e;
		}
		assert.deepEqual(
			requests.map((r) => [r.url, r.headers.get('authorization')]),
			[[URL_PRINTED, `Bearer ${TOKEN}`]]
		);
		return { value, error };
	};

	test('throws on a 403 with no requests remaining, without the token', async () => {
		const { error } = await run(403, { 'x-ratelimit-remaining': '0' });
		assert(error instanceof Error, 'expected a used-up rate limit to throw');
		assert.strictEqual(
			error.message,
			`GitHub's rate limit is used up, fetching url ${URL_PRINTED}`
		);
		assert.notInclude(String(error.stack), TOKEN);
	});

	test('throws on a 429, without the token', async () => {
		const { error } = await run(429);
		assert(error instanceof Error, 'expected a 429 to throw');
		assert.include(error.message, URL_PRINTED);
		assert.notInclude(String(error.stack), TOKEN);
	});

	test.each([
		['a 403 with requests remaining', 403, { 'x-ratelimit-remaining': '10' }],
		['a 403 without the header', 403, {}],
		['a 404 with no requests remaining', 404, { 'x-ratelimit-remaining': '0' }]
	])('returns null on %s', async (_label, status, headers) => {
		const { value, error } = await run(status, headers);
		assert.isUndefined(error);
		assert.isNull(value);
	});
});
