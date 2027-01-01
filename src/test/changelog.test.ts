import { test, expect, onTestFinished } from 'vitest';
import { Logger } from '@fuzdev/fuz_util/log.ts';
import { copyFile, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { FetchValueCache } from '@fuzdev/fuz_util/fetch.ts';

import { update_changelog } from '#lib/changelog.ts';
import { fs } from '#lib/fs.ts';
import { create_fs_paths } from '#lib/fs_paths.ts';
import { to_fs_paths_options } from './fs_test_helpers.ts';

const log = new Logger();

const fs_paths = create_fs_paths(fs, to_fs_paths_options());

const fixture_path = 'src/test/fixtures/changelog_example.md';

// TODO ideally this is just a ts file, but there's a problem where building outputs a `.d.ts` file
// when importing from src/test/fixtures (fix in SvelteKit/Vite/tsconfig?) and I want to keep it in src/test/fixtures
const changelog_cache_fixture: FetchValueCache = new Map(
	JSON.parse(await readFile('src/test/fixtures/changelog_cache.json', 'utf8'))
);

test('update_changelog', async () => {
	// update a copy, so the fixture is never written and concurrent runs can't clobber it
	const dir = await mkdtemp(join(tmpdir(), 'gro_changelog_'));
	onTestFinished(() => rm(dir, { recursive: true, force: true }));
	const changelog_path = join(dir, 'CHANGELOG.md');
	await copyFile(fixture_path, changelog_path);
	const result = await update_changelog(
		'fuzdev',
		'gro',
		() => {
			throw Error('the cache answers every request, so nothing fetches');
		},
		fs_paths,
		changelog_path,
		undefined, // the fixture's entries are keyed without a token
		log,
		changelog_cache_fixture
	);
	const updated = await readFile(changelog_path, 'utf8');
	expect(result).toBeTruthy();
	expect(updated).toBe(
		`# @fuzdev/gro

## 0.6.0

### Minor Changes

- duplicate 1 ([#429](https://github.com/fuzdev/gro/pull/429))
- duplicate 2 ([#429](https://github.com/fuzdev/gro/pull/429))
- abc ([#437](https://github.com/fuzdev/gro/pull/437))
  - 123
  - 123
  - 123

### Patch Changes

- abc ([5e94cd4](https://github.com/fuzdev/gro/commit/5e94cd4))

## 0.5.2

### Patch Changes

- abc ([e345eaa](https://github.com/fuzdev/gro/commit/e345eaa))

## 0.5.1

### Patch Changes

- abc ([094279d](https://github.com/fuzdev/gro/commit/094279d))

## 0.5.0

### Minor Changes

- abc ([f6133f7](https://github.com/fuzdev/gro/commit/f6133f7))

## 0.4.3

### Patch Changes

- abc ([54b65ec](https://github.com/fuzdev/gro/commit/54b65ec))

## 0.4.2

### Patch Changes

- abc ([80365d0](https://github.com/fuzdev/gro/commit/80365d0))

## 0.4.1

### Patch Changes

- abc ([3d84dfd](https://github.com/fuzdev/gro/commit/3d84dfd))
- abc ([fc64b77](https://github.com/fuzdev/gro/commit/fc64b77))

## 0.4.0

### Minor Changes

- abc ([#434](https://github.com/fuzdev/gro/pull/434))
  - 123
  - 123

### Patch Changes

- abc ([#434](https://github.com/fuzdev/gro/pull/434))

## 0.3.1

- e

## 0.3.0

- b2
- c2
- d2

## 0.2.0

- a2

## 0.1.2

- e

## 0.1.1

- b
- c
- d

## 0.1.0

- a
`
	);
});

test('update_changelog leaves an entry it rewrote before, whose text begins with a word and a colon', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_changelog_'));
	onTestFinished(() => rm(dir, { recursive: true, force: true }));
	const changelog_path = join(dir, 'CHANGELOG.md');
	await writeFile(changelog_path, '- abcdef1: refactor: split it\n- security: no commit\n');
	const fetched: Array<string> = [];
	const update = (): Promise<boolean> =>
		update_changelog(
			'fuzdev',
			'gro',
			async (input) => {
				fetched.push((input as Request).url);
				return Response.json([]);
			},
			fs_paths,
			changelog_path,
			undefined,
			log
		);
	const updated =
		'- refactor: split it ([abcdef1](https://github.com/fuzdev/gro/commit/abcdef1))\n' +
		'- security: no commit\n';

	expect(await update()).toBe(true);
	expect(await readFile(changelog_path, 'utf8')).toBe(updated);
	// the next release runs over the same file
	expect(await update()).toBe(false);
	expect(await readFile(changelog_path, 'utf8')).toBe(updated);
	expect(fetched).toEqual(['https://api.github.com/repos/fuzdev/gro/commits/abcdef1/pulls']);
});

test('update_changelog leaves the changelog as it was when the rate limit runs out partway', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_changelog_'));
	onTestFinished(() => rm(dir, { recursive: true, force: true }));
	const changelog_path = join(dir, 'CHANGELOG.md');
	const contents = '- abcdef1: fix: a\n- abcdef2: fix: b\n- abcdef3: fix: c\n';
	await writeFile(changelog_path, contents);
	let fetches = 0;

	await expect(
		update_changelog(
			'fuzdev',
			'gro',
			async () =>
				++fetches === 1
					? Response.json([])
					: Response.json({}, { status: 403, headers: { 'x-ratelimit-remaining': '0' } }),
			fs_paths,
			changelog_path,
			undefined,
			log
		)
	).rejects.toThrow("GitHub's rate limit is used up");

	expect(fetches).toBe(2);
	expect(await readFile(changelog_path, 'utf8')).toBe(contents);
});
