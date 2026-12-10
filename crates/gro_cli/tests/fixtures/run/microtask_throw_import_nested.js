// the throw is queued by an `import()`'s handler, which starts another
// `import()` that's ready to load in the same turn: it neither loads nor
// rejects, so its `.catch` never runs, as on Node
import('./microtask_throw_import_first.js').then(() => {
	import('./microtask_throw_import_child.js').catch((error) => console.log('caught', error));
	queueMicrotask(() => {
		throw new Error('mt');
	});
});
