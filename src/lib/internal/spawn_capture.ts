/**
 * A child's output, the private part of the spawn host module that `spawn.ts` calls:
 * `OutputFeed`, the chunks of a started child's piped stream handed to one reader in order,
 * and the captures a call that collects a child's output fills, bounded by a cap.
 *
 * Copies at load the Node functions it calls, as `spawn.ts` does, so a later patch of one can't
 * change what a reader or a capture holds.
 *
 * @module
 */

import type { Readable } from 'node:stream';

import { create_record, freeze_methods } from './records.ts';
import { EXIT_DRAIN_MS } from './spawn_children.ts';

// copied at load rather than imported by name, as `spawn.ts` copies the functions it calls
const { freeze } = Object;
const set_timer = setTimeout;
const Uint8ArrayClass = Uint8Array;
/**
 * `Buffer.prototype.copy` uncurried, as a method read from a capture's array or chunk would find a
 * later patch, and it takes a range where `subarray` and `slice` look up a species through
 * `constructor`.
 */
const copy_bytes = Function.prototype.call.bind(Buffer.prototype.copy) as unknown as (
	source: Uint8Array,
	target: Uint8Array,
	target_start: number,
	source_start: number,
	source_end: number
) => number;

/**
 * The least a capture's first allocation holds, unless `max_bytes` is less.
 */
const MIN_CAPTURE_BYTES = 4096;

/**
 * Not `fatal`: `out` is the text view of output, and U+FFFD is what bad bytes become in it.
 */
const output_decoder = new TextDecoder('utf-8', { ignoreBOM: true });

/**
 * The bytes a started child's output buffers ahead of its reader before the stream pauses.
 */
const OUTPUT_BUFFER_BYTES = 1024 * 1024;

const to_ref_stream = (stream: Readable): Readable & { ref?: () => void; unref?: () => void } =>
	stream;

/**
 * A chunk as it passes through promise resolution, null-prototype so it's never thenable,
 * where a bare `Uint8Array` would adopt a polluted `Object.prototype.then`.
 */
export interface OutputEntry {
	readonly chunk: Uint8Array<ArrayBuffer>;
}

/**
 * A started child's piped output: chunks read from the stream, handed to one reader in order.
 * Reading starts at once and pauses past the buffer until the reader catches up. With no reader by
 * the drain bound, only what's buffered is kept (`on_drain_bound`).
 */
export class OutputFeed {
	readonly #stream: Readable;
	readonly #chunks: Array<Uint8Array<ArrayBuffer>> = [];
	readonly #waiters: Array<(entry: OutputEntry | null) => void> = [];
	#head = 0;
	#buffered = 0;
	#ended = false;
	#discarding = false;
	#paused = false;
	#bounded = false;
	#claimed = false;

	constructor(stream: Readable) {
		this.#stream = stream;
		stream.on('data', (chunk: Uint8Array) => {
			this.#on_chunk(chunk);
		});
		stream.on('close', () => {
			this.#on_close();
		});
	}

	claim(): void {
		if (this.#claimed) throw new TypeError('a child output stream has one reader, once');
		this.#claimed = true;
	}

	#on_chunk(chunk: Uint8Array): void {
		if (this.#discarding) return;
		// a copy, so a reader never holds a `Buffer` or a view of memory Node reuses
		const copy = new Uint8ArrayClass(chunk);
		if (this.#waiters.length > 0) {
			this.#waiters.shift()!(create_record<OutputEntry>({ chunk: copy }));
			return;
		}
		this.#chunks[this.#chunks.length] = copy;
		this.#buffered += copy.length;
		// unconditional, as Node resumes every output stream once when the child exits, paused or not
		if (this.#buffered > OUTPUT_BUFFER_BYTES) {
			this.#paused = true;
			this.#stream.pause();
			if (this.#bounded) to_ref_stream(this.#stream).unref?.();
		}
	}

	#on_close(): void {
		this.#ended = true;
		const waiters = this.#waiters.splice(0);
		for (let i = 0; i < waiters.length; i++) waiters[i]!(null);
	}

	/**
	 * The next chunk in its entry, or `null` once the output ends.
	 */
	next(): Promise<OutputEntry | null> | OutputEntry | null {
		if (this.#head < this.#chunks.length) {
			const chunk = this.#chunks[this.#head]!;
			this.#chunks[this.#head++] = undefined as unknown as Uint8Array<ArrayBuffer>;
			this.#buffered -= chunk.length;
			if (this.#head === this.#chunks.length) {
				this.#chunks.length = 0;
				this.#head = 0;
			}
			this.#resume_if_room();
			return create_record<OutputEntry>({ chunk });
		}
		if (this.#ended || this.#discarding) return null;
		return new Promise((resolve) => {
			this.#waiters[this.#waiters.length] = resolve;
		});
	}

	#resume_if_room(): void {
		if (!this.#paused || this.#buffered > OUTPUT_BUFFER_BYTES / 2) return;
		this.#paused = false;
		this.#stream.resume();
		if (this.#bounded && !this.#ended) {
			// a reader's pending `next` must keep the host running until the rest arrives
			to_ref_stream(this.#stream).ref?.();
			this.#arm_destroy();
		}
	}

	/**
	 * The reader left early: drop what's held, keep the pipe flowing so the child can't block.
	 */
	discard(): void {
		this.#discarding = true;
		this.#chunks.length = 0;
		this.#head = 0;
		this.#buffered = 0;
		if (this.#paused) {
			this.#paused = false;
			this.#stream.resume();
		}
		const waiters = this.#waiters.splice(0);
		for (let i = 0; i < waiters.length; i++) waiters[i]!(null);
	}

	/**
	 * The drain bound passed. A stream nobody reads, or one that isn't behind, is destroyed now:
	 * what's buffered stays readable, and what the pipe still held is dropped. One paused for a
	 * reader behind it keeps its data, no longer holding the host's event loop open, and gets the
	 * bound again after it resumes.
	 */
	on_drain_bound(): void {
		if (this.#ended) return;
		if (this.#paused && this.#claimed) {
			this.#bounded = true;
			to_ref_stream(this.#stream).unref?.();
			return;
		}
		this.#stream.destroy();
	}

	#arm_destroy(): void {
		const timer = set_timer(() => {
			if (!this.#paused) this.#stream.destroy();
		}, EXIT_DRAIN_MS);
		timer.unref();
	}
}

// frozen, as `spawn.ts` freezes its handle classes, so code that imports this module by path
// can't patch a method that every child's output calls
freeze_methods(OutputFeed.prototype);
freeze(OutputFeed);

/**
 * One captured stream, its bytes in a single array so that many small writes cost only
 * their bytes. `bytes` has room to spare, and only the first `size` of it are output.
 */
export interface Capture {
	bytes: Uint8Array<ArrayBuffer>;
	size: number;
}

export const create_capture = (): Capture => ({ bytes: new Uint8ArrayClass(0), size: 0 });

/**
 * A capture's bytes, exactly their length, so a caller holds no spare capacity and never a view of
 * memory Node reuses.
 */
export const to_captured_bytes = (capture: Capture): Uint8Array<ArrayBuffer> => {
	if (capture.size === capture.bytes.length) return capture.bytes;
	const bytes = new Uint8ArrayClass(capture.size);
	copy_bytes(capture.bytes, bytes, 0, 0, capture.size);
	return bytes;
};

/**
 * A capture's bytes as text, decoded whole, so a multi-byte character split across chunks stays one
 * character.
 * @throws `RangeError` - for text longer than a string holds
 */
export const to_captured_text = (capture: Capture): string => {
	try {
		return output_decoder.decode(new Uint8ArrayClass(capture.bytes.buffer, 0, capture.size));
	} catch (error) {
		if ((error as { code?: unknown }).code !== 'ERR_STRING_TOO_LONG') throw error;
		throw new RangeError('Invalid string length', { cause: error });
	}
};

/**
 * Moves `capture` to a larger array holding at least `needed` bytes, its capacity doubling
 * and never past `max_bytes`.
 * @mutates capture - replaces `bytes`
 */
const grow_capture = (capture: Capture, needed: number, max_bytes: number): void => {
	let capacity = capture.bytes.length === 0 ? MIN_CAPTURE_BYTES : capture.bytes.length;
	while (capacity < needed) capacity *= 2;
	const bytes = new Uint8ArrayClass(capacity > max_bytes ? max_bytes : capacity);
	copy_bytes(capture.bytes, bytes, 0, 0, capture.size);
	capture.bytes = bytes;
};

/**
 * Copies `chunk` into `capture`, keeping at most `max_bytes` of the stream.
 * @returns whether the stream went past `max_bytes`, in which case the rest was dropped
 * @mutates capture - appends the bytes kept
 */
export const add_chunk = (capture: Capture, chunk: Uint8Array, max_bytes: number): boolean => {
	const room = max_bytes - capture.size;
	const exceeded = chunk.length > room;
	const kept = exceeded ? room : chunk.length;
	const size = capture.size + kept;
	if (size > capture.bytes.length) grow_capture(capture, size, max_bytes);
	copy_bytes(chunk, capture.bytes, capture.size, 0, kept);
	capture.size = size;
	return exceeded;
};
