// a rejection no one handled is reported before the event loop's next turn
// runs the timer below, due by then, as on Node: the timer never runs
Promise.reject(new Error('rejected'));
setTimeout(() => console.log('timer ran'), 0);
const start = performance.now();
while (performance.now() - start < 20);
