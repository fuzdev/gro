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
		/** Whether `value` is an `ArrayBuffer` or a `SharedArrayBuffer`, never a proxy of one. */
		isAnyArrayBuffer: (value: unknown) => value is ArrayBuffer | SharedArrayBuffer;
		/** `bytes` decoded as UTF-8, less one BOM. */
		decode: (bytes: Uint8Array) => string;
		/** `text` encoded as UTF-8, a lone surrogate as U+FFFD. */
		encode: (text: string) => Uint8Array;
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
		ArrayBufferIsView: (value: unknown) => value is ArrayBufferView;
		/** `ArrayBuffer.prototype.detached`'s getter, called on `buffer`. */
		ArrayBufferPrototypeGetDetached: (buffer: ArrayBuffer) => boolean;
		/** `ArrayBuffer.prototype.resizable`'s getter, called on `buffer`. */
		ArrayBufferPrototypeGetResizable: (buffer: ArrayBuffer) => boolean;
		ArrayIsArray: typeof Array.isArray;
		ArrayIteratorPrototype: { next: () => IteratorResult<unknown> };
		ArrayPrototypePush: <T>(array: Array<T>, ...items: Array<T>) => number;
		ArrayPrototypeSort: <T>(array: Array<T>, compare: (a: T, b: T) => number) => Array<T>;
		DataViewPrototypeGetBuffer: (view: DataView) => ArrayBuffer;
		DataViewPrototypeGetByteLength: (view: DataView) => number;
		DataViewPrototypeGetByteOffset: (view: DataView) => number;
		DateNow: typeof Date.now;
		Error: ErrorConstructor;
		/** `Error.captureStackTrace`: sets `error`'s stack to the current one, less `above` and the frames it called. */
		ErrorCaptureStackTrace: (error: Error, above?: Function) => void;
		JSONParse: typeof JSON.parse;
		JSONStringify: (value: unknown) => string | undefined;
		MathMin: typeof Math.min;
		MathTrunc: typeof Math.trunc;
		NumberPrototypeToString: (value: number, radix?: number) => string;
		ObjectAssign: typeof Object.assign;
		ObjectDefineProperty: typeof Object.defineProperty;
		ObjectFreeze: typeof Object.freeze;
		ObjectGetOwnPropertyDescriptor: typeof Object.getOwnPropertyDescriptor;
		ObjectGetOwnPropertyNames: typeof Object.getOwnPropertyNames;
		ObjectGetOwnPropertySymbols: typeof Object.getOwnPropertySymbols;
		ObjectGetPrototypeOf: typeof Object.getPrototypeOf;
		ObjectHasOwn: typeof Object.hasOwn;
		ObjectIsFrozen: typeof Object.isFrozen;
		ObjectKeys: typeof Object.keys;
		ObjectPrototypeIsPrototypeOf: (prototype: object, value: unknown) => boolean;
		ObjectPrototypePropertyIsEnumerable: (value: object, key: PropertyKey) => boolean;
		ObjectSetPrototypeOf: typeof Object.setPrototypeOf;
		Promise: PromiseConstructor;
		PromisePrototypeThen: <T, U>(
			promise: Promise<T>,
			done?: (value: T) => U,
			fail?: (reason: unknown) => U
		) => Promise<U>;
		PromiseReject: (reason: unknown) => Promise<never>;
		PromiseResolve: <T>(value: T) => Promise<T>;
		RangeError: RangeErrorConstructor;
		ReflectApply: typeof Reflect.apply;
		ReflectDeleteProperty: typeof Reflect.deleteProperty;
		ReflectOwnKeys: typeof Reflect.ownKeys;
		ReflectSet: typeof Reflect.set;
		SafeSet: SetConstructor;
		SafeWeakMap: WeakMapConstructor;
		/** A getter that copies the SharedArrayBuffer primordials at its first read. */
		SharedArrayBuffer: SharedArrayBufferConstructor;
		StringPrototypeCharCodeAt: (text: string, index: number) => number;
		StringPrototypeCodePointAt: (text: string, index: number) => number | undefined;
		StringPrototypeEndsWith: (text: string, end: string) => boolean;
		StringPrototypeIndexOf: (text: string, part: string, from?: number) => number;
		StringPrototypeSlice: (text: string, start: number, end?: number) => string;
		StringPrototypeToLowerCase: (text: string) => string;
		StringPrototypeToUpperCase: (text: string) => string;
		StringPrototypeToWellFormed: (text: string) => string;
		SymbolAsyncIterator: typeof Symbol.asyncIterator;
		SymbolFor: typeof Symbol.for;
		SymbolIterator: typeof Symbol.iterator;
		SymbolToStringTag: typeof Symbol.toStringTag;
		/** `%TypedArray%.prototype.byteLength`'s getter, called on `view`: 0 for a view detached or out of bounds. */
		TypedArrayPrototypeGetByteLength: (view: ArrayBufferView) => number;
		/** `%TypedArray%.prototype.byteOffset`'s getter, called on `view`. */
		TypedArrayPrototypeGetByteOffset: (view: ArrayBufferView) => number;
		TypedArrayPrototypeSet: (view: Uint8Array, source: Uint8Array, offset?: number) => void;
		/** `%TypedArray%.prototype.buffer`'s getter, called on `view`. */
		TypedArrayPrototypeGetBuffer: (view: ArrayBufferView) => ArrayBuffer;
		/** `%TypedArray%.prototype[Symbol.toStringTag]`'s getter, called on `value`: its kind's name, or `undefined` for anything but a typed array. */
		TypedArrayPrototypeGetSymbolToStringTag: (value: unknown) => string | undefined;
		TypeError: TypeErrorConstructor;
		TypeErrorPrototype: TypeError;
		Uint8Array: Uint8ArrayConstructor;
	};
}

/**
 * What a lazily loaded script is called with: the bootstrap object
 * `bootstrap.js` made.
 */
declare const __bootstrap: {
	core: typeof import('ext:core/mod.js').core & {
		/** The exports of the script `specifier`, or `undefined` when it hasn't loaded: this never loads it. */
		loadedExtScript: (specifier: string) => any;
		/** `%ArrayIteratorPrototype%.next`, as the realm had it. */
		array_iterator_next: () => IteratorResult<unknown>;
		/** `Array.prototype.values`, as the realm had it. */
		array_values: () => Iterator<unknown>;
		/** The getter of `Blob.prototype.type`, as gro installed it, once the blobs' script has loaded. */
		blob_type: () => string;
		/** The getter of `File.prototype.lastModified`, as gro installed it, once the blobs' script has loaded. */
		file_last_modified: () => number;
		/** The getter of `File.prototype.name`, as gro installed it, once the blobs' script has loaded. */
		file_name: () => string;
		/** deno_web's own printing of a `URL`, its password whole. */
		print_url: (inspect: (value: any, options: unknown) => string, options: unknown) => string;
		/** `URLSearchParams.prototype.forEach`, as gro installed it. */
		search_params_for_each: (each: (value: string, name: string) => void) => void;
		/** `URLSearchParams.prototype.toString`, as gro installed it. */
		search_params_to_string: () => string;
		/** The getter of `AbortSignal.prototype.reason`, as gro installed it. */
		signal_reason: () => unknown;
		/** The getter of `URL.prototype.href`, as gro installed it. */
		url_href: () => string;
		/** The getter of `URL.prototype.password`, as gro installed it. */
		url_password: () => string;
		/** The getter of `URL.prototype.username`, as gro installed it. */
		url_username: () => string;
		ops: {
			/** The text `data` ends, as `decoder` has it; more is to come when `stream` is true. */
			op_encoding_decode: (data: Uint8Array, decoder: object, stream: boolean) => string;
			op_encoding_new_decoder: (label: string, fatal: boolean, ignore_bom: boolean) => object;
		};
	};
	/** The host's functions, handed over as the runtime starts. */
	host: BootstrapHost;
	primordials: typeof import('ext:core/mod.js').primordials;
};

/**
 * What the host hands the bootstrap as each runtime starts (`src/bootstrap/functions.rs`). In an
 * eval, `random_fill`, `blob_bytes`, and `parse_form` throw.
 */
interface BootstrapHost {
	/** Whether every level of the console goes to stderr. */
	readonly all_to_stderr: boolean;
	/** The bytes of `parts`, each its own or the id of a blob's part, in order, as one new array. */
	readonly blob_bytes: (parts: Array<string | Uint8Array>) => Uint8Array;
	/** Throws V8's stack-overflow `RangeError` when too little stack is left to load a web script. */
	readonly check_headroom: () => void;
	readonly color_stderr: boolean;
	readonly color_stdout: boolean;
	/** Whether the start installs `determinism: deny`. */
	readonly deny: boolean;
	/** The digest of `data` by the algorithm at `algorithm` in the bootstrap's list. */
	readonly digest: (algorithm: number, data: ArrayBuffer | ArrayBufferView) => ArrayBuffer;
	/** Whether `console.clear()` does nothing. */
	readonly keeps_screen: boolean;
	/**
	 * Runs the web script `specifier` with `bootstrap` and returns its exports. What its top level
	 * throws is thrown as it is, and each call runs it again.
	 */
	readonly load_script: (specifier: string, bootstrap: object) => any;
	/** The namespace of the builtin whose backing script calls it. */
	readonly namespace: (error?: ErrorConstructor) => object;
	/**
	 * The entries of the form `body` is, flat: a name and a text, or a file's name, where its bytes
	 * start and end in `body`, its filename, and its type. Parsed as `multipart/form-data` by
	 * `boundary`, or as `application/x-www-form-urlencoded` when that's `undefined`.
	 */
	readonly parse_form: (body: Uint8Array, boundary: string | undefined) => Array<string | number>;
	/** Writes a console message to stdout, or to stderr when `stderr` is true or the run sends every level there. */
	readonly print: (message: string, stderr: boolean) => void;
	/** Fills `data`'s bytes from the operating system's random source. */
	readonly random_fill: (data: ArrayBufferView) => void;
	/**
	 * A structured clone of `value`, the buffers `transfer` lists moved into it. `copy_ours` gets
	 * each object that has `brand` as its own key or one of `unbranded` as a prototype, and returns
	 * its copy, or the copy of a `DOMException` and a `stack` of it that isn't a string, or
	 * `undefined` for one cloned as plain data; `refusal` makes the error a message is refused with.
	 */
	readonly structured_clone: (
		value: unknown,
		transfer: Array<ArrayBuffer> | undefined,
		brand: symbol,
		unbranded: Array<object> | undefined,
		copy_ours: (object: object) => object | undefined | [copy: object, stack: unknown],
		refusal: (message: string) => Error
	) => unknown;
}

declare module 'ext:core/ops' {
	/** Sets the bootstrap object `deno_core` hands each lazily loaded script. */
	export const op_set_captured_bootstrap: (bootstrap: object) => void;
}
