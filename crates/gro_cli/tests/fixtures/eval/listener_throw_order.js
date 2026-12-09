// a listener's throw fails the evaluation once the microtask queue is empty,
// as on Node: the microtasks queued after the dispatch run first
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
queueMicrotask(() => console.log('microtask queued before dispatch'));
target.dispatchEvent(new Event('x'));
queueMicrotask(() => console.log('microtask queued after dispatch'));
console.log('sync after dispatch');

export default 1;
