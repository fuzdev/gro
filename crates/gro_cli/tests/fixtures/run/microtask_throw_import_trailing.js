// another job follows the callback's throw in its drain, so no stop is left
// when the event loop reaches the `import()`: still, the import neither
// loads nor settles, and the callback's throw is the run's error, as on Node
queueMicrotask(() => {
	throw new Error('mt');
});
queueMicrotask(() => {});
import('./microtask_throw_import_child.js').then(
	() => console.log('resolved'),
	(error) => console.log('caught', error)
);
