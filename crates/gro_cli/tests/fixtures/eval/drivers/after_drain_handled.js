// a rejection `after_drain` makes and a job of its drain handles is no
// failure, as on Node
export default () => 'drained';
export const after_drain = () => {
	const rejected = Promise.reject(new Error('handled late'));
	Promise.resolve().then(() => rejected.catch(() => {}));
};
