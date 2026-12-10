// the import's handlers never run once the callback's throw is dispatched:
// neither its `.catch` nor a `try` around its `await`, as on Node
const imported = import('./microtask_throw_import_child.js');
imported.catch((error) => console.log('caught', error));
queueMicrotask(() => {
	throw new Error('mt');
});
try {
	await imported;
	console.log('awaited');
} catch (error) {
	console.log('caught by the try', error);
}
