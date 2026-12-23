import { describe, test, expect, beforeEach, afterEach, vi } from 'vitest';
import {
	chmodSync,
	lstatSync,
	mkdtempSync,
	mkdirSync,
	readFileSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { format_directory, read_format_ignore } from '#lib/format_directory.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';
import { fs, type FsDir } from '#lib/fs.ts';
import { create_fs_paths } from '#lib/fs_paths.ts';
import { TaskError } from '#lib/task_error.ts';
import {
	create_project_fs_paths,
	require_modes_bind,
	to_fs_paths_options
} from './fs_test_helpers.ts';

import { create_mock_logger } from './test_helpers.ts';

// over the cwd, as `gro format` builds it, the tests' paths absolute in a temp dir
const fs_paths = create_fs_paths(fs, to_fs_paths_options());

let root: string;

beforeEach(() => {
	root = mkdtempSync(join(tmpdir(), 'gro-formatignore-'));
	mkdirSync(join(root, 'src/lib'), { recursive: true });
	mkdirSync(join(root, 'src/test/fixtures/samples'), { recursive: true });
	mkdirSync(join(root, 'src/test/fixtures/generated'), { recursive: true });
	writeFileSync(join(root, 'src/lib/keep.ts'), 'const x = 1;\n');
	writeFileSync(join(root, 'src/test/fixtures/samples/sample_a.ts'), 'const a = 1;\n');
	writeFileSync(join(root, 'src/test/fixtures/samples/sample_b.svelte'), '<div />\n');
	writeFileSync(join(root, 'src/test/fixtures/generated/out.ts'), 'const g = 1;\n');
	writeFileSync(join(root, 'notes.md'), '# notes\n');
});

afterEach(() => {
	rmSync(root, { recursive: true, force: true });
});

test('no ignore file skips nothing', async () => {
	const is_ignored = await read_format_ignore(fs_paths, root);
	expect(is_ignored(resolve(root, 'notes.md'))).toBe(false);
	expect(is_ignored(resolve(root, 'src/lib/keep.ts'))).toBe(false);
});

test('anchored and non-anchored patterns match absolute ids', async () => {
	writeFileSync(
		join(root, '.formatignore'),
		'# comment\nsrc/test/fixtures/generated/**\nsrc/test/fixtures/samples/sample_*.*\n\n*.md\n'
	);
	const is_ignored = await read_format_ignore(fs_paths, root);
	expect(is_ignored(resolve(root, 'src/test/fixtures/samples/sample_a.ts'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/test/fixtures/samples/sample_b.svelte'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/test/fixtures/generated/out.ts'))).toBe(true);
	// `*.md` has no slash, so it matches at any depth.
	expect(is_ignored(resolve(root, 'notes.md'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/lib/notes.md'))).toBe(true);
	// unlisted source is not ignored.
	expect(is_ignored(resolve(root, 'src/lib/keep.ts'))).toBe(false);
});

test('a directory pattern skips everything beneath it, and a negation re-includes', async () => {
	writeFileSync(join(root, '.formatignore'), 'fixtures/\n*.ts\n!keep.ts\n');
	const is_ignored = await read_format_ignore(fs_paths, root);
	expect(is_ignored(resolve(root, 'src/test/fixtures/samples/sample_b.svelte'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/lib/other.ts'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/lib/keep.ts'))).toBe(false);
});

test('a file outside the root is never ignored', async () => {
	writeFileSync(join(root, '.formatignore'), '*.ts\n');
	const is_ignored = await read_format_ignore(fs_paths, join(root, 'src'));
	expect(is_ignored(resolve(root, 'outside.ts'))).toBe(false);
});

test('a blank/comment-only .formatignore skips nothing', async () => {
	writeFileSync(join(root, '.formatignore'), '# only a comment\n\n');
	const is_ignored = await read_format_ignore(fs_paths, root);
	expect(is_ignored(resolve(root, 'notes.md'))).toBe(false);
});

test('a .formatignore shadows a sibling .prettierignore, as tsv reads them', async () => {
	writeFileSync(join(root, '.formatignore'), 'src/test/fixtures/samples/sample_*.*\n');
	writeFileSync(join(root, '.prettierignore'), 'src/test/fixtures/generated/**\n');
	const is_ignored = await read_format_ignore(fs_paths, root);
	// from .formatignore
	expect(is_ignored(resolve(root, 'src/test/fixtures/samples/sample_a.ts'))).toBe(true);
	// the shadowed .prettierignore is never read
	expect(is_ignored(resolve(root, 'src/test/fixtures/generated/out.ts'))).toBe(false);
	expect(is_ignored(resolve(root, 'src/lib/keep.ts'))).toBe(false);
});

test('.prettierignore alone (no .formatignore) is respected', async () => {
	writeFileSync(join(root, '.prettierignore'), 'src/test/fixtures/samples/sample_*.*\n');
	const is_ignored = await read_format_ignore(fs_paths, root);
	expect(is_ignored(resolve(root, 'src/test/fixtures/samples/sample_a.ts'))).toBe(true);
	expect(is_ignored(resolve(root, 'src/lib/keep.ts'))).toBe(false);
});

test('format_directory searches a project under a dot-directory', async () => {
	const dir = join(root, '.cache/project');
	mkdirSync(join(dir, 'src/lib'), { recursive: true });
	mkdirSync(join(dir, 'src/.hidden'), { recursive: true });
	writeFileSync(join(dir, 'src/lib/a.ts'), 'const  a=1\n');
	writeFileSync(join(dir, 'src/.hidden/b.ts'), 'const  b=1\n');
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(dir, 'src'),
		check: true,
		filter: create_empty_gro_config().search_filters,
		root: dir
	});
	expect(result.formatted).toEqual([join(dir, 'src/lib/a.ts')]);
});

test('format_directory tests glob patterns relative to the root, absolute or from a subdirectory', async () => {
	const dir = join(root, '.cache/project');
	mkdirSync(join(dir, 'src/lib'), { recursive: true });
	mkdirSync(join(dir, 'src/.hidden'), { recursive: true });
	mkdirSync(join(dir, 'node_modules/x'), { recursive: true });
	writeFileSync(join(dir, 'src/lib/a.ts'), 'const  a=1\n');
	writeFileSync(join(dir, 'src/.hidden/b.ts'), 'const  b=1\n');
	writeFileSync(join(dir, 'node_modules/x/c.ts'), 'const  c=1\n');
	const { search_filters } = create_empty_gro_config();
	const format = (patterns: Array<string>, paths = fs_paths) =>
		format_directory(paths, {
			log: create_mock_logger(),
			dir: join(dir, 'src'),
			check: true,
			filter: search_filters,
			patterns,
			root: dir
		});
	const absolute = await format([join(dir, 'src/lib/*.ts')]);
	expect(absolute.formatted).toEqual([join(dir, 'src/lib/a.ts')]);
	// a glob whose matches the filters skip matches nothing
	await expect(format([join(dir, 'src/.hidden/*.ts')])).rejects.toThrow(
		`no file to format matches \`${join(dir, 'src/.hidden/*.ts')}\``
	);
	// relative to the project of the `FsPaths`, the CLI's working directory
	const lib_paths = await create_project_fs_paths(join(dir, 'src/lib'));
	const relative = await format(['../lib/*.ts'], lib_paths);
	expect(relative.formatted).toEqual([join(dir, 'src/lib/a.ts')]);
	await expect(
		format(['../lib/*.ts', '../.hidden/*.ts', '../../node_modules/x/*.ts'], lib_paths)
	).rejects.toThrow('no file to format matches `../.hidden/*.ts`, `../../node_modules/x/*.ts`:');
});

test('format_directory finds files outside the root under a dot-directory, swept or globbed', async () => {
	const dir = join(root, 'project');
	const other = join(root, '.cache/other');
	mkdirSync(join(dir, 'src/lib'), { recursive: true });
	mkdirSync(join(other, 'src/.hidden'), { recursive: true });
	mkdirSync(join(other, 'src/lib'), { recursive: true });
	writeFileSync(join(other, 'src/lib/a.ts'), 'const  a=1\n');
	writeFileSync(join(other, 'src/.hidden/b.ts'), 'const  b=1\n');
	const { search_filters } = create_empty_gro_config();
	const swept = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(other, 'src'),
		check: true,
		filter: search_filters,
		root: dir
	});
	expect(swept.formatted).toEqual([join(other, 'src/lib/a.ts')]);
	const format = async (patterns: Array<string>, project: string) =>
		format_directory(await create_project_fs_paths(project), {
			log: create_mock_logger(),
			dir: join(dir, 'src'),
			check: true,
			filter: search_filters,
			patterns,
			root: dir
		});
	// from a project under a dot-directory outside both, which an entry's bare name never resolves to
	const elsewhere = join(root, '.elsewhere');
	mkdirSync(elsewhere);
	const absolute = await format([join(other, 'src/**/*.ts')], elsewhere);
	expect(absolute.formatted).toEqual([join(other, 'src/lib/a.ts')]);
	const relative = await format(['../.cache/other/src/**/*.ts'], dir);
	expect(relative.formatted).toEqual([join(other, 'src/lib/a.ts')]);
});

test('format_directory filters relative to the root, whichever directory it sweeps', async () => {
	mkdirSync(join(root, 'src/lib/fixtures'), { recursive: true });
	writeFileSync(join(root, 'src/lib/a.ts'), 'const  a=1\n');
	writeFileSync(join(root, 'src/lib/fixtures/b.ts'), 'const  b=1\n');
	const filter = (p: string) => !p.startsWith('src/lib/fixtures') && !p.startsWith('src/test');
	for (const dir of ['src', 'src/lib']) {
		const result = await format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, dir),
			check: true,
			filter,
			root
		});
		expect(result.formatted).toEqual([join(root, 'src/lib/a.ts')]);
	}
});

test('format_directory reads the ignore file from its root', async () => {
	const dir = join(root, 'project');
	mkdirSync(join(dir, 'src/lib'), { recursive: true });
	writeFileSync(join(dir, 'src/lib/a.ts'), 'const  a=1\n');
	writeFileSync(join(dir, 'src/lib/b.ts'), 'const  b=1\n');
	writeFileSync(join(dir, '.formatignore'), 'src/lib/b.ts\n');
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(dir, 'src'),
		check: true,
		filter: create_empty_gro_config().search_filters,
		root: dir
	});
	expect(result.formatted).toEqual([join(dir, 'src/lib/a.ts')]);
});

test('format_directory matches a glob without `**` only at its depth', async () => {
	writeFileSync(join(root, 'src/a.ts'), 'const  a=1\n');
	writeFileSync(join(root, 'src/lib/b.ts'), 'const  b=1\n');
	const format = (patterns: Array<string>) =>
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns,
			root
		});
	expect((await format([join(root, 'src/*.ts')])).formatted).toEqual([join(root, 'src/a.ts')]);
	expect((await format([join(root, 'src/*/b.ts')])).formatted).toEqual([
		join(root, 'src/lib/b.ts')
	]);
	expect((await format([join(root, 'src/**/*.ts')])).formatted).toEqual([
		join(root, 'src/a.ts'),
		join(root, 'src/lib/b.ts')
	]);
});

test('a sweep skips symlinks and acts on regular files only', async () => {
	mkdirSync(join(root, 'src/lib/real'));
	writeFileSync(join(root, 'src/lib/real/real.ts'), 'const  r=1\n');
	writeFileSync(join(root, 'outside.ts'), 'const  o=1\n');
	symlinkSync('real/real.ts', join(root, 'src/lib/relative.ts'));
	symlinkSync(join(root, 'outside.ts'), join(root, 'src/lib/absolute.ts'));
	const format = (patterns?: Array<string>) =>
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src/lib'),
			patterns,
			root
		});
	const swept = await format();
	expect(swept.ok).toBe(true);
	expect(swept.formatted).toEqual([join(root, 'src/lib/real/real.ts')]);
	const globbed = await format([join(root, 'src/lib/*.ts')]);
	expect(globbed.formatted).toEqual([]);
	expect(lstatSync(join(root, 'src/lib/relative.ts')).isSymbolicLink()).toBe(true);
	expect(readFileSync(join(root, 'outside.ts'), 'utf8')).toBe('const  o=1\n');
});

test('a file named explicitly is followed through a symlink', async () => {
	writeFileSync(join(root, 'outside.ts'), 'const  o=1\n');
	symlinkSync(join(root, 'outside.ts'), join(root, 'src/lib/absolute.ts'));
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(root, 'src'),
		patterns: [join(root, 'src/lib/absolute.ts')],
		root
	});
	expect(result.formatted).toEqual([join(root, 'src/lib/absolute.ts')]);
	expect(readFileSync(join(root, 'outside.ts'), 'utf8')).toBe('const o = 1;\n');
	expect(lstatSync(join(root, 'src/lib/absolute.ts')).isSymbolicLink()).toBe(true);
});

test('a root file that is a symlink is skipped, never followed', async () => {
	writeFileSync(join(root, 'outside.ts'), 'const  o=1\n');
	writeFileSync(join(root, 'vite.config.ts'), 'const  v=1\n');
	symlinkSync(join(root, 'outside.ts'), join(root, 'gro.config.ts'));
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(root, 'src/'),
		root
	});
	expect(result.ok).toBe(true);
	expect(result.formatted).toContain(join(root, 'vite.config.ts'));
	expect(result.formatted).not.toContain(join(root, 'gro.config.ts'));
	expect(readFileSync(join(root, 'outside.ts'), 'utf8')).toBe('const  o=1\n');
	expect(lstatSync(join(root, 'gro.config.ts')).isSymbolicLink()).toBe(true);
});

test('an existing file is never a glob, even with glob syntax in its name', async () => {
	mkdirSync(join(root, 'src/routes/[slug]'), { recursive: true });
	mkdirSync(join(root, 'src/routes/s'), { recursive: true });
	writeFileSync(join(root, 'src/routes/[slug]/+page.ts'), 'const  p=1\n');
	// what `[slug]` would match as a character class
	writeFileSync(join(root, 'src/routes/s/+page.ts'), 'const  s=1\n');
	const format = (patterns: Array<string>) =>
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns,
			root
		});
	// as lint-staged passes them, absolute
	expect((await format([join(root, 'src/routes/[slug]/+page.ts')])).formatted).toEqual([
		join(root, 'src/routes/[slug]/+page.ts')
	]);
	// relative to the project of the `FsPaths`, the CLI's working directory
	const project_paths = await create_project_fs_paths(root);
	const format_in_project = (patterns: Array<string>) =>
		format_directory(project_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns,
			root
		});
	expect((await format_in_project(['src/routes/[slug]/+page.ts'])).formatted).toEqual([
		join(root, 'src/routes/[slug]/+page.ts')
	]);
	// a missing one is a glob
	expect((await format_in_project(['src/routes/[s]/+page.ts'])).formatted).toEqual([
		join(root, 'src/routes/s/+page.ts')
	]);
	// a missing path with no glob syntax names nothing, which fails the run
	await expect(format_in_project(['src/routes/missing.ts'])).rejects.toThrow(
		'no file to format matches `src/routes/missing.ts`'
	);
});

test("format_directory logs a file it can't read with the OS's detail", async () => {
	require_modes_bind();
	// unreadable, so `permission_denied`, the OS's text only in the cause
	writeFileSync(join(root, 'src/lib/locked.ts'), 'const  x=1\n');
	chmodSync(join(root, 'src/lib/locked.ts'), 0);
	const log = create_mock_logger();
	const result = await format_directory(fs_paths, {
		log,
		dir: join(root, 'src'),
		check: true,
		filter: create_empty_gro_config().search_filters,
		root
	});
	expect(result.ok).toBe(false);
	const logged = vi.mocked(log.error).mock.calls.flat().join('\n');
	expect(logged).toContain(
		`${join(root, 'src/lib/locked.ts')}: permission_denied: ${join(root, 'src/lib/locked.ts')} (EACCES`
	);
});

test('format_directory refuses a glob whose syntax it does not support, naming it', async () => {
	await expect(
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns: [join(root, 'src/+(lib|test)/*.ts')],
			root
		})
	).rejects.toThrow('uses an extended glob');
	await expect(
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns: ['src/@(lib|test)/*.ts'],
			root
		})
	).rejects.toThrow('the glob `src/@(lib|test)/*.ts`');
});

test('format_directory matches a wildcard case-sensitively', async () => {
	mkdirSync(join(root, 'src/Routes'), { recursive: true });
	writeFileSync(join(root, 'src/Routes/Page.ts'), 'const  p=1\n');
	const format = (patterns: Array<string>) =>
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns,
			root
		});
	expect((await format([join(root, 'src/Routes/P*.ts')])).formatted).toEqual([
		join(root, 'src/Routes/Page.ts')
	]);
	for (const pattern of [join(root, 'src/Routes/p*.ts'), join(root, 'src/Routes/*.TS')]) {
		await expect(format([pattern])).rejects.toThrow(`no file to format matches \`${pattern}\``);
	}
});

test('glob syntax in the directories before the first wildcard is never read as a glob', async () => {
	// the project's own path and a pattern's leading literal directories open through the fs
	for (const name of ['p${x}j', 'p}j', 'p{j', 'p{a,{b}}j', 'p[ab]j', 'p{a,b}j']) {
		const project = join(root, name);
		mkdirSync(join(project, 'src'), { recursive: true });
		writeFileSync(join(project, 'src/a.ts'), 'const  x=1\n');
		const result = await format_directory(await create_project_fs_paths(project), {
			log: create_mock_logger(),
			dir: join(project, 'src'),
			check: true,
			patterns: ['src/*.ts'],
			root: project
		});
		expect(result.formatted, name).toEqual([join(project, 'src/a.ts')]);
	}
});

test('a glob whose `..` climbs above the directory it searches from is refused, saying why', async () => {
	await expect(
		format_directory(await create_project_fs_paths(root), {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check: true,
			patterns: ['src/*/../../x/*.ts'],
			root
		})
	).rejects.toThrow('the glob `src/*/../../x/*.ts` climbs with `..` above `src`');
	// one that stays beneath it resolves and searches as written
	mkdirSync(join(root, 'src/lib2'), { recursive: true });
	writeFileSync(join(root, 'src/lib2/b.ts'), 'const  b=1\n');
	const beneath = await format_directory(await create_project_fs_paths(root), {
		log: create_mock_logger(),
		dir: join(root, 'src'),
		check: true,
		patterns: ['src/*/../lib2/*.ts'],
		root
	});
	expect(beneath.formatted).toEqual([join(root, 'src/lib2/b.ts')]);
});

describe('patterns that find no file to format', () => {
	const format = (patterns: Array<string> | undefined, check = true) =>
		format_directory(fs_paths, {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			check,
			patterns,
			root
		});
	const unformatted = 'const  x=1\n';

	test('fail the run naming each, a missing path, a glob matching none, a directory, and a file of another type, before formatting any', async () => {
		writeFileSync(join(root, 'src/lib/bad.ts'), unformatted);
		const patterns = [
			join(root, 'src/lib/bad.ts'),
			join(root, 'src/lib/typo.ts'),
			join(root, 'src/lib/*.tsx'),
			join(root, 'src/missing_dir/*.ts'),
			join(root, 'src/lib'),
			join(root, 'notes.md')
		];
		for (const check of [true, false]) {
			try {
				await format(patterns, check);
				expect.fail('expected a refusal');
			} catch (error) {
				expect(error).toBeInstanceOf(TaskError);
				const { message } = error as TaskError;
				expect(message).toContain(
					'no file to format matches ' +
						patterns
							.slice(1)
							.map((p) => '`' + p + '`')
							.join(', ') +
						':'
				);
				expect(message).not.toContain('bad.ts');
			}
			// written by neither mode
			expect(readFileSync(join(root, 'src/lib/bad.ts'), 'utf8')).toBe(unformatted);
		}
	});

	test('print the extensions gro formats, each found by name and by glob, and refuse others', async () => {
		const extensions = ['ts', 'mts', 'cts', 'js', 'mjs', 'cjs', 'svelte', 'css'];
		await expect(format([join(root, 'src/lib/typo.ts')])).rejects.toThrow(
			`no file to format matches \`${join(root, 'src/lib/typo.ts')}\`: ` +
				'a pattern names a file with an extension gro formats ' +
				'(`.ts`, `.mts`, `.cts`, `.js`, `.mjs`, `.cjs`, `.svelte`, `.css`) ' +
				"or is a glob matching one in a directory `search_filters` doesn't skip"
		);
		// the printed list is the matcher's: every extension it names is found, and no other
		for (const extension of extensions) {
			const path = join(root, `src/lib/empty.${extension}`);
			writeFileSync(path, '');
			const result = await format([path, join(root, `src/lib/*.${extension}`)]);
			expect(result).toEqual({ ok: true, formatted: [], errored: [] });
		}
		for (const extension of ['json', 'tsx', 'jsx', 'scss', 'svelte.bak', 'md']) {
			const path = join(root, `src/lib/empty.${extension}`);
			writeFileSync(path, '');
			await expect(format([path])).rejects.toThrow('no file to format matches');
			await expect(format([join(root, `src/lib/*.${extension}`)])).rejects.toThrow(
				'no file to format matches'
			);
		}
	});

	test('hint once at a quoted glob when any is a directory, and only then', async () => {
		const hint = '; to format a directory, pass a quoted glob of its files';
		const message = async (patterns: Array<string>): Promise<string> => {
			try {
				await format(patterns);
			} catch (error) {
				expect(error).toBeInstanceOf(TaskError);
				return (error as TaskError).message;
			}
			return expect.fail('expected a refusal');
		};
		for (const patterns of [
			[join(root, 'src/lib')],
			[join(root, 'src/lib/')],
			[join(root, 'src/lib'), join(root, 'src/test'), join(root, 'src/lib/typo.ts')],
			[join(root, 'src/lib/typo.ts'), join(root, 'src/test/fixtures')]
		]) {
			const printed = await message(patterns);
			expect(printed).toContain("doesn't skip" + hint);
			expect(printed.split(hint).length).toBe(2);
		}
		// a directory whose name, read as a glob, matches a file is found
		mkdirSync(join(root, 'src/lib/k*'));
		for (const patterns of [
			[join(root, 'src/lib/typo.ts')],
			[join(root, 'src/lib/k*'), join(root, 'src/lib/typo.ts')],
			[join(root, 'notes.md'), join(root, 'src/lib/*.tsx'), join(root, 'src/missing_dir')]
		]) {
			expect((await message(patterns)).endsWith("doesn't skip")).toBe(true);
		}
	});

	test("echo the first directory as a glob that finds its files from the same working directory, when it's one in bash and fish", async () => {
		const hint = '; to format a directory, pass a quoted glob of its files';
		for (const name of ['[slug]', '(app)', "it's", 'back\\slash', '-dash', 'bell\x07']) {
			mkdirSync(join(root, 'src/routes', name), { recursive: true });
			// so only the rules on the name keep it from an example
			writeFileSync(join(root, 'src/routes', name, 'page.ts'), unformatted);
		}
		writeFileSync(join(root, 'src/lib/sub.ts'), unformatted);
		mkdirSync(join(root, 'src/lib/sub'));
		writeFileSync(join(root, 'src/lib/sub/nested.ts'), unformatted);
		// a formattable file only beneath a subdirectory
		mkdirSync(join(root, 'src/deep/a/b'), { recursive: true });
		writeFileSync(join(root, 'src/deep/a/b/c.ts'), unformatted);
		// formattable files only where the search filters skip
		mkdirSync(join(root, 'node_modules/pkg'), { recursive: true });
		writeFileSync(join(root, 'node_modules/pkg/index.js'), unformatted);
		mkdirSync(join(root, '.git/hooks'), { recursive: true });
		writeFileSync(join(root, '.git/hooks/hook.js'), unformatted);
		// files of other types only, nested
		mkdirSync(join(root, 'src/docs/sub'), { recursive: true });
		writeFileSync(join(root, 'src/docs/a.md'), '# a\n');
		writeFileSync(join(root, 'src/docs/sub/b.json'), '{}\n');
		// a formattable file beside a chain of directories, each holding one
		let chain = 'src/wide';
		for (const segment of ['a', 'b', 'c', 'd', 'e']) {
			chain += '/' + segment;
			mkdirSync(join(root, chain), { recursive: true });
			writeFileSync(join(root, chain, 'f.ts'), unformatted);
		}
		writeFileSync(join(root, 'src/wide/top.ts'), unformatted);
		// the directories a run opens, so a search of the filesystem's root shows on any machine,
		// and those it lists, absolute
		const opened: Array<string> = [];
		const listed: Array<string> = [];
		const spy_list = (dir: FsDir): FsDir =>
			new Proxy(dir, {
				get: (target, key) => {
					if (key === 'list') {
						return (path?: string) => {
							listed.push(join(target.path, path ?? ''));
							return target.list(path);
						};
					}
					const value = Reflect.get(target, key);
					return typeof value === 'function' ? value.bind(target) : value;
				}
			});
		const run = async (cwd: string, patterns: Array<string>, format_root = root) => {
			const fs_paths = await create_project_fs_paths(join(root, cwd));
			return format_directory(
				{
					...fs_paths,
					open_dir_path: async (path) => {
						opened.push(path);
						const dir = await fs_paths.open_dir_path(path);
						return dir && spy_list(dir);
					}
				},
				{
					log: create_mock_logger(),
					dir: join(root, 'src'),
					check: true,
					filter: create_empty_gro_config().search_filters,
					patterns,
					root: format_root
				}
			);
		};
		const message = async (
			cwd: string,
			patterns: Array<string>,
			format_root = root
		): Promise<string> => {
			try {
				await run(cwd, patterns, format_root);
			} catch (error) {
				expect(error).toBeInstanceOf(TaskError);
				return (error as TaskError).message;
			}
			return expect.fail('expected a refusal');
		};
		const lib = [join(root, 'src/lib/sub.ts'), join(root, 'src/lib/sub/nested.ts')];
		// each glob, run from where it printed, finds the directory's files
		for (const [cwd, patterns, glob, found] of [
			['', ['src/lib'], 'src/lib/**', lib],
			['', ['src/lib/'], 'src/lib/**', lib],
			['', ['src/lib//'], 'src/lib/**', lib],
			['src', ['lib'], 'lib/**', lib],
			['src', ['lib/'], 'lib/**', lib],
			['src/lib', ['.'], './**', lib],
			['src/lib', ['./'], './**', lib],
			['src/lib/sub', ['..'], '../**', lib],
			['src/test', [join(root, 'src/lib')], join(root, 'src/lib/**'), lib],
			['', ['src/routes/[slug]', 'src/routes/(app)', 'src/lib', 'src/test'], 'src/lib/**', lib],
			['', ['src/lib/typo.ts', 'src/lib'], 'src/lib/**', lib],
			['', ['src/deep'], 'src/deep/**', [join(root, 'src/deep/a/b/c.ts')]],
			['src', ['deep/a'], 'deep/a/**', [join(root, 'src/deep/a/b/c.ts')]],
			// the first directory whose glob finds a file, past those that find none
			[
				'',
				['node_modules', '.git', 'src/docs', 'src/routes/(app)', 'src/deep'],
				'src/deep/**',
				[join(root, 'src/deep/a/b/c.ts')]
			]
		] as const) {
			const printed = await message(cwd, [...patterns]);
			expect(printed.endsWith(`doesn't skip${hint}, like \`'${glob}'\``)).toBe(true);
			expect((await run(cwd, [glob])).formatted).toEqual(found);
		}
		// the search for an example stops at its first file: once the top's file is found,
		// no directory the top's listing held is entered, while the glob's own search is whole
		listed.length = 0;
		expect((await message('', ['src/wide'])).endsWith(`, like \`'src/wide/**'\``)).toBe(true);
		const wide = join(root, 'src/wide');
		expect(listed.filter((path) => path.startsWith(wide)).length).toBeLessThanOrEqual(2);
		listed.length = 0;
		expect((await run('', ['src/wide/**'])).formatted).toHaveLength(6);
		expect(listed.filter((path) => path.startsWith(wide)).length).toBe(6);
		// a directory the glob, the shell, or the terminal would read otherwise gets no example,
		// as does one whose glob would find no file to format
		const past_root = Array(join(root, 'src/lib').split('/').length + 1)
			.fill('..')
			.join('/');
		for (const [cwd, patterns] of [
			['', ['src/routes/[slug]']],
			['src/routes', ['[slug]']],
			['src/routes', ['(app)']],
			['', ["src/routes/it's"]],
			['', ['src/routes/back\\slash']],
			['src/routes', ['-dash']],
			['', ['src/routes/bell\x07']],
			['', ['src/routes/[slug]', 'src/routes/(app)', 'src/lib/typo.ts']],
			// the working directory, which the glob would make `'/**'`, and the filesystem's root
			['', ['']],
			['src/lib', ['']],
			['', ['/']],
			['', ['//']],
			// names resolving to the filesystem's root, which the hint never searches
			['', ['/.']],
			['', ['/..']],
			['', ['//.']],
			['', ['/tmp/..']],
			['src/lib', [past_root]],
			['src/lib', [past_root + '/']],
			['', ['node_modules']],
			['', ['node_modules/pkg']],
			['', ['.git']],
			['', ['src/docs']],
			['src', ['docs/']],
			['', ['node_modules', '.git', 'src/docs', 'src/lib/typo.ts']]
		] as const) {
			opened.length = 0;
			expect((await message(cwd, [...patterns])).endsWith("doesn't skip" + hint)).toBe(true);
			expect(opened).not.toContain('/');
		}
		// a name reaching the filesystem's root from the working directory, which the search
		// resolves it against, opens no directory for an example, whatever the root option is
		const to_root = Array(root.split('/').length - 1)
			.fill('..')
			.join('/');
		for (const format_root of [root, join(root, 'src/lib')]) {
			opened.length = 0;
			const printed = await message('', [to_root], format_root);
			expect(printed.endsWith("doesn't skip" + hint)).toBe(true);
			expect(opened).toEqual([]);
		}
		// what a glob of these finds, run as the hint would print it: none, by the search filters
		// or the file types, while the files are there
		for (const [cwd, glob] of [
			['', 'node_modules/**'],
			['', '.git/**'],
			['', 'src/docs/**']
		] as const) {
			await expect(run(cwd, [glob])).rejects.toThrow('no file to format matches');
		}
	});

	test('give no example when searching for one fails, still refusing the pattern', async () => {
		require_modes_bind();
		const hint = '; to format a directory, pass a quoted glob of its files';
		mkdirSync(join(root, 'src/held/locked'), { recursive: true });
		writeFileSync(join(root, 'src/held/locked/a.ts'), unformatted);
		chmodSync(join(root, 'src/held/locked'), 0);
		try {
			const run = () =>
				format_directory(fs_paths, {
					log: create_mock_logger(),
					dir: join(root, 'src'),
					check: true,
					patterns: [join(root, 'src/held')],
					root
				});
			const error = await run().then(
				() => expect.fail('expected a refusal'),
				(e: unknown) => e
			);
			expect(error).toBeInstanceOf(TaskError);
			expect((error as TaskError).message.endsWith("doesn't skip" + hint)).toBe(true);
			// the glob it would echo fails the same search on the listing
			await expect(
				format_directory(fs_paths, {
					log: create_mock_logger(),
					dir: join(root, 'src'),
					check: true,
					patterns: [join(root, 'src/held/**')],
					root
				})
			).rejects.toThrow(
				'cannot read ./src/held/locked to find the files to format: permission_denied'
			);
		} finally {
			chmodSync(join(root, 'src/held/locked'), 0o755);
		}
	});

	test("name a pattern's control characters escaped", async () => {
		await expect(format([join(root, 'src/\x1b[2Jtypo.ts')])).rejects.toThrow(
			'src/\\u{1b}[2Jtypo.ts`'
		);
	});

	test('count a file the ignore file skips as found', async () => {
		writeFileSync(join(root, '.formatignore'), 'keep.ts\n');
		writeFileSync(join(root, 'src/lib/keep.ts'), unformatted);
		const result = await format([join(root, 'src/lib/keep.ts'), join(root, 'src/lib/k*.ts')]);
		expect(result).toEqual({ ok: true, formatted: [], errored: [] });
	});

	test('never come from the default sweep, in a project lacking `src/` and every root file', async () => {
		const empty = mkdtempSync(join(tmpdir(), 'gro-format-empty-'));
		try {
			// what `gro format` and `gro check` pass with no patterns named
			for (const patterns of [undefined, []]) {
				for (const check of [true, false]) {
					const result = await format_directory(fs_paths, {
						log: create_mock_logger(),
						dir: join(empty, 'src/'),
						check,
						patterns,
						root: empty
					});
					expect(result).toEqual({ ok: true, formatted: [], errored: [] });
				}
			}
		} finally {
			rmSync(empty, { recursive: true, force: true });
		}
	});
});

describe('a path format_directory cannot read', () => {
	const unformatted = 'const  x=1\n';
	// the path printed relative to the root, as `print_path` prints it
	const refusal = (path: string, syscall: string) =>
		`cannot read ${path[0] === '.' ? path : './' + path} to find the files to format: ` +
		`permission_denied (EACCES: permission denied, ${syscall} '${join(root, path)}')`;
	// unformatted beside the unreadable directory, so a run that wrote before refusing shows it
	const format = async (patterns?: Array<string>) =>
		format_directory(await create_project_fs_paths(root), {
			log: create_mock_logger(),
			dir: join(root, 'src'),
			filter: create_empty_gro_config().search_filters,
			patterns,
			root
		});
	const refused = async (patterns?: Array<string>): Promise<string> => {
		const error = await format(patterns).then(
			() => expect.fail('expected a refusal'),
			(e: unknown) => e
		);
		expect(error).toBeInstanceOf(TaskError);
		expect(readFileSync(join(root, 'src/lib/fix.ts'), 'utf8')).toBe(unformatted);
		return (error as TaskError).message;
	};
	const with_mode_0 = async (path: string, fn: () => Promise<void>): Promise<void> => {
		chmodSync(join(root, path), 0);
		try {
			await fn();
		} finally {
			chmodSync(join(root, path), 0o755);
		}
	};

	beforeEach(() => {
		mkdirSync(join(root, 'src/locked'));
		writeFileSync(join(root, 'src/locked/a.ts'), unformatted);
		writeFileSync(join(root, 'src/lib/fix.ts'), unformatted);
	});

	test('refuses naming the directory, a default sweep or a glob reaching it, before formatting any', async () => {
		require_modes_bind();
		await with_mode_0('src/locked', async () => {
			for (const patterns of [
				undefined,
				['src/**'],
				['src/*/*.ts'],
				['src/locked/**'],
				['src/locked/*.ts'],
				['src/lib/fix.ts', 'src/locked/**']
			]) {
				expect(await refused(patterns)).toBe(refusal('src/locked', 'opendir'));
			}
		});
	});

	test('refuses naming a file beneath it, which it cannot open', async () => {
		require_modes_bind();
		await with_mode_0('src/locked', async () => {
			expect(await refused(['src/locked/a.ts'])).toBe(refusal('src/locked/a.ts', 'realpath'));
		});
	});

	test('refuses naming a file a glob names through a symlink it cannot search', async () => {
		require_modes_bind();
		// the search skips the symlink, so a sibling the glob reads would match in its place
		mkdirSync(join(root, 'held'));
		writeFileSync(join(root, 'held/a.ts'), unformatted);
		symlinkSync('../held', join(root, 'src/[x]'));
		mkdirSync(join(root, 'src/x'));
		writeFileSync(join(root, 'src/x/a.ts'), 'const x = 1;\n');
		await with_mode_0('held', async () => {
			expect(await refused(['src/[x]/a.ts'])).toBe(refusal('src/[x]/a.ts', 'realpath'));
		});
	});

	test('refuses naming an ignore file it cannot read', async () => {
		require_modes_bind();
		writeFileSync(join(root, '.formatignore'), 'locked/\n');
		await with_mode_0('.formatignore', async () => {
			expect(await refused()).toBe(refusal('.formatignore', 'open'));
		});
	});

	test('formats around a directory the search filters skip, never listing it', async () => {
		require_modes_bind();
		mkdirSync(join(root, 'src/.held'));
		await with_mode_0('src/.held', async () => {
			const result = await format();
			expect(result.ok).toBe(true);
			expect(result.formatted).toContain(join(root, 'src/lib/fix.ts'));
			expect(result.formatted).toContain(join(root, 'src/locked/a.ts'));
		});
	});
});

test('format_directory lists the formatted and the errored files in one order, by code unit', async () => {
	for (const name of ['B', 'a']) {
		writeFileSync(join(root, `src/lib/${name}_bad.ts`), 'const  x=1\n');
		writeFileSync(join(root, `src/lib/${name}_broken.ts`), 'const = ;\n');
	}
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(root, 'src'),
		check: true,
		patterns: [join(root, 'src/lib/*_b*.ts')],
		root
	});
	// `localeCompare` would put `a` first
	expect(result.formatted).toEqual([
		join(root, 'src/lib/B_bad.ts'),
		join(root, 'src/lib/a_bad.ts')
	]);
	expect(result.errored.map((e) => e.id)).toEqual([
		join(root, 'src/lib/B_broken.ts'),
		join(root, 'src/lib/a_broken.ts')
	]);
});

test("format_directory prints a file's control characters escaped, unformatted or errored", async () => {
	writeFileSync(join(root, 'src/lib/a\x1b[2Jbad.ts'), 'const  x=1\n');
	writeFileSync(join(root, 'src/lib/a\x1b[2Jbroken.ts'), 'const = ;\n');
	const log = create_mock_logger();
	await format_directory(fs_paths, { log, dir: join(root, 'src'), check: true, root });
	const printed = vi
		.mocked(log.error)
		.mock.calls.flat()
		.map((arg) => String(arg));
	expect(printed.some((line) => line.includes('a\\u{1b}[2Jbad.ts'))).toBe(true);
	expect(printed.some((line) => line.includes('a\\u{1b}[2Jbroken.ts:'))).toBe(true);
	expect(printed.some((line) => line.includes('\x1b[2J'))).toBe(false);
});

test('format_directory reports a file that is not UTF-8, writing nothing', async () => {
	writeFileSync(join(root, '.formatignore'), 'fixtures/\n');
	const path = join(root, 'src/lib/latin1.ts');
	// `e9` is Latin-1's e with an acute accent, a malformed sequence in UTF-8
	const contents = Buffer.concat([Buffer.from("const  a = 'caf"), Buffer.from([0xe9, 0x27, 0x0a])]);
	writeFileSync(path, contents);
	const log = create_mock_logger();
	const result = await format_directory(fs_paths, { log, dir: join(root, 'src'), root });
	expect(result.ok).toBe(false);
	expect(result.formatted).toEqual([]);
	expect(result.errored.map((e) => e.id)).toEqual([path]);
	expect(vi.mocked(log.error).mock.calls.flat().join('\n')).toContain(`${path}: not valid UTF-8`);
	expect(readFileSync(path).equals(contents)).toBe(true);
});

test('format_directory drops a leading byte-order mark', async () => {
	writeFileSync(join(root, '.formatignore'), 'fixtures/\n');
	const path = join(root, 'src/lib/bom.ts');
	writeFileSync(path, '\ufeffconst b = 1;\n');
	const result = await format_directory(fs_paths, {
		log: create_mock_logger(),
		dir: join(root, 'src'),
		root
	});
	expect(result.formatted).toEqual([path]);
	expect(readFileSync(path, 'utf8')).toBe('const b = 1;\n');
});

test("format_directory adds the root files for the root's `src/`, however it and the root are spelled", async () => {
	writeFileSync(join(root, 'gro.config.ts'), 'const  c=1\n');
	writeFileSync(join(root, 'vite.config.ts'), 'const  v=1\n');
	writeFileSync(join(root, '.formatignore'), 'fixtures/\nvite.config.ts\n');
	const project_fs_paths = await create_project_fs_paths(root);
	for (const project_root of [undefined, root, root + '/', '.']) {
		for (const dir of [join(root, 'src'), join(root, 'src/'), 'src', 'src/', './src']) {
			const result = await format_directory(project_fs_paths, {
				log: create_mock_logger(),
				dir,
				check: true,
				root: project_root
			});
			expect(result.formatted, `${dir} from ${project_root}`).toEqual([
				join(root, 'gro.config.ts')
			]);
		}
	}
	const lib = await format_directory(project_fs_paths, {
		log: create_mock_logger(),
		dir: 'src/lib',
		check: true
	});
	expect(lib.formatted).toEqual([]);
});
