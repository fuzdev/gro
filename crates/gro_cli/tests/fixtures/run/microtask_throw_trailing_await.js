// as `microtask_throw_trailing_rejection.js`, the job after the callback's
// throw an `await`'s continuation
const settled = Promise.resolve();
queueMicrotask(() => {
	throw new Error('mt');
});
(async () => {
	await settled;
	await settled;
})();
Promise.reject(new Error('rejected'));
