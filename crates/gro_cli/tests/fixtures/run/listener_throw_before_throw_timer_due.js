// a timer resumes the module and a second is due in the same turn, so the
// ticks drain between the two callbacks: the listener's throw is reported
// over the module's, where Node reports the module's; the spin holds the
// module past both timers' 1 ms on the clock the timer phase reads, so the
// second is due with the first however long the runner takes to get there
await new Promise((resolve) => {
	setTimeout(resolve, 0);
	setTimeout(() => {}, 0);
	const start = performance.now();
	while (performance.now() - start < 10) {}
});
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
throw new Error('top');
