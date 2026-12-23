import { describe, test, assert, beforeEach, afterEach } from 'vitest';
import { execFileSync } from 'node:child_process';
import {
	chmodSync,
	existsSync,
	lstatSync,
	mkdirSync,
	readdirSync,
	readFileSync,
	readlinkSync,
	statSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { join } from 'node:path';

import type { FsDir } from '#lib/fs.ts';
import { format_error_detail } from '#lib/error_detail.ts';
import {
	assert_fs_error_rejects,
	create_fs_sandbox,
	remove_fs_sandbox,
	type FsSandbox
} from './fs_test_helpers.ts';

let sandbox: FsSandbox;
let dir: FsDir;

beforeEach(async () => {
	sandbox = await create_fs_sandbox();
	dir = sandbox.dir;
});

afterEach(() => {
	remove_fs_sandbox(sandbox);
});

const at = (path: string): string => join(sandbox.root, path);

describe('copy with recursive', () => {
	test('writes a file over a file in place, so a holder of the file sees it', async () => {
		writeFileSync(at('a.txt'), 'new');
		writeFileSync(at('b.txt'), 'old');
		const ino = statSync(at('b.txt')).ino;
		await using held = await dir.open_read('b.txt');
		await dir.copy('a.txt', 'b.txt', { recursive: true });
		assert.strictEqual(statSync(at('b.txt')).ino, ino);
		assert.strictEqual(new TextDecoder().decode(await held.read_all()), 'new');
	});

	test('writes a file where a dangling symlink at `to` leads, as without recursive', async () => {
		writeFileSync(at('a.txt'), 'a');
		symlinkSync('made.txt', at('dangling'));
		await dir.copy('a.txt', 'dangling', { recursive: true });
		assert.strictEqual(readlinkSync(at('dangling')), 'made.txt');
		assert.strictEqual(readFileSync(at('made.txt'), 'utf8'), 'a');
		// a directory is made at `to`, where the link is
		mkdirSync(at('tree'));
		symlinkSync('nowhere', at('dangling2'));
		await assert_fs_error_rejects(
			dir.copy('tree', 'dangling2', { recursive: true }),
			'already_exists'
		);
		assert.strictEqual(readlinkSync(at('dangling2')), 'nowhere');
		assert.deepEqual(readdirSync(sandbox.root).sort(), [
			'a.txt',
			'dangling',
			'dangling2',
			'made.txt',
			'tree'
		]);
	});

	test('copies a dangling symlink as the link, over a symlink, never through one', async () => {
		symlinkSync('nowhere', at('dangling'));
		mkdirSync(at('real'));
		symlinkSync('real', at('link'));
		symlinkSync(sandbox.outside, at('out'));
		await dir.copy('dangling', 'link', { recursive: true });
		await dir.copy('dangling', 'out', { recursive: true });
		await dir.copy('dangling', 'new', { recursive: true });
		for (const name of ['link', 'out', 'new'])
			assert.strictEqual(readlinkSync(at(name)), 'nowhere');
		assert.deepEqual(readdirSync(at('real')), []);
		assert.deepEqual(readdirSync(sandbox.outside), ['secret.txt']);
		writeFileSync(at('f.txt'), 'f');
		await assert_fs_error_rejects(
			dir.copy('dangling', 'f.txt', { recursive: true }),
			'already_exists'
		);
		await assert_fs_error_rejects(dir.copy('dangling', 'real', { recursive: true }), 'io_error');
		// a name a `/` follows is a directory's, so a file there is no directory
		await assert_fs_error_rejects(
			dir.copy('dangling', 'f.txt/', { recursive: true }),
			'not_a_directory'
		);
		// the parents made for it are directories, a file on the way refused, nothing made
		await assert_fs_error_rejects(
			dir.copy('dangling', 'f.txt/x', { recursive: true }),
			'not_a_directory'
		);
		await dir.copy('dangling', 'made/deep/link', { recursive: true });
		assert.strictEqual(readlinkSync(at('made/deep/link')), 'nowhere');
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'f');
	});

	test('copies a tree entry by entry into a directory there', async () => {
		mkdirSync(at('src/sub'), { recursive: true });
		writeFileSync(at('src/a.txt'), 'a');
		writeFileSync(at('src/sub/b.txt'), 'b');
		symlinkSync('a.txt', at('src/link'));
		symlinkSync('../outside', at('src/climbs'));
		mkdirSync(at('dst/sub'), { recursive: true });
		writeFileSync(at('dst/a.txt'), 'old');
		writeFileSync(at('dst/kept.txt'), 'kept');
		symlinkSync('elsewhere', at('dst/link'));
		await using held = await dir.open_read('dst/a.txt');
		await dir.copy('src', 'dst', { recursive: true });
		assert.strictEqual(readFileSync(at('dst/a.txt'), 'utf8'), 'a');
		// a file beneath is made anew, never written in place, so the file held is the old one
		assert.strictEqual(new TextDecoder().decode(await held.read_all()), 'old');
		assert.strictEqual((await held.stat()).nlink, 0);
		assert.strictEqual(readFileSync(at('dst/sub/b.txt'), 'utf8'), 'b');
		assert.strictEqual(readFileSync(at('dst/kept.txt'), 'utf8'), 'kept');
		assert.strictEqual(readlinkSync(at('dst/link')), 'a.txt');
		// a symlink's target is stored as it is, never followed
		assert.strictEqual(readlinkSync(at('dst/climbs')), '../outside');
		// the missing parents of `to` are made, for a tree and a file alike
		await dir.copy('src', 'p/q/tree', { recursive: true });
		await dir.copy('src/a.txt', 'r/s/a.txt', { recursive: true });
		assert.strictEqual(readFileSync(at('p/q/tree/sub/b.txt'), 'utf8'), 'b');
		assert.strictEqual(readFileSync(at('r/s/a.txt'), 'utf8'), 'a');
	});

	test("refuses an entry over what it can't replace, partway", async () => {
		mkdirSync(at('src/d'), { recursive: true });
		symlinkSync('x', at('src/link'));
		mkdirSync(at('dst'));
		writeFileSync(at('dst/link'), 'file');
		await assert_fs_error_rejects(dir.copy('src', 'dst', { recursive: true }), 'already_exists');
		assert.strictEqual(readFileSync(at('dst/link'), 'utf8'), 'file');
		mkdirSync(at('src2'));
		writeFileSync(at('src2/e'), 'e');
		mkdirSync(at('dst2/e'), { recursive: true });
		await assert_fs_error_rejects(dir.copy('src2', 'dst2', { recursive: true }), 'io_error');
		mkdirSync(at('src3/e'), { recursive: true });
		mkdirSync(at('dst3'));
		writeFileSync(at('dst3/e'), 'e');
		await assert_fs_error_rejects(dir.copy('src3', 'dst3', { recursive: true }), 'io_error');
		assert.strictEqual(readFileSync(at('dst3/e'), 'utf8'), 'e');
	});

	test("gives what it makes its source's bits, less setuid, setgid, and sticky", async () => {
		mkdirSync(at('src/sub'), { recursive: true });
		// empty, so the kernel clears no bit by a write, whoever runs the test
		writeFileSync(at('src/suid'), '');
		writeFileSync(at('src/sub/sticky'), 'f');
		writeFileSync(at('src/sub/suid'), '');
		chmodSync(at('src/suid'), 0o4755);
		chmodSync(at('src/sub/sticky'), 0o1644);
		chmodSync(at('src/sub/suid'), 0o4755);
		chmodSync(at('src/sub'), 0o1750);
		chmodSync(at('src'), 0o750);
		await dir.copy('src', 'dst', { recursive: true });
		const mode = (path: string): number => lstatSync(at(path)).mode & 0o7777;
		assert.strictEqual(mode('dst'), 0o750);
		assert.strictEqual(mode('dst/sub'), 0o750);
		assert.strictEqual(mode('dst/suid'), 0o755);
		assert.strictEqual(mode('dst/sub/sticky'), 0o644);
		assert.strictEqual(mode('dst/sub/suid'), 0o755);
		// a file at the top, made or written over
		writeFileSync(at('over'), 'old');
		for (const [from, to] of [
			['src/suid', 'top'],
			['src/sub/sticky', 'over']
		] as const) {
			await dir.copy(from, to, { recursive: true });
			assert.strictEqual(mode(to), mode(from) & 0o777, `${from} -> ${to}`);
		}
		// a directory merged into keeps its own
		mkdirSync(at('kept'));
		chmodSync(at('kept'), 0o755);
		await dir.copy('src', 'kept', { recursive: true });
		assert.strictEqual(mode('kept'), 0o755);
		assert.strictEqual(mode('kept/sub'), 0o750);
	});

	test("keeps a private directory's copy private while its entries are copied", async () => {
		const entries = 50;
		mkdirSync(at('src/sub'), { recursive: true });
		for (let i = 0; i < entries; i++) writeFileSync(at(`src/sub/${i}`), 'x');
		chmodSync(at('src/sub'), 0o500);
		chmodSync(at('src'), 0o700);
		const run = { done: false };
		const copied = dir.copy('src', 'dst', { recursive: true }).finally(() => {
			run.done = true;
		});
		const seen: Set<string> = new Set();
		while (!run.done) {
			for (const path of ['dst', 'dst/sub']) {
				if (existsSync(at(path)) && readdirSync(at(path)).length < entries) {
					seen.add(`${path} ${(statSync(at(path)).mode & 0o777).toString(8)}`);
				}
			}
			await new Promise((resolve) => setImmediate(resolve));
		}
		await copied;
		const ended = statSync(at('dst/sub')).mode & 0o777;
		// writable again, for the sandbox's removal
		for (const path of ['src/sub', 'dst/sub']) chmodSync(at(path), 0o700);
		// the owner's bits, which the copy needs to add the entries, and no one else's
		assert.deepEqual([...seen].sort(), ['dst 700', 'dst/sub 700']);
		assert.strictEqual(ended, 0o500);
	});

	test("leaves a private directory's copy private when an entry fails", async () => {
		mkdirSync(at('src/sub'), { recursive: true });
		execFileSync('mkfifo', [at('src/sub/fifo')]);
		chmodSync(at('src/sub'), 0o700);
		chmodSync(at('src'), 0o700);
		await assert_fs_error_rejects(dir.copy('src', 'dst', { recursive: true }), 'io_error');
		for (const path of ['dst', 'dst/sub']) {
			assert.strictEqual(statSync(at(path)).mode & 0o777, 0o700, path);
		}
	});

	test('refuses a FIFO at either end, never waiting on it', async () => {
		writeFileSync(at('f.txt'), 'f');
		execFileSync('mkfifo', [at('fifo')]);
		symlinkSync('fifo', at('to_fifo'));
		mkdirSync(at('tree'));
		execFileSync('mkfifo', [at('tree/fifo')]);
		for (const to of ['fifo', 'to_fifo']) {
			await assert_fs_error_rejects(dir.copy('f.txt', to, { recursive: true }), 'io_error');
			await assert_fs_error_rejects(dir.copy(to, 'x', { recursive: true }), 'io_error');
		}
		// inside a tree, as an entry of no kind it copies
		await assert_fs_error_rejects(dir.copy('tree', 'tree2', { recursive: true }), 'io_error');
		assert.isTrue(lstatSync(at('fifo')).isFIFO());
		assert.isFalse(existsSync(at('x')));
	});

	test('refuses a tree into itself, an entry onto itself, and a directory over a file', async () => {
		mkdirSync(at('src/sub'), { recursive: true });
		writeFileSync(at('f.txt'), 'f');
		symlinkSync('src', at('src_link'));
		const into = await assert_fs_error_rejects(
			dir.copy('src', 'src/sub/copy', { recursive: true }),
			'io_error'
		);
		// refused before anything's made, never a copy that runs until its path is too long
		assert.include(format_error_detail(into), 'into itself');
		await assert_fs_error_rejects(dir.copy('src', 'src', { recursive: true }), 'io_error');
		await assert_fs_error_rejects(dir.copy('src_link', 'src', { recursive: true }), 'io_error');
		await assert_fs_error_rejects(dir.copy('f.txt', 'f.txt', { recursive: true }), 'io_error');
		await assert_fs_error_rejects(dir.copy('src', 'f.txt', { recursive: true }), 'io_error');
		await assert_fs_error_rejects(dir.copy('f.txt', 'src', { recursive: true }), 'io_error');
		assert.deepEqual(readdirSync(at('src')), ['sub']);
		assert.deepEqual(readdirSync(at('src/sub')), []);
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'f');
	});

	test('copies a name that is not UTF-8 as its bytes', async () => {
		mkdirSync(at('src'));
		const name = Buffer.from([0xff]);
		writeFileSync(Buffer.concat([Buffer.from(at('src') + '/'), name]), 'x');
		await dir.copy('src', 'dst', { recursive: true });
		const names = readdirSync(at('dst'), { encoding: 'buffer' });
		assert.deepEqual(names, [name]);
	});
});
