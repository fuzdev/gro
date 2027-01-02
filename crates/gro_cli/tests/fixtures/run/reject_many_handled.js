// very many rejections, each handled in the turn it was made in: in the order
// they were made, then in the reverse of it
const count = 300_000;
const made = () => Array.from({ length: count }, (_, i) => Promise.reject(i));
const settled = await Promise.allSettled(made());
console.log(settled.length, settled[count - 1].reason);
const reasons = await Promise.all(
	made()
		.reverse()
		.map((promise) => promise.catch((reason) => reason))
);
console.log(reasons.length, reasons[0]);
