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

const text = (bytes: Uint8Array): string => new TextDecoder().decode(bytes);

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
		assert.strictEqual(text(rest), '456789');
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
			assert.strictEqual(text(await file.read_all()), '0123456789');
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
		assert.strictEqual(text(await file.read_all()), 'abc');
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
		assert.strictEqual(text(await followed.read_all()), 'f');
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

	test('refuses a final symlink unless follow: true, which follows it beneath', async () => {
		writeFileSync(at('f.txt'), 'old');
		symlinkSync('f.txt', at('link'));
		symlinkSync(join(sandbox.outside, 'secret.txt'), at('out'));
		{
			await using file = await dir.open_write('link', { follow: true });
			await file.write('new');
		}
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'new');
		for (const options of [undefined, {}, { follow: false }, { append: true }]) {
			const error = await assert_fs_error_rejects(dir.open_write('link', options), 'io_error');
			assert.strictEqual(
				(error.cause as Error).message,
				'a symlink, followed only with `follow: true`'
			);
		}
		assert.strictEqual(readFileSync(at('f.txt'), 'utf8'), 'new');
		await assert_fs_error_rejects(dir.open_write('out'), 'io_error');
		await assert_fs_error_rejects(dir.open_write('out', { follow: true }), 'outside_root');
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

describe('calls made without awaiting the one before', () => {
	// more than one of Node's writes each, so writes that overlap interleave
	const SIZE = 1_500_000;
	/** The runs of one character in `s`, a character for each. */
	const runs = (s: string): string => s.replace(/(.)\1*/g, '$1');

	test.each([
		['emptied', undefined],
		['append', { append: true }]
	])('writes land whole, in the order called (%s)', async (_label, options) => {
		await using file = await dir.open_write('f.txt', options);
		await Promise.all(['a', 'b', 'c'].map((char) => file.write(char.repeat(SIZE))));
		const written = readFileSync(at('f.txt'), 'utf8');
		assert.strictEqual(runs(written), 'abc');
		assert.strictEqual(written.length, SIZE * 3);
	});

	test('stat and sync wait for the write before them', async () => {
		await using file = await dir.open_write('f.txt');
		const [, info] = await Promise.all([file.write('a'.repeat(SIZE)), file.stat(), file.sync()]);
		assert.strictEqual(info.size, SIZE);

		// large enough that a `sync` outside the queue settles first
		const order: Array<string> = [];
		await Promise.all([
			file.write('a'.repeat(6_000_000)).then(() => order.push('write')),
			file.sync().then(() => order.push('sync'))
		]);
		assert.deepEqual(order, ['write', 'sync']);
	});

	test('reads take the file in the order called', async () => {
		const steps = 64;
		writeFileSync(
			at('f.bin'),
			Uint8Array.from({ length: steps * 4 }, (_, i) => i >> 2)
		);
		for (let round = 0; round < 50; round++) {
			await using file = await dir.open_read('f.bin');
			const buffers = Array.from({ length: steps }, () => new Uint8Array(4));
			await Promise.all(buffers.map((buffer) => file.read(buffer)));
			assert.deepEqual(
				buffers.map((buffer) => buffer[0]),
				buffers.map((_, i) => i)
			);
		}
	});

	test('close waits for the calls before it and refuses the ones after', async () => {
		const written = await dir.open_write('f.txt');
		const write = written.write('a'.repeat(SIZE));
		const closed = written.close();
		await assert_fs_error_rejects(written.write('b'), 'io_error');
		await Promise.all([write, closed]);
		assert.strictEqual(runs(readFileSync(at('f.txt'), 'utf8')), 'a');
		const read = await dir.open_read('f.txt');
		const [bytes] = await Promise.all([read.read_all(), read.close()]);
		assert.strictEqual(bytes.byteLength, SIZE);
	});

	test('a second close settles once the file is closed', async () => {
		const file = await dir.open_write('f.txt');
		let wrote = false;
		const write = file.write('a'.repeat(SIZE)).then(() => (wrote = true));
		const closed = file.close();
		await file.close();
		assert.ok(wrote);
		await Promise.all([write, closed]);
	});

	test('a call that fails leaves the next to run', async () => {
		writeFileSync(at('f.txt'), '0123');
		await using file = await dir.open_read('f.txt');
		const refused = file.read_all({ max_bytes: 1 });
		const rest = file.read_all();
		await assert_fs_error_rejects(refused, 'io_error');
		assert.strictEqual(text(await rest), '0123');
	});

	test('read refuses a buffer detached while it waits', async () => {
		writeFileSync(at('f.txt'), '0123');
		await using file = await dir.open_read('f.txt');
		const buffer = new Uint8Array(2);
		const first = file.read(new Uint8Array(1));
		const second = file.read(buffer);
		structuredClone(buffer.buffer, { transfer: [buffer.buffer] });
		await assert_rejects_type(() => second, 'detached');
		await first;
		assert.strictEqual(text(await file.read_all()), '123');
	});
});

describe('a final symlink named with a trailing `/`', () => {
	test('is followed and confined with follow: false too', async () => {
		mkdirSync(at('d'));
		symlinkSync('d', at('in'));
		symlinkSync('../outside', at('out'));
		symlinkSync(sandbox.outside, at('absolute'));
		for (const follow of [true, false]) {
			for (const open of [
				(path: string) => dir.open_read(path, { follow }),
				(path: string) => dir.open_write(path, { follow, create: false })
			]) {
				await assert_fs_error_rejects(open('in/'), 'is_a_directory');
				await assert_fs_error_rejects(open('out/'), 'outside_root');
				await assert_fs_error_rejects(open('absolute/'), 'outside_root');
			}
			// a creating open fails before the link is followed
			await assert_fs_error_rejects(dir.open_write('out/', { follow }), 'is_a_directory');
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
