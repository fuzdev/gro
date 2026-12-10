// an `import()` of a module a static `import defer` linked but didn't
// evaluate, started in the drain the callback throws in: the callback's
// throw is the run's error, the import neither settles nor evaluates the
// module (Node parses no `import defer`)
import defer * as linked from './microtask_throw_import_child.js';
import('./microtask_throw_import_child.js').then(
	() => console.log('resolved', linked),
	(error) => console.log('caught', error)
);
queueMicrotask(() => {
	throw new Error('mt');
});
