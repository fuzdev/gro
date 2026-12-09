// a rejection the driver's call handles in the drain it made it in, after an
// `await`, is no failure, as on Node
export default async () => {
	const rejected = Promise.reject(new Error('handled'));
	await 0;
	try {
		await rejected;
	} catch {
		return 'caught';
	}
};
