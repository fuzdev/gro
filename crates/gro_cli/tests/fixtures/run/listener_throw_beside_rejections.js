// a listener's throw is reported over the rejections no one handled from the
// same drain, before and after its dispatch, as on Node
Promise.reject(new Error('rejected before'));
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
Promise.reject(new Error('rejected after'));
