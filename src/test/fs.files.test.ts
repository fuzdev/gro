import { describe, test, assert, beforeEach, afterEach } from 'vitest';
import {
	linkSync,
	mkdirSync,
	readFileSync,
	renameSync,
	statSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

import type { FsDir } from '#lib/fs.ts';
import {
	assert_fs_error_rejects,
	create_fs_sandbox,
	remove_fs_sandbox,
	type FsSandbox
} from './fs_test_helpers.ts';
import { assert_rejects_type } from './test_helpers.ts';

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

describe('open_read', () => {
	test('reads a file in steps from where it is, then the rest', async () => {
		writeFileSync(at('f.txt'), '0123456789');
		await using file = await dir.open_read('f.txt');
		assert.strictEqual(file.path, at('f.txt'));
		const buffer = new Uint8Array(4);
		assert.strictEqual(await file.read(buffer), 4);
		assert.deepEqual(Array.from(buffer), [48, 49, 50, 51]);
		assert.strictEqual(await file.read(new Uint8Array(0)), 0);
		const rest = await file.read_all();
		assert.strictEqual(new TextDecoder().decode(rest), '456789');
		assert.strictEqual(rest.byteOffset, 0);
		assert.strictEqual(rest.byteLength, rest.buffer.byteLength);
		assert.strictEqual(await file.read(buffer), 0);
		assert.strictEqual((await file.read_all()).byteLength, 0);
	});

	test('read fills a view at its offset', async () => {
		writeFileSync(at('f.txt'), 'ab');
		await using file = await dir.open_read('f.txt');
		const backing = new Uint8Array(6);
		assert.strictEqual(await file.read(backing.subarray(2, 4)), 2);
		assert.deepEqual(Array.from(backing), [0, 0, 97, 98, 0, 0]);
	});

	test('read_all holds a read within max_bytes, by the size first', async () => {
		writeFileSync(at('f.txt'), '0123456789');
		{
			await using file = await dir.open_read('f.txt');
			assert.strictEqual((await file.read_all({ max_bytes: 10 })).byteLength, 10);
		}
		{
			await using file = await dir.open_read('f.txt');
			await assert_fs_error_rejects(file.read_all({ max_bytes: 9 }), 'io_error');
			// refused by the size it reports, before a byte is read
			assert.strictEqual(new TextDecoder().decode(await file.read_all()), '0123456789');
		}
		{
			await using file = await dir.open_read('f.txt');
			await file.read(new Uint8Array(3));
			assert.strictEqual((await file.read_all({ max_bytes: 7 })).byteLength, 7);
		}
		await using file = await dir.open_read('f.txt');
		for (const max of [-1, 1.5, 2 ** 31, '4', null, Number.NaN]) {
			await assert_rejects_type(() => file.read_all({ max_bytes: max as any }), String(max));
		}
	});

	test('stat reports the file opened, wherever its name went', async () => {
		writeFileSync(at('f.txt'), 'abc');
		await using file = await dir.open_read('f.txt');
		renameSync(at('f.txt'), at('g.txt'));
		writeFileSync(at('f.txt'), 'other contents');
		linkSync(at('g.txt'), at('h.txt'));
		const info = await file.stat();
		assert.strictEqual(info.kind, 'file');
		assert.strictEqual(info.size, 3);
		assert.strictEqual(info.nlink, 2);
		assert.strictEqual(new TextDecoder().decode(await file.read_all()), 'abc');
	});

	test('refuses what is not a regular file, and a final symlink with follow: false', async () => {
		mkdirSync(at('d'));
		writeFileSync(at('f.txt'), 'f');
		symlinkSync('f.txt', at('link'));
		await assert_fs_error_rejects(dir.open_read('d'), 'is_a_directory');
		await assert_fs_error_rejects(dir.open_read('missing'), 'not_found');
		await assert_fs_error_rejects(dir.open_read('f.txt/x'), 'not_a_directory');
		await assert_fs_error_rejects(dir.open_read('../outside/secret.txt'), 'outside_root');
		await assert_fs_error_rejects(dir.open_read('link', { follow: false }), 'io_error');
		await using followed = await dir.open_read('link');
		assert.strictEqual(new TextDecoder().decode(await followed.read_all()), 'f');
		execFileSync('mkfifo', [at('fifo')]);
		await assert_fs_error_rejects(dir.open_read('fifo'), 'io_error');
	});

	test("read refuses a buffer it can't fill", async () => {
		writeFileSync(at('f.txt'), 'f');
		await using file = await dir.open_read('f.txt');
		const detached = new Uint8Array(4);
		structuredClone(detached.buffer, { transfer: [detached.buffer] });
		const resizable = new ArrayBuffer(4, { maxByteLength: 8 });
		for (const [label, buffer] of Object.entries({
			detached,
			shared: new Uint8Array(new SharedArrayBuffer(4)),
			resizable: new Uint8Array(resizable),
			uint16: new Uint16Array(2),
			data_view: new DataView(new ArrayBuffer(4)),
			array: [0, 0],
			null: null
		})) {
			await assert_rejects_type(() => file.read(buffer as any), label);
		}
		assert.strictEqual(await file.read(new Uint8Array(4)), 1);
	});
});

describe('open_write', () => {
	test('makes a file, or empties one there, with the mode asked for', async () => {
		{
			await using file = await dir.open_write('new.txt', { mode: 0o600 });
			assert.strictEqual(file.path, at('new.txt'));
			await file.write('ab');
			await file.write(new Uint8Array([99]));
			await file.sync();
			assert.strictEqual((await file.stat()).size, 3);
		}
		assert.strictEqual(readFileSync(at('new.txt'), 'utf8'), 'abc');
		assert.strictEqual(statSync(at('new.txt')).mode & 0o777, 0o600);
		{
			await using file = await dir.open_write('new.txt', { mode: 0o644 });
			await file.write('x');
		}
		assert.strictEqual(readFileSync(at('new.txt'), 'utf8'), 'x');
		assert.strictEqual(statSync(at('new.txt')).mode & 0o777, 0o600);
	});

	test('append keeps what a file holds, each write at its end', async () => {
		writeFileSync(at('log.txt'), 'a\n');
		for (const line of ['b\n', 'c\n']) {
			await using file = await dir.open_write('log.txt', { append: true });
			await file.write(line);
		}
		assert.strictEqual(readFileSync(at('log.txt'), 'utf8'), 'a\nb\nc\n');
		await using made = await dir.open_write('made.txt', { append: true, mode: 0o600 });
		await made.write('m');
		assert.strictEqual(readFileSync(at('made.txt'), 'utf8'), 'm');
	});

	test('create: false opens only a file there, create: new only makes one', async () => {
		writeFileSync(at('f.txt'), 'kept');
		symlinkSync('missing.txt', at('dangling'));
		await assert_fs_error_rejects(dir.open_write('missing', { create: false }), 'not_found');
		for (const path of ['f.txt', 'dangling']) {
			await assert_fs_error_rejects(dir.open_write(path, { create: 'new' }), 'already_exists');
		}
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'kept');
		{
			await using file = await dir.open_write('f.txt', { create: false, append: true });
			await file.write('+');
		}
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'kept+');
		{
			await using file = await dir.open_write('n.txt', { create: 'new' });
			await file.write('n');
		}
		assert.strictEqual(readFileSync(at('n.txt'), 'utf8'), 'n');
		for (const create of ['yes', 0, 1, null, 'NEW']) {
			await assert_rejects_type(
				() => dir.open_write('x', { create: create as any }),
				String(create)
			);
		}
		for (const mode of [-1, 0o10000, 1.5, '644']) {
			await assert_rejects_type(() => dir.open_write('x', { mode: mode as any }), String(mode));
		}
	});

	test('follows a final symlink beneath unless follow: false', async () => {
		writeFileSync(at('f.txt'), 'old');
		symlinkSync('f.txt', at('link'));
		symlinkSync(join(sandbox.outside, 'secret.txt'), at('out'));
		{
			await using file = await dir.open_write('link');
			await file.write('new');
		}
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'new');
		await assert_fs_error_rejects(dir.open_write('link', { follow: false }), 'io_error');
		await assert_fs_error_rejects(dir.open_write('out'), 'outside_root');
		assert.strictEqual(readFileSync(join(sandbox.outside, 'secret.txt'), 'utf8'), 'secret');
		mkdirSync(at('d'));
		await assert_fs_error_rejects(dir.open_write('d'), 'is_a_directory');
	});

	test("write refuses what it can't write", async () => {
		await using file = await dir.open_write('f.txt');
		const detached = new Uint8Array(4);
		structuredClone(detached.buffer, { transfer: [detached.buffer] });
		for (const [label, data] of Object.entries({
			detached,
			uint16: new Uint16Array(1),
			number: 1,
			null: null
		})) {
			await assert_rejects_type(() => file.write(data as any), label);
		}
	});
});

describe('a file handle', () => {
	test('closes once, every method but close io_error after', async () => {
		writeFileSync(at('f.txt'), 'f');
		const read = await dir.open_read('f.txt');
		const written = await dir.open_write('g.txt');
		await read.close();
		await read.close();
		await written[Symbol.asyncDispose]();
		await written.close();
		await assert_fs_error_rejects(read.read(new Uint8Array(1)), 'io_error');
		await assert_fs_error_rejects(read.read_all(), 'io_error');
		await assert_fs_error_rejects(read.stat(), 'io_error');
		await assert_fs_error_rejects(written.write('x'), 'io_error');
		await assert_fs_error_rejects(written.sync(), 'io_error');
		await assert_fs_error_rejects(written.stat(), 'io_error');
	});

	test('is frozen, made by no constructor, and takes no receiver but its own', async () => {
		writeFileSync(at('f.txt'), 'f');
		await using read = await dir.open_read('f.txt');
		await using written = await dir.open_write('g.txt');
		for (const file of [read, written]) {
			assert.ok(Object.isFrozen(file));
			assert.ok(Object.isFrozen(Object.getPrototypeOf(file)));
			assert.strictEqual(Object.getPrototypeOf(Object.getPrototypeOf(file)), null);
			assert.throws(() => {
				Reflect.construct((file as any).constructor, [Symbol('key'), at('f.txt')]);
			}, TypeError);
		}
		const read_proto = Object.getPrototypeOf(read);
		const write_proto = Object.getPrototypeOf(written);
		await assert_rejects_type(async () => read_proto.read.call(written, new Uint8Array(1)), 'read');
		await assert_rejects_type(async () => write_proto.write.call(read, 'x'), 'write');
		await assert_rejects_type(async () => read_proto.stat.call({ path: at('f.txt') }), 'stat');
		assert.ok(!('write' in read));
		assert.ok(!('read' in written));
	});
});
