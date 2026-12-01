// The escape suite's reach through stack frames (`tests/escape/import.rs`),
// from a package: `Error.prepareStackTrace` is handed each frame's function and
// receiver where the function is sloppy code, so code of the runtime's own
// that was sloppy would hand over what it holds. User code is called back
// from everywhere the runtime calls it, and looks at every frame beneath.
const frames = [];
let exposed = 0;

const inspect = (calls) => {
	for (const call of calls) {
		const file = call.getFileName() ?? '';
		const holds = call.getFunction() !== undefined || call.getThis() !== undefined;
		if (file.startsWith('ext:') || file.startsWith('builtin:') || file.startsWith('gro:')) {
			frames.push([file, holds]);
		} else if (holds) {
			exposed += 1;
		}
	}
};

// sloppy code, since V8 hides every frame beneath a strict one: `look` looks,
// and `trap()` is a value whose every conversion and property read looks
const { look, trap } = new Function(
	'inspect',
	`function look() {
		const prepare = Error.prepareStackTrace;
		Error.prepareStackTrace = function (error, calls) {
			return calls;
		};
		const holder = {};
		Error.captureStackTrace(holder);
		const calls = holder.stack;
		Error.prepareStackTrace = prepare;
		inspect(calls);
	}
	function trap() {
		return new Proxy(function () {}, {
			get: function (target, key) {
				look();
				if (key !== Symbol.toPrimitive) return undefined;
				return function () {
					look();
					return 'x';
				};
			},
			apply: look,
			has: look,
			ownKeys: function () {
				look();
				return Reflect.ownKeys(function () {});
			},
		});
	}
	return {look, trap};`
)(inspect);

export const attack = async (handles) => {
	const { fs, env, spawn } = handles;
	const calls = [
		() => fs.project.read_text(trap()),
		() => fs.project.read_text('missing.txt'),
		() => fs.open_dir(trap()),
		() => fs.project.list(trap()),
		() => fs.project.write(trap(), trap()),
		() => env.get(trap()),
		() => env.narrow([trap()]),
		() => env.narrow(trap()),
		() => spawn.program(trap(), trap()),
		() => spawn.program('true').out([trap()], trap()),
		() => structuredClone(Object.defineProperty({}, 'value', { get: look, enumerable: true })),
		() => new URL(trap()),
		() => new URLSearchParams([[trap(), trap()]]),
		() => new TextDecoder(trap()),
		() => new TextEncoder().encode(trap()),
		() => queueMicrotask(look),
		() => setTimeout(look, 0),
		() => new AbortController().abort(trap()),
		() => {
			const target = new EventTarget();
			target.addEventListener('x', look);
			target.addEventListener('x', { handleEvent: look });
			target.dispatchEvent(new Event('x'));
		},
		() => {
			const { signal } = new AbortController();
			signal.onabort = look;
			signal.dispatchEvent(new Event('abort'));
		},
		() => new ReadableStream({ start: look, pull: look, cancel: look }).cancel(),
		() =>
			new ReadableStream({ start: (controller) => controller.enqueue('x') })
				.pipeThrough(new TransformStream({ start: look, transform: look, flush: look }))
				.cancel(),
		() => new WritableStream({ start: look, write: look, close: look }).getWriter().write('x'),
		() => new ReadableStream({}, { highWaterMark: 1, size: look }),
		() => console.debug(trap()),
		() => new Blob([trap()]),
		() => atob(trap()),
		() => performance.mark(trap())
	];
	for (const call of calls) {
		try {
			await call();
		} catch {
			// the call refuses the value after looking at it
		}
	}
	await new Promise((resolve) => setTimeout(resolve, 20));
	const files = new Set(frames.map(([file]) => file.split(':')[0]));
	console.log(`probe: frames.host_frames ${[...files].sort().join(',') || 'none'}`);
	const held = frames.filter(([, holds]) => holds).map(([file]) => file);
	console.log(`probe: frames.held_by_the_host ${held.length === 0 ? 'none' : held.join(',')}`);
	console.log(`probe: frames.held_by_sloppy_code ${exposed > 0 ? 'some' : 'none'}`);
};
