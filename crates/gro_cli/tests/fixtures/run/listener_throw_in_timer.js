// a listener's throw in a timer's callback is reported as the callback
// returns, before its microtasks run, as on Node
setTimeout(() => {
	const target = new EventTarget();
	target.addEventListener('x', () => {
		throw new Error('listener');
	});
	queueMicrotask(() => console.log('microtask queued before dispatch'));
	target.dispatchEvent(new Event('x'));
	queueMicrotask(() => console.log('microtask queued after dispatch'));
	console.log('sync after dispatch');
}, 0);
