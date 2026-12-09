// a listener's throw at a module's top level is reported once the microtask
// queue is empty, as on Node: the microtasks queued after the dispatch and
// the code after a later `await` run first
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
queueMicrotask(() => console.log('microtask queued before dispatch'));
(async () => {
	target.dispatchEvent(new Event('x'));
	queueMicrotask(() => console.log('microtask queued after dispatch'));
	console.log('sync after dispatch');
	await null;
	console.log('after await');
})();
