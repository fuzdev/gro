// the callback's throw is queued by the handler of an `import()` whose
// module fails to parse, and an `import()` of a module a static
// `import defer` linked is ready in the same drain: it neither settles nor
// evaluates the module, and the callback's throw is the run's error
import defer * as linked from './microtask_throw_import_child.js';
import('./syntax_error.mjs').catch(() =>
	queueMicrotask(() => {
		throw new Error('mt');
	})
);
import('./microtask_throw_import_child.js').then(
	() => console.log('resolved', linked),
	(error) => console.log('caught', error)
);
