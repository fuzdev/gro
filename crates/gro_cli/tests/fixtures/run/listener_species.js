// a program's `Promise[Symbol.species]` runs none of its code in the report of
// a listener's throw: the dispatch returns and the program's error is reported
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('mine');
});
function P() {
	throw new Error('from species');
}
P[Symbol.species] = P;
Promise.prototype.constructor = P;
console.log('dispatched', target.dispatchEvent(new Event('x')));
