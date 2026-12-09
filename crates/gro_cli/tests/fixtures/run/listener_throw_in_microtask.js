// a listener's throw in a microtask is reported once the microtask queue is
// empty, as on Node: the microtasks queued after the dispatch run first
queueMicrotask(() => {
	const target = new EventTarget();
	target.addEventListener('x', () => {
		throw new Error('listener');
	});
	queueMicrotask(() => console.log('microtask queued before dispatch'));
	target.dispatchEvent(new Event('x'));
	queueMicrotask(() => console.log('microtask queued after dispatch'));
	console.log('sync after dispatch');
});
