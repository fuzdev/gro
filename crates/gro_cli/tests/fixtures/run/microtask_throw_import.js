// a `queueMicrotask` callback's throw in the drain that starts an `import()`
// is the run's error, and the import's module never evaluates, as on Node
import('./microtask_throw_import_child.js');
queueMicrotask(() => {
	throw new Error('mt');
});
