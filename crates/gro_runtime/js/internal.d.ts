// The deno_core and deno_web internals the bootstrap reads, typed as loosely
// as the bootstrap uses them. Only extension code can import these modules.

declare module 'ext:core/mod.js' {
	export const core: {
		/** Evaluates a lazily loaded extension script once and returns its exports. */
		loadExtScript: (specifier: string) => any;
		/** Registers how to build the error an op raises with the class name `class_name`. */
		registerErrorBuilder: (class_name: string, build: (message: string) => Error) => void;
		/** Whether `value` is an `ArrayBuffer`, never a `SharedArrayBuffer` or a proxy of one. */
		isArrayBuffer: (value: unknown) => value is ArrayBuffer;
		/** Whether `value` is a `DataView`, never a proxy of one. */
		isDataView: (value: unknown) => value is DataView;
		/** Whether `value` is a proxy, read without running any of its traps. */
		isProxy: (value: unknown) => boolean;
		/** Every op, by name. */
		ops: Record<string, unknown>;
		/**
		 * Queues `tick.callback` on the next-tick queue, which runs once the
		 * callback the event loop is in returns, before that callback's
		 * microtasks, or once the microtask queue drains when queued from a
		 * microtask or the entry's module graph's evaluation, as Node's
		 * `process.nextTick`.
		 */
		queueNextTick: (tick: {
			__proto__: null;
			callback: () => void;
			args: undefined;
			snapshot: undefined;
		}) => void;
		/** Reports `error` as uncaught, stopping the run before any more JS runs. */
		reportUnhandledException: (error: unknown) => void;
	};
	/** The object every extension's script writes its internal hooks to. */
	export const internals: object;
	/** The intrinsics as the realm had them before any user code ran. */
	export const primordials: {
		/** `ArrayBuffer.prototype.detached`'s getter, called on `buffer`. */
		ArrayBufferPrototypeGetDetached: (buffer: ArrayBuffer) => boolean;
		/** `ArrayBuffer.prototype.resizable`'s getter, called on `buffer`. */
		ArrayBufferPrototypeGetResizable: (buffer: ArrayBuffer) => boolean;
		DataViewPrototypeGetBuffer: (view: DataView) => ArrayBuffer;
		DataViewPrototypeGetByteLength: (view: DataView) => number;
		/** `Error.captureStackTrace`: sets `error`'s stack to the current one, less `above` and the frames it called. */
		ErrorCaptureStackTrace: (error: Error, above?: Function) => void;
		ObjectAssign: typeof Object.assign;
		ObjectDefineProperty: typeof Object.defineProperty;
		ObjectFreeze: typeof Object.freeze;
		ObjectGetOwnPropertyDescriptor: typeof Object.getOwnPropertyDescriptor;
		ObjectHasOwn: typeof Object.hasOwn;
		ObjectIsFrozen: typeof Object.isFrozen;
		ObjectSetPrototypeOf: typeof Object.setPrototypeOf;
		PromiseReject: (reason: unknown) => Promise<never>;
		PromiseResolve: <T>(value: T) => Promise<T>;
		ReflectApply: typeof Reflect.apply;
		ReflectDeleteProperty: typeof Reflect.deleteProperty;
		ReflectSet: typeof Reflect.set;
		SafeSet: SetConstructor;
		/** A getter that copies the SharedArrayBuffer primordials at its first read. */
		SharedArrayBuffer: SharedArrayBufferConstructor;
		StringPrototypeCharCodeAt: (text: string, index: number) => number;
		SymbolIterator: typeof Symbol.iterator;
		/** `%TypedArray%.prototype.byteLength`'s getter, called on `view`: 0 for a view detached or out of bounds. */
		TypedArrayPrototypeGetByteLength: (view: ArrayBufferView) => number;
		/** `%TypedArray%.prototype.buffer`'s getter, called on `view`. */
		TypedArrayPrototypeGetBuffer: (view: ArrayBufferView) => ArrayBuffer;
		/** `%TypedArray%.prototype[Symbol.toStringTag]`'s getter, called on `value`: its kind's name, or `undefined` for anything but a typed array. */
		TypedArrayPrototypeGetSymbolToStringTag: (value: unknown) => string | undefined;
		TypeError: TypeErrorConstructor;
		Uint8Array: Uint8ArrayConstructor;
	};
}

declare module 'ext:core/ops' {
	/** Ends the streaming compile `rid` names, rejecting its promise with `error`. */
	export const op_abort_wasm_streaming: (rid: number, error: unknown) => void;
	/** Throws V8's stack-overflow `RangeError` when too little stack is left to load a web script. */
	export const op_gro_check_headroom: () => void;
	export const op_gro_color: (stderr: boolean) => boolean;
	export const op_gro_console_stderr: () => boolean;
	export const op_gro_deny: () => boolean;
	/** The digest of `data` by the algorithm at `algorithm` in the bootstrap's list. */
	export const op_gro_digest: (
		algorithm: number,
		data: ArrayBuffer | ArrayBufferView
	) => ArrayBuffer;
	/** Writes a console message to stdout, or to stderr when `stderr` is true or the run sends every level there. */
	export const op_gro_print: (message: string, stderr: boolean) => void;
	/** Fills `data`'s bytes from the operating system's random source. */
	export const op_gro_random_fill: (data: ArrayBufferView) => void;
	/** Sets the bootstrap object `deno_core` hands each lazily loaded script. */
	export const op_set_captured_bootstrap: (bootstrap: object) => void;
	/** Sets the function V8's streaming compiles hand their settled source and their id to. */
	export const op_set_wasm_streaming_callback: (
		handler: (source: unknown, rid: number) => void
	) => void;
}
