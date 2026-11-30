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
	};
	/** The intrinsics as the realm had them before any user code ran. */
	export const primordials: {
		/** `ArrayBuffer.prototype.detached`'s getter, called on `buffer`. */
		ArrayBufferPrototypeGetDetached: (buffer: ArrayBuffer) => boolean;
		SafeSet: SetConstructor;
		SymbolIterator: typeof Symbol.iterator;
	};
}

declare module 'ext:core/ops' {
	export const op_gro_color: (stderr: boolean) => boolean;
	export const op_gro_console_stderr: () => boolean;
	export const op_gro_deny: () => boolean;
	/** Writes a console message to stdout, or to stderr when `stderr` is true or the run sends every level there. */
	export const op_gro_print: (message: string, stderr: boolean) => void;
}
