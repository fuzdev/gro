// a listener's throw fails the evaluation with the program's own error, once
// the dispatch has finished and the code that dispatched has run
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('mine');
});
target.addEventListener('x', () => console.log('second listener'));
target.dispatchEvent(new Event('x'));
console.log('after dispatch');

export default 1;
